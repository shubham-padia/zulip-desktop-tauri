mod app;
use std::{fs, path::Path, sync::mpsc, thread, time::Duration};
use zulip_desktop_core::ServerUrl;
use crate::app::{App, Data};

fn logs(folder: &Path) -> String {
    let mut all = String::new();
    for f in fs::read_dir(folder).into_iter().flatten().flatten() {
        if f.path().is_dir() { if f.file_name() == "logs" { all += &logs(&f.path()); } }
        else if f.path().extension().is_some_and(|e| e == "log") { all += &fs::read_to_string(f.path()).unwrap_or_default(); }
    }
    all
}

fn run(site: impl Fn() -> Option<String>) {
    let (sender, requests) = mpsc::channel();
    let idp = app::serve(move |path| { let _ = sender.send(path.to_owned());
        Some("<script>fetch('/status/'+performance.getEntriesByType('navigation')[0]?.responseStatus)</script>".to_owned()) }).unwrap();
    let target = site().unwrap_or_else(|| idp.replace("localhost", "127.0.0.1").to_string() + "/idp");
    println!("TARGET {target}");
    let t2 = target.clone();
    let address = app::serve(move |path| (path == "/").then(|| format!("<script>location='{t2}'</script>"))).unwrap();
    let data = Data::new(&ServerUrl::from_user_input(&address).unwrap()).unwrap();
    let _app = App::start(data.command(&["--hidden"])).unwrap();
    thread::sleep(Duration::from_secs(25));
    println!("REQUESTS {:?}", requests.try_iter().collect::<Vec<_>>());
    println!("LOG {}", logs(&data.folders[1]));
}

#[test]
#[ignore = "probe"]
fn probe() {
    run(|| None);
    run(|| Some("https://expired.badssl.com/".to_owned()));
    run(|| Some("http://127.0.0.1:9/".to_owned()));
}
