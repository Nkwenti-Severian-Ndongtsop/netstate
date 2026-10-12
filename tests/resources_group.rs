use netstate::resources::group::Group;
use netstate::resources::names::validate_name;

#[test]
fn valid_names() {
    assert!(validate_name("group", "my-group").is_ok());
    assert!(validate_name("group", "group_1").is_ok());
    assert!(validate_name("group", "prod").is_ok());
    assert!(validate_name("group", "A").is_ok());
    assert!(validate_name("group", "web-01_prod").is_ok());
}

#[test]
fn invalid_names() {
    // The only rule NetBird enforces is non-empty.
    assert!(validate_name("group", "").is_err());
}

#[test]
fn netbird_lenient_names_are_valid() {
    assert!(validate_name("group", "my group").is_ok());
    assert!(validate_name("group", "group/v2").is_ok());
    assert!(validate_name("group", "group:prod").is_ok());
    assert!(validate_name("group", "group@prod").is_ok());
}

#[test]
fn validate_group_valid() {
    let group = Group {
        name: "prod-servers".to_string(),
        description: "Production servers".to_string(),
        peers: vec!["web-01".to_string()],
        source_file: None,
    };
    assert!(group.validate().is_ok());
}

#[test]
fn validate_group_empty_name() {
    let group = Group {
        name: "".to_string(),
        description: "desc".to_string(),
        peers: vec![],
        source_file: None,
    };
    assert!(group.validate().is_err());
}

#[test]
fn validate_group_lenient_name_is_ok() {
    // NetBird accepts spaces in names; netstate must too.
    let group = Group {
        name: "has space".to_string(),
        description: "desc".to_string(),
        peers: vec![],
        source_file: None,
    };
    assert!(group.validate().is_ok());
}

#[test]
fn validate_group_empty_description_is_ok() {
    let group = Group {
        name: "ok".to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    };
    assert!(group.validate().is_ok());
}

#[test]
fn group_serialization_roundtrip() {
    let group = Group {
        name: "test".to_string(),
        description: "Test group".to_string(),
        peers: vec!["p1".to_string(), "p2".to_string()],
        source_file: None,
    };
    let yaml = serde_yaml::to_string(&group).unwrap();
    let deserialized: Group = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(deserialized.name, "test");
    assert_eq!(deserialized.peers, vec!["p1", "p2"]);
}

#[test]
fn group_deserialize_with_defaults() {
    let yaml = "name: mygroup\n";
    let group: Group = serde_yaml::from_str(yaml).unwrap();
    assert_eq!(group.name, "mygroup");
    assert!(group.description.is_empty());
    assert!(group.peers.is_empty());
}
