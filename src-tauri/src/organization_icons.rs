//! Loads the organizations' icons, and gives the copies to the shell.

use std::time::Duration;

use tauri::{
    AppHandle, Manager, UriSchemeContext, Url, Wry, async_runtime,
    http::{Request, Response, StatusCode, header},
};
use zulip_desktop_core::ServerClient;

use crate::{
    app_state::{self, AppState},
    shell,
};

/// The scheme of the addresses of the copies. Every web view can ask for them.
pub(crate) const SCHEME: &str = "icon";
const TIMEOUT: Duration = Duration::from_secs(30);

/// Loads icons that have no copy yet.
pub(crate) fn load(app: &AppHandle, icon_urls: Vec<Url>) {
    for url in icon_urls {
        let app = app.clone();
        async_runtime::spawn(async move {
            let client = app.state::<ServerClient>();
            let icon = match client.fetch_picture(url.clone(), TIMEOUT).await {
                Ok(icon) => icon,
                Err(error) => {
                    log::warn!("Could not load the icon of an organization: {error}");
                    return;
                }
            };
            if let Err(error) = app_state::change(&app, |state| state.save_icon(&url, &icon)) {
                log::warn!("Could not save the icon of an organization: {error}");
            }
        });
    }
}

/// Answers a request for a copy. A page of an organization gets none, because it
/// must not learn about the others.
pub(crate) fn answer(
    context: &UriSchemeContext<'_, Wry>,
    request: &Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let icon = (context.webview_label() == shell::WEBVIEW_LABEL)
        .then(|| {
            let name = request.uri().path().trim_start_matches('/');
            let state = context.app_handle().state::<AppState>();
            state.read(|state| state.read_icon(name))
        })
        .flatten();
    let Some((content_type, file)) = icon else {
        let mut response = Response::default();
        *response.status_mut() = StatusCode::NOT_FOUND;
        return response;
    };
    let mut response = Response::new(file);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static(content_type),
    );
    response
}
