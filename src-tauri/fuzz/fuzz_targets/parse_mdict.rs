#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = grammatical_analysis_lib::dict::mdict::fuzz_parse_mdict_bytes(data);
});
