const ELF_HEADER: usize = 64;
const PROGRAM_HEADER: usize = 56;
const PROGRAM_HEADERS: u16 = 2;
pub(super) const HEADER_SIZE: usize = ELF_HEADER + PROGRAM_HEADER * PROGRAM_HEADERS as usize;

pub(super) fn write_headers(image: &mut [u8]) {
    // ELF64, little-endian, position independent; no interpreter or dynamic relocations.
    image[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    image[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    image[18..20].copy_from_slice(&62u16.to_le_bytes()); // EM_X86_64
    image[20..24].copy_from_slice(&1u32.to_le_bytes()); // EV_CURRENT
    image[24..32].copy_from_slice(&(HEADER_SIZE as u64).to_le_bytes()); // e_entry
    image[32..40].copy_from_slice(&(ELF_HEADER as u64).to_le_bytes()); // e_phoff
    image[52..54].copy_from_slice(&(ELF_HEADER as u16).to_le_bytes());
    image[54..56].copy_from_slice(&(PROGRAM_HEADER as u16).to_le_bytes());
    image[56..58].copy_from_slice(&PROGRAM_HEADERS.to_le_bytes());

    // The single RX mapping covers both code and constants. Runtime state lives on the stack.
    let size = (image.len() as u64).to_le_bytes();
    let load = &mut image[ELF_HEADER..ELF_HEADER + PROGRAM_HEADER];
    load[..4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    load[4..8].copy_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
    load[32..40].copy_from_slice(&size); // p_filesz
    load[40..48].copy_from_slice(&size); // p_memsz
    load[48..56].copy_from_slice(&4096u64.to_le_bytes()); // p_align

    let stack = &mut image[ELF_HEADER + PROGRAM_HEADER..HEADER_SIZE];
    stack[..4].copy_from_slice(&0x6474_e551u32.to_le_bytes()); // PT_GNU_STACK
    stack[4..8].copy_from_slice(&6u32.to_le_bytes()); // PF_R | PF_W
}
