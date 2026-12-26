//! Minimal terminal-control sanitizer shared by session/library previews.

/// Strip ANSI/OSC escape sequences and C0/C1 control characters.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    for c in chars.by_ref() {
                        if c == '\u{7}' || c == '\u{9c}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' | '\t' => out.push(ch),
            ch if ch.is_control() => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Sanitize and collapse whitespace into single spaces.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escape_sequences() {
        assert_eq!(sanitize_line("a\u{1b}[31mb\u{1b}]0;t\u{7}c"), "abc");
    }
}
