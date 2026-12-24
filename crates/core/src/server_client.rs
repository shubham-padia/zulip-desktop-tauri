use std::{error::Error, io, time::Duration};

use reqwest::{Client, ClientBuilder, Response, redirect::Policy};
use thiserror::Error;
use url::Url;

use crate::{
    CertificateProblem, ConnectionProblem, Proxy, ProxyBypass, ProxyRules, ProxyServer, ServerInfo,
    ServerInfoError, ServerUrl,
};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than any server needs, and little enough for any computer.
const LONGEST_BODY: usize = 1024 * 1024;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("the app can't use the proxy settings for its own requests")]
    UnsupportedProxy,
    #[error("the system has no certificates to check a server with")]
    NoCertificates,
    #[error("could not reach the server: {0}")]
    Unreachable(reqwest::Error),
    #[error("the certificate of the server is not valid: {1}")]
    InvalidCertificate(CertificateProblem, reqwest::Error),
    #[error("the server answered with {0}")]
    Failing(reqwest::StatusCode),
    /// See `Redirects`.
    #[error("the server redirects to an address that the app doesn't follow")]
    RefusedRedirect,
    #[error("the response is too long")]
    TooLong,
    #[error(transparent)]
    Invalid(#[from] ServerInfoError),
}

impl From<reqwest::Error> for ServerError {
    fn from(error: reqwest::Error) -> Self {
        // Errors are logged, and a user can send the log to somebody.
        let error = error.without_url();
        match certificate_problem(&error) {
            Some(problem) => Self::InvalidCertificate(problem, error),
            // The server answers, but always with another address.
            None if error.is_redirect() => Self::RefusedRedirect,
            None => Self::Unreachable(error),
        }
    }
}

fn certificate_problem(error: &(dyn Error + 'static)) -> Option<CertificateProblem> {
    if let Some(error) = error.downcast_ref::<rustls::Error>() {
        return match error {
            rustls::Error::InvalidCertificate(error) => Some(error.into()),
            _ => None,
        };
    }
    // The source of an `io::Error` is that of the error in it, not that error.
    let inner = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::get_ref);
    match inner {
        Some(inner) => certificate_problem(inner),
        None => error.source().and_then(certificate_problem),
    }
}

impl From<&rustls::CertificateError> for CertificateProblem {
    fn from(error: &rustls::CertificateError) -> Self {
        use rustls::CertificateError as E;
        match error {
            E::Expired | E::ExpiredContext { .. } => Self::Expired,
            E::NotValidYet | E::NotValidYetContext { .. } => Self::NotYetValid,
            E::NotValidForName | E::NotValidForNameContext { .. } => Self::WrongAddress,
            E::UnknownIssuer => Self::UnknownIssuer,
            E::Revoked => Self::Revoked,
            E::Other(error) => certificate_problem_on_macos(&error.to_string()),
            _ => Self::Other,
        }
    }
}

/// On macOS, rustls-platform-verifier only gives most errors as a text in the
/// user's language, with the system's number of the error at the end.
fn certificate_problem_on_macos(error: &str) -> CertificateProblem {
    match error.rsplit(' ').next() {
        Some("-67818") => CertificateProblem::Expired,
        Some("-67819") => CertificateProblem::NotYetValid,
        _ => CertificateProblem::Other,
    }
}

impl ServerError {
    /// Why no page of the server can load.
    ///
    /// Returns `None` if the server answered something unexpected. A page can
    /// still work then. For example, a company's login page can be in front of
    /// the server. A web view can also support a proxy that the app doesn't.
    #[must_use]
    pub const fn connection_problem(&self) -> Option<ConnectionProblem> {
        match self {
            Self::Unreachable(_) => Some(ConnectionProblem::Unreachable),
            Self::Failing(_) => Some(ConnectionProblem::ServerError),
            Self::InvalidCertificate(problem, _) => {
                Some(ConnectionProblem::InvalidCertificate(*problem))
            }
            Self::NoCertificates => Some(ConnectionProblem::NoCertificates),
            Self::UnsupportedProxy | Self::RefusedRedirect | Self::TooLong | Self::Invalid(_) => {
                None
            }
        }
    }
}

/// The user's proxy, for the requests that the app sends itself.
#[derive(Clone, Debug)]
pub struct ClientProxy(Proxy);

impl ClientProxy {
    /// Returns `None` if the app can't use this proxy. It must not connect then.
    #[must_use]
    pub fn new(proxy: &Proxy) -> Option<Self> {
        let is_usable = match proxy {
            Proxy::System | Proxy::Direct => true,
            // reqwest ignores a server for which this fails, and connects
            // directly.
            Proxy::Servers { rules, .. } => [rules.http(), rules.https()]
                .into_iter()
                .flatten()
                .all(|server| reqwest::Proxy::all(server.reqwest_url()).is_ok()),
            // reqwest can't run a PAC file.
            Proxy::Pac(_) | Proxy::Missing => false,
        };
        is_usable.then(|| Self(proxy.clone()))
    }

    /// Makes a client connect through the proxy.
    pub fn apply(&self, client: ClientBuilder) -> ClientBuilder {
        match &self.0 {
            Proxy::Servers { rules, bypass } => with_servers(client, rules.clone(), bypass.clone()),
            Proxy::Direct => client.no_proxy(),
            Proxy::System | Proxy::Pac(_) | Proxy::Missing => client,
        }
    }
}

fn with_servers(client: ClientBuilder, rules: ProxyRules, bypass: ProxyBypass) -> ClientBuilder {
    client.proxy(reqwest::Proxy::custom(move |url| {
        let server = match url.scheme() {
            _ if bypass.contains(url) => None,
            "https" => rules.https(),
            _ => rules.http(),
        };
        server.map(ProxyServer::reqwest_url)
    }))
}

/// Which redirects of a server to follow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Redirects {
    /// Not from https to http. Anybody in the network could answer then.
    Encrypted,
    None,
}

impl From<Redirects> for Policy {
    fn from(redirects: Redirects) -> Self {
        match redirects {
            Redirects::Encrypted => Self::custom(|attempt| {
                let previous = attempt.previous().last();
                if previous.is_some_and(|url| loses_encryption(url, attempt.url())) {
                    attempt.stop()
                } else {
                    Self::default().redirect(attempt)
                }
            }),
            Redirects::None => Self::none(),
        }
    }
}

pub(crate) fn loses_encryption(from: &Url, to: &Url) -> bool {
    from.scheme() == "https" && to.scheme() != "https"
}

/// Sends the app's own requests to Zulip servers, with the system's
/// certificates and the proxy that the web views use.
///
/// Without the clients, the app must not connect.
#[derive(Clone, Debug)]
pub struct ServerClient(Result<Clients, NoClient>);

/// A client always does the same with redirects.
#[derive(Clone, Debug)]
struct Clients {
    encrypted: Client,
    none: Client,
}

#[derive(Clone, Copy, Debug)]
enum NoClient {
    UnsupportedProxy,
    NoCertificates,
}

impl From<NoClient> for ServerError {
    fn from(reason: NoClient) -> Self {
        match reason {
            NoClient::UnsupportedProxy => Self::UnsupportedProxy,
            NoClient::NoCertificates => Self::NoCertificates,
        }
    }
}

impl ServerClient {
    /// `proxy` is `None` if the app can't use the user's proxy.
    #[must_use]
    pub fn new(user_agent: &str, proxy: Option<&Proxy>) -> Self {
        let Some(proxy) = proxy.and_then(ClientProxy::new) else {
            return Self(Err(NoClient::UnsupportedProxy));
        };
        let build = |redirects: Redirects| {
            let client = Client::builder()
                .user_agent(user_agent)
                .timeout(TIMEOUT)
                .redirect(redirects.into());
            proxy.apply(client).build()
        };
        let build_all = || {
            Ok(Clients {
                encrypted: build(Redirects::Encrypted)?,
                none: build(Redirects::None)?,
            })
        };
        Self(build_all().map_err(|error: reqwest::Error| {
            // This happens on a small Linux system without `ca-certificates`.
            log::error!("Could not load the certificates of the system: {error:?}");
            NoClient::NoCertificates
        }))
    }

    fn client(&self, redirects: Redirects) -> Result<&Client, ServerError> {
        let clients = self.0.as_ref().map_err(|reason| *reason)?;
        Ok(match redirects {
            Redirects::Encrypted => &clients.encrypted,
            Redirects::None => &clients.none,
        })
    }

    /// Asks for `GET /api/v1/server_settings`, which needs no login.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no Zulip organization at this address, or
    /// it can't be reached.
    pub async fn fetch_info(
        &self,
        url: &ServerUrl,
        redirects: Redirects,
    ) -> Result<ServerInfo, ServerError> {
        let client = self.client(redirects)?;
        let mut url = url.as_url().clone();
        url.set_path("/api/v1/server_settings");
        let response = client.get(url).send().await?;
        if response.status().is_server_error() {
            return Err(ServerError::Failing(response.status()));
        }
        if response.status().is_redirection() {
            return Err(ServerError::RefusedRedirect);
        }
        Ok(ServerInfo::from_json(&read_body(response).await?)?)
    }

    /// Loads a file that needs no login, such as a picture that a server keeps
    /// at another address.
    ///
    /// # Errors
    ///
    /// Returns an error if the file isn't there, or takes too long to load.
    pub async fn fetch_picture(&self, url: Url, timeout: Duration) -> Result<Vec<u8>, ServerError> {
        let client = self.client(Redirects::Encrypted)?;
        let response = client.get(url).timeout(timeout).send().await?;
        if !response.status().is_success() {
            return Err(ServerError::Failing(response.status()));
        }
        read_body(response).await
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
        sync::Arc,
        thread::{self, JoinHandle},
    };

    use super::*;

    #[test]
    fn a_certificate_error_is_found_inside_others() {
        let wrap = |error| io::Error::other(io::Error::other(error));
        let certificate_error = rustls::CertificateError::UnknownIssuer.into();

        assert_eq!(
            certificate_problem(&wrap(certificate_error)),
            Some(CertificateProblem::UnknownIssuer)
        );
        assert_eq!(
            certificate_problem(&wrap(rustls::Error::HandshakeNotComplete)),
            None
        );
    }

    #[test]
    fn the_errors_of_macos_are_recognized_by_their_number() {
        for (error, problem) in [
            (
                "“*.example.com” certificate is expired: -67818",
                CertificateProblem::Expired,
            ),
            ("Zertifikat: -67819", CertificateProblem::NotYetValid),
            ("Something else: -67820", CertificateProblem::Other),
            ("", CertificateProblem::Other),
        ] {
            assert_eq!(certificate_problem_on_macos(error), problem, "{error}");
        }
    }

    #[test]
    fn each_certificate_error_has_its_own_problem() {
        use rustls::CertificateError as E;
        let macos_error = io::Error::other("Expired: -67818");
        for (error, problem) in [
            (E::Expired, CertificateProblem::Expired),
            (E::NotValidYet, CertificateProblem::NotYetValid),
            (E::NotValidForName, CertificateProblem::WrongAddress),
            (E::UnknownIssuer, CertificateProblem::UnknownIssuer),
            (E::Revoked, CertificateProblem::Revoked),
            (
                E::Other(rustls::OtherError(Arc::new(macos_error))),
                CertificateProblem::Expired,
            ),
            (E::BadEncoding, CertificateProblem::Other),
        ] {
            assert_eq!(CertificateProblem::from(&error), problem, "{error:?}");
        }
    }

    #[test]
    fn a_certificate_problem_stops_every_page() {
        let source = Client::new().get("").build().unwrap_err();
        let error = ServerError::InvalidCertificate(CertificateProblem::Revoked, source);

        assert_eq!(
            error.connection_problem(),
            Some(ConnectionProblem::InvalidCertificate(
                CertificateProblem::Revoked
            ))
        );
    }

    /// Answers one request, and returns that request.
    fn serve(status: &str, body: String) -> (ServerUrl, JoinHandle<String>) {
        let status = status.to_owned();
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

    fn client(proxy: &Proxy) -> ServerClient {
        ServerClient::new("ZulipElectron/5.14.3", Some(proxy))
    }

    fn wait_for<T>(answer: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(answer)
    }

    fn fetch(url: &ServerUrl) -> Result<ServerInfo, ServerError> {
        fetch_through(&Proxy::Direct, url)
    }

    fn fetch_through(proxy: &Proxy, url: &ServerUrl) -> Result<ServerInfo, ServerError> {
        wait_for(client(proxy).fetch_info(url, Redirects::Encrypted))
    }

    #[test]
    fn it_loads_a_picture_unless_the_server_answers_with_an_error() {
        for (status, expected) in [("200 OK", Some("picture")), ("403 Forbidden", None)] {
            let (url, request) = serve(status, "picture".to_owned());
            let url = url.as_url().join("/avatars/1.png").unwrap();

            let picture = wait_for(client(&Proxy::Direct).fetch_picture(url, TIMEOUT)).ok();

            assert_eq!(picture.as_deref(), expected.map(str::as_bytes), "{status}");
            let request = request.join().unwrap();
            assert!(request.starts_with("GET /avatars/1.png "), "{request}");
        }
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
    fn the_caller_chooses_which_redirects_to_follow() {
        for (redirects, is_followed) in [(Redirects::Encrypted, true), (Redirects::None, false)] {
            let (new_url, _) = serve("200 OK", INFO.to_owned());
            let (url, _) = serve(&format!("302 Found\r\nLocation: {new_url}"), String::new());

            let info = wait_for(client(&Proxy::Direct).fetch_info(&url, redirects));

            assert_eq!(info.is_ok(), is_followed, "{redirects:?}");
        }
    }

    #[test]
    fn an_organization_still_opens_after_a_refused_redirect() {
        let (url, _) = serve("302 Found\r\nLocation: http://b.test", String::new());

        let error = wait_for(client(&Proxy::Direct).fetch_info(&url, Redirects::None)).unwrap_err();

        assert!(matches!(error, ServerError::RefusedRedirect), "{error}");
        assert_eq!(error.connection_problem(), None);
    }

    #[test]
    fn an_organization_still_opens_after_redirects_in_a_circle() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url: ServerUrl = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                // A login that needs cookies does this. The page has them.
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: /\r\nContent-Length: 0\r\n\
                      Connection: close\r\n\r\n",
                );
            }
        });

        let error = fetch(&url).unwrap_err();

        assert!(matches!(error, ServerError::RefusedRedirect), "{error}");
        assert_eq!(error.connection_problem(), None);
    }

    #[test]
    fn only_a_step_from_https_to_http_loses_encryption() {
        let [http, https] = ["http://a.test", "https://a.test"].map(|url| url.parse().unwrap());

        assert!(loses_encryption(&https, &http));
        for (from, to) in [(&http, &http), (&http, &https), (&https, &https)] {
            assert!(!loses_encryption(from, to), "{from} {to}");
        }
    }

    #[test]
    fn it_asks_the_proxy_server() {
        let (server, request) = serve("200 OK", INFO.to_owned());
        let proxy = Proxy::Servers {
            rules: server.to_string().parse().unwrap(),
            bypass: ProxyBypass::default(),
        };
        let url = "http://zulip.test".parse().unwrap();

        assert!(fetch_through(&proxy, &url).is_ok());

        let request = request.join().unwrap();
        assert!(
            request.starts_with("GET http://zulip.test/api/v1/server_settings "),
            "{request}"
        );
    }

    #[test]
    fn an_encrypted_connection_can_have_its_own_proxy_server() {
        let (server, request) = serve("502 Bad Gateway", String::new());
        let address = server.as_url().authority().to_owned();
        let proxy = Proxy::Servers {
            // Nothing answers at the first port.
            rules: format!("http=127.0.0.1:1;https={address}").parse().unwrap(),
            bypass: ProxyBypass::default(),
        };

        assert!(fetch_through(&proxy, &"https://zulip.test".parse().unwrap()).is_err());

        let request = request.join().unwrap();
        assert!(request.starts_with("CONNECT zulip.test:443 "), "{request}");
    }

    #[test]
    fn some_addresses_skip_the_proxy_server() {
        let (url, request) = serve("200 OK", INFO.to_owned());
        // Nothing answers at this port.
        let [direct, through_proxy] = ["", "<-loopback>"].map(|bypass| Proxy::Servers {
            rules: "http://127.0.0.1:1".parse().unwrap(),
            bypass: bypass.parse().unwrap(),
        });

        assert!(fetch_through(&through_proxy, &url).is_err());
        assert!(fetch_through(&direct, &url).is_ok());

        let request = request.join().unwrap();
        assert!(request.starts_with("GET /api/"), "{request}");
    }

    #[test]
    fn it_never_connects_around_a_proxy_that_it_cannot_use() {
        let url = "http://127.0.0.1:1".parse().unwrap();
        let pac = Proxy::Pac("https://a.test/proxy.pac".parse().unwrap());
        for proxy in [pac, Proxy::Missing] {
            let error = fetch_through(&proxy, &url).unwrap_err();
            assert!(matches!(error, ServerError::UnsupportedProxy), "{error}");
            assert!(error.connection_problem().is_none());
        }
    }

    #[test]
    fn a_system_without_certificates_trusts_no_server() {
        let client = ServerClient(Err(NoClient::NoCertificates));
        let url = "https://a.test".parse().unwrap();

        let error = wait_for(client.fetch_info(&url, Redirects::Encrypted)).unwrap_err();

        assert_eq!(
            error.connection_problem(),
            Some(ConnectionProblem::NoCertificates)
        );
    }

    #[test]
    fn a_failing_server_is_an_outage() {
        let (url, _) = serve("502 Bad Gateway", INFO.to_owned());

        let error = fetch(&url).unwrap_err();

        assert!(matches!(error, ServerError::Failing(_)), "{error}");
        assert_eq!(
            error.connection_problem(),
            Some(ConnectionProblem::ServerError)
        );
    }

    #[test]
    fn a_server_that_is_not_there_is_an_outage() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        drop(listener);

        let error = fetch(&url).unwrap_err();

        assert_eq!(
            error.connection_problem(),
            Some(ConnectionProblem::Unreachable)
        );
        assert!(!error.to_string().contains("127.0.0.1"), "{error}");
    }

    #[test]
    fn another_kind_of_server_is_not_an_outage() {
        for status in ["200 OK", "403 Forbidden", "404 Not Found"] {
            let (url, _) = serve(status, "<!doctype html>".to_owned());

            let error = fetch(&url).unwrap_err();

            assert!(matches!(error, ServerError::Invalid(_)), "{error}");
            assert_eq!(error.connection_problem(), None);
        }
    }

    #[test]
    fn a_long_response_is_refused() {
        let info_of_length = |length: usize| INFO.to_owned() + &" ".repeat(length - INFO.len());
        let (url, _) = serve("200 OK", info_of_length(LONGEST_BODY));
        assert!(fetch(&url).is_ok());

        let (url, _) = serve("200 OK", info_of_length(LONGEST_BODY + 1));
        assert!(matches!(fetch(&url), Err(ServerError::TooLong)));
    }
}
