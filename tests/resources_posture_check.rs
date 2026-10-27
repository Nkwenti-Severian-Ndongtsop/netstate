use netstate::config::server::ServerConfig;
use netstate::resources::posture_check::{
    CheckAction, GeoLocation, GeoLocationCheck, PeerNetworkRangeCheck, PostureCheck, PostureChecks,
};

#[test]
fn parses_every_check_type_from_yaml() {
    let yaml = r#"
posture_checks:
  - name: corporate
    description: Corporate devices
    checks:
      nb_version_check:
        min_version: "0.28.0"
      os_version_check:
        linux:
          min_kernel_version: "5.10"
        windows:
          min_kernel_version: "10.0.19045"
      geo_location_check:
        action: allow
        locations:
          - country_code: DE
            city_name: Berlin
      peer_network_range_check:
        action: allow
        ranges:
          - 10.0.0.0/8
          - 192.168.0.0/16
      process_check:
        processes:
          - linux_path: /usr/local/bin/netbird
      certificate_check:
        ca_certificates:
          - |
            -----BEGIN CERTIFICATE-----
            MIIB
            -----END CERTIFICATE-----
"#;
    let config: ServerConfig = serde_yaml::from_str(yaml).unwrap();
    assert_eq!(config.posture_checks.len(), 1);

    let check = &config.posture_checks[0];
    check.validate().unwrap();
    assert_eq!(check.name, "corporate");
    assert!(check.checks.nb_version_check.is_some());
    assert!(check.checks.os_version_check.is_some());
    assert!(check.checks.geo_location_check.is_some());
    assert!(check.checks.peer_network_range_check.is_some());
    assert!(check.checks.process_check.is_some());
    assert!(check.checks.certificate_check.is_some());
}

#[test]
fn empty_checks_are_rejected() {
    let check = PostureCheck {
        name: "empty".to_string(),
        description: String::new(),
        checks: PostureChecks::default(),
        source_file: None,
    };
    let err = check.validate().unwrap_err();
    assert!(err.to_string().contains("at least one posture check"));
}

#[test]
fn invalid_cidr_is_rejected() {
    let mut check = PostureCheck {
        name: "ranges".to_string(),
        description: String::new(),
        checks: PostureChecks {
            peer_network_range_check: Some(PeerNetworkRangeCheck {
                ranges: vec!["10.0.0.0/33".to_string()],
                action: CheckAction::Allow,
            }),
            ..PostureChecks::default()
        },
        source_file: None,
    };
    assert!(check.validate().is_err());

    check.checks.peer_network_range_check = Some(PeerNetworkRangeCheck {
        ranges: vec!["10.0.0.0/8".to_string(), "2001:db8::/32".to_string()],
        action: CheckAction::Allow,
    });
    check.validate().unwrap();
}

#[test]
fn invalid_country_code_is_rejected() {
    let check = PostureCheck {
        name: "geo".to_string(),
        description: String::new(),
        checks: PostureChecks {
            geo_location_check: Some(GeoLocationCheck {
                locations: vec![GeoLocation {
                    country_code: "Germany".to_string(),
                    city_name: None,
                }],
                action: CheckAction::Allow,
            }),
            ..PostureChecks::default()
        },
        source_file: None,
    };
    assert!(check.validate().is_err());
}

#[test]
fn canonicalization_ignores_list_order() {
    let mut a = PostureCheck {
        name: "ranges".to_string(),
        description: String::new(),
        checks: PostureChecks {
            peer_network_range_check: Some(PeerNetworkRangeCheck {
                ranges: vec!["10.0.0.0/8".to_string(), "192.168.0.0/16".to_string()],
                action: CheckAction::Deny,
            }),
            ..PostureChecks::default()
        },
        source_file: None,
    };
    let mut b = a.clone();
    b.checks
        .peer_network_range_check
        .as_mut()
        .unwrap()
        .ranges
        .reverse();

    assert_eq!(a.checks.canonicalized(), b.checks.canonicalized());
    a.checks.peer_network_range_check.as_mut().unwrap().action = CheckAction::Allow;
    assert_ne!(a.checks.canonicalized(), b.checks.canonicalized());
}
