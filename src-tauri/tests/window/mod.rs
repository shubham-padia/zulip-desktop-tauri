//! The window of the app, as Windows sees it.

use winsafe::{EnumWindows, HWND, SysResult};

use crate::app::App;

pub(crate) fn find(app: &App) -> SysResult<Option<HWND>> {
    let mut found = None;
    EnumWindows(|window| {
        if window.GetWindowThreadProcessId().1 == app.process.id()
            && window.IsWindowVisible()
            && window
                .GetWindowText()
                .is_ok_and(|title| title.starts_with("Zulip"))
        {
            found = Some(window);
        }
        true
    })?;
    Ok(found)
}
