use crate::parser::{Kind, Method, Op, Operand, Statement};
use crate::CompileError;
use std::{collections::HashMap, fmt::Write};

type Result<T, E = CompileError> = std::result::Result<T, E>;

#[derive(Clone, Copy)]
struct Signature {
    arity: usize,
    returns_value: bool,
}

pub(crate) fn generate(methods: &[Method<'_>]) -> Result<String> {
    let mut signatures = HashMap::new();
    let mut main = false;
    for method in methods {
        if let Some(name) = method.name {
            let signature = Signature {
                arity: method.params.len(),
                returns_value: method.returns_value,
            };
            if signatures.insert(name, signature).is_some() {
                return Err(CompileError::at(
                    method.line,
                    format!("duplicate method {name}"),
                ));
            }
        } else if std::mem::replace(&mut main, true) {
            return Err(CompileError::at(method.line, "duplicate IT'S SHOWTIME"));
        }
    }
    if !main {
        return Err(CompileError::at(1, "missing IT'S SHOWTIME"));
    }

    let mut runtime = Runtime::default();
    let mut body = String::new();
    let mut functions = String::new();
    for method in methods {
        let mut function = Function {
            signatures: &signatures,
            variables: HashMap::new(),
            initialized: Vec::new(),
            ret: match (method.name, method.returns_value) {
                (None, _) => Return::Main,
                (Some(_), true) => Return::Value,
                (Some(_), false) => Return::Void,
            },
            runtime: &mut runtime,
            out: &mut body,
        };
        for param in &method.params {
            let slot = function.declare(param, method.line)?;
            function.initialize(slot);
        }
        let falls_through = function.block(&method.body)?;
        let locals = function.variables.len();
        let implicit_return = match function.ret {
            Return::Main => "return 0;\n",
            Return::Value => "return 1;\n",
            Return::Void => "",
        };
        header(&mut functions, method);
        functions.push_str(" {\n");
        for slot in method.params.len()..locals {
            writeln!(functions, "int32_t v{slot};").unwrap();
        }
        functions.push_str(&body);
        body.clear();
        if falls_through {
            functions.push_str(implicit_return);
        }
        functions.push_str("}\n");
    }

    let mut output = String::from("#include <inttypes.h>\n#include <stdio.h>\n");
    runtime.emit(&mut output);
    for method in methods.iter().filter(|method| method.name.is_some()) {
        header(&mut output, method);
        output.push_str(";\n");
    }
    output.push_str(&functions);
    Ok(output)
}

fn header(out: &mut String, method: &Method<'_>) {
    if let Some(name) = method.name {
        let return_type = if method.returns_value {
            "int32_t"
        } else {
            "void"
        };
        write!(out, "static {return_type} arnold_{name}(").unwrap();
        if method.params.is_empty() {
            out.push_str("void");
        }
        for slot in 0..method.params.len() {
            if slot != 0 {
                out.push_str(", ");
            }
            write!(out, "int32_t v{slot}").unwrap();
        }
        out.push(')');
    } else {
        out.push_str("int main(void)");
    }
}

#[derive(Clone, Copy)]
enum Return {
    Main,
    Value,
    Void,
}

struct Function<'a, 'b> {
    signatures: &'b HashMap<&'a str, Signature>,
    variables: HashMap<&'a str, usize>,
    initialized: Vec<bool>,
    ret: Return,
    runtime: &'b mut Runtime,
    out: &'b mut String,
}

impl<'a> Function<'a, '_> {
    fn declare(&mut self, name: &'a str, line: usize) -> Result<usize> {
        let slot = self.variables.len();
        match self.variables.entry(name) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(slot);
                Ok(slot)
            }
            std::collections::hash_map::Entry::Occupied(_) => {
                Err(CompileError::at(line, format!("duplicate variable {name}")))
            }
        }
    }

    fn variable(&self, name: &str, line: usize) -> Result<usize> {
        self.variables
            .get(name)
            .copied()
            .ok_or_else(|| CompileError::at(line, format!("variable {name} has not been declared")))
    }

    fn initialize(&mut self, slot: usize) {
        if self.initialized.len() <= slot {
            self.initialized.resize(slot + 1, false);
        }
        self.initialized[slot] = true;
    }

    fn operand(&self, value: Operand<'_>, line: usize) -> Result<Value> {
        match value {
            Operand::Number(n) => Ok(Value::Number(n)),
            Operand::Variable(name) => {
                let slot = self.variable(name, line)?;
                if self.initialized.get(slot) != Some(&true) {
                    return Err(CompileError::at(
                        line,
                        format!("variable {name} may be uninitialized"),
                    ));
                }
                Ok(Value::Variable(slot))
            }
        }
    }

    fn block(&mut self, statements: &[Statement<'a>]) -> Result<bool> {
        let mut falls_through = true;
        for statement in statements {
            falls_through &= self.statement(statement)?;
        }
        Ok(falls_through)
    }

    fn statement(&mut self, statement: &Statement<'a>) -> Result<bool> {
        let line = statement.line;
        match &statement.kind {
            Kind::Declare(name, value) => {
                let value = self.operand(*value, line)?;
                let slot = self.declare(name, line)?;
                writeln!(self.out, "v{slot} = {value};").unwrap();
                self.initialize(slot);
            }
            Kind::Assign(name, first, operations) => {
                let slot = self.variable(name, line)?;
                let first = self.operand(*first, line)?;
                writeln!(self.out, "{{\nint32_t acc = {first};").unwrap();
                for &(operator, rhs) in operations {
                    let rhs = self.operand(rhs, line)?;
                    self.operation(operator, rhs);
                }
                writeln!(self.out, "v{slot} = acc;\n}}").unwrap();
                self.initialize(slot);
            }
            Kind::PrintInt(value) => {
                let value = self.operand(*value, line)?;
                writeln!(
                    self.out,
                    "printf(\"%\" PRId32 \"\\n\", (int32_t)({value}));"
                )
                .unwrap();
            }
            Kind::PrintText(text) => {
                self.out.push_str("fwrite(");
                c_string(self.out, text);
                writeln!(self.out, ", 1, {}, stdout);\nputchar('\\n');", text.len()).unwrap();
            }
            Kind::If(test, yes, no) => {
                let test = self.operand(*test, line)?;
                writeln!(self.out, "if ({test}) {{").unwrap();
                let entry = self.initialized.clone();
                let yes_falls = self.block(yes)?;
                let yes_initialized = std::mem::replace(&mut self.initialized, entry);
                self.out.push_str("} else {\n");
                let no_falls = self.block(no)?;
                self.out.push_str("}\n");
                if !no_falls {
                    self.initialized = yes_initialized;
                } else if yes_falls {
                    for (slot, initialized) in self.initialized.iter_mut().enumerate() {
                        *initialized &= yes_initialized.get(slot) == Some(&true);
                    }
                }
                return Ok(yes_falls || no_falls);
            }
            Kind::While(test, body) => {
                let test = self.operand(*test, line)?;
                writeln!(self.out, "while ({test}) {{").unwrap();
                let entry = self.initialized.clone();
                self.block(body)?;
                self.initialized = entry;
                self.out.push_str("}\n");
            }
            Kind::Call(dest, name, args) => {
                let signature = self.signatures.get(name).ok_or_else(|| {
                    CompileError::at(line, format!("method {name} has not been declared"))
                })?;
                if args.len() != signature.arity {
                    return Err(CompileError::at(
                        line,
                        format!(
                            "method {name} expects {} arguments, got {}",
                            signature.arity,
                            args.len()
                        ),
                    ));
                }
                let slot = if let Some(dest) = dest {
                    if !signature.returns_value {
                        return Err(CompileError::at(
                            line,
                            format!("method {name} does not return a value"),
                        ));
                    }
                    Some(self.variable(dest, line)?)
                } else {
                    None
                };
                if let Some(slot) = slot {
                    write!(self.out, "v{slot} = ").unwrap();
                }
                write!(self.out, "arnold_{name}(").unwrap();
                for (i, operand) in args.iter().enumerate() {
                    let value = self.operand(*operand, line)?;
                    if i != 0 {
                        self.out.push_str(", ");
                    }
                    write!(self.out, "{value}").unwrap();
                }
                self.out.push_str(");\n");
                if let Some(slot) = slot {
                    self.initialize(slot);
                }
            }
            Kind::Read(dest) => {
                let slot = self.variable(dest, line)?;
                self.runtime.read = true;
                self.initialize(slot);
                writeln!(self.out, "v{slot} = arnold_read();").unwrap();
            }
            Kind::Return(value) => {
                match (self.ret, value) {
                    (Return::Main, None) => self.out.push_str("return 0;\n"),
                    (Return::Void, None) => self.out.push_str("return;\n"),
                    (Return::Value, Some(value)) => {
                        let value = self.operand(*value, line)?;
                        writeln!(self.out, "return {value};").unwrap();
                    }
                    (Return::Value, None) => {
                        return Err(CompileError::at(line, "integer method must return a value"));
                    }
                    (_, Some(_)) => {
                        return Err(CompileError::at(line, "void method cannot return a value"));
                    }
                }
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn operation(&mut self, operator: Op, rhs: Value) {
        let op = match operator {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Div => {
                self.runtime.div = true;
                writeln!(self.out, "acc = arnold_div(acc, {rhs});").unwrap();
                return;
            }
            Op::Rem => {
                self.runtime.rem = true;
                writeln!(self.out, "acc = arnold_rem(acc, {rhs});").unwrap();
                return;
            }
            Op::Eq => "==",
            Op::Gt => ">",
            Op::Or => "||",
            Op::And => "&&",
        };
        if matches!(operator, Op::Add | Op::Sub | Op::Mul) {
            self.runtime.wrap = true;
            writeln!(self.out, "acc = arnold_wrap((int64_t)acc {op} {rhs});").unwrap();
        } else {
            writeln!(self.out, "acc = acc {op} {rhs};").unwrap();
        }
    }
}

enum Value {
    Number(i32),
    Variable(usize),
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(i32::MIN) => f.write_str("INT32_MIN"),
            Self::Number(n) => write!(f, "INT32_C({n})"),
            Self::Variable(slot) => write!(f, "v{slot}"),
        }
    }
}

fn c_string(out: &mut String, text: &str) {
    out.push('"');
    for b in text.bytes() {
        match b {
            b' '..=b'~' if !matches!(b, b'"' | b'\\' | b'?') => out.push(char::from(b)),
            _ => write!(out, "\\{b:03o}").unwrap(),
        }
    }
    out.push('"');
}

#[derive(Default)]
struct Runtime {
    wrap: bool,
    div: bool,
    rem: bool,
    read: bool,
}

impl Runtime {
    fn emit(&self, out: &mut String) {
        if self.div || self.rem || self.read {
            out.push_str(
                r#"#include <stdlib.h>
static void arnold_fail(const char *error) {
    fputs(error, stderr);
    fputc('\n', stderr);
    exit(EXIT_FAILURE);
}
"#,
            );
        }
        if self.wrap {
            out.push_str(
                r#"static int32_t arnold_wrap(int64_t value) {
    uint32_t bits = (uint32_t)value;
    return bits <= INT32_MAX ? (int32_t)bits : (int32_t)((int64_t)bits - INT64_C(4294967296));
}
"#,
            );
        }
        if self.div {
            out.push_str(
                r#"static int32_t arnold_div(int32_t a, int32_t b) {
    if (b == 0) arnold_fail("division by zero");
    return a == INT32_MIN && b == -1 ? INT32_MIN : a / b;
}
"#,
            );
        }
        if self.rem {
            out.push_str(
                r#"static int32_t arnold_rem(int32_t a, int32_t b) {
    if (b == 0) arnold_fail("remainder by zero");
    return a == INT32_MIN && b == -1 ? 0 : a % b;
}
"#,
            );
        }
        if self.read {
            out.push_str(
                r#"#include <ctype.h>
static int32_t arnold_read(void) {
    fflush(stdout);
    int c;
    do { c = getchar(); } while (c != EOF && isspace(c));
    int negative = c == '-';
    if (negative || c == '+') c = getchar();
    if (c < '0' || c > '9') arnold_fail("expected a signed 32-bit integer on stdin");
    uint32_t value = 0;
    uint32_t limit = negative ? UINT32_C(2147483648) : INT32_MAX;
    do {
        uint32_t digit = (uint32_t)(c - '0');
        if (value > (limit - digit) / 10) arnold_fail("integer on stdin is out of range");
        value = value * 10 + digit;
        c = getchar();
    } while (c >= '0' && c <= '9');
    if (c != EOF && !isspace(c)) arnold_fail("expected a signed 32-bit integer on stdin");
    return negative ? (int32_t)-(int64_t)value : (int32_t)value;
}
"#,
            );
        }
    }
}
