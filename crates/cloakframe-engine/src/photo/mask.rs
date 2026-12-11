//! Runs the core mask renderer on decoded pixels.

use std::fmt;
use std::path::Path;

use cloakframe_core::mask::{
    ImageMut, Layout, MaskError, MaskStyle, Overlay, Pixels, Region, render,
};
use image::imageops::{FilterType, resize};
use image::{DynamicImage, GenericImageView, Rgba, RgbaImage};

use crate::cancel::CancelToken;
use crate::photo::budget::MemoryBudget;
use crate::photo::color::{self, EmbeddedIcc};
use crate::photo::decode::{self, ReadError};
use crate::run::{Classify, FailureKind};

pub const MAX_OVERLAY_SIDE: u32 = 1024;

#[derive(Debug)]
pub enum OverlayError {
    Read(ReadError),
    Mask(MaskError),
}

impl fmt::Display for OverlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(e) => e.fmt(f),
            Self::Mask(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for OverlayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Mask(e) => Some(e),
        }
    }
}

impl Classify for OverlayError {
    fn kind(&self) -> FailureKind {
        match self {
            Self::Read(e) => e.kind(),
            Self::Mask(e) => e.kind(),
        }
    }
}

impl Classify for MaskError {
    fn kind(&self) -> FailureKind {
        FailureKind::Other
    }
}

/// Loads a still image as straight sRGB RGBA8 pixels for the custom image mask.
pub fn load_overlay(path: &Path) -> Result<Overlay, OverlayError> {
    let source = decode::read_source(path).map_err(OverlayError::Read)?;
    let decoded = decode::decode(
        &source,
        &MemoryBudget::for_this_computer(),
        &CancelToken::new(),
    )
    .map_err(OverlayError::Read)?;
    let icc = color::embedded_icc(&source);
    drop(source);
    let icc = match &icc {
        EmbeddedIcc::Profile(bytes) => Some(bytes.as_slice()),
        _ => None,
    };
    let mut rgba = color::to_srgb_rgba8(decoded.image, icc);
    if rgba.width().max(rgba.height()) > MAX_OVERLAY_SIDE {
        rgba = downscale_overlay(&rgba);
    }
    Overlay::new(rgba.width(), rgba.height(), rgba.into_raw()).map_err(OverlayError::Mask)
}

fn downscale_overlay(rgba: &RgbaImage) -> RgbaImage {
    // imageops filters vertically first. Put the longer axis there to keep the scratch image small.
    let view = Premultiplied {
        rgba,
        transpose: rgba.width() > rgba.height(),
    };
    let (short, long) = view.dimensions();
    let scaled_short =
        (u64::from(short) * u64::from(MAX_OVERLAY_SIDE) / u64::from(long)).max(1) as u32;
    let scaled = resize(&view, scaled_short, MAX_OVERLAY_SIDE, FilterType::Triangle);
    let (w, h) = view.orient(scaled.width(), scaled.height());
    let to_byte = |channel: f32| (channel * 255.0).round() as u8;
    RgbaImage::from_fn(w, h, |x, y| {
        let (x, y) = view.orient(x, y);
        let [r, g, b, a] = scaled.get_pixel(x, y).0;
        if a == 0.0 {
            Rgba([0; 4])
        } else {
            Rgba([to_byte(r / a), to_byte(g / a), to_byte(b / a), to_byte(a)])
        }
    })
}

struct Premultiplied<'a> {
    rgba: &'a RgbaImage,
    transpose: bool,
}

impl Premultiplied<'_> {
    fn orient(&self, x: u32, y: u32) -> (u32, u32) {
        if self.transpose { (y, x) } else { (x, y) }
    }
}

impl GenericImageView for Premultiplied<'_> {
    type Pixel = Rgba<f32>;

    fn dimensions(&self) -> (u32, u32) {
        self.orient(self.rgba.width(), self.rgba.height())
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let (x, y) = self.orient(x, y);
        let [r, g, b, a] = self.rgba.get_pixel(x, y).0.map(|v| f32::from(v) / 255.0);
        Rgba([r * a, g * a, b * a, a])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyError {
    /// Floating-point samples, which decoding already refuses.
    UnsupportedSamples,
    Mask(MaskError),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSamples => f.write_str("only 8- and 16-bit images can be masked"),
            Self::Mask(e) => e.fmt(f),
        }
    }
}

impl Classify for ApplyError {
    fn kind(&self) -> FailureKind {
        match self {
            Self::UnsupportedSamples => FailureKind::Other,
            Self::Mask(e) => e.kind(),
        }
    }
}

impl std::error::Error for ApplyError {}

/// Masks `regions` in place, keeping the image's sample type and channels.
pub fn apply(
    image: &mut DynamicImage,
    regions: &[Region],
    style: &MaskStyle,
    overlay: Option<&Overlay>,
) -> Result<(), ApplyError> {
    let (width, height) = (image.width(), image.height());
    let (layout, pixels) = match image {
        DynamicImage::ImageLuma8(i) => (Layout::Gray, Pixels::U8(i)),
        DynamicImage::ImageLumaA8(i) => (Layout::GrayAlpha, Pixels::U8(i)),
        DynamicImage::ImageRgb8(i) => (Layout::Rgb, Pixels::U8(i)),
        DynamicImage::ImageRgba8(i) => (Layout::Rgba, Pixels::U8(i)),
        DynamicImage::ImageLuma16(i) => (Layout::Gray, Pixels::U16(i)),
        DynamicImage::ImageLumaA16(i) => (Layout::GrayAlpha, Pixels::U16(i)),
        DynamicImage::ImageRgb16(i) => (Layout::Rgb, Pixels::U16(i)),
        DynamicImage::ImageRgba16(i) => (Layout::Rgba, Pixels::U16(i)),
        _ => return Err(ApplyError::UnsupportedSamples),
    };
    let mut view = ImageMut::new(width, height, layout, pixels).map_err(ApplyError::Mask)?;
    render(&mut view, regions, style, overlay).map_err(ApplyError::Mask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photo::color::Standard;
    use crate::test_support::TestDir;
    use image::ImageEncoder;

    #[test]
    fn load_overlay_sniffs_png_and_keeps_alpha() {
        let dir = TestDir::new();
        let path = dir.path().join("overlay.dat");
        let pixels = vec![10, 20, 30, 128, 40, 50, 60, 0];
        RgbaImage::from_raw(2, 1, pixels.clone())
            .unwrap()
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        let overlay = load_overlay(&path).unwrap();
        assert_eq!((overlay.width(), overlay.height()), (2, 1));
        assert_eq!(overlay.rgba(), pixels);

        assert!(matches!(
            load_overlay(&dir.write("not-an-image.png")),
            Err(OverlayError::Read(ReadError::NotAnImage))
        ));
    }

    #[test]
    fn load_overlay_downscales_without_dark_alpha_fringes() {
        let dir = TestDir::new();
        let path = dir.path().join("edges.png");
        RgbaImage::from_fn(MAX_OVERLAY_SIDE * 2, 16, |x, _| {
            if x % 2 == 0 {
                Rgba([255, 255, 255, 129])
            } else {
                Rgba([0; 4])
            }
        })
        .save(&path)
        .unwrap();

        let overlay = load_overlay(&path).unwrap();
        assert_eq!((overlay.width(), overlay.height()), (MAX_OVERLAY_SIDE, 8));
        for pixel in overlay.rgba().as_chunks::<4>().0 {
            assert_eq!(&pixel[..3], &[255, 255, 255]);
            assert!((1..129).contains(&pixel[3]));
        }
    }

    #[test]
    fn load_overlay_converts_display_p3_to_srgb_and_keeps_alpha() {
        let dir = TestDir::new();
        let path = dir.path().join("p3.png");
        let mut encoder =
            image::codecs::png::PngEncoder::new(std::fs::File::create(&path).unwrap());
        encoder
            .set_icc_profile(Standard::DisplayP3.profile_bytes().to_vec())
            .unwrap();
        encoder
            .write_image(&[180, 100, 60, 73], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();

        let overlay = load_overlay(&path).unwrap();
        for (&actual, expected) in overlay.rgba()[..3].iter().zip([193, 95, 49]) {
            assert!(actual.abs_diff(expected) <= 2, "{actual} vs {expected}");
        }
        assert_eq!(overlay.rgba()[3], 73);
    }
}
