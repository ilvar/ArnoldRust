//! Compile ArnoldC into a self-contained C11 translation unit.

mod native;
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
    native::generate(&parser::parse(source)?)
}
