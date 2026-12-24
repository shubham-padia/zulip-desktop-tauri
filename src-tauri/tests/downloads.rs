//! Checks that a complete file from the page that the user sees goes to the
//! folder for downloads, and nothing else does.
//!
//! The web view and the app save a file together, so this starts the real app,
//! without taking the focus. The shell says which page the user sees, so it has to be
//! a part of the app. Run `pnpm build:ui`, and then this with
//! `--features tauri/custom-protocol`.

mod app;
mod web_app;

use std::{
    collections::BTreeMap,
    error::Error,
    fs, io,
    net::TcpListener,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data, Page};

const TIMEOUT: Duration = Duration::from_secs(60);
const PAGE: &str = r#"<!DOCTYPE html>
<body>
    <a download>Download</a>
</body>
<script>
    const link = document.querySelector("a");
    setInterval(async () => {
        const response = await fetch(`/wanted/${document.visibilityState}`);
        const file = await response.text();
        if (file !== "") {
            link.href = file;
            link.click();
        }
    }, 500);
</script>
"#;

/// Each file has its own address as its text. The page that downloads it is a part
/// of that.
const HIDDEN_FILE: &str = "/user_uploads/hidden/other.html";
const CUT_FILE: &str = "/user_uploads/visible/cut.html";
const LOGGED_OUT_FILE: &str = "/user_uploads/visible/private.html";
const VISIBLE_FILE: &str = "/user_uploads/visible/report.html";
const PROGRAM: &str = "/user_uploads/visible/setup.exe";
/// Zulip also has each file here, where no browser shows it as a page.
const PROGRAM_TO_SAVE: &str = "/user_uploads/download/visible/setup.exe";

struct Server {
    address: String,
    /// The file that a page downloads next.
    wanted_file: Arc<Mutex<Option<&'static str>>>,
    /// The paths that the pages asked for.
    requests: Receiver<String>,
}

impl Server {
    fn start() -> io::Result<Self> {
        let (sender, requests) = mpsc::channel();
        let wanted_file = Arc::new(Mutex::new(None));
        let next_file = wanted_file.clone();
        let (listener, address) = if cfg!(windows) {
            // Windows puts no mark on a file from "localhost".
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let address = format!("http://{}", listener.local_addr()?);
            (listener, address)
        } else {
            app::listen()?
        };
        let settings = web_app::server_settings(&address);
        app::serve(listener, move |path| {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            let text = match path {
                "/" => PAGE.to_owned(),
                "/api/v1/server_settings" => settings.clone(),
                "/login/" | HIDDEN_FILE | CUT_FILE | LOGGED_OUT_FILE | VISIBLE_FILE => {
                    path.to_owned()
                }
                PROGRAM | PROGRAM_TO_SAVE => "program".to_owned(),
                _ => {
                    let state = path.strip_prefix("/wanted/")?;
                    let file = next_file
                        .lock()
                        .ok()?
                        .take_if(|file: &mut &str| file.contains(state));
                    file.unwrap_or_default().to_owned()
                }
            };
            let mut page = Page::from(text);
            match path {
                CUT_FILE => page.length = 1000,
                LOGGED_OUT_FILE => page.redirect = Some("/login/"),
                VISIBLE_FILE => page = compress(&page.body)?,
                PROGRAM_TO_SAVE => page.is_attachment = true,
                _ => {}
            }
            Some(page)
        });
        Ok(Self {
            address,
            wanted_file,
            requests,
        })
    }

    fn wait_for(&self, path: &str) -> Result<(), RecvTimeoutError> {
        while self.requests.recv_timeout(TIMEOUT)? != path {}
        Ok(())
    }

    /// Lets the page in this address download the file.
    fn download(&self, file: &'static str) -> Result<(), Box<dyn Error>> {
        *self.wanted_file.lock().map_err(|error| error.to_string())? = Some(file);
        self.wait_for(file)?;
        Ok(())
    }
}

/// Compresses a file, which makes a small one longer. A web view gives the app
/// the file as it was, so that is shorter than the server said.
///
/// This is a block of RFC 1951 that isn't really compressed.
fn compress(file: &[u8]) -> Option<Page> {
    const LAST_STORED_BLOCK: u8 = 1;
    let length = u16::try_from(file.len()).ok()?;
    let body = [
        &[LAST_STORED_BLOCK][..],
        &length.to_le_bytes(),
        &(!length).to_le_bytes(),
        file,
    ]
    .concat();
    Some(Page {
        length: body.len(),
        body,
        encoding: Some("deflate"),
        redirect: None,
        is_attachment: false,
    })
}

/// Whether the system knows that a file is from the internet. It then checks a
/// program before it starts. Linux has no such mark.
fn is_marked_as_downloaded(file: &Path) -> io::Result<bool> {
    const INTERNET: &str = "ZoneId=3";
    if cfg!(target_os = "macos") {
        let output = Command::new("/usr/bin/xattr").arg(file).output()?;
        Ok(String::from_utf8_lossy(&output.stdout).contains("com.apple.quarantine"))
    } else if cfg!(windows) {
        let mut mark = file.as_os_str().to_owned();
        mark.push(":Zone.Identifier");
        Ok(fs::read_to_string(mark).is_ok_and(|text| text.contains(INTERNET)))
    } else {
        Ok(true)
    }
}

/// The names and the texts of the files in a folder. An empty one is there only
/// for a moment: the app checks if it can write, or keeps a name for a file.
fn read_files(folder: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        if !text.is_empty() {
            files.insert(entry.file_name().to_string_lossy().into_owned(), text);
        }
    }
    Ok(files)
}

/// Starts the app, and waits until it shows the page.
fn start_app(server: &Server, downloads_folder: &Path) -> Result<(App, Data), Box<dyn Error>> {
    let data = Data::new(&ServerUrl::from_user_input(&server.address)?)?;
    fs::write(
        data.folders[0].join("settings.json"),
        json!({"downloads_folder": downloads_folder}).to_string(),
    )?;
    let app = App::start(data.command(&["--unfocused"]))?;
    server.wait_for("/wanted/visible")?;
    Ok((app, data))
}

/// Waits for the only file that the user gets.
fn check_download(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    let start = Instant::now();
    let mut files = BTreeMap::new();
    while files.is_empty() {
        assert!(start.elapsed() < TIMEOUT, "no file came");
        thread::sleep(Duration::from_millis(100));
        files = read_files(folder)?;
    }
    assert_eq!(files, [(name.to_owned(), text.to_owned())].into());
    let file = folder.join(name);
    // Windows adds the mark after the text.
    while !is_marked_as_downloaded(&file)? {
        assert!(start.elapsed() < TIMEOUT, "the file has no mark");
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn only_complete_files_of_the_page_on_the_screen_are_saved() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().unwrap();
    let _app = start_app(&server, folder.path()).unwrap();

    server.download(HIDDEN_FILE).unwrap();
    // Without a click, WebView2 lets a page download only one file. It notices by
    // itself when one is cut off.
    if !cfg!(windows) {
        server.download(CUT_FILE).unwrap();
        server.download(LOGGED_OUT_FILE).unwrap();
        server.wait_for("/login/").unwrap();
    }
    server.download(VISIBLE_FILE).unwrap();

    check_download(folder.path(), "report.html", VISIBLE_FILE).unwrap();
}

/// On the first day with an organization, `WebView2` wants to ask the user about
/// a program. The other systems have no such question.
#[cfg(windows)]
#[test]
#[ignore = "it opens the app, so it needs a display"]
fn a_program_is_saved_on_the_first_day() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().unwrap();
    let _app = start_app(&server, folder.path()).unwrap();

    server.download(PROGRAM).unwrap();

    check_download(folder.path(), "setup.exe", "program").unwrap();
}
