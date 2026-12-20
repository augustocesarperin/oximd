#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| oximd_fuzz::convert(data, "html"));
