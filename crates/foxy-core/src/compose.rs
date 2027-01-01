use crate::effects::{all_effects, apply_effect, apply_preset, caption_with, default_values, presets};
use crate::pixels::Pixels;
use image::imageops::{FilterType, resize};
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const TRANSITIONS: [&str; 7] = [
    "Ninguna (corte directo)",
    "Fundido",
    "Deslizar a la izquierda",
    "Deslizar a la derecha",
    "Deslizar hacia arriba",
    "Deslizar hacia abajo",
    "Zoom",
];

#[derive(Clone, Debug, PartialEq)]
pub struct FrameStyle {
    pub effect: &'static str,
    pub preset: Option<usize>,
    pub mix: f64,
    pub text: String,
    /// None places the text freely; Some(i) is a caption preset.
    pub caption: Option<usize>,
    pub font: usize,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub bold: bool,
    pub color: u32,
    pub band: u32,
    pub outline: bool,
    pub outline_color: u32,
}

impl Default for FrameStyle {
    fn default() -> Self {
        Self { effect: "", preset: None, mix: 1.0, text: String::new(), caption: None, font: 2, x: 0.5, y: 0.88, size: 9.0, bold: true, color: 0xffffff, band: 0xffffff, outline: true, outline_color: 0 }
    }
}

impl FrameStyle {
    pub fn set_caption(&mut self, caption: Option<usize>) {
        self.caption = caption;
        let Some(i) = caption else { return };
        self.color = if i == 0 { 0 } else { 0xffffff };
        self.size = [9.0, 8.0, 12.0, 7.0][i.min(3)];
        if i < 2 {
            self.band = 0xffffff ^ self.color;
        }
    }
}

fn caption_values(preset: usize) -> Vec<f64> {
    let mut v = vec![0.0, 7.0, 3.0, 0.0, 0.0, 1.0, 0.0, 16777215.0, 0.0, 0.0, 8.0];
    if let (Some(spec), Some(p)) = (all_effects().into_iter().find(|e| e.id == "caption"), presets("caption").get(preset)) {
        apply_preset(&spec, p, &mut v);
    }
    v
}

pub fn effect_usable(id: &str) -> bool {
    !matches!(id, "stretch" | "perspective" | "lens" | "frame" | "caption")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    /// 0 contain, 1 cover, 2 stretch.
    pub fit: usize,
    pub background: u32,
    pub transparent: bool,
    pub crop: [f32; 4],
    pub transition: usize,
    pub transition_ms: u32,
    pub transition_steps: u32,
    pub transition_on_loop: bool,
    pub reverse: bool,
    pub ping_pong: bool,
    pub speed: f64,
    pub skip: usize,
    pub style: FrameStyle,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            fit: 0,
            background: 0,
            transparent: false,
            crop: [0.0, 0.0, 1.0, 1.0],
            transition: 0,
            transition_ms: 400,
            transition_steps: 6,
            transition_on_loop: true,
            reverse: false,
            ping_pong: false,
            speed: 1.0,
            skip: 1,
            style: FrameStyle::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub a: usize,
    pub b: usize,
    pub t: f64,
    pub delay: u32,
}

impl Step {
    pub fn is_still(&self) -> bool {
        self.a == self.b
    }
}

/// The frames to play, indexing the original entries. Skipped entries give their time to the one kept.
pub fn build_plan(holds: &[u32], s: &Settings) -> Vec<Step> {
    let skip = s.skip.clamp(1, 8);
    let used: Vec<(usize, u32)> = holds.chunks(skip).enumerate().map(|(i, c)| (i * skip, c.iter().sum())).collect();
    let n = used.len();
    let speed = s.speed.clamp(0.1, 10.0);
    let mut order: Vec<usize> = (0..n).collect();
    if s.reverse {
        order.reverse();
    }
    if s.ping_pong && n > 2 {
        order.extend_from_within(1..n - 1);
        order[n..].reverse();
    }
    let span = s.transition_ms as f64 / speed;
    let steps = if s.transition != 0 && n >= 2 { s.transition_steps.clamp(1, 60).min((span / 20.0) as u32).max(1) } else { 0 };
    let step_delay = if steps > 0 { ((span / steps as f64).round() as u32).max(20) } else { 0 };
    let mut plan = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        let (a, hold) = used[i];
        plan.push(Step { a, b: a, t: 0.0, delay: ((hold as f64 / speed).round() as u32).max(20) });
        let next = order.get(k + 1).or(if s.transition_on_loop { order.first() } else { None });
        if let Some(&j) = next {
            for step in 1..=steps {
                plan.push(Step { a, b: used[j].0, t: step as f64 / (steps + 1) as f64, delay: step_delay });
            }
        }
    }
    plan
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn canvas(s: &Settings, w: u32, h: u32) -> Pixels {
    if s.transparent {
        return Pixels::blank(w, h);
    }
    let [r, g, b] = rgb(s.background);
    Pixels::new(w, h, [r, g, b, 255].repeat(w as usize * h as usize))
}

fn over(dst: &mut [u8], src: &[u8], opacity: f32) {
    if src[3] == 255 && opacity >= 1.0 {
        dst.copy_from_slice(src);
        return;
    }
    let a = src[3] as f32 / 255.0 * opacity;
    if a <= 0.0 {
        return;
    }
    let under = dst[3] as f32 / 255.0 * (1.0 - a);
    let total = a + under;
    for c in 0..3 {
        dst[c] = ((src[c] as f32 * a + dst[c] as f32 * under) / total + 0.5) as u8;
    }
    dst[3] = (total * 255.0 + 0.5) as u8;
}

fn draw(dst: &mut Pixels, src: &Pixels, ox: i32, oy: i32) {
    let (w, h) = (dst.width as i32, dst.height as i32);
    let (x0, x1) = (ox.max(0), (ox + src.width as i32).min(w));
    if x0 >= x1 {
        return;
    }
    for y in oy.max(0)..(oy + src.height as i32).min(h) {
        let d = ((y * w + x0) * 4) as usize;
        let s = (((y - oy) * src.width as i32 + x0 - ox) * 4) as usize;
        let len = ((x1 - x0) * 4) as usize;
        for (d, s) in dst.rgba[d..d + len].chunks_exact_mut(4).zip(src.rgba[s..s + len].chunks_exact(4)) {
            over(d, s, 1.0);
        }
    }
}

fn scaled(src: &Pixels, w: u32, h: u32) -> Pixels {
    let (w, h) = (w.max(1), h.max(1));
    if (w, h) == (src.width, src.height) {
        return src.clone();
    }
    Pixels::from_rgba_image(resize(&src.to_rgba_image(), w, h, FilterType::Triangle))
}

fn fit(src: &Pixels, s: &Settings, w: u32, h: u32) -> Pixels {
    let mut out = canvas(s, w, h);
    let (kx, ky) = (w as f64 / src.width as f64, h as f64 / src.height as f64);
    let (tw, th) = match s.fit {
        2 => (w, h),
        f => {
            let k = if f == 0 { kx.min(ky) } else { kx.max(ky) };
            (((src.width as f64 * k).round() as u32).max(1), ((src.height as f64 * k).round() as u32).max(1))
        }
    };
    if s.fit == 1 {
        // Cut first so a very wide picture is never scaled to a huge size.
        let (cw, ch) = ((w as f32 / tw as f32).min(1.0), (h as f32 / th as f32).min(1.0));
        let part = src.crop_norm((1.0 - cw) / 2.0, (1.0 - ch) / 2.0, cw, ch);
        draw(&mut out, &scaled(&part, w, h), 0, 0);
    } else {
        draw(&mut out, &scaled(src, tw, th), (w as i32 - tw as i32) / 2, (h as i32 - th as i32) / 2);
    }
    out
}

fn with_effect(img: Pixels, style: &FrameStyle) -> Pixels {
    if style.effect.is_empty() || style.mix <= 0.0 || !effect_usable(style.effect) {
        return img;
    }
    let Some(spec) = all_effects().into_iter().find(|e| e.id == style.effect) else { return img };
    let mut values = default_values(&spec);
    if let Some(p) = style.preset.and_then(|i| presets(spec.id).get(i)) {
        apply_preset(&spec, p, &mut values);
    }
    let out = apply_effect(&img, spec.id, &values, style.mix);
    if (out.width, out.height) == (img.width, img.height) { out } else { img }
}

fn with_text(img: &mut Pixels, style: &FrameStyle) {
    use crate::caption_gdi::{draw_text, family_name, text_width};
    let (w, h) = (img.width as f64, img.height as f64);
    let family = family_name(style.font as f64);
    let text = style.text.trim();
    let mut px = (style.size / 100.0 * w.min(h)).round().max(6.0) as i32;
    let measure = |px: i32| text_width(text, px, family, style.bold).unwrap_or(px);
    let mut tw = measure(px);
    let room = (w * 0.96) as i32;
    if tw > room {
        px = ((px as f64 * room as f64 / tw as f64) as i32).max(4);
        tw = measure(px);
    }
    let th = (px as f64 * 1.25) as i32;
    let x = ((style.x * w) as i32 - tw / 2).clamp(0, (img.width as i32 - tw).max(0));
    let y = ((style.y * h) as i32 - th / 2).clamp(0, (img.height as i32 - th).max(0));
    let outline = style.outline.then(|| (rgb(style.outline_color), ((px as f64 * 0.07).round() as i32).max(1)));
    draw_text(img, text, x, y, px, family, style.bold, rgb(style.color), outline);
}

/// One entry cropped, fitted to the canvas and decorated.
pub fn render_frame(source: &Pixels, s: &Settings) -> Pixels {
    let cut;
    let src = if s.crop == [0.0, 0.0, 1.0, 1.0] {
        source
    } else {
        cut = source.crop_norm(s.crop[0], s.crop[1], s.crop[2], s.crop[3]);
        &cut
    };
    let (w, h, style) = (s.width.max(1), s.height.max(1), &s.style);
    let text = style.text.trim();
    let Some(preset) = style.caption.filter(|_| !text.is_empty()) else {
        let mut out = with_effect(fit(src, s, w, h), style);
        if !text.is_empty() {
            with_text(&mut out, style);
        }
        return out;
    };
    let mut v = caption_values(preset);
    v[1] = (style.size * w.min(h) as f64 / w as f64).clamp(1.0, 30.0);
    v[6] = style.color as f64;
    v[7] = style.band as f64;
    let probe = Pixels::blank(w, 8);
    let mut band = caption_with(&probe, &v, text).height - 8;
    while band as f64 > h as f64 * 0.55 && v[1] > 1.0 {
        v[1] = (v[1] * 0.8).max(1.0);
        band = caption_with(&probe, &v, text).height - 8;
    }
    let inner = with_effect(fit(src, s, w, h.saturating_sub(band).max(8)), style);
    scaled(&caption_with(&inner, &v, text), w, h)
}

fn draw_zoomed(dst: &mut Pixels, src: &Pixels, scale: f64, opacity: f32) {
    let (w, h) = (dst.width as f64, dst.height as f64);
    for y in 0..dst.height {
        let sy = (y as f64 + 0.5 - h / 2.0) / scale + h / 2.0;
        if sy < 0.0 || sy >= h {
            continue;
        }
        for x in 0..dst.width {
            let sx = (x as f64 + 0.5 - w / 2.0) / scale + w / 2.0;
            if sx < 0.0 || sx >= w {
                continue;
            }
            let i = ((y * dst.width + x) * 4) as usize;
            over(&mut dst.rgba[i..i + 4], &src.pixel(sx as u32, sy as u32), opacity);
        }
    }
}

pub fn render_step(a: &Pixels, b: &Pixels, t: f64, s: &Settings) -> Pixels {
    let t = t.clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let (w, h) = (a.width as i32, a.height as i32);
    if s.transition == 1 {
        let k = t as f32;
        let mut out = Pixels::blank(a.width, a.height);
        for ((o, p), q) in out.rgba.chunks_exact_mut(4).zip(a.rgba.chunks_exact(4)).zip(b.rgba.chunks_exact(4)) {
            let (wa, wb) = (p[3] as f32 * (1.0 - k), q[3] as f32 * k);
            let sum = wa + wb;
            if sum > 0.1 {
                for c in 0..3 {
                    o[c] = ((p[c] as f32 * wa + q[c] as f32 * wb) / sum + 0.5) as u8;
                }
                o[3] = (sum + 0.5) as u8;
            }
        }
        return out;
    }
    let mut out = canvas(s, a.width, a.height);
    let (dx, dy) = ((t * w as f64).round() as i32, (t * h as f64).round() as i32);
    let (from, to) = match s.transition {
        2 => ((-dx, 0), (w - dx, 0)),
        3 => ((dx, 0), (dx - w, 0)),
        4 => ((0, -dy), (0, h - dy)),
        5 => ((0, dy), (0, dy - h)),
        _ => {
            draw_zoomed(&mut out, b, 0.82 + 0.18 * t, 1.0);
            draw_zoomed(&mut out, a, 1.0 + 0.35 * t, (1.0 - t) as f32);
            return out;
        }
    };
    draw(&mut out, a, from.0, from.1);
    draw(&mut out, b, to.0, to.1);
    out
}

/// Renders every step of the plan; repeated stills share one picture.
pub fn render_plan(sources: &[Arc<Pixels>], plan: &[Step], s: &Settings, done: &AtomicUsize, cancel: &AtomicBool) -> Option<Vec<Arc<Pixels>>> {
    let mut needed = vec![false; sources.len()];
    for step in plan {
        needed[step.a] = true;
        needed[step.b] = true;
    }
    let stills: Vec<Option<Arc<Pixels>>> = sources
        .par_iter()
        .zip(&needed)
        .map(|(src, &need)| (need && !cancel.load(Ordering::Relaxed)).then(|| Arc::new(render_frame(src, s))))
        .collect();
    plan.par_iter()
        .map(|step| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let a = stills[step.a].as_ref()?;
            let frame = if step.is_still() { a.clone() } else { Arc::new(render_step(a, stills[step.b].as_ref()?, step.t, s)) };
            done.fetch_add(1, Ordering::Relaxed);
            Some(frame)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_follows_skip_order_and_transitions() {
        let mut s = Settings { skip: 2, reverse: true, speed: 2.0, ..Default::default() };
        let plan = build_plan(&[100, 100, 100, 100, 60], &s);
        assert_eq!(plan.iter().map(|p| (p.a, p.delay)).collect::<Vec<_>>(), [(4, 30), (2, 100), (0, 100)]);
        s = Settings { ping_pong: true, ..Default::default() };
        assert_eq!(build_plan(&[100; 3], &s).iter().map(|p| p.a).collect::<Vec<_>>(), [0, 1, 2, 1]);
        s = Settings { transition: 1, transition_on_loop: false, ..Default::default() };
        let plan = build_plan(&[100; 2], &s);
        assert_eq!(plan.len(), 8);
        assert_eq!(plan[1].delay, 67);
    }

    #[test]
    fn frames_fill_the_canvas() {
        let red = Arc::new(Pixels::new(40, 20, [255, 0, 0, 255].repeat(800)));
        let blue = Arc::new(Pixels::new(40, 20, [0, 0, 255, 255].repeat(800)));
        let mut s = Settings { width: 80, height: 80, ..Default::default() };
        assert_eq!(render_frame(&red, &s).pixel(40, 2), [0, 0, 0, 255]);
        s.fit = 1;
        assert_eq!(render_frame(&red, &s).pixel(40, 2), [255, 0, 0, 255]);
        for transition in 1..TRANSITIONS.len() {
            s.transition = transition;
            let plan = build_plan(&[100, 100], &s);
            let frames = render_plan(&[red.clone(), blue.clone()], &plan, &s, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
            assert_eq!(frames.len(), plan.len());
        }
        s.style.text = "Hola".into();
        s.style.set_caption(Some(0));
        let meme = render_frame(&red, &s);
        assert_eq!((meme.width, meme.height), (80, 80));
        assert_eq!(meme.pixel(0, 0), [255, 255, 255, 255]);
    }
}
