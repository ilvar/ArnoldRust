mod elf;
mod runtime;

use crate::{
    ir::{Method, Statement, Value},
    parser::Op,
    CompileError,
};
use iced_x86::{code_asm::*, IcedError};
use runtime::{Runtime, Uses};

type Result<T, E = IcedError> = std::result::Result<T, E>;

pub(crate) fn generate(methods: &[Method<'_>]) -> Result<Vec<u8>, CompileError> {
    // Parameter displacements, stack frame sizes, and call cleanup must fit in an imm32.
    if methods
        .iter()
        .any(|method| method.slots > (i32::MAX as usize - 16) / 8)
    {
        return Err(CompileError::at(
            1,
            "method has too many variables for x86-64",
        ));
    }
    let generator = Generator::new(methods.len()).map_err(encoding_error)?;
    generator.program(methods).map_err(encoding_error)
}

fn encoding_error(error: IcedError) -> CompileError {
    CompileError::at(1, format!("cannot encode x86-64 executable: {error}"))
}

struct Generator<'a> {
    asm: CodeAssembler,
    methods: Vec<CodeLabel>,
    literals: Vec<(CodeLabel, &'a str)>,
    runtime: Runtime,
    uses: Uses,
}

#[derive(Clone, Copy)]
struct Frame {
    arity: i32,
}

impl Frame {
    // Private ABI: arguments are pushed right to left in eight-byte slots;
    // locals are packed below RBP and integer results are returned in EAX.
    fn slot(self, slot: usize) -> AsmMemoryOperand {
        let slot = slot as i32;
        let offset = if slot < self.arity {
            16 + 8 * slot
        } else {
            -4 * (slot - self.arity + 1)
        };
        dword_ptr(rbp + offset)
    }
}

impl<'a> Generator<'a> {
    fn new(methods: usize) -> Result<Self> {
        let mut asm = CodeAssembler::new(64)?;
        Ok(Self {
            methods: (0..methods).map(|_| asm.create_label()).collect(),
            runtime: Runtime::new(&mut asm),
            asm,
            literals: Vec::new(),
            uses: Uses::default(),
        })
    }

    fn program(mut self, methods: &[Method<'a>]) -> Result<Vec<u8>> {
        self.asm.db(&[0; elf::HEADER_SIZE])?;
        // Put the entry trampoline at a fixed offset; setup depends on which helpers were used.
        let mut entry = self.asm.create_label();
        self.asm.jmp(entry)?;
        let mut main = None;
        for (index, method) in methods.iter().enumerate() {
            if method.name.is_none() {
                main = Some(self.methods[index]);
            }
            self.asm.set_label(&mut self.methods[index])?;
            self.asm.push(rbp)?;
            self.asm.mov(rbp, rsp)?;
            let locals = (method.slots - method.arity) as i32;
            if locals != 0 {
                self.asm.sub(rsp, locals * 4)?;
            }
            self.block(
                &method.body,
                Frame {
                    arity: method.arity as i32,
                },
            )?;
        }
        self.asm.set_label(&mut entry)?;
        if self.uses.read_int {
            runtime::setup_input(&mut self.asm)?;
        }
        self.asm
            .call(main.expect("validated program has a main method"))?;
        runtime::exit(&mut self.asm, 0)?;

        self.runtime.emit(&mut self.asm, &self.uses)?;
        for (mut label, text) in self.literals {
            self.asm.set_label(&mut label)?;
            self.asm.db(text.as_bytes())?;
            self.asm.db(b"\n")?;
        }
        let mut image = self.asm.assemble(0)?;
        elf::write_headers(&mut image);
        Ok(image)
    }

    fn load(&mut self, register: AsmRegister32, value: Value, frame: Frame) -> Result<()> {
        match value {
            Value::Number(0) => self.asm.xor(register, register),
            Value::Number(n) => self.asm.mov(register, n),
            Value::Variable(slot) => self.asm.mov(register, frame.slot(slot)),
        }
    }

    fn bind(&mut self, label: &mut CodeLabel) -> Result<()> {
        self.asm.set_label(label)?;
        // Empty or nested blocks can have different labels at the same address.
        self.asm.zero_bytes()
    }

    fn block(&mut self, statements: &[Statement<'a>], frame: Frame) -> Result<()> {
        for statement in statements {
            match statement {
                Statement::Assign(slot, first, operations) => {
                    self.load(eax, *first, frame)?;
                    for &(op, rhs) in operations {
                        self.load(ecx, rhs, frame)?;
                        self.operation(op)?;
                    }
                    self.asm.mov(frame.slot(*slot), eax)?;
                }
                Statement::PrintInt(value) => {
                    self.uses.print_int = true;
                    self.load(edi, *value, frame)?;
                    self.asm.call(self.runtime.print_int)?;
                }
                Statement::PrintText(text) => {
                    self.uses.text = true;
                    let label = self.asm.create_label();
                    self.literals.push((label, text));
                    self.asm.mov(edi, 1)?;
                    self.asm.lea(rsi, ptr(label))?;
                    self.asm.mov(rdx, text.len() as u64 + 1)?;
                    self.asm.call(self.runtime.write)?;
                }
                Statement::If(test, yes, no) => {
                    let mut otherwise = self.asm.create_label();
                    self.load(eax, *test, frame)?;
                    self.asm.test(eax, eax)?;
                    self.asm.je(otherwise)?;
                    self.block(yes, frame)?;
                    if no.is_empty() {
                        self.bind(&mut otherwise)?;
                    } else {
                        let mut end = self.asm.create_label();
                        self.asm.jmp(end)?;
                        self.bind(&mut otherwise)?;
                        self.block(no, frame)?;
                        self.bind(&mut end)?;
                    }
                }
                Statement::While(test, body) => {
                    let mut start = self.asm.create_label();
                    let mut end = self.asm.create_label();
                    self.bind(&mut start)?;
                    self.load(eax, *test, frame)?;
                    self.asm.test(eax, eax)?;
                    self.asm.je(end)?;
                    self.block(body, frame)?;
                    self.asm.jmp(start)?;
                    self.bind(&mut end)?;
                }
                Statement::Call(dest, method, args) => {
                    for &arg in args.iter().rev() {
                        self.load(eax, arg, frame)?;
                        self.asm.push(rax)?;
                    }
                    self.asm.call(self.methods[*method])?;
                    if !args.is_empty() {
                        self.asm.add(rsp, 8 * args.len() as i32)?;
                    }
                    if let Some(slot) = dest {
                        self.asm.mov(frame.slot(*slot), eax)?;
                    }
                }
                Statement::Read(slot) => {
                    self.uses.read_int = true;
                    self.asm.call(self.runtime.read_int)?;
                    self.asm.mov(frame.slot(*slot), eax)?;
                }
                Statement::Return(value) => {
                    if let Some(value) = value {
                        self.load(eax, *value, frame)?;
                    }
                    self.asm.leave()?;
                    self.asm.ret()?;
                }
            }
        }
        Ok(())
    }

    fn operation(&mut self, op: Op) -> Result<()> {
        match op {
            Op::Add => self.asm.add(eax, ecx),
            Op::Sub => self.asm.sub(eax, ecx),
            Op::Mul => self.asm.imul_2(eax, ecx),
            Op::Div | Op::Rem => {
                let error = if matches!(op, Op::Div) {
                    self.uses.div_zero = true;
                    self.runtime.div_zero
                } else {
                    self.uses.rem_zero = true;
                    self.runtime.rem_zero
                };
                self.asm.test(ecx, ecx)?;
                self.asm.je(error)?;
                // Widen before division: MIN / -1 must wrap, not trap.
                self.asm.movsxd(rax, eax)?;
                self.asm.movsxd(rcx, ecx)?;
                self.asm.cqo()?;
                self.asm.idiv(rcx)?;
                if matches!(op, Op::Rem) {
                    self.asm.mov(eax, edx)?;
                }
                Ok(())
            }
            Op::Eq | Op::Gt => {
                self.asm.cmp(eax, ecx)?;
                if matches!(op, Op::Eq) {
                    self.asm.sete(al)?;
                } else {
                    self.asm.setg(al)?;
                }
                self.asm.movzx(eax, al)
            }
            Op::Or => {
                self.asm.or(eax, ecx)?;
                self.asm.setne(al)?;
                self.asm.movzx(eax, al)
            }
            Op::And => {
                self.asm.test(eax, eax)?;
                self.asm.setne(al)?;
                self.asm.test(ecx, ecx)?;
                self.asm.setne(cl)?;
                self.asm.and(al, cl)?;
                self.asm.movzx(eax, al)
            }
        }
    }
}
