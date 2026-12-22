//! The user's proxy settings, in every web view.
//!
//! Each system's web view supports a different part of them. See
//! `Proxy::problem`.

use tauri::{
    AppHandle, LogicalPosition, Manager, Size, Url, Webview, WebviewUrl, Window, Wry,
    webview::WebviewBuilder,
};
#[cfg(target_os = "linux")]
use zulip_desktop_core::ConnectionProblem;
use zulip_desktop_core::Proxy;

use crate::app_state::AppState;
#[cfg(target_os = "linux")]
use crate::pages;

/// The proxy that the app started with, or `None` if it must not connect.
fn current(app: &AppHandle) -> Option<Proxy> {
    app.state::<AppState>()
        .read(|state| state.proxy().ok().cloned())
}

/// Opens a web view that follows the settings.
///
/// `url` is the page that the builder has from `first_url`. The shell has none,
/// because its page comes from the app itself.
pub(crate) fn open_webview(
    window: &Window,
    url: Option<&Url>,
    builder: WebviewBuilder<Wry>,
    position: LogicalPosition<f64>,
    size: impl Into<Size>,
) -> tauri::Result<Webview> {
    #[cfg(target_os = "linux")]
    {
        let webview = window.add_child(builder, position, size)?;
        configure(&webview, url.cloned())?;
        Ok(webview)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = url;
        window.add_child(apply(window.app_handle(), builder), position, size)
    }
}

/// Gives a web view that is about to open its proxy settings. All web views
/// have to use the same ones.
#[cfg(windows)]
fn apply(app: &AppHandle, builder: WebviewBuilder<Wry>) -> WebviewBuilder<Wry> {
    // These replace the arguments of wry, which are the first two.
    const DEFAULT_ARGUMENTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,\
        msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

    /// Zulip's web app doesn't use WebRTC, but a frame in it can.
    const NO_WEBRTC_AROUND_PROXY: &str =
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp";

    let proxy = current(app);
    let Some(mut arguments) = proxy.as_ref().and_then(Proxy::chromium_arguments) else {
        return builder;
    };
    if proxy.is_some_and(|proxy| proxy.is_from_user()) {
        arguments = format!("{arguments} {NO_WEBRTC_AROUND_PROXY}");
    }
    builder.additional_browser_args(&format!("{DEFAULT_ARGUMENTS} {arguments}"))
}

/// Macs have no setting for WebRTC, which doesn't use the proxy. Zulip's web
/// app doesn't need it, but a frame in it can use it. A page that tries hard can
/// perhaps still find it.
#[cfg(target_os = "macos")]
const NO_WEBRTC: &str = "delete window.RTCPeerConnection; delete window.webkitRTCPeerConnection;";

/// Gives a web view that is about to open its proxy server.
#[cfg(target_os = "macos")]
fn apply(app: &AppHandle, builder: WebviewBuilder<Wry>) -> WebviewBuilder<Wry> {
    let url = match current(app) {
        Some(Proxy::Servers { rules, .. }) => rules.tauri_url(),
        _ => None,
    };
    match url {
        Some(url) => builder
            .proxy_url(url)
            .initialization_script_for_all_frames(NO_WEBRTC),
        None => builder,
    }
}

/// The address that a page opens with. On Linux, `configure` loads the real
/// one, because it can give the web view its proxy only once it is there.
pub(crate) fn first_url(url: &Url) -> WebviewUrl {
    if cfg!(target_os = "linux")
        && let Ok(blank) = Url::parse("about:blank")
    {
        WebviewUrl::External(blank)
    } else {
        WebviewUrl::External(url.clone())
    }
}

/// Gives a new web view its proxy settings, and then loads `url`. If that
/// fails, closes the page, because loading it later would go around the proxy.
#[cfg(target_os = "linux")]
fn configure(webview: &Webview, url: Option<Url>) -> tauri::Result<()> {
    use webkit2gtk::WebViewExt;

    let Some(proxy) = current(webview.app_handle()) else {
        return Ok(());
    };
    let page = webview.clone();
    webview.with_webview(move |webview| {
        let webview = webview.inner();
        let has_proxy = set_proxy(&webview, &proxy);
        if !has_proxy {
            log::error!("Could not use the proxy settings in {}", page.label());
        }
        let Some(url) = url else { return };
        if has_proxy {
            webview.load_uri(url.as_str());
        } else if let Some(organization_id) = pages::organization_id(page.label()) {
            let problem = ConnectionProblem::ProxyUnsupported;
            pages::opening_failed(page.app_handle(), organization_id, problem);
        }
    })
}

/// WebRTC is off in WebKitGTK unless an app turns it on.
#[cfg(target_os = "linux")]
fn set_proxy(webview: &webkit2gtk::WebView, proxy: &Proxy) -> bool {
    use webkit2gtk::{NetworkProxyMode, NetworkProxySettings, WebViewExt, WebsiteDataManagerExt};

    let manager = webview.website_data_manager();
    match (proxy, manager) {
        (Proxy::System, _) => true,
        (Proxy::Direct, Some(manager)) => {
            manager.set_network_proxy_settings(NetworkProxyMode::NoProxy, None);
            true
        }
        (Proxy::Servers { rules, bypass }, Some(manager)) => {
            let others = rules.others().map(ToString::to_string);
            let mut settings =
                NetworkProxySettings::new(others.as_deref(), &bypass.for_webkitgtk().0);
            for (scheme, server) in [("http", rules.http()), ("https", rules.https())] {
                if let Some(server) = server {
                    settings.add_proxy_for_scheme(scheme, &server.to_string());
                }
            }
            manager.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut settings));
            true
        }
        _ => false,
    }
}
