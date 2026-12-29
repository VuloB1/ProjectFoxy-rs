//! Video frames through Media Foundation, so converting needs no ffmpeg.
use crate::pixels::Pixels;
use libloading::Library;
use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HSTRING, HRESULT, Interface, PCWSTR, PROPVARIANT};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

type Out = *mut *mut c_void;

struct Api {
    _libs: [Library; 2],
    attributes: unsafe extern "system" fn(Out, u32) -> HRESULT,
    media_type: unsafe extern "system" fn(Out) -> HRESULT,
    reader: unsafe extern "system" fn(PCWSTR, *mut c_void, Out) -> HRESULT,
}

// Loaded by hand: Windows N editions ship without Media Foundation and the program must still start there.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let (plat, rw) = (Library::new("mfplat.dll").ok()?, Library::new("mfreadwrite.dll").ok()?);
        let startup: unsafe extern "system" fn(u32, u32) -> HRESULT = *plat.get(b"MFStartup").ok()?;
        startup(MF_VERSION, MFSTARTUP_FULL).ok().ok()?;
        Some(Api {
            attributes: *plat.get(b"MFCreateAttributes").ok()?,
            media_type: *plat.get(b"MFCreateMediaType").ok()?,
            reader: *rw.get(b"MFCreateSourceReaderFromURL").ok()?,
            _libs: [plat, rw],
        })
    })
    .as_ref()
}

unsafe fn create<T: Interface>(make: impl FnOnce(Out) -> HRESULT) -> windows::core::Result<T> {
    let mut raw = std::ptr::null_mut();
    make(&mut raw).ok()?;
    Ok(unsafe { T::from_raw(raw) })
}

pub struct Reader {
    reader: IMFSourceReader,
    pub duration: f64,
    /// Media Foundation may start the clock late, by the reorder delay of B-frames.
    zero: f64,
    /// Stored frame size, visible size and offset, and clockwise turn in degrees.
    stored: (u32, u32),
    shown: (u32, u32),
    offset: (u32, u32),
    stride: i32,
    turn: u32,
}

pub struct Frame {
    pub time: f64,
    sample: IMFSample,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let api = api().ok_or("Media Foundation")?;
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let mut reader = unsafe { Self::open_with(api, &HSTRING::from(path.as_os_str())) }.map_err(|e| e.to_string())?;
        reader.zero = reader.next()?.ok_or("Media Foundation")?.time;
        Ok(reader)
    }

    unsafe fn open_with(api: &Api, path: &HSTRING) -> windows::core::Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let attrs: IMFAttributes = create(|o| (api.attributes)(o, 1))?;
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader: IMFSourceReader = create(|o| (api.reader)(PCWSTR(path.as_ptr()), attrs.as_raw(), o))?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let native = reader.GetNativeMediaType(VIDEO, 0)?;
            let wanted: IMFMediaType = create(|o| (api.media_type)(o))?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
            let ticks = u64::try_from(&reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?)?;
            let mut this = Self {
                reader,
                duration: ticks as f64 / 1e7,
                zero: 0.0,
                stored: (0, 0),
                shown: (0, 0),
                offset: (0, 0),
                stride: 0,
                turn: native.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0),
            };
            this.read_format()?;
            Ok(this)
        }
    }

    unsafe fn read_format(&mut self) -> windows::core::Result<()> {
        unsafe {
            let now = self.reader.GetCurrentMediaType(VIDEO)?;
            let size = now.GetUINT64(&MF_MT_FRAME_SIZE)?;
            self.stored = ((size >> 32) as u32, size as u32);
            self.stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(self.stored.0 as i32 * 4, |s| s as i32);
            (self.shown, self.offset) = (self.stored, (0, 0));
            // Decoders pad, 1080 rows to 1088 for one; the aperture is the part meant to be seen.
            let mut area = MFVideoArea::default();
            let bytes = std::slice::from_raw_parts_mut((&mut area as *mut MFVideoArea).cast::<u8>(), size_of::<MFVideoArea>());
            if now.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None).is_ok() {
                let (w, h) = (area.Area.cx.max(0) as u32, area.Area.cy.max(0) as u32);
                let (x, y) = (area.OffsetX.value.max(0) as u32, area.OffsetY.value.max(0) as u32);
                if w > 0 && h > 0 && x + w <= self.stored.0 && y + h <= self.stored.1 {
                    (self.shown, self.offset) = ((w, h), (x, y));
                }
            }
            Ok(())
        }
    }

    pub fn size(&self) -> (u32, u32) {
        if self.turn % 180 == 90 { (self.shown.1, self.shown.0) } else { self.shown }
    }

    /// Lands on the key frame at or before `time`.
    pub fn seek(&mut self, time: f64) -> Result<(), String> {
        let at = PROPVARIANT::from(((time.max(0.0) + self.zero) * 1e7) as i64);
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &at) }.map_err(|e| e.to_string())
    }

    pub fn next(&mut self) -> Result<Option<Frame>, String> {
        loop {
            let (mut flags, mut ticks, mut sample) = (0u32, 0i64, None);
            unsafe {
                self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut ticks), Some(&mut sample)).map_err(|e| e.to_string())?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.read_format().map_err(|e| e.to_string())?;
                }
            }
            if let Some(sample) = sample {
                return Ok(Some(Frame { time: ticks as f64 / 1e7 - self.zero, sample }));
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                return Ok(None);
            }
        }
    }

    pub fn pixels(&self, frame: &Frame) -> Result<Pixels, String> {
        let (w, h) = (self.shown.0 as usize, self.shown.1 as usize);
        let mut rgba = vec![255u8; w * h * 4];
        unsafe {
            let buffer = frame.sample.ConvertToContiguousBuffer().map_err(|e| e.to_string())?;
            let mut copy = |top: *const u8, pitch: isize| {
                for (y, row) in rgba.chunks_exact_mut(w * 4).enumerate() {
                    let src = top.offset((y + self.offset.1 as usize) as isize * pitch).add(self.offset.0 as usize * 4);
                    for (d, s) in row.chunks_exact_mut(4).zip(std::slice::from_raw_parts(src, w * 4).chunks_exact(4)) {
                        (d[0], d[1], d[2]) = (s[2], s[1], s[0]);
                    }
                }
            };
            let mut data = std::ptr::null_mut();
            if let Ok(flat) = buffer.cast::<IMF2DBuffer>() {
                let mut pitch = 0;
                flat.Lock2D(&mut data, &mut pitch).map_err(|e| e.to_string())?;
                copy(data, pitch as isize);
                let _ = flat.Unlock2D();
            } else {
                let mut len = 0;
                buffer.Lock(&mut data, None, Some(&mut len)).map_err(|e| e.to_string())?;
                let pitch = self.stride as isize;
                let rows = self.stored.1 as isize;
                let fits = (len as isize) >= pitch.abs() * rows;
                if fits {
                    copy(if pitch < 0 { data.offset(-pitch * (rows - 1)) } else { data }, pitch);
                }
                let _ = buffer.Unlock();
                if !fits {
                    return Err("Media Foundation".into());
                }
            }
        }
        let pixels = Pixels::new(w as u32, h as u32, rgba);
        Ok(match self.turn {
            90 => pixels.apply_orientation(6),
            180 => pixels.apply_orientation(3),
            270 => pixels.apply_orientation(8),
            _ => pixels,
        })
    }

    /// The frame on screen at `time`.
    pub fn frame_at(&mut self, time: f64) -> Result<Pixels, String> {
        self.seek(time)?;
        let mut held = self.next()?.ok_or("Media Foundation")?;
        while let Some(next) = self.next()? {
            if next.time > time + 1e-3 {
                break;
            }
            held = next;
        }
        self.pixels(&held)
    }

    /// Calls `each` with the frame on screen at `start + i / fps`, `count` times.
    pub fn sample(&mut self, start: f64, fps: u32, count: usize, mut each: impl FnMut(&Pixels) -> Result<(), String>) -> Result<(), String> {
        self.seek(start)?;
        let mut held = self.next()?.ok_or("Media Foundation")?;
        let mut ahead = self.next()?;
        let mut shown: Option<Pixels> = None;
        for i in 0..count {
            let at = start + i as f64 / fps as f64;
            while ahead.as_ref().is_some_and(|f| f.time <= at + 1e-3) {
                held = ahead.take().unwrap();
                ahead = self.next()?;
                shown = None;
            }
            if shown.is_none() {
                shown = Some(self.pixels(&held)?);
            }
            each(shown.as_ref().unwrap())?;
        }
        Ok(())
    }
}
