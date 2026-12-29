//! Brings pictures tagged with another colour space into sRGB, the space the editor works in.
use crate::pixels::Pixels;
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use rayon::prelude::*;

/// Generated once with Little CMS (`cmsCreate_sRGBProfile`).
pub const SRGB_ICC: &[u8] = include_bytes!("srgb.icc");

pub fn icc_to_srgb(pixels: &mut Pixels, icc: &[u8]) {
    if icc.is_empty() {
        return;
    }
    if let Ok(profile) = ColorProfile::new_from_slice(icc) {
        to_srgb(pixels, &profile);
    }
}

pub fn p3_to_srgb(pixels: &mut Pixels) {
    to_srgb(pixels, &ColorProfile::new_display_p3());
}

fn to_srgb(pixels: &mut Pixels, source: &ColorProfile) {
    if source.color_space != DataColorSpace::Rgb {
        return;
    }
    let Ok(t) = source.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, TransformOptions::default()) else { return };
    // Profiles that call themselves sRGB differ by rounding only: leave those pixels alone.
    let levels = [0u8, 32, 96, 160, 224, 255];
    let probe: Vec<u8> = (0..216).flat_map(|i| [levels[i / 36], levels[i / 6 % 6], levels[i % 6], 255]).collect();
    let mut mapped = vec![0; probe.len()];
    if t.transform(&probe, &mut mapped).is_err() || probe.iter().zip(&mapped).all(|(a, b)| a.abs_diff(*b) <= 1) {
        return;
    }
    pixels.rgba.par_chunks_mut(4 * 16384).for_each(|chunk| {
        let src = chunk.to_vec();
        if t.transform(&src, chunk).is_err() {
            chunk.copy_from_slice(&src);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    fn near(got: &[u8], want: [u8; 3], room: u8) -> bool {
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= room)
    }

    #[test]
    fn tagged_pictures_become_srgb() {
        let dir = tempfile::tempdir().unwrap();
        let raw: Vec<u8> = [200, 120, 60].repeat(64 * 64);
        // (200, 120, 60) in Display P3 is about (213, 115, 44) in sRGB.
        for (name, profile, want) in [("p3.jpg", ColorProfile::new_display_p3(), [213, 115, 44]), ("srgb.jpg", ColorProfile::new_srgb(), [200, 120, 60])] {
            let mut jpeg = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100);
            enc.set_icc_profile(profile.encode().unwrap()).unwrap();
            enc.write_image(&raw, 64, 64, image::ExtendedColorType::Rgb8).unwrap();
            let path = dir.path().join(name);
            std::fs::write(&path, jpeg).unwrap();
            let mut outs = vec![crate::decode::decode_path(&path, None).unwrap().pixels];
            outs.extend(crate::vips::decode_vips(&path, Some(16)));
            for out in outs {
                assert!(near(&out.rgba, want, 3) && out.rgba[3] == 255, "{name}: {:?}", &out.rgba[..4]);
            }
        }
        if crate::native::load_lib(&["heif.dll", "libheif.dll"]).is_none() {
            return;
        }
        for name in ["p3_icc.heic", "p3_icc.avif"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name);
            let out = crate::native::decode_heif(&path).unwrap();
            assert!(near(&out.rgba, [213, 115, 44], 8), "{name}: {:?}", &out.rgba[..4]);
        }
    }
}
