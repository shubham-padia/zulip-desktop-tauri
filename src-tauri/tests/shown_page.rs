//! Checks which page the window shows. The page of another organization would
//! cover the open one, and take what the user types.
#![cfg(target_os = "linux")]

mod app;

use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use serde_json::json;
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
    let was_visible = |reports: &Vec<bool>| reports.contains(&true);
    let starts: [(&[&str], bool); 3] = [
        (&["--unfocused"], false),
        (&["--hidden"], false),
        // The user chose this in the settings.
        (&[], true),
    ];
    for (options, start_minimized) in starts {
        let (address, reports) = serve().unwrap();
        let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
        let settings = json!({"start_minimized": start_minimized}).to_string();
        fs::write(data.folders[0].join("settings.json"), settings).unwrap();
        let _app = App::start(data.command(options)).unwrap();
        let pages = collect(&reports, |_| true).unwrap();
        if options != ["--unfocused"] {
            assert!(!pages.values().any(was_visible), "{options:?}: {pages:?}");
        }

        let mut second = App::start(data.command(&[])).unwrap();
        assert!(second.process.wait().unwrap().success());

        let pages = collect(&reports, |pages| pages.values().any(was_visible)).unwrap();
        let shown = pages.values().filter(|reports| was_visible(reports));
        assert_eq!(
            shown.count(),
            1,
            "after a start with {options:?}: {pages:?}"
        );
    }
}

/// The page can explain the problem, or check the browser and load again. Some of
/// these checks wait until somebody sees them.
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn the_error_page_of_a_login_site_is_shown() {
    let (listener, address) = app::listen().unwrap();
    let (login_listener, login_address) = app::listen().unwrap();
    let log_in = format!("<script>location = '{login_address}'</script>");
    app::serve(listener, move |path| match path {
        "/" => Some("<script>location = '/login/'</script>".to_owned()),
        "/login/" => Some(log_in.clone()),
        _ => None,
    });
    let (sender, reports) = mpsc::channel();
    thread::spawn(move || fail(&login_listener, &sender));
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&[])).unwrap();

    // The first reports can be from before the app has shown its window.
    let was_visible =
        (0..100).any(|_| reports.recv_timeout(TIMEOUT).unwrap() == "/page/login/visible");
    assert!(was_visible);
}

/// Answers each request with an error and a page, and sends its path.
fn fail(listener: &TcpListener, paths: &Sender<String>) {
    let respond = |mut stream: TcpStream, paths: &Sender<String>| -> io::Result<()> {
        // The test stops listening when it has its result.
        let _ = paths.send(app::read_path(&stream)?);
        let page = PAGE.replace("NAME", "login");
        write!(
            stream,
            "HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/html\r\n\
             Connection: close\r\n\r\n{page}"
        )
    };
    for stream in listener.incoming().flatten() {
        let paths = paths.clone();
        thread::spawn(move || respond(stream, &paths));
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
