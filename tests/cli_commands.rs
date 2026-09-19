use netstate::cli::commands::{format_entry, format_epoch};
use netstate::engine::state::{Decision, Entry, HistoryEvent, Origin};

#[test]
fn format_epoch_renders_rfc3339() {
    assert_eq!(format_epoch(0), "1970-01-01T00:00:00Z");
    assert_eq!(format_epoch(1_737_000_000), "2025-01-16T04:00:00Z");
}

#[test]
fn history_lines_are_stable() {
    let entry = Entry {
        declared_hash: Some("a".repeat(64)),
        applied_hash: None,
        origin: Origin::Manual,
        decision: Decision::Keep,
        history: vec![HistoryEvent {
            at: "1737000000".into(),
            event: "keep".into(),
            detail: "adopted manual change to group adguard".into(),
        }],
    };
    let lines = format_entry("group/adguard", &entry);
    assert_eq!(
        lines,
        "group/adguard\n  decision: keep\n  origin:   manual\n  declared: \
         aaaaaaaaaaaa\n  2025-01-16T04:00:00Z keep adopted manual change to group adguard\n"
    );
}
