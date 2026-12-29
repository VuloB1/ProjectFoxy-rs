use crate::pixels::Pixels;
use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const VIPS_INTERPRETATION_CMYK: c_int = 15;
const VIPS_INTERPRETATION_SRGB: c_int = 22;
const VIPS_FORMAT_UCHAR: c_int = 0;
const VIPS_SIZE_DOWN: c_int = 2;

struct VipsApi {
    _vips: Library,
    _glib: Library,
    _gobject: Library,
    init: unsafe extern "C" fn(*const c_char) -> c_int,
    new_from_file: unsafe extern "C" fn(*const c_char, ...) -> *mut c_void,
    thumbnail: unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, ...) -> c_int,
    colourspace: unsafe extern "C" fn(*mut c_void, *mut *mut c_void, c_int, ...) -> c_int,
    bandjoin_const: unsafe extern "C" fn(*mut c_void, *mut *mut c_void, *const f64, c_int, ...) -> c_int,
    cast: unsafe extern "C" fn(*mut c_void, *mut *mut c_void, c_int, ...) -> c_int,
    write_to_memory: unsafe extern "C" fn(*mut c_void, *mut usize) -> *mut c_void,
    width: unsafe extern "C" fn(*const c_void) -> c_int,
    height: unsafe extern "C" fn(*const c_void) -> c_int,
    bands: unsafe extern "C" fn(*const c_void) -> c_int,
    interpretation: unsafe extern "C" fn(*const c_void) -> c_int,
    error_buffer: unsafe extern "C" fn() -> *const c_char,
    error_clear: unsafe extern "C" fn(),
    get_typeof: unsafe extern "C" fn(*const c_void, *const c_char) -> usize,
    get_blob: unsafe extern "C" fn(*const c_void, *const c_char, *mut *const c_void, *mut usize) -> c_int,
    unref: unsafe extern "C" fn(*mut c_void),
    g_free: unsafe extern "C" fn(*mut c_void),
}

static VIPS_LOCK: Mutex<()> = Mutex::new(());

fn api() -> Option<&'static VipsApi> {
    static API: OnceLock<Option<VipsApi>> = OnceLock::new();
    API.get_or_init(|| {
        crate::native::prepare_dll_search();
        let vips = crate::native::load_lib(&["vips-42.dll", "vips.dll", "libvips-42.dll", "libvips.dll"])?;
        let glib = crate::native::load_lib(&["glib-2.0-0.dll", "libglib-2.0-0.dll", "glib-2.0.dll"])?;
        let gobject = crate::native::load_lib(&["gobject-2.0-0.dll", "libgobject-2.0-0.dll", "gobject-2.0.dll"])?;
        unsafe {
            let loaded = VipsApi {
                init: *vips.get(b"vips_init").ok()?,
                new_from_file: *vips.get(b"vips_image_new_from_file").ok()?,
                thumbnail: *vips.get(b"vips_thumbnail").ok()?,
                colourspace: *vips.get(b"vips_colourspace").ok()?,
                bandjoin_const: *vips.get(b"vips_bandjoin_const").ok()?,
                cast: *vips.get(b"vips_cast").ok()?,
                write_to_memory: *vips.get(b"vips_image_write_to_memory").ok()?,
                width: *vips.get(b"vips_image_get_width").ok()?,
                height: *vips.get(b"vips_image_get_height").ok()?,
                bands: *vips.get(b"vips_image_get_bands").ok()?,
                interpretation: *vips.get(b"vips_image_get_interpretation").ok()?,
                error_buffer: *vips.get(b"vips_error_buffer").ok()?,
                error_clear: *vips.get(b"vips_error_clear").ok()?,
                get_typeof: *vips.get(b"vips_image_get_typeof").ok()?,
                get_blob: *vips.get(b"vips_image_get_blob").ok()?,
                unref: *gobject.get(b"g_object_unref").ok()?,
                g_free: *glib.get(b"g_free").ok()?,
                _vips: vips,
                _glib: glib,
                _gobject: gobject,
            };
            let name = CString::new("ProjectFoxy").ok()?;
            if (loaded.init)(name.as_ptr()) != 0 {
                return None;
            }
            Some(loaded)
        }
    })
    .as_ref()
}

pub fn available() -> bool {
    api().is_some()
}

pub fn decode_vips(path: &Path, max_side: Option<u32>) -> Result<Pixels, String> {
    let api = api().ok_or_else(|| "libvips no está disponible".to_string())?;
    let _guard = VIPS_LOCK.lock().map_err(|e| e.to_string())?;
    let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        let mut image = if let Some(max) = max_side.filter(|m| *m > 0) {
            let mut out = std::ptr::null_mut();
            let rc = (api.thumbnail)(
                cpath.as_ptr(),
                &mut out,
                max as c_int,
                b"height\0".as_ptr() as *const c_char,
                max as c_int,
                b"size\0".as_ptr() as *const c_char,
                VIPS_SIZE_DOWN,
                b"no_rotate\0".as_ptr() as *const c_char,
                1,
                std::ptr::null::<c_void>(),
            );
            if rc != 0 || out.is_null() {
                return Err(vips_error(api));
            }
            out
        } else {
            let img = (api.new_from_file)(cpath.as_ptr(), std::ptr::null::<c_void>());
            if img.is_null() {
                return Err(vips_error(api));
            }
            img
        };

        if (api.interpretation)(image) == VIPS_INTERPRETATION_CMYK {
            (api.unref)(image);
            return Err("CMYK".into());
        }

        let mut icc = Vec::new();
        let key = c"icc-profile-data".as_ptr();
        if (api.bands)(image) >= 3 && (api.get_typeof)(image, key) != 0 {
            let (mut blob, mut len) = (std::ptr::null(), 0usize);
            if (api.get_blob)(image, key, &mut blob, &mut len) == 0 && !blob.is_null() {
                icc = std::slice::from_raw_parts(blob as *const u8, len).to_vec();
            } else {
                (api.error_clear)();
            }
        }

        image = ensure_srgb(api, image)?;
        image = ensure_rgba(api, image)?;
        image = cast_uchar(api, image)?;

        let w = (api.width)(image) as u32;
        let h = (api.height)(image) as u32;
        let bands = (api.bands)(image);
        let mut size = 0usize;
        let data = (api.write_to_memory)(image, &mut size);
        (api.unref)(image);
        if data.is_null() || w == 0 || h == 0 {
            return Err(vips_error(api));
        }
        let expected = w as usize * h as usize * bands.max(1) as usize;
        if size < expected || bands != 4 {
            (api.g_free)(data);
            return Err(format!("libvips: búfer inesperado ({size} bytes, {bands} bandas)"));
        }
        let slice = std::slice::from_raw_parts(data as *const u8, w as usize * h as usize * 4);
        let mut pixels = Pixels::new(w, h, slice.to_vec());
        (api.g_free)(data);
        drop(_guard);
        crate::color::icc_to_srgb(&mut pixels, &icc);
        Ok(pixels)
    }
}

unsafe fn ensure_srgb(api: &VipsApi, image: *mut c_void) -> Result<*mut c_void, String> {
    unsafe {
    if (api.interpretation)(image) == VIPS_INTERPRETATION_SRGB && (api.bands)(image) >= 3 {
        return Ok(image);
    }
    let mut out = std::ptr::null_mut();
    let rc = (api.colourspace)(image, &mut out, VIPS_INTERPRETATION_SRGB, std::ptr::null::<c_void>());
    (api.unref)(image);
    if rc != 0 || out.is_null() {
        Err(vips_error(api))
    } else {
        Ok(out)
    }
    }
}

unsafe fn ensure_rgba(api: &VipsApi, image: *mut c_void) -> Result<*mut c_void, String> {
    unsafe {
    let bands = (api.bands)(image);
    if bands == 4 {
        return Ok(image);
    }
    if bands != 3 {
        (api.unref)(image);
        return Err(format!("libvips: {bands} bandas"));
    }
    let alpha = [255.0f64];
    let mut out = std::ptr::null_mut();
    let rc = (api.bandjoin_const)(image, &mut out, alpha.as_ptr(), 1, std::ptr::null::<c_void>());
    (api.unref)(image);
    if rc != 0 || out.is_null() {
        Err(vips_error(api))
    } else {
        Ok(out)
    }
    }
}

unsafe fn cast_uchar(api: &VipsApi, image: *mut c_void) -> Result<*mut c_void, String> {
    unsafe {
    let mut out = std::ptr::null_mut();
    let rc = (api.cast)(image, &mut out, VIPS_FORMAT_UCHAR, std::ptr::null::<c_void>());
    (api.unref)(image);
    if rc != 0 || out.is_null() {
        Err(vips_error(api))
    } else {
        Ok(out)
    }
    }
}

fn vips_error(api: &VipsApi) -> String {
    unsafe {
        let p = (api.error_buffer)();
        let msg = if p.is_null() {
            "libvips error".to_string()
        } else {
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        (api.error_clear)();
        if msg.trim().is_empty() {
            "libvips error".into()
        } else {
            msg
        }
    }
}
