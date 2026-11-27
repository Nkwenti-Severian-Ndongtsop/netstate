mod common;

use netstate::api::dns_settings::DnsSettingsBody;
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn reads_wrapped_and_flat_settings() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/dns/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": { "disabled_management_groups": ["g1"] }
        })))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/dns/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "disabled_management_groups": ["g2"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;

    let wrapped = client.get_dns_settings().await.unwrap();
    assert_eq!(wrapped.disabled_management_groups, vec!["g1".to_string()]);

    let flat = client.get_dns_settings().await.unwrap();
    assert_eq!(flat.disabled_management_groups, vec!["g2".to_string()]);
}

#[tokio::test]
async fn updates_dns_settings() {
    let server = MockServer::start().await;
    let request = DnsSettingsBody {
        disabled_management_groups: vec!["g1".to_string()],
    };

    Mock::given(method("PUT"))
        .and(path("/api/dns/settings"))
        .and(body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "disabled_management_groups": ["g1"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let updated = common::client_for(&server.uri())
        .await
        .update_dns_settings(&request)
        .await
        .unwrap();
    assert_eq!(updated.disabled_management_groups, vec!["g1".to_string()]);
}
