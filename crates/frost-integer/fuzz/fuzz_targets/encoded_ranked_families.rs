#![no_main]

use frost_fuzz::check_encoded_ranked_families;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    check_encoded_ranked_families(data);
});
