use netstate::resources::dns_settings::{declared_dns_settings_spec, DnsSettings};
use netstate::resources::Resource;

#[test]
fn yaml_defaults_are_applied() {
    let settings: DnsSettings = serde_yaml::from_str("{}").unwrap();
    assert!(settings.disabled_management_groups.is_empty());
}

#[test]
fn valid_settings_pass() {
    DnsSettings {
        disabled_management_groups: vec!["prod".to_string()],
        source_file: None,
    }
    .validate()
    .unwrap();
}

#[test]
fn empty_group_names_are_rejected() {
    let settings = DnsSettings {
        disabled_management_groups: vec![String::new()],
        source_file: None,
    };
    assert!(settings.validate().is_err());
}

#[test]
fn duplicate_groups_are_rejected() {
    let settings = DnsSettings {
        disabled_management_groups: vec!["prod".to_string(), "prod".to_string()],
        source_file: None,
    };
    assert!(settings.validate().is_err());
}

#[test]
fn canonicalization_sorts_groups() {
    let a = DnsSettings {
        disabled_management_groups: vec!["b".into(), "a".into()],
        source_file: None,
    };
    let mut b = a.clone();
    b.disabled_management_groups.reverse();
    assert_eq!(
        declared_dns_settings_spec(&a),
        declared_dns_settings_spec(&b)
    );
}
