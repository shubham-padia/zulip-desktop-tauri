//! Downloads programs in the web view of Windows.
//!
//! `WebView2` asks whether to keep a program, unless the user has already opened
//! the organization on an earlier day. An app that handles downloads itself gets
//! no such question, only a download that never ends.
//!
//! `WebView2` doesn't ask about an address that the user typed, and an address
//! that the app opens counts as that. In the page of the organization, this
//! would look to the web app as if the user left. So it happens in a hidden web
//! view with the same login. Windows still checks the program before it starts.

use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Url, Webview, Wry, async_runtime,
    webview::{
        DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionResponse, WebviewBuilder,
    },
};
use tokio::time;
use zulip_desktop_core::{DownloadSource, OrganizationId, questioned_upload};

use crate::{
    app_state::{AppState, lock},
    downloads, pages, platform, proxy, shell,
};

const LABEL_PREFIX: &str = "download-";
/// Each web view needs memory, and a page can start a download without a click.
const MAXIMUM: usize = 5;
/// How long a server may take before it sends something.
const LONGEST_WAIT: Duration = Duration::from_mins(1);

/// The downloads of this kind. Each has a web view, or gets one soon.
#[derive(Default)]
pub(crate) struct QuestionedDownloads {
    last_id: u32,
    downloads: Vec<QuestionedDownload>,
}

struct QuestionedDownload {
    download_id: u32,
    organization_id: OrganizationId,
    /// Whether the web view gets the file now.
    is_running: bool,
}

impl QuestionedDownloads {
    /// Returns the ID of a new download, or `None` if the organization has too
    /// many.
    fn add(&mut self, organization_id: OrganizationId) -> Option<u32> {
        let is_from_organization =
            |download: &&QuestionedDownload| download.organization_id == organization_id;
        if self.downloads.iter().filter(is_from_organization).count() >= MAXIMUM {
            return None;
        }
        self.last_id += 1;
        self.downloads.push(QuestionedDownload {
            download_id: self.last_id,
            organization_id,
            is_running: false,
        });
        Some(self.last_id)
    }

    fn start(&mut self, download_id: u32) {
        for download in &mut self.downloads {
            if download.download_id == download_id {
                download.is_running = true;
            }
        }
    }

    fn has(&self, download_id: u32) -> bool {
        self.downloads
            .iter()
            .any(|download| download.download_id == download_id)
    }

    fn is_waiting(&self, download_id: u32) -> bool {
        self.downloads
            .iter()
            .any(|download| download.download_id == download_id && !download.is_running)
    }

    fn remove(&mut self, download_id: u32) {
        self.downloads
            .retain(|download| download.download_id != download_id);
    }
}

fn state(app: &AppHandle) -> MutexGuard<'_, QuestionedDownloads> {
    lock(app.state::<Mutex<QuestionedDownloads>>().inner())
}

/// A download, as its web view needs it.
#[derive(Clone)]
struct Request {
    app: AppHandle,
    download_id: u32,
    organization_id: OrganizationId,
    file_name: String,
}

/// Takes over a download that would not end. Returns whether it does.
pub(crate) fn take_over(app: &AppHandle, source: &DownloadSource, file_name: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let organization_id = source.organization_id;
    let addresses = app.state::<AppState>().read(|state| {
        let organization = state.organizations().get(organization_id)?;
        questioned_upload(&organization.url, &source.url, file_name)
    });
    let Some(addresses) = addresses else {
        return false;
    };
    let added = state(app).add(organization_id);
    let Some(download_id) = added else {
        log::warn!("Ignored a download, because too many wait for the server");
        downloads::report_failure(app, organization_id, file_name);
        return true;
    };
    let request = Request {
        app: app.clone(),
        download_id,
        organization_id,
        file_name: file_name.to_owned(),
    };
    // The main thread can be here, and has to open the web view.
    async_runtime::spawn_blocking(move || {
        if let Err(error) = request.open(addresses) {
            log::error!("Could not open a web view for a download: {error}");
            request.fail();
        }
    });
    true
}

impl Request {
    fn open(&self, mut addresses: Vec<Url>) -> tauri::Result<()> {
        let Some(window) = shell::window(&self.app) else {
            self.close();
            return Ok(());
        };
        let first = addresses.remove(0);
        let others = Mutex::new(addresses);
        // No capability has this label, so nothing here can use the app's
        // commands.
        let builder = WebviewBuilder::<Wry>::new(self.label(), proxy::first_url(&first))
            .user_agent(&platform::user_agent())
            .profile_identifier(*self.organization_id.as_bytes())
            .focused(false)
            .disable_javascript()
            .on_navigation(zulip_desktop_core::may_navigate)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_permission_request(|_, _| PermissionResponse::Deny)
            .on_page_load({
                let request = self.clone();
                move |webview, payload| {
                    // This doesn't come for a file that the web view downloads.
                    if payload.event() == PageLoadEvent::Started {
                        let next = lock(&others).pop();
                        request.try_again(&webview, next);
                    }
                }
            })
            .on_download({
                let request = self.clone();
                move |_, event| request.handle(event)
            });
        let webview = proxy::open_webview(
            &window,
            Some(&first),
            builder,
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(0, 0),
        )?;
        webview.hide()?;
        // Nothing could close this web view before. So look again whether the
        // download has ended, or the page of the organization has closed.
        let page = self.app.get_webview(&pages::label(self.organization_id));
        if page.is_none() || !state(&self.app).has(self.download_id) {
            self.close();
        }
        self.limit_wait();
        Ok(())
    }

    fn handle(&self, event: DownloadEvent<'_>) -> bool {
        let is_request = matches!(event, DownloadEvent::Requested { .. });
        let is_accepted = downloads::handle(&self.app, self.organization_id, event);
        if is_request && is_accepted {
            state(&self.app).start(self.download_id);
        } else {
            self.close();
        }
        is_accepted
    }

    /// The server sent a page instead of the file. That can be an error, or the
    /// file itself, if a browser can show it.
    fn try_again(&self, webview: &Webview, address: Option<Url>) {
        let Some(address) = address else {
            return self.fail();
        };
        if let Err(error) = webview.navigate(address) {
            log::error!("Could not open the other address of a download: {error}");
            self.fail();
        }
    }

    fn limit_wait(&self) {
        let request = self.clone();
        async_runtime::spawn(async move {
            time::sleep(LONGEST_WAIT).await;
            if state(&request.app).is_waiting(request.download_id) {
                log::warn!("Stopped a download, because the server doesn't answer");
                request.fail();
            }
        });
    }

    fn fail(&self) {
        downloads::report_failure(&self.app, self.organization_id, &self.file_name);
        self.close();
    }

    fn close(&self) {
        close(&self.app, self.download_id, &self.label());
    }

    fn label(&self) -> String {
        label(self.organization_id, self.download_id)
    }
}

/// Stops the downloads of an organization whose page closes.
pub(crate) fn close_all(app: &AppHandle, organization_id: OrganizationId) {
    let download_ids: Vec<u32> = state(app)
        .downloads
        .iter()
        .filter(|download| download.organization_id == organization_id)
        .map(|download| download.download_id)
        .collect();
    for download_id in download_ids {
        close(app, download_id, &label(organization_id, download_id));
    }
}

fn close(app: &AppHandle, download_id: u32, label: &str) {
    state(app).remove(download_id);
    let Some(webview) = app.get_webview(label) else {
        return;
    };
    // A web view can't close while it calls the app.
    async_runtime::spawn_blocking(move || {
        if let Err(error) = webview.close() {
            log::error!("Could not close the web view of a download: {error}");
        }
    });
}

fn label(organization_id: OrganizationId, download_id: u32) -> String {
    format!("{LABEL_PREFIX}{organization_id}-{download_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_organization_has_only_a_few_at_once() {
        let mut downloads = QuestionedDownloads::default();
        let [first, second] = [(); 2].map(|()| OrganizationId::generate());
        let download_ids = [(); MAXIMUM].map(|()| downloads.add(first).unwrap());

        assert_eq!(downloads.add(first), None);
        assert!(downloads.add(second).is_some());

        downloads.remove(download_ids[0]);
        assert!(downloads.add(first).is_some());
        assert_eq!(downloads.add(first), None);
    }

    #[test]
    fn only_a_download_that_has_not_started_waits_for_the_server() {
        let mut downloads = QuestionedDownloads::default();
        let organization_id = OrganizationId::generate();
        let [running, waiting, ended] = [(); 3].map(|()| downloads.add(organization_id).unwrap());

        downloads.start(running);
        downloads.remove(ended);

        let are_waiting = [running, waiting, ended].map(|id| downloads.is_waiting(id));
        assert_eq!(are_waiting, [false, true, false]);
    }
}
