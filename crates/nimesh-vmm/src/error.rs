use crate::asm::AsmError;
use crate::bus::BusError;
use crate::memory::MemoryError;
use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    Kvm { op: &'static str, source: io::Error },
    ApiVersion(i32),
    MissingCapability(&'static str),
    Memory(MemoryError),
    Bus(BusError),
    Asm(AsmError),
    Config(String),
    Host(String),
}

impl Error {
    pub fn kvm(op: &'static str, source: io::Error) -> Error {
        Error::Kvm { op, source }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Kvm { op, source } => write!(f, "{op} failed: {source}"),
            Error::ApiVersion(v) => write!(f, "unsupported KVM API version {v} (expected 12)"),
            Error::MissingCapability(c) => write!(f, "KVM is missing required capability {c}"),
            Error::Memory(e) => write!(f, "guest memory: {e}"),
            Error::Bus(e) => write!(f, "device bus: {e}"),
            Error::Asm(e) => write!(f, "guest assembly: {e}"),
            Error::Config(m) => write!(f, "invalid configuration: {m}"),
            Error::Host(m) => write!(f, "host: {m}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Kvm { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<MemoryError> for Error {
    fn from(e: MemoryError) -> Error {
        Error::Memory(e)
    }
}

impl From<BusError> for Error {
    fn from(e: BusError) -> Error {
        Error::Bus(e)
    }
}

impl From<AsmError> for Error {
    fn from(e: AsmError) -> Error {
        Error::Asm(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
