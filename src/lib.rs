//! Interpret ArnoldC source with caller-provided input and output streams.

mod interpreter;
mod parser;
mod program;

use std::{
    fmt,
    io::{BufRead, Write},
};

/// A source or runtime error with a one-based ArnoldC line number.
#[derive(Debug)]
pub struct Error {
    line: usize,
    message: String,
}

impl Error {
    fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// Validate ArnoldC source and execute its `IT'S SHOWTIME` block.
///
/// Integer input is read from `input`, and `TALK TO THE HAND` writes to `output`.
pub fn interpret(source: &str, input: impl BufRead, output: impl Write) -> Result<(), Error> {
    let (main, methods) = program::resolve(&parser::parse(source)?)?;
    interpreter::run(main, &methods, input, output)
}
