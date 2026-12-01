use crate::bus::{Device, StopRequest};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};

pub const COM1_BASE: u64 = 0x3f8;
pub const COM1_LEN: u64 = 8;

const REG_DATA: u64 = 0;
const REG_IER: u64 = 1;
const REG_IIR_FCR: u64 = 2;
const REG_LCR: u64 = 3;
const REG_MCR: u64 = 4;
const REG_LSR: u64 = 5;
const REG_MSR: u64 = 6;
const REG_SCR: u64 = 7;

pub const LSR_DATA_READY: u8 = 0x01;
pub const LSR_THR_EMPTY: u8 = 0x20;
pub const LSR_IDLE: u8 = 0x40;
const LCR_DLAB: u8 = 0x80;
const IIR_NO_INTERRUPT: u8 = 0x01;
const IIR_FIFO_ENABLED: u8 = 0xc0;
const MSR_DEFAULT: u8 = 0xb0;

#[derive(Debug, Default)]
struct Captured {
    bytes: Vec<u8>,
    limit: usize,
    dropped: u64,
}

#[derive(Clone)]
pub struct SerialOutput(Arc<Mutex<Captured>>);

impl SerialOutput {
    pub fn snapshot(&self) -> (Vec<u8>, u64) {
        let c = self.0.lock().unwrap_or_else(|p| p.into_inner());
        (c.bytes.clone(), c.dropped)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.snapshot().0).into_owned()
    }
}

pub struct Serial {
    output: SerialOutput,
    input: VecDeque<u8>,
    sink: Option<Box<dyn Write + Send>>,
    ier: u8,
    lcr: u8,
    mcr: u8,
    fcr: u8,
    scr: u8,
    dll: u8,
    dlm: u8,
}

impl Serial {
    pub fn new(capture_limit: usize) -> Serial {
        Serial {
            output: SerialOutput(Arc::new(Mutex::new(Captured {
                limit: capture_limit,
                ..Captured::default()
            }))),
            input: VecDeque::new(),
            sink: None,
            ier: 0,
            lcr: 0x03,
            mcr: 0x08,
            fcr: 0,
            scr: 0,
            dll: 0x0c,
            dlm: 0,
        }
    }

    pub fn output(&self) -> SerialOutput {
        self.output.clone()
    }

    pub fn queue_input(&mut self, data: &[u8]) {
        self.input.extend(data.iter().copied());
    }

    pub fn set_sink(&mut self, sink: Box<dyn Write + Send>) {
        self.sink = Some(sink);
    }

    fn dlab(&self) -> bool {
        self.lcr & LCR_DLAB != 0
    }

    fn transmit(&mut self, byte: u8) {
        {
            let mut c = self.output.0.lock().unwrap_or_else(|p| p.into_inner());
            if c.bytes.len() < c.limit {
                c.bytes.push(byte);
            } else {
                c.dropped += 1;
            }
        }
        if let Some(sink) = self.sink.as_mut() {
            let _ = sink.write_all(&[byte]);
            if byte == b'\n' {
                let _ = sink.flush();
            }
        }
    }

    fn read_reg(&mut self, reg: u64) -> u8 {
        match reg {
            REG_DATA if self.dlab() => self.dll,
            REG_DATA => self.input.pop_front().unwrap_or(0),
            REG_IER if self.dlab() => self.dlm,
            REG_IER => self.ier,
            REG_IIR_FCR => {
                IIR_NO_INTERRUPT | if self.fcr & 1 != 0 { IIR_FIFO_ENABLED } else { 0 }
            }
            REG_LCR => self.lcr,
            REG_MCR => self.mcr,
            REG_LSR => {
                let ready = if self.input.is_empty() { 0 } else { LSR_DATA_READY };
                LSR_THR_EMPTY | LSR_IDLE | ready
            }
            REG_MSR => MSR_DEFAULT,
            REG_SCR => self.scr,
            _ => 0xff,
        }
    }

    fn write_reg(&mut self, reg: u64, value: u8) {
        match reg {
            REG_DATA if self.dlab() => self.dll = value,
            REG_DATA => self.transmit(value),
            REG_IER if self.dlab() => self.dlm = value,
            REG_IER => self.ier = value & 0x0f,
            REG_IIR_FCR => self.fcr = value,
            REG_LCR => self.lcr = value,
            REG_MCR => self.mcr = value,
            REG_SCR => self.scr = value,
            _ => {}
        }
    }

    pub fn flush(&mut self) {
        if let Some(sink) = self.sink.as_mut() {
            let _ = sink.flush();
        }
    }
}

impl Device for Serial {
    fn read(&mut self, offset: u64, data: &mut [u8]) {
        for (i, b) in data.iter_mut().enumerate() {
            *b = self.read_reg(offset + i as u64);
        }
    }

    fn write(&mut self, offset: u64, data: &[u8]) -> Option<StopRequest> {
        for (i, b) in data.iter().enumerate() {
            self.write_reg(offset + i as u64, *b);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read1(s: &mut Serial, reg: u64) -> u8 {
        let mut b = [0u8];
        s.read(reg, &mut b);
        b[0]
    }

    #[test]
    fn captures_transmitted_bytes() {
        let mut s = Serial::new(1024);
        let out = s.output();
        for b in b"hi\n" {
            s.write(REG_DATA, &[*b]);
        }
        assert_eq!(out.text(), "hi\n");
    }

    #[test]
    fn capture_limit_drops_excess() {
        let mut s = Serial::new(2);
        let out = s.output();
        for b in b"abcd" {
            s.write(REG_DATA, &[*b]);
        }
        assert_eq!(out.snapshot(), (b"ab".to_vec(), 2));
    }

    #[test]
    fn line_status_reflects_queued_input() {
        let mut s = Serial::new(16);
        assert_eq!(read1(&mut s, REG_LSR), LSR_THR_EMPTY | LSR_IDLE);
        s.queue_input(b"x");
        assert_eq!(read1(&mut s, REG_LSR) & LSR_DATA_READY, LSR_DATA_READY);
        assert_eq!(read1(&mut s, REG_DATA), b'x');
        assert_eq!(read1(&mut s, REG_LSR) & LSR_DATA_READY, 0);
        assert_eq!(read1(&mut s, REG_DATA), 0);
    }

    #[test]
    fn divisor_latch_is_separate_from_data() {
        let mut s = Serial::new(16);
        let out = s.output();
        s.write(REG_LCR, &[LCR_DLAB | 0x03]);
        s.write(REG_DATA, &[0x01]);
        s.write(REG_IER, &[0x00]);
        assert_eq!(read1(&mut s, REG_DATA), 0x01);
        s.write(REG_LCR, &[0x03]);
        assert_eq!(out.text(), "");
        s.write(REG_SCR, &[0x5a]);
        assert_eq!(read1(&mut s, REG_SCR), 0x5a);
        assert_eq!(read1(&mut s, REG_IIR_FCR), IIR_NO_INTERRUPT);
    }

    #[test]
    fn mirrors_output_to_a_sink() {
        #[derive(Clone, Default)]
        struct Shared(Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let sink = Shared::default();
        let mut s = Serial::new(16);
        s.set_sink(Box::new(sink.clone()));
        s.write(REG_DATA, b"o");
        s.write(REG_DATA, b"k");
        assert_eq!(*sink.0.lock().unwrap(), b"ok");
    }
}
