use crate::bus::{Access, Bus, Device, StopRequest};
use crate::devices::debug_exit::{DebugExit, DEBUG_EXIT_LEN, DEBUG_EXIT_PORT};
use crate::devices::serial::{Serial, SerialOutput, COM1_BASE, COM1_LEN};
use crate::error::{Error, Result};
use crate::guests::GuestImage;
use crate::kvm::{Kvm, DEFAULT_KVM_DEVICE};
use crate::memory::{GuestMemory, PAGE_SIZE};
use crate::vcpu::{Vcpu, VcpuExit, KICK_SIGNAL};
use crate::vm::Vm;
use nimesh_sys::kvm as k;
use nimesh_sys::os;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub const GUEST_STACK: u16 = 0x8000;
pub const MIN_MEMORY: u64 = 64 * 1024;
pub const MAX_MEMORY: u64 = 3 << 30;
pub const DEFAULT_MEMORY: u64 = 2 << 20;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
pub const DEFAULT_CAPTURE_LIMIT: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct MachineConfig {
    pub memory_bytes: u64,
    pub timeout: Option<Duration>,
    pub serial_input: Vec<u8>,
    pub serial_capture_limit: usize,
    pub console: bool,
    pub kvm_device: String,
}

impl Default for MachineConfig {
    fn default() -> MachineConfig {
        MachineConfig {
            memory_bytes: DEFAULT_MEMORY,
            timeout: Some(DEFAULT_TIMEOUT),
            serial_input: Vec::new(),
            serial_capture_limit: DEFAULT_CAPTURE_LIMIT,
            console: false,
            kvm_device: DEFAULT_KVM_DEVICE.to_string(),
        }
    }
}

impl MachineConfig {
    pub fn validate(&self) -> Result<()> {
        if self.memory_bytes < MIN_MEMORY || self.memory_bytes > MAX_MEMORY {
            return Err(Error::Config(format!(
                "memory must be between {} KiB and {} MiB, got {} bytes",
                MIN_MEMORY >> 10,
                MAX_MEMORY >> 20,
                self.memory_bytes
            )));
        }
        if self.memory_bytes % PAGE_SIZE != 0 {
            return Err(Error::Config(format!(
                "memory size {} is not a multiple of {PAGE_SIZE}",
                self.memory_bytes
            )));
        }
        if self.timeout == Some(Duration::ZERO) {
            return Err(Error::Config("timeout must be positive".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestExit {
    ExitCode(u32),
    Halted,
    Shutdown,
    Reset,
    Crashed,
    TimedOut,
    Failed(String),
}

impl GuestExit {
    pub fn is_success(&self) -> bool {
        matches!(self, GuestExit::ExitCode(0) | GuestExit::Halted)
    }

    pub fn describe(&self) -> String {
        match self {
            GuestExit::ExitCode(c) => format!("exit code {c}"),
            GuestExit::Halted => "halted".into(),
            GuestExit::Shutdown => "shutdown (triple fault or power off)".into(),
            GuestExit::Reset => "reset requested".into(),
            GuestExit::Crashed => "guest crashed".into(),
            GuestExit::TimedOut => "timed out".into(),
            GuestExit::Failed(m) => format!("failed: {m}"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timings {
    pub open_kvm: Duration,
    pub alloc_memory: Duration,
    pub create_vm: Duration,
    pub create_vcpu: Duration,
    pub load_guest: Duration,
    pub to_first_exit: Option<Duration>,
    pub run: Duration,
    pub total: Duration,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitCounts {
    pub io_out: u64,
    pub io_in: u64,
    pub mmio_read: u64,
    pub mmio_write: u64,
    pub hlt: u64,
    pub interrupted: u64,
    pub unhandled: u64,
}

impl ExitCounts {
    pub fn total(&self) -> u64 {
        self.io_out + self.io_in + self.mmio_read + self.mmio_write + self.hlt + self.interrupted
    }
}

#[derive(Debug, Clone)]
pub struct RunReport {
    pub exit: GuestExit,
    pub serial: Vec<u8>,
    pub serial_dropped: u64,
    pub timings: Timings,
    pub exits: ExitCounts,
}

impl RunReport {
    pub fn serial_text(&self) -> String {
        String::from_utf8_lossy(&self.serial).into_owned()
    }
}

pub struct Machine {
    vcpu: Vcpu,
    vm: Vm,
    pio: Bus,
    mmio: Bus,
    serial: SerialOutput,
    serial_device: Arc<Mutex<Serial>>,
    config: MachineConfig,
    timings: Timings,
    exits: ExitCounts,
    created: Instant,
    loaded: bool,
    ran: bool,
}

fn install_kick_handler() -> Result<()> {
    static INSTALLED: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    INSTALLED
        .get_or_init(|| os::install_noop_signal_handler(KICK_SIGNAL).map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| Error::Host(format!("cannot install the vCPU kick signal handler: {e}")))
}

fn stop_to_exit(stop: StopRequest) -> GuestExit {
    match stop {
        StopRequest::ExitCode(c) => GuestExit::ExitCode(c),
        StopRequest::Reset => GuestExit::Reset,
    }
}

impl Machine {
    pub fn new(config: MachineConfig) -> Result<Machine> {
        config.validate()?;
        let created = Instant::now();
        let mut timings = Timings::default();

        let t = Instant::now();
        let kvm = Kvm::open_path(&config.kvm_device)?;
        kvm.validate()?;
        timings.open_kvm = t.elapsed();

        let t = Instant::now();
        let memory = GuestMemory::new(&GuestMemory::pc_layout(config.memory_bytes))?;
        timings.alloc_memory = t.elapsed();

        let t = Instant::now();
        let vm = kvm.create_vm(memory)?;
        timings.create_vm = t.elapsed();

        let t = Instant::now();
        let vcpu = vm.create_vcpu(0)?;
        timings.create_vcpu = t.elapsed();

        let mut serial = Serial::new(config.serial_capture_limit);
        serial.queue_input(&config.serial_input);
        if config.console {
            serial.set_sink(Box::new(std::io::stdout()));
        }
        let output = serial.output();
        let serial_device = Arc::new(Mutex::new(serial));
        let mut pio = Bus::new();
        pio.insert(COM1_BASE, COM1_LEN, serial_device.clone())?;
        pio.insert(DEBUG_EXIT_PORT, DEBUG_EXIT_LEN, Arc::new(Mutex::new(DebugExit)))?;

        Ok(Machine {
            vcpu,
            vm,
            pio,
            mmio: Bus::new(),
            serial: output,
            serial_device,
            config,
            timings,
            exits: ExitCounts::default(),
            created,
            loaded: false,
            ran: false,
        })
    }

    pub fn memory(&self) -> &GuestMemory {
        self.vm.memory()
    }

    pub fn vcpu(&self) -> &Vcpu {
        &self.vcpu
    }

    pub fn add_pio_device(&mut self, base: u16, len: u16, device: Arc<Mutex<dyn Device>>) -> Result<()> {
        Ok(self.pio.insert(base as u64, len as u64, device)?)
    }

    pub fn add_mmio_device(&mut self, base: u64, len: u64, device: Arc<Mutex<dyn Device>>) -> Result<()> {
        Ok(self.mmio.insert(base, len, device)?)
    }

    pub fn load(&mut self, image: &GuestImage) -> Result<()> {
        if self.ran {
            return Err(Error::Config("machine has already run".into()));
        }
        let t = Instant::now();
        let end = image.load_addr.saturating_add(image.code.len() as u64);
        if image.code.is_empty() {
            return Err(Error::Config(format!("guest image '{}' is empty", image.name)));
        }
        if end > GUEST_STACK as u64 - 0x400 {
            return Err(Error::Config(format!(
                "guest image '{}' ends at 0x{end:x} and would collide with the stack",
                image.name
            )));
        }
        if image.entry < image.load_addr || image.entry >= end || image.entry > 0xffff {
            return Err(Error::Config(format!(
                "guest entry 0x{:x} is outside the loaded image",
                image.entry
            )));
        }
        self.vm.memory().write(image.load_addr, &image.code)?;
        self.vcpu.setup_real_mode(image.entry as u16, GUEST_STACK)?;
        self.timings.load_guest = t.elapsed();
        self.loaded = true;
        Ok(())
    }

    pub fn run(&mut self) -> Result<RunReport> {
        if !self.loaded {
            return Err(Error::Config("no guest image loaded".into()));
        }
        if self.ran {
            return Err(Error::Config("machine has already run".into()));
        }
        self.ran = true;
        install_kick_handler()?;

        let kicker = self.vcpu.kicker();
        let timed_out = Arc::new(AtomicBool::new(false));
        self.vcpu.bind_current_thread();
        let watchdog = self.config.timeout.map(|limit| {
            let (tx, rx) = mpsc::channel::<()>();
            let kicker = kicker.clone();
            let flag = Arc::clone(&timed_out);
            let handle = thread::spawn(move || {
                if let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(limit) {
                    flag.store(true, Ordering::SeqCst);
                    kicker.kick();
                }
            });
            (tx, handle)
        });

        let started = Instant::now();
        let outcome = self.run_loop(&timed_out);
        self.timings.run = started.elapsed();

        if let Some((tx, handle)) = watchdog {
            drop(tx);
            let _ = handle.join();
        }
        self.vcpu.unbind_thread();
        self.serial_device.lock().unwrap_or_else(|p| p.into_inner()).flush();

        let exit = outcome?;
        self.timings.total = self.created.elapsed();
        let (serial, serial_dropped) = self.serial.snapshot();
        Ok(RunReport {
            exit,
            serial,
            serial_dropped,
            timings: self.timings.clone(),
            exits: self.exits.clone(),
        })
    }

    fn run_loop(&mut self, timed_out: &AtomicBool) -> Result<GuestExit> {
        loop {
            if timed_out.load(Ordering::SeqCst) {
                return Ok(GuestExit::TimedOut);
            }
            let exit = self.vcpu.run()?;
            if self.timings.to_first_exit.is_none() && exit != VcpuExit::Interrupted {
                self.timings.to_first_exit = Some(self.created.elapsed());
            }
            match exit {
                VcpuExit::IoOut { port, size, data } => {
                    self.exits.io_out += 1;
                    for chunk in data.chunks(size.max(1) as usize) {
                        match self.pio.write(port as u64, chunk) {
                            Access::Handled => {}
                            Access::Unhandled => self.exits.unhandled += 1,
                            Access::Stop(stop) => return Ok(stop_to_exit(stop)),
                        }
                    }
                }
                VcpuExit::IoIn { port, size, count } => {
                    self.exits.io_in += 1;
                    let size = size.max(1) as usize;
                    let mut buf = vec![0xffu8; size * count.max(1) as usize];
                    for chunk in buf.chunks_mut(size) {
                        if !self.pio.read(port as u64, chunk) {
                            self.exits.unhandled += 1;
                            chunk.fill(0xff);
                        }
                    }
                    self.vcpu.set_io_in_data(&buf);
                }
                VcpuExit::MmioRead { addr, len } => {
                    self.exits.mmio_read += 1;
                    let mut buf = vec![0xffu8; len as usize];
                    if !self.mmio.read(addr, &mut buf) {
                        self.exits.unhandled += 1;
                        buf.fill(0xff);
                    }
                    self.vcpu.set_mmio_read_data(&buf);
                }
                VcpuExit::MmioWrite { addr, data } => {
                    self.exits.mmio_write += 1;
                    match self.mmio.write(addr, &data) {
                        Access::Handled => {}
                        Access::Unhandled => self.exits.unhandled += 1,
                        Access::Stop(stop) => return Ok(stop_to_exit(stop)),
                    }
                }
                VcpuExit::Hlt => {
                    self.exits.hlt += 1;
                    return Ok(GuestExit::Halted);
                }
                VcpuExit::Shutdown => return Ok(GuestExit::Shutdown),
                VcpuExit::SystemEvent { kind } => {
                    return Ok(match kind {
                        k::KVM_SYSTEM_EVENT_SHUTDOWN => GuestExit::Shutdown,
                        k::KVM_SYSTEM_EVENT_RESET => GuestExit::Reset,
                        k::KVM_SYSTEM_EVENT_CRASH => GuestExit::Crashed,
                        other => GuestExit::Failed(format!("unknown system event {other}")),
                    })
                }
                VcpuExit::FailEntry { reason, cpu } => {
                    return Ok(GuestExit::Failed(format!(
                        "hardware entry failure 0x{reason:x} on vCPU {cpu}"
                    )))
                }
                VcpuExit::InternalError { suberror } => {
                    return Ok(GuestExit::Failed(format!("KVM internal error, suberror {suberror}")))
                }
                VcpuExit::Interrupted => self.exits.interrupted += 1,
                VcpuExit::Other(reason) => {
                    return Ok(GuestExit::Failed(format!("unhandled exit reason {reason}")))
                }
            }
        }
    }
}

pub fn run_guest(config: MachineConfig, image: &GuestImage) -> Result<RunReport> {
    let mut machine = Machine::new(config)?;
    machine.load(image)?;
    machine.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        MachineConfig::default().validate().unwrap();
    }

    #[test]
    fn rejects_bad_memory_sizes_and_timeouts() {
        let bad = [
            MachineConfig { memory_bytes: 4096, ..MachineConfig::default() },
            MachineConfig { memory_bytes: MAX_MEMORY + PAGE_SIZE, ..MachineConfig::default() },
            MachineConfig { memory_bytes: (2 << 20) + 1, ..MachineConfig::default() },
            MachineConfig { timeout: Some(Duration::ZERO), ..MachineConfig::default() },
        ];
        for config in bad {
            assert!(matches!(config.validate(), Err(Error::Config(_))), "{config:?}");
        }
    }

    #[test]
    fn config_errors_come_before_touching_kvm() {
        let config = MachineConfig { memory_bytes: 1, kvm_device: "/nonexistent".into(), ..MachineConfig::default() };
        assert!(matches!(Machine::new(config), Err(Error::Config(_))));
    }

    #[test]
    fn missing_device_is_a_kvm_error() {
        let config = MachineConfig { kvm_device: "/nonexistent/kvm".into(), ..MachineConfig::default() };
        assert!(matches!(Machine::new(config), Err(Error::Kvm { .. })));
    }

    #[test]
    fn exit_descriptions_and_success() {
        assert!(GuestExit::ExitCode(0).is_success());
        assert!(GuestExit::Halted.is_success());
        assert!(!GuestExit::ExitCode(1).is_success());
        assert!(!GuestExit::TimedOut.is_success());
        assert_eq!(GuestExit::ExitCode(3).describe(), "exit code 3");
    }

    #[test]
    fn exit_count_total_ignores_unhandled() {
        let c = ExitCounts { io_out: 2, io_in: 1, hlt: 1, unhandled: 9, ..ExitCounts::default() };
        assert_eq!(c.total(), 4);
    }
}
