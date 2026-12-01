use crate::bus::{Device, StopRequest};

pub const DEBUG_EXIT_PORT: u64 = 0xf4;
pub const DEBUG_EXIT_LEN: u64 = 1;

#[derive(Debug, Default)]
pub struct DebugExit;

impl Device for DebugExit {
    fn read(&mut self, _offset: u64, data: &mut [u8]) {
        data.fill(0);
    }

    fn write(&mut self, _offset: u64, data: &[u8]) -> Option<StopRequest> {
        let mut value = [0u8; 4];
        let n = data.len().min(4);
        value[..n].copy_from_slice(&data[..n]);
        Some(StopRequest::ExitCode(u32::from_le_bytes(value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_write_requests_exit_with_that_value() {
        let mut d = DebugExit;
        assert_eq!(d.write(0, &[3]), Some(StopRequest::ExitCode(3)));
        assert_eq!(d.write(0, &[0x34, 0x12]), Some(StopRequest::ExitCode(0x1234)));
        let mut buf = [9u8; 2];
        d.read(0, &mut buf);
        assert_eq!(buf, [0, 0]);
    }
}
