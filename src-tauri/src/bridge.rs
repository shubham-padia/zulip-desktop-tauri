//! What the page of an organization can tell the app.
//!
//! The page is code from a server, so nothing from it is trusted. It can only
//! use the commands here, and only about its own organization.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri passes every argument by value"
)]

use serde::{Deserialize, Serialize};
use tauri::{Manager, Webview, ipc::CapabilityBuilder};
use ts_rs::TS;
use zulip_desktop_core::{Organization, OrganizationUpdate, ServerUrl};

use crate::{
    app_state::{self, AppState},
    pages,
};

/// Defines `electron_bridge` in the page. It is built from `bridge/`.
const SCRIPT: &str = include_str!("../../dist/bridge/bridge.js");

const PERMISSIONS: &[&str] = &["allow-report-page-event"];

#[derive(Debug, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub(crate) enum PageEvent {
    UnreadCount { count: u32 },
    Name { name: String },
    IconUrl { url: String },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BridgeError {
    NotAnOrganization,
}

/// The script to run at the start of each page in an organization's web view.
pub(crate) fn script(organization: &Organization) -> String {
    let origin = serde_json::json!(organization.url);
    format!("{{\nconst page_origin = {origin};\n{SCRIPT}\n}}")
}

/// Lets the page of an organization use the commands here.
///
/// The address is a part of the permission, so another site in the same web
/// view can't use them.
pub(crate) fn capability(webview_label: &str, organization: &Organization) -> CapabilityBuilder {
    PERMISSIONS.iter().fold(
        CapabilityBuilder::new(webview_label)
            .local(false)
            .webview(webview_label)
            .remote(address_pattern(&organization.url)),
        |capability, permission| capability.permission(*permission),
    )
}

/// Matches every page of an organization.
///
/// Tauri panics if this isn't a valid pattern. A colon has a meaning in the host
/// of a pattern, and an IPv6 address has some. `ServerUrl` has no other
/// characters like that.
fn address_pattern(url: &ServerUrl) -> String {
    let url = url.to_string();
    match url
        .split_once('[')
        .and_then(|(scheme, rest)| Some((scheme, rest.split_once(']')?)))
    {
        Some((scheme, (address, port))) => {
            format!("{scheme}[{}]{port}/*", address.replace(':', "\\:"))
        }
        None => format!("{url}/*"),
    }
}

/// Finds out which organization's page used a command.
///
/// Tauri has checked the address already. But WebKitGTK reports the address of
/// the page even if a frame in it used the command, so this makes sure that at
/// least the page is right.
fn calling_organization(webview: &Webview) -> Result<Organization, BridgeError> {
    pages::organization_id(webview.label())
        .and_then(|organization_id| {
            webview
                .state::<AppState>()
                .read(|state| state.organizations().get(organization_id).cloned())
        })
        .filter(|organization| {
            webview
                .url()
                .is_ok_and(|url| organization.url.contains(&url))
        })
        .ok_or(BridgeError::NotAnOrganization)
}

#[tauri::command]
pub(crate) fn report_page_event(webview: Webview, event: PageEvent) -> Result<(), BridgeError> {
    let organization = calling_organization(&webview)?;
    let organization_id = organization.organization_id;
    app_state::change(webview.app_handle(), |state| match event {
        PageEvent::UnreadCount { count } => {
            state.set_unread_count(organization_id, count);
        }
        PageEvent::Name { name } => {
            state.update_organization(organization_id, OrganizationUpdate::Name(name));
        }
        PageEvent::IconUrl { url } => {
            if let Some(url) = organization.url.icon_url(&url) {
                state.update_organization(organization_id, OrganizationUpdate::IconUrl(url));
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use tauri::ipc::{Origin, RuntimeAuthority};
    use zulip_desktop_core::{OrganizationList, ServerInfo};

    use super::*;

    const LABEL: &str = "organization-1";

    /// The commands of the app's own page, from its capability.
    fn shell_commands() -> Vec<String> {
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/shell.json")).unwrap();
        capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|permission| command(permission.as_str().unwrap()))
            .collect()
    }

    fn command(permission: &str) -> String {
        permission.strip_prefix("allow-").unwrap().replace('-', "_")
    }

    /// Calls `test` with the permissions of the app after the page of an
    /// organization has opened.
    fn with_page_of(url: &str, test: impl FnOnce(&RuntimeAuthority)) {
        let mut organizations = OrganizationList::default();
        let info = ServerInfo::not_yet_known(url.parse().unwrap());
        let organization_id = organizations.add(info);
        let organization = organizations.get(organization_id).unwrap();
        let mut context = crate::context();
        let authority = context.runtime_authority_mut();
        authority
            .add_capability(capability(LABEL, organization))
            .unwrap();
        test(authority);
    }

    fn is_allowed(authority: &RuntimeAuthority, command: &str, webview: &str, url: &str) -> bool {
        let origin = Origin::Remote {
            url: url.parse().unwrap(),
        };
        authority
            .resolve_access(command, "main", webview, &origin)
            .is_some()
    }

    #[test]
    fn a_page_can_only_use_the_bridge() {
        with_page_of("https://zulip.example.com", |authority| {
            let is_allowed = |command: &str| {
                is_allowed(
                    authority,
                    command,
                    LABEL,
                    "https://zulip.example.com/login/",
                )
            };

            for permission in PERMISSIONS {
                assert!(is_allowed(&command(permission)), "{permission}");
            }
            for command in shell_commands() {
                assert!(!is_allowed(&command), "{command}");
            }
            for command in [
                "a_command_without_a_permission",
                "plugin:dialog|message",
                "plugin:event|listen",
                "plugin:log|log",
                "plugin:opener|open_url",
                "plugin:webview|create_webview",
            ] {
                assert!(!is_allowed(command), "{command}");
            }
        });
    }

    #[test]
    fn only_the_page_of_the_organization_can_use_the_bridge() {
        with_page_of("https://zulip.example.com", |authority| {
            for (webview, url) in [
                (LABEL, "https://login.example.org/"),
                (LABEL, "http://zulip.example.com/"),
                (LABEL, "https://zulip.example.com:8443/"),
                (LABEL, "https://zulip.example.com.example.org/"),
                ("organization-2", "https://zulip.example.com/"),
            ] {
                for permission in PERMISSIONS {
                    let command = command(permission);
                    assert!(!is_allowed(authority, &command, webview, url), "{url}");
                }
            }
        });
    }

    #[test]
    fn every_kind_of_address_can_use_the_bridge() {
        for url in [
            "http://localhost:9991",
            "http://192.0.2.1",
            "http://[2001:db8::1]:9991",
            "https://zulip_1.example.com",
        ] {
            with_page_of(url, |authority| {
                assert!(
                    is_allowed(authority, "report_page_event", LABEL, url),
                    "{url}"
                );
            });
        }
    }
}
