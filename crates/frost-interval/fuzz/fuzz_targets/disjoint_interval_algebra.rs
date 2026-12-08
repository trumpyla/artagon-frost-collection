#![no_main]

use frost_interval_fuzz::check_disjoint_interval_algebra;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    check_disjoint_interval_algebra(data);
});
