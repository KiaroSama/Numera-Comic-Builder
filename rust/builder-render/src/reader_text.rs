use serde::{Deserialize, Serialize};

/// Evidence about the exact text bytes under the English reader policy.
/// This screen identifies incompatible scripts. The editor still judges the language.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReaderTextEvidence {
    schema_version: u32,
    text_sha256: String,
    script_status: ScriptStatus,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScriptStatus {
    Compatible,
    Conflict,
}

fn latin_letter(c: char) -> bool {
    matches!(
        c,
        'a'..='z'
            | 'A'..='Z'
            | '\u{00C0}'..='\u{02AF}'
            | '\u{1D00}'..='\u{1DBF}'
            | '\u{1E00}'..='\u{1EFF}'
            | '\u{2C60}'..='\u{2C7F}'
            | '\u{A720}'..='\u{A7FF}'
            | '\u{AB30}'..='\u{AB6F}'
            | '\u{FB00}'..='\u{FB06}'
            | '\u{10780}'..='\u{107BF}'
            | '\u{1DF00}'..='\u{1DFFF}'
    )
}

fn incompatible_character(c: char) -> bool {
    (c.is_alphabetic() && !latin_letter(c))
        || (c.is_numeric() && !c.is_ascii_digit())
        || matches!(c, '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

impl ReaderTextEvidence {
    pub const TARGET_LANGUAGE: &str = "en";

    pub fn assess(text: &str) -> Option<Self> {
        if text.trim().is_empty() {
            return None;
        }
        let script_status = if text.chars().any(incompatible_character) {
            ScriptStatus::Conflict
        } else {
            ScriptStatus::Compatible
        };
        Some(Self {
            schema_version: 1,
            text_sha256: crate::raster::sha(text.as_bytes()),
            script_status,
        })
    }

    pub fn has_script_conflict(&self) -> bool {
        self.script_status == ScriptStatus::Conflict
    }

    pub fn language(&self) -> &'static str {
        if self.has_script_conflict() {
            "und"
        } else {
            Self::TARGET_LANGUAGE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ReaderTextEvidence;
    use anyhow::{Context, Result};

    #[test]
    fn screens_scripts_and_ascii_digits_without_changing_accented_names() -> Result<()> {
        for text in ["باران می بارد.", "Rain 雨", "It is ۷.", "A\u{202e}Z"] {
            let screen = ReaderTextEvidence::assess(text).context("Active text")?;
            assert!(screen.has_script_conflict(), "{text:?}");
            assert_eq!(screen.language(), "und");
        }
        for text in ["Zoë saw José at 7.", "Jose\u{301} asked, “Why?”", "CLACK!"] {
            let screen = ReaderTextEvidence::assess(text).context("Active text")?;
            assert!(!screen.has_script_conflict(), "{text:?}");
            assert_eq!(screen.language(), "en");
        }
        assert!(ReaderTextEvidence::assess(" \t\n").is_none());
        Ok(())
    }
}
