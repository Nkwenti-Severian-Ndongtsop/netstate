use netstate::resources::peer::Peer;

#[test]
fn validate_peer_valid() {
    let peer = Peer {
        name: "web-01".to_string(),
        description: "Web tier".to_string(),
        source_file: None,
    };
    assert!(peer.validate().is_ok());
}

#[test]
fn validate_peer_empty_name() {
    let peer = Peer {
        name: String::new(),
        description: String::new(),
        source_file: None,
    };
    assert!(peer.validate().is_err());
}

#[test]
fn validate_peer_lenient_name_is_ok() {
    // NetBird accepts spaces in names; netstate must too.
    let peer = Peer {
        name: "bad name".to_string(),
        description: String::new(),
        source_file: None,
    };
    assert!(peer.validate().is_ok());
}

#[test]
fn peer_deserialize_with_defaults() {
    let yaml = "name: db-01\n";
    let peer: Peer = serde_yaml::from_str(yaml).unwrap();
    assert_eq!(peer.name, "db-01");
    assert!(peer.description.is_empty());
}
