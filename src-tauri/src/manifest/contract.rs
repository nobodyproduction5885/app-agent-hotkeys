//! Validate raw fields before serde can discard them, then enforce policy on every graph edge.
use serde_yaml::{Mapping, Value};

use super::{ActionKind, Manifest};
use crate::error::{AppError, AppResult};

const COMMON_FIELDS: &[&str] = &[
    "title",
    "description",
    "aliases",
    "tags",
    "shortcut",
    "agent_safe",
    "confirmation_required",
    "type",
];
const COMMAND_FIELDS: &[&str] = &[
    "program",
    "args",
    "working_directory",
    "mode",
    "timeout_seconds",
    "startup_grace_seconds",
    "env",
    "success",
];

fn invalid(message: impl Into<String>) -> AppError {
    AppError::ManifestValidation(message.into())
}

fn mapping<'a>(value: &'a Value, location: &str) -> AppResult<&'a Mapping> {
    value
        .as_mapping()
        .ok_or_else(|| invalid(format!("{location} must be a mapping")))
}

fn field<'a>(map: &'a Mapping, name: &str) -> Option<&'a Value> {
    map.get(Value::String(name.to_owned()))
}

fn check_fields(map: &Mapping, allowed: &[&str], location: &str) -> AppResult<()> {
    for key in map.keys() {
        let key = key
            .as_str()
            .ok_or_else(|| invalid(format!("{location} contains a non-string field name")))?;
        if !allowed.contains(&key) {
            // Report field names, never field values (which can contain sensitive data).
            return Err(invalid(format!("unknown field '{key}' in {location}")));
        }
    }
    Ok(())
}

pub(super) fn validate_document(raw: &str) -> AppResult<()> {
    let document: Value = serde_yaml::from_str(raw)?;
    let root = mapping(&document, "manifest")?;
    check_fields(root, &["version", "project", "actions"], "manifest")?;
    if let Some(project) = field(root, "project") {
        check_fields(mapping(project, "project")?, &["id", "title"], "project")?;
    }
    if let Some(actions) = field(root, "actions") {
        for (id, value) in mapping(actions, "actions")? {
            let id = id
                .as_str()
                .ok_or_else(|| invalid("action IDs must be strings"))?;
            let location = format!("action '{id}'");
            let action = mapping(value, &location)?;
            let mut allowed = COMMON_FIELDS.to_vec();
            match field(action, "type").and_then(Value::as_str) {
                Some("command") => allowed.extend_from_slice(COMMAND_FIELDS),
                Some("open") => allowed.push("target"),
                Some("sequence") => allowed.push("steps"),
                _ => return Err(invalid(format!("{location} needs a supported action type"))),
            }
            check_fields(action, &allowed, &location)?;
            if let Some(success) = field(action, "success").filter(|value| !value.is_null()) {
                let location = format!("{location}.success");
                check_fields(
                    mapping(success, &location)?,
                    &["exit_codes", "files_exist", "stdout_contains"],
                    &location,
                )?;
            }
        }
    }
    // Required fields and value types are still checked by the original typed parser.
    // Parse the original text there, not this Value: retain duplicate-field/ID rejection.
    Ok(())
}

pub(super) fn validate_sequence_policy(manifest: &Manifest) -> AppResult<()> {
    // Checking every edge makes policy monotone through arbitrary nesting. No execution
    // can start while any sequence claims weaker restrictions than one of its children.
    for (id, parent) in &manifest.actions {
        if let ActionKind::Sequence { steps } = &parent.kind {
            for step in steps {
                let child = manifest.actions.get(step).ok_or_else(|| {
                    invalid(format!(
                        "sequence '{id}' references unknown action '{step}'"
                    ))
                })?;
                if parent.agent_safe && !child.agent_safe {
                    return Err(invalid(format!(
                        "sequence '{id}' cannot be agent_safe because child '{step}' is human-only"
                    )));
                }
                if child.confirmation_required && !parent.confirmation_required {
                    return Err(invalid(format!(
                        "sequence '{id}' must require confirmation because child '{step}' requires it"
                    )));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{load_manifest, validate_manifest, MANIFEST_FILE_NAME};

    const VALID: &str = "version: 1\nproject: {id: demo, title: Demo}\nactions:\n  test:\n    title: Test\n    type: command\n    program: echo\n    agent_safe: true\n    success: {stdout_contains: [PASS]}\n";

    fn load(raw: &str) -> AppResult<crate::manifest::LoadedManifest> {
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join(MANIFEST_FILE_NAME);
        std::fs::write(&path, raw).expect("fixture");
        load_manifest(&path)
    }

    #[test]
    fn valid_document_reaches_the_typed_loader() {
        load(VALID).expect("valid manifest");
    }

    #[test]
    fn unknown_root_project_and_action_fields_are_rejected() {
        for raw in [
            format!("{VALID}\nextra: ignored\n"),
            VALID.replace("title: Demo", "title: Demo, description: ignored"),
            VALID.replace(
                "agent_safe: true",
                "agent_safe: true\n    confirmation_requred: true",
            ),
            VALID.replace("program: echo", "program: echo\n    environment: {}"),
        ] {
            assert!(load(&raw)
                .expect_err("unknown field")
                .to_string()
                .contains("unknown field"));
        }
    }

    #[test]
    fn misspelled_success_rule_is_not_silently_dropped() {
        let raw = VALID.replace("stdout_contains", "output_contains");
        assert!(load(&raw)
            .expect_err("unknown rule")
            .to_string()
            .contains("output_contains"));
    }

    #[test]
    fn fields_from_another_action_kind_are_rejected() {
        let raw = "version: 1\nproject: {id: demo, title: Demo}\nactions:\n  open:\n    title: Open\n    type: open\n    target: .\n    program: ignored\n";
        assert!(load(raw)
            .expect_err("wrong action field")
            .to_string()
            .contains("program"));
    }

    #[test]
    fn duplicate_action_ids_and_required_fields_still_fail() {
        assert!(load(&format!(
            "{VALID}  test:\n    title: Other\n    type: open\n    target: .\n"
        ))
        .is_err());
        assert!(load(&VALID.replace("    program: echo\n", "")).is_err());
    }

    fn nested() -> Manifest {
        serde_yaml::from_str("version: 1\nproject: {id: demo, title: Demo}\nactions:\n  outer:\n    title: Outer\n    type: sequence\n    steps: [inner]\n    agent_safe: true\n  inner:\n    title: Inner\n    type: sequence\n    steps: [leaf]\n    agent_safe: true\n  leaf:\n    title: Leaf\n    type: command\n    program: echo\n    agent_safe: true\n").expect("nested fixture")
    }

    #[test]
    fn nested_human_only_child_cannot_be_laundered_through_an_agent_sequence() {
        let mut manifest = nested();
        manifest.actions.get_mut("leaf").expect("leaf").agent_safe = false;
        assert!(validate_manifest(&manifest)
            .expect_err("nested policy")
            .to_string()
            .contains("human-only"));
    }

    #[test]
    fn nested_confirmation_requirement_must_reach_the_root() {
        let mut manifest = nested();
        manifest
            .actions
            .get_mut("leaf")
            .expect("leaf")
            .confirmation_required = true;
        assert!(validate_manifest(&manifest).is_err());
        manifest
            .actions
            .get_mut("inner")
            .expect("inner")
            .confirmation_required = true;
        assert!(validate_manifest(&manifest).is_err());
        manifest
            .actions
            .get_mut("outer")
            .expect("outer")
            .confirmation_required = true;
        validate_manifest(&manifest).expect("policy carried to root");
    }

    #[test]
    fn stricter_parent_policy_is_allowed() {
        let mut manifest = nested();
        manifest.actions.get_mut("outer").expect("outer").agent_safe = false;
        manifest
            .actions
            .get_mut("outer")
            .expect("outer")
            .confirmation_required = true;
        validate_manifest(&manifest).expect("stricter policy");
    }

    #[test]
    fn allowed_action_fields_match_the_bundled_schema() {
        use std::collections::BTreeSet;
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../schemas/action-manifest.schema.json"))
                .expect("schema");
        for (definition, extra) in [
            ("commandAction", COMMAND_FIELDS),
            ("openAction", &["target"][..]),
            ("sequenceAction", &["steps"][..]),
        ] {
            let expected: BTreeSet<&str> =
                COMMON_FIELDS.iter().chain(extra.iter()).copied().collect();
            let actual: BTreeSet<&str> = schema["$defs"][definition]["allOf"][1]["properties"]
                .as_object()
                .expect("action properties")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(actual, expected, "schema fields for {definition}");
        }
    }
    #[test]
    fn all_five_bundled_manifests_pass_the_raw_and_typed_loader() {
        for raw in [
            include_str!("../../../fixtures/smoke-project/.agent-hotkeys.example.yaml"),
            include_str!("../../../examples/node-react/.agent-hotkeys.example.yaml"),
            include_str!("../../../examples/python-mcp/.agent-hotkeys.example.yaml"),
            include_str!("../../../examples/rust/.agent-hotkeys.example.yaml"),
            include_str!("../../../examples/unity/.agent-hotkeys.example.yaml"),
        ] {
            load(raw).expect("bundled manifest");
        }
    }
    #[test]
    fn unknown_fields_identify_the_exact_location_without_disclosing_values() {
        for (old, replacement, expected) in [
            (
                "agent_safe: true",
                "confirmation_requred: SECRET_FIELD_VALUE",
                "action 'test'",
            ),
            (
                "program: echo",
                "program: echo\n    environment: SECRET_FIELD_VALUE",
                "action 'test'",
            ),
            (
                "stdout_contains: [PASS]",
                "output_contains: SECRET_FIELD_VALUE",
                "action 'test'.success",
            ),
        ] {
            let error = load(&VALID.replace(old, replacement))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected));
            assert!(!error.contains("SECRET_FIELD_VALUE"));
        }
    }
}
