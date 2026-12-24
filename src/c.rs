use crate::ir::{Method, Statement, Value};
use crate::parser::Op;
use std::fmt::{self, Write};

pub(crate) fn generate(methods: &[Method<'_>]) -> String {
    let mut emitter = Emitter {
        methods,
        runtime: Runtime::default(),
        out: String::new(),
    };
    for method in methods {
        header(&mut emitter.out, method);
        emitter.out.push_str(" {\n");
        for slot in method.arity..method.slots {
            writeln!(emitter.out, "int32_t v{slot};").unwrap();
        }
        emitter.block(&method.body, method.name.is_none());
        emitter.out.push_str("}\n");
    }

    let mut output = String::from("#include <inttypes.h>\n#include <stdio.h>\n");
    emitter.runtime.emit(&mut output);
    for method in methods.iter().filter(|method| method.name.is_some()) {
        header(&mut output, method);
        output.push_str(";\n");
    }
    output.push_str(&emitter.out);
    output
}

fn header(out: &mut String, method: &Method<'_>) {
    if let Some(name) = method.name {
        let return_type = if method.returns_value {
            "int32_t"
        } else {
            "void"
        };
        write!(out, "static {return_type} arnold_{name}(").unwrap();
        if method.arity == 0 {
            out.push_str("void");
        }
        for slot in 0..method.arity {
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

struct Emitter<'a, 'b> {
    methods: &'b [Method<'a>],
    runtime: Runtime,
    out: String,
}

impl Emitter<'_, '_> {
    fn block(&mut self, statements: &[Statement<'_>], is_main: bool) {
        for statement in statements {
            match *statement {
                Statement::Assign(slot, first, ref operations) => {
                    let first = CValue(first);
                    if operations.is_empty() {
                        writeln!(self.out, "v{slot} = {first};").unwrap();
                    } else {
                        writeln!(self.out, "{{\nint32_t acc = {first};").unwrap();
                        for &(op, rhs) in operations {
                            self.operation(op, CValue(rhs));
                        }
                        writeln!(self.out, "v{slot} = acc;\n}}").unwrap();
                    }
                }
                Statement::PrintInt(value) => {
                    let value = CValue(value);
                    writeln!(
                        self.out,
                        "printf(\"%\" PRId32 \"\\n\", (int32_t)({value}));"
                    )
                    .unwrap();
                }
                Statement::PrintText(text) => {
                    self.out.push_str("fwrite(");
                    c_string(&mut self.out, text);
                    writeln!(self.out, ", 1, {}, stdout);\nputchar('\\n');", text.len()).unwrap();
                }
                Statement::If(test, ref yes, ref no) => {
                    let test = CValue(test);
                    writeln!(self.out, "if ({test}) {{").unwrap();
                    self.block(yes, is_main);
                    self.out.push_str("} else {\n");
                    self.block(no, is_main);
                    self.out.push_str("}\n");
                }
                Statement::While(test, ref body) => {
                    let test = CValue(test);
                    writeln!(self.out, "while ({test}) {{").unwrap();
                    self.block(body, is_main);
                    self.out.push_str("}\n");
                }
                Statement::Call(slot, index, ref args) => {
                    let name = self.methods[index].name.unwrap();
                    if let Some(slot) = slot {
                        write!(self.out, "v{slot} = ").unwrap();
                    }
                    write!(self.out, "arnold_{name}(").unwrap();
                    for (i, &value) in args.iter().enumerate() {
                        if i != 0 {
                            self.out.push_str(", ");
                        }
                        write!(self.out, "{}", CValue(value)).unwrap();
                    }
                    self.out.push_str(");\n");
                }
                Statement::Read(slot) => {
                    self.runtime.read = true;
                    writeln!(self.out, "v{slot} = arnold_read();").unwrap();
                }
                Statement::Return(Some(value)) => {
                    writeln!(self.out, "return {};", CValue(value)).unwrap();
                }
                Statement::Return(None) => {
                    self.out
                        .push_str(if is_main { "return 0;\n" } else { "return;\n" });
                }
            }
        }
    }

    fn operation(&mut self, operator: Op, rhs: CValue) {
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

struct CValue(Value);

impl fmt::Display for CValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Value::Number(i32::MIN) => f.write_str("INT32_MIN"),
            Value::Number(n) => write!(f, "INT32_C({n})"),
            Value::Variable(slot) => write!(f, "v{slot}"),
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
