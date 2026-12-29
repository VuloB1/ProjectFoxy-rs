use crate::pixels::Pixels;
use gif::{DisposalMethod, Encoder, Frame, Repeat};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn media_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncodeOptions {
    /// "gif", "png" or "webp".
    pub format: &'static str,
    /// Times to play; 0 is forever.
    pub loops: u32,
    pub colors: usize,
    pub dither: bool,
    pub local_palette: bool,
    /// None keeps WebP lossless.
    pub webp_quality: Option<f32>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self { format: "gif", loops: 0, colors: 256, dither: true, local_palette: false, webp_quality: Some(80.0) }
    }
}

/// Palette size that goes with a compression level of 0..100.
pub fn gif_colors(compression: f64) -> usize {
    (256.0 * (16.0f64 / 256.0).powf((compression / 100.0).clamp(0.0, 1.0))).round() as usize
}

pub fn encode_animation(frames: &[Arc<Pixels>], delays_ms: &[u32], opts: &EncodeOptions) -> Result<Vec<u8>, String> {
    let first = frames.first().ok_or("No hay fotogramas")?;
    if frames.iter().any(|f| (f.width, f.height) != (first.width, first.height)) {
        return Err("Los fotogramas no miden lo mismo".into());
    }
    let delays: Vec<u32> = (0..frames.len()).map(|i| delays_ms.get(i).copied().unwrap_or(100).max(20)).collect();
    match opts.format {
        "png" => encode_apng(frames, &delays, opts.loops),
        "webp" => encode_webp(frames, &delays, opts),
        _ => encode_gif(frames, &delays, opts),
    }
}

/// Median cut over a 15-bit histogram.
fn median_cut(samples: &[[u8; 3]], colors: usize) -> Vec<[u8; 3]> {
    let mut hist = vec![(0u32, [0u64; 3]); 32768];
    for s in samples {
        let k = ((s[0] as usize >> 3) << 10) | ((s[1] as usize >> 3) << 5) | (s[2] as usize >> 3);
        hist[k].0 += 1;
        for c in 0..3 {
            hist[k].1[c] += s[c] as u64;
        }
    }
    let bins: Vec<([u8; 3], u32)> = hist
        .iter()
        .filter(|h| h.0 > 0)
        .map(|(n, sum)| (sum.map(|v| (v / *n as u64) as u8), *n))
        .collect();
    if bins.is_empty() {
        return vec![[0, 0, 0]];
    }
    let mut boxes = vec![bins];
    while boxes.len() < colors {
        let mut best: Option<(f64, usize, usize, u64)> = None;
        for (i, b) in boxes.iter().enumerate().filter(|(_, b)| b.len() > 1) {
            let (mut lo, mut hi, mut weight) = ([255u8; 3], [0u8; 3], 0u64);
            for (c, n) in b {
                weight += *n as u64;
                for k in 0..3 {
                    lo[k] = lo[k].min(c[k]);
                    hi[k] = hi[k].max(c[k]);
                }
            }
            let axis = (0..3).max_by_key(|&k| hi[k] - lo[k]).unwrap_or(0);
            let score = (hi[axis] - lo[axis]) as f64 * (weight as f64).sqrt();
            if best.is_none_or(|(s, ..)| score > s) {
                best = Some((score, i, axis, weight));
            }
        }
        let Some((_, i, axis, weight)) = best else { break };
        let b = &mut boxes[i];
        b.sort_unstable_by_key(|(c, _)| c[axis]);
        let mut seen = 0u64;
        let mut cut = b.len() / 2;
        for (j, (_, n)) in b.iter().enumerate() {
            seen += *n as u64;
            if seen * 2 >= weight {
                cut = (j + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(cut);
        boxes.push(rest);
    }
    boxes
        .iter()
        .map(|b| {
            let total: u64 = b.iter().map(|(_, n)| *n as u64).sum();
            [0, 1, 2].map(|k| (b.iter().map(|(c, n)| c[k] as u64 * *n as u64).sum::<u64>() / total) as u8)
        })
        .collect()
}

fn sample_colors(frames: &[Arc<Pixels>], budget: usize) -> Vec<[u8; 3]> {
    let total: usize = frames.iter().map(|f| f.rgba.len() / 4).sum();
    let step = (total / budget).max(1) | 1;
    frames
        .iter()
        .flat_map(|f| f.rgba.chunks_exact(4).step_by(step))
        .filter(|p| p[3] >= 128)
        .map(|p| [p[0], p[1], p[2]])
        .collect()
}

fn index_frame(frame: &Pixels, palette: &[[u8; 3]], transparent: u8, dither: bool) -> Vec<u8> {
    let mut cache = vec![u16::MAX; 32768];
    let mut nearest = |c: [i32; 3]| -> u8 {
        let k = (((c[0] >> 3) << 10) | ((c[1] >> 3) << 5) | (c[2] >> 3)) as usize;
        if cache[k] == u16::MAX {
            let q = c.map(|v| (v & !7) | 4);
            cache[k] = (0..palette.len())
                .min_by_key(|&i| (0..3).map(|j| (palette[i][j] as i32 - q[j]).pow(2)).sum::<i32>())
                .unwrap_or(0) as u16;
        }
        cache[k] as u8
    };
    let w = frame.width as usize;
    let mut out = Vec::with_capacity(frame.rgba.len() / 4);
    let (mut row, mut next) = (vec![[0i32; 3]; w + 2], vec![[0i32; 3]; w + 2]);
    for line in frame.rgba.chunks_exact(w * 4) {
        for (x, p) in line.chunks_exact(4).enumerate() {
            if p[3] < 128 {
                out.push(transparent);
                continue;
            }
            let mut c = [p[0] as i32, p[1] as i32, p[2] as i32];
            if dither {
                for k in 0..3 {
                    c[k] = (c[k] + row[x + 1][k] / 16).clamp(0, 255);
                }
            }
            let i = nearest(c);
            out.push(i);
            if dither {
                for k in 0..3 {
                    let e = (c[k] - palette[i as usize][k] as i32).clamp(-64, 64);
                    row[x + 2][k] += e * 7;
                    next[x][k] += e * 3;
                    next[x + 1][k] += e * 5;
                    next[x + 2][k] += e;
                }
            }
        }
        if dither {
            std::mem::swap(&mut row, &mut next);
            next.fill([0; 3]);
        }
    }
    out
}

fn encode_gif(frames: &[Arc<Pixels>], delays: &[u32], opts: &EncodeOptions) -> Result<Vec<u8>, String> {
    let (w, h) = (frames[0].width as u16, frames[0].height as u16);
    let clear = frames.iter().any(|f| f.rgba.chunks_exact(4).any(|p| p[3] < 128));
    let colors = opts.colors.clamp(2, 256) - clear as usize;
    let table = |palette: &[[u8; 3]]| {
        let mut t: Vec<u8> = palette.iter().flatten().copied().collect();
        if clear {
            t.extend([0, 0, 0]);
        }
        t
    };
    let shared = if opts.local_palette { Vec::new() } else { median_cut(&sample_colors(frames, 200_000), colors) };
    let mut encoder = Encoder::new(Vec::new(), w, h, &table(&shared)).map_err(|e| e.to_string())?;
    match opts.loops {
        0 => encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?,
        1 => {}
        n => encoder.set_repeat(Repeat::Finite((n - 1).min(65535) as u16)).map_err(|e| e.to_string())?,
    }
    let encoded: Vec<Frame> = frames
        .par_iter()
        .zip(delays)
        .map(|(f, &ms)| {
            let own;
            let palette = if opts.local_palette {
                own = median_cut(&sample_colors(std::slice::from_ref(f), 60_000), colors);
                &own
            } else {
                &shared
            };
            let key = palette.len() as u8;
            let mut frame = Frame {
                width: w,
                height: h,
                delay: ((ms + 5) / 10).clamp(2, 65535) as u16,
                dispose: if clear { DisposalMethod::Background } else { DisposalMethod::Keep },
                transparent: clear.then_some(key),
                palette: opts.local_palette.then(|| table(palette)),
                buffer: index_frame(f, palette, key, opts.dither).into(),
                ..Frame::default()
            };
            frame.make_lzw_pre_encoded();
            frame
        })
        .collect();
    for frame in &encoded {
        encoder.write_lzw_pre_encoded_frame(frame).map_err(|e| e.to_string())?;
    }
    encoder.into_inner().map_err(|e| e.to_string())
}

fn encode_apng(frames: &[Arc<Pixels>], delays: &[u32], loops: u32) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, frames[0].width, frames[0].height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_animated(frames.len() as u32, loops).map_err(|e| e.to_string())?;
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    for (frame, &ms) in frames.iter().zip(delays) {
        writer.set_frame_delay(ms.min(65535) as u16, 1000).map_err(|e| e.to_string())?;
        writer.write_image_data(&frame.rgba).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub(crate) fn webp_still(frame: &Pixels, lib: Option<&libloading::Library>, quality: Option<f32>) -> Result<Vec<u8>, String> {
    if let (Some(lib), Some(q)) = (lib, quality) {
        type Encode = unsafe extern "C" fn(*const u8, i32, i32, i32, f32, *mut *mut u8) -> usize;
        unsafe {
            let encode: libloading::Symbol<Encode> = lib.get(b"WebPEncodeRGBA").map_err(|e| e.to_string())?;
            let free: libloading::Symbol<unsafe extern "C" fn(*mut u8)> = lib.get(b"WebPFree").map_err(|e| e.to_string())?;
            let mut out = std::ptr::null_mut();
            let (w, h) = (frame.width as i32, frame.height as i32);
            let len = encode(frame.rgba.as_ptr(), w, h, w * 4, q, &mut out);
            if len == 0 || out.is_null() {
                return Err("No se pudo comprimir un fotograma WebP".into());
            }
            let bytes = std::slice::from_raw_parts(out, len).to_vec();
            free(out);
            return Ok(bytes);
        }
    }
    let mut bytes = Vec::new();
    frame.to_rgba_image().write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::WebP).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn u24(v: u32) -> [u8; 3] {
    [v as u8, (v >> 8) as u8, (v >> 16) as u8]
}

fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend(tag);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}

/// Wraps a still in an extended WebP container that carries a colour profile.
pub(crate) fn webp_with_icc(still: &[u8], width: u32, height: u32, icc: &[u8]) -> Vec<u8> {
    let (mut flags, mut rest) = (0x20u8, &still[12..]);
    match &rest[..4] {
        b"VP8X" => (flags, rest) = (flags | rest[8], &rest[18..]),
        // Bit 28 of the lossless header says alpha is used.
        b"VP8L" if rest[12] & 0x10 != 0 => flags |= 0x10,
        _ => {}
    }
    let mut body = b"WEBP".to_vec();
    chunk(&mut body, b"VP8X", &[&[flags, 0, 0, 0][..], &u24(width - 1), &u24(height - 1)].concat());
    chunk(&mut body, b"ICCP", icc);
    body.extend(rest);
    let mut out = Vec::with_capacity(body.len() + 8);
    chunk(&mut out, b"RIFF", &body);
    out
}

/// Muxes independently encoded stills into an animated WebP container.
fn encode_webp(frames: &[Arc<Pixels>], delays: &[u32], opts: &EncodeOptions) -> Result<Vec<u8>, String> {
    let lib = crate::native::load_lib(&["libwebp.dll"]);
    let stills: Vec<Vec<u8>> = frames.par_iter().map(|f| webp_still(f, lib.as_ref(), opts.webp_quality)).collect::<Result<_, _>>()?;
    if stills.len() == 1 {
        return Ok(stills.into_iter().next().unwrap_or_default());
    }
    let size = [u24(frames[0].width - 1), u24(frames[0].height - 1)].concat();
    let mut body = b"WEBP".to_vec();
    chunk(&mut body, b"VP8X", &[&[0x12, 0, 0, 0][..], &size].concat());
    let loops = (opts.loops.min(65535) as u16).to_le_bytes();
    chunk(&mut body, b"ANIM", &[0, 0, 0, 0, loops[0], loops[1]]);
    for (still, &ms) in stills.iter().zip(delays) {
        // Offsets 0,0; flag 2 replaces the canvas instead of blending over it.
        let mut frame = [&[0u8; 6][..], &size, &u24(ms), &[2]].concat();
        let mut at = 12;
        while at + 8 <= still.len() {
            let len = u32::from_le_bytes([still[at + 4], still[at + 5], still[at + 6], still[at + 7]]) as usize;
            let end = (at + 8 + len + len % 2).min(still.len());
            if matches!(&still[at..at + 4], b"ALPH" | b"VP8 " | b"VP8L") {
                frame.extend(&still[at..end]);
            }
            at = end;
        }
        chunk(&mut body, b"ANMF", &frame);
    }
    let mut out = Vec::with_capacity(body.len() + 8);
    chunk(&mut out, b"RIFF", &body);
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct VideoGifOpts {
    pub fps: u32,
    pub width: u32,
    pub start: f64,
    pub duration: f64,
    pub crop_x: f64,
    pub crop_y: f64,
    pub crop_w: f64,
    pub crop_h: f64,
    pub segments: Vec<(f64, f64)>,
}

impl Default for VideoGifOpts {
    fn default() -> Self {
        Self {
            fps: 10,
            width: 480,
            start: 0.0,
            duration: 30.0,
            crop_x: 0.0,
            crop_y: 0.0,
            crop_w: 1.0,
            crop_h: 1.0,
            segments: Vec::new(),
        }
    }
}

pub fn kept_video_segments(start: f64, end: f64, cuts: &[f64], removed: &[f64]) -> Vec<(f64, f64)> {
    let mut points = vec![start];
    let mut cuts = cuts.to_vec();
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    for cut in cuts {
        if cut > start + 0.2 && cut < end - 0.2 && cut > points.last().copied().unwrap_or(start) + 0.2 {
            points.push(cut);
        }
    }
    points.push(end);
    points
        .windows(2)
        .filter(|w| w[1] - w[0] >= 0.2 && !removed.iter().any(|r| (r - w[0]).abs() < 0.05))
        .map(|w| (w[0], w[1]))
        .collect()
}

/// The frame at `time`, reduced to 960 px, and the real size of the video.
pub fn video_frame_at(video: &Path, time: f64) -> Result<(Pixels, (u32, u32)), String> {
    if let Ok(mut reader) = crate::video::Reader::open(video)
        && let Ok(frame) = reader.frame_at(time)
    {
        return Ok((frame.resized_max(960), reader.size()));
    }
    let out = media_command("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{:.3}", time.max(0.0)), "-i", &video.to_string_lossy()])
        .args(["-frames:v", "1", "-c:v", "bmp", "-f", "image2pipe", "-"])
        .output()
        .map_err(|_| "ffmpeg no está en el PATH".to_string())?;
    let img = image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Bmp).map_err(|_| "ffmpeg no pudo leer el fotograma".to_string())?;
    let size = (img.width(), img.height());
    let img = if size.0.max(size.1) > 960 { img.thumbnail(960, 960) } else { img };
    Ok((Pixels::from_rgba_image(img.into_rgba8()), size))
}

pub fn video_duration(video: &Path) -> Result<f64, String> {
    if let Ok(reader) = crate::video::Reader::open(video) {
        return Ok(reader.duration);
    }
    let out = media_command("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            &video.to_string_lossy(),
        ])
        .output()
        .map_err(|_| "ffprobe no está en el PATH".to_string())?;
    if !out.status.success() {
        return Err("ffprobe no pudo leer el vídeo".into());
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .map_err(|_| "ffprobe no devolvió la duración".into())
}

fn video_filter(opts: &VideoGifOpts) -> String {
    let fps = opts.fps.clamp(5, 20);
    let width = opts.width.clamp(16, 4096);
    let x = opts.crop_x.clamp(0.0, 0.95);
    let y = opts.crop_y.clamp(0.0, 0.95);
    let w = opts.crop_w.clamp(0.05, 1.0 - x);
    let h = opts.crop_h.clamp(0.05, 1.0 - y);
    if (x, y, w, h) == (0.0, 0.0, 1.0, 1.0) {
        format!("fps={fps},scale={width}:-1:flags=lanczos")
    } else {
        format!("crop=iw*{w}:ih*{h}:iw*{x}:ih*{y},fps={fps},scale={width}:-1:flags=lanczos")
    }
}

pub const MAX_FRAMES: usize = 600;

pub fn video_frame_count(segments: &[(f64, f64)], fps: u32) -> usize {
    segments.iter().map(|(a, b)| ((b - a) * fps as f64).round().max(1.0) as usize).sum()
}

fn extract_native(reader: &mut crate::video::Reader, dest_dir: &Path, opts: &VideoGifOpts, start: f64, duration: f64, limit: usize, cancel: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let fps = opts.fps.clamp(5, 20);
    let width = opts.width.clamp(16, 4096);
    let x = opts.crop_x.clamp(0.0, 0.95);
    let y = opts.crop_y.clamp(0.0, 0.95);
    let (w, h) = (opts.crop_w.clamp(0.05, 1.0 - x), opts.crop_h.clamp(0.05, 1.0 - y));
    let left = (reader.duration - start).max(0.0);
    let span = if duration > 0.0 { duration.min(left) } else { left };
    let count = video_frame_count(&[(0.0, span)], fps).min(limit);
    let mut frames = Vec::with_capacity(count);
    reader.sample(start, fps, count, |frame| {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelado".into());
        }
        let part = frame.crop_norm(x as f32, y as f32, w as f32, h as f32);
        let height = ((width as f64 * part.height as f64 / part.width as f64).round() as u32).max(1);
        let small = image::imageops::resize(&part.to_rgba_image(), width, height, image::imageops::FilterType::Lanczos3);
        let path = dest_dir.join(format!("frame_{:04}.png", frames.len() + 1));
        let mut png = Vec::new();
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
            .write_image(&small, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        std::fs::write(&path, png).map_err(|e| e.to_string())?;
        frames.push(path);
        Ok(())
    })?;
    Ok(frames)
}

fn extract_frames(video: &Path, dest_dir: &Path, opts: &VideoGifOpts, start: f64, duration: f64, limit: usize, cancel: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    if let Ok(mut reader) = crate::video::Reader::open(video) {
        return extract_native(&mut reader, dest_dir, opts, start, duration, limit, cancel);
    }
    let pattern = dest_dir.join("frame_%04d.png");
    let mut cmd = media_command("ffmpeg");
    cmd.arg("-y");
    if start > 0.0 {
        cmd.args(["-ss", &format!("{:.3}", start.max(0.0))]);
    }
    cmd.args(["-i", &video.to_string_lossy()]);
    if duration > 0.0 {
        cmd.args(["-t", &format!("{:.3}", duration)]);
    }
    cmd.args(["-vf", &video_filter(opts), "-frames:v", &limit.to_string(), &pattern.to_string_lossy()]);
    let mut child = cmd
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "ffmpeg no está en el PATH".to_string())?;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelado".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    };
    if !status.success() {
        return Err("ffmpeg no pudo sacar los fotogramas".into());
    }
    let mut frames: Vec<PathBuf> = std::fs::read_dir(dest_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
        .collect();
    frames.sort();
    if frames.is_empty() {
        Err("El vídeo no dejó fotogramas".into())
    } else {
        Ok(frames)
    }
}

/// Writes the frames as PNG files into `dest_dir`; the files present there show the progress.
pub fn video_to_frames(video: &Path, dest_dir: &Path, opts: &VideoGifOpts, cancel: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    if opts.segments.is_empty() {
        return extract_frames(video, dest_dir, opts, opts.start, opts.duration, MAX_FRAMES, cancel);
    }
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let mut frames = Vec::new();
    let mut index = 1u32;
    for (i, (from, to)) in opts.segments.iter().enumerate() {
        if frames.len() >= MAX_FRAMES {
            break;
        }
        let piece = dest_dir.join(format!("piece{i}"));
        let extracted = extract_frames(video, &piece, opts, *from, (to - from).max(0.2), MAX_FRAMES - frames.len(), cancel)?;
        for src in extracted {
            let dest = dest_dir.join(format!("frame_{index:04}.png"));
            std::fs::rename(&src, &dest).or_else(|_| std::fs::copy(&src, &dest).map(|_| ())).map_err(|e| e.to_string())?;
            frames.push(dest);
            index += 1;
        }
        let _ = std::fs::remove_dir_all(&piece);
    }
    if frames.is_empty() {
        Err("El vídeo no dejó fotogramas".into())
    } else {
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_keeps_frames_and_delays() {
        let a = Arc::new(Pixels::new(16, 16, [255, 255, 255, 255].repeat(256)));
        let mut b = Pixels::new(16, 16, [255, 0, 0, 255].repeat(256));
        b.rgba[..4].fill(0);
        let frames = [a, Arc::new(b)];
        let dir = tempfile::tempdir().unwrap();
        let base = EncodeOptions { loops: 2, ..Default::default() };
        for opts in [
            EncodeOptions { format: "gif", ..base },
            EncodeOptions { format: "gif", local_palette: true, colors: gif_colors(80.0), dither: false, ..base },
            EncodeOptions { format: "png", ..base },
            EncodeOptions { format: "webp", ..base },
            EncodeOptions { format: "webp", webp_quality: None, ..base },
        ] {
            let out = dir.path().join(format!("anim.{}", opts.format));
            std::fs::write(&out, encode_animation(&frames, &[80, 300], &opts).unwrap()).unwrap();
            let doc = crate::decode::decode_path(&out, None).unwrap();
            assert_eq!(doc.animation_delays_ms, vec![80, 300], "{opts:?}");
            let px = doc.animation_frames[1].pixel(8, 8);
            assert!(px[0] > 200 && px[1] < 50, "{opts:?} {px:?}");
            assert!(doc.animation_frames[1].pixel(0, 0)[3] < 50, "{opts:?}");
        }
    }

    #[test]
    fn video_filter_crops_before_scale() {
        let opts = VideoGifOpts {
            fps: 10,
            width: 320,
            crop_x: 0.1,
            crop_y: 0.2,
            crop_w: 0.5,
            crop_h: 0.4,
            ..VideoGifOpts::default()
        };
        let filter = video_filter(&opts);
        assert!(filter.starts_with("crop="));
        assert!(filter.contains("fps=10"));
        assert!(filter.contains("scale=320"));
    }

    #[test]
    fn video_fixture_yields_frames() {
        let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/video_20frames_10fps.mp4");
        if crate::video::Reader::open(&video).is_err() && media_command("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let frames = video_to_frames(
            &video,
            dir.path(),
            &VideoGifOpts {
                fps: 10,
                width: 64,
                start: 0.0,
                duration: 1.0,
                crop_x: 0.0,
                crop_y: 0.0,
                crop_w: 1.0,
                crop_h: 1.0,
                segments: Vec::new(),
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(frames.len(), 10);
        assert!(video_duration(&video).unwrap() > 0.5);
        let (frame, size) = video_frame_at(&video, 0.4).unwrap();
        assert_eq!((frame.width, frame.height), (64, 48));
        assert_eq!(size, (64, 48));
    }

    #[test]
    fn kept_segments_drop_a_removed_piece() {
        let kept = kept_video_segments(0.0, 2.0, &[1.0], &[1.0]);
        assert_eq!(kept, vec![(0.0, 1.0)]);
    }
}
