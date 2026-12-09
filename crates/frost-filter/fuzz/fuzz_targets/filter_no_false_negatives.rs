#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    frost_filter_fuzz::filter_no_false_negatives::check(data);
});
