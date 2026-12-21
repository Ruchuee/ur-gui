use std::path::{Path, PathBuf};

use crate::Image;

/// How different an image may be from its reference.
#[derive(Clone, Copy, Debug)]
pub struct Tolerance {
    /// The difference per channel that is not counted at all.
    pub channel: u8,
    /// How many pixels may differ by more than that. A real defect can be tiny, so this
    /// should only leave room for the odd pixel, whatever the size of the image.
    pub pixels: usize,
}

impl Tolerance {
    /// For images from the same renderer. Trigonometry is not exactly the same on every
    /// platform, which can move a vertex just enough to round a pixel differently, or in
    /// rare cases to include one more.
    pub const SAME_RENDERER: Self = Self {
        channel: 2,
        pixels: 4,
    };
}

/// Compares an image with the reference `<directory>/<name>.png`.
///
/// Run the tests with `UPDATE_GOLDEN=1` to write the references instead, and look at the
/// changes before committing them.
///
/// # Panics
///
/// If there is no reference or the image is too different. The image, and one that marks the
/// differences, are then left in `target/golden`.
#[track_caller]
pub fn assert_golden(directory: &Path, name: &str, actual: &Image, tolerance: Tolerance) {
    let path = directory.join(format!("{name}.png"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        // Not when it is merely close enough, or a small defect could stay in the reference.
        if Image::load_png(&path).ok().as_ref() != Some(actual) {
            actual
                .save_png(&path)
                .expect("could not write the reference image");
        }
        return;
    }

    let expected = match Image::load_png(&path) {
        Ok(expected) => expected,
        Err(error) => {
            let actual_path = output_directory().join(format!("{name}.actual.png"));
            save(actual, &actual_path);
            panic!(
                "no reference {}: {error}\nThe image is in {}. Run with UPDATE_GOLDEN=1 to \
                 accept it.",
                path.display(),
                actual_path.display()
            );
        }
    };
    if let Err(message) = check_same(name, &expected, actual, tolerance) {
        panic!("{message}\nRun with UPDATE_GOLDEN=1 to accept the change.");
    }
}

/// Compares two images. When they differ, `actual` and a picture of the differences are
/// written to `target/golden` under the given name, and the error says so.
pub fn check_same(
    name: &str,
    expected: &Image,
    actual: &Image,
    tolerance: Tolerance,
) -> Result<(), String> {
    compare(expected, actual, tolerance).map_err(|(message, difference)| {
        let output = output_directory();
        save(actual, &output.join(format!("{name}.actual.png")));
        if let Some(difference) = difference {
            save(&difference, &output.join(format!("{name}.difference.png")));
        }
        format!(
            "{name} does not match its reference: {message}. See {}",
            output.display()
        )
    })
}

fn output_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden")
}

fn save(image: &Image, path: &Path) {
    image.save_png(path).expect("could not write the image");
}

/// On failure returns the reason and an image of the differences, if there can be one.
fn compare(
    expected: &Image,
    actual: &Image,
    tolerance: Tolerance,
) -> Result<(), (String, Option<Image>)> {
    if (expected.width, expected.height) != (actual.width, actual.height) {
        let message = format!(
            "the size is {}x{} instead of {}x{}",
            actual.width, actual.height, expected.width, expected.height
        );
        return Err((message, None));
    }
    let mut difference = Image::new(actual.width, actual.height, [0, 0, 0, 255]);
    let (mut count, mut largest) = (0, 0);
    for ((a, b), out) in actual
        .pixels
        .iter()
        .zip(&expected.pixels)
        .zip(&mut difference.pixels)
    {
        let delta = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
        largest = largest.max(delta);
        if delta > tolerance.channel {
            count += 1;
            // Visible even where the difference is small.
            *out = [255, 255 - delta, 0, 255];
        }
    }
    if count > tolerance.pixels {
        let message = format!("{count} pixels differ, by up to {largest}");
        return Err((message, Some(difference)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_differences_are_tolerated() {
        let tolerance = Tolerance {
            channel: 2,
            pixels: 1,
        };
        let expected = Image::new(10, 10, [100, 100, 100, 255]);
        let mut actual = Image::new(10, 10, [102, 99, 100, 255]);
        assert!(compare(&expected, &actual, tolerance).is_ok());
        actual.set(0, 0, [0, 0, 0, 255]);
        assert!(compare(&expected, &actual, tolerance).is_ok());
        actual.set(1, 0, [0, 0, 0, 255]);
        assert!(compare(&expected, &actual, tolerance).is_err());
        assert!(compare(&expected, &Image::new(10, 9, [100; 4]), tolerance).is_err());
    }
}
