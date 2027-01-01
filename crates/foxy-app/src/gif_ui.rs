use super::ui::*;
use super::*;
use foxy_core::Pixels as Px;
use foxy_core::anim::{EncodeOptions, MAX_FRAMES, VideoGifOpts, encode_animation, gif_colors, kept_video_segments, video_duration, video_frame_at, video_frame_count, video_to_frames};
use foxy_core::compose::{FrameStyle, Settings, Step, TRANSITIONS, build_plan, effect_usable, render_plan};
use foxy_core::effects::presets;
use gpui::{AnyElement, Div};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const FORMATS: [(&str, &str); 3] = [("GIF", "gif"), ("APNG", "png"), ("WebP", "webp")];
pub const VIDEOS: [&str; 8] = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "ogv", "wmv"];
const ASPECTS: [(&str, f32); 7] = [("Todo", 0.0), ("1:1", 1.0), ("16:9", 16.0 / 9.0), ("4:3", 4.0 / 3.0), ("3:4", 0.75), ("9:16", 9.0 / 16.0), ("Libre", -1.0)];
const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const LOOPS: [u32; 6] = [0, 1, 2, 3, 5, 10];
const SKIPS: [usize; 5] = [1, 2, 3, 4, 6];

type Frame4 = Arc<Cell<(f32, f32, f32, f32)>>;

fn frame4() -> Frame4 {
    Arc::new(Cell::new((0.0, 0.0, 1.0, 1.0)))
}

pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEOS.contains(&e.to_ascii_lowercase().as_str()))
}

fn seconds(ms: u32) -> String {
    if ms < 10000 { format!("{:.1} s", ms as f64 / 1000.0) } else { format!("{:.0} s", ms as f64 / 1000.0) }
}

fn clock(t: f64) -> String {
    let tenths = (t.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02},{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

fn secs(t: f64) -> String {
    format!("{t:.1} s").replace('.', ",")
}

fn fit_box(aspect: f32, w: f32, h: f32) -> (f32, f32) {
    let bw = w.min(h * aspect).max(20.0);
    (bw, bw / aspect)
}

fn side(v: f64) -> u32 {
    (v.round() as u32).clamp(16, 4096)
}

/// Crop frame in fractions of the picture.
struct CropBox {
    rect: [f32; 4],
    aspect: usize,
    source: f32,
    frame: Frame4,
    /// Corner being dragged (None moves) and the grab offset.
    drag: Option<(Option<(bool, bool)>, f32, f32)>,
}

impl CropBox {
    fn new(rect: [f32; 4], source: f32) -> Self {
        Self { rect, aspect: if rect == WHOLE { 0 } else { 6 }, source, frame: frame4(), drag: None }
    }

    /// Width over height in fractions, when locked.
    fn ratio(&self) -> Option<f32> {
        let a = ASPECTS[self.aspect].1;
        (a > 0.0).then(|| a / self.source)
    }

    fn set_aspect(&mut self, i: usize) {
        self.aspect = i;
        if i == 0 {
            self.rect = WHOLE;
        } else if let Some(k) = self.ratio() {
            let (w, h) = if k <= 1.0 { (k, 1.0) } else { (1.0, 1.0 / k) };
            self.rect = [(1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h];
        } else if self.rect == WHOLE {
            self.rect = [0.1, 0.1, 0.8, 0.8];
        }
    }

    fn local(&self, pos: Point<GpuiPixels>) -> (f32, f32) {
        let (bx, by, bw, bh) = self.frame.get();
        let (x, y) = xy(pos);
        ((x - bx) / bw, (y - by) / bh)
    }

    fn press(&mut self, pos: Point<GpuiPixels>) {
        if self.aspect == 0 {
            return;
        }
        let (x, y) = self.local(pos);
        let (_, _, bw, bh) = self.frame.get();
        let [cx, cy, cw, ch] = self.rect;
        for (right, bottom) in [(false, false), (true, false), (true, true), (false, true)] {
            let (hx, hy) = (if right { cx + cw } else { cx }, if bottom { cy + ch } else { cy });
            if ((x - hx) * bw).abs() < 14.0 && ((y - hy) * bh).abs() < 14.0 {
                self.drag = Some((Some((right, bottom)), 0.0, 0.0));
                return;
            }
        }
        if x >= cx && x <= cx + cw && y >= cy && y <= cy + ch {
            self.drag = Some((None, x - cx, y - cy));
        }
    }

    fn pull(&mut self, pos: Point<GpuiPixels>) -> bool {
        let Some((corner, ox, oy)) = self.drag else { return false };
        let (x, y) = self.local(pos);
        let [cx, cy, cw, ch] = self.rect;
        let Some((right, bottom)) = corner else {
            self.rect[0] = (x - ox).clamp(0.0, (1.0 - cw).max(0.0));
            self.rect[1] = (y - oy).clamp(0.0, (1.0 - ch).max(0.0));
            return true;
        };
        let (ax, ay) = (if right { cx } else { cx + cw }, if bottom { cy } else { cy + ch });
        let (maxw, maxh) = (if right { 1.0 - ax } else { ax }, if bottom { 1.0 - ay } else { ay });
        let mut w = (if right { x - ax } else { ax - x }).min(maxw).max(0.05f32.min(maxw));
        let mut h = (if bottom { y - ay } else { ay - y }).min(maxh).max(0.05f32.min(maxh));
        if let Some(k) = self.ratio() {
            w = w.max(h * k).min(maxw).min(maxh * k);
            h = w / k;
        }
        self.rect = [if right { ax } else { ax - w }, if bottom { ay } else { ay - h }, w, h];
        true
    }
}

#[derive(Clone)]
struct Entry {
    name: String,
    pixels: Arc<Px>,
    thumb: Arc<RenderImage>,
    hold: u32,
}

impl Entry {
    fn new(name: String, pixels: Px, hold: u32, cap: u32) -> Self {
        let pixels = if pixels.width.max(pixels.height) > cap { pixels.resized_max(cap) } else { pixels };
        Self { name, thumb: rgba_to_render(&pixels.resized_max(160)), pixels: Arc::new(pixels), hold }
    }
}

fn load_entries(paths: Vec<PathBuf>, hold: u32, room: usize) -> Vec<Entry> {
    let cap = if paths.len() > 60 { 800 } else { 1280 };
    let mut out = Vec::new();
    for path in paths {
        if out.len() >= room {
            break;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let animated = matches!(ext.as_str(), "gif" | "png" | "webp");
        let Ok(doc) = decode_path(&path, (!animated).then_some(cap)) else { continue };
        let name = file_name(&path);
        if doc.is_animated() {
            let cap = if doc.animation_frames.len() > 60 { 800 } else { cap };
            for (i, (f, ms)) in doc.animation_frames.into_iter().zip(doc.animation_delays_ms).enumerate().take(room - out.len()) {
                out.push(Entry::new(format!("{name} #{}", i + 1), f, ms, cap));
            }
        } else {
            out.push(Entry::new(name, doc.pixels, hold, cap));
        }
    }
    out
}

struct Job {
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    total: usize,
}

impl Job {
    fn new(total: usize) -> Self {
        Self { done: Arc::default(), cancel: Arc::default(), total }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Cursor,
    Start,
    End,
}

struct Video {
    path: PathBuf,
    id: u64,
    len: f64,
    size: (u32, u32),
    preview: Option<Arc<RenderImage>>,
    failed: bool,
    read_failed: bool,
    start: f64,
    end: f64,
    cursor: f64,
    seeking: bool,
    seek_again: bool,
    cuts: Vec<f64>,
    removed: Vec<f64>,
    fps: u32,
    width: Option<u32>,
    crop: CropBox,
    timeline: Frame4,
    grab: Option<Grab>,
    job: Option<(Job, PathBuf)>,
}

impl Video {
    fn pieces(&self) -> Vec<(f64, f64)> {
        kept_video_segments(self.start, self.end, &self.cuts, &[])
    }
    fn kept(&self) -> Vec<(f64, f64)> {
        kept_video_segments(self.start, self.end, &self.cuts, &self.removed)
    }
    fn is_removed(&self, from: f64) -> bool {
        self.removed.iter().any(|r| (r - from).abs() < 0.05)
    }
    fn crop_px(&self) -> (u32, u32) {
        (((self.crop.rect[2] * self.size.0 as f32).round() as u32).max(2), ((self.crop.rect[3] * self.size.1 as f32).round() as u32).max(2))
    }
    fn out_size(&self) -> (u32, u32) {
        let (cw, ch) = self.crop_px();
        let w = self.width.unwrap_or(cw.clamp(16, 480));
        (w, ((w as f64 * ch as f64 / cw as f64).round() as u32).max(2))
    }
    fn time_at(&self, pos: Point<GpuiPixels>) -> f64 {
        let (x, _, w, _) = self.timeline.get();
        ((xy(pos).0 - x) / w).clamp(0.0, 1.0) as f64 * self.len
    }
    fn drag(&mut self, pos: Point<GpuiPixels>) -> bool {
        let Some(grab) = self.grab else { return self.crop.pull(pos) };
        let t = self.time_at(pos);
        let t = match grab {
            Grab::Cursor => t,
            Grab::Start => {
                let old = self.start;
                self.start = t.min(self.end - 0.2).max(0.0);
                for r in &mut self.removed {
                    if (*r - old).abs() < 0.05 {
                        *r = self.start;
                    }
                }
                self.start
            }
            Grab::End => {
                self.end = t.max(self.start + 0.2).min(self.len);
                self.end
            }
        };
        self.cursor = t.min((self.len - 0.06).max(0.0));
        true
    }
}

fn count_pngs(dir: &Path) -> usize {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { count_pngs(&e.path()) } else { 1 }).sum()
}

pub struct GifStudio {
    entries: Vec<Entry>,
    opts: Settings,
    enc: EncodeOptions,
    compression: f64,
    webp_quality: f32,
    lossless: bool,
    hold: u32,
    lock: bool,
    auto_size: bool,
    selected: usize,
    plan: Vec<Step>,
    frames: Vec<Arc<RenderImage>>,
    at: usize,
    playing: bool,
    ticking: bool,
    stale: bool,
    rendering: bool,
    loading: usize,
    crop: Option<(CropBox, Arc<RenderImage>)>,
    video: Option<Video>,
    confirm_clear: bool,
    export: Option<Job>,
    estimate: Option<u64>,
    estimating: bool,
    result: String,
    saved: Option<PathBuf>,
    trash: Vec<Arc<RenderImage>>,
    pub dirty: bool,
    estimate_at: Option<Instant>,
    estimate_armed: bool,
}

impl Default for GifStudio {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            opts: Settings::default(),
            enc: EncodeOptions::default(),
            compression: 0.0,
            webp_quality: 80.0,
            lossless: false,
            hold: 100,
            lock: true,
            auto_size: true,
            selected: 0,
            plan: Vec::new(),
            frames: Vec::new(),
            at: 0,
            playing: true,
            ticking: false,
            stale: false,
            rendering: false,
            loading: 0,
            crop: None,
            video: None,
            confirm_clear: false,
            export: None,
            estimate: None,
            estimating: false,
            result: String::new(),
            saved: None,
            trash: Vec::new(),
            dirty: false,
            estimate_at: None,
            estimate_armed: false,
        }
    }
}

impl GifStudio {
    pub fn release(&mut self, retired: &mut Vec<Arc<RenderImage>>) {
        retired.extend(self.frames.drain(..));
        retired.extend(self.trash.drain(..));
        if let Some((_, image)) = self.crop.take() {
            retired.push(image);
        }
        retired.extend(self.entries.drain(..).map(|entry| entry.thumb));
        *self = Self::default();
    }

    pub fn has_work(&self) -> bool {
        self.dirty && !self.entries.is_empty()
    }

    fn touch(&mut self) {
        self.stale = true;
        self.estimate = None;
        self.dirty = !self.entries.is_empty();
        self.estimate_at = Some(Instant::now());
        self.estimate_armed = false;
    }

    fn edit(&mut self) -> &mut Settings {
        self.touch();
        &mut self.opts
    }

    fn enc(&mut self) -> &mut EncodeOptions {
        self.touch();
        &mut self.enc
    }

    pub fn text_mut(&mut self) -> &mut String {
        &mut self.edit().style.text
    }

    fn aspect(&self) -> f64 {
        let Some(e) = self.entries.first() else { return 4.0 / 3.0 };
        let c = self.opts.crop;
        (e.pixels.width as f64 * c[2] as f64) / (e.pixels.height as f64 * c[3] as f64)
    }

    fn size_from_first(&mut self, long: u32) {
        let a = self.aspect();
        let o = self.edit();
        (o.width, o.height) = if a >= 1.0 { (long, side(long as f64 / a)) } else { (side(long as f64 * a), long) };
    }

    fn set_size(&mut self, width: bool, v: f64) {
        let (a, lock) = (self.aspect(), self.lock);
        self.auto_size = false;
        let o = self.edit();
        if width {
            o.width = side(v);
            if lock {
                o.height = side(v / a);
            }
        } else {
            o.height = side(v);
            if lock {
                o.width = side(v * a);
            }
        }
    }

    fn set_crop(&mut self, rect: [f32; 4]) {
        self.edit().crop = rect;
        if self.auto_size {
            self.size_from_first(self.opts.width.max(self.opts.height));
        } else if self.lock {
            self.opts.height = side(self.opts.width as f64 / self.aspect());
        }
    }

    fn set_hold(&mut self, ms: u32) {
        self.hold = ms;
        self.entries.iter_mut().for_each(|e| e.hold = ms);
        self.touch();
    }

    fn add(&mut self, mut new: Vec<Entry>, from_video: bool) {
        new.truncate(MAX_FRAMES - self.entries.len().min(MAX_FRAMES));
        let Some(first) = new.first() else { return };
        let long = first.pixels.width.max(first.pixels.height);
        let empty = self.entries.is_empty();
        self.entries.extend(new);
        if empty && from_video {
            self.size_from_first(long);
            self.auto_size = false;
        } else if self.auto_size {
            self.size_from_first(640);
        }
        self.touch();
    }

    fn sources(&self) -> Vec<Arc<Px>> {
        self.entries.iter().map(|e| e.pixels.clone()).collect()
    }

    fn make_plan(&self) -> Vec<Step> {
        build_plan(&self.entries.iter().map(|e| e.hold).collect::<Vec<_>>(), &self.opts)
    }

    fn encode_options(&self) -> EncodeOptions {
        EncodeOptions { webp_quality: (!self.lossless).then_some(self.webp_quality), ..self.enc }
    }

    fn select(&mut self, i: usize) {
        self.selected = i;
        if let Some(k) = self.plan.iter().position(|s| s.a == i && s.is_still()) {
            self.at = k;
            self.playing = false;
        }
    }

    fn act(&mut self, i: usize, what: usize) {
        let n = self.entries.len();
        if i >= n {
            return;
        }
        match what {
            0 if i > 0 => {
                self.entries.swap(i, i - 1);
                self.selected = i - 1;
            }
            1 if i + 1 < n => {
                self.entries.swap(i, i + 1);
                self.selected = i + 1;
            }
            2 if n < MAX_FRAMES => self.entries.insert(i + 1, self.entries[i].clone()),
            3 => {
                let gone = self.entries.remove(i);
                if !self.entries.iter().any(|e| Arc::ptr_eq(&e.thumb, &gone.thumb)) {
                    self.trash.push(gone.thumb);
                }
                self.selected = self.selected.min(self.entries.len().saturating_sub(1));
            }
            _ => return,
        }
        self.touch();
    }

    fn end_crop(&mut self) -> Option<[f32; 4]> {
        let (c, image) = self.crop.take()?;
        self.trash.push(image);
        Some(c.rect)
    }

    fn close_video(&mut self) {
        if let Some(v) = self.video.take() {
            self.trash.extend(v.preview);
            if let Some((job, _)) = v.job {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    fn crop_mut(&mut self) -> Option<&mut CropBox> {
        match &mut self.video {
            Some(v) => Some(&mut v.crop),
            None => self.crop.as_mut().map(|c| &mut c.0),
        }
    }
}

/// Puts a checkerboard behind transparent pixels for display.
fn display(frame: &Px, transparent: bool) -> Arc<RenderImage> {
    if !transparent {
        return rgba_to_render(frame);
    }
    let mut out = frame.clone();
    let w = out.width as usize;
    for (i, p) in out.rgba.chunks_exact_mut(4).enumerate() {
        if p[3] < 255 {
            let shade = if ((i % w) / 10 + (i / w) / 10) % 2 == 0 { 207 } else { 154 };
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + shade * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    rgba_to_render(&out)
}

fn encode_all(sources: &[Arc<Px>], plan: &[Step], s: &Settings, enc: &EncodeOptions, done: &AtomicUsize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    let frames = render_plan(sources, plan, s, done, cancel).ok_or("Cancelado")?;
    let delays: Vec<u32> = plan.iter().map(|p| p.delay).collect();
    encode_animation(&frames, &delays, enc)
}

impl Viewer {
    pub fn prepare_gif(&mut self, cx: &mut Context<Self>) {
        self.retired.append(&mut self.gif.trash);
        if self.mode != Mode::Gif {
            return;
        }
        let sliding = self.slider_drag.is_some() && self.gif.entries.len() > 1;
        let g = &mut self.gif;
        if g.stale && !g.rendering {
            g.stale = false;
            let plan = g.make_plan();
            if plan.is_empty() {
                g.plan.clear();
                g.at = 0;
                self.retired.append(&mut g.frames);
                g.end_crop();
                self.retired.append(&mut g.trash);
                return;
            }
            // While a slider moves only the frame on screen is drawn.
            let shown: Vec<Step> = if sliding { vec![plan[g.at.min(plan.len() - 1)]] } else { plan };
            let mut s = g.opts.clone();
            let area = (s.width * s.height) as f64;
            let budget = (40e6 / shown.len() as f64 / area).sqrt();
            let k = (720.0 / s.width.max(s.height) as f64).min(budget).min(1.0);
            s.width = ((s.width as f64 * k) as u32).max(8);
            s.height = ((s.height as f64 * k) as u32).max(8);
            g.rendering = true;
            g.stale = sliding;
            let sources = g.sources();
            cx.spawn(async move |this, cx| {
                let job = shown.clone();
                let frames = cx
                    .background_executor()
                    .spawn(async move {
                        let frames = render_plan(&sources, &job, &s, &AtomicUsize::new(0), &AtomicBool::new(false))?;
                        let mut seen: HashMap<usize, Arc<RenderImage>> = HashMap::new();
                        Some(frames.iter().map(|f| seen.entry(Arc::as_ptr(f) as usize).or_insert_with(|| display(f, s.transparent)).clone()).collect::<Vec<_>>())
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let g = &mut this.gif;
                    g.rendering = false;
                    if let Some(frames) = frames {
                        this.retired.append(&mut g.frames);
                        g.frames = frames;
                        if sliding {
                            g.plan = Vec::new();
                        } else {
                            g.at = g.at.min(shown.len() - 1);
                            g.plan = shown;
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        if let Some(at) = self.gif.estimate_at {
            let wait = Duration::from_millis(900);
            if at.elapsed() >= wait {
                if !self.gif.estimating && self.gif.estimate.is_none() && (1..=120).contains(&self.gif.make_plan().len()) {
                    self.gif.estimate_at = None;
                    self.estimate_gif(cx);
                }
            } else if !self.gif.estimate_armed {
                self.gif.estimate_armed = true;
                let left = wait - at.elapsed();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(left).await;
                    this.update(cx, |this, cx| {
                        this.gif.estimate_armed = false;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
        let g = &mut self.gif;
        if g.playing && !g.ticking && g.plan.len() > 1 && g.crop.is_none() && g.video.is_none() {
            g.ticking = true;
            let delay = g.plan[g.at].delay;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(delay as u64)).await;
                this.update(cx, |this, cx| {
                    let g = &mut this.gif;
                    g.ticking = false;
                    if g.playing && !g.plan.is_empty() && this.mode == Mode::Gif {
                        g.at = (g.at + 1) % g.plan.len();
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    pub fn add_to_gif(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(v) = paths.iter().find(|p| is_video(p)) {
            self.open_video(v.clone(), cx);
        }
        let pictures: Vec<PathBuf> = paths.into_iter().filter(|p| is_image(p)).collect();
        if pictures.is_empty() {
            return;
        }
        let (hold, room) = (self.gif.hold, MAX_FRAMES.saturating_sub(self.gif.entries.len()));
        self.gif.loading += 1;
        cx.spawn(async move |this, cx| {
            let new = cx.background_executor().spawn(async move { load_entries(pictures, hold, room) }).await;
            this.update(cx, |this, cx| {
                this.gif.loading -= 1;
                this.gif.add(new, false);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pick_for_gif(&mut self, cx: &mut Context<Self>) {
        let title = self.t("Elige las imágenes o el vídeo de la animación");
        let exts: Vec<&str> = foxy_core::supported_extensions().iter().copied().filter(|e| !matches!(*e, "cbz" | "zip" | "pdf")).chain(VIDEOS).collect();
        let filter = self.tf("Imágenes y vídeos (%1)", &[&"*.jpg *.png *.gif *.mp4 …"]);
        let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(filter, &exts);
        spawn_dialog(cx, async move { dialog_paths(dialog.pick_files().await) }, |this, paths, cx| {
            if let Some(paths) = paths {
                this.add_to_gif(paths, cx);
            }
        });
    }

    fn gif_folder(&mut self, cx: &mut Context<Self>) {
        let paths = self.folder.clone();
        self.add_to_gif(paths, cx);
    }

    pub fn gif_key(&mut self, key: &str) {
        let g = &mut self.gif;
        if g.video.is_some() {
            return;
        }
        let n = g.plan.len();
        match key {
            "space" => g.playing = !g.playing,
            "left" | "right" if n > 0 => {
                g.playing = false;
                g.at = (g.at + if key == "left" { n - 1 } else { 1 }) % n;
            }
            "delete" => g.act(g.selected, 3),
            _ => {}
        }
    }

    /// Escape steps out of the video page or the crop before leaving the studio.
    pub fn gif_back(&mut self) -> bool {
        let g = &mut self.gif;
        if g.video.is_some() {
            g.close_video();
            true
        } else {
            g.end_crop().is_some()
        }
    }

    pub fn drag_gif(&mut self, pos: Point<GpuiPixels>, cx: &mut Context<Self>) -> bool {
        if let Some(v) = &mut self.gif.video {
            let moved = v.drag(pos);
            if v.grab.is_some() {
                self.seek_video(cx);
            }
            return moved;
        }
        self.gif.crop.as_mut().is_some_and(|c| c.0.pull(pos))
    }

    pub fn end_gif_drag(&mut self) {
        if let Some(v) = &mut self.gif.video {
            v.grab = None;
        }
        if let Some(c) = self.gif.crop_mut() {
            c.drag = None;
        }
    }

    fn watch_progress(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let busy = this.update(cx, |this, cx| {
                    cx.notify();
                    if let Some((job, dir)) = this.gif.video.as_ref().and_then(|v| v.job.as_ref()) {
                        job.done.store(count_pngs(dir), Ordering::Relaxed);
                        return true;
                    }
                    this.gif.export.is_some()
                });
                if !busy.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn export_gif(&mut self, cx: &mut Context<Self>) {
        if self.gif.export.is_some() || self.gif.entries.is_empty() {
            return;
        }
        let enc = self.gif.encode_options();
        let label = FORMATS.iter().find(|f| f.1 == enc.format).map_or("GIF", |f| f.0);
        let title = self.t("Guardar la animación");
        let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, &[enc.format]).set_file_name(format!("animacion.{}", enc.format));
        spawn_dialog(cx, async move { dialog.save_file().await.map(dialog_path) }, move |this, dest, cx| {
            let Some(mut dest) = dest else { return };
            if this.gif.export.is_some() || this.gif.entries.is_empty() {
                return;
            }
            if dest.extension().is_none() {
                dest.set_extension(enc.format);
            }
            let g = &mut this.gif;
            let (sources, plan, s) = (g.sources(), g.make_plan(), g.opts.clone());
            let job = Job::new(plan.len());
            let (done, cancel) = (job.done.clone(), job.cancel.clone());
            g.export = Some(job);
            g.result.clear();
            g.saved = None;
            this.watch_progress(cx);
            cx.spawn(async move |this, cx| {
                let file = dest.clone();
                let stop = cancel.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let bytes = encode_all(&sources, &plan, &s, &enc, &done, &stop)?;
                        if stop.load(Ordering::Relaxed) {
                            return Err("Cancelado".into());
                        }
                        std::fs::write(&file, bytes).map_err(|e| e.to_string())
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let saved = this.saved_text(&dest);
                    let g = &mut this.gif;
                    g.export = None;
                    match result {
                        Ok(()) => {
                            g.result = saved;
                            g.saved = Some(dest);
                            g.dirty = false;
                        }
                        Err(_) if cancel.load(Ordering::Relaxed) => {}
                        Err(e) => this.gif.result = this.t(&e),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        });
    }

    /// Encodes a sample of the animation and scales the result up.
    fn estimate_gif(&mut self, cx: &mut Context<Self>) {
        let g = &mut self.gif;
        if g.estimating || g.entries.is_empty() {
            return;
        }
        g.estimating = true;
        let (sources, plan, s, enc) = (g.sources(), g.make_plan(), g.opts.clone(), g.encode_options());
        let sample: Vec<Step> = plan.iter().step_by(plan.len().div_ceil(12)).copied().collect();
        let scale = plan.len() as f64 / sample.len() as f64;
        cx.spawn(async move |this, cx| {
            let bytes = cx.background_executor().spawn(async move { encode_all(&sources, &sample, &s, &enc, &AtomicUsize::new(0), &AtomicBool::new(false)) }).await;
            this.update(cx, |this, cx| {
                this.gif.estimating = false;
                this.gif.estimate = bytes.ok().map(|b| (b.len() as f64 * scale) as u64);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_video(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.gif.close_video();
        let id = seed();
        self.gif.video = Some(Video {
            path: path.clone(),
            id,
            len: 1.0,
            size: (16, 9),
            preview: None,
            failed: false,
            read_failed: false,
            start: 0.0,
            end: 1.0,
            cursor: 0.0,
            seeking: false,
            seek_again: false,
            cuts: Vec::new(),
            removed: Vec::new(),
            fps: 10,
            width: None,
            crop: CropBox::new(WHOLE, 1.0),
            timeline: frame4(),
            grab: None,
            job: None,
        });
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let len = video_duration(&path)?;
                    let (frame, size) = video_frame_at(&path, 0.0)?;
                    Ok::<_, String>((len, size, rgba_to_render(&frame)))
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(v) = this.gif.video.as_mut().filter(|v| v.id == id) else { return };
                match opened {
                    Ok((len, size, image)) => {
                        v.len = len.max(0.2);
                        v.end = v.len;
                        v.size = size;
                        v.crop = CropBox::new(WHOLE, size.0 as f32 / size.1.max(1) as f32);
                        v.preview = Some(image);
                    }
                    Err(_) => v.failed = true,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// One seek at a time; the latest position wins.
    fn seek_video(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &mut self.gif.video else { return };
        if v.seeking {
            v.seek_again = true;
            return;
        }
        v.seeking = true;
        v.seek_again = false;
        let (path, t, id) = (v.path.clone(), v.cursor, v.id);
        cx.spawn(async move |this, cx| {
            let frame = cx.background_executor().spawn(async move { video_frame_at(&path, t).ok().map(|(f, _)| rgba_to_render(&f)) }).await;
            this.update(cx, |this, cx| {
                let Some(v) = this.gif.video.as_mut().filter(|v| v.id == id) else { return };
                v.seeking = false;
                if let Some(f) = frame {
                    this.retired.extend(v.preview.replace(f));
                }
                if v.seek_again {
                    this.seek_video(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn create_video_frames(&mut self, cx: &mut Context<Self>) {
        let room = MAX_FRAMES.saturating_sub(self.gif.entries.len());
        let Some(v) = &mut self.gif.video else { return };
        let segments = v.kept();
        let total = video_frame_count(&segments, v.fps);
        if v.job.is_some() || total == 0 || total > MAX_FRAMES {
            return;
        }
        let [x, y, w, h] = v.crop.rect.map(f64::from);
        let opts = VideoGifOpts { fps: v.fps, width: v.out_size().0, start: v.start, duration: v.end - v.start, crop_x: x, crop_y: y, crop_w: w, crop_h: h, segments };
        let job = Job::new(total);
        let cancel = job.cancel.clone();
        let dir = cache_dir().join(format!("video-gif-{}", seed()));
        v.job = Some((job, dir.clone()));
        v.read_failed = false;
        let (path, id) = (v.path.clone(), v.id);
        self.watch_progress(cx);
        cx.spawn(async move |this, cx| {
            let stop = cancel.clone();
            let frames = cx
                .background_executor()
                .spawn(async move {
                    let hold = (1000.0 / opts.fps as f64).round() as u32;
                    let name = file_name(&path);
                    let out = video_to_frames(&path, &dir, &opts, &stop).map(|files| {
                        files
                            .iter()
                            .take(room)
                            .enumerate()
                            .take_while(|_| !stop.load(Ordering::Relaxed))
                            .filter_map(|(i, f)| image::open(f).ok().map(|img| Entry::new(format!("{name} #{}", i + 1), Px::from_rgba_image(img.into_rgba8()), hold, 4096)))
                            .collect::<Vec<_>>()
                    });
                    let _ = std::fs::remove_dir_all(&dir);
                    out
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(v) = this.gif.video.as_mut().filter(|v| v.id == id) else { return };
                v.job = None;
                if !cancel.load(Ordering::Relaxed) {
                    match frames {
                        Ok(frames) if !frames.is_empty() => {
                            this.gif.close_video();
                            this.gif.add(frames, true);
                        }
                        _ => v.read_failed = true,
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn crop_stage(&self, cx: &mut Context<Self>, c: &CropBox, image: &Arc<RenderImage>, w: f32, h: f32) -> gpui::Stateful<Div> {
        let [x, y, cw, ch] = [c.rect[0] * w, c.rect[1] * h, c.rect[2] * w, c.rect[3] * h];
        let mut stage = div()
            .id("crop-stage")
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .child(measure(&c.frame))
            .child(img(image.clone()).absolute().size_full().object_fit(gpui::ObjectFit::Fill))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, _| {
                if let Some(c) = this.gif.crop_mut() {
                    c.press(e.position);
                }
            }));
        if c.aspect != 0 {
            let shade = gpui::rgba(0x00000099);
            stage = stage
                .child(at(0.0, 0.0, w, y).bg(shade))
                .child(at(0.0, y + ch, w, h - y - ch).bg(shade))
                .child(at(0.0, y, x, ch).bg(shade))
                .child(at(x + cw, y, w - x - cw, ch).bg(shade))
                .child(at(x, y, cw, ch).border_2().border_color(rgb(0xffffff)));
            for (hx, hy) in [(x, y), (x + cw, y), (x + cw, y + ch), (x, y + ch)] {
                stage = stage.child(at(hx - 6.0, hy - 6.0, 12.0, 12.0).rounded(px(6.0)).bg(rgb(self.theme.accent)).border_2().border_color(rgb(0xffffff)));
            }
        }
        stage
    }

    fn aspect_chips(&self, cx: &mut Context<Self>, current: usize) -> Div {
        let mut row = chips();
        for (i, (name, _)) in ASPECTS.into_iter().enumerate() {
            row = row.child(self.chip(cx, ("aspect", i), name, current == i, move |this, _| {
                if let Some(c) = this.gif.crop_mut() {
                    c.set_aspect(i);
                }
            }));
        }
        row
    }

    fn progress(&self, job: &Job) -> Div {
        let done = job.done.load(Ordering::Relaxed).min(job.total);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.note(self.tf("%1 de %2", &[&done, &job.total])))
            .child(div().h(px(4.0)).w_full().bg(rgb(self.theme.border)).child(div().h_full().w(relative(done as f32 / job.total.max(1) as f32)).bg(rgb(self.theme.accent))))
    }

    fn video_view(&self, v: &Video, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(image) = &v.preview else {
            let mut col = div().flex_1().h_full().flex().flex_col().gap_3().items_center().justify_center();
            col = col.child(self.t(if v.failed { "No se pudo abrir este vídeo" } else { "Abriendo el vídeo…" }));
            if v.failed {
                col = col.child(self.note(self.t("Los vídeos MP4 (H.264), MOV y MKV suelen abrirse bien. Algunos códecs, como VP9 o AV1, no se pueden leer.")));
            }
            return col.child(self.chip(cx, "v-close", "Cerrar", false, |this, _| this.gif.close_video())).into_any_element();
        };
        let (_, _, cw, ch) = self.canvas_box();
        let pieces = v.pieces();
        let below = if pieces.len() > 1 { 240.0 } else { 190.0 };
        let (w, h) = fit_box(v.size.0 as f32 / v.size.1 as f32, cw - 330.0 - 36.0, ch - below);
        let tw = (cw - 330.0 - 36.0).max(50.0);
        let pos = |t: f64| (t / v.len) as f32 * tw;

        let mut bar = div()
            .id("v-timeline")
            .relative()
            .flex_none()
            .w(px(tw))
            .h(px(44.0))
            .cursor_pointer()
            .child(measure(&v.timeline))
            .child(at(0.0, 15.0, tw, 14.0).rounded(px(5.0)).bg(rgb(theme.border)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                let Some(v) = this.gif.video.as_mut() else { return };
                let t = v.time_at(e.position);
                let near = |edge: f64| ((t - edge) / v.len) as f32 * tw;
                v.grab = Some(if near(v.start).abs() < 10.0 {
                    Grab::Start
                } else if near(v.end).abs() < 10.0 {
                    Grab::End
                } else {
                    Grab::Cursor
                });
                this.drag_gif(e.position, cx);
                cx.notify();
            }));
        for &(a, b) in &pieces {
            bar = bar.child(at(pos(a), 15.0, (pos(b) - pos(a)).max(1.0), 14.0).rounded(px(4.0)).border_1().border_color(rgb(theme.background)).bg(rgb(if v.is_removed(a) { 0x7a3a45 } else { theme.accent })));
        }
        bar = bar.child(at(pos(v.cursor) - 1.0, 5.0, 2.0, 34.0).bg(rgb(0xf2c230)));
        for t in [v.start, v.end] {
            bar = bar.child(at(pos(t) - 5.0, 9.0, 10.0, 26.0).rounded(px(3.0)).bg(rgb(theme.text)));
        }

        let mut left = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0x101014))
                    .rounded(px(theme.radius / 2.0))
                    .child(self.crop_stage(cx, &v.crop, image, w, h))
                    .child(overlay_label(theme, clock(v.cursor)).absolute().left(px(12.0)).bottom(px(10.0))),
            )
            .child(chips().gap_2().child(div().text_sm().text_color(rgb(theme.text_secondary)).child(self.t("Recortar la imagen"))).child(self.aspect_chips(cx, v.crop.aspect)))
            .child(bar)
            .child(
                chips()
                    .gap_2()
                    .child(self.chip(cx, "v-cut", "Cortar en el cursor", false, |this, _| {
                        if let Some(v) = this.gif.video.as_mut()
                            && v.cursor > v.start + 0.2
                            && v.cursor < v.end - 0.2
                            && v.cuts.iter().all(|c| (c - v.cursor).abs() >= 0.2)
                        {
                            v.cuts.push(v.cursor);
                        }
                    }))
                    .child(
                        self.chip(cx, "v-uncut", "Deshacer cortes", false, |this, _| {
                            if let Some(v) = this.gif.video.as_mut() {
                                v.cuts.clear();
                                v.removed.clear();
                            }
                        })
                        .when(v.cuts.is_empty() && v.removed.is_empty(), |el| el.opacity(0.4)),
                    )
                    .child(self.note(format!("{} → {}", clock(v.start), clock(v.end)))),
            );
        if pieces.len() > 1 {
            let mut row = chips().max_h(px(64.0)).overflow_hidden();
            for (i, &(a, b)) in pieces.iter().enumerate() {
                let gone = v.is_removed(a);
                row = row.child(
                    self.chip(cx, ("v-piece", i), &format!("{} – {} · {}  {}", clock(a), clock(b), secs(b - a), self.t(if gone { "Poner" } else { "Quitar" })), false, move |this, _| {
                        let Some(v) = this.gif.video.as_mut() else { return };
                        if v.is_removed(a) {
                            v.removed.retain(|r| (r - a).abs() >= 0.05);
                        } else {
                            v.removed.push(a);
                        }
                    })
                    .text_xs()
                    .when(gone, |el| el.opacity(0.55)),
                );
            }
            left = left.child(row);
        }

        let mut rates = chips();
        for (i, fps) in [5, 8, 10, 12, 15, 20].into_iter().enumerate() {
            rates = rates.child(self.chip(cx, ("v-fps", i), &fps.to_string(), v.fps == fps, move |this, _| {
                if let Some(v) = this.gif.video.as_mut() {
                    v.fps = fps;
                }
            }));
        }
        let (crop_w, _) = v.crop_px();
        let (ow, oh) = v.out_size();
        let set_width = |this: &mut Viewer, w: u32| {
            if let Some(v) = this.gif.video.as_mut() {
                v.width = Some(w.clamp(16, 4096));
            }
        };
        let mut widths = chips();
        for (i, width) in [0, 1280, 720, 480, 320, 240, 160, 120].into_iter().enumerate() {
            let target = if width == 0 { crop_w } else { width };
            let label = if width == 0 { "Original".to_string() } else { width.to_string() };
            widths = widths.child(self.chip(cx, ("v-w", i), &label, v.width == Some(target), move |this, _| set_width(this, target)));
        }
        let kept = v.kept();
        let kept_s: f64 = kept.iter().map(|(a, b)| b - a).sum();
        let count = video_frame_count(&kept, v.fps);
        let mb = count as f64 * ow as f64 * oh as f64 * 0.3 / 1_048_576.0;
        let weight = if mb < 1.0 { self.t("menos de 1 MB") } else if mb < 10.0 { self.tf("unos %1 MB", &[&format!("{mb:.1}").replace('.', ",")]) } else { self.tf("unos %1 MB", &[&mb.round()]) };
        let mut warnings = Vec::new();
        if count == 0 {
            warnings.push(self.t("No queda ningún tramo."));
        }
        if count > MAX_FRAMES {
            warnings.push(self.tf("Pasa de %1 fotogramas: baja los fotogramas por segundo o quita tramos.", &[&MAX_FRAMES]));
        }
        if kept_s > 30.0 {
            warnings.push(self.tf("Más de %1 s: el GIF saldrá muy pesado.", &[&30]));
        }
        if mb > 25.0 {
            warnings.push(self.tf("Pasa de %1 MB: reduce el ancho o los fotogramas por segundo.", &[&25]));
        }
        let mut size_sec = self.section("Ancho de la imagen").child(widths).child(self.slider(cx, "v-width", "Ancho", format!("{ow} {}", self.tf("px · alto %1 px", &[&oh])), ow as f64, 16.0, 4096.0, move |this, x| set_width(this, ((x / 4.0).round() * 4.0) as u32)));
        if ow > crop_w {
            size_sec = size_sec.child(self.note(self.tf("El recorte tiene %1 px de ancho: a %2 px saldría borroso.", &[&crop_w, &ow])).text_color(rgb(0xe5a50a)));
        }
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.note(format!("{} · {}×{} · {}", file_name(&v.path), v.size.0, v.size.1, secs(v.len))))
            .child(self.section("Fotogramas por segundo").child(rates).child(self.note(self.t("10 es lo habitual; 15 o 20 se ve más fluido y pesa más."))))
            .child(size_sec)
            .child(
                self.section("Se van a crear")
                    .child(div().text_sm().child(self.tf("%1 fotogramas · %2", &[&count, &secs(kept_s)])))
                    .child(self.note(self.tf("GIF de %1 (aproximado)", &[&weight])))
                    .children(warnings.into_iter().map(|w| self.note(w).text_color(rgb(0xe5a50a)))),
            );
        let footer = if let Some((job, _)) = &v.job {
            div().flex().flex_col().gap_2().child(div().text_sm().child(self.t("Leyendo fotogramas…"))).child(self.progress(job)).child(
                self.chip(cx, "v-stop", "Cancelar", false, |this, _| {
                    if let Some((job, _)) = this.gif.video.as_ref().and_then(|v| v.job.as_ref()) {
                        job.cancel.store(true, Ordering::Relaxed);
                    }
                })
                .flex()
                .justify_center(),
            )
        } else {
            let note = if v.read_failed { "El vídeo dejó de dar fotogramas. Prueba con otro tramo o con otro archivo." } else { "Los fotogramas entran en la tira del estudio, donde puedes quitar, reordenar y ponerles texto o efectos." };
            self.export_footer(cx, &self.t(note), false, count == 0 || count > MAX_FRAMES, "Crear fotogramas", |this, cx| this.create_video_frames(cx), |_| {})
                .child(self.chip(cx, "v-cancel", "Cancelar", false, |this, _| this.gif.close_video()).flex().justify_center())
        };
        div().flex_1().h_full().flex().overflow_hidden().bg(rgb(theme.background)).child(left).child(self.side_panel("film", "Vídeo a GIF", body, footer)).into_any_element()
    }

    fn gif_slider(&self, cx: &mut Context<Self>, id: &'static str, label: &str, shown: String, value: f64, (min, max, step): (f64, f64, f64), set: fn(&mut Settings, f64)) -> Div {
        self.slider(cx, id, label, shown, value, min, max, move |this, v| set(this.gif.edit(), (v / step).round() * step))
    }

    fn gif_check(&self, cx: &mut Context<Self>, id: &'static str, label: &str, field: fn(&mut Settings) -> &mut bool) -> gpui::Stateful<Div> {
        let on = *field(&mut self.gif.opts.clone());
        self.check(cx, id, label, on, move |this, _| *field(this.gif.edit()) = !on)
    }

    fn gif_strip(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let g = &self.gif;
        let n = g.entries.len();
        let mut tools = chips()
            .h(px(34.0))
            .px_2()
            .child(self.tool(cx, "g-folder", "folder-batch", "Toda la carpeta", false, |this, cx| this.gif_folder(cx)))
            .child(self.tool(cx, "g-reverse", "swap", "Invertir orden", false, |this, _| {
                this.gif.entries.reverse();
                this.gif.touch();
            }))
            .when(g.loading > 0, |el| el.child(self.note(self.t("Cargando…"))))
            .child(div().flex_1());
        tools = if g.confirm_clear {
            tools
                .child(self.note(self.t("¿Quitar todas las imágenes?")))
                .child(self.chip(cx, "g-clear-yes", "Quitar todas", true, |this, _| {
                    let g = &mut this.gif;
                    g.trash.extend(g.entries.drain(..).map(|e| e.thumb));
                    g.confirm_clear = false;
                    g.selected = 0;
                    g.auto_size = true;
                    g.playing = true;
                    g.touch();
                }))
                .child(self.chip(cx, "g-clear-no", "Cancelar", false, |this, _| this.gif.confirm_clear = false))
        } else {
            tools.child(self.tool(cx, "g-clear", "trash", "Quitar todas", false, |this, _| this.gif.confirm_clear = true))
        };
        let mut list = div().id("g-list").flex_1().min_h(px(0.0)).overflow_x_scroll().flex().gap_2().px_2().child(
            div()
                .id("g-add")
                .flex_none()
                .w(px(88.0))
                .h(px(100.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme.radius / 2.0))
                .border_1()
                .border_color(rgb(theme.border))
                .hover(|s| s.border_color(rgb(theme.accent)))
                .cursor_pointer()
                .tooltip(tip(theme, self.t("Agregar imágenes o vídeo")))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pick_for_gif(cx);
                    cx.notify();
                }))
                .child(icon("plus", 28.0, theme.text_secondary)),
        );
        for (i, e) in g.entries.iter().enumerate() {
            let on = i == g.selected;
            let mut acts = div().absolute().top(px(3.0)).right(px(3.0)).flex().gap(px(2.0)).when(!on, |el| el.invisible().group_hover("g-cell", |s| s.visible()));
            for (k, (name, label, ok)) in [("prev", "Mover a la izquierda", i > 0), ("next", "Mover a la derecha", i + 1 < n), ("copy", "Duplicar", true), ("close", "Quitar", true)].into_iter().enumerate() {
                if ok {
                    acts = acts.child(
                        div()
                            .id(("act", k))
                            .size(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .bg(gpui::rgba(0x000000a6))
                            .hover(|s| s.bg(rgb(if k == 3 { 0xd94848 } else { theme.accent })))
                            .tooltip(tip(theme, self.t(label)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.gif.act(i, k);
                                cx.notify();
                            }))
                            .child(icon(name, 12.0, 0xffffff)),
                    );
                }
            }
            list = list.child(
                div()
                    .id(("g-cell", i))
                    .group("g-cell")
                    .flex_none()
                    .w(px(128.0))
                    .flex()
                    .flex_col()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.text_edit = None;
                        this.gif.select(i);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .relative()
                            .h(px(100.0))
                            .overflow_hidden()
                            .rounded(px(theme.radius / 2.0))
                            .bg(rgb(theme.surface_elevated))
                            .border_2()
                            .border_color(rgb(if on { theme.accent } else { theme.border }))
                            .child(img(e.thumb.clone()).size_full().object_fit(gpui::ObjectFit::Cover))
                            .child(div().absolute().top(px(3.0)).left(px(3.0)).px_1().rounded(px(8.0)).bg(gpui::rgba(0x00000099)).text_xs().text_color(rgb(0xffffff)).child((i + 1).to_string()))
                            .child(div().absolute().bottom_0().w_full().flex().justify_center().bg(gpui::rgba(0x00000099)).text_xs().text_color(rgb(0xffffff)).child(format!("{} ms", e.hold)))
                            .child(acts),
                    )
                    .child(self.note(e.name.clone()).truncate().text_center()),
            );
        }
        div().flex_none().h(px(172.0)).flex().flex_col().gap_1().bg(rgb(theme.surface)).border_t_1().border_color(rgb(theme.border)).child(tools).child(list)
    }

    fn gif_style_section(&self, cx: &mut Context<Self>) -> Div {
        let st = &self.gif.opts.style;
        let effects: Vec<_> = all_effects().into_iter().filter(|e| effect_usable(e.id)).collect();
        let names: Vec<&str> = std::iter::once("Ninguno").chain(effects.iter().map(|e| e.name)).collect();
        let ids: Vec<&'static str> = std::iter::once("").chain(effects.iter().map(|e| e.id)).collect();
        let current = ids.iter().position(|id| *id == st.effect).unwrap_or(0);
        let mut sec = self.section("Efecto y texto").child(self.note(self.t("Efecto"))).child(self.combo(cx, "g-effect", &names, current, move |this, i| {
            let s = &mut this.gif.edit().style;
            s.effect = ids[i];
            s.preset = None;
        }));
        if !st.effect.is_empty() {
            let list = presets(st.effect);
            if !list.is_empty() {
                let mut row = chips().child(self.chip(cx, "g-preset-none", "Valores de fábrica", st.preset.is_none(), |this, _| this.gif.edit().style.preset = None));
                for (i, (name, _)) in list.iter().enumerate() {
                    row = row.child(self.chip(cx, ("g-preset", i), name, st.preset == Some(i), move |this, _| this.gif.edit().style.preset = Some(i)));
                }
                sec = sec.child(row);
            }
            sec = sec.child(self.gif_slider(cx, "g-mix", "Cantidad", format!("{:.0}%", st.mix * 100.0), st.mix * 100.0, (0.0, 100.0, 1.0), |s, v| s.style.mix = v / 100.0));
        }
        let mut kinds = chips();
        for (i, name) in ["Libre", "Meme", "Franja negra", "Clásico", "Subtítulo"].into_iter().enumerate() {
            let kind = i.checked_sub(1);
            kinds = kinds.child(self.chip(cx, ("g-kind", i), name, st.caption == kind, move |this, _| this.gif.edit().style.set_caption(kind)));
        }
        sec = sec.child(self.note(self.t("Texto"))).child(kinds).child(self.text_field(cx, "gif-text", &st.text, "Escribe el texto de la animación"));
        if !st.text.trim().is_empty() {
            let free = st.caption.is_none();
            if free {
                sec = sec.child(self.combo(cx, "g-font", choice_options("caption", "Letra").unwrap_or(&[]), st.font, |this, i| this.gif.edit().style.font = i));
            }
            sec = sec.child(self.gif_slider(cx, "g-tsize", "Tamaño", format!("{:.1}%", st.size), st.size, (2.0, 40.0, 0.5), |s, v| s.style.size = v));
            if free {
                sec = sec
                    .child(self.gif_slider(cx, "g-tx", "Posición horizontal", format!("{:.0}%", st.x * 100.0), st.x * 100.0, (0.0, 100.0, 1.0), |s, v| s.style.x = v / 100.0))
                    .child(self.gif_slider(cx, "g-ty", "Posición vertical", format!("{:.0}%", st.y * 100.0), st.y * 100.0, (0.0, 100.0, 1.0), |s, v| s.style.y = v / 100.0));
            }
            if st.caption.is_some_and(|c| c < 2) {
                sec = sec.child(self.swatches(cx, "g-band", "Color de la franja", st.band, |this, c| this.gif.edit().style.band = c));
            }
            sec = sec.child(self.swatches(cx, "g-tcolor", "Color", st.color, |this, c| this.gif.edit().style.color = c));
            if free {
                sec = sec.child(chips().gap_4().child(self.gif_check(cx, "g-bold", "Negrita", |s| &mut s.style.bold)).child(self.gif_check(cx, "g-outline", "Contorno", |s| &mut s.style.outline)));
                if st.outline {
                    sec = sec.child(self.swatches(cx, "g-ocolor", "Color del contorno", st.outline_color, |this, c| this.gif.edit().style.outline_color = c));
                }
            }
        }
        if !st.effect.is_empty() || !st.text.is_empty() || st.caption.is_some() {
            sec = sec.child(chips().child(self.chip(cx, "g-plain", "Quitar efecto y texto", false, |this, _| this.gif.edit().style = FrameStyle::default())));
        }
        sec
    }

    pub fn gif_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let g = &self.gif;
        if let Some(v) = &g.video {
            return self.video_view(v, cx);
        }
        let theme = self.theme;
        let o = &g.opts;
        let (_, _, cw, ch) = self.canvas_box();
        let (aw, ah) = (cw - 330.0 - 28.0, ch - 172.0 - 40.0 - 28.0);
        let empty = g.entries.is_empty();
        let mut left = div().flex_1().min_w(px(0.0)).h_full().flex().flex_col();
        let stage = div().flex_1().min_h(px(0.0)).m(px(14.0)).flex().items_center().justify_center();
        if empty {
            left = left.child(
                stage.child(
                    div()
                        .max_w(px(460.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(icon("film", 48.0, theme.text_secondary))
                        .child(div().text_lg().text_center().child(self.t("Agrega las imágenes o el vídeo con los que armar la animación")))
                        .child(self.note(self.t("Puedes soltarlos aquí, elegirlos o usar todas las imágenes de la carpeta. Un GIF, APNG o WebP animado se desarma en sus fotogramas, y de un vídeo eliges el trozo que quieres.")).text_sm().text_center())
                        .child(
                            chips()
                                .gap_2()
                                .child(self.chip(cx, "g-add0", "Agregar imágenes o vídeo…", true, |this, cx| this.pick_for_gif(cx)))
                                .when(!self.folder.is_empty(), |el| el.child(self.chip(cx, "g-folder0", "Toda la carpeta", false, |this, cx| this.gif_folder(cx)))),
                        ),
                ),
            );
        } else {
            let stage = if let Some((c, image)) = &g.crop {
                let (w, h) = fit_box(c.source, aw, ah);
                stage.child(self.crop_stage(cx, c, image, w, h))
            } else {
                let (w, h) = fit_box(o.width as f32 / o.height as f32, aw, ah);
                let frame = g.frames.get(g.at).or(g.frames.first());
                stage.child(div().relative().flex_none().w(px(w)).h(px(h)).children(frame.map(|f| img(f.clone()).absolute().size_full().object_fit(gpui::ObjectFit::Fill))).child(div().absolute().size_full().border_1().border_color(rgb(theme.border))))
            };
            let plan = g.make_plan();
            let total: u32 = plan.iter().map(|s| s.delay).sum();
            left = left.child(stage).child(
                div()
                    .flex_none()
                    .h(px(40.0))
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.tool(cx, "g-play", if g.playing { "pause" } else { "play" }, if g.playing { "Pausa" } else { "Reproducir" }, false, |this, _| this.gif.playing = !this.gif.playing))
                    .child(div().flex_1().child(self.bare_slider(cx, "g-scrub", g.at as f64, 0.0, plan.len().saturating_sub(1).max(1) as f64, false, |this, v| {
                        this.gif.playing = false;
                        this.gif.at = (v.round() as usize).min(this.gif.plan.len().saturating_sub(1));
                    })))
                    .child(self.note(self.tf("%1 fotogramas · %2 · %3×%4", &[&plan.len(), &seconds(total), &o.width, &o.height])).flex_none()),
            );
        }
        left = left.child(self.gif_strip(cx));

        let hold = g.entries.first().map_or(g.hold, |e| e.hold);
        let mut holds = chips();
        for (i, ms) in [20, 30, 40, 50, 60, 80, 100, 150, 200, 300].into_iter().enumerate() {
            holds = holds.child(self.chip(cx, ("g-hold", i), &ms.to_string(), hold == ms, move |this, _| this.gif.set_hold(ms)));
        }
        let mut body = div().flex().flex_col().gap_3().child(
            self.section("Duración de los fotogramas")
                .child(self.slider(cx, "g-hold-s", "Cada fotograma", format!("{hold} ms"), hold as f64, 20.0, 300.0, |this, v| this.gif.set_hold(((v / 10.0).round() * 10.0) as u32)))
                .child(holds)
                .child(self.note(self.t("Vale para todos los fotogramas. Cuanto menos dura cada uno, más fluido se ve (los visores muestran los de menos de 20 ms como más lentos)."))),
        );
        if empty {
            body = body.child(self.section("Efecto y texto").child(self.note(self.t("Agrega imágenes para ponerle un efecto o un texto a la animación."))));
        } else {
            body = body.child(self.gif_style_section(cx));
            let crop = self.section("Recorte");
            body = body.child(if let Some((c, _)) = &g.crop {
                crop.child(self.aspect_chips(cx, c.aspect)).child(self.note(self.t("Arrastra el marco; las esquinas lo hacen más grande o más pequeño."))).child(
                    chips()
                        .child(self.chip(cx, "g-crop-ok", "Aplicar", true, |this, _| {
                            if let Some(r) = this.gif.end_crop() {
                                this.gif.set_crop(r);
                            }
                        }))
                        .child(self.chip(cx, "g-crop-no", "Cancelar", false, |this, _| {
                            this.gif.end_crop();
                        })),
                )
            } else {
                let cropped = o.crop != WHOLE;
                crop.child(self.note(if cropped { self.tf("Recorte activo: %1 × %2 %", &[&(o.crop[2] * 100.0).round(), &(o.crop[3] * 100.0).round()]) } else { self.t("Sin recorte") })).child(
                    chips()
                        .child(self.chip(cx, "g-crop", "Elegir el recorte", false, |this, _| {
                            let g = &mut this.gif;
                            if let Some(e) = g.entries.first() {
                                let p = &e.pixels;
                                g.crop = Some((CropBox::new(g.opts.crop, p.width as f32 / p.height as f32), rgba_to_render(p)));
                            }
                        }))
                        .when(cropped, |el| el.child(self.chip(cx, "g-uncrop", "Quitar el recorte", false, |this, _| this.gif.set_crop(WHOLE)))),
                )
            });
        }

        let snap = |v: f64| (v / 4.0).round() * 4.0;
        let mut sizes = chips();
        for (i, s) in [160, 240, 320, 480, 640, 800, 1080].into_iter().enumerate() {
            sizes = sizes.child(self.chip(cx, ("g-size", i), &format!("{s} px"), o.width.max(o.height) == s, move |this, _| {
                this.gif.size_from_first(s);
                this.gif.auto_size = false;
            }));
        }
        let mut fits = chips();
        for (i, (name, label)) in [("fit", "Entera, con fondo"), ("crop", "Llenar y recortar"), ("resize", "Estirar")].into_iter().enumerate() {
            fits = fits.child(self.tool(cx, ("g-fit", i), name, label, o.fit == i, move |this, _| this.gif.edit().fit = i));
        }
        let mut size_sec = self
            .section("Tamaño")
            .child(self.slider(cx, "g-w", "Ancho", format!("{} px", o.width), o.width as f64, 16.0, 2048.0, move |this, v| this.gif.set_size(true, snap(v))))
            .child(self.slider(cx, "g-h", "Alto", format!("{} px", o.height), o.height as f64, 16.0, 2048.0, move |this, v| this.gif.set_size(false, snap(v))))
            .child(self.check(cx, "g-lock", "Mantener proporción", g.lock, |this, _| {
                this.gif.lock = !this.gif.lock;
                if this.gif.lock {
                    this.gif.set_size(true, this.gif.opts.width as f64);
                }
            }))
            .child(sizes)
            .child(self.note(self.t("Cómo entra cada imagen")))
            .child(fits)
            .child(self.gif_check(cx, "g-alpha", "Transparente", |s| &mut s.transparent));
        if !o.transparent {
            size_sec = size_sec.child(self.swatches(cx, "g-bg", "Fondo", o.background, |this, c| this.gif.edit().background = c));
        }

        let mut anim = self.section("Animación").child(self.note(self.t("Transición entre imágenes"))).child(self.combo(cx, "g-trans", &TRANSITIONS, o.transition, |this, i| this.gif.edit().transition = i));
        if o.transition > 0 {
            anim = anim
                .child(self.gif_slider(cx, "g-tms", "Duración de la transición", format!("{} ms", o.transition_ms), o.transition_ms as f64, (100.0, 2000.0, 50.0), |s, v| s.transition_ms = v as u32))
                .child(self.gif_slider(cx, "g-tsteps", "Fotogramas por transición", o.transition_steps.to_string(), o.transition_steps as f64, (2.0, 16.0, 1.0), |s, v| s.transition_steps = v as u32))
                .child(self.gif_check(cx, "g-tloop", "También de la última a la primera", |s| &mut s.transition_on_loop));
        }
        anim = anim.child(self.note(self.t("Fotogramas que se usan"))).child(self.combo(cx, "g-skip", &["Todos", "1 de cada 2", "1 de cada 3", "1 de cada 4", "1 de cada 6"], SKIPS.iter().position(|s| *s == o.skip).unwrap_or(0), |this, i| this.gif.edit().skip = SKIPS[i]));
        if o.skip > 1 {
            anim = anim.child(self.note(self.t("Se saltan los fotogramas intermedios y su tiempo se suma al que se queda: el GIF pesa menos y dura lo mismo.")));
        }
        anim = anim
            .child(self.gif_check(cx, "g-rev", "Invertir el orden", |s| &mut s.reverse))
            .child(self.gif_check(cx, "g-ping", "Ida y vuelta", |s| &mut s.ping_pong))
            .child(self.gif_slider(cx, "g-speed", "Velocidad", format!("{:.2}×", o.speed), o.speed, (0.25, 4.0, 0.05), |s, v| s.speed = v))
            .child(self.note(self.t("Repeticiones")))
            .child(self.combo(cx, "g-loops", &["Para siempre", "1 vez", "2 veces", "3 veces", "5 veces", "10 veces"], LOOPS.iter().position(|l| *l == g.enc.loops).unwrap_or(0), |this, i| this.gif.enc.loops = LOOPS[i]));

        let format = FORMATS.iter().position(|f| f.1 == g.enc.format).unwrap_or(0);
        let mut formats = chips();
        for (i, (name, ext)) in FORMATS.into_iter().enumerate() {
            formats = formats.child(self.chip(cx, ("g-fmt", i), name, format == i, move |this, _| this.gif.enc().format = ext));
        }
        let about = [
            "Se abre en todas partes. Hasta 256 colores y transparencia de todo o nada.",
            "Colores completos y transparencia suave; lo abren los navegadores y los visores modernos. Pesa más.",
            "El más liviano, con colores completos y transparencia suave; lo abren los navegadores modernos.",
        ][format];
        let mut file = self.section("Formato").child(formats).child(self.note(self.t(about)));
        match format {
            0 => {
                file = file
                    .child(self.slider(cx, "g-comp", "Compresión", format!("{:.0}%", g.compression), g.compression, 0.0, 100.0, |this, v| {
                        this.gif.compression = v.round();
                        let e = this.gif.enc();
                        e.colors = gif_colors(v.round());
                        e.dither = v.round() < 35.0;
                        e.local_palette = false;
                    }))
                    .child(self.note(self.tf("Más compresión, menos colores y un archivo más ligero: %1 colores.", &[&g.enc.colors])))
                    .child(self.check(cx, "g-dither", "Tramado (degradados más suaves, pesa más)", g.enc.dither, |this, _| this.gif.enc().dither ^= true))
                    .child(self.check(cx, "g-local", "Una paleta por fotograma (mejor, pesa más)", g.enc.local_palette, |this, _| this.gif.enc().local_palette ^= true));
            }
            2 => {
                file = file.child(self.check(cx, "g-lossless", "Sin pérdida de calidad", g.lossless, |this, _| {
                    this.gif.lossless ^= true;
                    this.gif.estimate = None;
                }));
                if !g.lossless {
                    file = file.child(self.slider(cx, "g-q", "Calidad", format!("{:.0}", g.webp_quality), g.webp_quality as f64, 10.0, 100.0, |this, v| {
                        this.gif.webp_quality = v.round() as f32;
                        this.gif.estimate = None;
                    }));
                }
            }
            _ => {}
        }
        if !empty {
            let weight = match g.estimate {
                _ if g.estimating => self.t("Calculando el peso…"),
                Some(b) => self.tf("Pesará unos %1", &[&size_text(b)]),
                None => self.t("Peso sin calcular"),
            };
            file = file.child(chips().gap_2().child(self.note(weight)).child(self.chip(cx, "g-est", "Calcular", false, |this, cx| this.estimate_gif(cx))));
        }
        body = body.child(size_sec).child(anim).child(file);

        let footer = if let Some(job) = &g.export {
            div().flex().flex_col().gap_2().child(self.progress(job)).child(
                self.chip(cx, "g-stop", "Cancelar", false, |this, _| {
                    if let Some(j) = &this.gif.export {
                        j.cancel.store(true, Ordering::Relaxed);
                    }
                })
                .flex()
                .justify_center(),
            )
        } else {
            self.export_footer(cx, &g.result, g.saved.is_some(), empty, &self.tf("Guardar como %1…", &[&FORMATS[format].0]), |this, cx| this.export_gif(cx), |this| {
                if let Some(p) = &this.gif.saved {
                    reveal(p);
                }
            })
        };
        div().flex_1().h_full().flex().overflow_hidden().bg(rgb(theme.background)).child(left).child(self.side_panel("film", "Crear GIF animado", body, footer)).into_any_element()
    }
}
