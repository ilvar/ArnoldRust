use crate::{
    parser::Op,
    program::{Instruction, Method, Statement, Value},
    Error,
};
use std::io::{BufRead, Write};

struct Frame<'program, 'source> {
    locals: Vec<i32>,
    blocks: Vec<&'program [Statement<'source>]>,
    destination: Option<usize>,
}

impl<'program, 'source> Frame<'program, 'source> {
    fn new(
        method: &'program Method<'source>,
        mut locals: Vec<i32>,
        destination: Option<usize>,
    ) -> Self {
        locals.resize(method.slots, 0);
        Self {
            locals,
            blocks: vec![&method.body],
            destination,
        }
    }

    fn value(&self, value: Value) -> i32 {
        match value {
            Value::Number(number) => number,
            Value::Variable(slot) => self.locals[slot],
        }
    }
}

pub(crate) fn run(
    main: usize,
    methods: &[Method<'_>],
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result<(), Error> {
    let mut frames = vec![Frame::new(&methods[main], Vec::new(), None)];
    while let Some(frame) = frames.last_mut() {
        let block = frame
            .blocks
            .last_mut()
            .expect("each method ends in a return");
        let current = *block;
        let Some((statement, rest)) = current.split_first() else {
            frame.blocks.pop();
            continue;
        };
        *block = rest;
        let line = statement.line;
        let write_error = |error| Error::at(line, format!("cannot write to stdout: {error}"));
        match &statement.kind {
            Instruction::Assign(slot, first, operations) => {
                let mut value = frame.value(*first);
                for &(operator, rhs) in operations {
                    value = apply(operator, value, frame.value(rhs), line)?;
                }
                frame.locals[*slot] = value;
            }
            Instruction::PrintInt(value) => {
                writeln!(output, "{}", frame.value(*value)).map_err(write_error)?;
            }
            Instruction::PrintText(text) => writeln!(output, "{text}").map_err(write_error)?,
            Instruction::If(test, yes, no) => {
                let branch = if frame.value(*test) != 0 { yes } else { no };
                frame.blocks.push(branch);
            }
            Instruction::While(test, body) => {
                if frame.value(*test) != 0 {
                    // Recheck the condition after this iteration.
                    *frame.blocks.last_mut().unwrap() = current;
                    frame.blocks.push(body);
                }
            }
            Instruction::Call(destination, method, args) => {
                let params = args.iter().map(|&arg| frame.value(arg)).collect();
                frames.push(Frame::new(&methods[*method], params, *destination));
            }
            Instruction::Read(slot) => {
                output.flush().map_err(write_error)?;
                frame.locals[*slot] = read_integer(&mut input, line)?;
            }
            Instruction::Return(value) => {
                let destination = frame.destination;
                let value = value.map(|value| frame.value(value));
                frames.pop();
                if let Some(slot) = destination {
                    let caller = frames.last_mut().expect("a call has a caller");
                    caller.locals[slot] = value.expect("the method returns an integer");
                }
            }
        }
    }
    Ok(())
}

fn apply(operator: Op, left: i32, right: i32, line: usize) -> Result<i32, Error> {
    Ok(match operator {
        Op::Add => left.wrapping_add(right),
        Op::Sub => left.wrapping_sub(right),
        Op::Mul => left.wrapping_mul(right),
        Op::Div if right == 0 => return Err(Error::at(line, "division by zero")),
        Op::Rem if right == 0 => return Err(Error::at(line, "remainder by zero")),
        Op::Div => left.wrapping_div(right),
        Op::Rem => left.wrapping_rem(right),
        Op::Eq => i32::from(left == right),
        Op::Gt => i32::from(left > right),
        Op::Or => i32::from(left != 0 || right != 0),
        Op::And => i32::from(left != 0 && right != 0),
    })
}

fn input_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn read_integer(input: impl BufRead, line: usize) -> Result<i32, Error> {
    let invalid = || Error::at(line, "expected a signed 32-bit integer on stdin");
    let out_of_range = || Error::at(line, "integer on stdin is out of range");
    let mut bytes = input.bytes();
    let mut next = || {
        bytes
            .next()
            .transpose()
            .map_err(|error| Error::at(line, format!("cannot read stdin: {error}")))
    };
    let mut byte = next()?.ok_or_else(invalid)?;
    while input_space(byte) {
        byte = next()?.ok_or_else(invalid)?;
    }
    let negative = byte == b'-';
    if matches!(byte, b'+' | b'-') {
        byte = next()?.ok_or_else(invalid)?;
    }
    if !byte.is_ascii_digit() {
        return Err(invalid());
    }
    // Accumulate negatively so the minimum i32 is representable throughout.
    let mut value = 0i32;
    loop {
        value = value
            .checked_mul(10)
            .and_then(|value| value.checked_sub(i32::from(byte - b'0')))
            .ok_or_else(out_of_range)?;
        if !negative && value == i32::MIN {
            return Err(out_of_range());
        }
        match next()? {
            Some(next) if next.is_ascii_digit() => byte = next,
            Some(next) if !input_space(next) => return Err(invalid()),
            _ => break,
        }
    }
    Ok(if negative { value } else { -value })
}
