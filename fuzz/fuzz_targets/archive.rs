#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = gts_verify::archive::stream_verify_archive_reader(std::io::Cursor::new(data));
});
