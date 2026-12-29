use crate::pixels::Pixels;

const FAMILIES: [&str; 7] = [
    "Arial",
    "Impact",
    "Segoe UI",
    "Georgia",
    "Times New Roman",
    "Comic Sans MS",
    "Courier New",
];

pub fn family_name(index: f64) -> &'static str {
    FAMILIES[index.round().clamp(0.0, 6.0) as usize]
}

#[cfg(windows)]
pub fn draw_text(
    img: &mut Pixels,
    text: &str,
    x: i32,
    y: i32,
    pixel: i32,
    family: &str,
    bold: bool,
    color: [u8; 3],
    outline: Option<([u8; 3], i32)>,
) -> bool {
    gdi::draw_text(img, text, x, y, pixel, family, bold, color, outline)
}

#[cfg(not(windows))]
pub fn draw_text(
    _img: &mut Pixels,
    _text: &str,
    _x: i32,
    _y: i32,
    _pixel: i32,
    _family: &str,
    _bold: bool,
    _color: [u8; 3],
    _outline: Option<([u8; 3], i32)>,
) -> bool {
    false
}

#[cfg(windows)]
pub fn text_width(text: &str, pixel: i32, family: &str, bold: bool) -> Option<i32> {
    gdi::text_width(text, pixel, family, bold)
}

#[cfg(not(windows))]
pub fn text_width(_text: &str, _pixel: i32, _family: &str, _bold: bool) -> Option<i32> {
    None
}

#[cfg(windows)]
mod gdi {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    type Handle = *mut std::ffi::c_void;
    type Hdc = Handle;
    type Hbitmap = Handle;
    type Hgdiobj = Handle;

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_ppm: i32,
        y_ppm: i32,
        clr_used: u32,
        clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        header: BitmapInfoHeader,
        colors: [u32; 1],
    }

    #[repr(C)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> i32;
        fn CreateDIBSection(
            hdc: Hdc,
            info: *const BitmapInfo,
            usage: u32,
            bits: *mut *mut std::ffi::c_void,
            section: Handle,
            offset: u32,
        ) -> Hbitmap;
        fn SelectObject(hdc: Hdc, obj: Hgdiobj) -> Hgdiobj;
        fn DeleteObject(obj: Hgdiobj) -> i32;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            out_prec: u32,
            clip_prec: u32,
            quality: u32,
            pitch: u32,
            face: *const u16,
        ) -> Hgdiobj;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
        fn TextOutW(hdc: Hdc, x: i32, y: i32, text: *const u16, count: i32) -> i32;
        fn GetTextExtentPoint32W(hdc: Hdc, text: *const u16, count: i32, size: *mut Size) -> i32;
        fn PatBlt(hdc: Hdc, x: i32, y: i32, w: i32, h: i32, rop: u32) -> i32;
    }

    const TRANSPARENT: i32 = 1;
    const BLACKNESS: u32 = 0x00000042;
    const FW_BOLD: i32 = 700;
    const FW_NORMAL: i32 = 400;
    const DEFAULT_CHARSET: u32 = 1;
    const ANTIALIASED_QUALITY: u32 = 4;

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect()
    }

    struct Surface {
        dc: Hdc,
        bmp: Hbitmap,
        old_bmp: Hgdiobj,
        font: Hgdiobj,
        old_font: Hgdiobj,
        bits: *mut u8,
        width: i32,
        height: i32,
    }

    impl Drop for Surface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old_font);
                SelectObject(self.dc, self.old_bmp);
                DeleteObject(self.font);
                DeleteObject(self.bmp);
                DeleteDC(self.dc);
            }
        }
    }

    fn make_surface(width: i32, height: i32, pixel: i32, family: &str, bold: bool) -> Option<Surface> {
        if width <= 0 || height <= 0 || pixel <= 0 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    width,
                    height: -height,
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_ppm: 0,
                    y_ppm: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
                colors: [0],
            };
            let mut bits = ptr::null_mut();
            let bmp = CreateDIBSection(dc, &info, 0, &mut bits, ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old_bmp = SelectObject(dc, bmp);
            let face = wide(family);
            let font = CreateFontW(
                -pixel,
                0,
                0,
                0,
                if bold { FW_BOLD } else { FW_NORMAL },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                ANTIALIASED_QUALITY,
                0,
                face.as_ptr(),
            );
            if font.is_null() {
                SelectObject(dc, old_bmp);
                DeleteObject(bmp);
                DeleteDC(dc);
                return None;
            }
            let old_font = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            Some(Surface {
                dc,
                bmp,
                old_bmp,
                font,
                old_font,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    fn blit_mask(img: &mut Pixels, mask: &[u8], w: i32, ox: i32, oy: i32, color: [u8; 3]) {
        for (i, &cover) in mask.iter().enumerate() {
            if cover < 8 {
                continue;
            }
            let (dx, dy) = (ox + i as i32 % w, oy + i as i32 / w);
            if dx < 0 || dy < 0 || dx >= img.width as i32 || dy >= img.height as i32 {
                continue;
            }
            let p = img.pixel(dx as u32, dy as u32);
            let a = cover as f32 / 255.0;
            let under = p[3] as f32 / 255.0 * (1.0 - a);
            let total = a + under;
            let di = (dy as usize * img.width as usize + dx as usize) * 4;
            for c in 0..3 {
                img.rgba[di + c] = ((p[c] as f32 * under + color[c] as f32 * a) / total).round() as u8;
            }
            img.rgba[di + 3] = (total * 255.0).round() as u8;
        }
    }

    /// Grows the mask by a disc of radius `r`, one horizontal span per row.
    fn dilate(mask: &[u8], w: i32, h: i32, r: i32) -> Vec<u8> {
        let mut out = vec![0u8; mask.len()];
        let n = w as usize;
        let mut wide_row = vec![0u8; n];
        let mut queue = std::collections::VecDeque::new();
        for y in 0..h {
            let src = &mask[y as usize * n..(y as usize + 1) * n];
            if src.iter().all(|&v| v == 0) {
                continue;
            }
            for span in 0..=r {
                // Sliding-window maximum over [x - span, x + span].
                queue.clear();
                let s = span as usize;
                for i in 0..n + s {
                    if i < n {
                        while queue.back().is_some_and(|&j: &usize| src[j] <= src[i]) {
                            queue.pop_back();
                        }
                        queue.push_back(i);
                    }
                    if i >= s {
                        let x = i - s;
                        while queue.front().is_some_and(|&j| j + s < x) {
                            queue.pop_front();
                        }
                        wide_row[x] = queue.front().map_or(0, |&j| src[j]);
                    }
                }
                for dy in -r..=r {
                    let ty = y + dy;
                    if ty < 0 || ty >= h || ((r * r - dy * dy) as f32).sqrt() as i32 != span {
                        continue;
                    }
                    for (d, &v) in out[ty as usize * n..(ty as usize + 1) * n].iter_mut().zip(&wide_row) {
                        *d = (*d).max(v);
                    }
                }
            }
        }
        out
    }

    pub fn text_width(text: &str, pixel: i32, family: &str, bold: bool) -> Option<i32> {
        let surface = make_surface(8, 8, pixel, family, bold)?;
        let w = wide(text);
        let mut size = Size { cx: 0, cy: 0 };
        unsafe {
            if GetTextExtentPoint32W(surface.dc, w.as_ptr(), (w.len() - 1) as i32, &mut size) == 0 {
                return None;
            }
        }
        Some(size.cx)
    }

    pub fn draw_text(
        img: &mut Pixels,
        text: &str,
        x: i32,
        y: i32,
        pixel: i32,
        family: &str,
        bold: bool,
        color: [u8; 3],
        outline: Option<([u8; 3], i32)>,
    ) -> bool {
        let pad = outline.map(|(_, r)| r + 2).unwrap_or(2);
        let width = text_width(text, pixel, family, bold).unwrap_or(pixel * text.len() as i32) + pad * 2;
        // The line box is taller than the em size, or descenders get cut.
        let height = pixel * 3 / 2 + pad * 2 + 4;
        let Some(surface) = make_surface(width.max(8), height.max(8), pixel, family, bold) else {
            return false;
        };
        let mask: Vec<u8> = unsafe {
            PatBlt(surface.dc, 0, 0, surface.width, surface.height, BLACKNESS);
            SetTextColor(surface.dc, 0x00ffffff);
            let w = wide(text);
            TextOutW(surface.dc, pad, pad, w.as_ptr(), (w.len() - 1) as i32);
            let bits = std::slice::from_raw_parts(surface.bits, (surface.width * surface.height * 4) as usize);
            bits.chunks_exact(4).map(|p| p[1]).collect()
        };
        if let Some((stroke, radius)) = outline {
            let grown = dilate(&mask, surface.width, surface.height, radius.max(1));
            blit_mask(img, &grown, surface.width, x - pad, y - pad, stroke);
        }
        blit_mask(img, &mask, surface.width, x - pad, y - pad, color);
        true
    }
}
