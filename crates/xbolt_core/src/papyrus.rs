//! String literals of Papyrus scripts.
//!
//! - `.psc`: the literals found by `papyrus_lexer`, replaced in place on save.
//! - `.pex`: the string constants used by the code. A translated constant gets
//!   a new string table entry, so identifiers sharing the same text stay intact.
//!
//! Strings passed to functions that take names (animation events, actor
//! values, ...) are marked as not translatable.

use papyrus_lexer::{Lexer, TokenKind};
use papyrus_pex::{
    PexFile, PexStr,
    pex::{FunctionInfo, OpCode, StringId, VariableValue},
};

/// Functions (lowercase) whose string arguments are identifiers, not text.
const NO_TRANSLATION_FUNCTIONS: &[&str] = &[
    "advanceskill",
    "debug.sendanimationevent",
    "damageactorvalue",
    "damageav",
    "forceactorvalue",
    "forceav",
    "getactorvalue",
    "getactorvaluepercentage",
    "getanimationvariablebool",
    "getanimationvariablefloat",
    "getanimationvariableint",
    "getav",
    "getavpercentage",
    "getbaseactorvalue",
    "getbaseav",
    "getformfromfile",
    "getmodbyname",
    "getnodeposition",
    "getnodescale",
    "getstate",
    "gotostate",
    "hasnode",
    "isanimationplaying",
    "modactorvalue",
    "modav",
    "playanimation",
    "playanimationandwait",
    "playgamebryoanimation",
    "playimpacteffect",
    "playsubgraphanimation",
    "registerforanimationevent",
    "registerformodevent",
    "registerforcontrol",
    "registerforcameraevent",
    "restoreactorvalue",
    "restoreav",
    "sendanimationevent",
    "sendmodevent",
    "setactorvalue",
    "setanimationvariablebool",
    "setanimationvariablefloat",
    "setanimationvariableint",
    "setav",
    "setgameflag",
    "setinifloat",
    "setinibool",
    "setiniint",
    "setinistring",
    "setnodescale",
    "setsubgraphfloatvariable",
    "splinetranslatetorefnode",
    "startcombat",
    "translatetorefnode",
    "unregisterforanimationevent",
    "unregisterformodevent",
    "getintvalue",
    "setintvalue",
    "getfloatvalue",
    "setfloatvalue",
    "getstringvalue",
    "setstringvalue",
    "hasintvalue",
    "hasstringvalue",
    "unsetintvalue",
    "unsetstringvalue",
    "jmap.getint",
    "jvalue.readfromfile",
    "openuserlog",
    "traceuser",
    "trace",
    "traceconditional",
    "traceandbox",
];

/// Whether a function takes identifier strings.
pub fn is_no_translation_function(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let short = lower.rsplit('.').next().unwrap_or(&lower);
    NO_TRANSLATION_FUNCTIONS
        .iter()
        .any(|f| f.eq_ignore_ascii_case(&lower) || f.eq_ignore_ascii_case(short))
}

/// Heuristic: a string without spaces that looks like an identifier or a path
/// (`IdleStop`, `$MCM_Key`, `meshes\foo.nif`) is probably not displayed text.
pub fn looks_like_identifier(s: &str) -> bool {
    if s.is_empty() || s.contains(' ') {
        return false;
    }
    s.starts_with('$')
        || s.contains(['\\', '/', '.', '_'])
        || s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
            && s.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

/// A string literal of a `.psc` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PscString {
    /// Byte range of the literal, quotes included.
    pub span: std::ops::Range<usize>,
    /// The unescaped value.
    pub value: String,
    /// 1-based line.
    pub line: usize,
    /// The innermost function being called, if any.
    pub call: Option<String>,
}

/// Unescapes the content of a Papyrus literal (`\n`, `\t`, `\\`, `\"`).
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Escapes text for a Papyrus literal (without the quotes).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Finds the string literals of a script.
pub fn psc_strings(src: &str) -> Vec<PscString> {
    let mut out = Vec::new();
    let mut line = 1;
    // Stack of the callee of each open parenthesis.
    let mut calls: Vec<Option<String>> = Vec::new();
    let mut last_name: Option<String> = None;
    for tok in Lexer::new(src) {
        match tok.kind {
            TokenKind::Newline => {
                line += 1;
                calls.clear();
                last_name = None;
            }
            TokenKind::Ident => {
                last_name = Some(match last_name.take() {
                    Some(prev) if prev.ends_with('.') => format!("{prev}{}", tok.text),
                    _ => tok.text.to_owned(),
                });
            }
            TokenKind::Dot => {
                if let Some(n) = last_name.as_mut() {
                    n.push('.');
                }
            }
            TokenKind::LParen => calls.push(last_name.take()),
            TokenKind::RParen => {
                calls.pop();
                last_name = None;
            }
            TokenKind::String => {
                let text = tok.text;
                let inner = text.strip_prefix('"').unwrap_or(text);
                let inner = inner.strip_suffix('"').unwrap_or(inner);
                let start = tok.offset as usize;
                out.push(PscString {
                    span: start..start + text.len(),
                    value: unescape(inner),
                    line,
                    call: calls.iter().rev().find_map(Clone::clone),
                });
                last_name = None;
            }
            k if k.is_trivia() => {
                line += tok.text.matches('\n').count();
            }
            _ => last_name = None,
        }
    }
    out
}

/// Replaces literals (by span) with translated values.
pub fn psc_render(src: &str, replacements: &[(std::ops::Range<usize>, &str)]) -> String {
    let mut out = String::with_capacity(src.len());
    let mut pos = 0;
    for (span, value) in replacements {
        out.push_str(&src[pos..span.start]);
        out.push('"');
        out.push_str(&escape(value));
        out.push('"');
        pos = span.end;
    }
    out.push_str(&src[pos..]);
    out
}

/// A string constant of a `.pex` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PexString {
    pub id: u16,
    pub value: String,
    /// Passed to a function that takes identifiers.
    pub identifier_use: bool,
    /// Also used as an identifier (variable, function, state name, ...).
    pub shared_with_identifier: bool,
}

fn for_each_function_mut(pex: &mut PexFile<'_>, f: &mut impl FnMut(&mut FunctionInfo)) {
    for obj in &mut pex.objects {
        for state in &mut obj.states {
            for func in &mut state.functions {
                f(&mut func.info);
            }
        }
        for prop in &mut obj.properties {
            if let Some(h) = prop.read_handler.as_mut() {
                f(h);
            }
            if let Some(h) = prop.write_handler.as_mut() {
                f(h);
            }
        }
    }
}

fn for_each_value_mut(pex: &mut PexFile<'_>, f: &mut impl FnMut(&mut VariableValue)) {
    for obj in &mut pex.objects {
        for var in &mut obj.variables {
            f(&mut var.value);
        }
    }
    for_each_function_mut(pex, &mut |info| {
        for ins in &mut info.instructions {
            for a in &mut ins.args {
                f(a);
            }
        }
    });
}

/// The name of the function an instruction calls, and the index of its first variadic argument.
fn call_target(ins: &papyrus_pex::pex::Instruction) -> Option<(VariableValue, usize)> {
    match ins.opcode {
        OpCode::CallMethod => Some((*ins.args.first()?, 4)),
        OpCode::CallStatic => Some((*ins.args.get(1)?, 4)),
        OpCode::CallParent => Some((*ins.args.first()?, 3)),
        _ => None,
    }
}

#[derive(Default)]
struct Usage {
    used: Vec<bool>,
    ident: Vec<bool>,
    id_use: Vec<bool>,
}

impl Usage {
    fn mark_ident(&mut self, id: StringId) {
        if let Some(x) = self.ident.get_mut(id.0 as usize) {
            *x = true;
        }
    }

    fn visit(&mut self, pex: &PexFile<'_>, info: &FunctionInfo) {
        let n = self.used.len();
        let name_of = |v: &VariableValue| match v {
            VariableValue::Identifier(StringId(i)) | VariableValue::String(StringId(i)) => {
                pex.string_table.get(*i as usize).map(|s| s.decode().into_owned())
            }
            _ => None,
        };
        for ins in &info.instructions {
            let callee = call_target(ins).and_then(|(v, first)| name_of(&v).map(|n| (n, first)));
            for (k, a) in ins.args.iter().enumerate() {
                match a {
                    VariableValue::String(StringId(i)) if (*i as usize) < n => {
                        self.used[*i as usize] = true;
                        if let Some((name, first)) = &callee
                            && k >= *first
                            && is_no_translation_function(name)
                        {
                            self.id_use[*i as usize] = true;
                        }
                    }
                    VariableValue::Identifier(id) => self.mark_ident(*id),
                    _ => {}
                }
            }
        }
    }
}

/// Lists the string constants used by the code of a script.
pub fn pex_strings(pex: &PexFile<'_>) -> Vec<PexString> {
    let n = pex.string_table.len();
    let mut u = Usage {
        used: vec![false; n],
        ident: vec![false; n],
        id_use: vec![false; n],
    };
    for obj in &pex.objects {
        for var in &obj.variables {
            if let VariableValue::String(StringId(i)) = var.value
                && let Some(x) = u.used.get_mut(i as usize)
            {
                *x = true;
            }
            u.mark_ident(var.name);
        }
        for state in &obj.states {
            u.mark_ident(state.name);
            for func in &state.functions {
                u.mark_ident(func.name);
                u.visit(pex, &func.info);
            }
        }
        for prop in &obj.properties {
            u.mark_ident(prop.name);
            for h in [&prop.read_handler, &prop.write_handler].into_iter().flatten() {
                u.visit(pex, h);
            }
        }
    }
    (0..n)
        .filter(|&i| u.used[i])
        .map(|i| PexString {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the string table has at most u16::MAX entries"
            )]
            id: i as u16,
            value: pex.string_table[i].decode().into_owned(),
            identifier_use: u.id_use[i],
            shared_with_identifier: u.ident[i],
        })
        .collect()
}

/// Rewrites string constants: each `(id, text)` gets a new string table entry
/// and every constant use of `id` is redirected to it.
///
/// # Errors
/// When the string table would exceed 65535 entries, or the file cannot be written.
pub fn pex_apply(bytes: &[u8], translations: &[(u16, &str)]) -> Result<Vec<u8>, String> {
    let mut pex = PexFile::from_bytes(bytes).map_err(|e| e.to_string())?;
    let mut remap = std::collections::HashMap::new();
    for (id, text) in translations {
        let new_id = u16::try_from(pex.string_table.len()).map_err(|_| "too many strings for a .pex".to_owned())?;
        pex.string_table.push(PexStr::encode(text));
        remap.insert(*id, new_id);
    }
    for_each_value_mut(&mut pex, &mut |v| {
        if let VariableValue::String(StringId(i)) = v
            && let Some(&n) = remap.get(i)
        {
            *i = n;
        }
    });
    pex.to_bytes().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"ScriptName Foo extends Quest
Event OnInit()
    Debug.MessageBox("Hello \"world\"\nBye")
    Debug.SendAnimationEvent(Game.GetPlayer(), "IdleStop")
    String s = "Plain text"
EndEvent
"#;

    #[test]
    fn psc_literals_and_calls() {
        let s = psc_strings(SRC);
        let v: Vec<_> = s
            .iter()
            .map(|s| (s.value.as_str(), s.line, s.call.as_deref()))
            .collect();
        assert_eq!(
            v,
            [
                ("Hello \"world\"\nBye", 3, Some("Debug.MessageBox")),
                ("IdleStop", 4, Some("Debug.SendAnimationEvent")),
                ("Plain text", 5, None),
            ]
        );
        assert!(is_no_translation_function("Debug.SendAnimationEvent"));
        assert!(!is_no_translation_function("Debug.MessageBox"));
    }

    #[test]
    fn psc_render_escapes() {
        let s = psc_strings(SRC);
        let out = psc_render(
            SRC,
            &[(s[0].span.clone(), "こんにちは\"\n"), (s[2].span.clone(), "平文")],
        );
        assert!(out.contains(r#"Debug.MessageBox("こんにちは\"\n")"#));
        assert!(out.contains(r#"String s = "平文""#));
        assert_eq!(psc_strings(&out)[0].value, "こんにちは\"\n");
    }

    #[test]
    fn identifiers() {
        assert!(looks_like_identifier("IdleStop"));
        assert!(looks_like_identifier("$MCM_Key"));
        assert!(looks_like_identifier("meshes\\a.nif"));
        assert!(!looks_like_identifier("Hello world"));
        assert!(!looks_like_identifier("Hello"));
    }
}
