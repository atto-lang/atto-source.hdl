//! Differential test against the JavaScript reference compiler.
//!
//! Replays `tests/data/js-corpus.jsonl` (regenerate with
//! `node crates/atto-hdl/parity/record-js-corpus.mjs`). Override the corpus
//! with `ATTO_HDL_PARITY_CORPUS=FILE` to replay a full recording.
//!
//! * Admitted by JS (scalar profile): Rust must admit and emit byte-identical
//!   SystemVerilog.
//! * Rejected by JS: Rust must reject with the same code at the same UTF-16
//!   offset.
//! * Closed checked-quantity profile: not ported yet. Rust must answer
//!   `HDL_PROFILE_NOT_PORTED`; these cases are counted, not compared.

use atto_hdl::backend::sv;
use serde_json::Value;
use std::path::PathBuf;

#[test]
fn rust_matches_js_reference_corpus() {
    let path = std::env::var_os("ATTO_HDL_PARITY_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/js-corpus.jsonl")
        });
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
    let mut lines = text.lines();
    let meta: Value = serde_json::from_str(lines.next().expect("meta line")).unwrap();
    assert!(
        meta.get("meta").is_some(),
        "first line must be corpus metadata"
    );

    let (mut admitted, mut rejected, mut not_ported) = (0usize, 0usize, 0usize);
    let mut mismatches = Vec::new();
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let source = case["source"].as_str().unwrap();
        let rust = atto_hdl::parse(source);
        if let Err(e) = &rust {
            if e.code == "HDL_PROFILE_NOT_PORTED" {
                let js_quantity =
                    case["profile"] == "closed-quantity" || !case["ok"].as_bool().unwrap();
                if js_quantity {
                    not_ported += 1;
                    continue;
                }
            }
        }
        let verdict = match (case["ok"].as_bool().unwrap(), &rust) {
            (true, Ok(module)) => {
                admitted += 1;
                let expected = case["systemVerilog"].as_str().unwrap();
                let actual = sv::emit(module);
                (actual != expected)
                    .then(|| format!("SV differs\n--- js\n{}--- rust\n{}", expected, actual))
            }
            (true, Err(e)) => Some(format!("JS admits, Rust rejects: {}", e)),
            (false, Ok(_)) => Some(format!(
                "JS rejects {} at {}, Rust admits",
                case["code"], case["offset"]
            )),
            (false, Err(e)) => {
                rejected += 1;
                let (code, offset) = (
                    case["code"].as_str().unwrap(),
                    case["offset"].as_u64().unwrap() as usize,
                );
                (e.code != code || e.offset != offset)
                    .then(|| format!("JS {} at {}, Rust {}", code, offset, e))
            }
        };
        if let Some(why) = verdict {
            mismatches.push(format!("source {:?}\n  {}", source, why));
        }
    }
    eprintln!(
        "parity: {} admitted and {} rejected cases match; {} closed-quantity cases not ported; {} mismatches",
        admitted - mismatches.len().min(admitted),
        rejected,
        not_ported,
        mismatches.len()
    );
    assert!(
        admitted >= 100 && rejected >= 100,
        "corpus too small to mean anything"
    );
    if !mismatches.is_empty() {
        let shown: Vec<_> = mismatches.iter().take(25).cloned().collect();
        panic!(
            "{} parity mismatches:\n{}",
            mismatches.len(),
            shown.join("\n")
        );
    }
}
