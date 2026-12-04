#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(log) = serde_json::from_slice::<gts_model::EventLog>(data) {
        let _ = log.validate(&log.run_id);
    }
});
