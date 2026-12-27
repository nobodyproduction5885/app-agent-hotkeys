use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Component, Path, PathBuf},
};

use url::Url;

use crate::{
    error::{AppError, AppResult},
    manifest::expand_template,
};

#[derive(Debug, Clone)]
pub enum OpenTarget {
    Url(String),
    Path(PathBuf),
}

pub fn resolve_working_directory(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<PathBuf> {
    let expanded = expand_template(value, project_root, manifest_directory)?;
    let candidate = if Path::new(&expanded).is_absolute() {
        PathBuf::from(expanded)
    } else {
        project_root.join(expanded)
    };
    let canonical = candidate.canonicalize()?;
    ensure_within_project(&canonical, project_root)?;
    if !canonical.is_dir() {
        return Err(AppError::Configuration(
            "configured working directory is not a directory".into(),
        ));
    }
    Ok(canonical)
}

pub fn resolve_program(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<OsString> {
    let expanded = expand_template(value, project_root, manifest_directory)?;
    let path = Path::new(&expanded);

    if path.is_absolute() {
        if !path.is_file() {
            return Err(AppError::ExecutableUnavailable(expanded));
        }
        return Ok(path.as_os_str().to_owned());
    }

    if expanded.contains('/') || expanded.contains('\\') {
        let candidate = project_root.join(path).canonicalize()?;
        ensure_within_project(&candidate, project_root)?;
        if !candidate.is_file() {
            return Err(AppError::ExecutableUnavailable(
                candidate.to_string_lossy().into_owned(),
            ));
        }
        return Ok(candidate.into_os_string());
    }

    which::which(&expanded)
        .map(PathBuf::into_os_string)
        .map_err(|_| AppError::ExecutableUnavailable(expanded))
}

pub fn resolve_arguments(
    values: &[String],
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<Vec<String>> {
    values
        .iter()
        .map(|value| expand_template(value, project_root, manifest_directory))
        .collect()
}

pub fn resolve_environment(
    values: &BTreeMap<String, String>,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<BTreeMap<String, String>> {
    values
        .iter()
        .map(|(name, value)| {
            Ok((
                name.clone(),
                expand_template(value, project_root, manifest_directory)?,
            ))
        })
        .collect()
}

pub fn resolve_open_target(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<OpenTarget> {
    let expanded = expand_template(value, project_root, manifest_directory)?;
    if let Ok(url) = Url::parse(&expanded) {
        if matches!(url.scheme(), "http" | "https") {
            return Ok(OpenTarget::Url(expanded));
        }
        return Err(AppError::Configuration(
            "only http and https URLs can be opened".into(),
        ));
    }

    let candidate = if Path::new(&expanded).is_absolute() {
        PathBuf::from(expanded)
    } else {
        project_root.join(expanded)
    };
    let canonical = candidate.canonicalize()?;
    ensure_within_project(&canonical, project_root)?;
    Ok(OpenTarget::Path(canonical))
}

pub fn resolve_asserted_file(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<PathBuf> {
    let expanded = expand_template(value, project_root, manifest_directory)?;
    let candidate = if Path::new(&expanded).is_absolute() {
        PathBuf::from(expanded)
    } else {
        project_root.join(expanded)
    };
    let normalized = normalize_lexical(&candidate)?;
    let mut existing_ancestor = normalized.as_path();
    while !existing_ancestor.exists() {
        existing_ancestor = existing_ancestor
            .parent()
            .ok_or_else(|| AppError::PathOutsideProject(normalized.clone()))?;
    }

    let canonical_ancestor = existing_ancestor.canonicalize()?;
    ensure_within_project(&canonical_ancestor, project_root)?;
    let unresolved_suffix = normalized
        .strip_prefix(existing_ancestor)
        .map_err(|_| AppError::PathOutsideProject(normalized.clone()))?;
    let resolved = if unresolved_suffix.as_os_str().is_empty() {
        canonical_ancestor
    } else {
        canonical_ancestor.join(unresolved_suffix)
    };
    ensure_within_project(&resolved, project_root)?;
    Ok(resolved)
}

pub fn ensure_within_project(candidate: &Path, project_root: &Path) -> AppResult<()> {
    let canonical_root = project_root.canonicalize()?;
    if candidate.starts_with(&canonical_root) {
        Ok(())
    } else {
        Err(AppError::PathOutsideProject(candidate.to_path_buf()))
    }
}

fn normalize_lexical(path: &Path) -> AppResult<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(AppError::PathOutsideProject(path.to_path_buf()));
                }
            }
            Component::Normal(value) => normalized.push(value),
        }
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_working_directory_escape() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("project");
        std::fs::create_dir_all(&root).expect("project");
        assert!(resolve_working_directory("..", &root, &root).is_err());
    }

    #[test]
    fn resolves_project_relative_assertion() {
        let root = tempfile::tempdir().expect("root");
        let path = resolve_asserted_file("dist/app.exe", root.path(), root.path()).expect("path");
        assert!(path.starts_with(root.path().canonicalize().expect("canonical root")));
        assert!(path.ends_with("dist/app.exe"));
    }

    #[test]
    fn preserves_existing_asserted_file_path() {
        let root = tempfile::tempdir().expect("root");
        let expected = root.path().join("dist/app.exe");
        std::fs::create_dir_all(expected.parent().expect("parent")).expect("dist");
        std::fs::write(&expected, b"artifact").expect("artifact");

        let path = resolve_asserted_file("dist/app.exe", root.path(), root.path()).expect("path");
        assert_eq!(path, expected.canonicalize().expect("canonical artifact"));
    }

    #[test]
    fn rejects_asserted_file_traversal() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("project");
        std::fs::create_dir_all(&root).expect("project");
        let error = resolve_asserted_file("../outside.txt", &root, &root).expect_err("escape");
        assert!(matches!(error, AppError::PathOutsideProject(_)));
    }

    #[test]
    fn rejects_absolute_asserted_file_outside_project() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("project");
        let outside = parent.path().join("outside.txt");
        std::fs::create_dir_all(&root).expect("project");
        let error = resolve_asserted_file(&outside.to_string_lossy(), &root, &root)
            .expect_err("outside path");
        assert!(matches!(error, AppError::PathOutsideProject(_)));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_directory_symlink_escape() {
        use std::os::windows::fs::symlink_dir;

        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("project");
        let outside = parent.path().join("outside");
        let link = root.join("escape");
        std::fs::create_dir_all(&root).expect("project");
        std::fs::create_dir_all(&outside).expect("outside");
        if let Err(error) = symlink_dir(&outside, &link) {
            if error.raw_os_error() == Some(1314) {
                eprintln!(
                    "SKIP: directory symlink creation requires Windows Developer Mode or privilege"
                );
                return;
            }
            panic!("directory symlink: {error}");
        }

        let error =
            resolve_asserted_file("escape/output.txt", &root, &root).expect_err("symlink escape");
        assert!(matches!(error, AppError::PathOutsideProject(_)));
        std::fs::remove_dir(&link).expect("remove symlink");
    }

    #[cfg(windows)]
    #[test]
    fn rejects_directory_junction_escape() {
        let parent = tempfile::tempdir().expect("parent");
        let root = parent.path().join("project");
        let outside = parent.path().join("outside");
        let junction = root.join("escape");
        std::fs::create_dir_all(&root).expect("project");
        std::fs::create_dir_all(&outside).expect("outside");
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .status()
            .expect("create junction");
        assert!(status.success(), "mklink failed with {status}");

        let error =
            resolve_asserted_file("escape/output.txt", &root, &root).expect_err("junction escape");
        assert!(matches!(error, AppError::PathOutsideProject(_)));
        std::fs::remove_dir(&junction).expect("remove junction");
    }

    #[test]
    fn accepts_https_open_target() {
        let root = tempfile::tempdir().expect("root");
        let target =
            resolve_open_target("https://localhost:3100", root.path(), root.path()).expect("url");
        assert!(matches!(target, OpenTarget::Url(_)));
    }
}
