use chrono::{TimeZone, Utc};
use serde_json::json;
use uuid::Uuid;
use zerpto_iam::events::{
    extension_enabled::{ExtensionEnabled, EVENT_TYPE, SUBJECT},
    extension_enabled_cause::ExtensionEnabledCause,
};

#[test]
fn the_subject_and_type_are_the_contract() {
    assert_eq!(SUBJECT, "zerpto.iam.extension.enabled");
    assert_eq!(EVENT_TYPE, "extension.enabled");
}

#[test]
fn the_causes_serialize_in_snake_case() {
    for (cause, text) in [
        (ExtensionEnabledCause::Enabled, "enabled"),
        (ExtensionEnabledCause::Dependency, "dependency"),
        (ExtensionEnabledCause::TenantCreated, "tenant_created"),
    ] {
        assert_eq!(serde_json::to_value(cause).unwrap(), json!(text));
    }
}

#[test]
fn the_envelope_carries_the_tenant_and_the_documented_fields() {
    let tenant_id = Uuid::now_v7();
    let extension_id = Uuid::now_v7();
    let at = Utc.with_ymd_and_hms(2026, 12, 2, 10, 30, 0).unwrap();
    let event = ExtensionEnabled::new(
        "@zerpto/accounting".to_string(),
        extension_id,
        at,
        ExtensionEnabledCause::TenantCreated,
    );
    let envelope = event.envelope(tenant_id);

    assert_eq!(envelope.event_type, "extension.enabled");
    assert_eq!(envelope.tenant_id, Some(tenant_id.to_string()));
    assert_eq!(
        envelope.data,
        json!({
            "extension_key": "@zerpto/accounting",
            "extension_id": extension_id.to_string(),
            "enabled_at": "2026-12-02T10:30:00Z",
            "cause": "tenant_created",
        })
    );
    let back: ExtensionEnabled = serde_json::from_value(envelope.data).unwrap();
    assert_eq!(back, event);
}
