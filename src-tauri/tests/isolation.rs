//! Checks that the pages of two organizations can't see each other's logins.
//!
//! This depends on the system's web view, so it starts the real app. The app
//! stays hidden.

mod app;

use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};

use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);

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
