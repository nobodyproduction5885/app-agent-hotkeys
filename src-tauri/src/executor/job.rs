//! Windows ownership guard: suspend, assign to a non-breakaway job, then resume.
//! Closing our only job handle kills descendants even after the direct child exits.
//! ABI reference: Microsoft Learn job-objects, THREADENTRY32 and ResumeThread.
use crate::error::{AppError, AppResult};
use std::{
    ffi::c_void,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    time::Duration,
};
use tokio::{
    process::{Child, Command},
    time::{sleep, Instant},
};

type Handle = *mut c_void;
const CREATE_SUSPENDED: u32 = 0x4;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const KILL_ON_JOB_CLOSE: u32 = 0x2000;
const SNAP_THREADS: u32 = 0x4;
const THREAD_SUSPEND_RESUME: u32 = 0x2;

#[repr(C)]
#[derive(Default)]
struct BasicLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    min_working_set: usize,
    max_working_set: usize,
    active_process_limit: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}
#[repr(C)]
#[derive(Default)]
struct ExtendedLimits {
    basic: BasicLimits,
    io_counters: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}
#[repr(C)]
#[derive(Default)]
struct Accounting {
    user: i64,
    kernel: i64,
    period_user: i64,
    period_kernel: i64,
    faults: u32,
    total: u32,
    active: u32,
    terminated: u32,
}
#[repr(C)]
#[derive(Default)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    id: u32,
    owner: u32,
    base_priority: i32,
    delta_priority: i32,
    flags: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, bytes: u32) -> i32;
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        info: *mut c_void,
        bytes: u32,
        returned: *mut u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn TerminateJobObject(job: Handle, code: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
    fn GetProcessIdOfThread(thread: Handle) -> u32;
    fn ResumeThread(thread: Handle) -> u32;
}

fn failure(operation: &str) -> AppError {
    AppError::Execution(format!(
        "process ownership {operation} failed: {}",
        std::io::Error::last_os_error()
    ))
}
fn owned(handle: Handle, operation: &str) -> AppResult<OwnedHandle> {
    if handle.is_null() || handle as isize == -1 {
        return Err(failure(operation));
    }
    // SAFETY: the validated handle is newly returned, non-inheritable, and owned exactly once.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(super) struct ProcessJob(OwnedHandle);
impl ProcessJob {
    pub(super) fn prepare(command: &mut Command) -> AppResult<Self> {
        // SAFETY: null security/name pointers create an unnamed, non-inheritable job.
        let job = Self(owned(
            unsafe { CreateJobObjectW(null(), null()) },
            "creation",
        )?);
        let limits = ExtendedLimits {
            basic: BasicLimits {
                flags: KILL_ON_JOB_CLOSE,
                ..BasicLimits::default()
            },
            ..ExtendedLimits::default()
        };
        // SAFETY: the information pointer and size match JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
        if unsafe {
            SetInformationJobObject(
                job.0.as_raw_handle(),
                9,
                &limits as *const _ as *const c_void,
                size_of::<ExtendedLimits>() as u32,
            )
        } == 0
        {
            return Err(failure("configuration"));
        }
        // No child code can create descendants before assignment succeeds.
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        Ok(job)
    }

    pub(super) fn assign_and_resume(&self, child: &Child) -> AppResult<()> {
        let pid = child.id().ok_or_else(|| failure("child identity"))?;
        let process = child.raw_handle().ok_or_else(|| failure("child handle"))?;
        // SAFETY: the child remains suspended and both handles stay live during this call.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process) } == 0 {
            return Err(failure("assignment"));
        }
        // Tokio closes the primary thread handle. Find the sole suspended thread belonging
        // to the live child; refuse ambiguous ownership rather than resume an arbitrary thread.
        // SAFETY: snapshot APIs use the documented THREADENTRY32 ABI and initialized size.
        let snapshot = owned(
            unsafe { CreateToolhelp32Snapshot(SNAP_THREADS, 0) },
            "thread snapshot",
        )?;
        let mut entry = ThreadEntry {
            size: size_of::<ThreadEntry>() as u32,
            ..ThreadEntry::default()
        };
        let mut primary = None;
        let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 {
            if entry.owner == pid && primary.replace(entry.id).is_some() {
                return Err(AppError::Execution(
                    "process ownership found multiple initial threads".into(),
                ));
            }
            entry.size = size_of::<ThreadEntry>() as u32;
            found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
        }
        // ERROR_NO_MORE_FILES is the only successful end of enumeration.
        if std::io::Error::last_os_error().raw_os_error() != Some(18) {
            return Err(failure("thread enumeration"));
        }
        let id = primary.ok_or_else(|| {
            AppError::Execution("process ownership found no initial thread".into())
        })?;
        // SAFETY: open only the enumerated child's thread, without handle inheritance.
        let thread = owned(
            unsafe { OpenThread(THREAD_SUSPEND_RESUME | 0x0800, 0, id) },
            "thread open",
        )?;
        // SAFETY: recheck ownership on the live handle before resuming exactly one suspension.
        if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != pid {
            return Err(AppError::Execution(
                "process ownership thread identity changed".into(),
            ));
        }
        if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 {
            return Err(failure("resume"));
        }
        Ok(())
    }

    pub(super) async fn terminate_and_wait(&self) -> AppResult<()> {
        // SAFETY: the owned job handle remains valid; this can affect only our assigned tree.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(failure("termination"));
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let mut accounting = Accounting::default();
            // SAFETY: the output pointer and size match JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.
            if unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    1,
                    &mut accounting as *mut _ as *mut c_void,
                    size_of::<Accounting>() as u32,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(failure("cleanup verification"));
            }
            if accounting.active == 0 {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(AppError::Execution(
                    "owned process tree did not finish cleanup before the deadline".into(),
                ));
            }
            sleep(Duration::from_millis(10)).await;
        }
    }
}
