use crate::pixels::Pixels;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MAX_CELLS: usize = 12;
const MIN_CELL: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    fn inset(&self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn axis(&self, vertical: bool) -> (f32, f32, f32, f32) {
        if vertical {
            (self.x, self.x + self.w, self.y, self.y + self.h)
        } else {
            (self.y, self.y + self.h, self.x, self.x + self.w)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub path: Option<PathBuf>,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub overflow: bool,
}

impl Default for Content {
    fn default() -> Self {
        Self { path: None, zoom: 1.0, pan_x: 0.0, pan_y: 0.0, rotation: 0.0, flip_h: false, flip_v: false, overflow: false }
    }
}

impl Content {
    pub fn of(path: PathBuf) -> Self {
        Self { path: Some(path), ..Self::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub rect: Rect,
    pub content: Content,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub width: u32,
    pub height: u32,
    /// 0 color, 1 gradient, 2 blurred photo
    pub background: u8,
    pub transparent: bool,
    pub color1: u32,
    pub color2: u32,
    pub gradient_angle: f32,
    pub photo_blur: f32,
    pub margin: f32,
    pub spacing: f32,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: u32,
    pub shadow: f32,
    pub shadow_blur: f32,
    pub shadow_offset: f32,
    pub cell_fill_on: bool,
    pub cell_fill: u32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            width: 2000,
            height: 2000,
            background: 0,
            transparent: false,
            color1: 0xffffff,
            color2: 0xbec3d2,
            gradient_angle: 90.0,
            photo_blur: 8.0,
            margin: 3.0,
            spacing: 2.0,
            radius: 0.0,
            border_width: 0.0,
            border_color: 0xffffff,
            shadow: 0.0,
            shadow_blur: 1.5,
            shadow_offset: 0.6,
            cell_fill_on: false,
            cell_fill: 0x303030,
        }
    }
}

impl Style {
    pub fn layout_area(&self, w: f32, h: f32) -> Rect {
        let s = w.min(h);
        let m = self.margin / 100.0 * s;
        let gap = self.spacing / 100.0 * s;
        Rect::new(m, m, (w - 2.0 * m).max(1.0), (h - 2.0 * m).max(1.0)).inset(-gap / 2.0)
    }

    pub fn cell_rect(&self, r: Rect, w: f32, h: f32) -> Rect {
        let gap = self.spacing / 100.0 * w.min(h);
        let a = self.layout_area(w, h);
        let full = Rect::new(a.x + r.x * a.w, a.y + r.y * a.h, r.w * a.w, r.h * a.h);
        let inner = full.inset(gap / 2.0);
        if inner.w < 1.0 || inner.h < 1.0 {
            Rect::new(full.x + full.w / 2.0 - 0.5, full.y + full.h / 2.0 - 0.5, 1.0, 1.0)
        } else {
            inner
        }
    }

    fn to_text(&self) -> String {
        [
            self.width as f32, self.height as f32, self.background as f32, self.transparent as u8 as f32,
            self.color1 as f32, self.color2 as f32, self.gradient_angle, self.photo_blur, self.margin, self.spacing,
            self.radius, self.border_width, self.border_color as f32, self.shadow, self.shadow_blur, self.shadow_offset,
            self.cell_fill_on as u8 as f32, self.cell_fill as f32,
        ]
        .map(|v| v.to_string())
        .join(",")
    }

    fn from_text(text: &str) -> Option<Self> {
        let v: Vec<f32> = text.split(',').map(|s| s.parse().ok()).collect::<Option<_>>()?;
        if v.len() != 18 || v.iter().any(|n| !n.is_finite()) {
            return None;
        }
        let color = |n: f32| (n as u32) & 0xffffff;
        Some(Self {
            width: (v[0] as u32).clamp(100, 8000),
            height: (v[1] as u32).clamp(100, 8000),
            background: (v[2] as u8).min(2),
            transparent: v[3] > 0.5,
            color1: color(v[4]),
            color2: color(v[5]),
            gradient_angle: v[6].clamp(-180.0, 180.0),
            photo_blur: v[7].clamp(0.0, 30.0),
            margin: v[8].clamp(0.0, 25.0),
            spacing: v[9].clamp(0.0, 15.0),
            radius: v[10].clamp(0.0, 100.0),
            border_width: v[11].clamp(0.0, 8.0),
            border_color: color(v[12]),
            shadow: v[13].clamp(0.0, 100.0),
            shadow_blur: v[14].clamp(0.0, 10.0),
            shadow_offset: v[15].clamp(0.0, 6.0),
            cell_fill_on: v[16] > 0.5,
            cell_fill: color(v[17]),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub name: String,
    pub rects: Vec<Rect>,
}

fn rows_layout(counts: &[usize]) -> Vec<Rect> {
    let rh = 1.0 / counts.len() as f32;
    counts
        .iter()
        .enumerate()
        .flat_map(|(r, &n)| (0..n).map(move |c| Rect::new(c as f32 / n as f32, r as f32 * rh, 1.0 / n as f32, rh)))
        .collect()
}

fn cols_layout(counts: &[usize]) -> Vec<Rect> {
    rows_layout(counts).into_iter().map(|r| Rect::new(r.y, r.x, r.h, r.w)).collect()
}

fn hero_layout(n: usize, side: u8, frac: f32) -> Vec<Rect> {
    let others = n - 1;
    let rest = 1.0 - frac;
    let (hero, area) = match side {
        0 => (Rect::new(0.0, 0.0, frac, 1.0), Rect::new(frac, 0.0, rest, 1.0)),
        1 => (Rect::new(0.0, 0.0, 1.0, frac), Rect::new(0.0, frac, 1.0, rest)),
        2 => (Rect::new(rest, 0.0, frac, 1.0), Rect::new(0.0, 0.0, rest, 1.0)),
        _ => (Rect::new(0.0, rest, 1.0, frac), Rect::new(0.0, 0.0, 1.0, rest)),
    };
    let mut out = vec![hero];
    for i in 0..others {
        let (k, o) = (i as f32, others as f32);
        out.push(if side % 2 == 0 {
            Rect::new(area.x, area.y + area.h * k / o, area.w, area.h / o)
        } else {
            Rect::new(area.x + area.w * k / o, area.y, area.w / o, area.h)
        });
    }
    out
}

fn balanced(n: usize, parts: usize, long_first: bool) -> Vec<usize> {
    let mut counts = vec![n / parts; parts];
    for i in 0..n % parts {
        counts[if long_first { i } else { parts - 1 - i }] += 1;
    }
    counts
}

fn counts_name(what: &str, counts: &[usize]) -> String {
    format!("{what} {}", counts.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" · "))
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }
    fn unit(&mut self) -> f32 {
        (self.next() % 10000) as f32 / 10000.0
    }
}

fn split_randomly(r: Rect, n: usize, rng: &mut Rng, out: &mut Vec<Rect>) {
    if n <= 1 {
        out.push(r);
        return;
    }
    let k = ((n / 2) as i32 + (rng.next() % 3) as i32 - 1).clamp(1, n as i32 - 1) as usize;
    let vertical = r.w * (0.75 + 0.5 * rng.unit()) >= r.h;
    let ratio = (k as f32 / n as f32 + (rng.unit() - 0.5) * 0.14).clamp(0.28, 0.72);
    let (a, b) = if vertical {
        (Rect::new(r.x, r.y, r.w * ratio, r.h), Rect::new(r.x + r.w * ratio, r.y, r.w * (1.0 - ratio), r.h))
    } else {
        (Rect::new(r.x, r.y, r.w, r.h * ratio), Rect::new(r.x, r.y + r.h * ratio, r.w, r.h * (1.0 - ratio)))
    };
    split_randomly(a, k, rng, out);
    split_randomly(b, n - k, rng, out);
}

pub fn mosaic_layout(count: usize, seed: u32) -> Vec<Rect> {
    let mut rng = Rng::new(seed.wrapping_mul(2654435761).wrapping_add(12345) as u64);
    let mut out = Vec::new();
    split_randomly(Rect::new(0.0, 0.0, 1.0, 1.0), count.clamp(1, MAX_CELLS), &mut rng, &mut out);
    out
}

pub fn layouts_for(count: usize) -> Vec<Layout> {
    let count = count.clamp(1, MAX_CELLS);
    let mut out: Vec<Layout> = Vec::new();
    let mut add = |name: String, rects: Vec<Rect>| {
        let same = |a: &[Rect]| {
            a.iter().zip(&rects).all(|(p, q)| {
                (p.x - q.x).abs() < 1e-5 && (p.y - q.y).abs() < 1e-5 && (p.w - q.w).abs() < 1e-5 && (p.h - q.h).abs() < 1e-5
            })
        };
        if rects.len() == count && !out.iter().any(|l| same(&l.rects)) {
            out.push(Layout { name, rects });
        }
    };
    match count {
        1 => add("Una foto".into(), vec![Rect::new(0.0, 0.0, 1.0, 1.0)]),
        2 => {
            add("Lado a lado".into(), cols_layout(&[1, 1]));
            add("Una sobre otra".into(), rows_layout(&[1, 1]));
            add("Grande a la izquierda".into(), hero_layout(2, 0, 0.66));
            add("Grande a la derecha".into(), hero_layout(2, 2, 0.66));
            add("Grande arriba".into(), hero_layout(2, 1, 0.66));
            add("Grande abajo".into(), hero_layout(2, 3, 0.66));
        }
        _ => {
            for parts in 2..=count.min(4) {
                for (what, make) in [("Filas", rows_layout as fn(&[usize]) -> Vec<Rect>), ("Columnas", cols_layout)] {
                    for first in [true, false] {
                        let c = balanced(count, parts, first);
                        add(counts_name(what, &c), make(&c));
                    }
                }
            }
            if count <= 4 {
                add("En fila".into(), cols_layout(&vec![1; count]));
                add("En columna".into(), rows_layout(&vec![1; count]));
            }
            add("Grande a la izquierda".into(), hero_layout(count, 0, 0.6));
            add("Grande arriba".into(), hero_layout(count, 1, 0.6));
            add("Grande a la derecha".into(), hero_layout(count, 2, 0.6));
            add("Grande abajo".into(), hero_layout(count, 3, 0.6));
            if count >= 4 {
                let rest = count - 1;
                let mut r = vec![Rect::new(0.0, 0.0, 1.0, 0.5)];
                r.extend(rows_layout(&balanced(rest, rest.div_ceil(3), true)).into_iter().map(|c| Rect::new(c.x, 0.5 + c.y * 0.5, c.w, c.h * 0.5)));
                add("Principal y filas".into(), r);
            }
            for seed in 1..=4 {
                add(format!("Mosaico {seed}"), mosaic_layout(count, seed));
            }
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct Divider {
    pub vertical: bool,
    pub pos: f32,
    pub from: f32,
    pub to: f32,
    before: Vec<usize>,
    after: Vec<usize>,
}

pub fn find_dividers(cells: &[Cell]) -> Vec<Divider> {
    const EPS: f32 = 1e-3;
    let mut out = Vec::new();
    for vertical in [true, false] {
        let mut edges: Vec<(f32, f32, f32, usize, bool)> = Vec::new();
        for (i, c) in cells.iter().enumerate() {
            let (start, end, lo, hi) = c.rect.axis(vertical);
            if start > EPS && start < 1.0 - EPS {
                edges.push((start, lo, hi, i, false));
            }
            if end > EPS && end < 1.0 - EPS {
                edges.push((end, lo, hi, i, true));
            }
        }
        edges.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut i = 0;
        while i < edges.len() {
            let mut j = i;
            while j < edges.len() && edges[j].0 - edges[i].0 < EPS {
                j += 1;
            }
            let group = &edges[i..j];
            i = j;
            let mut spans: Vec<(f32, f32)> = group.iter().map(|e| (e.1, e.2)).collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut merged: Vec<(f32, f32)> = Vec::new();
            for s in spans {
                match merged.last_mut() {
                    Some(last) if s.0 <= last.1 + EPS => last.1 = last.1.max(s.1),
                    _ => merged.push(s),
                }
            }
            for (from, to) in merged {
                let mut d = Divider { vertical, pos: 0.0, from, to, before: Vec::new(), after: Vec::new() };
                for e in group.iter().filter(|e| e.1 >= from - EPS && e.2 <= to + EPS) {
                    if e.4 { d.before.push(e.3) } else { d.after.push(e.3) }
                    d.pos += e.0;
                }
                if !d.before.is_empty() && !d.after.is_empty() {
                    d.pos /= (d.before.len() + d.after.len()) as f32;
                    out.push(d);
                }
            }
        }
    }
    out
}

pub fn move_divider(cells: &mut [Cell], d: &Divider, pos: f32) {
    const MIN: f32 = 0.06;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for &i in &d.before {
        lo = lo.max(cells[i].rect.axis(d.vertical).0 + MIN);
    }
    for &i in &d.after {
        hi = hi.min(cells[i].rect.axis(d.vertical).1 - MIN);
    }
    if lo > hi {
        return;
    }
    let pos = pos.clamp(lo, hi);
    for &i in &d.before {
        let r = &mut cells[i].rect;
        if d.vertical { r.w = pos - r.x } else { r.h = pos - r.y }
    }
    for &i in &d.after {
        let r = &mut cells[i].rect;
        if d.vertical {
            r.w = r.x + r.w - pos;
            r.x = pos;
        } else {
            r.h = r.y + r.h - pos;
            r.y = pos;
        }
    }
}

fn free_rect(index: usize) -> Rect {
    let off = 0.08 + 0.06 * (index % 6) as f32;
    Rect::new(off, off, 0.42, 0.42)
}

#[derive(Clone, Debug)]
pub struct Template {
    pub name: String,
    pub style: Style,
    pub free: bool,
    pub cells: Vec<Cell>,
}

pub fn load_templates(path: &Path) -> Vec<Template> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if text.trim_start().starts_with('{') {
        return load_templates_json(&text);
    }
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next()?.to_string();
            let free = parts.next()? == "1";
            let style = Style::from_text(parts.next()?)?;
            let cells: Vec<Cell> = parts
                .next()?
                .split(';')
                .take(MAX_CELLS)
                .filter_map(|c| {
                    let v: Vec<f32> = c.split(',').map(|s| s.parse().ok()).collect::<Option<_>>()?;
                    if v.len() != 8 || v.iter().any(|n| !n.is_finite()) || v[2] <= 0.0 || v[3] <= 0.0 {
                        return None;
                    }
                    Some(Cell {
                        rect: Rect::new(v[0], v[1], v[2], v[3]),
                        content: Content { rotation: v[4], flip_h: v[5] > 0.5, flip_v: v[6] > 0.5, overflow: v[7] > 0.5, ..Content::default() },
                    })
                })
                .collect();
            (!name.is_empty() && !cells.is_empty()).then_some(Template { name, style, free, cells })
        })
        .collect()
}

pub fn store_templates(path: &Path, templates: &[Template]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = String::from("{\n  \"version\": 1,\n  \"templates\": [\n");
    for (i, t) in templates.iter().enumerate() {
        if i > 0 {
            out.push_str(",\n");
        }
        let s = t.style;
        out.push_str(&format!(
            "    {{\"name\": {}, \"options\": {{\"sizeW\": {}, \"sizeH\": {}, \"background\": {}, \"color1\": {}, \"color2\": {}, \"gradientAngle\": {}, \"photoBlur\": {}, \"transparentBackground\": {}, \"margin\": {}, \"spacing\": {}, \"radius\": {}, \"borderWidth\": {}, \"borderColor\": {}, \"shadow\": {}, \"shadowBlur\": {}, \"shadowOffset\": {}, \"cellFillOn\": {}, \"cellFill\": {}, \"free\": {}}}, \"cells\": [",
            json_str(&t.name), s.width, s.height, s.background, s.color1, s.color2, s.gradient_angle, s.photo_blur, s.transparent, s.margin, s.spacing, s.radius, s.border_width, s.border_color, s.shadow, s.shadow_blur, s.shadow_offset, s.cell_fill_on, s.cell_fill, t.free
        ));
        for (k, c) in t.cells.iter().enumerate() {
            if k > 0 {
                out.push_str(", ");
            }
            let (r, n) = (c.rect, &c.content);
            out.push_str(&format!("{{\"x\": {}, \"y\": {}, \"w\": {}, \"h\": {}, \"rotation\": {}, \"flipH\": {}, \"flipV\": {}, \"overflow\": {}}}", r.x, r.y, r.w, r.h, n.rotation, n.flip_h, n.flip_v, n.overflow));
        }
        out.push_str("]}");
    }
    out.push_str("\n  ]\n}\n");
    std::fs::write(path, out)
}

fn json_str(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn load_templates_json(text: &str) -> Vec<Template> {
    let Some(Json::Obj(root)) = parse_json(text) else { return Vec::new() };
    let Some(Json::Arr(list)) = root.iter().find(|(k, _)| k == "templates").map(|(_, v)| v) else { return Vec::new() };
    list.iter().filter_map(template_from_json).collect()
}

fn template_from_json(value: &Json) -> Option<Template> {
    let Json::Obj(obj) = value else { return None };
    let name = obj.iter().find(|(k, _)| k == "name").and_then(|(_, v)| v.as_str())?.to_string();
    let look = obj.iter().find(|(k, _)| k == "options").and_then(|(_, v)| v.as_obj());
    let mut style = Style::default();
    let mut free = false;
    if let Some(look) = look {
        let num = |key: &str, fallback: f64| look.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_f64()).unwrap_or(fallback);
        let flag = |key: &str| look.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_bool()).unwrap_or(false);
        style.width = (num("sizeW", 2000.0) as u32).clamp(100, 8000);
        style.height = (num("sizeH", 2000.0) as u32).clamp(100, 8000);
        style.background = (num("background", 0.0) as u8).min(2);
        style.transparent = flag("transparentBackground");
        style.color1 = (num("color1", 0xffffff as f64) as u32) & 0xffffff;
        style.color2 = (num("color2", 0xbec3d2 as f64) as u32) & 0xffffff;
        style.gradient_angle = num("gradientAngle", 90.0) as f32;
        style.photo_blur = num("photoBlur", 8.0) as f32;
        style.margin = (num("margin", 3.0) as f32).clamp(0.0, 25.0);
        style.spacing = (num("spacing", 2.0) as f32).clamp(0.0, 15.0);
        style.radius = (num("radius", 0.0) as f32).clamp(0.0, 100.0);
        style.border_width = (num("borderWidth", 0.0) as f32).clamp(0.0, 8.0);
        style.border_color = (num("borderColor", 0xffffff as f64) as u32) & 0xffffff;
        style.shadow = (num("shadow", 0.0) as f32).clamp(0.0, 100.0);
        style.shadow_blur = (num("shadowBlur", 1.5) as f32).clamp(0.0, 10.0);
        style.shadow_offset = (num("shadowOffset", 0.6) as f32).clamp(0.0, 6.0);
        style.cell_fill_on = flag("cellFillOn");
        style.cell_fill = (num("cellFill", 0x303030 as f64) as u32) & 0xffffff;
        free = flag("free");
    }
    let cells = obj
        .iter()
        .find(|(k, _)| k == "cells")
        .and_then(|(_, v)| v.as_arr())
        .into_iter()
        .flatten()
        .take(MAX_CELLS)
        .filter_map(|c| {
            let o = c.as_obj()?;
            let n = |key: &str| o.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_f64()).unwrap_or(0.0) as f32;
            let b = |key: &str| o.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_bool()).unwrap_or(false);
            let (w, h) = (n("w"), n("h"));
            (w > 0.0 && h > 0.0).then_some(Cell {
                rect: Rect::new(n("x"), n("y"), w, h),
                content: Content { rotation: n("rotation"), flip_h: b("flipH"), flip_v: b("flipV"), overflow: b("overflow"), ..Content::default() },
            })
        })
        .collect::<Vec<_>>();
    (!name.is_empty() && !cells.is_empty()).then_some(Template { name, style, free, cells })
}

enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            Json::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            Json::Num(n) => Some(*n != 0.0),
            _ => None,
        }
    }
    fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

fn parse_json(text: &str) -> Option<Json> {
    let mut p = JsonParser { s: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.skip();
    (p.i == p.s.len()).then_some(v)
}

struct JsonParser<'a> {
    s: &'a [u8],
    i: usize,
}

impl JsonParser<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, b: u8) -> bool {
        self.skip();
        if self.s.get(self.i) == Some(&b) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn value(&mut self) -> Option<Json> {
        self.skip();
        match *self.s.get(self.i)? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Str),
            b't' => self.lit(b"true", Json::Bool(true)),
            b'f' => self.lit(b"false", Json::Bool(false)),
            b'n' => self.lit(b"null", Json::Null),
            _ => self.number(),
        }
    }
    fn lit(&mut self, word: &[u8], value: Json) -> Option<Json> {
        self.s.get(self.i..self.i + word.len()).filter(|s| *s == word)?;
        self.i += word.len();
        Some(value)
    }
    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = String::new();
        while let Some(&b) = self.s.get(self.i) {
            self.i += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => match *self.s.get(self.i)? {
                    b'"' | b'\\' | b'/' => {
                        out.push(self.s[self.i] as char);
                        self.i += 1;
                    }
                    b'n' => {
                        out.push('\n');
                        self.i += 1;
                    }
                    b'u' => {
                        let hex = std::str::from_utf8(self.s.get(self.i + 1..self.i + 5)?).ok()?;
                        out.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
                        self.i += 5;
                    }
                    _ => return None,
                },
                _ => {
                    let start = self.i - 1;
                    while self.i < self.s.len() && self.s[self.i] != b'"' && self.s[self.i] != b'\\' {
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.s[start..self.i]).ok()?);
                }
            }
        }
        None
    }
    fn number(&mut self) -> Option<Json> {
        let start = self.i;
        if self.s.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok().map(Json::Num)
    }
    fn array(&mut self) -> Option<Json> {
        self.i += 1;
        let mut out = Vec::new();
        self.skip();
        if self.eat(b']') {
            return Some(Json::Arr(out));
        }
        loop {
            out.push(self.value()?);
            if self.eat(b']') {
                return Some(Json::Arr(out));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }
    fn object(&mut self) -> Option<Json> {
        self.i += 1;
        let mut out = Vec::new();
        self.skip();
        if self.eat(b'}') {
            return Some(Json::Obj(out));
        }
        loop {
            self.skip();
            let key = self.string()?;
            if !self.eat(b':') {
                return None;
            }
            out.push((key, self.value()?));
            if self.eat(b'}') {
                return Some(Json::Obj(out));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }
}

/// The collage being edited. Positions given to its methods are fractions of the whole canvas.
#[derive(Clone, Debug)]
pub struct Collage {
    pub cells: Vec<Cell>,
    pub style: Style,
    pub free: bool,
    pub selected: usize,
    pub preset: Option<usize>,
    pub presets: Vec<Layout>,
    seed: u32,
}

impl Default for Collage {
    fn default() -> Self {
        let presets = layouts_for(4);
        let cells = presets[0].rects.iter().map(|&rect| Cell { rect, content: Content::default() }).collect();
        Self { cells, style: Style::default(), free: false, selected: 0, preset: Some(0), presets, seed: 1 }
    }
}

impl Collage {
    fn size(&self) -> (f32, f32) {
        (self.style.width as f32, self.style.height as f32)
    }

    pub fn canvas_rect(&self, i: usize) -> Rect {
        let (w, h) = self.size();
        let r = self.style.cell_rect(self.cells[i].rect, w, h);
        Rect::new(r.x / w, r.y / h, r.w / w, r.h / h)
    }

    pub fn canvas_area(&self) -> Rect {
        let (w, h) = self.size();
        let a = self.style.layout_area(w, h);
        Rect::new(a.x / w, a.y / h, a.w / w, a.h / h)
    }

    pub fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        [true, false]
            .into_iter()
            .find_map(|pass| (0..self.cells.len()).rev().find(|&i| self.cells[i].content.overflow == pass && self.canvas_rect(i).contains(x, y)))
    }

    pub fn dividers(&self) -> Vec<Divider> {
        if self.free { Vec::new() } else { find_dividers(&self.cells) }
    }

    fn apply_rects(&mut self, rects: &[Rect]) {
        for (c, &r) in self.cells.iter_mut().zip(rects) {
            c.rect = r;
        }
    }

    pub fn set_count(&mut self, count: usize) {
        let count = count.clamp(1, MAX_CELLS);
        if count == self.cells.len() {
            return;
        }
        self.presets = layouts_for(count);
        let index = self.preset.unwrap_or(0).min(self.presets.len() - 1);
        self.cells.truncate(count);
        while self.cells.len() < count {
            self.cells.push(Cell { rect: free_rect(self.cells.len()), content: Content::default() });
        }
        if !self.free {
            self.apply_preset(index);
        }
        self.selected = self.selected.min(count - 1);
    }

    pub fn apply_preset(&mut self, index: usize) {
        if let Some(rects) = self.presets.get(index).map(|l| l.rects.clone()) {
            self.preset = Some(index);
            self.apply_rects(&rects);
        }
    }

    pub fn new_mosaic(&mut self) {
        self.seed += 1;
        self.preset = None;
        self.apply_rects(&mosaic_layout(self.cells.len(), self.seed + 100));
    }

    pub fn add_paths(&mut self, paths: &[PathBuf]) {
        for path in paths {
            let target = match self.cells.iter().position(|c| c.content.path.is_none()) {
                Some(i) => i,
                None if self.cells.len() < MAX_CELLS => {
                    self.set_count(self.cells.len() + 1);
                    self.cells.len() - 1
                }
                None => break,
            };
            self.cells[target].content = Content::of(path.clone());
        }
    }

    pub fn shuffle(&mut self, seed: u64) {
        let mut rng = Rng::new(seed);
        for i in (1..self.cells.len()).rev() {
            let j = rng.next() as usize % (i + 1);
            let a = std::mem::take(&mut self.cells[i].content);
            let b = std::mem::replace(&mut self.cells[j].content, a);
            self.cells[i].content = b;
        }
    }

    fn pan_limit(&self, i: usize) -> f32 {
        (self.cells[i].content.zoom * 1.5 + 0.5).max(3.0)
    }

    pub fn pan(&mut self, i: usize, dx: f32, dy: f32) {
        let r = self.canvas_rect(i);
        let limit = self.pan_limit(i);
        let c = &mut self.cells[i].content;
        c.pan_x = (c.pan_x + dx / r.w).clamp(-limit, limit);
        c.pan_y = (c.pan_y + dy / r.h).clamp(-limit, limit);
    }

    pub fn zoom_at(&mut self, i: usize, factor: f32, x: f32, y: f32) {
        let r = self.canvas_rect(i);
        let z = self.cells[i].content.zoom;
        let nz = (z * factor).clamp(0.1, 10.0);
        self.cells[i].content.zoom = nz;
        let limit = self.pan_limit(i);
        let c = &mut self.cells[i].content;
        let k = nz / z;
        let px = (x - (r.x + r.w / 2.0)) / r.w;
        let py = (y - (r.y + r.h / 2.0)) / r.h;
        c.pan_x = (px - (px - c.pan_x) * k).clamp(-limit, limit);
        c.pan_y = (py - (py - c.pan_y) * k).clamp(-limit, limit);
    }

    pub fn reset(&mut self, i: usize) {
        let path = self.cells[i].content.path.take();
        self.cells[i].content = Content { path, ..Content::default() };
    }

    pub fn drag_divider(&mut self, d: &Divider, x: f32, y: f32) {
        let a = self.canvas_area();
        let pos = if d.vertical { (x - a.x) / a.w } else { (y - a.y) / a.h };
        self.preset = None;
        move_divider(&mut self.cells, d, pos);
    }

    pub fn move_cell(&mut self, i: usize, dx: f32, dy: f32) {
        let a = self.canvas_area();
        let r = &mut self.cells[i].rect;
        r.x = (r.x + dx / a.w).clamp(0.0, (1.0 - r.w).max(0.0));
        r.y = (r.y + dy / a.h).clamp(0.0, (1.0 - r.h).max(0.0));
    }

    /// `handle` runs clockwise from the top-left corner.
    pub fn resize_cell(&mut self, i: usize, handle: usize, dx: f32, dy: f32) {
        let a = self.canvas_area();
        let (dx, dy) = (dx / a.w, dy / a.h);
        let r = &mut self.cells[i].rect;
        let (mut l, mut t, mut rt, mut b) = (r.x, r.y, r.x + r.w, r.y + r.h);
        if matches!(handle, 0 | 6 | 7) { l = (l + dx).min(rt - MIN_CELL).max(0.0); }
        if matches!(handle, 2..=4) { rt = (rt + dx).max(l + MIN_CELL).min(1.0); }
        if handle <= 2 { t = (t + dy).min(b - MIN_CELL).max(0.0); }
        if matches!(handle, 4..=6) { b = (b + dy).max(t + MIN_CELL).min(1.0); }
        *r = Rect::new(l, t, rt - l, b - t);
    }

    pub fn bring_to_front(&mut self, i: usize) {
        let c = self.cells.remove(i);
        self.cells.push(c);
        self.selected = self.cells.len() - 1;
    }

    pub fn to_template(&self, name: &str) -> Option<Template> {
        let name = name.replace(['\t', '\n', '\r'], " ").trim().to_string();
        if name.is_empty() {
            return None;
        }
        let cells = self
            .cells
            .iter()
            .map(|c| Cell { rect: c.rect, content: Content { path: None, zoom: 1.0, pan_x: 0.0, pan_y: 0.0, ..c.content.clone() } })
            .collect();
        Some(Template { name, style: self.style, free: self.free, cells })
    }

    pub fn apply_template(&mut self, t: &Template) {
        self.style = t.style;
        self.free = t.free;
        let old = std::mem::take(&mut self.cells);
        self.cells = t
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let base = old.get(i).map(|o| o.content.clone()).unwrap_or_default();
                let k = &c.content;
                Cell { rect: c.rect, content: Content { rotation: k.rotation, flip_h: k.flip_h, flip_v: k.flip_v, overflow: k.overflow, ..base } }
            })
            .collect();
        self.presets = layouts_for(self.cells.len());
        self.preset = None;
        self.selected = self.selected.min(self.cells.len() - 1);
    }
}

fn rgb(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32]
}

fn over(dst: &mut [u8], src: [f32; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    if a >= 0.999 {
        dst[0] = src[0] as u8;
        dst[1] = src[1] as u8;
        dst[2] = src[2] as u8;
        dst[3] = 255;
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    let keep = da * (1.0 - a);
    for c in 0..3 {
        dst[c] = ((src[c] * a + dst[c] as f32 * keep) / oa + 0.5) as u8;
    }
    dst[3] = (oa * 255.0 + 0.5) as u8;
}

/// Signed distance to a rounded rectangle, negative inside.
fn sdf(r: Rect, radius: f32, x: f32, y: f32) -> f32 {
    let radius = radius.min(r.w.min(r.h) / 2.0).max(0.0);
    let qx = (x - (r.x + r.w / 2.0)).abs() - (r.w / 2.0 - radius);
    let qy = (y - (r.y + r.h / 2.0)).abs() - (r.h / 2.0 - radius);
    let outside = if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() } else { qx.max(qy) };
    outside - radius
}

fn coverage(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

fn sample(img: &Pixels, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (img.width as usize, img.height as usize);
    let fx = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let px = |x: usize, y: usize| &img.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
    let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    let mut out = [0.0; 4];
    for k in 0..4 {
        let top = a[k] as f32 + (b[k] as f32 - a[k] as f32) * tx;
        let bottom = c[k] as f32 + (d[k] as f32 - c[k] as f32) * tx;
        out[k] = top + (bottom - top) * ty;
    }
    out
}

fn content_scale(img_w: f32, img_h: f32, c: &Content, r: Rect) -> f32 {
    let (sn, cs) = c.rotation.to_radians().sin_cos();
    let (sn, cs) = (sn.abs(), cs.abs());
    let cover = ((r.w * cs + r.h * sn) / img_w).max((r.w * sn + r.h * cs) / img_h);
    cover * c.zoom.max(0.01)
}

/// Longest side the picture needs to look sharp in this cell.
pub fn needed_side(img_w: u32, img_h: u32, c: &Content, r: Rect) -> u32 {
    (img_w.max(img_h) as f32 * content_scale(img_w.max(1) as f32, img_h.max(1) as f32, c, r) * 1.1).ceil() as u32
}

fn for_rows(out: &mut Pixels, y0: i32, y1: i32, f: impl Fn(usize, &mut [u8]) + Sync) {
    let stride = out.width as usize * 4;
    let y0 = y0.clamp(0, out.height as i32) as usize;
    let y1 = y1.clamp(y0 as i32, out.height as i32) as usize;
    out.rgba[y0 * stride..y1 * stride].par_chunks_mut(stride).enumerate().for_each(|(i, row)| f(y0 + i, row));
}

fn paint_background(out: &mut Pixels, style: &Style, first: Option<&Pixels>) {
    let (w, h) = (out.width as f32, out.height as f32);
    let (c1, c2) = (rgb(style.color1), rgb(style.color2));
    if style.background == 1 {
        let (dy, dx) = style.gradient_angle.to_radians().sin_cos();
        let half = 0.5 * (dx.abs() * w + dy.abs() * h);
        for_rows(out, 0, h as i32, |y, row| {
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let t = (((x as f32 + 0.5 - w / 2.0) * dx + (y as f32 + 0.5 - h / 2.0) * dy) / (2.0 * half) + 0.5).clamp(0.0, 1.0);
                over(p, [0, 1, 2].map(|k| c1[k] + (c2[k] - c1[k]) * t), 1.0);
            }
        });
        return;
    }
    if let (2, Some(src)) = (style.background, first) {
        let k = (320.0 / w.max(h)).min(1.0);
        let (lw, lh) = (((w * k).ceil() as u32).max(8), ((h * k).ceil() as u32).max(8));
        let cover = (lw as f32 / src.width as f32).max(lh as f32 / src.height as f32);
        let mut small = image::RgbaImage::new(lw, lh);
        for (x, y, p) in small.enumerate_pixels_mut() {
            let s = sample(
                src,
                (x as f32 + 0.5 - lw as f32 / 2.0) / cover + src.width as f32 / 2.0,
                (y as f32 + 0.5 - lh as f32 / 2.0) / cover + src.height as f32 / 2.0,
            );
            let a = s[3] / 255.0;
            *p = image::Rgba([(s[0] * a) as u8, (s[1] * a) as u8, (s[2] * a) as u8, s[3] as u8]);
        }
        let sigma = (style.photo_blur / 100.0 * 0.25 * w.min(h) * k).max(0.5);
        let blurred = Pixels::from_rgba_image(image::imageops::fast_blur(&small, sigma));
        for_rows(out, 0, h as i32, |y, row| {
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let s = sample(&blurred, (x as f32 + 0.5) / w * lw as f32, (y as f32 + 0.5) / h * lh as f32);
                let a = s[3] / 255.0;
                if a > 0.0 {
                    over(p, [0, 1, 2].map(|i| (s[i] / a).min(255.0)), a);
                }
            }
        });
        return;
    }
    if !style.transparent {
        for p in out.rgba.chunks_exact_mut(4) {
            over(p, c1, 1.0);
        }
    }
}

/// `images[i]` is the picture of `cells[i]`.
pub fn render(cells: &[Cell], images: &[Option<Arc<Pixels>>], style: &Style, width: u32, height: u32) -> Pixels {
    let (width, height) = (width.max(1), height.max(1));
    let (w, h) = (width as f32, height as f32);
    let s = w.min(h);
    let image = |i: usize| images.get(i).and_then(|o| o.as_deref()).filter(|p| p.width > 0 && p.height > 0);
    let mut out = Pixels::blank(width, height);
    paint_background(&mut out, style, (0..cells.len()).find_map(image));

    let rects: Vec<Rect> = cells.iter().map(|c| style.cell_rect(c.rect, w, h)).collect();
    let radii: Vec<f32> = rects.iter().map(|r| style.radius / 100.0 * r.w.min(r.h) / 2.0).collect();

    if style.shadow > 0.0 && !cells.is_empty() {
        let sigma = (style.shadow_blur / 100.0 * s * 0.5).max(0.5);
        let off = style.shadow_offset / 100.0 * s;
        let alpha = (style.shadow / 100.0).clamp(0.0, 1.0);
        let reach = sigma * 3.0;
        for_rows(&mut out, 0, height as i32, |y, row| {
            let py = y as f32 + 0.5 - off;
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let px = x as f32 + 0.5 - off;
                let mut d = f32::MAX;
                for (r, &rad) in rects.iter().zip(&radii) {
                    if r.inset(-reach).contains(px, py) {
                        d = d.min(sdf(*r, rad, px, py));
                    }
                }
                if d < reach {
                    // logistic stand-in for the Gaussian edge profile
                    let a = 1.0 / (1.0 + (1.702 * d / sigma).exp());
                    over(p, [0.0; 3], a * alpha);
                }
            }
        });
    }

    let order = (0..cells.len()).filter(|&i| !cells[i].content.overflow).chain((0..cells.len()).filter(|&i| cells[i].content.overflow));
    for i in order {
        let (c, r, rad) = (&cells[i].content, rects[i], radii[i]);
        let img = image(i);
        let fill = style.cell_fill_on.then(|| rgb(style.cell_fill));
        let (sn, cs) = c.rotation.to_radians().sin_cos();
        let (cx, cy) = (r.x + r.w * (0.5 + c.pan_x), r.y + r.h * (0.5 + c.pan_y));
        let (iw, ih) = img.map(|p| (p.width as f32, p.height as f32)).unwrap_or((1.0, 1.0));
        let scale = content_scale(iw, ih, c, r);
        let sx = if c.flip_h { -scale } else { scale };
        let sy = if c.flip_v { -scale } else { scale };
        let bw = style.border_width / 100.0 * s;
        let border = rgb(style.border_color);

        let mut area = r.inset(-1.0);
        if c.overflow && img.is_some() {
            let ex = (iw * cs.abs() + ih * sn.abs()) * scale / 2.0 + 1.0;
            let ey = (iw * sn.abs() + ih * cs.abs()) * scale / 2.0 + 1.0;
            let (x0, y0) = (area.x.min(cx - ex), area.y.min(cy - ey));
            let (x1, y1) = ((area.x + area.w).max(cx + ex), (area.y + area.h).max(cy + ey));
            area = Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        let x0 = (area.x.floor().max(0.0) as usize).min(width as usize);
        let x1 = ((area.x + area.w).ceil().max(0.0) as usize).min(width as usize);
        for_rows(&mut out, area.y.floor() as i32, (area.y + area.h).ceil() as i32, |y, row| {
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let p = &mut row[x * 4..x * 4 + 4];
                let d = sdf(r, rad, px, py);
                let mask = coverage(d);
                if let Some(f) = fill {
                    over(p, f, mask);
                }
                let clip = if c.overflow { 1.0 } else { mask };
                if let (Some(img), true) = (img, clip > 0.0) {
                    let (dx, dy) = (px - cx, py - cy);
                    let u = (dx * cs + dy * sn) / sx + iw / 2.0;
                    let v = (-dx * sn + dy * cs) / sy + ih / 2.0;
                    let edge = u.min(iw - u).min(v).min(ih - v) * scale;
                    let a = coverage(-edge) * clip;
                    if a > 0.0 {
                        let q = sample(img, u, v);
                        over(p, [q[0], q[1], q[2]], a * q[3] / 255.0);
                    }
                }
                if bw > 0.0 && mask > 0.0 {
                    over(p, border, (mask - coverage(d + bw)).max(0.0));
                }
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves() -> Arc<Pixels> {
        let mut img = Pixels::blank(16, 8);
        for (i, p) in img.rgba.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[if i % 16 < 8 { 255 } else { 0 }, 0, 0, 255]);
        }
        Arc::new(img)
    }

    #[test]
    fn layouts_fill_the_canvas() {
        for n in 1..=MAX_CELLS {
            for l in layouts_for(n) {
                assert_eq!(l.rects.len(), n);
                let area: f32 = l.rects.iter().map(|r| r.w * r.h).sum();
                assert!((area - 1.0).abs() < 1e-3, "{}", l.name);
            }
        }
    }

    #[test]
    fn content_transform_is_independent_of_output_size() {
        let mut col = Collage::default();
        col.set_count(1);
        col.style.margin = 0.0;
        let imgs = [Some(halves())];
        col.pan(0, 0.5, 0.0);
        for side in [32, 64] {
            let out = render(&col.cells, &imgs, &col.style, side, side);
            assert_eq!(out.pixel(side * 3 / 4, side / 2)[0], 255);
        }
        col.reset(0);
        col.cells[0].content.flip_h = true;
        assert_eq!(render(&col.cells, &imgs, &col.style, 32, 32).pixel(4, 16)[0], 0);
        col.cells[0].content.zoom = 0.2;
        col.style.transparent = true;
        assert_eq!(render(&col.cells, &imgs, &col.style, 32, 32).pixel(1, 1)[3], 0);
    }

    #[test]
    fn divider_moves_both_sides_and_keeps_a_minimum() {
        let mut col = Collage::default();
        col.set_count(2);
        let d = col.dividers().remove(0);
        col.drag_divider(&d, 0.3, 0.5);
        assert!((col.cells[0].rect.w - col.cells[1].rect.x).abs() < 1e-5);
        assert!(col.cells[0].rect.w < 0.4);
        col.drag_divider(&d, 0.0, 0.5);
        assert!((col.cells[0].rect.w - 0.06).abs() < 1e-5);
    }

    #[test]
    fn templates_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("t.json");
        let mut col = Collage::default();
        col.style.color1 = 0x123456;
        col.cells[1].content.rotation = 30.0;
        store_templates(&file, &[col.to_template("Mía").unwrap()]).unwrap();
        let back = load_templates(&file);
        let mut other = Collage::default();
        other.set_count(2);
        other.add_paths(&[PathBuf::from("a.png")]);
        other.apply_template(&back[0]);
        assert_eq!(other.style, col.style);
        assert_eq!(other.cells.len(), 4);
        assert_eq!(other.cells[1].content.rotation, 30.0);
        assert!(other.cells[0].content.path.is_some());
    }
}
