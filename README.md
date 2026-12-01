# Nimesh

Nimesh ("blink of an eye") is a microVM sandbox for running untrusted code. It starts tiny KVM virtual machines in milliseconds, for online judges, CI and serverless workloads.

It is written in Rust with **no external crates**: the KVM bindings, the guest assembler and the CLI are all in this repository, so it builds fully offline.

## Requirements

- Linux x86_64 with `/dev/kvm` readable and writable by your user (usually through the `kvm` group)
- Rust 1.77 or newer
- Linux 4.11 or newer (5.10+ recommended)

Run `nimesh doctor` first. It explains exactly what is missing and which phase needs it.

## Build and test

```sh
cargo build --release
cargo test --workspace
scripts/test.sh
scripts/package.sh
```

Tests that need KVM print `SKIP ...` and pass when `/dev/kvm` is unavailable. Set `NIMESH_REQUIRE_KVM=1` to make them fail instead, so a host that is supposed to have KVM cannot skip silently:

```sh
NIMESH_REQUIRE_KVM=1 cargo test --workspace -- --nocapture
```

## Commands

```text
nimesh doctor   [--json] [--kvm-device PATH]
nimesh run-test [--guest NAME] [--mem-mib N] [--timeout-ms N] [--input TEXT] [--json] [--quiet]
nimesh bench    [--iterations N] [--warmup N] [--mem-mib N] [--guest NAME] [--json]
```

Exit codes: `0` ok, `1` host or KVM error, `2` usage error, `3` guest failed or timed out, `4` benchmark missed the start-up target.

### Test guests

Phase 1 guests are tiny 16-bit real-mode programs. Nimesh's own assembler (`nimesh-vmm/src/asm.rs`) builds them, so no external toolchain is needed.

| Guest | What it proves |
|---|---|
| `hello` | serial output through port I/O, clean exit code |
| `exit:<n>` | guest exit codes reach the host |
| `halt` | `HLT` exits |
| `echo` | port input: reads the serial line status and data, echoes `--input` |
| `mmio` | memory-mapped I/O exits in the legacy hole at `0xD0000` |
| `spin` | an infinite loop is stopped by the watchdog timeout |
| `poke` | guest RAM writes are visible to the host |

## Layout

```text
crates/nimesh-sys   raw Linux/KVM interface: ioctl numbers, ABI structs, fd/mmap/signal wrappers
crates/nimesh-vmm   KVM, VM, vCPU, guest memory, device bus, serial, debug-exit, machine, doctor
crates/nimesh-cli   the `nimesh` binary: doctor, run-test, bench
scripts/            test and package helpers
```

## Design notes

- **Memory** follows the PC layout: RAM from 0 to 640 KiB, a hole for devices up to 1 MiB, then the rest of RAM.
- **Port I/O and MMIO** go through a `Bus` that maps address ranges to devices. Unclaimed reads return `0xFF`, like real hardware.
- **Timeouts:** a watchdog thread sets `immediate_exit` in the vCPU's `kvm_run` page and signals the vCPU thread with `SIGUSR2`, which forces `KVM_RUN` to return. This is the same mechanism the judge runner will use for time limits.
- **Start-up timing** is recorded per stage (open KVM, memory, VM, vCPU, load) and up to the guest's first VM exit.
