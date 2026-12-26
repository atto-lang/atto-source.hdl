//! Standalone scalar front end, ported from the JavaScript reference
//! (`src/compiler.mjs`, ordinary scalar profile).
//!
//! This is a migration stage, not the end state: the admission contract
//! (`docs/hardware-lowering-admission-v1.md`) requires the canonical
//! AttoLang lexer/parser. Keep everything source-specific behind
//! [`parse`] so that front end can replace this module without touching
//! the IR or back ends.

mod lexer;
mod parser;
mod source;

use crate::error::{Fail, HdlError};
use crate::hir::Module;

/// Parse and admit `.atto` source in the scalar combinational subset.
pub fn parse(text: &str) -> Result<Module, HdlError> {
    let src = source::admit(text).map_err(|f| to_error(text, f))?;
    let result = (|| {
        if source::is_closed_quantity_profile(&src.masked) {
            return crate::error::fail(
                "HDL_PROFILE_NOT_PORTED",
                0,
                "closed checked-quantity profile is implemented only by the JavaScript reference compiler",
            );
        }
        let tokens = lexer::lex(&src)?;
        lexer::reject_declarations(&tokens)?;
        parser::parse_module(&tokens)
    })();
    result.map_err(|f| to_error(text, f))
}

/// Convert a `char`-indexed failure into a UTF-16-offset diagnostic.
fn to_error(text: &str, f: Fail) -> HdlError {
    let offset = text.chars().take(f.at).map(char::len_utf16).sum();
    HdlError {
        code: f.code,
        offset,
        detail: f.detail,
    }
}
