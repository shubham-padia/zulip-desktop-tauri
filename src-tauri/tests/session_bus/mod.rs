//! A session bus of a test's own, where the test takes the place of the desktop.
//! On the bus of the developer, the real desktop already has that place.

use std::{
    io::{self, BufRead, BufReader},
    process::{Child, Command, Stdio},
};

use zbus::{
    blocking::{Connection, connection},
    object_server::Interface,
};

pub(crate) struct SessionBus {
    process: Child,
    address: String,
}

impl SessionBus {
    pub(crate) fn start() -> io::Result<Self> {
        let mut process = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut address = String::new();
        if let Some(output) = process.stdout.take() {
            BufReader::new(output).read_line(&mut address)?;
        }
        Ok(Self {
            process,
            address: address.trim().to_owned(),
        })
    }

    /// Lets `desktop` answer the app at `path`, until the connection is dropped.
    /// Its name on the bus is that of its interface, as for most desktops.
    pub(crate) fn serve<I: Interface>(&self, path: &str, desktop: I) -> zbus::Result<Connection> {
        connection::Builder::address(self.address.as_str())?
            .name(I::name().as_str())?
            .serve_at(path, desktop)?
            .build()
    }

    /// Lets the app that `command` starts use this bus.
    pub(crate) fn connect(&self, command: &mut Command) {
        command.env("DBUS_SESSION_BUS_ADDRESS", &self.address);
    }
}

impl Drop for SessionBus {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
