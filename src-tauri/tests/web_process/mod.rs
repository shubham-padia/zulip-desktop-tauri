//! The processes in which the system's web view runs its pages.

use std::{
    collections::HashMap,
    error::Error,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Ends the process of a page that does something all the time, like a crash
/// does.
pub(crate) fn end_busy() -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    while start.elapsed() < TIMEOUT {
        let before = processor_times()?;
        let interval = Instant::now();
        thread::sleep(Duration::from_secs(2));
        let busy = processor_times()?.into_iter().find(|(process_id, time)| {
            let earlier = before.get(process_id).copied().unwrap_or_default();
            time - earlier > interval.elapsed().as_secs_f64() / 2.0
        });
        if let Some((process_id, _)) = busy {
            return end(process_id);
        }
    }
    Err("no page is busy".into())
}

/// How many seconds each process has worked.
#[cfg(target_os = "linux")]
fn processor_times() -> Result<HashMap<u32, f64>, Box<dyn Error>> {
    let output = Command::new("ps")
        .args(["-C", "WebKitWebProcess", "-o", "pid=,cputimes="])
        .output()?;
    read_times(&String::from_utf8(output.stdout)?)
}

/// How many seconds each process has worked.
#[cfg(windows)]
fn processor_times() -> Result<HashMap<u32, f64>, Box<dyn Error>> {
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            r#"Get-Process msedgewebview2 | ForEach-Object { "$($_.Id) $($_.CPU)" }"#,
        ])
        .output()?;
    read_times(&String::from_utf8(output.stdout)?)
}

fn read_times(text: &str) -> Result<HashMap<u32, f64>, Box<dyn Error>> {
    text.lines()
        .filter_map(|line| line.trim().split_once(char::is_whitespace))
        .map(|(process_id, time)| Ok((process_id.parse()?, time.trim().parse()?)))
        .collect()
}

fn end(process_id: u32) -> Result<(), Box<dyn Error>> {
    let process_id = process_id.to_string();
    let status = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/F", "/PID", &process_id])
            .status()?
    } else {
        Command::new("kill").args(["-KILL", &process_id]).status()?
    };
    if status.success() {
        Ok(())
    } else {
        Err(format!("could not end process {process_id}: {status}").into())
    }
}
