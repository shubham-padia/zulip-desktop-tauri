//! Checks that the pages of two organizations can't see each other's logins.
//!
//! This depends on the system's web view, so it starts the real app. The app
//! stays hidden.

use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{self, Child, Command},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use zulip_desktop_core::{OrganizationId, SavedOrganizations, ServerInfo, ServerUrl};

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
    let _app = App::start(&ServerUrl::from_user_input(&address).unwrap()).unwrap();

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

/// A copy of the app that has its own data, with two accounts on one server.
struct App {
    process: Child,
    folders: Vec<PathBuf>,
}

impl App {
    fn start(url: &ServerUrl) -> io::Result<Self> {
        let profile = format!("isolation{}", process::id());
        let mut folders = folders(&format!("org.zulip.desktop.tauri.{profile}"));

        let mut saved = SavedOrganizations::default();
        for name in ["First account", "Second account"] {
            let organization_id = saved.organizations.add(ServerInfo {
                url: url.clone(),
                name: name.to_owned(),
                icon_url: None,
                zulip_version: None,
                zulip_feature_level: 450,
            });
            folders.extend(web_view_folder(organization_id));
        }
        fs::create_dir_all(&folders[0])?;
        fs::write(
            folders[0].join("organizations.json"),
            serde_json::to_vec(&saved)?,
        )?;

        let process = Command::new(env!("CARGO_BIN_EXE_zulip-desktop"))
            .arg(format!("--profile={profile}"))
            .arg("--hidden")
            .spawn()?;
        Ok(Self { process, folders })
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // The test has its result by now, so there is nothing to do about an
        // error.
        let _ = self.process.kill();
        let _ = self.process.wait();
        for folder in &self.folders {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// Where the app keeps its data. The settings are in the first.
fn folders(identifier: &str) -> Vec<PathBuf> {
    let parents: &[(&str, &str)] = if cfg!(target_os = "macos") {
        &[
            ("HOME", "Library/Application Support"),
            ("HOME", "Library/Logs"),
        ]
    } else if cfg!(windows) {
        &[("APPDATA", ""), ("LOCALAPPDATA", "")]
    } else {
        &[("HOME", ".config"), ("HOME", ".local/share")]
    };
    parents
        .iter()
        .filter_map(|(variable, folder)| {
            let parent = PathBuf::from(env::var_os(variable)?);
            Some(parent.join(folder).join(identifier))
        })
        .collect()
}

/// On macOS, the web view keeps the data of an organization's page in a folder
/// that is named after the program, not after the identifier.
fn web_view_folder(organization_id: OrganizationId) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = PathBuf::from(env::var_os("HOME")?);
    let stores = home.join("Library/WebKit/zulip-desktop/WebsiteDataStore");
    Some(stores.join(organization_id.to_string()))
}

/// Starts a server that gives each page a mark of its own.
fn serve() -> io::Result<(String, Receiver<Report>)> {
    let listener = TcpListener::bind("localhost:0")?;
    let address = format!("http://localhost:{}", listener.local_addr()?.port());
    let (sender, reports) = mpsc::channel();
    let page_count = Arc::new(AtomicU32::new(0));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let sender = sender.clone();
            let page_count = page_count.clone();
            // A web view can open a connection and not use it, so each has its
            // own thread. An error means that the web view closed it.
            thread::spawn(move || respond(&stream, &sender, &page_count));
        }
    });
    Ok((address, reports))
}

fn respond(
    mut stream: &TcpStream,
    reports: &Sender<Report>,
    page_count: &AtomicU32,
) -> io::Result<()> {
    let mut lines = BufReader::new(stream).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    // Read the headers too. Closing a connection with unread data resets it.
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    let path = request.split(' ').nth(1).unwrap_or_default();
    let (status, body) = match path.split('/').collect::<Vec<_>>()[..] {
        ["", ""] => {
            let mark = format!("page{}", page_count.fetch_add(1, Ordering::Relaxed));
            ("200 OK", PAGE.replace("MARK", &mark))
        }
        ["", "seen", mark, cookies, local_storage] => {
            // The test stops listening when it has its result.
            let _ = reports.send(Report {
                mark: mark.to_owned(),
                cookies: cookies.to_owned(),
                local_storage: local_storage.to_owned(),
            });
            ("200 OK", String::new())
        }
        _ => ("404 Not Found", String::new()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
}
