pub const IOC_NONE: u64 = 0;
pub const IOC_WRITE: u64 = 1;
pub const IOC_READ: u64 = 2;

pub const fn ioc(dir: u64, ty: u64, nr: u64, size: u64) -> u64 {
    (dir << 30) | (size << 16) | (ty << 8) | nr
}

pub const fn io(ty: u64, nr: u64) -> u64 {
    ioc(IOC_NONE, ty, nr, 0)
}

pub const fn ior(ty: u64, nr: u64, size: u64) -> u64 {
    ioc(IOC_READ, ty, nr, size)
}

pub const fn iow(ty: u64, nr: u64, size: u64) -> u64 {
    ioc(IOC_WRITE, ty, nr, size)
}

pub const fn iowr(ty: u64, nr: u64, size: u64) -> u64 {
    ioc(IOC_READ | IOC_WRITE, ty, nr, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_linux_ioctl_numbers() {
        assert_eq!(io(0xAE, 0x01), 0xAE01);
        assert_eq!(ior(0xAE, 0x81, 144), 0x8090_AE81);
        assert_eq!(iow(0xAE, 0x82, 144), 0x4090_AE82);
        assert_eq!(iowr(0xAE, 0x05, 8), 0xC008_AE05);
    }
}
