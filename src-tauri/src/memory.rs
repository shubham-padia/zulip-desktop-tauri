//! Chooses what Linux ends when the memory is full.
//!
//! It takes the process that frees the most memory, which can be the app itself.
//! Then the app closes without a message. A page that ends loads again, so the
//! pages go first, as in Chromium. `WebKitGTK` doesn't do this.

use std::{fs, iter, path::PathBuf, process};

/// The kernel cuts the name off.
const PAGE_PROCESS: &str = "WebKitWebProces";
/// What Chromium uses for a page. The highest is 1000, and a program starts with
/// 0.
const PAGE_SCORE: i32 = 300;

/// Marks the pages that are open now. A page has a new process after a crash.
pub(crate) fn end_pages_first() {
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    let pages = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|id| Status::read(*id).is_some_and(|status| status.name == PAGE_PROCESS))
        .filter(|id| is_from_app(*id));
    for id in pages {
        // A page can end at any time.
        if let Err(error) = fs::write(process_file(id, "oom_score_adj"), PAGE_SCORE.to_string()) {
            log::warn!("Could not mark a page to end first: {error}");
        }
    }
}

/// Other apps also have such processes. There are others between the app and its
/// pages, for the sandbox.
fn is_from_app(id: u32) -> bool {
    iter::successors(Some(id), |id| Status::read(*id)?.parent).any(|id| id == process::id())
}

#[derive(Debug, Eq, PartialEq)]
struct Status {
    name: String,
    parent: Option<u32>,
}

impl Status {
    fn read(id: u32) -> Option<Self> {
        Self::parse(&fs::read_to_string(process_file(id, "status")).ok()?)
    }

    fn parse(status: &str) -> Option<Self> {
        let field = |name| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
                .map(str::trim)
        };
        Some(Self {
            name: field("Name")?.to_owned(),
            // The first process has 0.
            parent: field("PPid")?.parse().ok().filter(|parent| *parent != 0),
        })
    }
}

fn process_file(id: u32, name: &str) -> PathBuf {
    ["/proc", &id.to_string(), name].iter().collect()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_status_has_a_name_and_a_parent() {
        assert_eq!(
            Status::parse("Name:\tWebKitWebProces\nUmask:\t0022\nPid:\t20\nPPid:\t7\n"),
            Some(Status {
                name: PAGE_PROCESS.to_owned(),
                parent: Some(7),
            })
        );
        assert_eq!(
            Status::parse("Name:\tsystemd\nPPid:\t0\n").unwrap().parent,
            None
        );
        assert_eq!(Status::parse(""), None);
    }

    #[test]
    fn only_processes_that_the_app_started_belong_to_it() {
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        let is_child_from_app = is_from_app(child.id());
        child.kill().unwrap();
        child.wait().unwrap();

        assert!(is_child_from_app);
        assert!(!is_from_app(1));
    }
}
