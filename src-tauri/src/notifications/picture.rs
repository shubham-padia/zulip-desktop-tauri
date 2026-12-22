use std::io::{self, BufWriter, Write};

use png::{BitDepth, ColorType, Encoder};
use tempfile::{Builder, TempPath};

const SIZE_IN_PIXELS: u32 = 96;
const LENGTH: usize = (SIZE_IN_PIXELS * SIZE_IN_PIXELS * 4) as usize;

/// A picture to show in a notification, in RGBA.
///
/// The app makes the file from this by itself. So a server can't send a file
/// that uses a mistake in the system's code for pictures.
#[derive(Debug)]
pub(crate) struct Picture(Vec<u8>);

impl Picture {
    /// Returns `None` if this isn't the size that `bridge/picture.ts` makes.
    pub(crate) fn from_pixels(pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == LENGTH).then_some(Self(pixels))
    }

    /// Writes a file that stays until the result is dropped.
    pub(super) fn save(&self) -> io::Result<TempPath> {
        // macOS finds out by the name what is in the file.
        let mut file = Builder::new().suffix(".png").tempfile()?;
        let mut writer = BufWriter::new(&mut file);
        let mut encoder = Encoder::new(&mut writer, SIZE_IN_PIXELS, SIZE_IN_PIXELS);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut encoder = encoder.write_header()?;
        encoder.write_image_data(&self.0)?;
        encoder.finish()?;
        writer.flush()?;
        drop(writer);
        Ok(file.into_temp_path())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::BufReader};

    use png::Decoder;

    use super::*;

    #[test]
    fn the_file_has_the_same_pixels() {
        let pixels: Vec<u8> = (0..=u8::MAX).cycle().take(LENGTH).collect();

        let path = Picture::from_pixels(pixels.clone())
            .unwrap()
            .save()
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
