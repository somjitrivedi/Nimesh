use crate::asm::{AsmError, Assembler, Reg16, Reg8, Sreg};

pub const GUEST_LOAD_ADDR: u64 = 0x1000;
pub const COM1_PORT: u16 = 0x3f8;
pub const COM1_LSR_PORT: u16 = 0x3fd;
pub const DEBUG_EXIT_PORT: u8 = 0xf4;
pub const TEST_MMIO_BASE: u64 = 0xD_0000;
pub const TEST_MMIO_LEN: u64 = 0x1000;
pub const MMIO_WRITE_VALUE: u8 = 0x5a;
pub const MMIO_READ_OFFSET: u16 = 1;
pub const POKE_ADDR: u16 = 0x7000;
pub const POKE_BYTES: [u8; 2] = [0xAB, 0xCD];
pub const HELLO_MESSAGE: &str = "Hello from a Nimesh microVM\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestImage {
    pub name: String,
    pub load_addr: u64,
    pub entry: u64,
    pub code: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestGuest {
    Hello,
    Exit(u8),
    Halt,
    Echo,
    Mmio,
    Spin,
    Poke,
}

impl TestGuest {
    pub const NAMES: &'static [&'static str] =
        &["hello", "exit:<0-255>", "halt", "echo", "mmio", "spin", "poke"];

    pub fn parse(s: &str) -> Option<TestGuest> {
        match s {
            "hello" => Some(TestGuest::Hello),
            "halt" => Some(TestGuest::Halt),
            "echo" => Some(TestGuest::Echo),
            "mmio" => Some(TestGuest::Mmio),
            "spin" => Some(TestGuest::Spin),
            "poke" => Some(TestGuest::Poke),
            _ => s
                .strip_prefix("exit:")
                .and_then(|n| n.parse::<u8>().ok())
                .map(TestGuest::Exit),
        }
    }

    pub fn name(&self) -> String {
        match self {
            TestGuest::Hello => "hello".into(),
            TestGuest::Exit(n) => format!("exit:{n}"),
            TestGuest::Halt => "halt".into(),
            TestGuest::Echo => "echo".into(),
            TestGuest::Mmio => "mmio".into(),
            TestGuest::Spin => "spin".into(),
            TestGuest::Poke => "poke".into(),
        }
    }

    pub fn image(&self) -> Result<GuestImage, AsmError> {
        let mut a = Assembler::new(GUEST_LOAD_ADDR as u16);
        match self {
            TestGuest::Hello => {
                print(&mut a, HELLO_MESSAGE.as_bytes());
                exit(&mut a, 0);
            }
            TestGuest::Exit(code) => exit(&mut a, *code),
            TestGuest::Halt => {
                a.hlt();
            }
            TestGuest::Echo => {
                let top = a.new_label();
                let done = a.new_label();
                a.bind(top)
                    .mov_r16_imm(Reg16::Dx, COM1_LSR_PORT)
                    .in_al_dx()
                    .test_al_imm(0x01)
                    .jz(done)
                    .mov_r16_imm(Reg16::Dx, COM1_PORT)
                    .in_al_dx()
                    .out_dx_al()
                    .jmp(top);
                a.bind(done);
                exit(&mut a, 0);
            }
            TestGuest::Mmio => {
                a.mov_r16_imm(Reg16::Ax, (TEST_MMIO_BASE >> 4) as u16)
                    .mov_sreg_r16(Sreg::Ds, Reg16::Ax)
                    .mov_r8_imm(Reg8::Al, MMIO_WRITE_VALUE)
                    .mov_moffs_al(0)
                    .mov_al_moffs(MMIO_READ_OFFSET)
                    .mov_r16_imm(Reg16::Dx, COM1_PORT)
                    .out_dx_al();
                exit(&mut a, 0);
            }
            TestGuest::Spin => {
                let top = a.new_label();
                a.bind(top).jmp(top);
            }
            TestGuest::Poke => {
                a.mov_r8_imm(Reg8::Al, POKE_BYTES[0])
                    .mov_moffs_al(POKE_ADDR)
                    .mov_r8_imm(Reg8::Al, POKE_BYTES[1])
                    .mov_moffs_al(POKE_ADDR + 1);
                exit(&mut a, 0);
            }
        }
        Ok(GuestImage {
            name: self.name(),
            load_addr: GUEST_LOAD_ADDR,
            entry: GUEST_LOAD_ADDR,
            code: a.finish()?,
        })
    }
}

fn print(a: &mut Assembler, message: &[u8]) {
    let mut text = message.to_vec();
    text.push(0);
    let data = a.data(&text);
    let top = a.new_label();
    let done = a.new_label();
    a.mov_r16_imm(Reg16::Dx, COM1_PORT).mov_r16_label(Reg16::Si, data);
    a.bind(top).lodsb().test_al_al().jz(done).out_dx_al().jmp(top);
    a.bind(done);
}

fn exit(a: &mut Assembler, code: u8) {
    a.mov_r8_imm(Reg8::Al, code).out_imm_al(DEBUG_EXIT_PORT).hlt();
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TestGuest; 7] = [
        TestGuest::Hello,
        TestGuest::Exit(42),
        TestGuest::Halt,
        TestGuest::Echo,
        TestGuest::Mmio,
        TestGuest::Spin,
        TestGuest::Poke,
    ];

    #[test]
    fn names_round_trip() {
        for g in ALL {
            assert_eq!(TestGuest::parse(&g.name()), Some(g));
        }
        assert_eq!(TestGuest::parse("exit:256"), None);
        assert_eq!(TestGuest::parse("nope"), None);
    }

    #[test]
    fn every_guest_assembles_and_fits_below_the_stack() {
        for g in ALL {
            let image = g.image().unwrap();
            assert!(!image.code.is_empty());
            assert_eq!(image.entry, GUEST_LOAD_ADDR);
            assert!(image.load_addr + (image.code.len() as u64) < POKE_ADDR as u64);
        }
    }

    #[test]
    fn hello_image_embeds_message_and_exit_sequence() {
        let code = TestGuest::Hello.image().unwrap().code;
        let msg = HELLO_MESSAGE.as_bytes();
        assert!(code.windows(msg.len()).any(|w| w == msg));
        assert!(code.windows(3).any(|w| w == [0xE6, DEBUG_EXIT_PORT, 0xF4]));
    }

    #[test]
    fn halt_and_spin_are_minimal() {
        assert_eq!(TestGuest::Halt.image().unwrap().code, vec![0xF4]);
        assert_eq!(TestGuest::Spin.image().unwrap().code, vec![0xEB, 0xFE]);
        assert_eq!(
            TestGuest::Exit(7).image().unwrap().code,
            vec![0xB0, 7, 0xE6, DEBUG_EXIT_PORT, 0xF4]
        );
    }
}
