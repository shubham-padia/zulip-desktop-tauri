//! Checks that a file from the page that the user sees goes to the folder for
//! downloads, and that a hidden page can't save one.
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
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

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
const VISIBLE_FILE: &str = "/user_uploads/visible/report.html";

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
        let (listener, address) = app::listen()?;
        let settings = web_app::server_settings(&address);
        app::serve(listener, move |path| {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            match path {
                "/" => Some(PAGE.to_owned()),
                "/api/v1/server_settings" => Some(settings.clone()),
                HIDDEN_FILE | VISIBLE_FILE => Some(path.to_owned()),
                _ => {
                    let state = path.strip_prefix("/wanted/")?;
                    let file = next_file
                        .lock()
                        .ok()?
                        .take_if(|file: &mut &str| file.contains(state));
                    Some(file.unwrap_or_default().to_owned())
                }
            }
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

#[test]
#[ignore = "it opens the app, so it needs a display"]
fn only_the_page_on_the_screen_saves_files() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&server.address).unwrap()).unwrap();
    fs::write(
        data.folders[0].join("settings.json"),
        json!({"downloads_folder": folder.path()}).to_string(),
    )
    .unwrap();
    let _app = App::start(data.command(&["--unfocused"])).unwrap();
    server.wait_for("/wanted/visible").unwrap();

    server.download(HIDDEN_FILE).unwrap();
    server.download(VISIBLE_FILE).unwrap();

    let start = Instant::now();
    let mut files = BTreeMap::new();
    while files.is_empty() {
        assert!(start.elapsed() < TIMEOUT, "no file came");
        thread::sleep(Duration::from_millis(100));
        files = read_files(folder.path()).unwrap();
    }
    let expected = [("report.html".to_owned(), VISIBLE_FILE.to_owned())];
    assert_eq!(files, expected.into());
}
