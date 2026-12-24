//! Checks that the pages of two organizations can't see each other's logins, and
//! that these last.
//!
//! This depends on the system's web view, so it starts the real app. The app
//! stays hidden.

mod app;

use std::{
    collections::{BTreeSet, HashMap},
    io,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
/// How long the app runs after its last request, to save the logins.
const RUN_TIME: Duration = Duration::from_secs(3);

/// Stores a mark that is this page's own, and keeps telling the server which
/// marks it can see.
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    document.cookie = "MARK=1; max-age=3600";
    localStorage.setItem("MARK", "1");
    setInterval(() => {
        const cookies = document.cookie.split("; ").map((cookie) => cookie.split("=")[0]);
        fetch(`/seen/MARK/${cookies.sort().join("+")}/${Object.keys(localStorage).sort().join("+")}`);
    }, 100);
</script>
"#;

/// What one page can see.
#[derive(Debug)]
struct Report {
    mark: String,
    cookies: String,
    local_storage: String,
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn accounts_on_one_server_do_not_share_logins() {
    let (address, reports) = serve().unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();

    // Once both pages have stored their marks, look at what each sees next.
    let mut pages = HashMap::new();
    while pages.len() < 2 {
        let report = reports.recv_timeout(TIMEOUT).unwrap();
        pages.insert(report.mark.clone(), report);
    }
    let mut checked = HashMap::new();
    while checked.len() < 2 {
        let report = reports.recv_timeout(TIMEOUT).unwrap();
        checked.insert(report.mark.clone(), report);
    }

    for (mark, report) in checked {
        assert_eq!(report.cookies, mark, "{report:?}");
        assert_eq!(report.local_storage, mark, "{report:?}");
    }
}

/// Like a server, which logs in an account that isn't. It tells who is logged in.
const LOGIN_PAGE: &str = r#"<!DOCTYPE html>
<script>
    const [login] = document.cookie.split("=", 1);
    if (login === "") {
        document.cookie = "MARK=1; max-age=3600";
    } else {
        fetch(`/login/${login}`);
    }
</script>
"#;

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn accounts_are_still_logged_in_after_a_restart() {
    let (sender, requests) = mpsc::channel();
    let page_count = AtomicU32::new(0);
    let (listener, address) = app::listen().unwrap();
    app::serve(listener, move |path| {
        // The test stops listening when it has its result.
        let _ = sender.send(path.to_owned());
        (path == "/").then(|| {
            let number = page_count.fetch_add(1, Ordering::Relaxed);
            LOGIN_PAGE.replace("MARK", &format!("page{number}"))
        })
    });
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();

    // The web view saves a login only after a while, so the app starts until both
    // are there.
    let start = Instant::now();
    let mut logins = BTreeSet::new();
    while logins.len() < 2 {
        assert!(start.elapsed() < TIMEOUT, "{logins:?}");
        logins.clear();
        let _app = App::start(data.command(&["--hidden"])).unwrap();
        let mut opened_pages = 0;
        while let Ok(path) =
            requests.recv_timeout(if opened_pages < 2 { TIMEOUT } else { RUN_TIME })
        {
            opened_pages += usize::from(path == "/");
            logins.extend(path.strip_prefix("/login/").map(ToOwned::to_owned));
        }
    }
}

/// Starts a server that gives each page a mark of its own.
fn serve() -> io::Result<(String, Receiver<Report>)> {
    let (sender, reports) = mpsc::channel();
    let page_count = AtomicU32::new(0);
    let (listener, address) = app::listen()?;
    app::serve(listener, move |path| {
        match path.split('/').collect::<Vec<_>>()[..] {
            ["", ""] => {
                let mark = format!("page{}", page_count.fetch_add(1, Ordering::Relaxed));
                Some(PAGE.replace("MARK", &mark))
            }
            ["", "seen", mark, cookies, local_storage] => {
                // The test stops listening when it has its result.
                let _ = sender.send(Report {
                    mark: mark.to_owned(),
                    cookies: cookies.to_owned(),
                    local_storage: local_storage.to_owned(),
                });
                Some(String::new())
            }
            _ => None,
        }
    });
    Ok((address, reports))
}
