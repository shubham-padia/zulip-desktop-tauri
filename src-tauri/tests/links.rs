//! Checks that a link opens in the browser, and that a hidden page can't open one.
//!
//! The page, the web view and the system all take part in this, so it starts the
//! real app. Its window takes the focus, because no link opens before that. A
//! script that stands in for the browser gets the links.
//!
//! The shell shows only one page, so it has to be a part of the app. Run
//! `pnpm build:ui`, and then this with `--features tauri/custom-protocol`. It
//! needs a window manager that gives the window the keyboard.

#![cfg(target_os = "linux")]

mod app;
mod web_app;

use std::{
    env,
    ffi::OsString,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use tempfile::TempDir;
use zulip_desktop_core::ServerUrl;

use crate::app::{App, Data};

const TIMEOUT: Duration = Duration::from_secs(60);
const PAGE: &str = r#"<!DOCTYPE html>
<script>
    const ask = async (question) => await (await fetch(question)).text();
    setInterval(async () => {
        const link = await ask(document.hasFocus() ? "/wanted/in-use" : "/wanted/hidden");
        if (link !== "") {
            window.open(link);
            ask("/opened");
        }
    }, 500);
</script>
"#;

/// The page that asks for this is not on the screen.
const HIDDEN_LINK: (&str, &str) = ("/wanted/hidden", "https://hidden.test/");
const LINK: (&str, &str) = ("/wanted/in-use", "https://zulip.test/a%20b?c=$(d)&e=f#g");
/// This could start a program without a question, so the browser has to ask.
const PROGRAM_LINK: (&str, &str) = ("/wanted/in-use", "zulip-test:a?b=c");

struct Server {
    address: String,
    /// The next link, and the question that it answers.
    wanted_link: Arc<Mutex<Option<(&'static str, &'static str)>>>,
    /// What the pages asked for.
    requests: Receiver<String>,
}

impl Server {
    fn start() -> io::Result<Self> {
        let (sender, requests) = mpsc::channel();
        let wanted_link = Arc::new(Mutex::new(None));
        let next_link = wanted_link.clone();
        let (listener, address) = app::listen()?;
        let settings = web_app::server_settings(&address);
        app::serve(listener, move |path| {
            // The test stops listening when it has its result.
            let _ = sender.send(path.to_owned());
            match path {
                "/" => Some(PAGE.to_owned()),
                "/api/v1/server_settings" => Some(settings.clone()),
                "/opened" => Some(String::new()),
                _ => {
                    let link = next_link
                        .lock()
                        .ok()?
                        .take_if(|(question, _): &mut (&str, &str)| *question == path);
                    Some(link.map_or_default(|(_, link)| link.to_owned()))
                }
            }
        });
        Ok(Self {
            address,
            wanted_link,
            requests,
        })
    }

    fn wait_for(&self, path: &str) -> Result<(), RecvTimeoutError> {
        while self.requests.recv_timeout(TIMEOUT)? != path {}
        Ok(())
    }
}

struct Browser {
    folder: TempDir,
}

impl Browser {
    fn new() -> io::Result<Self> {
        let folder = tempfile::tempdir()?;
        let program = folder.path().join("xdg-open");
        let opened = folder.path().join("opened");
        fs::write(
            &program,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{}'\n",
                opened.display()
            ),
        )?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
        Ok(Self { folder })
    }

    /// Where programs are, with this browser before the real one.
    fn path(&self) -> Result<OsString, env::JoinPathsError> {
        let real = env::var_os("PATH").unwrap_or_default();
        env::join_paths(
            [self.folder.path().to_owned()]
                .into_iter()
                .chain(env::split_paths(&real)),
        )
    }

    fn wait_for(&self, count: usize) -> io::Result<Vec<String>> {
        let start = Instant::now();
        loop {
            let opened = fs::read_to_string(self.folder.path().join("opened")).unwrap_or_default();
            let opened: Vec<_> = opened.lines().map(str::to_owned).collect();
            if opened.len() >= count {
                return Ok(opened);
            }
            if start.elapsed() > TIMEOUT {
                return Err(io::Error::other(format!("only {opened:?} opened")));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[test]
#[ignore = "it opens the app, and takes the focus"]
fn links_of_the_page_in_use_open_in_the_browser() {
    let server = Server::start().unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&server.address).unwrap()).unwrap();
    let browser = Browser::new().unwrap();
    let mut command = data.command(&[]);
    command.env("PATH", browser.path().unwrap());
    let _app = App::start(command).unwrap();
    server.wait_for("/wanted/in-use").unwrap();

    for link in [HIDDEN_LINK, LINK] {
        *server.wanted_link.lock().unwrap() = Some(link);
        server.wait_for("/opened").unwrap();
    }
    assert_eq!(browser.wait_for(1).unwrap(), [LINK.1]);

    *server.wanted_link.lock().unwrap() = Some(PROGRAM_LINK);
    let opened = browser.wait_for(2).unwrap();
    let page = Path::new(&opened[1]);
    assert!(
        fs::read_to_string(page).unwrap().contains(PROGRAM_LINK.1),
        "{opened:?}"
    );
}
