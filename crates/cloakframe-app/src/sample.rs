//! The main screen's sample photo with what and how applied to it as a run would (plan 6, main
//! screen 2). The face is marked by hand, so the preview needs no model and follows every change
//! at once; the sensitivity and the model, which decide what is found, do not show in it.

use cloakframe_core::geometry::Rect;
use cloakframe_core::mask::{Overlay, Region};
use cloakframe_engine::photo::mask;
use eframe::egui;
use image::{DynamicImage, ImageFormat, RgbImage};

use crate::run::RunOptions;
use crate::settings::Method;

/// NASA's portrait of Eileen Collins (public domain), made by `tools/sample/make.sh`.
const PHOTO: &[u8] = include_bytes!("../assets/sample/astronaut.webp");

/// Her face in the 256×256 sample.
fn face() -> Rect {
    Rect::new(85.0, 20.0, 55.0, 75.0).expect("a valid box")
}

pub struct Sample {
    photo: RgbImage,
    original: Option<egui::TextureHandle>,
    shown: Option<(RunOptions, u64, egui::TextureHandle)>,
}

impl Sample {
    pub fn new() -> Self {
        let photo = image::load_from_memory_with_format(PHOTO, ImageFormat::WebP)
            .expect("the bundled sample decodes")
            .into_rgb8();
        Self {
            photo,
            original: None,
            shown: None,
        }
    }

    /// The sample as a run with `options` would save it. Applies the masking style whenever
    /// either faces or license plates is chosen so style changes stay visible in plate-only runs.
    pub fn masked(&self, options: &RunOptions, overlay: Option<&Overlay>) -> RgbImage {
        let mut image = DynamicImage::ImageRgb8(self.photo.clone());
        if (options.faces || options.plates)
            && (options.method != Method::Image || overlay.is_some())
        {
            mask::apply(
                &mut image,
                &[Region::new(face())],
                &options.style(),
                overlay,
            )
            .expect("an 8-bit RGB photo masks");
        }
        image.into_rgb8()
    }

    pub fn original(&mut self, ctx: &egui::Context) -> egui::TextureId {
        self.original
            .get_or_insert_with(|| {
                let size = [self.photo.width() as usize, self.photo.height() as usize];
                let pixels = egui::ColorImage::from_rgb(size, self.photo.as_raw());
                ctx.load_texture("sample-original", pixels, egui::TextureOptions::LINEAR)
            })
            .id()
    }

    pub fn texture(
        &mut self,
        ctx: &egui::Context,
        options: &RunOptions,
        overlay_revision: u64,
        overlay: Option<&Overlay>,
    ) -> &egui::TextureHandle {
        let looks_the_same = |shown: &RunOptions, revision| {
            (shown.faces || shown.plates) == (options.faces || options.plates)
                && shown.method == options.method
                && shown.custom_image == options.custom_image
                && shown.shape == options.shape
                && shown.coverage == options.coverage
                && shown.mosaic_strength == options.mosaic_strength
                && shown.blur_strength == options.blur_strength
                && shown.fill_color == options.fill_color
                && revision == overlay_revision
        };
        if !self
            .shown
            .as_ref()
            .is_some_and(|(shown, revision, _)| looks_the_same(shown, *revision))
        {
            let image = self.masked(options, overlay);
            let size = [image.width() as usize, image.height() as usize];
            let pixels = egui::ColorImage::from_rgb(size, image.as_raw());
            let texture = ctx.load_texture("sample", pixels, egui::TextureOptions::LINEAR);
            self.shown = Some((options.clone(), overlay_revision, texture));
        }
        &self.shown.as_ref().expect("just made").2
    }
}

impl Default for Sample {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Coverage, Settings, Shape};

    fn options(faces: bool, method: Method, strength: u8) -> RunOptions {
        RunOptions {
            faces,
            plates: false,
            method,
            mosaic_strength: strength,
            ..RunOptions::of(&Settings::default())
        }
    }

    /// Only the face changes, and each method and strength changes it differently; with both
    /// faces and plates off nothing does, while plate-only still previews the chosen style.
    #[test]
    fn what_and_how_change_only_the_face() {
        let sample = Sample::new();
        let original = sample.masked(&options(false, Method::Fill, 8), None);
        assert_eq!(original, sample.photo);
        let plates_only = sample.masked(
            &RunOptions {
                faces: false,
                plates: true,
                method: Method::Fill,
                ..RunOptions::of(&Settings::default())
            },
            None,
        );
        assert_ne!(plates_only, sample.photo);
        let face = face();
        let inside = |x: u32, y: u32| {
            let (x, y) = (x as f32, y as f32);
            x >= face.x() - 20.0
                && x <= face.x() + face.width() + 20.0
                && y >= face.y() - 20.0
                && y <= face.y() + face.height() + 20.0
        };
        let mut seen = Vec::new();
        let overlay = Overlay::new(1, 1, vec![240, 30, 90, 255]).unwrap();
        assert_eq!(
            sample.masked(&options(true, Method::Image, 8), None),
            original
        );
        for (method, strength) in [
            (Method::Fill, 8),
            (Method::Mosaic, 4),
            (Method::Mosaic, 12),
            (Method::Blur, 8),
            (Method::Image, 8),
        ] {
            let overlay = (method == Method::Image).then_some(&overlay);
            let masked = sample.masked(&options(true, method, strength), overlay);
            let mut changed = 0;
            for (x, y, pixel) in masked.enumerate_pixels() {
                if pixel != original.get_pixel(x, y) {
                    assert!(inside(x, y), "{method:?} changed ({x}, {y})");
                    changed += 1;
                }
            }
            assert!(changed > 2000, "{method:?} changed only {changed} pixels");
            assert!(
                !seen.contains(&masked),
                "{method:?} {strength} looks like another"
            );
            seen.push(masked);
        }
    }

    /// An ellipse leaves the corners a rectangle masks and reaches past its sides (it contains
    /// the face's box), for every method.
    #[test]
    fn an_ellipse_masks_other_pixels_than_a_rectangle() {
        let sample = Sample::new();
        for method in [Method::Fill, Method::Mosaic, Method::Blur] {
            let masked = |shape| {
                sample.masked(
                    &RunOptions {
                        shape,
                        ..options(true, method, 8)
                    },
                    None,
                )
            };
            let (rectangle, ellipse) = (masked(Shape::Rectangle), masked(Shape::Ellipse));
            let original = &sample.photo;
            let only = |a: &RgbImage, b: &RgbImage| {
                a.enumerate_pixels().any(|(x, y, p)| {
                    p != original.get_pixel(x, y) && b.get_pixel(x, y) == original.get_pixel(x, y)
                })
            };
            assert!(only(&rectangle, &ellipse), "{method:?}");
            assert!(only(&ellipse, &rectangle), "{method:?}");
        }
    }

    /// A blur fades into the photo past the padded face, so it does not stand apart from it; a
    /// mosaic stops there.
    #[test]
    fn only_a_blur_has_a_soft_edge() {
        let sample = Sample::new();
        let face = face();
        let padding = Coverage::Standard.padding().ratio();
        let (pad_x, pad_y) = (face.width() * padding, face.height() * padding);
        let padded = |x: u32, y: u32| {
            let (x, y) = (x as f32, y as f32);
            x >= (face.x() - pad_x).floor() - 1.0
                && x <= (face.right() + pad_x).ceil()
                && y >= (face.y() - pad_y).floor() - 1.0
                && y <= (face.bottom() + pad_y).ceil()
        };
        let reaches_past = |method| {
            let masked = sample.masked(&options(true, method, 8), None);
            masked
                .enumerate_pixels()
                .any(|(x, y, p)| !padded(x, y) && p != sample.photo.get_pixel(x, y))
        };
        assert!(reaches_past(Method::Blur));
        assert!(!reaches_past(Method::Mosaic));
    }

    /// The preview shows each coverage: a wider one masks more around the face.
    #[test]
    fn a_wider_coverage_masks_more() {
        let sample = Sample::new();
        let changed = |coverage| {
            sample
                .masked(
                    &RunOptions {
                        coverage,
                        ..options(true, Method::Fill, 8)
                    },
                    None,
                )
                .pixels()
                .zip(sample.photo.pixels())
                .filter(|(a, b)| a != b)
                .count()
        };
        let [narrow, standard, wide] =
            [Coverage::Narrow, Coverage::Standard, Coverage::Wide].map(changed);
        assert!(
            narrow < standard && standard < wide,
            "{narrow} {standard} {wide}"
        );
    }

    #[test]
    fn fill_color_and_blur_strength_change_the_sample() {
        use crate::settings::FillColor;
        let sample = Sample::new();
        let black = sample.masked(
            &RunOptions {
                fill_color: FillColor::Black,
                ..options(true, Method::Fill, 8)
            },
            None,
        );
        let white = sample.masked(
            &RunOptions {
                fill_color: FillColor::White,
                ..options(true, Method::Fill, 8)
            },
            None,
        );
        assert_ne!(black, white);

        let soft_blur = sample.masked(
            &RunOptions {
                blur_strength: 1,
                ..options(true, Method::Blur, 8)
            },
            None,
        );
        let heavy_blur = sample.masked(
            &RunOptions {
                blur_strength: 9,
                ..options(true, Method::Blur, 8)
            },
            None,
        );
        assert_ne!(soft_blur, heavy_blur);
    }
}
