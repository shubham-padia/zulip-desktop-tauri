use std::{
    io::{self, BufWriter, Cursor, Write},
    path::Path,
    time::Duration,
};

use png::{BitDepth, ColorType, Decoder, DecodingError, Encoder, Transformations};
use serde::Deserialize;
use tauri::{AppHandle, Manager, Url};
use tempfile::{Builder, TempPath};
use ts_rs::TS;
use zulip_desktop_core::{Organization, ServerClient};

const SIZE_IN_PIXELS: u32 = 96;
const LENGTH: usize = (SIZE_IN_PIXELS * SIZE_IN_PIXELS * 4) as usize;
/// A notification is more useful without its picture than late.
const TIMEOUT: Duration = Duration::from_secs(2);
/// Zulip makes avatars of 100 pixels.
const LARGEST_SIDE: u32 = 512;

/// The picture of a notification, from the page of an organization.
#[derive(Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub(crate) enum PagePicture {
    /// In RGBA.
    Pixels(Vec<u8>),
    /// The page can show the picture at this address, but can't read it.
    Url(String),
}

/// Where to get the picture of a notification.
#[derive(Debug)]
pub(crate) enum PictureSource {
    Ready(Picture),
    Elsewhere(Url),
}

impl PictureSource {
    /// Returns `None` if there is no picture that the app may show.
    ///
    /// The app loads a picture only from another address than the organization's.
    /// The page can make the web view load any address too. But neither of them
    /// tells the page what is there.
    pub(crate) fn from_page(picture: PagePicture, organization: &Organization) -> Option<Self> {
        match picture {
            PagePicture::Pixels(pixels) => Picture::from_pixels(pixels).map(Self::Ready),
            PagePicture::Url(url) => Url::parse(&url)
                .ok()
                .filter(|url| {
                    url.scheme() == "https"
                        && url.username().is_empty()
                        && url.password().is_none()
                        && !organization.url.contains(url)
                })
                .map(Self::Elsewhere),
        }
    }

    pub(super) async fn load(self, app: &AppHandle) -> Option<Picture> {
        let url = match self {
            Self::Ready(picture) => return Some(picture),
            Self::Elsewhere(url) => url,
        };
        let file = match app
            .state::<ServerClient>()
            .fetch_picture(url, TIMEOUT)
            .await
        {
            Ok(file) => file,
            Err(error) => {
                log::warn!("Could not load the picture of a notification: {error}");
                return None;
            }
        };
        Picture::from_png(&file)
            .inspect_err(|error| {
                log::warn!("Could not read the picture of a notification: {error}");
            })
            .ok()
    }
}

/// A picture to show in a notification, in RGBA.
///
/// The app makes the file from this by itself. So a server can't send a file
/// that uses a mistake in the system's code for pictures.
#[derive(Debug)]
pub(crate) struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Picture {
    /// Returns `None` if this isn't the size that `bridge/picture.ts` makes.
    fn from_pixels(pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == LENGTH).then_some(Self {
            width: SIZE_IN_PIXELS,
            height: SIZE_IN_PIXELS,
            pixels,
        })
    }

    fn from_png(file: &[u8]) -> Result<Self, DecodingError> {
        let mut decoder = Decoder::new(Cursor::new(file));
        decoder
            .set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
        let mut reader = decoder.read_info()?;
        let (width, height) = reader.info().size();
        let length = reader
            .output_buffer_size()
            .filter(|_| width.max(height) <= LARGEST_SIDE)
            .ok_or(DecodingError::LimitsExceeded)?;
        let mut pixels = vec![0; length];
        let info = reader.next_frame(&mut pixels)?;
        pixels.truncate(info.buffer_size());
        if info.color_type == ColorType::GrayscaleAlpha {
            pixels = pixels
                .as_chunks()
                .0
                .iter()
                .flat_map(|&[gray, alpha]| [gray, gray, gray, alpha])
                .collect();
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Writes a file that stays until the result is dropped.
    pub(super) fn save(&self, folder: &Path) -> io::Result<TempPath> {
        // macOS finds out by the name what is in the file.
        let mut file = Builder::new().suffix(".png").tempfile_in(folder)?;
        let mut writer = BufWriter::new(&mut file);
        let mut encoder = Encoder::new(&mut writer, self.width, self.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut encoder = encoder.write_header()?;
        encoder.write_image_data(&self.pixels)?;
        encoder.finish()?;
        writer.flush()?;
        drop(writer);
        Ok(file.into_temp_path())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::BufReader};

    use zulip_desktop_core::{OrganizationList, ServerInfo};

    use super::*;

    fn png(color: ColorType, (width, height): (u32, u32), pixels: &[u8]) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = Encoder::new(&mut file, width, height);
        encoder.set_color(color);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        file
    }

    #[test]
    fn it_reads_every_kind_of_color() {
        for (color, pixels, expected) in [
            (ColorType::Rgba, vec![1, 2, 3, 4], [1, 2, 3, 4]),
            (ColorType::Rgb, vec![1, 2, 3], [1, 2, 3, 255]),
            (ColorType::Grayscale, vec![7], [7, 7, 7, 255]),
            (ColorType::GrayscaleAlpha, vec![7, 8], [7, 7, 7, 8]),
        ] {
            let picture = Picture::from_png(&png(color, (1, 1), &pixels)).unwrap();
            assert_eq!(picture.pixels, expected, "{color:?}");
        }
    }

    #[test]
    fn it_reads_no_large_or_damaged_file() {
        let largest = LARGEST_SIDE as usize;
        let row = |width: usize| {
            let size = (width.try_into().unwrap(), 1);
            Picture::from_png(&png(ColorType::Grayscale, size, &vec![0; width]))
        };
        assert!(row(largest).is_ok());
        assert!(row(largest + 1).is_err());

        let file = png(ColorType::Grayscale, (1, 1), &[7]);
        for damaged in [&file[..file.len() / 2], b"<html>", b""] {
            assert!(Picture::from_png(damaged).is_err());
        }
    }

    #[test]
    fn the_app_loads_only_secure_pictures_of_other_servers() {
        let mut organizations = OrganizationList::default();
        let url = "https://zulip.example.com".parse().unwrap();
        let organization_id = organizations.add(ServerInfo::not_yet_known(url));
        let organization = organizations.get(organization_id).unwrap();
        for (url, is_loaded) in [
            ("https://avatars.example.com/1.png", true),
            ("https://zulip.example.com/user_avatars/1.png", false),
            ("http://avatars.example.com/1.png", false),
            ("file:///etc/passwd", false),
            ("https://user@avatars.example.com/1.png", false),
            ("https://user:password@avatars.example.com/1.png", false),
            ("/user_avatars/1.png", false),
        ] {
            let picture = PagePicture::Url(url.to_owned());
            let source = PictureSource::from_page(picture, organization);
            assert_eq!(source.is_some(), is_loaded, "{url}");
        }
    }

    #[test]
    fn the_file_has_the_same_pixels() {
        let folder = tempfile::TempDir::new().unwrap();
        let pixels: Vec<u8> = (0..=u8::MAX).cycle().take(LENGTH).collect();

        let path = Picture::from_pixels(pixels.clone())
            .unwrap()
            .save(folder.path())
            .unwrap();

        let file = BufReader::new(File::open(&path).unwrap());
        let mut reader = Decoder::new(file).read_info().unwrap();
        let mut content = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut content).unwrap();
        assert_eq!(content, pixels);
    }

    #[test]
    fn a_page_cannot_send_another_size() {
        for length in [0, LENGTH - 1, LENGTH + 4] {
            assert!(Picture::from_pixels(vec![0; length]).is_none());
        }
    }
}
