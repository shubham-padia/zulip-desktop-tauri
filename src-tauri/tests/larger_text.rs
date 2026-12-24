//! Checks that a page leaves the list of organizations its room if the user has
//! made the text of the system larger. The list is larger then too.
//!
//! The shell gives the page its place, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(20);
/// `--rail-width` in `ui/design/tokens.css`.
const LIST_WIDTH: f64 = 60.0;

const PAGE: &str = r"<!DOCTYPE html>
<script>
    const report = () => {
        const width = innerWidth * devicePixelRatio;
        fetch(`/room/${outerWidth - width}`);
    };
    setInterval(report, 100);
</script>
";

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_page_leaves_room_for_the_list_with_larger_text() {
    for text_scale in [1.0, 1.5, 2.0] {
        let (sender, rooms) = mpsc::channel();
        let (listener, address) = app::listen().unwrap();
        let settings = web_app::server_settings(&address);
        app::serve(listener, move |path| match path {
            "/" => Some(PAGE.to_owned()),
            "/api/v1/server_settings" => Some(settings.clone()),
            _ => {
                let room: f64 = path.strip_prefix("/room/")?.parse().ok()?;
                // The test stops listening when it has its result.
                let _ = sender.send(room);
                Some(String::new())
            }
        });
        let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
        let mut command = data.command(&["--unfocused"]);
        command.env("GDK_DPI_SCALE", text_scale.to_string());
        let _app = App::start(command).unwrap();

        // The page can be there before the shell has given it its place.
        let start = Instant::now();
        let list_width = LIST_WIDTH * text_scale;
        loop {
            let room = rooms.recv_timeout(TIMEOUT).unwrap();
            // The width of the page is a whole number of CSS pixels.
            if (room - list_width).abs() <= text_scale {
                break;
            }
            assert!(
                start.elapsed() < TIMEOUT,
                "{room} pixels for the list with text at {text_scale}"
            );
        }
    }
}
