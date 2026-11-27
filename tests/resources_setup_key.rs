use netstate::resources::setup_key::{declared_setup_key_spec, SetupKey, SetupKeyType};
use netstate::resources::Resource;

fn key() -> SetupKey {
    SetupKey {
        name: "ci".to_string(),
        key_type: SetupKeyType::Reusable,
        expires_in: 2592000,
        auto_groups: vec!["ci".to_string()],
        usage_limit: 0,
        ephemeral: true,
        allow_extra_dns_labels: false,
        revoked: false,
        source_file: None,
    }
}

#[test]
fn valid_key_passes() {
    key().validate().unwrap();
}

#[test]
fn yaml_parses_type_and_defaults() {
    let key: SetupKey = serde_yaml::from_str(
        r#"
name: ci
type: one-off
expires_in: 86400
auto_groups: [ci]
"#,
    )
    .unwrap();
    assert_eq!(key.key_type, SetupKeyType::OneOff);
    assert_eq!(key.usage_limit, 0);
    assert!(!key.ephemeral);
    assert!(!key.revoked);
}

#[test]
fn expires_in_must_be_within_range() {
    let mut key = key();
    key.expires_in = 86399;
    assert!(key.validate().is_err());
    key.expires_in = 31536001;
    assert!(key.validate().is_err());
}

#[test]
fn duplicate_auto_groups_are_rejected() {
    let mut key = key();
    key.auto_groups.push("ci".to_string());
    assert!(key.validate().is_err());
}

#[test]
fn canonicalization_sorts_groups() {
    let a = SetupKey {
        auto_groups: vec!["b".into(), "a".into()],
        ..key()
    };
    let mut b = a.clone();
    b.auto_groups.reverse();
    assert_eq!(declared_setup_key_spec(&a), declared_setup_key_spec(&b));
}
