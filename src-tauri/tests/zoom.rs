//! Checks that a page has the zoom that the user chose for its organization.
//!
//! The web view of each system does this in its own way, so this starts the real
//! app, which stays hidden.

mod app;

use std::{
    fs,
    sync::mpsc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Tells how large everything is, once it has loaded again.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    if (location.search === "") {
        location.search = "?again";
    } else {
        setInterval(() => fetch(`/scale/${devicePixelRatio}`), 200);
    }
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn each_organization_has_its_own_zoom() {
    let (sender, requests) = mpsc::channel();
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        matches!(path, "/" | "/?again").then(|| PAGE.to_owned())
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let saved = fs::read(data.folders[0].join("organizations.json")).unwrap();
    let saved: Value = serde_json::from_slice(&saved).unwrap();
    let [first, second] = [0, 1].map(|index| {
        saved["organizations"][index]["organization_id"]
            .as_str()
            .unwrap()
    });
    // Two steps make the page 20% larger.
    fs::write(
        data.folders[0].join("zoom.json"),
        json!({first: 4, second: -4}).to_string(),
    )
    .unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    // The screen can make everything larger too, but the same for both pages.
    let expected_ratio = 1.2_f64.powi(4);
    let mut scales: Vec<f64> = Vec::new();
    let start = Instant::now();
    while !scales.iter().any(|large| {
        scales
            .iter()
            .any(|small| (large / small - expected_ratio).abs() < 0.01)
    }) {
        assert!(start.elapsed() < TIMEOUT, "{scales:?}");
        let path = requests.recv_timeout(TIMEOUT).unwrap();
        if let Some(scale) = path.strip_prefix("/scale/") {
            scales.push(scale.parse().unwrap());
        }
    }
}
