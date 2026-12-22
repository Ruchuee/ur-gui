//! Glyphs that a font has as images, in one size or a few.

use skrifa::GlyphId;
use skrifa::bitmap::{BitmapData, BitmapGlyph, BitmapStrikes, Origin};
use skrifa::prelude::Size;

use super::color::{ColorImage, Pixel};

/// Images larger than this in either direction are not from a font that means well.
const MAX_SIDE: u32 = 4096;

/// How the image of a glyph can be used.
pub(super) enum Bitmap {
    Color(ColorImage),
    /// The alpha says how much is covered, and the rest does not matter.
    Coverage(ColorImage),
}

/// The image for a glyph, scaled to a size in pixels per em. `units` is the size of the em square
/// of the font.
pub(super) fn draw(
    strikes: &BitmapStrikes<'_>,
    id: GlyphId,
    size: f32,
    units: u16,
) -> Option<Bitmap> {
    let glyph = strikes.glyph_for_size(Size::new(size), id)?;
    let (width, height, pixels, is_color) = decode(&glyph)?;
    let scale = [size / glyph.ppem_x, size / glyph.ppem_y];
    if !scale.iter().all(|scale| scale.is_finite()) {
        return None;
    }
    let units = size / f32::from(units);
    let left = glyph.bearing_x * units + glyph.inner_bearing_x * scale[0];
    let mut top = -(glyph.bearing_y * units + glyph.inner_bearing_y * scale[1]);
    let extent = [width as f32 * scale[0], height as f32 * scale[1]];
    if glyph.placement_origin == Origin::BottomLeft {
        top -= extent[1];
    }

    // To whole pixels, so that images that already have the right size are not touched.
    let [new_width, new_height] = extent.map(|side| (side.round() as u32).clamp(1, MAX_SIDE));
    let rows = resample(&pixels, width as usize, new_width as usize);
    let columns = resample(
        &transpose(&rows, new_width as usize),
        height as usize,
        new_height as usize,
    );
    let image = ColorImage {
        left: left.round() as i32,
        top: top.round() as i32,
        width: new_width,
        height: new_height,
        pixels: transpose(&columns, new_height as usize),
    };
    Some(if is_color {
        Bitmap::Color(image)
    } else {
        Bitmap::Coverage(image)
    })
}

/// The size of an image, its pixels, and whether they have a color.
fn decode(glyph: &BitmapGlyph<'_>) -> Option<(u32, u32, Vec<Pixel>, bool)> {
    let to_float = |texel: [u8; 4]| texel.map(|channel| f32::from(channel) / 255.0);
    let (width, height) = (glyph.width, glyph.height);
    if width.max(height) > MAX_SIDE {
        return None;
    }
    let count = width as usize * height as usize;
    let (width, height, pixels, is_color) = match &glyph.data {
        BitmapData::Png(data) => {
            let mut decoder = png::Decoder::new(std::io::Cursor::new(*data));
            decoder.set_transformations(
                png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
            );
            let mut reader = decoder.read_info().ok()?;
            let (width, height) = reader.info().size();
            if width.max(height) > MAX_SIDE {
                return None;
            }
            let mut data = vec![0; reader.output_buffer_size()?];
            let info = reader.next_frame(&mut data).ok()?;
            let straight = |[r, g, b, a]: Pixel| [r * a, g * a, b * a, a];
            let pixels: Vec<Pixel> = match info.color_type {
                png::ColorType::Rgba => {
                    let texels = data.as_chunks::<4>().0;
                    texels.iter().map(|&t| straight(to_float(t))).collect()
                }
                png::ColorType::GrayscaleAlpha => {
                    let texels = data.as_chunks::<2>().0;
                    let gray = |&[v, a]: &[u8; 2]| straight(to_float([v, v, v, a]));
                    texels.iter().map(gray).collect()
                }
                _ => return None,
            };
            (width, height, pixels, true)
        }
        BitmapData::Bgra(data) => {
            // Premultiplied already.
            let texels = data.as_chunks::<4>().0.iter().take(count);
            let pixels = texels.map(|&[b, g, r, a]| to_float([r, g, b, a]));
            (width, height, pixels.collect(), true)
        }
        BitmapData::Mask(mask) => {
            let coverage = mask.decode(width, height).ok()?;
            let pixels = coverage.iter().map(|&value| to_float([value; 4]));
            (width, height, pixels.collect(), false)
        }
    };
    (count > 0 && pixels.len() == width as usize * height as usize)
        .then_some((width, height, pixels, is_color))
}

/// Changes the length of all rows. Smaller ones are averages, and larger ones interpolated.
fn resample(pixels: &[Pixel], from: usize, to: usize) -> Vec<Pixel> {
    if from == to {
        return pixels.to_vec();
    }
    let ratio = from as f32 / to as f32;
    // How much of which pixels of a row goes into each new one.
    let weights: Vec<(usize, Vec<f32>)> = (0..to)
        .map(|i| {
            if ratio > 1.0 {
                let (start, end) = (i as f32 * ratio, (i + 1) as f32 * ratio);
                let first = start as usize;
                let last = (end.ceil() as usize).clamp(first + 1, from);
                let covered =
                    |j: usize| (end.min((j + 1) as f32) - start.max(j as f32)).max(0.0) / ratio;
                (first, (first..last).map(covered).collect())
            } else {
                let center = ((i as f32 + 0.5) * ratio - 0.5).max(0.0);
                let first = (center as usize).min(from - 1);
                let t = center - first as f32;
                if first + 1 < from {
                    (first, vec![1.0 - t, t])
                } else {
                    (first, vec![1.0])
                }
            }
        })
        .collect();
    let mut result = Vec::with_capacity(pixels.len() / from * to);
    for row in pixels.chunks_exact(from) {
        result.extend(weights.iter().map(|(first, weights)| {
            let mut sum = [0.0; 4];
            for (pixel, weight) in row[*first..].iter().zip(weights) {
                for (sum, channel) in sum.iter_mut().zip(pixel) {
                    *sum += channel * weight;
                }
            }
            sum
        }));
    }
    result
}

/// Turns rows into columns.
fn transpose(pixels: &[Pixel], width: usize) -> Vec<Pixel> {
    let column = |x: usize| pixels.iter().skip(x).step_by(width).copied();
    (0..width).flat_map(column).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(values: &[f32]) -> Vec<Pixel> {
        values.iter().map(|&value| [value; 4]).collect()
    }

    fn values(pixels: &[Pixel]) -> Vec<f32> {
        pixels.iter().map(|pixel| pixel[0]).collect()
    }

    #[test]
    fn images_change_their_size() {
        let pixels = row(&[0.0, 1.0, 1.0, 0.0, 1.0, 0.0]);
        assert_eq!(values(&resample(&pixels, 6, 6)), values(&pixels));
        assert_eq!(values(&resample(&pixels, 6, 3)), [0.5, 0.5, 0.5]);
        assert_eq!(values(&resample(&pixels, 2, 1)), [0.5, 0.5, 0.5]);
        let average = values(&resample(&pixels, 6, 4));
        let expected = [1.0 / 3.0, 1.0, 1.0 / 3.0, 1.0 / 3.0];
        assert!(
            average
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-5)
        );
        let larger = values(&resample(&row(&[0.0, 1.0]), 2, 4));
        assert_eq!(larger, [0.0, 0.25, 0.75, 1.0]);
    }

    #[test]
    fn rows_become_columns() {
        let pixels = row(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let columns = transpose(&pixels, 3);
        assert_eq!(values(&columns), [1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);
        assert_eq!(values(&transpose(&columns, 2)), values(&pixels));
    }
}
