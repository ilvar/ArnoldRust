use iced_x86::{code_asm::*, IcedError};

const SYS_READ: i32 = 0;
const SYS_WRITE: i32 = 1;
const SYS_EXIT: i32 = 60;
const EINTR: i32 = 4;

// r15 points to two words of input state followed by the buffer itself.
const INPUT_POSITION: i32 = 0;
const INPUT_COUNT: i32 = 8;
const INPUT_DATA: i32 = 16;
const INPUT_CAPACITY: i32 = 4096;

pub(super) struct Runtime {
    pub(super) write: CodeLabel,
    pub(super) print_int: CodeLabel,
    pub(super) read_int: CodeLabel,
    pub(super) div_zero: CodeLabel,
    pub(super) rem_zero: CodeLabel,
}

#[derive(Default)]
pub(super) struct Uses {
    pub(super) text: bool,
    pub(super) print_int: bool,
    pub(super) read_int: bool,
    pub(super) div_zero: bool,
    pub(super) rem_zero: bool,
}

impl Runtime {
    pub(super) fn new(asm: &mut CodeAssembler) -> Self {
        Self {
            write: asm.create_label(),
            print_int: asm.create_label(),
            read_int: asm.create_label(),
            div_zero: asm.create_label(),
            rem_zero: asm.create_label(),
        }
    }

    pub(super) fn emit(self, asm: &mut CodeAssembler, uses: &Uses) -> Result<(), IcedError> {
        let has_failures = uses.read_int || uses.div_zero || uses.rem_zero;
        if uses.text || uses.print_int || has_failures {
            emit_write(asm, self.write)?;
        }
        if uses.print_int {
            emit_print_int(asm, self.print_int, self.write)?;
        }
        if !has_failures {
            return Ok(());
        }

        let [invalid, range] = if uses.read_int {
            let invalid = asm.create_label();
            let range = asm.create_label();
            emit_read_int(asm, self.read_int, invalid, range)?;
            [
                Some(Failure::new(
                    asm,
                    invalid,
                    b"expected a signed 32-bit integer on stdin\n",
                )),
                Some(Failure::new(
                    asm,
                    range,
                    b"integer on stdin is out of range\n",
                )),
            ]
        } else {
            [None, None]
        };
        let failures = [
            invalid,
            range,
            uses.div_zero
                .then(|| Failure::new(asm, self.div_zero, b"division by zero\n")),
            uses.rem_zero
                .then(|| Failure::new(asm, self.rem_zero, b"remainder by zero\n")),
        ];
        emit_failures(asm, self.write, failures)
    }
}

pub(super) fn setup_input(asm: &mut CodeAssembler) -> Result<(), IcedError> {
    asm.sub(rsp, INPUT_DATA + INPUT_CAPACITY)?;
    asm.mov(r15, rsp)?;
    asm.mov(qword_ptr(r15 + INPUT_POSITION), 0)?;
    asm.mov(qword_ptr(r15 + INPUT_COUNT), 0)
}

pub(super) fn exit(asm: &mut CodeAssembler, status: i32) -> Result<(), IcedError> {
    asm.mov(edi, status)?;
    asm.mov(eax, SYS_EXIT)?;
    asm.syscall()?;
    asm.ud2()
}

fn emit_write(asm: &mut CodeAssembler, mut entry: CodeLabel) -> Result<(), IcedError> {
    let mut attempt = asm.create_label();
    let mut done = asm.create_label();

    asm.set_label(&mut entry)?;
    asm.test(rdx, rdx)?;
    asm.jz(done)?;
    asm.set_label(&mut attempt)?;
    asm.mov(eax, SYS_WRITE)?;
    asm.syscall()?;
    asm.cmp(rax, -EINTR)?;
    asm.je(attempt)?;
    asm.test(rax, rax)?;
    asm.jle(done)?;
    asm.add(rsi, rax)?;
    asm.sub(rdx, rax)?;
    asm.jnz(attempt)?;
    asm.set_label(&mut done)?;
    asm.ret()
}

fn emit_print_int(
    asm: &mut CodeAssembler,
    mut entry: CodeLabel,
    write: CodeLabel,
) -> Result<(), IcedError> {
    // At most ten digits, a sign, and a newline; keep the stack aligned for the call.
    const FRAME: i32 = 24;
    let mut magnitude = asm.create_label();
    let mut digit = asm.create_label();
    let mut output = asm.create_label();

    asm.set_label(&mut entry)?;
    asm.sub(rsp, FRAME)?;
    asm.lea(rsi, ptr(rsp + FRAME - 1))?;
    asm.mov(byte_ptr(rsi), b'\n' as i32)?;
    asm.mov(eax, edi)?;
    asm.test(edi, edi)?;
    asm.jns(magnitude)?;
    // Unsigned division also handles abs(i32::MIN), which has only the high bit set.
    asm.neg(eax)?;
    asm.set_label(&mut magnitude)?;
    asm.mov(ecx, 10)?;
    asm.set_label(&mut digit)?;
    asm.xor(edx, edx)?;
    asm.div(ecx)?;
    asm.add(dl, b'0' as i32)?;
    asm.dec(rsi)?;
    asm.mov(byte_ptr(rsi), dl)?;
    asm.test(eax, eax)?;
    asm.jnz(digit)?;
    asm.test(edi, edi)?;
    asm.jns(output)?;
    asm.dec(rsi)?;
    asm.mov(byte_ptr(rsi), b'-' as i32)?;
    asm.set_label(&mut output)?;
    asm.lea(rdx, ptr(rsp + FRAME))?;
    asm.sub(rdx, rsi)?;
    asm.mov(edi, 1)?;
    asm.call(write)?;
    asm.add(rsp, FRAME)?;
    asm.ret()
}

fn emit_read_int(
    asm: &mut CodeAssembler,
    mut entry: CodeLabel,
    invalid: CodeLabel,
    range: CodeLabel,
) -> Result<(), IcedError> {
    let mut next_byte = asm.create_label();
    let mut skip_space = asm.create_label();
    let mut check_plus = asm.create_label();
    let mut after_sign = asm.create_label();
    let mut first_digit = asm.create_label();
    let mut digit = asm.create_label();
    let mut done = asm.create_label();
    let mut return_value = asm.create_label();

    asm.set_label(&mut entry)?;
    asm.xor(r8d, r8d)?;
    asm.set_label(&mut skip_space)?;
    asm.call(next_byte)?;
    asm.cmp(eax, b' ' as i32)?;
    asm.je(skip_space)?;
    // The remaining ASCII whitespace is the contiguous set 9 through 13.
    asm.lea(edx, ptr(rax - 9))?;
    asm.cmp(edx, 4)?;
    asm.jbe(skip_space)?;

    // r9 holds the permitted magnitude; a minus sign allows one more than i32::MAX.
    asm.mov(r9d, i32::MAX)?;
    asm.cmp(eax, b'-' as i32)?;
    asm.jne(check_plus)?;
    asm.inc(r9d)?;
    asm.jmp(after_sign)?;
    asm.set_label(&mut check_plus)?;
    asm.cmp(eax, b'+' as i32)?;
    asm.jne(first_digit)?;
    asm.set_label(&mut after_sign)?;
    asm.call(next_byte)?;
    asm.set_label(&mut first_digit)?;
    asm.sub(eax, b'0' as i32)?;
    asm.cmp(eax, 9)?;
    asm.ja(invalid)?;

    asm.set_label(&mut digit)?;
    // The preceding magnitude was at most 2^31, so this step fits in 64 bits.
    asm.imul_3(r8, r8, 10)?;
    asm.add(r8, rax)?;
    asm.cmp(r8, r9)?;
    asm.ja(range)?;
    asm.call(next_byte)?;
    asm.mov(edx, eax)?;
    asm.sub(eax, b'0' as i32)?;
    asm.cmp(eax, 9)?;
    asm.jbe(digit)?;
    asm.test(edx, edx)?;
    asm.js(done)?;
    asm.cmp(edx, b' ' as i32)?;
    asm.je(done)?;
    asm.sub(edx, 9)?;
    asm.cmp(edx, 4)?;
    asm.ja(invalid)?;

    asm.set_label(&mut done)?;
    asm.mov(eax, r8d)?;
    asm.cmp(r9d, i32::MAX)?;
    asm.je(return_value)?;
    asm.neg(eax)?;
    asm.set_label(&mut return_value)?;
    asm.ret()?;

    emit_next_byte(asm, &mut next_byte)
}

// Return a zero-extended byte or -1 at EOF, preserving the parser's r8 and r9.
fn emit_next_byte(asm: &mut CodeAssembler, entry: &mut CodeLabel) -> Result<(), IcedError> {
    let mut refill = asm.create_label();
    let mut take = asm.create_label();
    let mut eof = asm.create_label();

    asm.set_label(entry)?;
    asm.mov(rdx, qword_ptr(r15 + INPUT_POSITION))?;
    asm.cmp(rdx, qword_ptr(r15 + INPUT_COUNT))?;
    asm.jb(take)?;
    asm.set_label(&mut refill)?;
    asm.mov(eax, SYS_READ)?;
    asm.xor(edi, edi)?;
    asm.lea(rsi, ptr(r15 + INPUT_DATA))?;
    asm.mov(edx, INPUT_CAPACITY)?;
    asm.syscall()?;
    asm.cmp(rax, -EINTR)?;
    asm.je(refill)?;
    asm.test(rax, rax)?;
    asm.jle(eof)?;
    asm.mov(qword_ptr(r15 + INPUT_COUNT), rax)?;
    asm.xor(edx, edx)?;
    asm.set_label(&mut take)?;
    asm.movzx(eax, byte_ptr(r15 + rdx + INPUT_DATA))?;
    asm.inc(rdx)?;
    asm.mov(qword_ptr(r15 + INPUT_POSITION), rdx)?;
    asm.ret()?;
    asm.set_label(&mut eof)?;
    asm.mov(eax, -1)?;
    asm.ret()
}

struct Failure {
    entry: CodeLabel,
    data: CodeLabel,
    message: &'static [u8],
}

impl Failure {
    fn new(asm: &mut CodeAssembler, entry: CodeLabel, message: &'static [u8]) -> Self {
        Self {
            entry,
            data: asm.create_label(),
            message,
        }
    }
}

fn emit_failures(
    asm: &mut CodeAssembler,
    write: CodeLabel,
    mut failures: [Option<Failure>; 4],
) -> Result<(), IcedError> {
    let mut fail = asm.create_label();
    for failure in failures.iter_mut().flatten() {
        asm.set_label(&mut failure.entry)?;
        asm.lea(rsi, ptr(failure.data))?;
        asm.mov(edx, failure.message.len() as i32)?;
        asm.jmp(fail)?;
    }

    asm.set_label(&mut fail)?;
    asm.mov(edi, 2)?;
    asm.call(write)?;
    exit(asm, 1)?;

    for failure in failures.iter_mut().flatten() {
        asm.set_label(&mut failure.data)?;
        asm.db(failure.message)?;
    }
    Ok(())
}
