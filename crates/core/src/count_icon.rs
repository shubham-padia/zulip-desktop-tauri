use ab_glyph::{Font, FontRef, Glyph, InvalidFont, PxScale, ScaleFont, point};

const FONT: &[u8] = include_bytes!("../fonts/zulip-count.ttf");
const LARGEST_COUNT: u32 = 99;
/// The largest text that fits in the circle, as a part of its diameter.
const TEXT_WIDTH: f32 = 0.8;
const TEXT_HEIGHT: f32 = 0.6;

/// Colors as red, green and blue.
#[derive(Clone, Copy, Debug)]
pub struct CountColors {
    pub background: [u8; 3],
    pub text: [u8; 3],
}

/// Draws a circle with a number in it, for systems that show an icon and not a
/// number.
///
/// Returns the red, green, blue and alpha of each pixel of a square.
///
/// # Errors
///
/// Returns an error if the font can't be read.
pub fn count_icon(count: u32, size: u16, colors: CountColors) -> Result<Vec<u8>, InvalidFont> {
    let mut pixels = circle(size, colors.background);
    let width = usize::from(size);
    let font = FontRef::try_from_slice(FONT)?;
    for glyph in place_text(&font, &label(count), f32::from(size)) {
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();
        outline.draw(|x, y, coverage| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the text is inside the square"
            )]
            let (x, y) = (
                bounds.min.x as usize + x as usize,
                bounds.min.y as usize + y as usize,
            );
            if let Some(pixel) = pixels.get_mut((y * width + x) * 4..)
                && x < width
            {
                for (channel, text) in pixel.iter_mut().zip(colors.text) {
                    *channel = blend(*channel, text, coverage);
                }
            }
        });
    }
    Ok(pixels)
}

fn label(count: u32) -> String {
    if count > LARGEST_COUNT {
        format!("{LARGEST_COUNT}+")
    } else {
        count.to_string()
    }
}

/// Puts the text in the middle, as large as fits.
fn place_text(font: &FontRef<'_>, text: &str, size: f32) -> Vec<Glyph> {
    // All digits have the same height.
    let height_of_digit = |scale: PxScale| {
        font.outline_glyph(font.glyph_id('0').with_scale(scale))
            .map_or(scale.y, |digit| digit.px_bounds().height())
    };
    let width_of_text = |scale: PxScale| -> f32 {
        let font = font.as_scaled(scale);
        text.chars()
            .map(|character| font.h_advance(font.glyph_id(character)))
            .sum()
    };

    // The measurements grow with the scale, so one large sample is enough.
    let sample = PxScale::from(1000.0);
    let factor = (TEXT_WIDTH / width_of_text(sample)).min(TEXT_HEIGHT / height_of_digit(sample));
    let scale = PxScale::from(sample.y * factor * size);

    let mut x = (size - width_of_text(scale)) / 2.0;
    let baseline = f32::midpoint(size, height_of_digit(sample) * factor * size);
    text.chars()
        .map(|character| {
            let glyph_id = font.glyph_id(character);
            let glyph = glyph_id.with_scale_and_position(scale, point(x, baseline));
            x += font.as_scaled(scale).h_advance(glyph_id);
            glyph
        })
        .collect()
}

fn circle(size: u16, [red, green, blue]: [u8; 3]) -> Vec<u8> {
    let radius = f32::from(size) / 2.0;
    let distance = |position: u16| f32::from(position) + 0.5 - radius;
    (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            // The edge gets a softer pixel.
            let coverage = radius + 0.5 - distance(x).hypot(distance(y));
            [
                red,
                green,
                blue,
                blend(0, u8::MAX, coverage.clamp(0.0, 1.0)),
            ]
        })
        .collect()
}

fn blend(below: u8, above: u8, coverage: f32) -> u8 {
    let mixed = f32::from(below) + (f32::from(above) - f32::from(below)) * coverage;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a mix of two bytes is a byte"
    )]
    let byte = mixed.round() as u8;
    byte
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: CountColors = CountColors {
        background: [200, 0, 0],
        text: [255, 255, 255],
    };

    fn icon(count: u32, size: u16) -> Vec<[u8; 4]> {
        count_icon(count, size, COLORS)
            .unwrap()
            .as_chunks()
            .0
            .to_vec()
    }

    #[test]
    fn a_large_count_is_shortened() {
        for (count, text) in [(1, "1"), (99, "99"), (100, "99+"), (u32::MAX, "99+")] {
            assert_eq!(label(count), text);
        }
    }

    #[test]
    fn the_circle_fills_the_square_but_not_its_corners() {
        let icon = icon(1, 32);

        assert_eq!(icon.len(), 32 * 32);
        assert_eq!(icon[0][3], 0);
        for edge in [16, 16 * 32, 16 * 32 + 31, 31 * 32 + 16] {
            assert!(icon[edge][3] > 250);
        }
    }

    #[test]
    fn the_text_is_in_the_middle_and_inside_the_circle() {
        for size in [16, 32, 100] {
            for count in [1, 8, 10, 88, 100] {
                let icon = icon(count, size);
                let width = usize::from(size);
                let text: Vec<(usize, usize)> = (0..icon.len())
                    .filter(|index| icon[*index][1] > 0 && icon[*index][3] > 0)
                    .map(|index| (index % width, index / width))
                    .collect();

                assert!(!text.is_empty(), "{count} at {size}");
                for position in [
                    |text: &(usize, usize)| text.0,
                    |text: &(usize, usize)| text.1,
                ] {
                    let first = text.iter().map(position).min().unwrap();
                    let last = text.iter().map(position).max().unwrap();
                    assert!(first > 0 && last < width - 1, "{count} at {size}");
                    let margins = first.abs_diff(width - 1 - last);
                    assert!(margins <= width / 8 + 1, "{count} at {size}: {margins}");
                }
            }
        }
    }

    #[test]
    fn each_count_looks_different() {
        assert_ne!(icon(6, 16), icon(8, 16));
        assert_eq!(icon(100, 16), icon(2000, 16));
    }

    #[test]
    fn the_edge_of_a_letter_is_between_the_two_colors() {
        for (below, above, coverage, mixed) in [
            (200, 255, 0.0, 200),
            (200, 255, 0.2, 211),
            (200, 100, 0.5, 150),
            (200, 255, 1.0, 255),
        ] {
            assert_eq!(blend(below, above, coverage), mixed);
        }
    }
}
