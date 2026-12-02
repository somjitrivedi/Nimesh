# Nimesh

Nimesh ("blink of an eye") is a microVM sandbox for running untrusted code. Each job runs inside its own tiny virtual machine, for online judges, CI and evaluation harnesses.

Nimesh needs no hardware virtualization. Guests will run on its own software RISC-V CPU, so it works on any machine, including ones without `/dev/kvm`.

It is written in Rust with **no external crates**, so it builds fully offline.

## Requirements

- Rust 1.77 or newer
- Any OS for the VM monitor; Linux for the jailer (namespaces, cgroup v2, seccomp)

Run `nimesh doctor` to see what this host supports.

## Build and test

```sh
cargo build --release
cargo test --workspace
scripts/test.sh
scripts/package.sh
```

## Commands

```text
nimesh doctor  [--json]
nimesh version
nimesh help
```

## Layout

```text
crates/nimesh-vmm   guest memory, device bus, serial console, host checks
crates/nimesh-cli   the `nimesh` binary
scripts/            test and package helpers
```

## Design notes

- **Memory** is a set of page-aligned regions owned by the monitor. Accesses outside them are rejected.
- **Devices** sit on a `Bus` that maps address ranges to devices. Unclaimed reads return `0xFF`, like real hardware.
- **Serial console** is 16550-compatible, with captured output and a size limit.
