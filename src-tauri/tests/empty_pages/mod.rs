//! A server for tests that only have to know when the pages open.

use std::{
    io,
    sync::mpsc::{self, Receiver},
};

use zulip_desktop_core::ServerUrl;

use crate::app;

/// Returns the address, and what gets a value each time that a page opens.
pub(crate) fn serve() -> io::Result<(ServerUrl, Receiver<()>)> {
    let (sender, opened) = mpsc::channel();
    let (listener, address) = app::listen()?;
    app::serve(listener, move |path| {
        (path == "/").then(|| {
            // The test stops listening when it has its result.
            let _ = sender.send(());
            String::new()
        })
    });
    let url = ServerUrl::from_user_input(&address).map_err(io::Error::other)?;
    Ok((url, opened))
}
