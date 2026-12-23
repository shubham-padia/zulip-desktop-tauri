//! What `WebKitGTK` leaves to the app in the page of an organization.

use std::{cell::Cell, path::Path, rc::Rc};

use tauri::{AppHandle, Manager, Url, Webview};
use webkit2gtk::{
    DownloadExt, LoadEvent, NetworkError, PolicyError, SettingsExt, URIResponse, URIResponseExt,
    WebContextExt, WebView, WebViewExt,
    gio::{Cancellable, TlsCertificateFlags},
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
        let webview = webview.inner();
        let is_waiting_for_user = Rc::new(Cell::new(false));
        webview.connect_is_web_process_responsive_notify({
            let is_waiting_for_user = is_waiting_for_user.clone();
            move |webview| {
                if webview.is_web_process_responsive() {
                    // WebKitGTK also says this as soon as the app hides the page.
                    let app = app.clone();
                    when_page_answers(webview, move |has_answered| {
                        if has_answered {
                            set_responsive(&app, organization_id, true);
                        }
                    });
                } else if !is_waiting_for_user.get() {
                    set_responsive(&app, organization_id, false);
                }
            }
        });
        // A page stops until the user answers its question. If it asks whether
        // to leave the page, WebKitGTK takes that for a page that hangs.
        webview.connect_script_dialog(move |webview, _| {
            is_waiting_for_user.set(true);
            let is_waiting_for_user = is_waiting_for_user.clone();
            when_page_answers(webview, move |_| is_waiting_for_user.set(false));
            // Let WebKitGTK show the question.
            false
        });
    })
}

/// Asks the page itself for a sign of life, because only a page that responds runs
/// a script. If it crashes instead, this says that it has not answered.
fn when_page_answers(webview: &WebView, then: impl FnOnce(bool) + 'static) {
    webview.evaluate_javascript("0", None, None, Cancellable::NONE, move |result| {
        then(result.is_ok());
    });
}

fn set_responsive(app: &AppHandle, organization_id: OrganizationId, is_responsive: bool) {
    app_state::update_page(app, organization_id, |page| {
        page.responsiveness_changed(is_responsive);
    });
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
/// complete. It also goes on with a download after its page has closed.
fn watch_for_downloads(webview: &Webview) -> tauri::Result<()> {
    let app = webview.app_handle().clone();
    webview.with_webview(move |webview| {
        let Some(context) = webview.inner().web_context() else {
            return;
        };
        context.connect_download_started(move |_, download| {
            download.connect_created_destination({
                let app = app.clone();
                move |download, _| {
                    let size = download.response().as_ref().and_then(file_size);
                    if let (Some(file), Some(size)) = (download.destination(), size) {
                        downloads::expect_size(&app, Path::new(&file), size);
                    }
                }
            });
            let app = app.clone();
            download.connect_received_data(move |download, _| {
                let file = download.destination();
                if file.is_some_and(|file| !downloads::is_wanted(&app, Path::new(&file))) {
                    download.cancel();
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
