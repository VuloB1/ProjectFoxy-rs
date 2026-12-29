use crate::pixels::Pixels;
use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
        }
    }
    dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(r"..\..\vcpkg_installed\x64-windows\bin"));
    if let Ok(root) = std::env::var("VCPKG_ROOT") {
        dirs.push(PathBuf::from(root).join("installed").join("x64-windows").join("bin"));
    }
    dirs.push(PathBuf::from(r"C:\vcpkg\installed\x64-windows\bin"));
    dirs.push(PathBuf::from(r"C:\vcpkg\installed\x64-windows\tools\libvips"));
    dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("native"));
    dirs
}

pub fn prepare_dll_search() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let extra: Vec<String> = search_dirs()
            .into_iter()
            .filter(|d| d.is_dir())
            .map(|d| d.to_string_lossy().into_owned())
            .collect();
        if extra.is_empty() {
            return;
        }
        let mut path = extra.join(";");
        if let Ok(existing) = std::env::var("PATH") {
            path.push(';');
            path.push_str(&existing);
        }
        unsafe { std::env::set_var("PATH", path) };
    });
}

pub fn load_lib(names: &[&str]) -> Option<Library> {
    prepare_dll_search();
    for dir in search_dirs() {
        for name in names {
            let path = dir.join(name);
            if path.exists() {
                if let Ok(lib) = unsafe { Library::new(&path) } {
                    return Some(lib);
                }
            }
        }
    }
    for name in names {
        if let Ok(lib) = unsafe { Library::new(*name) } {
            return Some(lib);
        }
    }
    None
}

struct HeifApi {
    _lib: Library,
    context_alloc: unsafe extern "C" fn() -> *mut c_void,
    context_free: unsafe extern "C" fn(*mut c_void),
    context_read: unsafe extern "C" fn(*mut c_void, *const c_void, usize, *const c_void) -> HeifError,
    context_get_primary: unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError,
    handle_release: unsafe extern "C" fn(*mut c_void),
    decode_image: unsafe extern "C" fn(*mut c_void, *mut *mut c_void, c_int, c_int, *const c_void) -> HeifError,
    image_release: unsafe extern "C" fn(*mut c_void),
    image_get_width: unsafe extern "C" fn(*const c_void, c_int) -> c_int,
    image_get_height: unsafe extern "C" fn(*const c_void, c_int) -> c_int,
    image_get_plane: unsafe extern "C" fn(*const c_void, c_int, *mut c_int) -> *const u8,
    handle_icc_size: unsafe extern "C" fn(*const c_void) -> usize,
    handle_icc: unsafe extern "C" fn(*const c_void, *mut c_void) -> HeifError,
    image_icc_size: unsafe extern "C" fn(*const c_void) -> usize,
    image_icc: unsafe extern "C" fn(*const c_void, *mut c_void) -> HeifError,
    image_nclx: unsafe extern "C" fn(*const c_void, *mut *mut Nclx) -> HeifError,
    nclx_free: unsafe extern "C" fn(*mut Nclx),
}

/// The leading fields of heif_color_profile_nclx.
#[repr(C)]
struct Nclx {
    version: u8,
    primaries: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HeifError {
    code: c_int,
    subcode: c_int,
    message: *const c_char,
}

fn heif_api() -> Option<&'static HeifApi> {
    static API: OnceLock<Option<HeifApi>> = OnceLock::new();
    API.get_or_init(|| {
        let lib = load_lib(&["heif.dll", "libheif.dll"])?;
        unsafe {
            Some(HeifApi {
                context_alloc: *lib.get(b"heif_context_alloc").ok()?,
                context_free: *lib.get(b"heif_context_free").ok()?,
                context_read: *lib.get(b"heif_context_read_from_memory_without_copy").ok()?,
                context_get_primary: *lib.get(b"heif_context_get_primary_image_handle").ok()?,
                handle_release: *lib.get(b"heif_image_handle_release").ok()?,
                decode_image: *lib.get(b"heif_decode_image").ok()?,
                image_release: *lib.get(b"heif_image_release").ok()?,
                image_get_width: *lib.get(b"heif_image_get_width").ok()?,
                image_get_height: *lib.get(b"heif_image_get_height").ok()?,
                image_get_plane: *lib.get(b"heif_image_get_plane_readonly").ok()?,
                handle_icc_size: *lib.get(b"heif_image_handle_get_raw_color_profile_size").ok()?,
                handle_icc: *lib.get(b"heif_image_handle_get_raw_color_profile").ok()?,
                image_icc_size: *lib.get(b"heif_image_get_raw_color_profile_size").ok()?,
                image_icc: *lib.get(b"heif_image_get_raw_color_profile").ok()?,
                image_nclx: *lib.get(b"heif_image_get_nclx_color_profile").ok()?,
                nclx_free: *lib.get(b"heif_nclx_color_profile_free").ok()?,
                _lib: lib,
            })
        }
    })
    .as_ref()
}

pub fn decode_heif(path: &Path) -> Result<Pixels, String> {
    let api = heif_api().ok_or_else(|| "libheif no está disponible".to_string())?;
    // Read here so that non-ASCII paths work; libheif borrows the bytes until the context is freed.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    unsafe {
        let ctx = (api.context_alloc)();
        if ctx.is_null() {
            return Err("heif_context_alloc".into());
        }
        let err = (api.context_read)(ctx, bytes.as_ptr().cast(), bytes.len(), std::ptr::null());
        if err.code != 0 {
            (api.context_free)(ctx);
            return Err(heif_message(err));
        }
        let mut handle = std::ptr::null_mut();
        let err = (api.context_get_primary)(ctx, &mut handle);
        if err.code != 0 || handle.is_null() {
            (api.context_free)(ctx);
            return Err(heif_message(err));
        }
        let mut image = std::ptr::null_mut();
        // heif_colorspace_RGB = 1, heif_chroma_interleaved_RGBA = 11
        let err = (api.decode_image)(handle, &mut image, 1, 11, std::ptr::null());
        let mut icc = vec![0u8; (api.handle_icc_size)(handle)];
        if !icc.is_empty() && (api.handle_icc)(handle, icc.as_mut_ptr().cast()).code != 0 {
            icc.clear();
        }
        (api.handle_release)(handle);
        if err.code != 0 || image.is_null() {
            (api.context_free)(ctx);
            return Err(heif_message(err));
        }
        let w = (api.image_get_width)(image, 10);
        let h = (api.image_get_height)(image, 10);
        let mut stride = 0;
        // heif_channel_interleaved = 10
        let plane = (api.image_get_plane)(image, 10, &mut stride);
        if plane.is_null() || w <= 0 || h <= 0 {
            (api.image_release)(image);
            (api.context_free)(ctx);
            return Err("HEIF sin plano RGBA".into());
        }
        let w = w as u32;
        let h = h as u32;
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        for y in 0..h as usize {
            let src = plane.add(y * stride as usize);
            let dst = &mut rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
            std::ptr::copy_nonoverlapping(src, dst.as_mut_ptr(), w as usize * 4);
        }
        if icc.is_empty() {
            icc = vec![0u8; (api.image_icc_size)(image)];
            if !icc.is_empty() && (api.image_icc)(image, icc.as_mut_ptr().cast()).code != 0 {
                icc.clear();
            }
        }
        // Asked of the decoded picture: newer libheif versions may have converted it already.
        let mut nclx = std::ptr::null_mut();
        let mut p3 = false;
        if icc.is_empty() && (api.image_nclx)(image, &mut nclx).code == 0 && !nclx.is_null() {
            p3 = (*nclx).primaries == 12; // SMPTE EG 432-1, Display P3
            (api.nclx_free)(nclx);
        }
        (api.image_release)(image);
        (api.context_free)(ctx);
        let mut pixels = Pixels::new(w, h, rgba);
        if p3 {
            crate::color::p3_to_srgb(&mut pixels);
        } else {
            crate::color::icc_to_srgb(&mut pixels, &icc);
        }
        Ok(pixels)
    }
}

fn heif_message(err: HeifError) -> String {
    if err.message.is_null() {
        format!("libheif error {}", err.code)
    } else {
        unsafe { std::ffi::CStr::from_ptr(err.message) }
            .to_string_lossy()
            .into_owned()
    }
}

struct RawApi {
    _lib: Library,
    init: unsafe extern "C" fn(c_int) -> *mut c_void,
    close: unsafe extern "C" fn(*mut c_void),
    open_wfile: Option<unsafe extern "C" fn(*mut c_void, *const u16) -> c_int>,
    open_file: unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int,
    unpack: unsafe extern "C" fn(*mut c_void) -> c_int,
    dcraw_process: unsafe extern "C" fn(*mut c_void) -> c_int,
    make_mem_image: unsafe extern "C" fn(*mut c_void, *mut c_int) -> *mut LibRawProcessed,
    clear_mem: unsafe extern "C" fn(*mut LibRawProcessed),
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
}

#[repr(C)]
struct LibRawProcessed {
    image_type: c_int,
    height: u16,
    width: u16,
    colors: u16,
    bits: u16,
    data_size: u32,
    data: [u8; 1],
}

fn raw_api() -> Option<&'static RawApi> {
    static API: OnceLock<Option<RawApi>> = OnceLock::new();
    API.get_or_init(|| {
        let lib = load_lib(&["raw_r.dll", "raw.dll", "libraw.dll", "libraw_r.dll"])?;
        unsafe {
            Some(RawApi {
                init: *lib.get(b"libraw_init").ok()?,
                close: *lib.get(b"libraw_close").ok()?,
                open_wfile: lib.get(b"libraw_open_wfile").ok().map(|s| *s),
                open_file: *lib.get(b"libraw_open_file").ok()?,
                unpack: *lib.get(b"libraw_unpack").ok()?,
                dcraw_process: *lib.get(b"libraw_dcraw_process").ok()?,
                make_mem_image: *lib.get(b"libraw_dcraw_make_mem_image").ok()?,
                clear_mem: *lib.get(b"libraw_dcraw_clear_mem").ok()?,
                strerror: *lib.get(b"libraw_strerror").ok()?,
                _lib: lib,
            })
        }
    })
    .as_ref()
}

pub fn decode_raw(path: &Path) -> Result<Pixels, String> {
    decode_raw_sized(path, None).map(|(pixels, _)| pixels)
}

unsafe fn open_raw(api: &RawApi, path: &Path) -> Result<*mut c_void, String> {
    unsafe {
        let raw = (api.init)(0);
        if raw.is_null() {
            return Err("libraw_init".into());
        }
        let opened = {
            #[cfg(windows)]
            {
                if let Some(open_w) = api.open_wfile {
                    let wide: Vec<u16> = path
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    open_w(raw, wide.as_ptr())
                } else {
                    let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                    (api.open_file)(raw, cpath.as_ptr())
                }
            }
            #[cfg(not(windows))]
            {
                let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
                (api.open_file)(raw, cpath.as_ptr())
            }
        };
        if opened != 0 {
            let msg = raw_message(api, opened);
            (api.close)(raw);
            return Err(msg);
        }
        Ok(raw)
    }
}

unsafe fn raw_size(api: &RawApi, raw: *mut c_void) -> (u32, u32) {
    let size = |name: &[u8]| unsafe { api._lib.get::<unsafe extern "C" fn(*mut c_void) -> c_int>(name).map_or(0, |f| f(raw).max(0) as u32) };
    (size(b"libraw_get_iwidth"), size(b"libraw_get_iheight"))
}

/// The picture the camera stored inside a RAW file, upright, and the full size of the photo.
pub fn raw_preview(path: &Path) -> Option<(Pixels, (u32, u32))> {
    let api = raw_api()?;
    unsafe {
        let unpack = *api._lib.get::<unsafe extern "C" fn(*mut c_void) -> c_int>(b"libraw_unpack_thumb").ok()?;
        let make = *api._lib.get::<unsafe extern "C" fn(*mut c_void, *mut c_int) -> *mut LibRawProcessed>(b"libraw_dcraw_make_mem_thumb").ok()?;
        let raw = open_raw(api, path).ok()?;
        let (w, h) = raw_size(api, raw);
        let found = crate::meta::raw_setup(raw, false).filter(|_| w > 0 && h > 0 && unpack(raw) == 0).and_then(|flip| {
            let mut err = 0;
            let img = make(raw, &mut err);
            if img.is_null() {
                return None;
            }
            let t = &*img;
            let data = std::slice::from_raw_parts(t.data.as_ptr(), t.data_size as usize);
            let (tw, th) = (t.width as u32, t.height as u32);
            let pixels = match t.image_type {
                1 => image::load_from_memory_with_format(data, image::ImageFormat::Jpeg).ok().map(|i| i.into_rgba8()),
                2 if t.bits == 8 && t.colors == 3 && data.len() == (tw * th * 3) as usize => {
                    image::RgbImage::from_raw(tw, th, data.to_vec()).map(|i| image::DynamicImage::ImageRgb8(i).into_rgba8())
                }
                _ => None,
            };
            (api.clear_mem)(img);
            Some((Pixels::from_rgba_image(pixels?), flip))
        });
        (api.close)(raw);
        let (pixels, flip) = found?;
        let full = if flip & 4 != 0 { (h, w) } else { (w, h) };
        let orientation = match flip {
            1 => 2,
            2 => 4,
            3 => 3,
            4 => 5,
            5 => 8,
            6 => 6,
            7 => 7,
            _ => 1,
        };
        // Some cameras store the preview already turned.
        let turned = flip & 4 != 0 && (pixels.width > pixels.height) == (full.0 > full.1) && full.0 != full.1;
        let pixels = if orientation == 1 || turned { pixels } else { pixels.apply_orientation(orientation) };
        let ratio = |a: u32, b: u32| a as f32 / b.max(1) as f32;
        let off = (ratio(pixels.width, pixels.height) / ratio(full.0, full.1) - 1.0).abs();
        (off < 0.05).then_some((pixels, full))
    }
}

/// The upright picture and its full size; a small `max_side` skips full demosaicing.
pub fn decode_raw_sized(path: &Path, max_side: Option<u32>) -> Result<(Pixels, (u32, u32)), String> {
    let api = raw_api().ok_or_else(|| "LibRaw no está disponible".to_string())?;
    unsafe {
        let raw = open_raw(api, path)?;
        let (full_w, full_h) = raw_size(api, raw);
        let half = max_side.is_some_and(|m| m <= full_w.max(full_h) / 2);
        let half = crate::meta::raw_setup(raw, half).is_some() && half;
        if (api.unpack)(raw) != 0 || (api.dcraw_process)(raw) != 0 {
            (api.close)(raw);
            return Err("LibRaw no pudo revelar el archivo".into());
        }
        let mut err = 0;
        let img = (api.make_mem_image)(raw, &mut err);
        if img.is_null() || err != 0 {
            (api.close)(raw);
            return Err(raw_message(api, err));
        }
        let w = (*img).width as u32;
        let h = (*img).height as u32;
        let colors = (*img).colors as usize;
        let bits = (*img).bits;
        let data = std::slice::from_raw_parts((*img).data.as_ptr(), (*img).data_size as usize);
        let mut rgba = vec![255u8; w as usize * h as usize * 4];
        if bits == 8 && colors == 1 {
            for (px, &v) in rgba.chunks_exact_mut(4).zip(data) {
                px[..3].fill(v);
            }
        } else if bits == 8 && colors >= 3 {
            for i in 0..(w as usize * h as usize) {
                rgba[i * 4] = data[i * colors];
                rgba[i * 4 + 1] = data[i * colors + 1];
                rgba[i * 4 + 2] = data[i * colors + 2];
            }
        } else if bits == 16 && colors >= 3 {
            for i in 0..(w as usize * h as usize) {
                for c in 0..3 {
                    let lo = data[(i * colors + c) * 2] as u16;
                    let hi = data[(i * colors + c) * 2 + 1] as u16;
                    rgba[i * 4 + c] = ((lo | (hi << 8)) >> 8) as u8;
                }
            }
        }
        (api.clear_mem)(img);
        (api.close)(raw);
        let full = match (half, (w > h) == (full_w > full_h)) {
            (false, _) => (w, h),
            (true, true) => (full_w, full_h),
            (true, false) => (full_h, full_w),
        };
        Ok((Pixels::new(w, h, rgba), full))
    }
}

fn raw_message(api: &RawApi, code: c_int) -> String {
    unsafe {
        let p = (api.strerror)(code);
        if p.is_null() {
            format!("LibRaw error {code}")
        } else {
            std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
