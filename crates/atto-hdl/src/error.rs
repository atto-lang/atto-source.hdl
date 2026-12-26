use std::fmt;

/// A fail-closed compiler diagnostic.
///
/// `offset` is counted in UTF-16 code units from the start of the source, so
/// diagnostics line up with the JavaScript reference compiler
/// (`src/compiler.mjs`) during the migration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdlError {
    pub code: &'static str,
    pub offset: usize,
    pub detail: String,
}

impl fmt::Display for HdlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at offset {}: {}",
            self.code, self.offset, self.detail
        )
    }
}

impl std::error::Error for HdlError {}

/// Diagnostic located by `char` index; converted to UTF-16 at the API edge.
#[derive(Debug)]
pub(crate) struct Fail {
    pub code: &'static str,
    pub at: usize,
    pub detail: String,
}

pub(crate) fn fail<T>(code: &'static str, at: usize, detail: impl Into<String>) -> Result<T, Fail> {
    Err(Fail {
        code,
        at,
        detail: detail.into(),
    })
}
