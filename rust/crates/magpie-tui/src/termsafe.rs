//! Terminal sanitization mirroring `internal/termsafe`.
//!
//! Upstream model names, provider labels, error strings and gateway log lines
//! are untrusted: they may contain ANSI escape sequences, OSC hyperlinks or
//! C0/C1 control characters that would rewrite the terminal or inject
//! clipboard payloads. Every string rendered by the TUI passes through here.

/// Remove terminal control sequences while keeping printable text, newlines
/// and tabs. Handles CSI (`ESC [ ...`), OSC (`ESC ] ... BEL/ST`), DCS/SOS/PM/
/// APC (`ESC P/X/^/_ ... ST`), two-byte ESC sequences, C0/C1 controls and DEL.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => skip_escape(&mut chars),
            '\u{9b}' => skip_csi(&mut chars),
            '\u{9d}' => skip_string_sequence(&mut chars),
            '\n' => out.push('\n'),
            '\t' => out.push('\t'),
            ch if ch.is_control() => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Sanitize and collapse all whitespace/newlines into single spaces, for
/// table cells and single-line labels.
pub fn sanitize_line(input: &str) -> String {
    let sanitized = sanitize(input);
    let mut out = String::with_capacity(sanitized.len());
    let mut last_space = false;
    for ch in sanitized.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn skip_escape<I: Iterator<Item = char>>(chars: &mut std::iter::Peekable<I>) {
    match chars.peek().copied() {
        Some('[') => {
            chars.next();
            skip_csi(chars);
        }
        Some(']' | 'P' | 'X' | '^' | '_') => {
            chars.next();
            skip_string_sequence(chars);
        }
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

fn skip_csi<I: Iterator<Item = char>>(chars: &mut std::iter::Peekable<I>) {
    for ch in chars.by_ref() {
        if ('\u{40}'..='\u{7e}').contains(&ch) {
            break;
        }
    }
}

fn skip_string_sequence<I: Iterator<Item = char>>(chars: &mut std::iter::Peekable<I>) {
    while let Some(ch) = chars.next() {
        if ch == '\u{7}' || ch == '\u{9c}' {
            break;
        }
        if ch == '\u{1b}' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_csi_color_sequences() {
        assert_eq!(sanitize("\u{1b}[31mred\u{1b}[0m"), "red");
        assert_eq!(sanitize("\u{1b}[2J\u{1b}[Hclear"), "clear");
        assert_eq!(sanitize("a\u{9b}31mb"), "ab");
    }

    #[test]
    fn strips_osc_titles_and_hyperlinks() {
        assert_eq!(sanitize("\u{1b}]0;pwned title\u{7}visible"), "visible");
        assert_eq!(
            sanitize("\u{1b}]8;;https://evil.example\u{1b}\\link\u{1b}]8;;\u{1b}\\"),
            "link"
        );
        assert_eq!(sanitize("\u{9d}52;c;base64\u{9c}text"), "text");
    }

    #[test]
    fn strips_c0_and_del_but_keeps_unicode() {
        assert_eq!(sanitize("a\u{0}\u{7}\u{8}\u{7f}b"), "ab");
        assert_eq!(sanitize("模型 name\tvalue\nnext"), "模型 name\tvalue\nnext");
    }

    #[test]
    fn single_line_collapses_spaces_and_newlines() {
        assert_eq!(sanitize_line(" model\n\t name  here "), "model name here");
        let malicious = "gpt-4\u{1b}[41m\n\u{1b}]8;;https://evil\u{7}";
        let safe = sanitize_line(malicious);
        assert_eq!(safe, "gpt-4");
        assert!(!safe.contains('\u{1b}'));
    }
}
