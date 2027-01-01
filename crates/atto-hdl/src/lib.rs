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
//! A second profile, [`parse_int`] → [`int_hir::Library`], compiles files of
//! functions and serial actors over signed 64-bit `int` and `bool`. The
//! reference has no equivalent.
//!
//! Only actors are clocked; everything else is combinational. Unsupported constructs are
//! rejected, in the scalar profile with the same diagnostic codes as the
//! reference.

pub mod error;
pub mod frontend;
pub mod hir;
pub mod int_hir;
pub mod steps;

pub mod backend {
    pub mod int_mlir;
    pub mod int_sv;
    pub mod mlir;
    pub mod sv;
}

pub use error::HdlError;
pub use frontend::{parse, parse_int};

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

/// Compile a file in the `int` profile to the requested artifact text.
pub fn compile_int(source: &str, emit: Emit) -> Result<String, HdlError> {
    let library = parse_int(source)?;
    Ok(match emit {
        Emit::SystemVerilog => backend::int_sv::emit(&library),
        Emit::Mlir => backend::int_mlir::emit(&library),
    })
}
