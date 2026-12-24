#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|output: &[u8]| {
    let _ = devtrim::fuzz_api::parse_porcelain_status(output);
    if let Ok(version) = std::str::from_utf8(output) {
        let _ = devtrim::fuzz_api::codex_version_core(version);
    }
});
