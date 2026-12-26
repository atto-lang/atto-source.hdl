//! Source admission and trivia masking (port of `validatedHardwareSource` and
//! `prepareHardwareSource` in `src/compiler.mjs`).
//!
//! Positions are `char` indices into [`Source::chars`]. Comments are replaced
//! by spaces in [`Source::masked`] so later stages cannot see them; string
//! literals stay in place and are rejected by the lexer.

use crate::error::{fail, Fail};

pub(crate) const MAX_SOURCE_BYTES: usize = 128 * 1024;
const MAX_COMMENT_NESTING: usize = 128;

pub(crate) const ACTOR_MODIFIERS: &[&str] = &[
    "pub",
    "abstract",
    "serial",
    "unary",
    "stream",
    "http",
    "tcp",
    "websocket",
    "virtual",
    "proxy",
    "isolated",
    "untrusted",
    "shared",
];

pub(crate) struct Source {
    pub chars: Vec<char>,
    pub masked: Vec<char>,
}

/// ECMAScript `\s` (WhiteSpace and LineTerminator), as used by the reference.
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

pub(crate) fn is_word_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

pub(crate) fn is_word_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn is_line_end(c: Option<char>) -> bool {
    matches!(
        c,
        None | Some('\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    )
}

pub(crate) fn admit(text: &str) -> Result<Source, Fail> {
    if text.len() > MAX_SOURCE_BYTES || text.contains('\0') {
        return fail(
            "HDL_SOURCE_LIMIT",
            0,
            "source must be UTF-8 text at most 128 KiB",
        );
    }
    let chars: Vec<char> = text.chars().collect();
    // Trojan Source reordering controls are rejected even inside comments.
    if let Some(i) = chars.iter().position(|&c| is_bidi_control(c)) {
        return fail(
            "HDL_BIDI_CONTROL",
            i,
            "bidirectional Unicode formatting control in source",
        );
    }
    // NEL/LS/PS can disguise line and comment boundaries in source views.
    if let Some(i) = chars
        .iter()
        .position(|&c| matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}'))
    {
        return fail(
            "HDL_SOURCE_LINE_CONTROL",
            i,
            "Unicode line separator in source",
        );
    }
    if let Some(i) = chars.iter().position(|&c| c == '\u{1B}' || c == '\u{7F}') {
        return fail("HDL_SOURCE_CONTROL", i, "terminal control in source");
    }
    let masked = mask_trivia(&chars)?;
    Ok(Source { chars, masked })
}

#[derive(PartialEq)]
enum Prev {
    Start,
    Literal,
    Word,
    Dot,
    Other,
}

/// Blank comments and apply the trivia-aware declaration checks that must
/// hold for every profile (hosted actor signatures, `unsafe`, `sync task`,
/// `.try_publish`).
fn mask_trivia(src: &[char]) -> Result<Vec<char>, Fail> {
    let n = src.len();
    let mut masked = src.to_vec();
    let mut previous = Prev::Start;
    let mut sync_at: Option<usize> = None;
    let mut header: Vec<String> = Vec::new();
    let at = |i: usize| src.get(i).copied();
    let mut i = 0;
    while i < n {
        let c = src[i];
        if is_js_space(c) || c == '\u{85}' {
            i += 1;
            continue;
        }
        if c == '/' && at(i + 1) == Some('/') {
            let start = i;
            i += 2;
            while i < n && !is_line_end(at(i)) {
                i += 1;
            }
            masked[start..i].fill(' ');
            continue;
        }
        if c == '/' && at(i + 1) == Some('*') {
            let start = i;
            i += 2;
            let mut depth = 1usize;
            while i < n && depth > 0 {
                if src[i] == '/' && at(i + 1) == Some('*') {
                    depth += 1;
                    if depth > MAX_COMMENT_NESTING {
                        return fail("HDL_TOKEN", start, "block comment nesting budget exceeded");
                    }
                    i += 2;
                } else if src[i] == '*' && at(i + 1) == Some('/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                return fail("HDL_TOKEN", start, "unterminated block comment");
            }
            masked[start..i].fill(' ');
            continue;
        }
        if matches!(c, '"' | '\'' | '`') {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < n {
                let next = src[i];
                i += 1;
                if next == '\\' {
                    if i < n {
                        i += 1;
                    }
                    continue;
                }
                if next == c {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return fail("HDL_TOKEN", start, "unterminated source literal");
            }
            previous = Prev::Literal;
            sync_at = None;
            header.clear();
            continue;
        }
        if is_word_start(c) {
            let start = i;
            i += 1;
            while i < n && is_word_part(src[i]) {
                i += 1;
            }
            let word: String = src[start..i].iter().collect();
            if word == "actor" && is_hosted_actor_signature(&header) {
                return fail(
                    "HDL_ACTOR_SIGNATURE_UNSUPPORTED",
                    start,
                    "hosted actor signature requires nominal binding; no RTL fallback",
                );
            }
            // Removed pseudo-operation `rt fail`; comments between the words are
            // skipped, literals and punctuation break the pair.
            if word == "fail" && previous == Prev::Word && header.last().is_some_and(|w| w == "rt")
            {
                return fail(
                    "E_REMOVED_RT_FAIL",
                    start,
                    "use typed throw! or raise!; no RTL fallback",
                );
            }
            header.push(word);
            if header.len() > 16 {
                header.remove(0);
            }
            let word = header.last().unwrap().as_str();
            if word == "unsafe" {
                return fail(
                    "E_UNSAFE_UNSUPPORTED",
                    start,
                    "unsafe effects and native grants are unavailable in RTL source",
                );
            }
            if word == "task" {
                if let Some(s) = sync_at {
                    return fail(
                        "HDL_TASK_UNSUPPORTED",
                        s,
                        "sync task requires caller identity and TaskScope; no RTL lowering",
                    );
                }
            }
            sync_at = if word == "sync" { Some(start) } else { None };
            if previous == Prev::Dot && word == "try_publish" {
                return fail(
                    "HDL_ACTOR_PUBSUB_UNSUPPORTED",
                    start,
                    "Topic.try_publish needs checked actor authority, share! and typed Result receipt lowering; not supported by RTL",
                );
            }
            previous = Prev::Word;
            continue;
        }
        previous = if c == '.' { Prev::Dot } else { Prev::Other };
        sync_at = None;
        header.clear();
        i += 1;
    }
    Ok(masked)
}

/// `declare [modifiers] actor` or `[pub] define contract X for [modifiers] actor`.
fn is_hosted_actor_signature(header: &[String]) -> bool {
    let back = |k: usize| header.len().checked_sub(k).map(|i| header[i].as_str());
    let mut j = header.len();
    while j > 0 && ACTOR_MODIFIERS.contains(&header[j - 1].as_str()) {
        j -= 1;
    }
    if j > 0 && header[j - 1] == "declare" {
        return true;
    }
    back(1) == Some("for")
        && back(3) == Some("contract")
        && (back(4) == Some("define") || (back(4) == Some("pub") && back(5) == Some("define")))
}

/// The closed checked-quantity profile is still implemented only by the
/// JavaScript reference (`src/closed_quantity.mjs`).
pub(crate) fn is_closed_quantity_profile(masked: &[char]) -> bool {
    let mut p = Cursor { s: masked, i: 0 };
    p.spaces();
    let start = p.i;
    if p.word("define") && p.spaces1() && (p.word("dimension") || p.word("unit")) && p.boundary() {
        return true;
    }
    // `(?:declare\s+)?type\b`: a source starting with `declare` can only
    // match through the optional prefix.
    p.i = start;
    if p.word("declare") && !p.spaces1() {
        return false;
    }
    if p.word("type") && p.boundary() {
        return true;
    }
    // `(?:pub\s+)?fnc\s+main\s*\(\s*\)\s*(?:->|:)\s*int\b`
    p.i = start;
    if p.word("pub") && !p.spaces1() {
        return false;
    }
    p.word("fnc")
        && p.spaces1()
        && p.word("main")
        && {
            p.spaces();
            p.lit("(")
        }
        && {
            p.spaces();
            p.lit(")")
        }
        && {
            p.spaces();
            p.lit("->") || p.lit(":")
        }
        && {
            p.spaces();
            p.word("int")
        }
        && p.boundary()
}

/// Minimal matcher for the anchored regular expressions of the reference.
pub(crate) struct Cursor<'a> {
    pub s: &'a [char],
    pub i: usize,
}

impl Cursor<'_> {
    pub fn spaces(&mut self) -> bool {
        while self.s.get(self.i).is_some_and(|&c| is_js_space(c)) {
            self.i += 1;
        }
        true
    }
    pub fn spaces1(&mut self) -> bool {
        let start = self.i;
        self.spaces();
        self.i > start
    }
    pub fn lit(&mut self, text: &str) -> bool {
        let n = text.chars().count();
        if self.s.len() >= self.i + n && self.s[self.i..self.i + n].iter().copied().eq(text.chars())
        {
            self.i += n;
            true
        } else {
            false
        }
    }
    /// A literal word (no boundary check; call [`Self::boundary`] if needed).
    pub fn word(&mut self, text: &str) -> bool {
        self.lit(text)
    }
    /// `(?![A-Za-z0-9_])`: no identifier character follows.
    pub fn boundary(&self) -> bool {
        !self.s.get(self.i).is_some_and(|&c| is_word_part(c))
    }
    pub fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
}
