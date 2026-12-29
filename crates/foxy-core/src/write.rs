use crate::color::SRGB_ICC;
use crate::meta::copy_metadata;
use crate::pixels::Pixels;
use image::ImageEncoder;
use image::codecs::png::PngEncoder;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_JPEG_QUALITY: u8 = 95;

#[derive(Clone, Debug)]
pub struct SaveResult {
    pub ok: bool,
    pub error: String,
    pub warning: String,
}

pub fn save_image(pixels: &Pixels, path: &Path, quality: u8) -> SaveResult {
    save_image_with_metadata(pixels, path, quality, None)
}

pub fn save_image_with_metadata(pixels: &Pixels, path: &Path, quality: u8, source: Option<&Path>) -> SaveResult {
    let ext = extension(path);
    let tmp = temp_path(path, &ext);
    if let Err(error) = encode(pixels, &tmp, &ext, quality) {
        let _ = fs::remove_file(&tmp);
        return SaveResult {
            ok: false,
            error,
            warning: String::new(),
        };
    }

    let mut warning = String::new();
    if can_hold_metadata(&ext) {
        if let Some(src) = source {
            if source_has_readable_metadata(src) {
                if !copy_metadata(src, &tmp) {
                    warning = "Los metadatos no se pudieron copiar".into();
                }
            } else if source_metadata_out_of_reach(src) {
                let src_ext = extension(src);
                warning = format!("Los metadatos de los archivos .{src_ext} no se pueden conservar al guardar");
            }
        }
    }

    if let Err(error) = replace_file(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return SaveResult {
            ok: false,
            error,
            warning: String::new(),
        };
    }

    SaveResult {
        ok: true,
        error: String::new(),
        warning,
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn temp_path(path: &Path, ext: &str) -> PathBuf {
    path.with_file_name(format!(
        "{}.foxy-tmp.{ext}",
        path.file_stem().and_then(|s| s.to_str()).unwrap_or("out")
    ))
}

fn replace_file(tmp: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        let bak = dest.with_file_name(format!(
            "{}.foxy-bak.{}",
            dest.file_stem().and_then(|s| s.to_str()).unwrap_or("out"),
            extension(dest)
        ));
        let _ = fs::remove_file(&bak);
        fs::rename(dest, &bak).map_err(|e| e.to_string())?;
        match fs::rename(tmp, dest) {
            Ok(()) => {
                let _ = fs::remove_file(&bak);
                Ok(())
            }
            Err(err) => {
                let _ = fs::rename(&bak, dest);
                Err(err.to_string())
            }
        }
    } else {
        fs::rename(tmp, dest).map_err(|e| e.to_string())
    }
}

fn can_hold_metadata(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "png" | "webp")
}

fn source_has_readable_metadata(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "tif" | "tiff"
    )
}

fn source_metadata_out_of_reach(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "heic" | "heif" | "avif" | "cr3" | "dng" | "cr2" | "nef" | "nrw" | "arw" | "orf" | "rw2" | "pef" | "raf"
            | "srw" | "raw"
    )
}

fn encode(pixels: &Pixels, path: &Path, ext: &str, quality: u8) -> Result<(), String> {
    match ext {
        "jpg" | "jpeg" => {
            let mut rgb = Vec::with_capacity(pixels.width as usize * pixels.height as usize * 3);
            for px in pixels.rgba.chunks_exact(4) {
                let a = px[3] as u16;
                rgb.push(((px[0] as u16 * a + 255 * (255 - a)) / 255) as u8);
                rgb.push(((px[1] as u16 * a + 255 * (255 - a)) / 255) as u8);
                rgb.push(((px[2] as u16 * a + 255 * (255 - a)) / 255) as u8);
            }
            if pixels.width > u16::MAX as u32 || pixels.height > u16::MAX as u32 {
                return Err("JPEG demasiado grande".into());
            }
            let mut file = Vec::new();
            let q = if quality == 0 { DEFAULT_JPEG_QUALITY } else { quality };
            let mut encoder = Encoder::new(&mut file, q);
            encoder.add_icc_profile(SRGB_ICC).map_err(|e| e.to_string())?;
            if q >= 90 {
                encoder.set_sampling_factor(SamplingFactor::F_1_1);
            }
            encoder
                .encode(&rgb, pixels.width as u16, pixels.height as u16, ColorType::Rgb)
                .map_err(|e| e.to_string())?;
            fs::write(path, file).map_err(|e| e.to_string())
        }
        "png" => {
            let mut out = std::io::BufWriter::new(fs::File::create(path).map_err(|e| e.to_string())?);
            let mut encoder = PngEncoder::new(&mut out);
            encoder.set_icc_profile(SRGB_ICC.to_vec()).map_err(|e| e.to_string())?;
            encoder.write_image(&pixels.rgba, pixels.width, pixels.height, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
            std::io::Write::flush(&mut out).map_err(|e| e.to_string())
        }
        "tif" | "tiff" => {
            let mut out = std::io::BufWriter::new(fs::File::create(path).map_err(|e| e.to_string())?);
            encode_tiff(&mut out, pixels).map_err(|e| e.to_string())?;
            std::io::Write::flush(&mut out).map_err(|e| e.to_string())
        }
        "webp" => {
            let lib = crate::native::load_lib(&["libwebp.dll"]);
            let q = if quality == 0 { 90 } else { quality.min(100) };
            let still = crate::anim::webp_still(pixels, lib.as_ref(), Some(q as f32))?;
            fs::write(path, crate::anim::webp_with_icc(&still, pixels.width, pixels.height, SRGB_ICC)).map_err(|e| e.to_string())
        }
        "bmp" => pixels.to_rgba_image().save(path).map_err(|e| e.to_string()),
        _ => Err(format!("formato no soportado para guardar: {ext}")),
    }
}

fn encode_tiff(out: impl std::io::Write + std::io::Seek, pixels: &Pixels) -> tiff::TiffResult<()> {
    use tiff::encoder::{Compression, Predictor, TiffEncoder, colortype::RGBA8};
    let mut encoder = TiffEncoder::new(out)?.with_compression(Compression::Lzw).with_predictor(Predictor::Horizontal);
    let mut image = encoder.new_image::<RGBA8>(pixels.width, pixels.height)?;
    image.encoder().write_tag(tiff::tags::Tag::IccProfile, SRGB_ICC)?;
    image.write_data(&pixels.rgba)
}

pub fn supported_save_extensions() -> &'static [&'static str] {
    &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp"]
}

pub fn can_save_extension(path: &Path) -> bool {
    supported_save_extensions()
        .iter()
        .any(|ext| extension(path) == *ext)
}

/// Where a batch export writes `source`: never over the source itself or over another file of the same batch.
pub fn batch_destination(source: &Path, dir: &Path, ext: &str, used: &mut std::collections::HashSet<String>) -> PathBuf {
    let key = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().replace('/', "\\").to_lowercase();
    let base = source.file_stem().unwrap_or_default().to_string_lossy();
    let source_key = key(source);
    let mut dest = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while used.contains(&key(&dest)) || key(&dest) == source_key {
        dest = dir.join(format!("{base}_{n}.{ext}"));
        n += 1;
    }
    used.insert(key(&dest));
    dest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode_path;
    use crate::meta::read_metadata;
    use std::path::PathBuf;

    #[test]
    fn batch_destination_avoids_source_and_repeats() {
        let mut used = Default::default();
        let dir = Path::new("C:\\fotos");
        assert_eq!(batch_destination(&dir.join("a.jpg"), dir, "jpg", &mut used), dir.join("a_2.jpg"));
        assert_eq!(batch_destination(&dir.join("b.png"), dir, "jpg", &mut used), dir.join("b.jpg"));
        assert_eq!(batch_destination(&dir.join("B.bmp"), dir, "jpg", &mut used), dir.join("B_2.jpg"));
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name)
    }

    #[test]
    fn png_roundtrip() {
        let doc = decode_path(&fixture("format_sample.png"), None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.png");
        let result = save_image(&doc.pixels, &out, 95);
        assert!(result.ok, "{}", result.error);
        let again = decode_path(&out, None).unwrap();
        assert_eq!(again.pixels.width, doc.pixels.width);
        assert_eq!(again.pixels.height, doc.pixels.height);
        assert!(!dir.path().join("out.foxy-tmp.png").exists());
    }

    #[test]
    fn overwrite_keeps_a_readable_file() {
        let doc = decode_path(&fixture("format_sample.jpg"), None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("foto.jpg");
        assert!(save_image(&doc.pixels, &out, 95).ok);
        let mut edited = doc.pixels.clone();
        edited.rgba[0] = edited.rgba[0].wrapping_add(1);
        let result = save_image(&edited, &out, 95);
        assert!(result.ok, "{}", result.error);
        let again = decode_path(&out, None).unwrap();
        assert_eq!(again.pixels.width, doc.pixels.width);
        assert!(!dir.path().join("foto.foxy-tmp.jpg").exists());
        assert!(!dir.path().join("foto.foxy-bak.jpg").exists());
    }

    #[test]
    fn webp_save_keeps_metadata() {
        if option_env!("FOXY_META_DLL").is_none() {
            return;
        }
        let src = fixture("exif_orient_6.jpg");
        let doc = decode_path(&src, None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.webp");
        let result = save_image_with_metadata(&doc.pixels, &out, 80, Some(&src));
        assert!(result.ok && result.warning.is_empty(), "{result:?}");
        assert_eq!(decode_path(&out, None).unwrap().pixels.width, doc.pixels.width);
    }

    #[test]
    fn jpeg_save_resets_orientation_and_keeps_camera() {
        let src = fixture("exif_orient_6.jpg");
        let doc = decode_path(&src, None).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("upright.jpg");
        let result = save_image_with_metadata(&doc.pixels, &out, 95, Some(&src));
        assert!(result.ok, "{}", result.error);
        let meta = read_metadata(&out);
        assert_eq!(meta.orientation, 1);
        let original = read_metadata(&src);
        if !original.make.is_empty() {
            assert_eq!(meta.make, original.make);
        }
    }

    #[test]
    fn saved_files_are_tagged_srgb() {
        use image::ImageDecoder;
        let dir = tempfile::tempdir().unwrap();
        let mut pixels = Pixels::new(9, 7, [200, 120, 60, 255].repeat(63));
        pixels.rgba[3] = 0;
        for ext in ["jpg", "png", "webp", "tif"] {
            let out = dir.path().join(format!("out.{ext}"));
            let result = save_image_with_metadata(&pixels, &out, 90, Some(&fixture("meta_rich.jpg")));
            let copied = option_env!("FOXY_META_DLL").is_some();
            assert!(result.ok && (result.warning.is_empty() || !copied), "{ext}: {result:?}");
            if ext == "tif" {
                // image's TIFF decoder drops the profile once it has set its limits.
                assert!(fs::read(&out).unwrap().windows(SRGB_ICC.len()).any(|w| w == SRGB_ICC));
            } else {
                let mut decoder = image::ImageReader::open(&out).unwrap().into_decoder().unwrap();
                assert_eq!(decoder.icc_profile().unwrap().as_deref(), Some(SRGB_ICC), "{ext}");
            }
            let again = decode_path(&out, None).unwrap().pixels;
            assert_eq!((again.width, again.height), (9, 7), "{ext}");
            if ext != "jpg" {
                assert_eq!(again.pixel(0, 0)[3], 0, "{ext}");
            }
            if ext == "png" || ext == "tif" {
                assert_eq!(again.rgba, pixels.rgba, "{ext}");
            }
        }
    }

    #[test]
    fn tiff_is_compressed_without_loss() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.tif");
        let rgba = (0..200 * 100).flat_map(|i| [(i % 200) as u8, (i / 200) as u8, 90, 255]).collect();
        let pixels = Pixels::new(200, 100, rgba);
        assert!(save_image(&pixels, &out, 95).ok);
        assert!(fs::metadata(&out).unwrap().len() < pixels.rgba.len() as u64 / 2);
        assert_eq!(image::open(&out).unwrap().into_rgba8().into_raw(), pixels.rgba);
        assert_eq!(decode_path(&out, None).unwrap().pixels.rgba, pixels.rgba);
    }

    #[test]
    fn metadata_survives_unicode_paths() {
        if option_env!("FOXY_META_DLL").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("año 写真.jpg");
        fs::copy(fixture("meta_rich.jpg"), &src).unwrap();
        let doc = decode_path(&src, None).unwrap();
        let out = dir.path().join("niño.jpg");
        let result = save_image_with_metadata(&doc.pixels, &out, 95, Some(&src));
        assert!(result.ok && result.warning.is_empty(), "{result:?}");
        let meta = read_metadata(&out);
        assert_eq!(meta.make, doc.metadata.make);
        assert!(meta.gps.is_some());
    }
}
