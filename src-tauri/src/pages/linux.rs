//! What `WebKitGTK` leaves to the app in the page of an organization.

use std::path::Path;

use tauri::{AppHandle, Manager, Url, Webview};
use webkit2gtk::{
    DownloadExt, LoadEvent, NetworkError, PolicyError, SettingsExt, URIResponse, URIResponseExt,
    WebContextExt, WebViewExt, gio::TlsCertificateFlags,
};
use zulip_desktop_core::{CertificateProblem, OrganizationId, PageContent};

use super::{self as pages, ArrivedPages};
use crate::{
    app_state, context_menu, crashes, downloads, drops, input_method, offered_files, print,
    spelling,
};

pub(super) fn prepare(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let_logins_open_browser(webview)?;
    watch_for_arrivals(webview, organization_id)?;
    watch_for_crash(webview, organization_id)?;
    watch_for_hang(webview, organization_id)?;
    watch_for_failed_load(webview, organization_id)?;
    watch_for_bad_certificate(webview, organization_id)?;
    watch_for_downloads(webview)?;
    drops::watch(webview, organization_id)?;
    offered_files::watch(webview, organization_id)?;
    context_menu::watch(webview, organization_id)?;
    print::watch(webview, organization_id)?;
    input_method::show_unconfirmed_text(webview)?;
    spelling::choose_languages(webview)
}

/// The login page opens the browser by itself. By default, `WebKitGTK` blocks
/// that without a click.
fn let_logins_open_browser(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| {
        if let Some(settings) = webview.inner().settings() {
            settings.set_javascript_can_open_windows_automatically(true);
        }
    })
}

/// Keeps the address of the page that is there, see `ArrivedPages`.
fn watch_for_arrivals(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview.inner().connect_load_changed(move |webview, event| {
            if event == LoadEvent::Committed
                && let Some(url) = webview.uri().and_then(|url| Url::parse(&url).ok())
            {
                app.state::<ArrivedPages>().arrived(organization_id, url);
            }
        });
    })
}

/// Tauri only does this on macOS. On Windows, WebView2 shows a page with a
/// button to load the crashed one again.
fn watch_for_crash(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview.inner().connect_web_process_terminated(move |_, _| {
            crashes::recover(&app, organization_id);
        });
    })
}

/// Only WebKitGTK tells an app that a page doesn't respond, unless the app uses
/// unsafe code.
fn watch_for_hang(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_is_web_process_responsive_notify(move |webview| {
                let is_responsive = webview.is_web_process_responsive();
                app_state::update_page(&app, organization_id, |page| {
                    page.responsiveness_changed(is_responsive);
                });
            });
    })
}

/// WebKitGTK would show its own error, which nothing replaces when the server
/// works again.
fn watch_for_failed_load(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_load_failed(move |_, _, url, error| {
                // Another page loads instead, or the link was a download.
                if error.matches(NetworkError::Cancelled) || error.kind::<PolicyError>().is_some() {
                    return false;
                }
                log::warn!("The page of {organization_id} could not load: {error}");
                crashes::recover_load(&app, organization_id, Url::parse(url).ok().as_ref());
                true
            });
    })
}

/// The app checks the certificate of the organization's own server by itself.
fn watch_for_bad_certificate(
    webview: &Webview,
    organization_id: OrganizationId,
) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        webview
            .inner()
            .connect_load_failed_with_tls_errors(move |_, url, _, errors| {
                let Some(url) = login_site(&app, organization_id, url) else {
                    return false;
                };
                let problem = certificate_problem(errors);
                crashes::login_site_failed(&app, organization_id, &url, Some(problem));
                true
            });
    })
}

/// If a server hangs up too early, WebKitGTK reports that the download is
/// complete.
fn watch_for_downloads(webview: &Webview) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        let Some(context) = webview.inner().web_context() else {
            return;
        };
        context.connect_download_started(move |_, download| {
            let app = app.clone();
            download.connect_created_destination(move |download, _| {
                let size = download.response().as_ref().and_then(file_size);
                if let (Some(file), Some(size)) = (download.destination(), size) {
                    downloads::expect_size(&app, Path::new(&file), size);
                }
            });
        });
    })
}

/// How long the file in a response is, if the server said so. If the server
/// compressed the file, it only said how long that is.
fn file_size(response: &URIResponse) -> Option<u64> {
    let is_compressed = response
        .http_headers()
        .is_some_and(|headers| headers.one("Content-Encoding").is_some());
    // This is also 0 if the server didn't say it.
    let size = response.content_length();
    (size > 0 && !is_compressed).then_some(size)
}

/// Reads the address of another site to log in.
fn login_site(app: &AppHandle, organization_id: OrganizationId, url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    let content = pages::content_at(app, organization_id, &url)?;
    (content == PageContent::LoginElsewhere).then_some(url)
}

fn certificate_problem(errors: TlsCertificateFlags) -> CertificateProblem {
    // There can be several. The first is the most useful to an administrator.
    [
        (TlsCertificateFlags::REVOKED, CertificateProblem::Revoked),
        (TlsCertificateFlags::EXPIRED, CertificateProblem::Expired),
        (
            TlsCertificateFlags::NOT_ACTIVATED,
            CertificateProblem::NotYetValid,
        ),
        (
            TlsCertificateFlags::BAD_IDENTITY,
            CertificateProblem::WrongAddress,
        ),
        (
            TlsCertificateFlags::UNKNOWN_CA,
            CertificateProblem::UnknownIssuer,
        ),
    ]
    .into_iter()
    .find_map(|(flag, problem)| errors.contains(flag).then_some(problem))
    .unwrap_or(CertificateProblem::Other)
}

/// Ends a page that doesn't respond. This also counts as a crash.
pub(super) fn stop(webview: &Webview) -> tauri::Result<()> {
    webview.with_webview(|webview| webview.inner().terminate_web_process())
}
