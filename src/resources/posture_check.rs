use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_POSTURE_CHECK};

/// A NetBird posture check.
///
/// A posture check is a reusable set of device conditions that a policy can
/// require for its source groups. NetState manages the definition, and policies
/// reference it by name through `source_posture_checks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PostureCheck {
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// The checks themselves. At least one check is required by NetState even
    /// though the API allows an empty object: an empty posture check does not
    /// protect anything.
    #[serde(default)]
    pub checks: PostureChecks,

    /// Path to the YAML file this posture check was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

/// The set of conditions in a posture check. Every individual check is
/// optional, but at least one must be present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PostureChecks {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nb_version_check: Option<NbVersionCheck>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version_check: Option<OsVersionCheck>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo_location_check: Option<GeoLocationCheck>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_network_range_check: Option<PeerNetworkRangeCheck>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_check: Option<ProcessCheck>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_check: Option<CertificateCheck>,
}

impl PostureChecks {
    pub fn is_empty(&self) -> bool {
        self.nb_version_check.is_none()
            && self.os_version_check.is_none()
            && self.geo_location_check.is_none()
            && self.peer_network_range_check.is_none()
            && self.process_check.is_none()
            && self.certificate_check.is_none()
    }

    /// Human-readable list of the check types that are enabled.
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.nb_version_check.is_some() {
            out.push("nb_version_check".to_string());
        }
        if self.os_version_check.is_some() {
            out.push("os_version_check".to_string());
        }
        if self.geo_location_check.is_some() {
            out.push("geo_location_check".to_string());
        }
        if self.peer_network_range_check.is_some() {
            out.push("peer_network_range_check".to_string());
        }
        if self.process_check.is_some() {
            out.push("process_check".to_string());
        }
        if self.certificate_check.is_some() {
            out.push("certificate_check".to_string());
        }
        out
    }

    /// Return a copy with order-insensitive lists sorted, for stable hashing
    /// and drift comparison. The API may return locations, ranges, processes,
    /// or certificates in a different order than we sent them.
    pub fn canonicalized(&self) -> Self {
        let mut out = self.clone();
        if let Some(geo) = &mut out.geo_location_check {
            geo.locations.sort_by(|a, b| {
                (&a.country_code, &a.city_name).cmp(&(&b.country_code, &b.city_name))
            });
        }
        if let Some(ranges) = &mut out.peer_network_range_check {
            ranges.ranges.sort();
        }
        if let Some(processes) = &mut out.process_check {
            processes.processes.sort_by(|a, b| {
                (&a.linux_path, &a.mac_path, &a.windows_path).cmp(&(
                    &b.linux_path,
                    &b.mac_path,
                    &b.windows_path,
                ))
            });
        }
        if let Some(certs) = &mut out.certificate_check {
            certs.ca_certificates.sort();
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NbVersionCheck {
    pub min_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OsVersionCheck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub android: Option<OsMinVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub darwin: Option<OsMinVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ios: Option<OsMinVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux: Option<OsMinKernelVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<OsMinKernelVersion>,
}

impl OsVersionCheck {
    pub fn is_empty(&self) -> bool {
        self.android.is_none()
            && self.darwin.is_none()
            && self.ios.is_none()
            && self.linux.is_none()
            && self.windows.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsMinVersion {
    pub min_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsMinKernelVersion {
    pub min_kernel_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoLocationCheck {
    pub locations: Vec<GeoLocation>,
    pub action: CheckAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoLocation {
    pub country_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerNetworkRangeCheck {
    pub ranges: Vec<String>,
    pub action: CheckAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessCheck {
    pub processes: Vec<Process>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Process {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_path: Option<String>,
}

impl Process {
    pub fn has_path(&self) -> bool {
        [&self.linux_path, &self.mac_path, &self.windows_path]
            .into_iter()
            .flatten()
            .any(|p| !p.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateCheck {
    pub ca_certificates: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckAction {
    Allow,
    Deny,
}

impl PostureCheck {
    /// Validate the definition. Checks:
    /// - the name is non-empty,
    /// - at least one check is present,
    /// - each present check has its required values and valid ranges.
    pub fn validate(&self) -> Result<(), ResourceError> {
        validate_name(KIND_POSTURE_CHECK, &self.name)?;

        if self.checks.is_empty() {
            return Err(self.violation("at least one posture check is required"));
        }
        self.checks.validate(&self.name)
    }

    fn violation(&self, details: impl Into<String>) -> ResourceError {
        ResourceError::SchemaViolation {
            resource: KIND_POSTURE_CHECK.to_string(),
            resource_name: self.name.clone(),
            details: details.into(),
        }
    }
}

impl PostureChecks {
    fn validate(&self, posture_name: &str) -> Result<(), ResourceError> {
        let violation = |details: String| ResourceError::SchemaViolation {
            resource: KIND_POSTURE_CHECK.to_string(),
            resource_name: posture_name.to_string(),
            details,
        };

        if let Some(nb) = &self.nb_version_check {
            if nb.min_version.trim().is_empty() {
                return Err(violation(
                    "nb_version_check.min_version must not be empty".to_string(),
                ));
            }
        }

        if let Some(os) = &self.os_version_check {
            if os.is_empty() {
                return Err(violation(
                    "os_version_check must contain at least one operating system".to_string(),
                ));
            }
            for (name, version) in [
                (
                    "android",
                    os.android.as_ref().map(|v| v.min_version.as_str()),
                ),
                ("darwin", os.darwin.as_ref().map(|v| v.min_version.as_str())),
                ("ios", os.ios.as_ref().map(|v| v.min_version.as_str())),
                (
                    "linux",
                    os.linux.as_ref().map(|v| v.min_kernel_version.as_str()),
                ),
                (
                    "windows",
                    os.windows.as_ref().map(|v| v.min_kernel_version.as_str()),
                ),
            ] {
                if let Some(version) = version {
                    if version.trim().is_empty() {
                        return Err(violation(format!(
                            "os_version_check.{name} must have a non-empty version"
                        )));
                    }
                }
            }
        }

        if let Some(geo) = &self.geo_location_check {
            if geo.locations.is_empty() {
                return Err(violation(
                    "geo_location_check.locations must not be empty".to_string(),
                ));
            }
            for location in &geo.locations {
                if !is_country_code(&location.country_code) {
                    return Err(violation(format!(
                        "geo_location_check country code '{}' is not a two-letter ISO 3166-1 alpha-2 code",
                        location.country_code
                    )));
                }
            }
        }

        if let Some(ranges) = &self.peer_network_range_check {
            if ranges.ranges.is_empty() {
                return Err(violation(
                    "peer_network_range_check.ranges must not be empty".to_string(),
                ));
            }
            for range in &ranges.ranges {
                if !is_cidr(range) {
                    return Err(violation(format!(
                        "peer_network_range_check range '{range}' is not valid CIDR notation"
                    )));
                }
            }
        }

        if let Some(processes) = &self.process_check {
            if processes.processes.is_empty() {
                return Err(violation(
                    "process_check.processes must not be empty".to_string(),
                ));
            }
            for process in &processes.processes {
                if !process.has_path() {
                    return Err(violation(
                        "each process_check entry needs at least one of linux_path, mac_path, or windows_path"
                            .to_string(),
                    ));
                }
            }
        }

        if let Some(certs) = &self.certificate_check {
            if certs.ca_certificates.is_empty() {
                return Err(violation(
                    "certificate_check.ca_certificates must not be empty".to_string(),
                ));
            }
            for cert in &certs.ca_certificates {
                if !cert.contains("BEGIN CERTIFICATE") || !cert.contains("END CERTIFICATE") {
                    return Err(violation(
                        "each certificate_check entry must be a PEM certificate with BEGIN and END markers"
                            .to_string(),
                    ));
                }
            }
        }

        Ok(())
    }
}

fn is_country_code(value: &str) -> bool {
    value.len() == 2 && value.chars().all(|c| c.is_ascii_alphabetic())
}

fn is_cidr(value: &str) -> bool {
    let Some((address, prefix)) = value.split_once('/') else {
        return false;
    };
    if prefix.is_empty() {
        return false;
    }
    let Ok(address) = address.parse::<IpAddr>() else {
        return false;
    };
    let Ok(prefix) = prefix.parse::<u8>() else {
        return false;
    };
    match address {
        IpAddr::V4(_) => prefix <= 32,
        IpAddr::V6(_) => prefix <= 128,
    }
}

impl Resource for PostureCheck {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        self.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str) -> PostureCheck {
        PostureCheck {
            name: name.to_string(),
            description: String::new(),
            checks: PostureChecks {
                nb_version_check: Some(NbVersionCheck {
                    min_version: "0.28.0".to_string(),
                }),
                ..PostureChecks::default()
            },
            source_file: None,
        }
    }

    #[test]
    fn valid_minimal_posture_check() {
        check("default").validate().unwrap();
    }

    #[test]
    fn empty_checks_are_rejected() {
        let mut pc = check("default");
        pc.checks = PostureChecks::default();
        assert!(pc.validate().is_err());
    }

    #[test]
    fn cidr_validation() {
        assert!(is_cidr("192.168.1.0/24"));
        assert!(is_cidr("10.0.0.0/8"));
        assert!(is_cidr("2001:db8::/32"));
        assert!(!is_cidr("192.168.1.0"));
        assert!(!is_cidr("192.168.1.0/33"));
        assert!(!is_cidr("not-a-cidr/24"));
        assert!(!is_cidr("2001:db8::/129"));
    }

    #[test]
    fn canonicalization_is_order_insensitive() {
        let mut a = check("a");
        a.checks.peer_network_range_check = Some(PeerNetworkRangeCheck {
            ranges: vec!["10.0.0.0/8".into(), "192.168.0.0/16".into()],
            action: CheckAction::Allow,
        });
        let mut b = a.clone();
        b.checks
            .peer_network_range_check
            .as_mut()
            .unwrap()
            .ranges
            .reverse();
        assert_eq!(a.checks.canonicalized(), b.checks.canonicalized());
    }
}
