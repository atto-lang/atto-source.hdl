//! Lexer with fail-closed construct admission (port of `lexMasked`).
//!
//! Unsupported language features are refused here with a dedicated
//! diagnostic, before a generic syntax error could hide them, and before any
//! RTL artifact can be produced.

use super::source::{is_js_space, is_word_part, is_word_start, Cursor, Source, ACTOR_MODIFIERS};
use crate::error::{fail, Fail};

pub(crate) const MAX_TOKENS: usize = 4096;
pub(crate) const EOF: &str = "<eof>";

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub value: String,
    pub at: usize,
}

const BANG_WORDS: &[&str] = &[
    "trap", "throw", "raise", "panic", "copy", "take", "move", "borrow", "share", "pin", "drop",
    "pipe", "rpipe", "stop", "expand",
];
const OWNERSHIP_WORDS: &[&str] = &["copy", "take", "move", "borrow", "share"];
const EXCEPTION_WORDS: &[&str] = &["trap", "throw", "raise", "panic"];
const SINGLE_PUNCT: &str = "()+-,;.:{}[]~&|^?";
const BULLET: char = '\u{2022}';

/// Operators of the `int` profile. The scalar profile rejects all of them.
const INT_OPERATORS: &[&str] = &[
    "==", "!=", "<=", ">=", "&&", "||", "<", ">", "!", "=", "#", "*",
];

fn is_admitted_token(v: &str) -> bool {
    let mut cs = v.chars();
    let first = match cs.next() {
        Some(c) => c,
        None => return false,
    };
    if is_word_start(first) {
        return v.chars().all(is_word_part);
    }
    if first.is_ascii_digit() {
        return v.chars().all(|c| c.is_ascii_digit());
    }
    matches!(v, "<-" | "->" | "^^")
        || v == BULLET.to_string()
        || (v.chars().count() == 1 && SINGLE_PUNCT.contains(first))
}

/// Next raw token at `i` in the masked source: (length in chars, is_space).
fn scan(m: &[char], i: usize, int_profile: bool) -> (usize, bool) {
    let c = m[i];
    let at = |k: usize| m.get(k).copied();
    if is_js_space(c) {
        let mut j = i;
        while j < m.len() && is_js_space(m[j]) {
            j += 1;
        }
        return (j - i, true);
    }
    if is_word_start(c) {
        let mut j = i + 1;
        while j < m.len() && is_word_part(m[j]) {
            j += 1;
        }
        return (j - i, false);
    }
    if c.is_ascii_digit() {
        let mut j = i + 1;
        while j < m.len() && m[j].is_ascii_digit() {
            j += 1;
        }
        return (j - i, false);
    }
    let pair = (c, at(i + 1));
    if matches!(pair, ('<', Some('-')) | ('-', Some('>')) | ('^', Some('^'))) {
        return (2, false);
    }
    if int_profile
        && matches!(
            pair,
            ('=' | '!' | '<' | '>', Some('=')) | ('&', Some('&')) | ('|', Some('|'))
        )
    {
        return (2, false);
    }
    (1, false)
}

/// JSON.stringify for diagnostic text.
fn json_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn lex(src: &Source, int_profile: bool) -> Result<Vec<Token>, Fail> {
    let (orig, masked) = (&src.chars[..], &src.masked[..]);
    let o = |k: usize| orig.get(k).copied();
    // `!` directly after a keyword, not `!=` and not the `!eq` operator.
    let bang_follows = |at: usize| {
        if o(at) != Some('!') || o(at + 1) == Some('=') {
            return false;
        }
        let mut c = Cursor { s: orig, i: at };
        !(c.lit("!eq") && c.boundary())
    };
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < masked.len() {
        let (len, space) = scan(masked, i, int_profile);
        let start = i;
        i += len;
        if space {
            continue;
        }
        let value: String = masked[start..i].iter().collect();
        let v = value.as_str();
        let at = i;
        let prev = |k: usize| {
            tokens
                .len()
                .checked_sub(k)
                .map(|j| tokens[j].value.as_str())
        };

        if BANG_WORDS.contains(&v) && bang_follows(at) {
            let after = at
                + if v == "copy" && o(at + 1) == Some('!') {
                    2
                } else {
                    1
                };
            if !matches!(
                o(after),
                Some(' ' | '\t' | '\r' | '\n' | '\u{0B}' | '\u{0C}')
            ) {
                return fail(
                    "E_BANG_KEYWORD_WHITESPACE",
                    start,
                    "whitespace required after bang keyword",
                );
            }
        }
        if OWNERSHIP_WORDS.contains(&v) && bang_follows(at) {
            return fail(
                "HDL_OWNERSHIP_UNSUPPORTED",
                start,
                "OWNERSHIP_BANG_BACKEND_UNSUPPORTED: typed ownership has no SystemVerilog lowering",
            );
        }
        // No import linker, allocator or hosted runtime in this subset.
        if v == "import" {
            return fail(
                "HDL_LIBRARY_PROFILE_UNSUPPORTED",
                start,
                "Atto core/alloc/std and actor module imports require an unimplemented compiler-owned RTL resolver",
            );
        }
        if v == "select" || v == "await" {
            let declaration_name = matches!(prev(1), Some("fnc" | "routine" | "<-" | "\u{2022}"));
            let selection = |c: &mut Cursor| {
                c.spaces();
                if matches!(c.peek(), Some('(' | '{' | '<')) {
                    return true;
                }
                ["over", "first", "fair", "random"].iter().any(|w| {
                    let save = c.i;
                    let hit = c.word(w) && c.boundary();
                    c.i = save;
                    hit
                })
            };
            let mut c = Cursor { s: masked, i: at };
            let header = selection(&mut c);
            let mut c = Cursor { s: masked, i: at };
            let awaited = {
                c.spaces();
                let save = c.i;
                if !(c.word("nb") && c.spaces1()) {
                    c.i = save;
                }
                c.word("select") && c.boundary() && selection(&mut c)
            };
            if (v == "select" && !declaration_name && header) || (v == "await" && awaited) {
                return fail(
                    "HDL_SELECT_UNSUPPORTED",
                    start,
                    "typed/channel/Future select requires bounded scheduling and ownership; no combinational RTL lowering",
                );
            }
        }
        if v == "sync" || v == "await" {
            return fail(
                "HDL_TASK_UNSUPPORTED",
                start,
                "sync/await task requires caller identity and TaskScope; no RTL lowering",
            );
        }
        let declaration =
            prev(1) == Some("define") || (prev(1) == Some("pub") && prev(2) == Some("define"));
        if v == "container"
            && prev(1) == Some("state")
            && (prev(2) == Some("define") || (prev(2) == Some("pub") && prev(3) == Some("define")))
        {
            return fail(
                "HDL_STATE_CONTAINER_UNSUPPORTED",
                start,
                "protected state containers require checked sequential storage, lease authority and lifecycle lowering; no RTL fallback",
            );
        }
        if declaration && (v == "durable" || v == "persistent") {
            let mut c = Cursor { s: masked, i: at };
            if c.spaces1() && c.word("actor") && c.boundary() {
                return fail(
                    "HDL_DURABLE_ACTOR_UNSUPPORTED",
                    start,
                    "durable actors require transactional storage and incarnation-fenced publication; no RTL fallback",
                );
            }
        }
        // The `int` profile parses these itself.
        if v == "actor" && !int_profile {
            let mut j = tokens.len();
            while j > 0 && ACTOR_MODIFIERS.contains(&tokens[j - 1].value.as_str()) {
                j -= 1;
            }
            if j > 0 && tokens[j - 1].value == "define" {
                return fail(
                    "HDL_ACTOR_MEMORY_UNSUPPORTED",
                    start,
                    "nominal actor declarations require Ref32 and lifecycle lowering; no RTL fallback",
                );
            }
        }
        let next = {
            let mut c = Cursor { s: masked, i: at };
            c.spaces();
            c.peek().filter(|&ch| ch == '(' || ch == '<')
        };
        if (declaration && v == "supervisor")
            || v == "spawn"
            || (!int_profile
                && (v == "receive" && next == Some('(') || v == "ActorMail" && next == Some('<')))
            || (matches!(v, "ActorGroup" | "Topic" | "Subscription") && next == Some('('))
            || (matches!(
                v,
                "ActorGroup"
                    | "Topic"
                    | "Subscription"
                    | "ProxyActor"
                    | "VirtualActor"
                    | "ActorRef"
            ) && next == Some('<'))
        {
            return fail(
                "HDL_ACTOR_UNSUPPORTED",
                start,
                "actor, supervisor and typed group/topic lifecycle require a target runtime; no RTL lowering",
            );
        }
        if v == "%" {
            return fail(
                "HDL_REMOVED_OPERATOR",
                start,
                "use an explicit typed remainder/modulus operation; no RTL lowering",
            );
        }
        if v == "device" && tokens.last().is_some_and(|t| t.value == "define") {
            return fail(
                "HDL_DEVICE_TARGET",
                start,
                "clocked devices require the virtual hardware target",
            );
        }
        if !(is_admitted_token(v) || int_profile && INT_OPERATORS.contains(&v)) {
            return fail(
                "HDL_TOKEN",
                start,
                format!("unsupported token {}", json_quote(v)),
            );
        }
        if EXCEPTION_WORDS.contains(&v) && bang_follows(at) {
            return fail(
                "HDL_EXCEPTION_BANG_UNSUPPORTED",
                start,
                "typed exceptional control cannot be synthesized to RTL",
            );
        }
        if v == "match" {
            return fail(
                "HDL_MATCH_DEFAULT_UNSUPPORTED",
                start,
                "typed match requires checked combinational selector, exhaustiveness and effect-free arm lowering",
            );
        }
        if v == "~" {
            return fail(
                "HDL_TILDE_AGGREGATE_UNSUPPORTED",
                start,
                "typed Map/Record requires owned aggregate storage and not combinational RTL",
            );
        }
        tokens.push(Token { value, at: start });
        if tokens.len() > MAX_TOKENS {
            return fail("HDL_TOKEN_LIMIT", start, "too many tokens");
        }
    }
    tokens.push(Token {
        value: EOF.to_string(),
        at: orig.len(),
    });
    Ok(tokens)
}

/// Declaration-level refusals over the whole token stream (port of
/// `rejectSingletonDeclarations`, `rejectExecutionDomains` and
/// `rejectHybridActorMemory`, in that order).
pub(crate) fn reject_declarations(ts: &[Token], int_profile: bool) -> Result<(), Fail> {
    let val = |k: usize| ts.get(k).map(|t| t.value.as_str());
    for i in 0..ts.len() {
        let mut at = i;
        if val(at) == Some("pub") && val(at + 1) == Some("define") {
            at += 1;
        }
        if val(at) != Some("define") {
            continue;
        }
        at += 1;
        if val(at) == Some("pub") {
            at += 1;
        }
        if val(at) == Some("singleton") {
            return fail(
                "HDL_SINGLETON_UNSUPPORTED",
                ts[at].at,
                "ORES-SINGLETON-UNSUPPORTED: application-domain identity, exactly-once publication and fair unique-owner RW memory cannot be emitted as combinational RTL",
            );
        }
    }
    for (k, t) in ts.iter().enumerate() {
        if matches!(t.value.as_str(), "cpu" | "gpu" | "quantum") {
            return fail(
                "HDL_EXECUTION_DOMAIN",
                t.at,
                format!("execution domain {} is reserved and not lowered to RTL; no implicit host fallback", t.value),
            );
        }
        if matches!(t.value.as_str(), "task" | "nb") && val(k + 1) == Some("{") {
            return fail(
                "HDL_EXECUTION_DOMAIN",
                t.at,
                "execution task requires scheduler-aware Future lowering; not lowered to RTL",
            );
        }
    }
    for (i, t) in ts.iter().enumerate() {
        if t.value == "new" && val(i + 1) != Some(EOF) {
            return fail(
                "HDL_ACTOR_MEMORY_UNSUPPORTED",
                t.at,
                "object construction requires typed actor-local heap and ownership lowering",
            );
        }
        if t.value != "pub" && t.value != "define" {
            continue;
        }
        let mut p = i;
        if val(p) == Some("pub") {
            p += 1;
        }
        if val(p) != Some("define") {
            continue;
        }
        p += 1;
        if val(p) == Some("pub") {
            p += 1;
        }
        if !int_profile && matches!(val(p), Some("class" | "actor")) {
            return fail(
                "HDL_ACTOR_MEMORY_UNSUPPORTED",
                ts[p].at,
                "nominal actor and class declarations require Ref32 and lifecycle lowering; no RTL fallback",
            );
        }
    }
    Ok(())
}
