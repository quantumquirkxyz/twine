use twine_core::{LifecycleAuditStore, LifecycleEvent};

fn event(sequence: u64) -> LifecycleEvent {
    LifecycleEvent::ExposureUpdated {
        schema_version: 1,
        sequence,
        account: "account-secret".into(),
        delta: 1,
    }
}

#[test]
fn audit_store_replays_authoritative_order_and_redacts_at_export_boundary() {
    let store = LifecycleAuditStore::new(10).unwrap();
    store.grant_export_access("auditor").unwrap();
    store.append(event(1)).unwrap();
    store.append(event(2)).unwrap();
    let snapshot = store.snapshot().unwrap();

    let restored = LifecycleAuditStore::new(10).unwrap();
    restored.grant_export_access("auditor").unwrap();
    restored.replay(&snapshot).unwrap();
    let export = restored
        .export("auditor", "export-1", Some("retention-owner-salt"))
        .unwrap();
    assert_eq!(export.events.len(), 2);
    assert!(!serde_json::to_string(&export)
        .unwrap()
        .contains("account-secret"));
}

#[test]
fn audit_store_rejects_export_when_authoritative_events_are_tampered() {
    let store = LifecycleAuditStore::new(10).unwrap();
    store.grant_export_access("auditor").unwrap();
    store.append(event(1)).unwrap();
    let snapshot = store.snapshot().unwrap();
    let mut events: Vec<LifecycleEvent> = serde_json::from_slice(&snapshot).unwrap();
    events[0] = event(2);
    let tampered = serde_json::to_vec(&events).unwrap();
    assert!(store.replay(&tampered).is_err());
}

#[test]
fn audit_store_fails_closed_for_unauthorized_and_out_of_order_writes() {
    let store = LifecycleAuditStore::new(1).unwrap();
    assert!(store.export("intruder", "export-1", None).is_err());
    assert!(store.append(event(2)).is_err());
    store.append(event(1)).unwrap();
    assert!(store.append(event(2)).is_err());
}
