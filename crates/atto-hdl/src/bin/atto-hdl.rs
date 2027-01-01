//! `atto-hdl [--profile=int] [--emit=sv|--emit=mlir] INPUT.atto [OUTPUT]`
//!
//! `--profile=int` selects files of functions and serial actors over `int` and `bool`.
//! Writes the artifact to OUTPUT (which must not exist yet) or to stdout.
//! Exit codes: 0 success, 1 compile or I/O failure, 2 usage.

use atto_hdl::{compile, compile_int, Emit};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::process::ExitCode;

const MAX_SOURCE_BYTES: u64 = 128 * 1024;
const USAGE: &str = "Usage: atto-hdl [--profile=int] [--emit=sv|--emit=mlir] INPUT.atto [OUTPUT]";

fn read_bounded_source(path: &str) -> Result<String, String> {
    // Do not follow symlinks or block on FIFOs/devices.
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{}: {}", path, e))?;
    if !meta.is_file() || meta.len() > MAX_SOURCE_BYTES {
        return Err("HDL_SOURCE_LIMIT: input must be a regular file at most 128 KiB".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {}", path, e))?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err("HDL_SOURCE_LIMIT: input grew beyond 128 KiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "HDL_SOURCE_LIMIT: source must be valid UTF-8".into())
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let mut emit = Emit::SystemVerilog;
    let mut rest = args;
    let int_profile = rest.first().is_some_and(|a| a == "--profile=int");
    if int_profile {
        rest = &rest[1..];
    }
    if let Some(flag) = rest.first().filter(|a| a.starts_with("--emit=")) {
        emit = match flag.as_str() {
            "--emit=sv" => Emit::SystemVerilog,
            "--emit=mlir" => Emit::Mlir,
            _ => return Err((2, USAGE.into())),
        };
        rest = &rest[1..];
    }
    if rest.is_empty() || rest.len() > 2 || rest.iter().any(|a| a.starts_with("--")) {
        return Err((2, USAGE.into()));
    }
    let source = read_bounded_source(&rest[0]).map_err(|e| (1, e))?;
    let compile = if int_profile { compile_int } else { compile };
    let artifact = compile(&source, emit).map_err(|e| (1, e.to_string()))?;
    match rest.get(1) {
        Some(out) => {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out)
                .and_then(|mut f| f.write_all(artifact.as_bytes()))
                .map_err(|e| (1, format!("{}: {}", out, e)))?;
            eprintln!(
                "Experimental {} generated at {}",
                if emit == Emit::Mlir { "MLIR" } else { "RTL" },
                out
            );
        }
        None => print!("{}", artifact),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("{}", message);
            ExitCode::from(code)
        }
    }
}
