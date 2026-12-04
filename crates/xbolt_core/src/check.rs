//! Checks that a translation keeps what the game or the script needs:
//! tags, format specifiers, placeholders and line breaks.

/// Tokens that must survive translation: `<tag>`, `%s`/`%d`/`%.2f`, `{0}`/`{name}`, `[...]` aliases and `\n`.
pub fn protected_tokens(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let close = match b[i] {
            b'<' => Some(b'>'),
            b'{' => Some(b'}'),
            b'[' => Some(b']'),
            _ => None,
        };
        if let Some(close) = close {
            if let Some(len) = b[i + 1..].iter().take(64).position(|&c| c == close || c == b'\n')
                && b[i + 1 + len] == close
                && len > 0
            {
                out.push(&text[i..i + len + 2]);
                i += len + 2;
                continue;
            }
        } else if b[i] == b'%' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.' || b[j] == b'-') {
                j += 1;
            }
            if j < b.len() && matches!(b[j], b's' | b'd' | b'i' | b'f' | b'u' | b'x' | b'X' | b'%') {
                out.push(&text[i..=j]);
                i = j + 1;
                continue;
            }
        } else if b[i] == b'\n' {
            out.push("\n");
        }
        i += 1;
    }
    out.sort_unstable();
    out
}

/// Compares the protected tokens of `source` and `dest`. Returns a message when they differ.
pub fn check(source: &str, dest: &str) -> Option<String> {
    if source == dest {
        return None;
    }
    if !source.trim().is_empty() && dest.trim().is_empty() {
        return Some("empty translation".to_owned());
    }
    let a = protected_tokens(source);
    let b = protected_tokens(dest);
    if a == b {
        return None;
    }
    let missing: Vec<_> = a
        .iter()
        .filter(|t| !b.contains(t))
        .map(|t| t.escape_debug().to_string())
        .collect();
    let extra: Vec<_> = b
        .iter()
        .filter(|t| !a.contains(t))
        .map(|t| t.escape_debug().to_string())
        .collect();
    let lines = (
        a.iter().filter(|t| **t == "\n").count(),
        b.iter().filter(|t| **t == "\n").count(),
    );
    let mut msg = Vec::new();
    if !missing.is_empty() {
        msg.push(format!("missing {}", missing.join(" ")));
    }
    if !extra.is_empty() {
        msg.push(format!("added {}", extra.join(" ")));
    }
    if lines.0 != lines.1 && missing.is_empty() && extra.is_empty() {
        msg.push(format!("line breaks {} -> {}", lines.0, lines.1));
    }
    (!msg.is_empty()).then(|| msg.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        assert_eq!(
            protected_tokens("Deal <dmg> to %s {0} [Alias=Foo]"),
            ["%s", "<dmg>", "[Alias=Foo]", "{0}"]
        );
        assert!(check("Deal <dmg> damage", "<dmg> ダメージ").is_none());
        assert!(
            check("Deal <dmg> damage", "ダメージ")
                .unwrap()
                .contains("missing <dmg>")
        );
        assert!(check("a\nb", "ab").is_some());
        assert!(check("50%", "50%").is_none());
    }
}
