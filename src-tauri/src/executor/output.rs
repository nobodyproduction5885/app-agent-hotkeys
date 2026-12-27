use crate::error::{AppError, AppResult};

#[derive(Debug)]
struct Marker {
    bytes: Vec<u8>,
    prefix: Vec<usize>,
    matched: usize,
    found: bool,
}

/// Per-command byte matchers. Never feed stderr, system messages, or another step here.
/// KMP state bounds memory by the configured markers, not by child-process output volume.
#[derive(Debug, Default)]
pub(super) struct StdoutEvidence {
    markers: Vec<Marker>,
}

impl StdoutEvidence {
    pub(super) fn new(patterns: &[String]) -> AppResult<Self> {
        if patterns.len() > 100 || patterns.iter().any(|p| p.is_empty() || p.len() > 4096) {
            return Err(AppError::ManifestValidation(
                "stdout assertions require at most 100 nonempty markers of at most 4096 UTF-8 bytes".into(),
            ));
        }
        let markers = patterns
            .iter()
            .map(|pattern| {
                let bytes = pattern.as_bytes().to_vec();
                let mut prefix = vec![0; bytes.len()];
                for index in 1..bytes.len() {
                    let mut matched = prefix[index - 1];
                    while matched > 0 && bytes[index] != bytes[matched] {
                        matched = prefix[matched - 1];
                    }
                    if bytes[index] == bytes[matched] {
                        matched += 1;
                    }
                    prefix[index] = matched;
                }
                Marker {
                    bytes,
                    prefix,
                    matched: 0,
                    found: false,
                }
            })
            .collect();
        Ok(Self { markers })
    }

    pub(super) fn observe(&mut self, bytes: &[u8]) {
        for marker in &mut self.markers {
            if marker.found {
                continue;
            }
            for &byte in bytes {
                while marker.matched > 0 && byte != marker.bytes[marker.matched] {
                    marker.matched = marker.prefix[marker.matched - 1];
                }
                if byte == marker.bytes[marker.matched] {
                    marker.matched += 1;
                }
                if marker.matched == marker.bytes.len() {
                    marker.found = true;
                    break;
                }
            }
        }
    }

    pub(super) fn first_missing(&self) -> Option<usize> {
        self.markers.iter().position(|marker| !marker.found)
    }
}

/// Preserve a split UTF-8 code point for the UI without buffering an unbounded line.
#[derive(Default)]
pub(super) struct Utf8Display {
    pending: Vec<u8>,
}

impl Utf8Display {
    pub(super) fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut output = String::new();
        let mut consumed = 0;
        while consumed < self.pending.len() {
            let remaining = &self.pending[consumed..];
            match std::str::from_utf8(remaining) {
                Ok(text) => {
                    output.push_str(text);
                    consumed = self.pending.len();
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    output.push_str(
                        std::str::from_utf8(&remaining[..valid]).expect("validated UTF-8 prefix"),
                    );
                    consumed += valid;
                    match error.error_len() {
                        Some(length) => {
                            output.push('\u{fffd}');
                            consumed += length;
                        }
                        None => break,
                    }
                }
            }
        }
        self.pending.drain(..consumed);
        output
    }

    pub(super) fn finish(&mut self) -> String {
        let output = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markers(values: &[&str]) -> StdoutEvidence {
        StdoutEvidence::new(&values.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
            .expect("markers")
    }

    #[test]
    fn marker_matches_across_chunks_and_overlapping_prefixes() {
        let mut evidence = markers(&["ababac", "PASS"]);
        evidence.observe(b"abab");
        evidence.observe(b"abac PA");
        evidence.observe(b"SS");
        assert_eq!(evidence.first_missing(), None);
    }

    #[test]
    fn empty_stdout_cannot_pass_from_an_echo_or_stderr_transcript() {
        let evidence = markers(&["PASS"]);
        let _display_only = "$ program --marker PASS\nstderr: PASS\n";
        assert_eq!(evidence.first_missing(), Some(0));
    }

    #[test]
    fn a_prior_step_does_not_satisfy_a_later_step() {
        let mut first = markers(&["PASS"]);
        first.observe(b"PASS");
        let second = markers(&["PASS"]);
        assert_eq!(first.first_missing(), None);
        assert_eq!(second.first_missing(), Some(0));
    }

    #[test]
    fn evidence_does_not_depend_on_display_truncation_or_newlines() {
        let mut evidence = markers(&["PASS"]);
        for _ in 0..1024 {
            evidence.observe(&[b'x'; 8192]);
        }
        evidence.observe(b"PASS");
        assert_eq!(evidence.first_missing(), None);
        assert_eq!(evidence.markers[0].prefix.len(), 4);
    }

    #[test]
    fn unicode_markers_match_across_byte_boundaries() {
        let mut evidence = markers(&["✓passed"]);
        for byte in "✓passed".as_bytes() {
            evidence.observe(&[*byte]);
        }
        assert_eq!(evidence.first_missing(), None);
    }

    #[test]
    fn invalid_markers_are_rejected_and_empty_rule_set_is_allowed() {
        assert!(StdoutEvidence::new(&[String::new()]).is_err());
        assert!(StdoutEvidence::new(&["x".repeat(4097)]).is_err());
        assert!(StdoutEvidence::new(&vec!["x".into(); 101]).is_err());
        assert_eq!(StdoutEvidence::default().first_missing(), None);
    }

    #[test]
    fn display_preserves_split_utf8_and_flushes_incomplete_tail() {
        let mut display = Utf8Display::default();
        assert_eq!(display.push(&[0xe2]), "");
        assert_eq!(display.push(&[0x9c, 0x93, b'\n']), "✓\n");
        assert_eq!(display.push(&[0xff]), "\u{fffd}");
        assert_eq!(display.push(&[0xe2]), "");
        assert_eq!(display.finish(), "\u{fffd}");
        assert!(display.pending.is_empty());
    }
}
