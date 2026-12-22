//! The size of the text and images in the page of each organization.

use std::{collections::HashMap, path::Path, sync::Mutex};

use serde::Deserialize;
use tauri::{AppHandle, Manager, Webview};
use zulip_desktop_core::{JsonFile, OrganizationId, State};

use crate::{
    app_state::{AppState, lock},
    pages,
};

/// Two steps make the page this much larger, as in Chrome.
const TWO_STEPS: f64 = 1.2;
/// The limits of Chromium, and the first levels that reach them.
const MINIMUM_SCALE: f64 = 0.25;
const MAXIMUM_SCALE: f64 = 5.0;
const MINIMUM_LEVEL: i32 = -16;
const MAXIMUM_LEVEL: i32 = 18;

#[derive(Clone, Copy)]
pub(crate) enum Zoom {
    In,
    Out,
    Reset,
}

impl Zoom {
    fn level_after(self, level: i32) -> i32 {
        let level = match self {
            Self::In => level + 1,
            Self::Out => level - 1,
            Self::Reset => 0,
        };
        level.clamp(MINIMUM_LEVEL, MAXIMUM_LEVEL)
    }
}

/// The level of each organization. One that isn't here has the level 0.
pub(crate) struct ZoomLevels {
    file: JsonFile,
    levels: Mutex<HashMap<OrganizationId, i32>>,
}

impl ZoomLevels {
    pub(crate) fn load(config: &Path) -> Self {
        let file = JsonFile::new(config.join("zoom.json"));
        let levels = match file.read() {
            Ok(json) => json.map(HashMap::deserialize).transpose(),
            Err(error) => {
                log::warn!("Could not read the zoom: {error}");
                Ok(None)
            }
        };
        let levels = levels.unwrap_or_else(|error| {
            log::warn!("The saved zoom is not valid: {error}");
            None
        });
        Self {
            file,
            levels: Mutex::new(levels.unwrap_or_default()),
        }
    }

    /// How large the page is, where 1 is its own size.
    fn scale(&self, organization_id: OrganizationId) -> f64 {
        let level = lock(&self.levels)
            .get(&organization_id)
            .copied()
            .unwrap_or_default();
        TWO_STEPS
            .powf(f64::from(level) / 2.0)
            .clamp(MINIMUM_SCALE, MAXIMUM_SCALE)
    }

    fn change(&self, organization_id: OrganizationId, zoom: Zoom) {
        let mut levels = lock(&self.levels);
        let level = levels.entry(organization_id).or_default();
        let new_level = zoom.level_after(*level);
        if new_level != *level {
            *level = new_level;
            self.save(&levels);
        }
    }

    pub(crate) fn forget(&self, organization_id: OrganizationId) {
        let mut levels = lock(&self.levels);
        if levels.remove(&organization_id).is_some() {
            self.save(&levels);
        }
    }

    fn save(&self, levels: &HashMap<OrganizationId, i32>) {
        if let Err(error) = self.file.write(levels) {
            log::warn!("Could not save the zoom: {error}");
        }
    }
}

/// Gives a page the zoom that the user chose for its organization.
pub(crate) fn apply(webview: &Webview, organization_id: OrganizationId) -> tauri::Result<()> {
    webview.set_zoom(webview.state::<ZoomLevels>().scale(organization_id))
}

/// Changes the zoom of the active organization.
pub(crate) fn change(app: &AppHandle, zoom: Zoom) -> tauri::Result<()> {
    let active = app.state::<AppState>().read(State::active_organization_id);
    let Some(organization_id) = active else {
        return Ok(());
    };
    let Some(webview) = app.get_webview(&pages::label(organization_id)) else {
        return Ok(());
    };
    app.state::<ZoomLevels>().change(organization_id, zoom);
    apply(&webview, organization_id)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    #[track_caller]
    fn assert_scale(levels: &ZoomLevels, organization_id: OrganizationId, expected: f64) {
        let scale = levels.scale(organization_id);
        assert!((scale - expected).abs() < 1e-9, "{scale}");
    }

    #[test]
    fn each_organization_keeps_its_own_zoom() {
        let folder = TempDir::new().unwrap();
        let levels = ZoomLevels::load(folder.path());
        let [first, second] = [OrganizationId::generate(), OrganizationId::generate()];

        levels.change(first, Zoom::In);
        levels.change(first, Zoom::In);
        levels.change(second, Zoom::Out);

        for levels in [&levels, &ZoomLevels::load(folder.path())] {
            assert_scale(levels, first, 1.2);
            assert_scale(levels, second, 1.0 / 1.2_f64.sqrt());
        }

        levels.change(first, Zoom::Reset);
        levels.forget(second);

        for levels in [&levels, &ZoomLevels::load(folder.path())] {
            assert_scale(levels, first, 1.0);
            assert_scale(levels, second, 1.0);
        }
    }

    #[test]
    fn the_zoom_has_limits() {
        let folder = TempDir::new().unwrap();
        let levels = ZoomLevels::load(folder.path());
        let organization_id = OrganizationId::generate();
        for (zoom, limit) in [(Zoom::In, MAXIMUM_SCALE), (Zoom::Out, MINIMUM_SCALE)] {
            for _ in 0..50 {
                levels.change(organization_id, zoom);
            }
            assert_scale(&levels, organization_id, limit);
        }
    }

    #[test]
    fn a_damaged_file_changes_no_zoom() {
        let folder = TempDir::new().unwrap();
        for content in ["{", "[]", r#"{"organization": 2}"#] {
            fs::write(folder.path().join("zoom.json"), content).unwrap();
            let levels = ZoomLevels::load(folder.path());
            let organization_id = OrganizationId::generate();
            assert_scale(&levels, organization_id, 1.0);

            levels.change(organization_id, Zoom::In);
            assert_scale(
                &ZoomLevels::load(folder.path()),
                organization_id,
                1.2_f64.sqrt(),
            );
        }
    }
}
