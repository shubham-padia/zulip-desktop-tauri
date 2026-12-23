//! Checks that a second start doesn't show the page of another organization.
//! It would cover the open one, and take what the user types.
#![cfg(target_os = "linux")]

mod app;

use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::Duration,
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// The first reports can be from before the app has shown its window.
const REPORTS: usize = 5;

/// Tells the server whether it is visible, at each change and in between.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const report = () => fetch(`/page/NAME/${document.visibilityState}`);
    document.addEventListener("visibilitychange", report);
    setInterval(report, 100);
</script>
"#;

struct Report {
    page: String,
    is_visible: bool,
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_second_start_shows_only_the_open_page() {
    for option in ["--unfocused", "--hidden"] {
        let (address, reports) = serve().unwrap();
        let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
        let _app = App::start(data.command(&[option])).unwrap();
        collect(&reports, |_| true).unwrap();

        let mut second = App::start(data.command(&[])).unwrap();
        assert!(second.process.wait().unwrap().success());

        let was_visible = |reports: &Vec<bool>| reports.contains(&true);
        let pages = collect(&reports, |pages| pages.values().any(was_visible)).unwrap();
        let shown = pages.values().filter(|reports| was_visible(reports));
        assert_eq!(shown.count(), 1, "after a start with {option}: {pages:?}");
    }
}

/// Whether each page was visible, in the order of its reports.
type Pages = HashMap<String, Vec<bool>>;

/// Waits until both pages have reported several times, and `is_done`.
fn collect(
    reports: &Receiver<Report>,
    is_done: impl Fn(&Pages) -> bool,
) -> Result<Pages, RecvTimeoutError> {
    let mut pages = Pages::new();
    while pages.len() < 2
        || pages.values().any(|reports| reports.len() < REPORTS)
        || !is_done(&pages)
    {
        let report = reports.recv_timeout(TIMEOUT)?;
        pages
            .entry(report.page)
            .or_default()
            .push(report.is_visible);
    }
    Ok(pages)
}

/// Starts a server that gives each page a name of its own.
fn serve() -> io::Result<(String, Receiver<Report>)> {
    let (sender, reports) = mpsc::channel();
    let page_count = AtomicU32::new(0);
    let (listener, address) = app::listen()?;
    app::serve(listener, move |path| {
        match path.split('/').collect::<Vec<_>>()[..] {
            ["", ""] => {
                let name = page_count.fetch_add(1, Ordering::Relaxed).to_string();
                Some(PAGE.replace("NAME", &name))
            }
            ["", "page", page, visibility] => {
                // The test stops listening when it has its result.
                let _ = sender.send(Report {
                    page: page.to_owned(),
                    is_visible: visibility == "visible",
                });
                Some(String::new())
            }
            _ => None,
        }
    });
    Ok((address, reports))
}
