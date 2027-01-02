#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|output: &[u8]| {
    let _ = devtrim::fuzz_api::parse_porcelain_status(output);
    let _ = devtrim::fuzz_api::parse_volume_case_insensitive(output);
    if let Some((&count_byte, rest)) = output.split_first() {
        let _ = devtrim::fuzz_api::count_snapshot_batch(rest, usize::from(count_byte));
    }
    if let Ok(version) = std::str::from_utf8(output) {
        let _ = devtrim::fuzz_api::codex_version_core(version);
    }
});
