//! One sample of every kind of record, as version 1 wrote it. Never edit a sample: every later anyrig
//! must read these, because somebody's cost records look like them.

use anyrig_types::record::Record;

#[test]
fn reads_every_record_of_version_1() {
    for (kind, text) in [
        ("server", include_str!("samples/server.json")),
        ("run", include_str!("samples/run.json")),
        ("copy", include_str!("samples/copy.json")),
        ("reservation", include_str!("samples/reservation.json")),
    ] {
        let record: Record = serde_json::from_str(text).unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(record.kind(), kind);
        assert!(!record.is_open(), "{kind}");
        // Nothing of the old record is lost when it is written again.
        let old: serde_json::Value = serde_json::from_str(text).expect("JSON");
        let new = serde_json::to_value(&record).expect("JSON");
        for (key, value) in old.as_object().expect("an object") {
            assert_eq!(new.get(key), Some(value), "{kind}: {key}");
        }
    }
}
