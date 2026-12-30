//! The per-turn clock line.
//!
//! The employee is told today's date, the local time and the time zone on every
//! turn. This is the only prompt block built from the clock, so it sits at the
//! very end of the prompt: everything before it stays cacheable, and the static
//! instructions in `runtime_instructions_in` carry nothing that moves.

use chrono::{DateTime, Local};

/// One line: the weekday, date, local time and UTC offset of `at`.
pub(crate) fn line_at(at: DateTime<Local>) -> String {
    format!(
        "Current date and time on this computer: {} (UTC{}).",
        at.format("%A %-d %B %Y, %H:%M"),
        at.format("%:z")
    )
}

/// The block for the turn starting now, with its leading blank line.
pub(crate) fn for_prompt() -> String {
    format!("\n\n<retinue_now>\n{}\n</retinue_now>", line_at(Local::now()))
}

/// Whether `text` is a bare slash command: the first token is `/name` with a
/// command-like name (letters, digits, `-`, `_`, `:`, no path separators), with
/// optional arguments after it. Claude Code reads commands such as `/compact`
/// and `/init` from the message text itself, so the clock must not be appended
/// to one when nothing else is due.
pub(crate) fn is_bare_slash_command(text: &str) -> bool {
    let Some(rest) = text.trim().strip_prefix('/') else { return false };
    let name = rest.split_whitespace().next().unwrap_or("");
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_line_carries_the_weekday_date_time_and_offset() {
        let at = Local.with_ymd_and_hms(2026, 12, 30, 14, 5, 0).single().unwrap();
        let line = line_at(at);
        assert!(line.starts_with("Current date and time on this computer: "), "{line}");
        assert!(line.contains("30 December 2026"), "{line}");
        assert!(line.contains("14:05"), "{line}");
        assert!(line.contains("(UTC+") || line.contains("(UTC-"), "the UTC offset is named: {line}");
        assert!(!line.contains('\n'), "one line: {line}");
    }

    #[test]
    fn only_command_like_first_tokens_count_as_slash_commands() {
        for command in ["/compact", "/init", "/review src/lib.rs", "/custom_cmd:two", "  /compact"] {
            assert!(is_bare_slash_command(command), "{command}");
        }
        for ordinary in ["hello /compact", "/home/me/file.txt", "/", "/usr/bin/env"] {
            assert!(!is_bare_slash_command(ordinary), "{ordinary}");
        }
    }
}
