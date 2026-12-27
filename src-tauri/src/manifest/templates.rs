use std::path::Path;

use crate::error::{AppError, AppResult};

const MAX_EXPANDED_BYTES: usize = 65_536;
const MAX_REFERENCES: usize = 200;

fn configuration(message: impl Into<String>) -> AppError {
    AppError::Configuration(message.into())
}

fn append_bounded(output: &mut String, text: &str) -> AppResult<()> {
    if text.contains('\0') {
        return Err(configuration("template values cannot contain NUL"));
    }
    if output.len().saturating_add(text.len()) > MAX_EXPANDED_BYTES {
        return Err(configuration(
            "expanded template exceeds the 65536-byte limit",
        ));
    }
    output.push_str(text);
    Ok(())
}

pub(super) fn expand(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
) -> AppResult<String> {
    expand_with(value, project_root, manifest_directory, |name| {
        std::env::var(name).ok()
    })
}

fn expand_with(
    value: &str,
    project_root: &Path,
    manifest_directory: &Path,
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> AppResult<String> {
    if value.len() > MAX_EXPANDED_BYTES {
        return Err(configuration("template exceeds the 65536-byte limit"));
    }
    let mut output = String::new();
    let mut remaining = value;
    let mut references = 0;
    // Only scan the original template. Inserted values are never rescanned as code.
    while let Some(start) = remaining.find("${") {
        append_bounded(&mut output, &remaining[..start])?;
        let expression = &remaining[start + 2..];
        let end = expression
            .find('}')
            .ok_or_else(|| configuration("unterminated template expression"))?;
        references += 1;
        if references > MAX_REFERENCES {
            return Err(configuration("template contains more than 200 references"));
        }
        let name = &expression[..end];
        let replacement = match name {
            "project.root" => project_root.to_string_lossy().into_owned(),
            "manifest.directory" => manifest_directory.to_string_lossy().into_owned(),
            _ => {
                let variable = name
                    .strip_prefix("env.")
                    .ok_or_else(|| configuration("unsupported template expression"))?;
                let mut chars = variable.chars();
                if !chars
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    return Err(configuration(
                        "invalid environment variable name in template",
                    ));
                }
                let replacement = lookup(variable).ok_or_else(|| {
                    configuration(format!(
                        "required environment variable '{variable}' is not defined"
                    ))
                })?;
                if replacement.contains("${") {
                    // Never echo the value: it may contain credentials or a large expansion.
                    return Err(configuration(
                        "nested template expressions in environment values are not supported",
                    ));
                }
                replacement
            }
        };
        append_bounded(&mut output, &replacement)?;
        remaining = &expression[end + 1..];
    }
    append_bounded(&mut output, remaining)?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand_test(value: &str, lookup: impl FnMut(&str) -> Option<String>) -> AppResult<String> {
        expand_with(value, Path::new("/project"), Path::new("/manifest"), lookup)
    }

    #[test]
    fn expands_all_supported_references_once() {
        let value = expand_test(
            "${project.root}/${env.NAME}/${manifest.directory}/${env.NAME}",
            |_| Some("demo".into()),
        )
        .expect("expanded");
        assert_eq!(value, "/project/demo//manifest/demo");
    }

    #[test]
    fn self_and_mutual_references_fail_without_recursive_lookup() {
        for replacement in ["${env.A}", "${env.B}", "prefix${project.root}"] {
            let mut lookups = 0;
            let error = expand_test("${env.A}", |_| {
                lookups += 1;
                Some(replacement.into())
            })
            .expect_err("nested reference");
            assert_eq!(lookups, 1);
            assert!(!error.to_string().contains(replacement));
        }
    }

    #[test]
    fn rejects_unsupported_unterminated_and_invalid_expressions() {
        for value in ["${unknown}", "${env.A", "${env.}", "${env.1TOKEN}"] {
            assert!(expand_test(value, |_| Some("value".into())).is_err());
        }
    }

    #[test]
    fn missing_variable_has_an_actionable_name_but_not_a_value() {
        let error = expand_test("${env.A}", |_| None).expect_err("missing");
        assert!(error
            .to_string()
            .contains("required environment variable 'A' is not defined"));
    }

    #[test]
    fn input_output_and_reference_counts_are_bounded() {
        assert!(expand_test(&"x".repeat(MAX_EXPANDED_BYTES + 1), |_| None).is_err());
        assert!(expand_test("prefix${env.A}", |_| Some("x".repeat(MAX_EXPANDED_BYTES))).is_err());
        assert!(
            expand_test(&"${env.A}".repeat(MAX_REFERENCES + 1), |_| Some(
                String::new()
            ))
            .is_err()
        );
    }

    #[test]
    fn literal_unicode_empty_values_and_dollar_signs_are_preserved() {
        assert_eq!(
            expand_test("λ $HOME ${env.A}", |_| Some(String::new())).expect("literal"),
            "λ $HOME "
        );
    }

    #[test]
    fn nul_is_rejected_without_disclosing_environment_values() {
        let error = expand_test("${env.A}", |_| Some("private\0value".into())).expect_err("NUL");
        assert!(!error.to_string().contains("private"));
    }
}
