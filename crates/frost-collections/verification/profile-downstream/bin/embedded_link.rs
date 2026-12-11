//! Bare-metal `#![no_std]` executable link harness for `make embedded`.
//!
//! Links facade-only `rapidhash-4` and `foldhash-0_2` consumer calls on
//! `thumbv6m-none-eabi` / `thumbv7em-none-eabihf` with `#![forbid(unsafe_code)]`.
//! `scripts/check-embedded-link.sh` discovers the compiler-mangled
//! `#[panic_handler]` (`*rust_begin_unwind`) symbol from the compiled object,
//! proves `--fatal-warnings` rejects a missing entry symbol, links with
//! `-e<entry>` under default `--gc-sections`, and verifies via bundled
//! `llvm-readobj` and `llvm-nm` that the linked ELF has a nonzero entry
//! address, retains the `#[inline(never)]` probe symbols in `.text`, and
//! leaves zero undefined symbols.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![forbid(unsafe_code)]

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    let base = frost_profile_downstream::probe_core_w2_views() as u64;
    #[cfg(feature = "rapidhash-4")]
    let base = base ^ frost_profile_downstream::probe_rapidhash_no_std(0x5EED_1234, base);
    #[cfg(feature = "foldhash-0_2")]
    let base = base ^ frost_profile_downstream::probe_foldhash_no_std(0x5EED_5678, base);
    core::hint::black_box(base);
    loop {}
}

#[cfg(not(target_os = "none"))]
fn main() {
    let base = u64::from(frost_profile_downstream::probe_core_w2_views());
    #[cfg(feature = "rapidhash-4")]
    let base = base ^ frost_profile_downstream::probe_rapidhash_no_std(0x5EED_1234, base);
    #[cfg(feature = "foldhash-0_2")]
    let base = base ^ frost_profile_downstream::probe_foldhash_no_std(0x5EED_5678, base);
    core::hint::black_box(base);
}
