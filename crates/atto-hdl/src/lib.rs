//! Experimental AttoLang hardware compiler.
//!
//! Pipeline: `.atto` source → [`frontend`] (admission, fail closed) →
//! typed [`hir::Module`] → a back end:
//!
//! * [`backend::sv`]: SystemVerilog, byte-identical to the JavaScript
//!   reference compiler in `src/compiler.mjs` for the scalar profile.
//! * [`backend::mlir`]: CIRCT `hw`/`comb` MLIR, the path toward sequential
//!   (`seq`), streaming (ESI/handshake) and FSM lowering.
//!
//! Scope today is the pure combinational scalar subset only. Unsupported
//! constructs are rejected with the same diagnostic codes as the reference.

pub mod error;
pub mod frontend;
pub mod hir;

pub mod backend {
    pub mod mlir;
    pub mod sv;
}

pub use error::HdlError;
pub use frontend::parse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emit {
    SystemVerilog,
    Mlir,
}

/// Compile admitted source to the requested artifact text.
pub fn compile(source: &str, emit: Emit) -> Result<String, HdlError> {
    let module = parse(source)?;
    Ok(match emit {
        Emit::SystemVerilog => backend::sv::emit(&module),
        Emit::Mlir => backend::mlir::emit(&module),
    })
}
