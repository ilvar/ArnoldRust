//! Compile ArnoldC into a Linux executable or a self-contained C11 translation unit.

mod c;
mod ir;
mod linux;
mod parser;

use std::fmt;

/// A source error with a one-based ArnoldC line number.
#[derive(Debug)]
pub struct CompileError {
    line: usize,
    message: String,
}

impl CompileError {
    fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for CompileError {}

/// Validate ArnoldC source and emit C11 that can be compiled with a system C compiler.
pub fn compile(source: &str) -> Result<String, CompileError> {
    let methods = parser::parse(source)?;
    Ok(c::generate(&ir::lower(&methods)?))
}

/// Compile ArnoldC directly into a Linux x86-64 ELF image.
pub fn compile_linux_x86_64(source: &str) -> Result<Vec<u8>, CompileError> {
    let methods = parser::parse(source)?;
    linux::generate(&ir::lower(&methods)?)
}
