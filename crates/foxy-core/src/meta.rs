use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct ImageMetadata {
    pub orientation: u32,
    pub make: String,
    pub model: String,
    pub lens: String,
    pub datetime: String,
    pub exposure: String,
    pub fnumber: String,
    pub iso: String,
    pub focal: String,
    /// Latitude and longitude in degrees.
    pub gps: Option<(f64, f64)>,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
struct FoxyMeta {
    orientation: c_int,
    make: [c_char; 128],
    model: [c_char; 128],
    lens: [c_char; 128],
    datetime: [c_char; 64],
    exposure: [c_char; 64],
    fnumber: [c_char; 64],
    iso: [c_char; 32],
    focal: [c_char; 64],
    has_gps: c_int,
    latitude: f64,
    longitude: f64,
}

struct ExivApi {
    _lib: Library,
    read: unsafe extern "C" fn(*const c_char, *mut FoxyMeta) -> c_int,
    copy: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int,
    raw_setup: Option<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>,
}

fn exiv_api() -> Option<&'static ExivApi> {
    static API: OnceLock<Option<ExivApi>> = OnceLock::new();
    API.get_or_init(|| {
        crate::native::prepare_dll_search();
        let beside = std::env::current_exe().ok().map(|e| e.with_file_name("foxy_meta.dll")).filter(|p| p.exists());
        if let Some(api) = beside.and_then(|p| unsafe { Library::new(p) }.ok()).and_then(load_exiv) {
            return Some(api);
        }
        if let Some(api) = option_env!("FOXY_META_DLL").and_then(|built| unsafe { Library::new(built) }.ok()).and_then(load_exiv) {
            return Some(api);
        }
        load_exiv(crate::native::load_lib(&["foxy_meta.dll"])?)
    })
    .as_ref()
}

fn load_exiv(lib: Library) -> Option<ExivApi> {
    unsafe {
        Some(ExivApi {
            read: *lib.get(b"foxy_exiv2_read2").ok()?,
            copy: *lib.get(b"foxy_exiv2_copy").ok()?,
            raw_setup: lib.get(b"foxy_raw_setup2").ok().map(|s| *s),
            _lib: lib,
        })
    }
}

fn cstr(buf: &[c_char]) -> String {
    unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string()
}

/// # Safety
/// `raw` must be an open `libraw_data_t`.
pub(crate) unsafe fn raw_setup(raw: *mut c_void, half_size: bool) -> Option<i32> {
    let setup = exiv_api().and_then(|a| a.raw_setup)?;
    Some(unsafe { setup(raw, half_size as c_int) })
}

pub fn copy_metadata(src: &Path, dst: &Path) -> bool {
    let Some(api) = exiv_api() else {
        return false;
    };
    let Ok(a) = CString::new(src.to_string_lossy().as_bytes()) else {
        return false;
    };
    let Ok(b) = CString::new(dst.to_string_lossy().as_bytes()) else {
        return false;
    };
    unsafe { (api.copy)(a.as_ptr(), b.as_ptr()) == 0 }
}

pub fn read_metadata(path: &Path) -> ImageMetadata {
    if let Some(meta) = read_exiv2(path) {
        return meta;
    }
    let mut meta = ImageMetadata {
        orientation: 1,
        ..Default::default()
    };
    let Ok(file) = File::open(path) else {
        return meta;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return meta;
    };
    if let Some(field) = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY) {
        if let Some(v) = field.value.get_uint(0) {
            if (1..=8).contains(&v) {
                meta.orientation = v;
            }
        }
    }
    meta.make = field_str(&exif, exif::Tag::Make);
    meta.model = field_str(&exif, exif::Tag::Model);
    meta.lens = field_str(&exif, exif::Tag::LensModel);
    meta.datetime = field_str(&exif, exif::Tag::DateTimeOriginal);
    if meta.datetime.is_empty() {
        meta.datetime = field_str(&exif, exif::Tag::DateTime);
    }
    meta.exposure = field_str(&exif, exif::Tag::ExposureTime);
    meta.fnumber = field_str(&exif, exif::Tag::FNumber);
    meta.iso = field_str(&exif, exif::Tag::PhotographicSensitivity);
    meta.focal = field_str(&exif, exif::Tag::FocalLength);
    meta.gps = gps(&exif, exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef, b'S').zip(gps(&exif, exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef, b'W'));
    meta
}

fn gps(exif: &exif::Exif, tag: exif::Tag, side: exif::Tag, negative: u8) -> Option<f64> {
    let exif::Value::Rational(v) = &exif.get_field(tag, exif::In::PRIMARY)?.value else { return None };
    let exif::Value::Ascii(r) = &exif.get_field(side, exif::In::PRIMARY)?.value else { return None };
    let [d, m, s] = v.get(..3)? else { return None };
    let deg = d.to_f64() + m.to_f64() / 60.0 + s.to_f64() / 3600.0;
    Some(if r.first().and_then(|r| r.first()) == Some(&negative) { -deg } else { deg })
}

fn read_exiv2(path: &Path) -> Option<ImageMetadata> {
    let api = exiv_api()?;
    let cpath = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut raw = FoxyMeta {
        orientation: 1,
        make: [0; 128],
        model: [0; 128],
        lens: [0; 128],
        datetime: [0; 64],
        exposure: [0; 64],
        fnumber: [0; 64],
        iso: [0; 32],
        focal: [0; 64],
        has_gps: 0,
        latitude: 0.0,
        longitude: 0.0,
    };
    let rc = unsafe { (api.read)(cpath.as_ptr(), &mut raw) };
    if rc != 0 {
        return None;
    }
    Some(ImageMetadata {
        orientation: if (1..=8).contains(&raw.orientation) {
            raw.orientation as u32
        } else {
            1
        },
        make: cstr(&raw.make),
        model: cstr(&raw.model),
        lens: cstr(&raw.lens),
        datetime: cstr(&raw.datetime),
        exposure: cstr(&raw.exposure),
        fnumber: cstr(&raw.fnumber),
        iso: cstr(&raw.iso),
        focal: cstr(&raw.focal),
        gps: (raw.has_gps != 0).then_some((raw.latitude, raw.longitude)),
        width: 0,
        height: 0,
    })
}

/// Reads "28/10", "f/2.8" or "1/250 s"; 0 when there is no number.
pub fn exif_number(text: &str) -> f64 {
    let mut nums = text.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|s| s.parse::<f64>().ok());
    let a = nums.next().unwrap_or(0.0);
    match nums.next() {
        Some(b) if b > 0.0 => a / b,
        Some(_) => 0.0,
        None => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn exif_numbers_accept_both_readers() {
        assert_eq!(exif_number("28/10"), 2.8);
        assert_eq!(exif_number("f/2.8"), 2.8);
        assert_eq!(exif_number("1/4 s"), 0.25);
        assert_eq!(crate::lens::focal_mm("500/10"), 50.0);
    }

    #[test]
    fn reads_camera_fields_from_rich_jpeg() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/meta_rich.jpg");
        let meta = read_metadata(&path);
        assert!(meta.orientation >= 1 && meta.orientation <= 8);
        assert!(
            !meta.make.is_empty() || !meta.model.is_empty() || !meta.datetime.is_empty(),
            "sin campos EXIF"
        );
        let (lat, lon) = meta.gps.expect("sin GPS");
        assert!((lat + 33.4375).abs() < 0.001 && (lon + 70.65).abs() < 0.001, "{lat}, {lon}");
    }
}

fn field_str(exif: &exif::Exif, tag: exif::Tag) -> String {
    exif.get_field(tag, exif::In::PRIMARY)
        .map(|f| f.display_value().with_unit(f).to_string())
        .unwrap_or_default()
}
