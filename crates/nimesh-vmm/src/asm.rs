use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reg16 {
    Ax = 0,
    Cx = 1,
    Dx = 2,
    Bx = 3,
    Sp = 4,
    Bp = 5,
    Si = 6,
    Di = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reg8 {
    Al = 0,
    Cl = 1,
    Dl = 2,
    Bl = 3,
    Ah = 4,
    Ch = 5,
    Dh = 6,
    Bh = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sreg {
    Es = 0,
    Cs = 1,
    Ss = 2,
    Ds = 3,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsmError {
    UnboundLabel(usize),
    LabelRebound(usize),
    JumpOutOfRange { at: usize, distance: i64 },
    AddressOverflow { label: usize, address: u64 },
}

impl fmt::Display for AsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AsmError::UnboundLabel(l) => write!(f, "label {l} was never bound"),
            AsmError::LabelRebound(l) => write!(f, "label {l} was bound twice"),
            AsmError::JumpOutOfRange { at, distance } => {
                write!(f, "short jump at byte {at} needs distance {distance}")
            }
            AsmError::AddressOverflow { label, address } => {
                write!(f, "label {label} resolves to 0x{address:x}, beyond 16 bits")
            }
        }
    }
}

enum Fixup {
    Rel8 { at: usize, label: Label },
    Abs16 { at: usize, label: Label },
}

pub struct Assembler {
    origin: u16,
    code: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<Fixup>,
    pool: Vec<(Label, Vec<u8>)>,
    error: Option<AsmError>,
}

impl Assembler {
    pub fn new(origin: u16) -> Assembler {
        Assembler {
            origin,
            code: Vec::new(),
            labels: Vec::new(),
            fixups: Vec::new(),
            pool: Vec::new(),
            error: None,
        }
    }

    pub fn len(&self) -> usize {
        self.code.len()
    }

    pub fn is_empty(&self) -> bool {
        self.code.is_empty()
    }

    pub fn new_label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn bind(&mut self, label: Label) -> &mut Self {
        if self.labels[label.0].is_some() {
            self.error.get_or_insert(AsmError::LabelRebound(label.0));
        } else {
            self.labels[label.0] = Some(self.code.len());
        }
        self
    }

    pub fn data(&mut self, bytes: &[u8]) -> Label {
        let label = self.new_label();
        self.pool.push((label, bytes.to_vec()));
        label
    }

    fn emit(&mut self, bytes: &[u8]) -> &mut Self {
        self.code.extend_from_slice(bytes);
        self
    }

    fn short_jump(&mut self, opcode: u8, label: Label) -> &mut Self {
        self.emit(&[opcode]);
        self.fixups.push(Fixup::Rel8 { at: self.code.len(), label });
        self.emit(&[0])
    }

    pub fn mov_r16_imm(&mut self, r: Reg16, value: u16) -> &mut Self {
        let [lo, hi] = value.to_le_bytes();
        self.emit(&[0xB8 + r as u8, lo, hi])
    }

    pub fn mov_r16_label(&mut self, r: Reg16, label: Label) -> &mut Self {
        self.emit(&[0xB8 + r as u8]);
        self.fixups.push(Fixup::Abs16 { at: self.code.len(), label });
        self.emit(&[0, 0])
    }

    pub fn mov_r8_imm(&mut self, r: Reg8, value: u8) -> &mut Self {
        self.emit(&[0xB0 + r as u8, value])
    }

    pub fn mov_sreg_r16(&mut self, s: Sreg, r: Reg16) -> &mut Self {
        self.emit(&[0x8E, 0xC0 | ((s as u8) << 3) | r as u8])
    }

    pub fn mov_moffs_al(&mut self, addr: u16) -> &mut Self {
        let [lo, hi] = addr.to_le_bytes();
        self.emit(&[0xA2, lo, hi])
    }

    pub fn mov_al_moffs(&mut self, addr: u16) -> &mut Self {
        let [lo, hi] = addr.to_le_bytes();
        self.emit(&[0xA0, lo, hi])
    }

    pub fn lodsb(&mut self) -> &mut Self {
        self.emit(&[0xAC])
    }

    pub fn stosb(&mut self) -> &mut Self {
        self.emit(&[0xAA])
    }

    pub fn test_al_al(&mut self) -> &mut Self {
        self.emit(&[0x84, 0xC0])
    }

    pub fn test_al_imm(&mut self, value: u8) -> &mut Self {
        self.emit(&[0xA8, value])
    }

    pub fn cmp_al_imm(&mut self, value: u8) -> &mut Self {
        self.emit(&[0x3C, value])
    }

    pub fn inc_r16(&mut self, r: Reg16) -> &mut Self {
        self.emit(&[0x40 + r as u8])
    }

    pub fn dec_r16(&mut self, r: Reg16) -> &mut Self {
        self.emit(&[0x48 + r as u8])
    }

    pub fn jz(&mut self, label: Label) -> &mut Self {
        self.short_jump(0x74, label)
    }

    pub fn jnz(&mut self, label: Label) -> &mut Self {
        self.short_jump(0x75, label)
    }

    pub fn jmp(&mut self, label: Label) -> &mut Self {
        self.short_jump(0xEB, label)
    }

    pub fn loop_cx(&mut self, label: Label) -> &mut Self {
        self.short_jump(0xE2, label)
    }

    pub fn out_dx_al(&mut self) -> &mut Self {
        self.emit(&[0xEE])
    }

    pub fn out_imm_al(&mut self, port: u8) -> &mut Self {
        self.emit(&[0xE6, port])
    }

    pub fn in_al_dx(&mut self) -> &mut Self {
        self.emit(&[0xEC])
    }

    pub fn in_al_imm(&mut self, port: u8) -> &mut Self {
        self.emit(&[0xE4, port])
    }

    pub fn hlt(&mut self) -> &mut Self {
        self.emit(&[0xF4])
    }

    pub fn cli(&mut self) -> &mut Self {
        self.emit(&[0xFA])
    }

    pub fn nop(&mut self) -> &mut Self {
        self.emit(&[0x90])
    }

    pub fn finish(mut self) -> Result<Vec<u8>, AsmError> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        for (label, bytes) in std::mem::take(&mut self.pool) {
            self.labels[label.0] = Some(self.code.len());
            self.code.extend_from_slice(&bytes);
        }
        for fixup in &self.fixups {
            match *fixup {
                Fixup::Rel8 { at, label } => {
                    let target = self.labels[label.0].ok_or(AsmError::UnboundLabel(label.0))?;
                    let distance = target as i64 - (at as i64 + 1);
                    if !(-128..=127).contains(&distance) {
                        return Err(AsmError::JumpOutOfRange { at, distance });
                    }
                    self.code[at] = distance as i8 as u8;
                }
                Fixup::Abs16 { at, label } => {
                    let target = self.labels[label.0].ok_or(AsmError::UnboundLabel(label.0))?;
                    let address = self.origin as u64 + target as u64;
                    if address > 0xffff {
                        return Err(AsmError::AddressOverflow { label: label.0, address });
                    }
                    self.code[at..at + 2].copy_from_slice(&(address as u16).to_le_bytes());
                }
            }
        }
        Ok(self.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_a_print_loop_like_gnu_as() {
        let mut a = Assembler::new(0x1000);
        let msg = a.data(b"ok\0");
        let top = a.new_label();
        let done = a.new_label();
        a.mov_r16_imm(Reg16::Dx, 0x3f8).mov_r16_label(Reg16::Si, msg);
        a.bind(top).lodsb().test_al_al().jz(done).out_dx_al().jmp(top);
        a.bind(done).mov_r8_imm(Reg8::Al, 0).out_imm_al(0xf4).hlt();
        let code = a.finish().unwrap();
        assert_eq!(
            code,
            vec![
                0xBA, 0xF8, 0x03, 0xBE, 0x13, 0x10, 0xAC, 0x84, 0xC0, 0x74, 0x03, 0xEE, 0xEB,
                0xF8, 0xB0, 0x00, 0xE6, 0xF4, 0xF4, b'o', b'k', 0
            ]
        );
    }

    #[test]
    fn encodes_register_and_memory_forms() {
        let mut a = Assembler::new(0);
        a.mov_r16_imm(Reg16::Ax, 0xD000)
            .mov_sreg_r16(Sreg::Ds, Reg16::Ax)
            .mov_moffs_al(0x0001)
            .mov_al_moffs(0x7000)
            .test_al_imm(1)
            .cmp_al_imm(9)
            .inc_r16(Reg16::Cx)
            .dec_r16(Reg16::Bx)
            .in_al_dx()
            .in_al_imm(0x60)
            .stosb()
            .cli()
            .nop();
        assert_eq!(
            a.finish().unwrap(),
            vec![
                0xB8, 0x00, 0xD0, 0x8E, 0xD8, 0xA2, 0x01, 0x00, 0xA0, 0x00, 0x70, 0xA8, 0x01,
                0x3C, 0x09, 0x41, 0x4B, 0xEC, 0xE4, 0x60, 0xAA, 0xFA, 0x90
            ]
        );
    }

    #[test]
    fn backward_jump_to_self_spins() {
        let mut a = Assembler::new(0);
        let l = a.new_label();
        a.bind(l).jmp(l);
        assert_eq!(a.finish().unwrap(), vec![0xEB, 0xFE]);
    }

    #[test]
    fn reports_label_errors() {
        let mut a = Assembler::new(0);
        let l = a.new_label();
        a.jmp(l);
        assert_eq!(a.finish(), Err(AsmError::UnboundLabel(0)));

        let mut a = Assembler::new(0);
        let l = a.new_label();
        a.bind(l).bind(l);
        assert_eq!(a.finish(), Err(AsmError::LabelRebound(0)));
    }

    #[test]
    fn reports_out_of_range_jumps_and_addresses() {
        let mut a = Assembler::new(0);
        let far = a.new_label();
        a.jmp(far);
        for _ in 0..200 {
            a.nop();
        }
        a.bind(far);
        assert!(matches!(a.finish(), Err(AsmError::JumpOutOfRange { .. })));

        let mut a = Assembler::new(0xfffe);
        let d = a.data(b"x");
        a.mov_r16_label(Reg16::Si, d);
        assert!(matches!(a.finish(), Err(AsmError::AddressOverflow { .. })));
    }
}
