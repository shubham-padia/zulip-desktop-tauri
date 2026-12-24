//! The real app, with data of its own and a server that a test controls.

use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    panic,
    path::PathBuf,
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::UNIX_EPOCH,
};

use zulip_desktop_core::{OrganizationId, SavedOrganizations, ServerInfo, ServerUrl};

/// The data of a copy of the app, with two accounts on one server.
pub(crate) struct Data {
    pub(crate) profile: String,
    pub(crate) folders: Vec<PathBuf>,
}

impl Data {
    pub(crate) fn new(url: &ServerUrl) -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);

        // Windows soon uses the ID of a process again, and can leave a folder of
        // the last test behind. Two tests can start at the same time.
        let now = UNIX_EPOCH.elapsed().map_err(io::Error::other)?;
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let profile = format!("test{}n{number}", now.as_micros());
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

        Ok(Self { profile, folders })
    }

    /// The command that starts the app with this data.
    pub(crate) fn command(&self, options: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_zulip-desktop"));
        command
            .arg(format!("--profile={}", self.profile))
            .args(options);
        command
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        // The test has its result by now, so there is nothing to do about an
        // error.
        for folder in &self.folders {
            let _ = fs::remove_dir_all(folder).or_else(|_| fs::remove_file(folder));
        }
    }
}

pub(crate) struct App {
    pub(crate) process: Child,
}

impl App {
    pub(crate) fn start(mut command: Command) -> io::Result<Self> {
        let process = command.spawn()?;
        Ok(Self { process })
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // It may have ended already.
        let _ = self.process.kill();
        let _ = self.process.wait();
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

/// Takes an address for a server. Until `serve`, a request there waits.
pub(crate) fn listen() -> io::Result<(TcpListener, String)> {
    let listener = TcpListener::bind("localhost:0")?;
    let address = format!("http://localhost:{}", listener.local_addr()?.port());
    Ok((listener, address))
}

/// What a server sends.
pub(crate) struct Page {
    pub(crate) body: Vec<u8>,
    /// The length that the server gives. If it's more than the body has, the
    /// server hangs up too early.
    pub(crate) length: usize,
    /// How the server compressed the body.
    pub(crate) encoding: Option<&'static str>,
    /// Where the server sends the web view instead.
    pub(crate) redirect: Option<&'static str>,
    /// Whether a web view has to save this instead of showing it.
    pub(crate) is_attachment: bool,
}

impl From<String> for Page {
    fn from(text: String) -> Self {
        let body = text.into_bytes();
        let length = body.len();
        Self {
            body,
            length,
            encoding: None,
            redirect: None,
            is_attachment: false,
        }
    }
}

/// Starts a server. `answer` gets the path of each request, and returns a page.
pub(crate) fn serve<P: Into<Page>>(
    listener: TcpListener,
    answer: impl Fn(&str) -> Option<P> + Send + Sync + 'static,
) {
    let answer = Arc::new(answer);
    thread::spawn(move || {
        loop {
            let stream = accept(&listener);
            let answer = answer.clone();
            // A web view can open a connection and not use it, so each has its
            // own thread. An error means that the web view closed it.
            thread::spawn(move || respond(&stream, answer(&read_path(&stream)?)));
        }
    });
}

/// Waits for the next connection. On macOS, the standard library panics if a web
/// view closes one too early. That must not end the server.
pub(crate) fn accept(listener: &TcpListener) -> TcpStream {
    loop {
        if let Ok(Ok((stream, _))) = panic::catch_unwind(|| listener.accept()) {
            return stream;
        }
    }
}

/// Reads a request, and returns its path.
pub(crate) fn read_path(stream: &TcpStream) -> io::Result<String> {
    let mut lines = BufReader::new(stream).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    // Read the headers too. Closing a connection with unread data resets it.
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    Ok(request.split(' ').nth(1).unwrap_or_default().to_owned())
}

/// Answers a request with a page.
pub(crate) fn respond(mut stream: &TcpStream, page: Option<impl Into<Page>>) -> io::Result<()> {
    let (status, page) = match page {
        Some(page) => ("200 OK", page.into()),
        None => ("404 Not Found", String::new().into()),
    };
    let status = page.redirect.map_or(status, |_| "302 Found");
    let Page {
        body,
        length,
        encoding,
        redirect,
        is_attachment,
    } = page;
    let encoding = encoding.map_or_default(|encoding| format!("Content-Encoding: {encoding}\r\n"));
    let location = redirect.map_or_default(|path| format!("Location: {path}\r\n"));
    let disposition = if is_attachment {
        "Content-Disposition: attachment\r\n"
    } else {
        ""
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {length}\r\n\
         {encoding}{location}{disposition}Connection: close\r\n\r\n"
    )?;
    stream.write_all(&body)
}
