use serde::{Deserialize, Serialize};

use crate::{Folders, JsonFile, JsonFileError};

/// Where the window is, to open it there the next time.
///
/// This and `ScreenArea` are in the pixels in which the system arranges the
/// screens. On Windows, those are physical, and on the other systems logical. In
/// other pixels, the areas of screens with different scales could overlap.
///
/// zulip-desktop saves the same, under other names and always in logical pixels.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WindowPlace {
    /// The position and size apply when the window is neither maximized nor in
    /// full screen. A window that was always one of them has no position.
    #[serde(flatten)]
    pub position: Option<Position>,
    pub width: u32,
    pub height: u32,
    #[serde(alias = "isMaximized")]
    pub is_maximized: bool,
    #[serde(alias = "isFullScreen")]
    pub is_full_screen: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// The part of the desktop that a screen shows.
#[derive(Clone, Copy, Debug)]
pub struct ScreenArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WindowPlace {
    #[must_use]
    pub fn file(folders: &Folders) -> JsonFile {
        JsonFile::new(folders.config.join("window.json"))
    }

    /// Reads the last place. Returns `None` if there is none.
    ///
    /// # Errors
    ///
    /// Returns an error if the file is damaged. The next change replaces it.
    pub fn load(folders: &Folders) -> Result<Option<Self>, JsonFileError> {
        Self::read(&Self::file(folders))
    }

    /// Reads the last place of zulip-desktop, in logical pixels.
    ///
    /// # Errors
    ///
    /// Returns an error if the file is damaged.
    pub fn load_from_electron(folders: &Folders) -> Result<Option<Self>, JsonFileError> {
        match &folders.electron_data {
            Some(folder) => Self::read(&JsonFile::new(folder.join("config/window-state.json"))),
            None => Ok(None),
        }
    }

    fn read(file: &JsonFile) -> Result<Option<Self>, JsonFileError> {
        file.read()?
            .map(serde_json::from_value)
            .transpose()
            .map_err(|source| JsonFileError::Invalid {
                path: file.path().to_owned(),
                source,
            })
    }

    /// The place to save when the window is at `now`.
    ///
    /// A window that is maximized or in full screen keeps the last normal place,
    /// to go back to it. Without one, it gets the default size.
    #[must_use]
    pub fn after(last: Option<Self>, now: Self, default_size: (u32, u32)) -> Self {
        if !now.is_maximized && !now.is_full_screen {
            return now;
        }
        let normal = last.unwrap_or(Self {
            position: None,
            width: default_size.0,
            height: default_size.1,
            is_maximized: false,
            ..now
        });
        Self {
            // In full screen, the system can say either.
            is_maximized: if now.is_full_screen {
                normal.is_maximized
            } else {
                now.is_maximized
            },
            is_full_screen: now.is_full_screen,
            ..normal
        }
    }

    /// Where the window can open with the screens of now.
    ///
    /// Without a position, the system chooses it. The screen that the window was
    /// on can be gone, and then the user could not move it. The first screen is
    /// the main one.
    #[must_use]
    pub fn on_screens(&self, screens: &[ScreenArea]) -> (Option<Position>, (u32, u32)) {
        let visible = self.position.and_then(|position| {
            let screen = screens
                .iter()
                .find(|screen| self.can_move_on(position, screen))?;
            Some((position, screen))
        });
        let (position, screen) = visible.unzip();
        let size = match screen.or(screens.first()) {
            Some(screen) => (self.width.min(screen.width), self.height.min(screen.height)),
            None => (self.width, self.height),
        };
        (position, size)
    }

    /// Whether the middle of the title bar is on this screen.
    fn can_move_on(&self, position: Position, screen: &ScreenArea) -> bool {
        const MIDDLE_OF_TITLE_BAR: i64 = 10;
        let x = i64::from(position.x) + i64::from(self.width / 2);
        let y = i64::from(position.y) + MIDDLE_OF_TITLE_BAR;
        let (left, top) = (i64::from(screen.x), i64::from(screen.y));
        (left..left + i64::from(screen.width)).contains(&x)
            && (top..top + i64::from(screen.height)).contains(&y)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    const PLACE: WindowPlace = WindowPlace {
        position: Some(Position { x: -200, y: 33 }),
        width: 1389,
        height: 931,
        is_maximized: true,
        is_full_screen: false,
    };

    fn folders(root: &TempDir) -> Folders {
        let electron_data = root.path().join("electron");
        fs::create_dir_all(electron_data.join("config")).unwrap();
        Folders {
            config: root.path().join("config"),
            electron_data: Some(electron_data),
            enterprise_config: root.path().join("enterprise.json"),
        }
    }

    #[test]
    fn the_place_from_zulip_desktop_can_be_read() {
        let root = TempDir::new().unwrap();
        let folders = folders(&root);
        assert_eq!(WindowPlace::load_from_electron(&folders).unwrap(), None);

        let place = json!({
            "width": 1389, "height": 931, "x": -200, "y": 33,
            "displayBounds": {"x": 0, "y": 0, "width": 1728, "height": 1117},
            "isMaximized": true, "isFullScreen": false,
        });
        let file = root.path().join("electron/config/window-state.json");
        fs::write(file, place.to_string()).unwrap();

        assert_eq!(
            WindowPlace::load_from_electron(&folders).unwrap(),
            Some(PLACE)
        );
    }

    #[test]
    fn a_window_that_was_always_maximized_has_no_position() {
        let root = TempDir::new().unwrap();
        let folders = folders(&root);
        let place = json!({
            "width": 1100, "height": 720,
            "displayBounds": {"x": 0, "y": 0, "width": 1728, "height": 1117},
            "isMaximized": true, "isFullScreen": false,
        });
        let file = root.path().join("electron/config/window-state.json");
        fs::write(file, place.to_string()).unwrap();

        let place = WindowPlace::load_from_electron(&folders).unwrap().unwrap();

        assert!(place.is_maximized);
        assert_eq!(place.on_screens(&[]), (None, (1100, 720)));
        // The app can also save that and read it again.
        WindowPlace::file(&folders).write(&place).unwrap();
        assert_eq!(WindowPlace::load(&folders).unwrap(), Some(place));
    }

    #[test]
    fn the_last_place_is_read_again() {
        let root = TempDir::new().unwrap();
        let folders = folders(&root);
        assert_eq!(WindowPlace::load(&folders).unwrap(), None);

        let file = WindowPlace::file(&folders);
        file.write(&PLACE).unwrap();
        assert_eq!(WindowPlace::load(&folders).unwrap(), Some(PLACE));

        for damage in ["{", "[]", r#"{"x": "left"}"#] {
            fs::write(file.path(), damage).unwrap();
            assert!(WindowPlace::load(&folders).is_err(), "{damage}");
        }
    }

    #[test]
    fn a_large_window_keeps_its_normal_place() {
        const DEFAULT_SIZE: (u32, u32) = (1100, 720);
        let normal = WindowPlace {
            is_maximized: false,
            ..PLACE
        };
        let after = |last, now| WindowPlace::after(last, now, DEFAULT_SIZE);
        let maximized = WindowPlace {
            position: Some(Position { x: 0, y: 0 }),
            width: 1728,
            height: 1084,
            is_maximized: true,
            is_full_screen: false,
        };

        assert_eq!(after(Some(maximized), normal), normal);
        assert_eq!(after(Some(normal), maximized), PLACE);
        // macOS can say that a window in full screen is maximized.
        let full_screen = WindowPlace {
            is_full_screen: true,
            ..maximized
        };
        assert_eq!(
            after(Some(normal), full_screen),
            WindowPlace {
                is_full_screen: true,
                ..normal
            }
        );

        let first = after(None, maximized);
        assert_eq!((first.width, first.height), DEFAULT_SIZE);
        assert_eq!(first.position, None);
        assert!(first.is_maximized);
        assert!(!after(None, full_screen).is_maximized);
    }

    #[test]
    fn a_window_only_opens_where_the_user_can_move_it() {
        let screen = ScreenArea {
            x: 0,
            y: 0,
            width: 1728,
            height: 1117,
        };
        let second = ScreenArea { x: 1728, ..screen };
        let opens_there = |x, y, screens: &[ScreenArea]| {
            let position = Some(Position { x, y });
            let (opened_at, size) = WindowPlace { position, ..PLACE }.on_screens(screens);
            assert_eq!(size, (PLACE.width, PLACE.height));
            opened_at == position
        };

        assert!(opens_there(-200, 33, &[screen]));
        assert!(!opens_there(2000, 33, &[screen]));
        assert!(opens_there(2000, 33, &[screen, second]));
        assert!(!opens_there(0, -500, &[screen]));
        assert!(!opens_there(0, 1200, &[screen]));
        assert!(!opens_there(0, 33, &[]));
    }

    #[test]
    fn a_window_is_not_larger_than_its_screen() {
        let small = ScreenArea {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
        };

        assert_eq!(PLACE.on_screens(&[small]), (PLACE.position, (1280, 720)));
        let gone = WindowPlace {
            position: Some(Position { x: 5000, y: 33 }),
            ..PLACE
        };
        assert_eq!(gone.on_screens(&[small]), (None, (1280, 720)));
    }
}
