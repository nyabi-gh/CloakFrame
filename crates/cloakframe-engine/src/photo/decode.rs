use std::fmt;
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};

use crate::cancel::CancelToken;
use crate::detect::Rgb8Image;
use crate::identity::SourceStamp;
use crate::photo::budget::{BudgetError, MemoryBudget, MemoryPermit, PixelLayout, estimated_bytes};
use crate::photo::format::{ImageFormat, has_several_frames, sniff};
use crate::run::{Classify, FailureKind};

pub const MAX_FILE_BYTES: u64 = 2 << 30;
pub const MAX_PIXELS: u64 = 512_000_000;
/// The largest color profile read from PNG `iCCP` or WebP `ICCP`. A JPEG carries at most
/// 255 APP2 chunks of 65,519 bytes, about 16 MiB; larger profiles do not occur in practice.
pub const MAX_ICC_BYTES: u64 = 16 << 20;

#[derive(Debug)]
pub enum ReadError {
    Io(io::Error),
    FileTooLarge { bytes: u64 },
    NotAnImage,
    SeveralFrames(ImageFormat),
    TooManyPixels { width: u32, height: u32 },
    Memory(BudgetError),
    Unsupported(&'static str),
    Decode(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read the file: {e}"),
            Self::FileTooLarge { bytes } => write!(
                f,
                "the file is {} MiB; images up to {} MiB are supported",
                bytes >> 20,
                MAX_FILE_BYTES >> 20
            ),
            Self::NotAnImage => f.write_str("the file is not a JPEG, PNG, BMP, TIFF or WebP image"),
            Self::SeveralFrames(format) => write!(
                f,
                "the {format} file holds several images (animation or pages), which is not supported"
            ),
            Self::TooManyPixels { width, height } => write!(
                f,
                "the image is {width}×{height}; images up to {} megapixels are supported",
                MAX_PIXELS / 1_000_000
            ),
            Self::Memory(e) => e.fmt(f),
            Self::Unsupported(what) => write!(f, "{what} is not supported"),
            Self::Decode(e) => write!(f, "the image could not be decoded: {e}"),
        }
    }
}

impl Classify for ReadError {
    fn kind(&self) -> FailureKind {
        match self {
            Self::Io(_) | Self::Decode(_) => FailureKind::Unreadable,
            Self::FileTooLarge { .. } | Self::TooManyPixels { .. } => FailureKind::TooLarge,
            Self::Memory(BudgetError::TooLarge { .. }) => FailureKind::TooLarge,
            Self::Memory(BudgetError::Cancelled) => FailureKind::Other,
            Self::NotAnImage | Self::SeveralFrames(_) | Self::Unsupported(_) => {
                FailureKind::Unsupported
            }
        }
    }
}

impl std::error::Error for ReadError {}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The source as it was read: every later step (decode, orientation, ICC, metadata) uses these
/// bytes, and the file itself is not opened again until the source is checked before publishing.
#[derive(Debug)]
pub struct Source {
    pub bytes: Vec<u8>,
    pub stamp: SourceStamp,
    pub format: ImageFormat,
}

pub fn read_source(path: &Path) -> Result<Source, ReadError> {
    read_stamped_source(path, source_stamp(path)?)
}

fn source_stamp(path: &Path) -> Result<SourceStamp, ReadError> {
    let stamp = SourceStamp::of(path)?;
    if stamp.size > MAX_FILE_BYTES {
        return Err(ReadError::FileTooLarge { bytes: stamp.size });
    }
    Ok(stamp)
}

fn read_stamped_source(path: &Path, stamp: SourceStamp) -> Result<Source, ReadError> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::with_capacity(stamp.size as usize);
    Read::by_ref(&mut file)
        .take(stamp.size)
        .read_to_end(&mut bytes)?;
    // Probe for growth without allocating beyond the reserved source size.
    match file.read_exact(&mut [0]) {
        Ok(()) if stamp.size == MAX_FILE_BYTES => {
            return Err(ReadError::FileTooLarge {
                bytes: MAX_FILE_BYTES + 1,
            });
        }
        Ok(()) => return Err(ReadError::Decode("source grew while being read".into())),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {}
        Err(e) => return Err(e.into()),
    }
    let format = sniff(&bytes).ok_or(ReadError::NotAnImage)?;
    Ok(Source {
        bytes,
        stamp,
        format,
    })
}

/// Decoded pixels in display orientation. U8/U16 samples and alpha are kept as stored; floating
/// point samples are refused.
#[derive(Debug)]
pub struct Decoded {
    pub image: DynamicImage,
    /// The EXIF orientation that was applied (1 when there was none).
    pub orientation: u8,
    /// Holds the memory this image may use until the item is done with it.
    pub permit: MemoryPermit,
}

/// A reader for the source bytes. `decoded` is the memory the caller lets the decoded image take.
pub(crate) fn reader(
    bytes: &[u8],
    format: ImageFormat,
    decoded: u64,
) -> ImageReader<Cursor<&[u8]>> {
    let format = match format {
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Png => image::ImageFormat::Png,
        ImageFormat::Bmp => image::ImageFormat::Bmp,
        ImageFormat::Tiff => image::ImageFormat::Tiff,
        ImageFormat::Webp => image::ImageFormat::WebP,
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    // The pixel limit and the memory budget below are the limits; image's default allocation
    // cap (512 MiB) would refuse supported images.
    let mut limits = Limits::no_limits();
    if format == image::ImageFormat::Png {
        // png inflates iCCP while reading the header, up to this many bytes in all; a small file
        // can otherwise expand to gigabytes outside the memory budget. Other chunks it holds are
        // at most the file's size.
        limits.max_alloc = Some((bytes.len() as u64).saturating_add(MAX_ICC_BYTES + decoded));
    }
    reader.limits(limits);
    reader
}

/// Width and height as stored, read from the header without decoding.
pub fn dimensions(source: &Source) -> Result<(u32, u32), ReadError> {
    header_dimensions(&source.bytes, source.format)
}

/// What [`start_dimensions`] reads: past the largest EXIF segment (64 KiB) with room for XMP.
const START_BYTES: u64 = 256 << 10;

/// Width and height from the start of the file alone, for estimating work before the file is
/// read. `None` where the header is not there, as in a TIFF that keeps it at the end.
pub fn start_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(START_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    header_dimensions(&bytes, sniff(&bytes)?).ok()
}

pub fn header_dimensions(bytes: &[u8], format: ImageFormat) -> Result<(u32, u32), ReadError> {
    if format == ImageFormat::Jpeg {
        let header = turbojpeg::read_header(bytes).map_err(|e| ReadError::Decode(e.to_string()))?;
        let side = |v: usize| u32::try_from(v).map_err(|_| ReadError::Decode("size".into()));
        return Ok((side(header.width)?, side(header.height)?));
    }
    if format == ImageFormat::Webp {
        check_webp(bytes, false)?;
    }
    reader(bytes, format, 0)
        .into_dimensions()
        .map_err(|e| ReadError::Decode(e.to_string()))
}

/// The decoded layout, read from the header.
fn pixel_layout(source: &Source) -> Result<PixelLayout, ReadError> {
    if source.format == ImageFormat::Jpeg {
        let header =
            turbojpeg::read_header(&source.bytes).map_err(|e| ReadError::Decode(e.to_string()))?;
        let channels = if header.colorspace == turbojpeg::Colorspace::Gray {
            1
        } else {
            3
        };
        return Ok(PixelLayout {
            bytes: channels,
            channels,
        });
    }
    if source.format == ImageFormat::Webp {
        check_webp(&source.bytes, false)?;
    }
    let color = reader(&source.bytes, source.format, 0)
        .into_decoder()
        .map_err(|e| ReadError::Decode(e.to_string()))?
        .color_type();
    Ok(PixelLayout {
        bytes: u64::from(color.bytes_per_pixel()),
        channels: u64::from(color.channel_count()),
    })
}

pub fn decode(
    source: &Source,
    budget: &MemoryBudget,
    cancel: &CancelToken,
) -> Result<Decoded, ReadError> {
    let estimate = decode_estimate(source)?;
    let permit = budget
        .acquire(estimate, cancel)
        .map_err(ReadError::Memory)?;
    decode_with_permit(source, estimate, permit)
}

/// Reads and decodes a source while reserving memory before either operation.
pub fn read_and_decode(
    path: &Path,
    budget: &MemoryBudget,
    extra_bytes: u64,
    cancel: &CancelToken,
) -> Result<(Source, Decoded), ReadError> {
    let stamp = source_stamp(path)?;
    let read_permit = budget
        .acquire_for_read(stamp.size, cancel)
        .map_err(ReadError::Memory)?;
    let source = read_stamped_source(path, stamp)?;
    if cancel.is_cancelled() {
        return Err(ReadError::Memory(BudgetError::Cancelled));
    }
    let estimate = decode_estimate(&source)?;
    let permit = read_permit
        .upgrade(estimate.saturating_add(extra_bytes), cancel)
        .map_err(ReadError::Memory)?;
    let decoded = decode_with_permit(&source, estimate, permit)?;
    Ok((source, decoded))
}

fn decode_estimate(source: &Source) -> Result<u64, ReadError> {
    if source.format == ImageFormat::Webp {
        check_webp(&source.bytes, true)?;
    }
    if has_several_frames(&source.bytes, source.format) {
        return Err(ReadError::SeveralFrames(source.format));
    }
    if source.format == ImageFormat::Tiff {
        check_tiff(&source.bytes)?;
    }
    let (width, height) = dimensions(source)?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(ReadError::TooManyPixels { width, height });
    }
    Ok(estimated_bytes(
        pixels,
        source.bytes.len() as u64,
        pixel_layout(source)?,
    ))
}

fn decode_with_permit(
    source: &Source,
    estimate: u64,
    permit: MemoryPermit,
) -> Result<Decoded, ReadError> {
    let mut image = if source.format == ImageFormat::Jpeg {
        decode_jpeg(&source.bytes)?
    } else {
        reader(&source.bytes, source.format, estimate)
            .decode()
            .map_err(|e| ReadError::Decode(e.to_string()))?
    };
    if matches!(
        image,
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_)
    ) {
        return Err(ReadError::Unsupported(
            "an image with floating-point samples",
        ));
    }
    let orientation = exif_orientation(&source.bytes);
    if let Some(o) = Orientation::from_exif(orientation) {
        image.apply_orientation(o);
    }
    Ok(Decoded {
        image,
        orientation,
        permit,
    })
}

// image-webp may allocate the declared ICCP length before reading the chunk.
fn check_webp(bytes: &[u8], full_file: bool) -> Result<(), ReadError> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(ReadError::Decode("invalid WebP header".into()));
    }
    let mut at = 12;
    while at < bytes.len() {
        let Some(header) = bytes[at..].first_chunk::<8>() else {
            if full_file {
                return Err(ReadError::Decode("truncated WebP chunk header".into()));
            }
            break;
        };
        let len = u64::from(u32::from_le_bytes(header[4..].try_into().unwrap()));
        let overflow = || ReadError::Decode("WebP chunk size overflow".into());
        let end = (at as u64)
            .checked_add(8)
            .and_then(|v| v.checked_add(len))
            .ok_or_else(overflow)?;
        if &header[..4] == b"ICCP" && (len > MAX_ICC_BYTES || end > bytes.len() as u64) {
            return Err(ReadError::Decode("invalid WebP color profile".into()));
        }
        if full_file && end > bytes.len() as u64 {
            return Err(ReadError::Decode("truncated WebP chunk".into()));
        }
        let next = end.checked_add(len & 1).ok_or_else(overflow)?;
        if next > bytes.len() as u64 {
            break;
        }
        at = next as usize;
    }
    Ok(())
}

/// Refuses the TIFF layouts image would decode to wrong pixels or with an unhelpful error.
fn check_tiff(bytes: &[u8]) -> Result<(), ReadError> {
    let Ok(mut tiff) = tiff::decoder::Decoder::new(Cursor::new(bytes)) else {
        return Ok(());
    };
    let mut tag = |t| {
        tiff.find_tag(t)
            .ok()
            .flatten()
            .and_then(|v| v.into_u16().ok())
    };
    // image refuses YCbCr JPEG strips and decodes those labeled RGB through zune-jpeg, which
    // gets non-interleaved and subsampled data wrong (docs/M2_ENCODE_SPIKE.md).
    if matches!(tag(tiff::tags::Tag::Compression), Some(6 | 7)) {
        return Err(ReadError::Unsupported("a JPEG-compressed TIFF"));
    }
    // image turns CMYK into RGB with a formula that ignores the profile; CMYK JPEG is refused
    // for the same reason (the color policy has no CMYK conversion).
    if tag(tiff::tags::Tag::PhotometricInterpretation) == Some(5) {
        return Err(ReadError::Unsupported("a CMYK TIFF"));
    }
    Ok(())
}

/// libjpeg-turbo rather than image's decoder, which silently decodes non-interleaved 4:2:0
/// files to wrong pixels (docs/M2_ENCODE_SPIKE.md) and differs from the OpenCV decode 1.12.1 used.
fn decode_jpeg(bytes: &[u8]) -> Result<DynamicImage, ReadError> {
    let failed = |e: turbojpeg::Error| ReadError::Decode(e.to_string());
    let header = turbojpeg::read_header(bytes).map_err(failed)?;
    let (format, gray) = match header.colorspace {
        turbojpeg::Colorspace::Gray => (turbojpeg::PixelFormat::GRAY, true),
        turbojpeg::Colorspace::CMYK | turbojpeg::Colorspace::YCCK => {
            return Err(ReadError::Unsupported("a CMYK JPEG"));
        }
        _ => (turbojpeg::PixelFormat::RGB, false),
    };
    let decoded = turbojpeg::decompress(bytes, format).map_err(failed)?;
    let (w, h) = (decoded.width as u32, decoded.height as u32);
    let image = if gray {
        image::GrayImage::from_raw(w, h, decoded.pixels).map(DynamicImage::ImageLuma8)
    } else {
        image::RgbImage::from_raw(w, h, decoded.pixels).map(DynamicImage::ImageRgb8)
    };
    image.ok_or_else(|| ReadError::Decode("unexpected buffer size".into()))
}

/// A picture of the photo at `path` in display orientation, its longer side at most `side`, as
/// RGBA rows. It goes through the same checks and memory budget as a run's decode.
pub fn thumbnail(
    path: &Path,
    side: u32,
    budget: &MemoryBudget,
    cancel: &CancelToken,
) -> Result<(u32, u32, Vec<u8>), ReadError> {
    let (_, decoded) = read_and_decode(path, budget, 0, cancel)?;
    let small = decoded.image.thumbnail(side, side).to_rgba8();
    Ok((small.width(), small.height(), small.into_raw()))
}

/// 1–8 from the EXIF block in any of the containers, 1 when there is none or it is invalid.
/// IFD0 is read even when another IFD of the block is broken, as exiftool does.
pub fn exif_orientation(bytes: &[u8]) -> u8 {
    exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(bytes))
        .or_else(|e| e.distill_partial_result(|_| ()))
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        })
        .and_then(|v| u8::try_from(v).ok())
        .filter(|v| (1..=8).contains(v))
        .unwrap_or(1)
}

/// The 8-bit RGB copy detectors read, as 1.12.1 made it: 16-bit samples round to 8 bits, gray is
/// repeated into the three channels and alpha is dropped (not composited).
pub fn detection_rgb8(image: &DynamicImage) -> Rgb8Image {
    let rgb = image.to_rgb8();
    Rgb8Image {
        width: rgb.width(),
        height: rgb.height(),
        data: rgb.into_raw(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photo::color::{EmbeddedIcc, embedded_icc};
    use crate::test_support::{TestDir, png_header};
    use image::{GenericImageView, ImageEncoder, Rgb, RgbImage};

    fn fixture(name: &str) -> std::path::PathBuf {
        crate::test_support::fixtures().join("decode").join(name)
    }

    fn budget() -> MemoryBudget {
        MemoryBudget::new(1 << 30)
    }

    fn solid(w: u32, h: u32) -> RgbImage {
        RgbImage::from_pixel(w, h, Rgb([10, 20, 30]))
    }

    fn encode(image: &RgbImage, format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn jpeg(image: &RgbImage) -> Vec<u8> {
        let mut c = turbojpeg::Compressor::new().unwrap();
        c.set_quality(92).unwrap();
        c.compress_to_vec(turbojpeg::Image {
            pixels: image.as_raw().as_slice(),
            width: image.width() as usize,
            pitch: image.width() as usize * 3,
            height: image.height() as usize,
            format: turbojpeg::PixelFormat::RGB,
        })
        .unwrap()
    }

    /// A JPEG with an APP1 EXIF block holding only IFD0 Orientation.
    fn jpeg_with_orientation(image: &RgbImage, orientation: u16) -> Vec<u8> {
        jpeg_with_ifd0(image, orientation, 0)
    }

    /// A JPEG whose APP1 EXIF block holds IFD0 Orientation and `next` as the offset of IFD1.
    fn jpeg_with_ifd0(image: &RgbImage, orientation: u16, next: u32) -> Vec<u8> {
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        tiff.extend(orientation.to_le_bytes());
        tiff.extend([0, 0]);
        tiff.extend(next.to_le_bytes());
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff);
        let plain = jpeg(image);
        let mut out = plain[..2].to_vec();
        out.extend([0xFF, 0xE1]);
        out.extend(((app1.len() + 2) as u16).to_be_bytes());
        out.extend(app1);
        out.extend(&plain[2..]);
        out
    }

    fn source(dir: &TestDir, name: &str, bytes: &[u8]) -> Result<Source, ReadError> {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        read_source(&path)
    }

    #[test]
    fn formats_are_decided_by_content_not_name() {
        let dir = TestDir::new();
        let pixels = solid(8, 8);
        let cases = [
            (jpeg(&pixels), ImageFormat::Jpeg),
            (encode(&pixels, image::ImageFormat::Png), ImageFormat::Png),
            (encode(&pixels, image::ImageFormat::Bmp), ImageFormat::Bmp),
            (encode(&pixels, image::ImageFormat::Tiff), ImageFormat::Tiff),
            (encode(&pixels, image::ImageFormat::WebP), ImageFormat::Webp),
        ];
        for (bytes, format) in cases {
            let s = source(&dir, "image.bin", &bytes).unwrap();
            assert_eq!(s.format, format);
            let decoded = decode(&s, &budget(), &CancelToken::new()).unwrap();
            assert_eq!(decoded.image.dimensions(), (8, 8), "{format}");
        }
        let ppm = b"P6\n1 1\n255\n\x01\x02\x03";
        assert!(matches!(
            source(&dir, "netpbm.jpg", ppm),
            Err(ReadError::NotAnImage)
        ));
        assert!(matches!(
            source(&dir, "short.jpg", b"\xFF\xD8"),
            Err(ReadError::NotAnImage)
        ));
        assert!(matches!(
            source(&dir, "riff.webp", b"RIFF\0\0\0\0WAVEfmt "),
            Err(ReadError::NotAnImage)
        ));
        assert!(matches!(
            read_source(&dir.path().join("missing.png")),
            Err(ReadError::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));
        let renamed = source(
            &dir,
            "renamed.jpg",
            &encode(&pixels, image::ImageFormat::Png),
        )
        .unwrap();
        assert_eq!(renamed.format, ImageFormat::Png);
    }

    // The case image's decoder (zune-jpeg 0.5.15) gets wrong without an error.
    #[test]
    fn non_interleaved_420_jpeg_decodes_like_libjpeg() {
        for name in ["noninterleaved-420", "interleaved-420"] {
            let s = read_source(&fixture(&format!("{name}.jpg"))).unwrap();
            let decoded = decode(&s, &budget(), &CancelToken::new()).unwrap();
            let expected = image::open(fixture(&format!("{name}.djpeg.png")))
                .unwrap()
                .to_rgb8();
            assert_eq!(decoded.image.to_rgb8(), expected, "{name}");
        }
    }

    #[test]
    fn reads_every_exif_orientation_and_applies_it() {
        let dir = TestDir::new();
        let base = RgbImage::from_fn(3, 2, |x, y| Rgb([(y * 10 + x) as u8 * 20, 0, 0]));
        for o in 1..=8u16 {
            let bytes = jpeg_with_orientation(&base, o);
            assert_eq!(exif_orientation(&bytes), o as u8);
            let s = source(&dir, &format!("o{o}.jpg"), &bytes).unwrap();
            let decoded = decode(&s, &budget(), &CancelToken::new()).unwrap();
            let expected = if o >= 5 { (2, 3) } else { (3, 2) };
            assert_eq!(decoded.image.dimensions(), expected, "orientation {o}");
            assert_eq!(decoded.orientation, o as u8);
        }
        assert_eq!(exif_orientation(&jpeg_with_orientation(&base, 9)), 1);
        assert_eq!(exif_orientation(&jpeg(&base)), 1);
    }

    /// exiftool still turns these: a broken IFD1 does not make IFD0 unreadable.
    #[test]
    fn a_broken_ifd_elsewhere_keeps_the_orientation() {
        let base = RgbImage::new(3, 2);
        assert_eq!(exif_orientation(&jpeg_with_ifd0(&base, 6, 0xFFF0)), 6);
    }

    /// The estimate before a run reads the file: stored width and height where the start of the
    /// file holds them, nothing where it does not.
    #[test]
    fn start_dimensions_read_only_the_start_of_the_file() {
        let dir = TestDir::new();
        let noise = RgbImage::from_fn(600, 400, |x, y| {
            Rgb([(x * 7 + y * 13) as u8, (x ^ y) as u8, 0])
        });
        let write = |name: &str, bytes: Vec<u8>| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let jpg = write("turned.jpg", jpeg_with_orientation(&noise, 6));
        assert_eq!(start_dimensions(&jpg), Some((600, 400)));
        let png = write("plain.png", encode(&noise, image::ImageFormat::Png));
        assert_eq!(start_dimensions(&png), Some((600, 400)));
        let tiff = encode(&noise, image::ImageFormat::Tiff);
        assert!(tiff.len() as u64 > START_BYTES);
        assert_eq!(start_dimensions(&write("ifd-at-end.tif", tiff)), None);
        assert_eq!(start_dimensions(&dir.path().join("missing.jpg")), None);
    }

    #[test]
    fn thumbnails_are_turned_and_fit_the_side() {
        let dir = TestDir::new();
        let base = RgbImage::from_fn(400, 200, |x, _| Rgb([(x / 2) as u8, 0, 0]));
        let path = dir.path().join("turned.jpg");
        std::fs::write(&path, jpeg_with_orientation(&base, 6)).unwrap();
        let (width, height, rgba) = thumbnail(&path, 100, &budget(), &CancelToken::new()).unwrap();
        assert_eq!((width, height), (50, 100));
        assert_eq!(rgba.len(), 50 * 100 * 4);
        assert!(matches!(
            thumbnail(
                &dir.path().join("missing.jpg"),
                100,
                &budget(),
                &CancelToken::new()
            ),
            Err(ReadError::Io(_))
        ));
    }

    #[test]
    fn orientation_transforms_move_pixels_as_exif_defines() {
        let base = image::GrayImage::from_fn(3, 2, |x, y| image::Luma([(y * 10 + x) as u8]));
        let oriented = |o: u8| {
            let mut i = DynamicImage::ImageLuma8(base.clone());
            i.apply_orientation(Orientation::from_exif(o).unwrap());
            i.to_luma8()
        };
        assert_eq!(oriented(1), base);
        let rotated = oriented(6);
        assert_eq!(rotated.dimensions(), (2, 3));
        assert_eq!(rotated.get_pixel(0, 0), base.get_pixel(0, 1));
        let mirrored = oriented(2);
        assert_eq!(mirrored.dimensions(), (3, 2));
        assert_eq!(mirrored.get_pixel(0, 0), base.get_pixel(2, 0));
    }

    #[test]
    fn a_large_jpeg_with_trailing_bytes_still_decodes() {
        let dir = TestDir::new();
        let mut bytes = jpeg(&solid(64, 64));
        bytes.resize(31 << 20, 0);
        let s = source(&dir, "large.jpg", &bytes).unwrap();
        let decoded = decode(&s, &budget(), &CancelToken::new()).unwrap();
        assert_eq!(decoded.image.dimensions(), (64, 64));
    }

    #[test]
    fn refuses_images_past_the_pixel_limit_or_the_memory_budget_before_decoding() {
        let dir = TestDir::new();
        let huge = source(&dir, "huge.png", &png_header(30_000, 20_000)).unwrap();
        assert_eq!(dimensions(&huge).unwrap(), (30_000, 20_000));
        let error = decode(&huge, &budget(), &CancelToken::new()).unwrap_err();
        assert!(matches!(
            error,
            ReadError::TooManyPixels {
                width: 30_000,
                height: 20_000
            }
        ));
        assert_eq!(error.kind(), FailureKind::TooLarge);
        let big = source(&dir, "big.png", &png_header(10_000, 10_000)).unwrap();
        assert!(matches!(
            decode(&big, &MemoryBudget::new(1 << 30), &CancelToken::new()),
            Err(ReadError::Memory(BudgetError::TooLarge { .. }))
        ));
    }

    #[test]
    fn a_webp_with_an_oversized_iccp_is_rejected_before_decoding() {
        let dir = TestDir::new();
        let bytes = b"RIFF\x1e\0\0\0WEBPVP8X\x0a\0\0\0\x20\0\0\0\0\0\0\0\0\0ICCP\xff\xff\xff\xff";
        let source = source(&dir, "invalid.webp", bytes).unwrap();
        for result in [
            header_dimensions(bytes, ImageFormat::Webp).unwrap_err(),
            decode(&source, &budget(), &CancelToken::new()).unwrap_err(),
        ] {
            assert!(matches!(result, ReadError::Decode(s) if s == "invalid WebP color profile"));
        }
        assert_eq!(embedded_icc(&source), EmbeddedIcc::Unreadable);
    }

    #[test]
    fn budgets_source_size_before_sniffing_and_reserves_extra_working_bytes() {
        let dir = TestDir::new();
        let path = dir.path().join("input.png");
        let cancel = CancelToken::new();
        std::fs::write(&path, [0; 2]).unwrap();
        assert!(matches!(
            read_and_decode(&path, &MemoryBudget::new(1), 0, &cancel),
            Err(ReadError::Memory(BudgetError::TooLarge {
                needed: 2,
                capacity: 1
            }))
        ));

        let bytes = encode(&solid(8, 8), image::ImageFormat::Png);
        std::fs::write(&path, &bytes).unwrap();
        let capacity = 64 * 22 + bytes.len() as u64;
        let budget = MemoryBudget::new(capacity);
        assert!(matches!(
            read_and_decode(&path, &budget, 1, &cancel),
            Err(ReadError::Memory(BudgetError::TooLarge { needed, capacity: limit }))
                if needed == capacity + 1 && limit == capacity
        ));
        let (_, decoded) = read_and_decode(&path, &budget, 0, &cancel).unwrap();
        assert_eq!(decoded.image.dimensions(), (8, 8));
    }

    #[test]
    fn refuses_files_with_several_frames() {
        let dir = TestDir::new();
        let pages = crate::photo::format::tests::tiff_pages(true, false, 2);
        let s = source(&dir, "pages.tiff", &pages).unwrap();
        assert!(matches!(
            decode(&s, &budget(), &CancelToken::new()),
            Err(ReadError::SeveralFrames(ImageFormat::Tiff))
        ));
    }

    #[test]
    fn keeps_sample_depth_and_alpha_and_makes_the_1121_detection_copy() {
        let dir = TestDir::new();
        let rgba16 = image::ImageBuffer::<image::Rgba<u16>, _>::from_fn(2, 1, |x, _| {
            image::Rgba([if x == 0 { 65535 } else { 128 }, 32896, 0, 1000])
        });
        let native: Vec<u8> = rgba16
            .as_raw()
            .iter()
            .flat_map(|s| s.to_ne_bytes())
            .collect();
        let mut png = Cursor::new(Vec::new());
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&native, 2, 1, image::ExtendedColorType::Rgba16)
            .unwrap();
        let s = source(&dir, "deep.png", png.get_ref()).unwrap();
        let decoded = decode(&s, &budget(), &CancelToken::new()).unwrap();
        assert!(matches!(decoded.image, DynamicImage::ImageRgba16(_)));
        let detect = detection_rgb8(&decoded.image);
        assert_eq!(detect.data, [255, 128, 0, 0, 128, 0]);

        let gray = image::GrayImage::from_pixel(1, 1, image::Luma([77]));
        assert_eq!(
            detection_rgb8(&DynamicImage::ImageLuma8(gray)).data,
            [77, 77, 77]
        );
    }

    /// A little-endian TIFF of one strip holding `strip` as is, with the given tags (type SHORT
    /// unless noted) besides size, strip location and samples.
    pub(crate) fn tiff_with_strip(
        (width, height): (u32, u32),
        samples: u16,
        compression: u16,
        photometric: u16,
        strip: &[u8],
    ) -> Vec<u8> {
        let mut tags: Vec<(u16, u16, u32, u32)> = vec![
            (256, 4, 1, width),
            (257, 4, 1, height),
            (258, 3, 1, 8),
            (259, 3, 1, u32::from(compression)),
            (262, 3, 1, u32::from(photometric)),
            (273, 4, 1, 0),
            (277, 3, 1, u32::from(samples)),
            (278, 4, 1, height),
            (279, 4, 1, strip.len() as u32),
        ];
        let ifd_len = 2 + tags.len() * 12 + 4;
        let bits_at = 8 + ifd_len;
        let strip_at = bits_at + 2 * usize::from(samples);
        for t in &mut tags {
            match t.0 {
                258 if samples > 1 => *t = (258, 3, u32::from(samples), bits_at as u32),
                273 => t.3 = strip_at as u32,
                _ => {}
            }
        }
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        out.extend((tags.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in tags {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(count.to_le_bytes());
            if kind == 3 && count == 1 {
                out.extend((value as u16).to_le_bytes());
                out.extend([0, 0]);
            } else {
                out.extend(value.to_le_bytes());
            }
        }
        out.extend([0; 4]);
        for _ in 0..samples {
            out.extend(8u16.to_le_bytes());
        }
        out.extend(strip);
        out
    }

    #[test]
    fn refuses_a_jpeg_compressed_tiff() {
        let dir = TestDir::new();
        let image = solid(96, 64);
        let raw = tiff_with_strip((96, 64), 3, 1, 2, image.as_raw());
        let s = source(&dir, "raw.tif", &raw).unwrap();
        assert_eq!(
            decode(&s, &budget(), &CancelToken::new())
                .unwrap()
                .image
                .to_rgb8(),
            image
        );
        // 6 is the old-style JPEG compression, 7 the current one; YCbCr is how such files are
        // written, and RGB is what a mislabeled one claims.
        for (compression, photometric) in [(7, 6), (7, 2), (6, 6)] {
            let tiff = tiff_with_strip((96, 64), 3, compression, photometric, &jpeg(&image));
            let s = source(&dir, "jpeg.tif", &tiff).unwrap();
            let error = decode(&s, &budget(), &CancelToken::new()).unwrap_err();
            assert!(
                matches!(error, ReadError::Unsupported("a JPEG-compressed TIFF")),
                "{compression} {photometric}: {error}"
            );
        }
    }

    /// The color policy has no CMYK conversion, so CMYK is refused in TIFF as in JPEG rather
    /// than turned into RGB by a formula that ignores the profile.
    #[test]
    fn refuses_a_cmyk_tiff() {
        let dir = TestDir::new();
        let cmyk = tiff_with_strip((8, 4), 4, 1, 5, &[60; 8 * 4 * 4]);
        let s = source(&dir, "cmyk.tif", &cmyk).unwrap();
        let error = decode(&s, &budget(), &CancelToken::new()).unwrap_err();
        assert!(
            matches!(error, ReadError::Unsupported("a CMYK TIFF")),
            "{error}"
        );
    }

    #[test]
    fn refuses_a_file_over_two_gigabytes_without_reading_it() {
        let dir = TestDir::new();
        let path = dir.path().join("sparse.jpg");
        let f = File::create(&path).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        let error = read_source(&path).unwrap_err();
        assert!(matches!(error, ReadError::FileTooLarge { .. }));
        assert_eq!(error.kind(), FailureKind::TooLarge);
    }
}
