use std::{
    env, io,
    path::{Component, Path, PathBuf},
};

use thiserror::Error;
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_SZ},
    types::FromRegValue,
    RegKey, RegValue,
};

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_KEY_PATH: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const OWNED_VALUE_NAME: &str = "Agent Hotkeys";
const EXECUTABLE_NAME: &str = "agent-hotkeys.exe";
const STARTUP_APPROVED_ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

#[derive(Debug, Error)]
pub enum AutostartError {
    #[error("start-at-login path validation failed: {0}")]
    InvalidPath(String),
    #[error("start-at-login registry {operation} failed: {message}")]
    Registry {
        operation: &'static str,
        message: String,
    },
    #[error("start-at-login registration verification failed: {0}")]
    Verification(String),
    #[error("start-at-login registration conflict: {0}")]
    Conflict(String),
    #[error("start-at-login is unavailable from development or non-installed builds: {0}")]
    NonInstalledBuild(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RegistryValue {
    String(String),
    Binary(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunRegistrationState {
    Missing,
    Exact,
    LegacyExactTargetMalformed,
    Conflicting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupApprovalState {
    Missing,
    Enabled,
    Disabled,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconciliationOutcome {
    AlreadyCorrect,
    RepairedMalformedValue,
    RecreatedMissingUpgradeValue,
    ExternallyDisabled,
    DisabledByApplication,
    Conflict,
    IneligibleExecutable,
}

#[derive(Debug)]
pub struct StartupReconciliation {
    pub outcome: ReconciliationOutcome,
    pub effective_enabled: Option<bool>,
    pub run_state: Option<RunRegistrationState>,
    pub approval_state: Option<StartupApprovalState>,
    pub reason: Option<&'static str>,
    change: Option<StartupRegistryChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OwnedRegistryState {
    run: Option<RegistryValue>,
    approved: Option<RegistryValue>,
}

#[derive(Debug)]
pub struct StartupRegistryChange {
    registry: WindowsStartupRegistry,
    original: OwnedRegistryState,
}

#[derive(Debug)]
struct RegistryReconciliation {
    outcome: ReconciliationOutcome,
    effective_enabled: bool,
    run_state: RunRegistrationState,
    approval_state: StartupApprovalState,
    reason: Option<&'static str>,
    mutated: bool,
}

trait StartupRegistry {
    fn read_run(&self, name: &str) -> Result<Option<RegistryValue>, AutostartError>;
    fn write_run(&self, name: &str, value: &RegistryValue) -> Result<(), AutostartError>;
    fn delete_run(&self, name: &str) -> Result<(), AutostartError>;
    fn read_startup_approved(&self, name: &str) -> Result<Option<RegistryValue>, AutostartError>;
    fn write_startup_approved(
        &self,
        name: &str,
        value: &RegistryValue,
    ) -> Result<(), AutostartError>;
    fn delete_startup_approved(&self, name: &str) -> Result<(), AutostartError>;
}

#[derive(Debug, Clone)]
struct WindowsStartupRegistry {
    run_key_path: String,
    startup_approved_key_path: String,
}

impl WindowsStartupRegistry {
    fn live() -> Self {
        Self {
            run_key_path: RUN_KEY_PATH.to_owned(),
            startup_approved_key_path: STARTUP_APPROVED_KEY_PATH.to_owned(),
        }
    }

    #[cfg(test)]
    fn isolated(run_key_path: String, startup_approved_key_path: String) -> Self {
        Self {
            run_key_path,
            startup_approved_key_path,
        }
    }

    fn read_value(
        &self,
        key_path: &str,
        name: &str,
        operation: &'static str,
    ) -> Result<Option<RegistryValue>, AutostartError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey_with_flags(key_path, KEY_READ) {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(registry_error(operation, error)),
        };
        let raw = match key.get_raw_value(name) {
            Ok(value) => value,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(registry_error(operation, error)),
        };

        match raw.vtype {
            REG_SZ => String::from_reg_value(&raw)
                .map(RegistryValue::String)
                .map(Some)
                .map_err(|error| registry_error(operation, error)),
            REG_BINARY => Ok(Some(RegistryValue::Binary(raw.bytes))),
            other => Err(AutostartError::Registry {
                operation,
                message: format!("unexpected registry value type {other:?}"),
            }),
        }
    }

    fn write_string(
        &self,
        key_path: &str,
        name: &str,
        value: &str,
        operation: &'static str,
    ) -> Result<(), AutostartError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey_with_flags(key_path, KEY_SET_VALUE | KEY_QUERY_VALUE)
            .map_err(|error| registry_error(operation, error))?;
        key.set_value(name, &value)
            .map_err(|error| registry_error(operation, error))
    }

    fn write_binary(
        &self,
        key_path: &str,
        name: &str,
        value: &[u8],
        operation: &'static str,
    ) -> Result<(), AutostartError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey_with_flags(key_path, KEY_SET_VALUE | KEY_QUERY_VALUE)
            .map_err(|error| registry_error(operation, error))?;
        key.set_raw_value(
            name,
            &RegValue {
                bytes: value.to_vec(),
                vtype: REG_BINARY,
            },
        )
        .map_err(|error| registry_error(operation, error))
    }

    fn delete_value(
        &self,
        key_path: &str,
        name: &str,
        operation: &'static str,
    ) -> Result<(), AutostartError> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey_with_flags(key_path, KEY_SET_VALUE | KEY_QUERY_VALUE) {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(registry_error(operation, error)),
        };
        match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(registry_error(operation, error)),
        }
    }

    fn write_value(
        &self,
        key_path: &str,
        name: &str,
        value: &RegistryValue,
        operation: &'static str,
    ) -> Result<(), AutostartError> {
        match value {
            RegistryValue::String(value) => self.write_string(key_path, name, value, operation),
            RegistryValue::Binary(value) => self.write_binary(key_path, name, value, operation),
        }
    }
}

impl StartupRegistry for WindowsStartupRegistry {
    fn read_run(&self, name: &str) -> Result<Option<RegistryValue>, AutostartError> {
        self.read_value(&self.run_key_path, name, "Run value read")
    }

    fn write_run(&self, name: &str, value: &RegistryValue) -> Result<(), AutostartError> {
        self.write_value(&self.run_key_path, name, value, "Run value write")
    }

    fn delete_run(&self, name: &str) -> Result<(), AutostartError> {
        self.delete_value(&self.run_key_path, name, "Run value removal")
    }

    fn read_startup_approved(&self, name: &str) -> Result<Option<RegistryValue>, AutostartError> {
        self.read_value(
            &self.startup_approved_key_path,
            name,
            "StartupApproved value read",
        )
    }

    fn write_startup_approved(
        &self,
        name: &str,
        value: &RegistryValue,
    ) -> Result<(), AutostartError> {
        self.write_value(
            &self.startup_approved_key_path,
            name,
            value,
            "StartupApproved value write",
        )
    }

    fn delete_startup_approved(&self, name: &str) -> Result<(), AutostartError> {
        self.delete_value(
            &self.startup_approved_key_path,
            name,
            "StartupApproved value removal",
        )
    }
}

pub fn set_start_at_login(enabled: bool) -> Result<(bool, StartupRegistryChange), AutostartError> {
    if cfg!(debug_assertions) {
        return Err(AutostartError::NonInstalledBuild(
            "debug builds may use only the isolated test registry backend".to_owned(),
        ));
    }

    let executable = installed_current_executable()?;
    let registry = WindowsStartupRegistry::live();
    let original = capture_owned_state(&registry)?;
    let effective = set_enabled_with_registry(&registry, &executable, enabled)?;
    Ok((effective, StartupRegistryChange { registry, original }))
}

pub fn reconcile_packaged_startup(
    persisted_start_at_login: bool,
) -> Result<StartupReconciliation, AutostartError> {
    if !persisted_start_at_login {
        return Ok(StartupReconciliation {
            outcome: ReconciliationOutcome::DisabledByApplication,
            effective_enabled: Some(false),
            run_state: None,
            approval_state: None,
            reason: None,
            change: None,
        });
    }
    if cfg!(debug_assertions) {
        return Ok(ineligible_reconciliation());
    }

    let executable = match installed_current_executable() {
        Ok(path) => path,
        Err(AutostartError::NonInstalledBuild(_)) => return Ok(ineligible_reconciliation()),
        Err(error) => return Err(error),
    };
    let registry = WindowsStartupRegistry::live();
    let original = capture_owned_state(&registry)?;
    let result = reconcile_with_registry(&registry, &executable, true)?;
    let change = result
        .mutated
        .then_some(StartupRegistryChange { registry, original });
    Ok(StartupReconciliation {
        outcome: result.outcome,
        effective_enabled: Some(result.effective_enabled),
        run_state: Some(result.run_state),
        approval_state: Some(result.approval_state),
        reason: result.reason,
        change,
    })
}

pub fn rollback_startup_change(change: StartupRegistryChange) -> Result<(), AutostartError> {
    restore_owned_state(&change.registry, &change.original)
}

pub fn rollback_reconciliation(
    reconciliation: StartupReconciliation,
) -> Result<(), AutostartError> {
    if let Some(change) = reconciliation.change {
        rollback_startup_change(change)?;
    }
    Ok(())
}

fn ineligible_reconciliation() -> StartupReconciliation {
    StartupReconciliation {
        outcome: ReconciliationOutcome::IneligibleExecutable,
        effective_enabled: None,
        run_state: None,
        approval_state: None,
        reason: Some("development and non-installed executables cannot own login startup"),
        change: None,
    }
}

fn set_enabled_with_registry(
    registry: &impl StartupRegistry,
    executable: &Path,
    enabled: bool,
) -> Result<bool, AutostartError> {
    let command = format_run_command(executable)?;
    let original = capture_owned_state(registry)?;
    let run_state = classify_run_registration(original.run.as_ref(), &command, executable);
    let approval_state = classify_startup_approval(original.approved.as_ref());
    if run_state == RunRegistrationState::Conflicting {
        return Err(AutostartError::Conflict(
            "the owned Run value targets a different or unsafe executable; resolve it explicitly before changing this setting"
                .to_owned(),
        ));
    }
    if approval_state == StartupApprovalState::Invalid {
        return Err(AutostartError::Conflict(
            "the owned StartupApproved value has an unsupported type or payload; resolve it explicitly before changing this setting"
                .to_owned(),
        ));
    }

    let operation = (|| {
        if !enabled {
            registry.delete_run(OWNED_VALUE_NAME)?;
            registry.delete_startup_approved(OWNED_VALUE_NAME)?;
            verify_disabled_registration(registry)?;
            return Ok(false);
        }

        registry.write_run(OWNED_VALUE_NAME, &RegistryValue::String(command.clone()))?;
        registry.write_startup_approved(
            OWNED_VALUE_NAME,
            &RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        )?;
        verify_enabled_registration(registry, &command)?;
        Ok(true)
    })();

    if let Err(error) = operation {
        return rollback_after_error(registry, &original, error);
    }
    operation
}

fn verify_disabled_registration(registry: &impl StartupRegistry) -> Result<(), AutostartError> {
    if registry.read_run(OWNED_VALUE_NAME)?.is_some() {
        return Err(AutostartError::Verification(
            "the owned Run value still exists after disabling".to_owned(),
        ));
    }
    if registry.read_startup_approved(OWNED_VALUE_NAME)?.is_some() {
        return Err(AutostartError::Verification(
            "the owned StartupApproved value still exists after disabling".to_owned(),
        ));
    }
    Ok(())
}

fn verify_enabled_registration(
    registry: &impl StartupRegistry,
    expected_command: &str,
) -> Result<(), AutostartError> {
    match registry.read_run(OWNED_VALUE_NAME)? {
        Some(RegistryValue::String(value)) if value == expected_command => {}
        Some(_) => {
            return Err(AutostartError::Verification(
                "the owned Run value did not round-trip as the exact REG_SZ command".to_owned(),
            ))
        }
        None => {
            return Err(AutostartError::Verification(
                "the owned Run value was missing after enabling".to_owned(),
            ))
        }
    }

    match registry.read_startup_approved(OWNED_VALUE_NAME)? {
        Some(RegistryValue::Binary(value)) if value == STARTUP_APPROVED_ENABLED => Ok(()),
        Some(_) => Err(AutostartError::Verification(
            "the owned StartupApproved value did not round-trip as enabled REG_BINARY".to_owned(),
        )),
        None => Err(AutostartError::Verification(
            "the owned StartupApproved value was missing after enabling".to_owned(),
        )),
    }
}

#[cfg(test)]
fn is_enabled_with_registry(
    registry: &impl StartupRegistry,
    executable: &Path,
) -> Result<bool, AutostartError> {
    let expected_command = format_run_command(executable)?;
    let run_matches = matches!(
        registry.read_run(OWNED_VALUE_NAME)?,
        Some(RegistryValue::String(value)) if value == expected_command
    );
    if !run_matches {
        return Ok(false);
    }
    Ok(startup_approved_allows(
        registry.read_startup_approved(OWNED_VALUE_NAME)?.as_ref(),
    ))
}

fn reconcile_with_registry(
    registry: &impl StartupRegistry,
    executable: &Path,
    persisted_start_at_login: bool,
) -> Result<RegistryReconciliation, AutostartError> {
    let expected_command = format_run_command(executable)?;
    let original = capture_owned_state(registry)?;
    let run_state = classify_run_registration(original.run.as_ref(), &expected_command, executable);
    let approval_state = classify_startup_approval(original.approved.as_ref());

    if !persisted_start_at_login {
        return Ok(registry_reconciliation(
            ReconciliationOutcome::DisabledByApplication,
            false,
            run_state,
            approval_state,
            None,
            false,
        ));
    }

    if run_state == RunRegistrationState::Conflicting {
        return Ok(registry_reconciliation(
            ReconciliationOutcome::Conflict,
            false,
            run_state,
            approval_state,
            Some("the owned Run value targets a different or unsafe executable"),
            false,
        ));
    }
    if approval_state == StartupApprovalState::Invalid {
        return Ok(registry_reconciliation(
            ReconciliationOutcome::Conflict,
            false,
            run_state,
            approval_state,
            Some("the owned StartupApproved value has an unsupported type or payload"),
            false,
        ));
    }

    match run_state {
        RunRegistrationState::Exact => {
            if approval_state == StartupApprovalState::Disabled {
                Ok(registry_reconciliation(
                    ReconciliationOutcome::ExternallyDisabled,
                    false,
                    run_state,
                    approval_state,
                    Some("Windows has disabled the owned startup registration"),
                    false,
                ))
            } else {
                Ok(registry_reconciliation(
                    ReconciliationOutcome::AlreadyCorrect,
                    true,
                    run_state,
                    approval_state,
                    None,
                    false,
                ))
            }
        }
        RunRegistrationState::Missing => {
            if approval_state == StartupApprovalState::Disabled {
                return Ok(registry_reconciliation(
                    ReconciliationOutcome::ExternallyDisabled,
                    false,
                    run_state,
                    approval_state,
                    Some("Windows has disabled the owned startup registration"),
                    false,
                ));
            }

            let operation = (|| {
                registry.write_run(
                    OWNED_VALUE_NAME,
                    &RegistryValue::String(expected_command.clone()),
                )?;
                registry.write_startup_approved(
                    OWNED_VALUE_NAME,
                    &RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
                )?;
                verify_enabled_registration(registry, &expected_command)
            })();
            if let Err(error) = operation {
                return rollback_after_error(registry, &original, error);
            }
            Ok(registry_reconciliation(
                ReconciliationOutcome::RecreatedMissingUpgradeValue,
                true,
                run_state,
                approval_state,
                None,
                true,
            ))
        }
        RunRegistrationState::LegacyExactTargetMalformed => {
            let operation = (|| {
                registry.write_run(
                    OWNED_VALUE_NAME,
                    &RegistryValue::String(expected_command.clone()),
                )?;
                if approval_state == StartupApprovalState::Missing {
                    registry.write_startup_approved(
                        OWNED_VALUE_NAME,
                        &RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
                    )?;
                }
                verify_repaired_registration(
                    registry,
                    &expected_command,
                    approval_state,
                    original.approved.as_ref(),
                )
            })();
            if let Err(error) = operation {
                return rollback_after_error(registry, &original, error);
            }
            let effective_enabled = approval_state != StartupApprovalState::Disabled;
            Ok(registry_reconciliation(
                ReconciliationOutcome::RepairedMalformedValue,
                effective_enabled,
                run_state,
                approval_state,
                (!effective_enabled)
                    .then_some("Windows has disabled the repaired startup registration"),
                true,
            ))
        }
        RunRegistrationState::Conflicting => unreachable!("conflicts return before mutation"),
    }
}

#[cfg(test)]
fn startup_approved_allows(value: Option<&RegistryValue>) -> bool {
    matches!(
        classify_startup_approval(value),
        StartupApprovalState::Missing | StartupApprovalState::Enabled
    )
}

fn classify_startup_approval(value: Option<&RegistryValue>) -> StartupApprovalState {
    match value {
        None => StartupApprovalState::Missing,
        Some(RegistryValue::Binary(bytes)) if bytes.as_slice() == STARTUP_APPROVED_ENABLED => {
            StartupApprovalState::Enabled
        }
        Some(RegistryValue::Binary(bytes)) if bytes.len() >= 12 && bytes.first() == Some(&3) => {
            StartupApprovalState::Disabled
        }
        Some(_) => StartupApprovalState::Invalid,
    }
}

fn classify_run_registration(
    value: Option<&RegistryValue>,
    expected_command: &str,
    executable: &Path,
) -> RunRegistrationState {
    match value {
        None => RunRegistrationState::Missing,
        Some(RegistryValue::String(value)) if value == expected_command => {
            RunRegistrationState::Exact
        }
        Some(RegistryValue::String(value))
            if registration_targets_executable(value, executable) =>
        {
            RunRegistrationState::LegacyExactTargetMalformed
        }
        Some(_) => RunRegistrationState::Conflicting,
    }
}

fn registry_reconciliation(
    outcome: ReconciliationOutcome,
    effective_enabled: bool,
    run_state: RunRegistrationState,
    approval_state: StartupApprovalState,
    reason: Option<&'static str>,
    mutated: bool,
) -> RegistryReconciliation {
    RegistryReconciliation {
        outcome,
        effective_enabled,
        run_state,
        approval_state,
        reason,
        mutated,
    }
}

fn verify_repaired_registration(
    registry: &impl StartupRegistry,
    expected_command: &str,
    approval_state: StartupApprovalState,
    original_approval: Option<&RegistryValue>,
) -> Result<(), AutostartError> {
    match registry.read_run(OWNED_VALUE_NAME)? {
        Some(RegistryValue::String(value)) if value == expected_command => {}
        _ => {
            return Err(AutostartError::Verification(
                "the repaired Run value did not round-trip exactly".to_owned(),
            ))
        }
    }

    let actual_approval = registry.read_startup_approved(OWNED_VALUE_NAME)?;
    let approval_matches = match approval_state {
        StartupApprovalState::Missing => {
            actual_approval == Some(RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()))
        }
        StartupApprovalState::Enabled | StartupApprovalState::Disabled => {
            actual_approval.as_ref() == original_approval
        }
        StartupApprovalState::Invalid => false,
    };
    if !approval_matches {
        return Err(AutostartError::Verification(
            "the StartupApproved value changed unexpectedly during repair".to_owned(),
        ));
    }
    Ok(())
}

fn capture_owned_state(
    registry: &impl StartupRegistry,
) -> Result<OwnedRegistryState, AutostartError> {
    Ok(OwnedRegistryState {
        run: registry.read_run(OWNED_VALUE_NAME)?,
        approved: registry.read_startup_approved(OWNED_VALUE_NAME)?,
    })
}

fn restore_owned_state(
    registry: &impl StartupRegistry,
    original: &OwnedRegistryState,
) -> Result<(), AutostartError> {
    match original.run.as_ref() {
        Some(value) => registry.write_run(OWNED_VALUE_NAME, value)?,
        None => registry.delete_run(OWNED_VALUE_NAME)?,
    }
    match original.approved.as_ref() {
        Some(value) => registry.write_startup_approved(OWNED_VALUE_NAME, value)?,
        None => registry.delete_startup_approved(OWNED_VALUE_NAME)?,
    }
    if capture_owned_state(registry)? != *original {
        return Err(AutostartError::Verification(
            "the exact original owned startup values were not restored".to_owned(),
        ));
    }
    Ok(())
}

fn rollback_after_error<T>(
    registry: &impl StartupRegistry,
    original: &OwnedRegistryState,
    error: AutostartError,
) -> Result<T, AutostartError> {
    if let Err(restore_error) = restore_owned_state(registry, original) {
        return Err(AutostartError::Verification(format!(
            "{error}; exact rollback also failed: {restore_error}"
        )));
    }
    Err(error)
}

fn format_run_command(executable: &Path) -> Result<String, AutostartError> {
    let value = executable.to_str().ok_or_else(|| {
        AutostartError::InvalidPath("the executable path is not valid Unicode".to_owned())
    })?;
    validate_executable_text(value)?;
    Ok(format!("\"{value}\""))
}

fn registration_targets_executable(value: &str, executable: &Path) -> bool {
    if value.contains(['\r', '\n', '\0']) || value.starts_with(char::is_whitespace) {
        return false;
    }

    let without_trailing_whitespace = value.trim_end_matches([' ', '\t']);
    let candidate = if let Some(quoted) = without_trailing_whitespace.strip_prefix('"') {
        let Some(inner) = quoted.strip_suffix('"') else {
            return false;
        };
        if inner.contains('"') {
            return false;
        }
        inner
    } else {
        if without_trailing_whitespace.contains('"') {
            return false;
        }
        without_trailing_whitespace
    };

    let Some(expected) = executable.to_str() else {
        return false;
    };
    windows_paths_equal(candidate, expected)
}

fn windows_paths_equal(left: &str, right: &str) -> bool {
    left.replace('/', "\\")
        .eq_ignore_ascii_case(&right.replace('/', "\\"))
}

fn installed_current_executable() -> Result<PathBuf, AutostartError> {
    let current = env::current_exe().map_err(|error| {
        AutostartError::InvalidPath(format!("cannot resolve the current executable: {error}"))
    })?;
    let canonical = dunce::canonicalize(&current).map_err(|error| {
        AutostartError::InvalidPath(format!("cannot normalize the current executable: {error}"))
    })?;
    let normalized = strip_verbatim_prefix(&canonical);
    validate_installed_location(&normalized)?;
    Ok(normalized)
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let value = path.to_string_lossy();
    if let Some(rest) = value.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    value
        .strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or_else(|| path.to_path_buf())
}

fn validate_installed_location(executable: &Path) -> Result<(), AutostartError> {
    let text = executable.to_str().ok_or_else(|| {
        AutostartError::InvalidPath("the executable path is not valid Unicode".to_owned())
    })?;
    validate_executable_text(text)?;
    if !executable.is_absolute() {
        return Err(AutostartError::InvalidPath(
            "the executable path is not absolute".to_owned(),
        ));
    }
    if !executable
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(EXECUTABLE_NAME))
    {
        return Err(AutostartError::NonInstalledBuild(format!(
            "the executable name must be {EXECUTABLE_NAME}"
        )));
    }
    if has_forbidden_build_component(executable) {
        return Err(AutostartError::NonInstalledBuild(
            "target, fixture, smoke, and temporary paths cannot own login startup".to_owned(),
        ));
    }

    let parent = executable.parent().ok_or_else(|| {
        AutostartError::InvalidPath("the executable has no parent directory".to_owned())
    })?;
    let has_nsis_uninstaller = parent.join("uninstall.exe").is_file();
    let is_program_files_install = [
        env::var_os("ProgramFiles"),
        env::var_os("ProgramFiles(x86)"),
    ]
    .into_iter()
    .flatten()
    .map(PathBuf::from)
    .any(|root| path_starts_with_case_insensitive(executable, &root));
    if !has_nsis_uninstaller && !is_program_files_install {
        return Err(AutostartError::NonInstalledBuild(
            "the executable is not in a recognized NSIS or MSI installation".to_owned(),
        ));
    }
    Ok(())
}

fn validate_executable_text(value: &str) -> Result<(), AutostartError> {
    if value.is_empty() {
        return Err(AutostartError::InvalidPath(
            "the executable path is empty".to_owned(),
        ));
    }
    if value.contains('"') {
        return Err(AutostartError::InvalidPath(
            "the executable path contains a quote".to_owned(),
        ));
    }
    if value.contains(['\r', '\n', '\0']) {
        return Err(AutostartError::InvalidPath(
            "the executable path contains a forbidden control character".to_owned(),
        ));
    }
    if value.trim() != value {
        return Err(AutostartError::InvalidPath(
            "the executable path contains leading or trailing whitespace".to_owned(),
        ));
    }
    Ok(())
}

fn has_forbidden_build_component(path: &Path) -> bool {
    if path.components().any(|component| match component {
        Component::Normal(value) => value.to_str().is_some_and(|value| {
            value.eq_ignore_ascii_case("target")
                || value.eq_ignore_ascii_case("debug")
                || value.eq_ignore_ascii_case("release")
                || value.eq_ignore_ascii_case("localcache")
                || value.eq_ignore_ascii_case("fixtures")
                || value.eq_ignore_ascii_case("fixture")
                || value.eq_ignore_ascii_case("tests")
                || value.eq_ignore_ascii_case("test")
                || value.to_ascii_lowercase().contains("smoke")
        }),
        _ => false,
    }) {
        return true;
    }

    dunce::canonicalize(env::temp_dir())
        .ok()
        .is_some_and(|temporary| path_starts_with_case_insensitive(path, &temporary))
}

fn path_starts_with_case_insensitive(path: &Path, root: &Path) -> bool {
    let Some(path) = path.to_str() else {
        return false;
    };
    let Some(root) = root.to_str() else {
        return false;
    };
    let normalized_path = path.replace('/', "\\");
    let normalized_root = root.replace('/', "\\");
    normalized_path.eq_ignore_ascii_case(&normalized_root)
        || normalized_path
            .get(normalized_root.len()..)
            .is_some_and(|suffix| {
                normalized_path[..normalized_root.len()].eq_ignore_ascii_case(&normalized_root)
                    && suffix.starts_with('\\')
            })
}

fn registry_error(operation: &'static str, error: io::Error) -> AutostartError {
    AutostartError::Registry {
        operation,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::BTreeMap};

    use super::*;

    #[derive(Default)]
    struct MemoryRegistry {
        run: RefCell<BTreeMap<String, RegistryValue>>,
        approved: RefCell<BTreeMap<String, RegistryValue>>,
        fail_approved_write: RefCell<bool>,
    }

    impl StartupRegistry for MemoryRegistry {
        fn read_run(&self, name: &str) -> Result<Option<RegistryValue>, AutostartError> {
            Ok(self.run.borrow().get(name).cloned())
        }

        fn write_run(&self, name: &str, value: &RegistryValue) -> Result<(), AutostartError> {
            self.run.borrow_mut().insert(name.to_owned(), value.clone());
            Ok(())
        }

        fn delete_run(&self, name: &str) -> Result<(), AutostartError> {
            self.run.borrow_mut().remove(name);
            Ok(())
        }

        fn read_startup_approved(
            &self,
            name: &str,
        ) -> Result<Option<RegistryValue>, AutostartError> {
            Ok(self.approved.borrow().get(name).cloned())
        }

        fn write_startup_approved(
            &self,
            name: &str,
            value: &RegistryValue,
        ) -> Result<(), AutostartError> {
            if *self.fail_approved_write.borrow() {
                return Err(AutostartError::Registry {
                    operation: "test StartupApproved write",
                    message: "injected failure".to_owned(),
                });
            }
            self.approved
                .borrow_mut()
                .insert(name.to_owned(), value.clone());
            Ok(())
        }

        fn delete_startup_approved(&self, name: &str) -> Result<(), AutostartError> {
            self.approved.borrow_mut().remove(name);
            Ok(())
        }
    }

    fn installed_path() -> &'static Path {
        Path::new(r"C:\Program Files\Agent Hotkeys\agent-hotkeys.exe")
    }

    #[test]
    fn path_with_spaces_becomes_one_exact_quoted_command() {
        assert_eq!(
            format_run_command(installed_path()).expect("format"),
            r#""C:\Program Files\Agent Hotkeys\agent-hotkeys.exe""#
        );
    }

    #[test]
    fn formatted_command_has_no_trailing_whitespace_or_arguments() {
        let command = format_run_command(installed_path()).expect("format");
        assert_eq!(command, command.trim());
        assert!(command.ends_with(".exe\""));
        assert_eq!(command.matches('"').count(), 2);
        assert!(!command.contains(['\r', '\n', '\0']));
        assert_eq!(
            command.split_whitespace().last(),
            Some("Hotkeys\\agent-hotkeys.exe\"")
        );
    }

    #[test]
    fn existing_correctly_quoted_value_is_accepted() {
        assert!(registration_targets_executable(
            r#""C:\Program Files\Agent Hotkeys\agent-hotkeys.exe""#,
            installed_path()
        ));
    }

    #[test]
    fn legacy_unquoted_value_with_trailing_space_is_repairable() {
        assert!(registration_targets_executable(
            "C:\\Program Files\\Agent Hotkeys\\agent-hotkeys.exe ",
            installed_path()
        ));
    }

    #[test]
    fn migration_rejects_another_executable_and_arguments() {
        assert!(!registration_targets_executable(
            "C:\\Elsewhere\\agent-hotkeys.exe ",
            installed_path()
        ));
        assert!(!registration_targets_executable(
            "C:\\Program Files\\Agent Hotkeys\\agent-hotkeys.exe --hidden",
            installed_path()
        ));
    }

    #[test]
    fn formatter_and_matcher_reject_forbidden_characters() {
        for value in [
            "C:\\Apps\\bad\"name.exe",
            "C:\\Apps\\bad\rname.exe",
            "C:\\Apps\\bad\nname.exe",
            "C:\\Apps\\bad\0name.exe",
        ] {
            assert!(format_run_command(Path::new(value)).is_err());
            assert!(!registration_targets_executable(value, installed_path()));
        }
        assert!(!registration_targets_executable(
            r#""C:\Program "Files\Agent Hotkeys\agent-hotkeys.exe""#,
            installed_path()
        ));
    }

    #[test]
    fn windows_path_comparison_is_case_insensitive_and_separator_tolerant() {
        assert!(windows_paths_equal(
            r"c:/program files/AGENT HOTKEYS/agent-hotkeys.exe",
            r"C:\Program Files\Agent Hotkeys\agent-hotkeys.exe"
        ));
    }

    #[test]
    fn disabling_absent_owned_values_is_idempotent() {
        let registry = MemoryRegistry::default();
        assert!(!set_enabled_with_registry(&registry, installed_path(), false).expect("disable"));
        assert!(!set_enabled_with_registry(&registry, installed_path(), false).expect("disable"));
    }

    #[test]
    fn unrelated_values_are_never_selected_or_removed() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            "Unrelated".to_owned(),
            RegistryValue::String("C:\\Other\\app.exe".to_owned()),
        );
        registry.approved.borrow_mut().insert(
            "Unrelated".to_owned(),
            RegistryValue::Binary(vec![3, 0, 0, 0]),
        );

        set_enabled_with_registry(&registry, installed_path(), true).expect("enable");
        set_enabled_with_registry(&registry, installed_path(), false).expect("disable");

        assert!(registry.run.borrow().contains_key("Unrelated"));
        assert!(registry.approved.borrow().contains_key("Unrelated"));
    }

    #[test]
    fn persisted_false_ignores_orphan_approval_without_mutation() {
        let registry = MemoryRegistry::default();
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );
        let before = capture_owned_state(&registry).expect("before");

        let result =
            reconcile_with_registry(&registry, installed_path(), false).expect("reconcile");

        assert_eq!(result.outcome, ReconciliationOutcome::DisabledByApplication);
        assert!(!result.effective_enabled);
        assert!(!result.mutated);
        assert_eq!(capture_owned_state(&registry).expect("after"), before);
    }

    #[test]
    fn missing_upgrade_registration_is_recreated_with_missing_approval() {
        let registry = MemoryRegistry::default();

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(
            result.outcome,
            ReconciliationOutcome::RecreatedMissingUpgradeValue
        );
        assert!(result.effective_enabled);
        assert!(result.mutated);
        verify_enabled_registration(
            &registry,
            &format_run_command(installed_path()).expect("format"),
        )
        .expect("verified registration");
    }

    #[test]
    fn missing_upgrade_registration_is_recreated_with_enabled_approval() {
        let registry = MemoryRegistry::default();
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(
            result.outcome,
            ReconciliationOutcome::RecreatedMissingUpgradeValue
        );
        assert!(result.effective_enabled);
        verify_enabled_registration(
            &registry,
            &format_run_command(installed_path()).expect("format"),
        )
        .expect("verified registration");
    }

    #[test]
    fn disabled_approval_blocks_missing_registration_recreation() {
        let registry = MemoryRegistry::default();
        let disabled = RegistryValue::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        registry
            .approved
            .borrow_mut()
            .insert(OWNED_VALUE_NAME.to_owned(), disabled.clone());

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(result.outcome, ReconciliationOutcome::ExternallyDisabled);
        assert!(!result.effective_enabled);
        assert!(!result.mutated);
        assert!(!registry.run.borrow().contains_key(OWNED_VALUE_NAME));
        assert_eq!(
            registry.approved.borrow().get(OWNED_VALUE_NAME),
            Some(&disabled)
        );
    }

    #[test]
    fn conflicting_registration_is_preserved_exactly() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(r#""C:\LocalCache\agent-hotkeys.exe" --hidden"#.to_owned()),
        );
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );
        let before = capture_owned_state(&registry).expect("before");

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(result.outcome, ReconciliationOutcome::Conflict);
        assert!(!result.effective_enabled);
        assert_eq!(capture_owned_state(&registry).expect("after"), before);
    }

    #[test]
    fn settings_actions_reject_and_preserve_conflicting_registration() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(r#""C:\Other\agent-hotkeys.exe" --hidden"#.to_owned()),
        );
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );
        let before = capture_owned_state(&registry).expect("before");

        for enabled in [true, false] {
            assert!(matches!(
                set_enabled_with_registry(&registry, installed_path(), enabled),
                Err(AutostartError::Conflict(_))
            ));
            assert_eq!(capture_owned_state(&registry).expect("after"), before);
        }
    }

    #[test]
    fn settings_actions_reject_and_preserve_invalid_approval() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(format_run_command(installed_path()).expect("format")),
        );
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String("invalid".to_owned()),
        );
        let before = capture_owned_state(&registry).expect("before");

        assert!(matches!(
            set_enabled_with_registry(&registry, installed_path(), true),
            Err(AutostartError::Conflict(_))
        ));
        assert_eq!(capture_owned_state(&registry).expect("after"), before);
    }

    #[test]
    fn enabling_rolls_back_owned_values_after_partial_failure() {
        let registry = MemoryRegistry::default();
        *registry.fail_approved_write.borrow_mut() = true;

        assert!(set_enabled_with_registry(&registry, installed_path(), true).is_err());
        assert!(!registry.run.borrow().contains_key(OWNED_VALUE_NAME));
        assert!(!registry.approved.borrow().contains_key(OWNED_VALUE_NAME));
    }

    #[test]
    fn missing_upgrade_repair_rolls_back_after_partial_failure() {
        let registry = MemoryRegistry::default();
        *registry.fail_approved_write.borrow_mut() = true;

        assert!(reconcile_with_registry(&registry, installed_path(), true).is_err());
        assert!(!registry.run.borrow().contains_key(OWNED_VALUE_NAME));
        assert!(!registry.approved.borrow().contains_key(OWNED_VALUE_NAME));
    }

    #[test]
    fn repeated_enable_disable_cycles_leave_only_exact_owned_state() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            "Unrelated".to_owned(),
            RegistryValue::String(r#""C:\Other\tool.exe""#.to_owned()),
        );
        let unrelated = capture_owned_state(&registry).expect("owned state");

        for _ in 0..3 {
            assert!(set_enabled_with_registry(&registry, installed_path(), true).expect("enable"));
            verify_enabled_registration(
                &registry,
                &format_run_command(installed_path()).expect("format"),
            )
            .expect("verified enabled");
            assert!(
                !set_enabled_with_registry(&registry, installed_path(), false).expect("disable")
            );
            verify_disabled_registration(&registry).expect("verified disabled");
        }

        assert_eq!(
            capture_owned_state(&registry).expect("owned after"),
            unrelated
        );
        assert_eq!(
            registry.run.borrow().get("Unrelated"),
            Some(&RegistryValue::String(r#""C:\Other\tool.exe""#.to_owned()))
        );
    }

    #[test]
    fn disabled_startup_approval_blocks_registration_and_reconciliation() {
        let registry = MemoryRegistry::default();
        let command = format_run_command(installed_path()).expect("format");
        registry
            .run
            .borrow_mut()
            .insert(OWNED_VALUE_NAME.to_owned(), RegistryValue::String(command));
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]),
        );

        assert!(!is_enabled_with_registry(&registry, installed_path()).expect("enabled check"));
        assert_eq!(
            reconcile_with_registry(&registry, installed_path(), true)
                .expect("reconcile")
                .outcome,
            ReconciliationOutcome::ExternallyDisabled
        );
    }

    #[test]
    fn enabled_check_requires_the_exact_run_target() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(
                "C:\\Program Files\\Agent Hotkeys\\agent-hotkeys.exe ".to_owned(),
            ),
        );
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );
        assert!(!is_enabled_with_registry(&registry, installed_path()).expect("legacy check"));

        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(format_run_command(installed_path()).expect("format")),
        );
        assert!(is_enabled_with_registry(&registry, installed_path()).expect("exact check"));
    }

    #[test]
    fn reconciliation_repairs_only_the_exact_legacy_target() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(
                "C:\\Program Files\\Agent Hotkeys\\agent-hotkeys.exe ".to_owned(),
            ),
        );
        registry.approved.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
        );

        assert_eq!(
            reconcile_with_registry(&registry, installed_path(), true)
                .expect("reconcile")
                .outcome,
            ReconciliationOutcome::RepairedMalformedValue
        );
        assert_eq!(
            registry.run.borrow().get(OWNED_VALUE_NAME),
            Some(&RegistryValue::String(
                format_run_command(installed_path()).expect("format")
            ))
        );
    }

    #[test]
    fn malformed_exact_target_is_repaired_without_reenabling_windows_disabled_state() {
        let registry = MemoryRegistry::default();
        let disabled = RegistryValue::Binary(vec![3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(
                "C:\\Program Files\\Agent Hotkeys\\agent-hotkeys.exe ".to_owned(),
            ),
        );
        registry
            .approved
            .borrow_mut()
            .insert(OWNED_VALUE_NAME.to_owned(), disabled.clone());

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(
            result.outcome,
            ReconciliationOutcome::RepairedMalformedValue
        );
        assert!(!result.effective_enabled);
        assert_eq!(
            registry.run.borrow().get(OWNED_VALUE_NAME),
            Some(&RegistryValue::String(
                format_run_command(installed_path()).expect("format")
            ))
        );
        assert_eq!(
            registry.approved.borrow().get(OWNED_VALUE_NAME),
            Some(&disabled)
        );
    }

    #[test]
    fn exact_registration_with_missing_approval_is_enabled_without_mutation() {
        let registry = MemoryRegistry::default();
        registry.run.borrow_mut().insert(
            OWNED_VALUE_NAME.to_owned(),
            RegistryValue::String(format_run_command(installed_path()).expect("format")),
        );
        let before = capture_owned_state(&registry).expect("before");

        let result = reconcile_with_registry(&registry, installed_path(), true).expect("reconcile");

        assert_eq!(result.outcome, ReconciliationOutcome::AlreadyCorrect);
        assert!(result.effective_enabled);
        assert!(!result.mutated);
        assert_eq!(capture_owned_state(&registry).expect("after"), before);
    }

    #[test]
    fn forbidden_build_and_test_locations_are_ineligible() {
        for path in [
            r"C:\Project\target\release\agent-hotkeys.exe",
            r"C:\Project\debug\agent-hotkeys.exe",
            r"C:\Project\release\agent-hotkeys.exe",
            r"C:\Project\LocalCache\agent-hotkeys.exe",
            r"C:\Project\fixtures\agent-hotkeys.exe",
            r"C:\Project\tests\agent-hotkeys.exe",
            r"C:\Project\smoke-output\agent-hotkeys.exe",
        ] {
            assert!(has_forbidden_build_component(Path::new(path)), "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn isolated_hkcu_backend_round_trips_without_touching_live_startup_keys() {
        if env::var_os("AGENT_HOTKEYS_ISOLATED_REGISTRY_TEST").as_deref()
            != Some(std::ffi::OsStr::new("1"))
        {
            return;
        }

        let test_id = uuid::Uuid::new_v4();
        let base = format!(r"Software\Nobodyworld\AgentHotkeys\Tests\{test_id}");
        let registry = WindowsStartupRegistry::isolated(
            format!(r"{base}\Run"),
            format!(r"{base}\StartupApproved"),
        );
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        let result = (|| {
            let enabled = set_enabled_with_registry(&registry, installed_path(), true)?;
            if !enabled {
                return Err(AutostartError::Verification(
                    "isolated enable returned false".to_owned(),
                ));
            }
            let disabled = set_enabled_with_registry(&registry, installed_path(), false)?;
            if disabled {
                return Err(AutostartError::Verification(
                    "isolated disable returned true".to_owned(),
                ));
            }
            Ok::<(), AutostartError>(())
        })();

        let cleanup = hkcu.delete_subkey_all(&base);
        result.expect("isolated registry lifecycle");
        cleanup.expect("isolated registry cleanup");
    }
}
