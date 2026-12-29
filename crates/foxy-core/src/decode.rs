use crate::meta::{read_metadata, ImageMetadata};
use crate::native::{decode_heif, decode_raw_sized};
use crate::pixels::Pixels;
use image::AnimationDecoder;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use thiserror::Error;

pub const DISPLAY_PROXY_SIDE: u32 = 4096;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("{0}")]
    Message(String),
}

#[derive(Clone, Debug)]
pub struct ImageDocument {
    pub path: String,
    pub pixels: Pixels,
    pub source_width: u32,
    pub source_height: u32,
    pub is_preview: bool,
    pub file_size: u64,
    pub metadata: ImageMetadata,
    pub display_proxy: Option<Pixels>,
    pub animation_frames: Vec<Pixels>,
    pub animation_delays_ms: Vec<u32>,
}

impl ImageDocument {
    pub fn is_animated(&self) -> bool {
        self.animation_frames.len() > 1
    }
}

pub fn supported_extensions() -> &'static [&'static str] {
    &[
        "jpg", "jpeg", "jpe", "jfif", "png", "webp", "tif", "tiff", "bmp", "gif", "ico", "heic",
        "heif", "avif", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "srw", "pef", "raw",
        "cbz", "zip", "pdf",
    ]
}

pub fn is_image_ext(ext: &str) -> bool {
    supported_extensions()
        .iter()
        .any(|e| e.eq_ignore_ascii_case(ext) && *e != "cbz" && *e != "zip")
}

pub fn is_raw_ext(ext: &str) -> bool {
    matches!(ext, "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" | "srw" | "pef" | "raw")
}

pub fn decode_path(path: &Path, max_side: Option<u32>) -> Result<ImageDocument, DecodeError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let metadata = read_metadata(path);

    let mut full_size = None;
    let mut pixels = match ext.as_str() {
        "heic" | "heif" => decode_heif(path).map_err(DecodeError::Message)?,
        "avif" => decode_heif(path)
            .or_else(|_| decode_with_image(path))
            .map_err(DecodeError::Message)?,
        e if is_raw_ext(e) => {
            let (pixels, full) = decode_raw_sized(path, max_side).map_err(DecodeError::Message)?;
            full_size = Some(full);
            pixels
        }
        "gif" => {
            if let Some(doc) = decode_gif(path, file_size, metadata.clone())? {
                return Ok(doc);
            }
            decode_with_image(path).map_err(DecodeError::Message)?
        }
        "png" | "webp" if max_side.is_none() && let Some(doc) = decode_animated(path, &ext, file_size, &metadata) => return Ok(doc),
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "tif" | "tiff" => crate::vips::decode_vips(path, None)
            .or_else(|_| decode_with_image(path))
            .map_err(DecodeError::Message)?,
        _ => decode_with_image(path).map_err(DecodeError::Message)?,
    };

    // LibRaw and libheif turn their pictures upright themselves.
    if metadata.orientation != 1 && full_size.is_none() && !matches!(ext.as_str(), "heic" | "heif" | "avif") {
        pixels = pixels.apply_orientation(metadata.orientation);
    }

    let (source_width, source_height) = full_size.unwrap_or((pixels.width, pixels.height));
    let mut is_preview = (source_width, source_height) != (pixels.width, pixels.height);
    if let Some(max) = max_side {
        if pixels.width.max(pixels.height) > max {
            pixels = pixels.resized_max(max);
            is_preview = true;
        }
    }

    let display_proxy = if pixels.width.max(pixels.height) > DISPLAY_PROXY_SIDE {
        Some(pixels.resized_max(DISPLAY_PROXY_SIDE))
    } else {
        None
    };

    Ok(ImageDocument {
        path: path.to_string_lossy().into_owned(),
        pixels,
        source_width,
        source_height,
        is_preview,
        file_size,
        metadata,
        display_proxy,
        animation_frames: Vec::new(),
        animation_delays_ms: Vec::new(),
    })
}

fn decode_with_image(path: &Path) -> Result<Pixels, String> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).map_err(|e| e.to_string())?.into_decoder().map_err(|e| e.to_string())?;
    let icc = decoder.icc_profile().ok().flatten();
    let img = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    let mut pixels = Pixels::from_rgba_image(img.into_rgba8());
    if let Some(icc) = icc {
        crate::color::icc_to_srgb(&mut pixels, &icc);
    }
    Ok(pixels)
}

fn decode_gif(
    path: &Path,
    file_size: u64,
    metadata: ImageMetadata,
) -> Result<Option<ImageDocument>, DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Message(e.to_string()))?;
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file))
        .map_err(|e| DecodeError::Message(e.to_string()))?;
    let frames = decoder
        .into_frames()
        .collect_frames()
        .map_err(|e| DecodeError::Message(e.to_string()))?;
    Ok(animated_doc(path, file_size, metadata, frames))
}

/// Animated PNG and WebP; anything else, or a broken animation, falls back to the still decoders.
fn decode_animated(path: &Path, ext: &str, file_size: u64, metadata: &ImageMetadata) -> Option<ImageDocument> {
    use image::codecs::{png::PngDecoder, webp::WebPDecoder};
    let reader = BufReader::new(File::open(path).ok()?);
    let frames = if ext == "png" {
        let decoder = PngDecoder::new(reader).ok()?;
        if !decoder.is_apng().ok()? {
            return None;
        }
        decoder.apng().ok()?.into_frames().collect_frames().ok()?
    } else {
        let decoder = WebPDecoder::new(reader).ok()?;
        if !decoder.has_animation() {
            return None;
        }
        decoder.into_frames().collect_frames().ok()?
    };
    animated_doc(path, file_size, metadata.clone(), frames)
}

fn animated_doc(path: &Path, file_size: u64, metadata: ImageMetadata, frames: Vec<image::Frame>) -> Option<ImageDocument> {
    if frames.len() <= 1 {
        return None;
    }
    let mut animation_frames = Vec::with_capacity(frames.len());
    let mut animation_delays_ms = Vec::with_capacity(frames.len());
    for frame in frames {
        let delay = frame.delay();
        let (numer, denom) = delay.numer_denom_ms();
        let ms = if denom == 0 { 100 } else { (numer / denom).max(20) };
        animation_delays_ms.push(ms);
        animation_frames.push(Pixels::from_rgba_image(frame.into_buffer()));
    }
    let pixels = animation_frames[0].clone();
    Some(ImageDocument {
        path: path.to_string_lossy().into_owned(),
        source_width: pixels.width,
        source_height: pixels.height,
        pixels,
        is_preview: false,
        file_size,
        metadata,
        display_proxy: None,
        animation_frames,
        animation_delays_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    #[test]
    fn opens_common_formats() {
        for name in [
            "format_sample.jpg",
            "format_sample.png",
            "format_sample.webp",
            "format_sample.bmp",
            "format_sample.gif",
            "format_sample.ico",
            "format_sample.tif",
        ] {
            let doc = decode_path(&fixture(name), None).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(doc.pixels.width > 0 && doc.pixels.height > 0, "{name}");
        }
    }

    #[test]
    fn opens_heic_when_libheif_is_present() {
        let path = fixture("format_sample.heic");
        if crate::native::load_lib(&["heif.dll", "libheif.dll"]).is_none() {
            return;
        }
        let doc = decode_path(&path, None).unwrap_or_else(|e| panic!("heic: {e}"));
        assert!(doc.pixels.width > 0 && doc.pixels.height > 0);
    }

    #[test]
    fn honours_exif_orientation() {
        let upright = decode_path(&fixture("exif_orient_1.jpg"), None).unwrap();
        let rotated = decode_path(&fixture("exif_orient_6.jpg"), None).unwrap();
        assert_eq!(upright.pixels.width, rotated.pixels.width);
        assert_eq!(upright.pixels.height, rotated.pixels.height);
    }

    #[test]
    fn opens_avif_or_reports_decoder() {
        if crate::native::load_lib(&["heif.dll", "libheif.dll"]).is_none() {
            return;
        }
        let doc = decode_path(&fixture("format_sample.avif"), None).unwrap_or_else(|e| panic!("avif: {e}"));
        assert!(doc.pixels.width > 0 && doc.pixels.height > 0);
    }

    #[test]
    fn libraw_loads_when_present() {
        if crate::native::load_lib(&["raw_r.dll", "raw.dll", "libraw.dll"]).is_none() {
            return;
        }
        let err = crate::native::decode_raw(&fixture("format_sample.jpg")).unwrap_err();
        assert!(
            !err.contains("no está disponible"),
            "{err}"
        );
    }

    #[test]
    fn raw_is_turned_once_and_balanced() {
        if crate::native::load_lib(&["raw_r.dll"]).is_none() {
            return;
        }
        let path = fixture("rotated_sample.dng");
        let doc = decode_path(&path, None).unwrap();
        assert_eq!((doc.pixels.width, doc.pixels.height), (96, 128));
        if option_env!("FOXY_META_DLL").is_some() {
            let [r, g, b, _] = doc.pixels.pixel(48, 32);
            assert!(r.abs_diff(g) < 12 && b.abs_diff(g) < 12, "{r} {g} {b}");
            let small = decode_path(&path, Some(64)).unwrap();
            assert_eq!((small.pixels.width, small.pixels.height, small.source_width, small.source_height), (48, 64, 96, 128));
        }
        let dir = tempfile::tempdir().unwrap();
        let thumb = crate::thumbs::ThumbnailCache::new(dir.path().into()).get(&path, 64).unwrap();
        assert_eq!((thumb.width, thumb.height), (48, 64));
    }

    #[test]
    fn raw_preview_is_upright() {
        if crate::native::load_lib(&["raw_r.dll"]).is_none() || option_env!("FOXY_META_DLL").is_none() {
            return;
        }
        assert!(crate::native::raw_preview(&fixture("rotated_sample.dng")).is_none());
        let (pixels, full) = crate::native::raw_preview(&fixture("preview_sample.dng")).unwrap();
        assert_eq!((pixels.width, pixels.height, full), (48, 64, (96, 128)));
        // The left half is red, so a clockwise quarter turn puts it on top.
        assert!(pixels.pixel(24, 8)[0] > 150 && pixels.pixel(24, 56)[2] > 150);
    }

    #[test]
    fn vips_opens_jpeg_when_present() {
        if !crate::vips::available() {
            return;
        }
        let pixels = crate::vips::decode_vips(&fixture("format_sample.jpg"), None).unwrap();
        assert!(pixels.width > 0 && pixels.height > 0);
    }
}
