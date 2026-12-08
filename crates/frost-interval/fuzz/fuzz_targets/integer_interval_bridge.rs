#![no_main]

use frost_interval_fuzz::check_integer_interval_bridge;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    check_integer_interval_bridge(data);
});
