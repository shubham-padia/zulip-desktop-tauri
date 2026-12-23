use serde::Serialize;
use thiserror::Error;
use ts_rs::TS;

use crate::{Redirects, ServerClient, ServerError, ServerInfo, ServerUrl};

/// Why there is nothing to add at an address. The app's own page explains it
/// to the user.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FindOrganizationError {
    #[error("this is not the address of a server")]
    InvalidAddress,
    #[error("the app can't use the proxy settings for its own requests")]
    ProxyUnsupported,
    #[error("the file of the administrator can't be read")]
    UnusableEnterpriseConfig,
    #[error("the system has no certificates to check a server with")]
    NoCertificates,
    #[error("there is no organization at {0}")]
    NotFound(ServerUrl),
    #[error("{0} doesn't answer")]
    Unreachable(ServerUrl),
    #[error("{0} answers that it has a problem")]
    ServerError(ServerUrl),
    #[error("the certificate of {0} is not valid")]
    InvalidCertificate(ServerUrl),
}

/// Asks the server at an address that the user typed about its organization.
///
/// # Errors
///
/// Returns an error if there is no organization that the app can show.
pub async fn find_organization(
    client: &ServerClient,
    address: &str,
) -> Result<ServerInfo, FindOrganizationError> {
    let url =
        ServerUrl::from_user_input(address).map_err(|_| FindOrganizationError::InvalidAddress)?;
    client
        .fetch_info(&url, Redirects::Encrypted)
        .await
        .map_err(|error| {
            // The error for the user leaves out the details.
            log::warn!("Could not find an organization: {error}");
            explain(&error, url)
        })
}

fn explain(error: &ServerError, url: ServerUrl) -> FindOrganizationError {
    match error {
        ServerError::UnsupportedProxy => FindOrganizationError::ProxyUnsupported,
        ServerError::NoCertificates => FindOrganizationError::NoCertificates,
        ServerError::InvalidCertificate(..) => FindOrganizationError::InvalidCertificate(url),
        ServerError::Unreachable(_) => FindOrganizationError::Unreachable(url),
        ServerError::Failing(_) => FindOrganizationError::ServerError(url),
        ServerError::TooLong | ServerError::RefusedRedirect | ServerError::Invalid(_) => {
            FindOrganizationError::NotFound(url)
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{CertificateProblem, Proxy};

    fn find(address: &str) -> Result<ServerInfo, FindOrganizationError> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(find_organization(
                &ServerClient::new("ZulipElectron/5.14.3", Some(&Proxy::Direct)),
                address,
            ))
    }

    #[test]
    fn a_wrong_address_is_explained() {
        // Nothing listens at this port.
        let unused = "127.0.0.1:1";
        let unreachable =
            FindOrganizationError::Unreachable(format!("https://{unused}").parse().unwrap());
        for (address, error) in [
            ("", FindOrganizationError::InvalidAddress),
            (
                "ftp://zulip.example.com",
                FindOrganizationError::InvalidAddress,
            ),
            (unused, unreachable),
        ] {
            assert_eq!(find(address), Err(error), "{address}");
        }
    }

    #[test]
    fn the_page_can_tell_the_errors_apart() {
        let url: ServerUrl = "https://zulip.example.com".parse().unwrap();

        assert_eq!(
            json!(FindOrganizationError::InvalidAddress),
            json!("invalid_address")
        );
        assert_eq!(
            json!(FindOrganizationError::NotFound(url.clone())),
            json!({"not_found": "https://zulip.example.com"})
        );
        assert_eq!(
            json!(FindOrganizationError::ServerError(url.clone())),
            json!({"server_error": "https://zulip.example.com"})
        );
        assert_eq!(
            json!(FindOrganizationError::Unreachable(url)),
            json!({"unreachable": "https://zulip.example.com"})
        );
    }

    #[test]
    fn each_problem_of_a_server_has_its_own_error() {
        // reqwest has no other way to make an error.
        let error = || reqwest::Client::new().get("").build().unwrap_err();
        let not_json = ServerInfo::from_json(b"<html>").unwrap_err();
        let url: ServerUrl = "https://zulip.example.com".parse().unwrap();
        for (error, expected) in [
            (
                ServerError::UnsupportedProxy,
                FindOrganizationError::ProxyUnsupported,
            ),
            (
                ServerError::NoCertificates,
                FindOrganizationError::NoCertificates,
            ),
            (
                ServerError::InvalidCertificate(CertificateProblem::Expired, error()),
                FindOrganizationError::InvalidCertificate(url.clone()),
            ),
            (
                ServerError::Unreachable(error()),
                FindOrganizationError::Unreachable(url.clone()),
            ),
            (
                ServerError::Failing(reqwest::StatusCode::BAD_GATEWAY),
                FindOrganizationError::ServerError(url.clone()),
            ),
            (
                ServerError::TooLong,
                FindOrganizationError::NotFound(url.clone()),
            ),
            (
                ServerError::RefusedRedirect,
                FindOrganizationError::NotFound(url.clone()),
            ),
            (
                ServerError::Invalid(not_json),
                FindOrganizationError::NotFound(url.clone()),
            ),
        ] {
            assert_eq!(explain(&error, url.clone()), expected, "{error}");
        }
    }
}
