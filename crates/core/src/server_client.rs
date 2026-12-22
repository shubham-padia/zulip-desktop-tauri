use std::{error::Error, io, time::Duration};

use reqwest::{Client, Response};
use thiserror::Error;

use crate::{ServerInfo, ServerInfoError, ServerUrl};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than any server needs, and little enough for any computer.
const LONGEST_BODY: usize = 1024 * 1024;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("could not reach the server: {0}")]
    Unreachable(reqwest::Error),
    #[error("the certificate of the server is not valid: {0}")]
    InvalidCertificate(reqwest::Error),
    #[error("the server answered with {0}")]
    Failing(reqwest::StatusCode),
    #[error("the response is too long")]
    TooLong,
    #[error(transparent)]
    Invalid(#[from] ServerInfoError),
}

impl From<reqwest::Error> for ServerError {
    fn from(error: reqwest::Error) -> Self {
        // Errors are logged, and a user can send the log to somebody.
        let error = error.without_url();
        if has_certificate_error(&error) {
            Self::InvalidCertificate(error)
        } else {
            Self::Unreachable(error)
        }
    }
}

fn has_certificate_error(error: &(dyn Error + 'static)) -> bool {
    if let Some(error) = error.downcast_ref::<rustls::Error>() {
        return matches!(error, rustls::Error::InvalidCertificate(_));
    }
    // The source of an `io::Error` is that of the error in it, not that error.
    let inner = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::get_ref);
    match inner {
        Some(inner) => has_certificate_error(inner),
        None => error.source().is_some_and(has_certificate_error),
    }
}

impl ServerError {
    /// Whether the server is down, rather than answering something unexpected.
    ///
    /// A page can still work if this app's request doesn't. For example, a
    /// company's login page can be in front of the server.
    #[must_use]
    pub const fn is_outage(&self) -> bool {
        matches!(self, Self::Unreachable(_) | Self::Failing(_))
    }
}

/// Sends the app's own requests to Zulip servers, with the system's proxy and certificates.
#[derive(Clone, Debug)]
pub struct ServerClient(Client);

impl ServerClient {
    /// # Errors
    ///
    /// Returns an error if the system's certificates can't be used.
    pub fn new(user_agent: &str) -> reqwest::Result<Self> {
        let client = Client::builder()
            .user_agent(user_agent)
            .timeout(TIMEOUT)
            .build()?;
        Ok(Self(client))
    }

    /// Asks for `GET /api/v1/server_settings`, which needs no login.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no Zulip organization at this address, or
    /// it can't be reached.
    pub async fn fetch_info(&self, url: &ServerUrl) -> Result<ServerInfo, ServerError> {
        let mut url = url.as_url().clone();
        url.set_path("/api/v1/server_settings");
        let response = self.0.get(url).send().await?;
        if response.status().is_server_error() {
            return Err(ServerError::Failing(response.status()));
        }
        Ok(ServerInfo::from_json(&read_body(response).await?)?)
    }
}

async fn read_body(mut response: Response) -> Result<Vec<u8>, ServerError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > LONGEST_BODY {
            return Err(ServerError::TooLong);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread::{self, JoinHandle},
    };

    use super::*;

    #[test]
    fn a_certificate_error_is_found_inside_others() {
        let wrap = |error| io::Error::other(io::Error::other(error));
        let certificate_error = rustls::CertificateError::UnknownIssuer.into();

        assert!(has_certificate_error(&wrap(certificate_error)));
        assert!(!has_certificate_error(&wrap(
            rustls::Error::HandshakeNotComplete
        )));
    }

    /// Answers one request, and returns that request.
    fn serve(status: &'static str, body: String) -> (ServerUrl, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let request = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let length = stream.read(&mut buffer).unwrap();
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            // The client hangs up on a body that is too long.
            let _ = stream.write_all(body.as_bytes());
            String::from_utf8_lossy(&buffer[..length]).into_owned()
        });
        (url, request)
    }

    fn fetch(url: &ServerUrl) -> Result<ServerInfo, ServerError> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(
                ServerClient::new("ZulipElectron/5.14.3")
                    .unwrap()
                    .fetch_info(url),
            )
    }

    const INFO: &str = r#"{
        "authentication_methods": {},
        "realm_url": "https://zulip.example.com",
        "realm_name": "Example"
    }"#;

    #[test]
    fn it_reads_what_the_server_says() {
        let (url, request) = serve("200 OK", INFO.to_owned());

        assert_eq!(fetch(&url).unwrap().name, "Example");

        let request = request.join().unwrap().to_lowercase();
        assert!(
            request.starts_with("get /api/v1/server_settings http/1.1\r\n"),
            "{request}"
        );
        assert!(
            request.contains("\r\nuser-agent: zulipelectron/5.14.3\r\n"),
            "{request}"
        );
    }

    #[test]
    fn a_failing_server_is_an_outage() {
        let (url, _) = serve("502 Bad Gateway", INFO.to_owned());

        let error = fetch(&url).unwrap_err();

        assert!(matches!(error, ServerError::Failing(_)), "{error}");
        assert!(error.is_outage());
    }

    #[test]
    fn a_server_that_is_not_there_is_an_outage() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        drop(listener);

        let error = fetch(&url).unwrap_err();

        assert!(error.is_outage());
        assert!(!error.to_string().contains("127.0.0.1"), "{error}");
    }

    #[test]
    fn another_kind_of_server_is_not_an_outage() {
        for status in ["200 OK", "403 Forbidden", "404 Not Found"] {
            let (url, _) = serve(status, "<!doctype html>".to_owned());

            let error = fetch(&url).unwrap_err();

            assert!(matches!(error, ServerError::Invalid(_)), "{error}");
            assert!(!error.is_outage());
        }
    }

    #[test]
    fn a_long_response_is_refused() {
        let (url, _) = serve("200 OK", " ".repeat(LONGEST_BODY + 1));

        assert!(matches!(fetch(&url), Err(ServerError::TooLong)));
    }
}
