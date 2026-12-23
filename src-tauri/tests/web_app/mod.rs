//! What the app needs from a server to show its page.

/// What the server at an address says about itself. The app shows no page of
/// another server.
pub(crate) fn server_settings(address: &str) -> String {
    format!(
        r#"{{
            "result": "success",
            "authentication_methods": {{}},
            "realm_name": "Test",
            "realm_uri": "{address}",
            "zulip_version": "10.0",
            "zulip_feature_level": 400
        }}"#
    )
}
