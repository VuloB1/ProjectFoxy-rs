use super::ui::*;
use super::*;
use gpui::AnyElement;

const MAX_PANES: usize = 10;
const MAX_ZOOM: f32 = 64.0;
const DOCK_WIDTH: f32 = 9.0 * ui::DOCK_BTN + 60.0 + 100.0 + 22.0 + 2.0 + 13.0 * 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    zoom: f32,
    cx: f32,
    cy: f32,
}

const FIT: View = View { zoom: 1.0, cx: 0.5, cy: 0.5 };

struct Pane {
    path: Option<PathBuf>,
    image: Option<Arc<RenderImage>>,
    pixels: Option<Arc<foxy_core::Pixels>>,
    sharp: Option<Arc<RenderImage>>,
    sharp_size: (u32, u32),
    sharp_job: (u32, u32),
    src: (u32, u32),
    have: u32,
    wanted: u32,
    failed: bool,
    view: View,
}

pub struct Compare {
    panes: Vec<Pane>,
    linked: bool,
    layout: u8,
    active: usize,
    last: View,
    drag: Option<(usize, f32, f32)>,
    hint: bool,
}

impl Default for Compare {
    fn default() -> Self {
        Self { panes: Vec::new(), linked: true, layout: 0, active: 0, last: FIT, drag: None, hint: true }
    }
}

type Area = (f32, f32, f32, f32);

fn plan(counts: &[usize], aspects: &[f32], w: f32, h: f32) -> (Vec<Area>, f32) {
    let ch = h / counts.len() as f32;
    let (mut out, mut covered) = (Vec::new(), 0.0);
    for (r, &n) in counts.iter().enumerate() {
        let cw = w / n as f32;
        for c in 0..n {
            let a = aspects[out.len()];
            let fw = if a >= cw / ch { cw } else { ch * a };
            covered += fw * fw / a;
            out.push((c as f32 * cw, r as f32 * ch, cw, ch));
        }
    }
    (out, covered)
}

fn layout(mode: u8, aspects: &[f32], w: f32, h: f32) -> Vec<Area> {
    let n = aspects.len();
    if n == 0 {
        return Vec::new();
    }
    let rects = match mode {
        1 => plan(&[n], aspects, w, h).0,
        2 => plan(&vec![1; n], aspects, w, h).0,
        _ => {
            let mut best = plan(&[n], aspects, w, h);
            for r in 2..=n {
                let counts: Vec<usize> = (0..r).map(|k| n / r + usize::from(k < n % r)).collect();
                let next = plan(&counts, aspects, w, h);
                if next.1 > best.1 * 1.001 {
                    best = next;
                }
            }
            best.0
        }
    };
    rects
        .into_iter()
        .map(|(x, y, cw, ch)| {
            let l = if x > 0.5 { 2.0 } else { 0.0 };
            let t = if y > 0.5 { 2.0 } else { 0.0 };
            let r = if x + cw < w - 1.0 { 2.0 } else { 0.0 };
            let b = if y + ch < h - 1.0 { 2.0 } else { 0.0 };
            (x + l, y + t, (cw - l - r).max(1.0), (ch - t - b).max(1.0))
        })
        .collect()
}

fn clamp_center(c: f32, shown: f32, view: f32) -> f32 {
    if shown <= view + 0.5 {
        return 0.5;
    }
    let half = view / 2.0 / shown;
    c.clamp(half, 1.0 - half)
}

fn fit_size(aspect: f32, w: f32, h: f32) -> (f32, f32) {
    let fw = if aspect >= w / h { w } else { h * aspect };
    (fw, fw / aspect)
}

fn zoomed(v: View, aspect: f32, (w, h): (f32, f32), (x, y): (f32, f32), factor: f32) -> View {
    let nz = (v.zoom * factor).clamp(1.0, MAX_ZOOM);
    if nz == v.zoom {
        return v;
    }
    let (fw, fh) = fit_size(aspect, w, h);
    let (sw, sh) = (fw * v.zoom, fh * v.zoom);
    let (ox, oy) = (x - w / 2.0, y - h / 2.0);
    let u = clamp_center(v.cx, sw, w) + ox / sw;
    let t = clamp_center(v.cy, sh, h) + oy / sh;
    View { zoom: nz, cx: u - ox / (fw * nz), cy: t - oy / (fh * nz) }
}

impl Pane {
    fn aspect(&self) -> f32 {
        if self.src.0 > 0 && self.src.1 > 0 { self.src.0 as f32 / self.src.1 as f32 } else { 1.5 }
    }
}

impl Compare {
    pub fn dock_width() -> f32 {
        DOCK_WIDTH
    }

    fn areas(&self, w: f32, h: f32) -> Vec<Area> {
        layout(self.layout, &self.panes.iter().map(Pane::aspect).collect::<Vec<_>>(), w, h)
    }

    fn set_view(&mut self, i: usize, v: View, invert: bool) {
        self.active = i;
        self.last = v;
        self.hint = false;
        let together = self.linked != invert;
        for (k, p) in self.panes.iter_mut().enumerate() {
            if k == i || together {
                p.view = v;
            }
        }
    }

    fn reset(&mut self) {
        self.last = FIT;
        self.panes.iter_mut().for_each(|p| p.view = FIT);
    }

    fn set_linked(&mut self, on: bool) {
        self.linked = on;
        self.hint = true;
        if on {
            let last = self.last;
            self.panes.iter_mut().for_each(|p| p.view = last);
        }
    }

    fn push(&mut self, path: Option<PathBuf>) {
        if self.panes.len() < MAX_PANES {
            let view = if self.linked { self.last } else { FIT };
            self.panes.push(Pane { path, image: None, pixels: None, sharp: None, sharp_size: (0, 0), sharp_job: (0, 0), src: (0, 0), have: 0, wanted: 0, failed: false, view });
        }
    }

    fn next_unshown(&self, folder: &[PathBuf], index: usize) -> Option<PathBuf> {
        let n = folder.len();
        let from = match self.panes.last() {
            Some(p) => p.path.as_ref().and_then(|p| index_of(folder, p)).unwrap_or(n.saturating_sub(1)),
            None => index,
        };
        (1..=n).map(|s| &folder[(from + s) % n]).find(|c| !self.panes.iter().any(|p| p.path.as_ref() == Some(*c))).cloned()
    }
}

impl Viewer {
    pub fn open_compare(&mut self, cx: &mut Context<Self>) {
        self.close_compare();
        self.mode = Mode::Compare;
        self.compare.linked = true;
        if let Some(path) = self.folder.get(self.index).cloned() {
            self.compare.push(Some(path));
            if self.folder.len() > 1 {
                self.compare.push(Some(self.folder[(self.index + 1) % self.folder.len()].clone()));
            }
        } else {
            self.compare.push(None);
        }
        self.load_compare(cx);
    }

    pub fn close_compare(&mut self) {
        self.retired.extend(self.compare.panes.drain(..).flat_map(|p| p.image.into_iter().chain(p.sharp)));
        self.compare.active = 0;
        self.compare.drag = None;
        self.compare.hint = true;
        self.compare.reset();
        self.mode = Mode::View;
    }

    fn load_compare(&mut self, cx: &mut Context<Self>) {
        let (_, _, w, h) = self.canvas_box();
        let areas = self.compare.areas(w, h);
        let cap = match self.compare.panes.len() {
            0..=2 => 8192,
            3..=4 => 6144,
            _ => 4096,
        };
        for (pane, area) in self.compare.panes.iter_mut().zip(areas) {
            let Some(path) = pane.path.clone() else { continue };
            let side = if pane.wanted == 0 {
                2048
            } else {
                let (fw, fh) = fit_size(pane.aspect(), area.2, area.3);
                let need = fw.max(fh) * pane.view.zoom;
                let full = pane.src.0.max(pane.src.1);
                let side = (if need > 4096.0 { 8192 } else { 4096 }).min(cap).min(full);
                if pane.have == 0 || need <= pane.have as f32 || side <= pane.wanted.max(pane.have) {
                    continue;
                }
                side
            };
            pane.wanted = side;
            cx.spawn(async move |this, cx| {
                let file = path.clone();
                let loaded = cx
                    .background_executor()
                    .spawn(async move {
                        let doc = decode_path(&file, Some(side)).ok()?;
                        let px = doc.pixels.resized_max(side);
                        Some((rgba_to_render(&px), Arc::new(px.clone()), (doc.source_width, doc.source_height), px.width.max(px.height)))
                    })
                    .await;
                this.update(cx, |this, cx| {
                    for p in this.compare.panes.iter_mut().filter(|p| p.path.as_ref() == Some(&path) && p.wanted == side) {
                        match &loaded {
                            Some((image, pixels, src, have)) => {
                                this.retired.extend(p.image.replace(image.clone()));
                                this.retired.extend(p.sharp.take());
                                p.pixels = Some(pixels.clone());
                                p.sharp_size = (0, 0);
                                p.sharp_job = (0, 0);
                                p.src = *src;
                                p.have = *have;
                            }
                            None => p.failed = p.image.is_none(),
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    pub fn prepare_compare(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Compare {
            return;
        }
        let (_, _, w, h) = self.canvas_box();
        let areas = self.compare.areas(w, h);
        let pixel = self.pixel_mode;
        let mut drop = Vec::new();
        for (i, (pane, area)) in self.compare.panes.iter_mut().zip(areas).enumerate() {
            let Some(pixels) = pane.pixels.clone() else { continue };
            let (fw, fh) = fit_size(pane.aspect(), area.2, area.3);
            let (sw, sh) = (fw * pane.view.zoom, fh * pane.view.zoom);
            let scale = (sw / pixels.width.max(1) as f32).max(sh / pixels.height.max(1) as f32);
            if !pixel && scale < 2.0 {
                if let Some(old) = pane.sharp.take() {
                    drop.push(old);
                    pane.sharp_size = (0, 0);
                    pane.sharp_job = (0, 0);
                }
                continue;
            }
            let cap = (4096.0 / sw.max(sh)).min(1.0);
            let size = ((sw * cap).round().max(1.0) as u32, (sh * cap).round().max(1.0) as u32);
            if pane.sharp.is_some() && pane.sharp_size == size || pane.sharp_job == size {
                continue;
            }
            pane.sharp_job = size;
            let path = pane.path.clone();
            cx.spawn(async move |this, cx| {
                let image = cx.background_executor().spawn(async move { rgba_to_render(&foxy_core::resample::resize(&pixels, size.0, size.1, true)) }).await;
                this.update(cx, |this, cx| {
                    if let Some(p) = this.compare.panes.get_mut(i).filter(|p| p.path == path && p.sharp_job == size) {
                        this.retired.extend(p.sharp.replace(image));
                        p.sharp_size = size;
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        self.retired.extend(drop);
    }

    fn compare_area(&self, i: usize) -> Option<Area> {
        let (_, _, w, h) = self.canvas_box();
        self.compare.areas(w, h).get(i).copied()
    }

    pub fn drag_compare(&mut self, event: &MouseMoveEvent) -> bool {
        let Some((i, lx, ly)) = self.compare.drag else { return false };
        let (x, y) = xy(event.position);
        self.compare.drag = Some((i, x, y));
        let Some((_, _, w, h)) = self.compare_area(i) else { return false };
        let pane = &self.compare.panes[i];
        let v = pane.view;
        let (fw, fh) = fit_size(pane.aspect(), w, h);
        let (sw, sh) = (fw * v.zoom, fh * v.zoom);
        if sw <= w + 0.5 && sh <= h + 0.5 {
            return false;
        }
        let next = View { zoom: v.zoom, cx: clamp_center(v.cx, sw, w) - (x - lx) / sw, cy: clamp_center(v.cy, sh, h) - (y - ly) / sh };
        self.compare.set_view(i, next, event.modifiers.shift);
        true
    }

    pub fn end_compare_drag(&mut self) {
        self.compare.drag = None;
    }

    pub fn drop_on_compare(&mut self, paths: &[PathBuf], pos: Point<GpuiPixels>, cx: &mut Context<Self>) {
        let (ox, oy, w, h) = self.canvas_box();
        let (x, y) = xy(pos);
        let (x, y) = (x - ox, y - oy);
        let Some(mut at) = self.compare.areas(w, h).iter().position(|a| x >= a.0 && x < a.0 + a.2 && y >= a.1 && y < a.1 + a.3) else { return };
        for path in paths.iter().filter(|p| is_image(p)) {
            if at < self.compare.panes.len() {
                let old = self.compare.panes.remove(at);
                self.retire(old.image);
                self.compare.push(Some(path.clone()));
                let mut pane = self.compare.panes.pop().unwrap();
                pane.view = old.view;
                self.compare.panes.insert(at, pane);
            } else {
                self.compare.push(Some(path.clone()));
            }
            at += 1;
        }
        self.load_compare(cx);
    }

    pub fn compare_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (ox, oy, w, h) = self.canvas_box();
        let cmp = &self.compare;
        let mut root = div().relative().flex_1().h_full().overflow_hidden().bg(rgb(theme.background));
        for (i, (pane, (x, y, pw, ph))) in cmp.panes.iter().zip(cmp.areas(w, h)).enumerate() {
            let v = pane.view;
            let (fw, fh) = fit_size(pane.aspect(), pw, ph);
            let (sw, sh) = (fw * v.zoom, fh * v.zoom);
            let mut el = at(x, y, pw, ph)
                .id(("pane", i))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.compare.active = i;
                    if e.click_count >= 2 {
                        this.compare.set_view(i, FIT, e.modifiers.shift);
                    } else {
                        let (mx, my) = xy(e.position);
                        this.compare.drag = Some((i, mx, my));
                    }
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.compare.active = i;
                    let (mx, my) = xy(e.position);
                    this.compare.drag = Some((i, mx, my));
                    cx.notify();
                }))
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    let (Some(area), Some(pane)) = (this.compare_area(i), this.compare.panes.get(i)) else { return };
                    let (mx, my) = xy(e.position);
                    let next = zoomed(pane.view, pane.aspect(), (area.2, area.3), (mx - ox - area.0, my - oy - area.1), wheel_zoom(e));
                    this.compare.active = i;
                    if next != pane.view {
                        this.compare.set_view(i, next, e.modifiers.shift);
                        this.load_compare(cx);
                    }
                    cx.notify();
                }));
            if let Some(image) = pane.sharp.as_ref().or(pane.image.as_ref()) {
                let ix = pw / 2.0 - clamp_center(v.cx, sw, pw) * sw;
                let iy = ph / 2.0 - clamp_center(v.cy, sh, ph) * sh;
                el = el.child(img(image.clone()).absolute().left(px(ix)).top(px(iy)).w(px(sw)).h(px(sh)).object_fit(gpui::ObjectFit::Fill));
            } else {
                let (text, color) = match (&pane.path, pane.failed) {
                    (None, _) => ("Suelta una imagen aquí", theme.text_secondary),
                    (_, true) => ("No se pudo abrir esta imagen", theme.text_secondary),
                    _ => ("Cargando…", theme.accent),
                };
                el = el.child(div().size_full().flex().items_center().justify_center().text_color(rgb(color)).child(self.t(text)));
            }
            if let Some(path) = &pane.path {
                let mut caption = file_name(path);
                if pane.src.0 > 0 {
                    caption += &format!("  ·  {} × {}", pane.src.0, pane.src.1);
                }
                el = el
                    .child(overlay_label(theme, caption).absolute().left(px(8.0)).top(px(8.0)).max_w(px((pw - 52.0).max(20.0))).truncate())
                    .child(
                        div()
                            .id(("pane-close", i))
                            .absolute()
                            .right(px(8.0))
                            .top(px(8.0))
                            .size(px(24.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(theme.radius / 2.0))
                            .bg(gpui::rgba(0x0000008c))
                            .hover(|s| s.bg(gpui::rgba(0xe63333d9)))
                            .cursor_pointer()
                            .tooltip(tip(theme, self.t("Quitar esta imagen")))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if i < this.compare.panes.len() {
                                    let old = this.compare.panes.remove(i);
                                    this.retire(old.image);
                                }
                                if this.compare.panes.is_empty() {
                                    this.close_compare();
                                } else {
                                    this.compare.active = this.compare.active.min(this.compare.panes.len() - 1);
                                }
                                cx.notify();
                            }))
                            .child(icon("close", 14.0, 0xffffff)),
                    );
                if v.zoom > 1.001 && pane.src.0 > 0 {
                    el = el.child(overlay_label(theme, format!("{}%", (sw / pane.src.0 as f32 * 100.0).round())).absolute().right(px(8.0)).bottom(px(8.0)));
                }
            }
            if cmp.active == i && cmp.panes.len() > 1 {
                el = el.child(at(0.0, 0.0, pw, ph).border_2().border_color(rgb(theme.accent)));
            }
            root = root.child(el);
        }
        if cmp.hint && cmp.panes.len() > 1 {
            let text = if cmp.linked {
                "Rueda para acercar, arrastra para mover: todas se mueven juntas. Shift mueve solo una."
            } else {
                "El zoom no está vinculado: cada imagen se mueve por su cuenta. Shift mueve todas."
            };
            root = root.child(div().absolute().bottom(px(12.0)).left_0().w_full().flex().justify_center().child(overlay_label(theme, self.t(text))));
        }
        root.into_any_element()
    }

    pub fn compare_dock(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cmp = &self.compare;
        let n = cmp.panes.len();
        let (link_icon, link_tip) = if cmp.linked { ("link", "Zoom vinculado: activado (Shift mueve solo una)") } else { ("link-off", "Zoom vinculado: desactivado") };
        let dim = |el: gpui::Stateful<gpui::Div>, ok: bool| el.when(!ok, |el| el.opacity(0.4)).into_any_element();
        vec![
            self.tool(cx, "cmp-link", link_icon, link_tip, cmp.linked, |this, _| this.compare.set_linked(!this.compare.linked)).w(px(ui::DOCK_BTN)).into_any_element(),
            self.tool(cx, "cmp-fit", "fit", "Ajustar todas a la ventana", false, |this, _| this.compare.reset()).w(px(ui::DOCK_BTN)).into_any_element(),
            self.chip(cx, "cmp-100", "100 %", false, |this, cx| {
                let (_, _, w, h) = this.canvas_box();
                let areas = this.compare.areas(w, h);
                let (linked, last) = (this.compare.linked, this.compare.last);
                for (p, a) in this.compare.panes.iter_mut().zip(areas) {
                    if p.src.0 == 0 {
                        continue;
                    }
                    if linked {
                        (p.view.cx, p.view.cy) = (last.cx, last.cy);
                    }
                    p.view.zoom = (p.src.0 as f32 / fit_size(p.aspect(), a.2, a.3).0).clamp(1.0, MAX_ZOOM);
                }
                this.load_compare(cx);
            })
            .w(px(60.0))
            .flex()
            .justify_center()
            .into_any_element(),
            self.dock_sep(),
            dim(self.tool(cx, "cmp-less", "minus", "Una imagen menos", false, |this, _| {
                if this.compare.panes.len() > 1 {
                    let old = this.compare.panes.pop().and_then(|p| {
                        this.retired.extend(p.sharp);
                        p.image
                    });
                    this.retire(old);
                    this.compare.active = this.compare.active.min(this.compare.panes.len() - 1);
                }
            }).w(px(ui::DOCK_BTN)), n > 1),
            div().w(px(22.0)).flex_none().flex().justify_center().child(n.to_string()).into_any_element(),
            dim(self.tool(cx, "cmp-more", "plus", "Una imagen más", false, |this, cx| {
                let next = this.compare.next_unshown(&this.folder, this.index);
                this.compare.push(next);
                this.load_compare(cx);
            }).w(px(ui::DOCK_BTN)), n < MAX_PANES),
            self.chip(cx, "cmp-auto", "Automático", cmp.layout == 0, |this, _| this.compare.layout = 0).w(px(100.0)).flex().justify_center().into_any_element(),
            self.tool(cx, "cmp-row", "split-h", "Todas en una fila", cmp.layout == 1, |this, _| this.compare.layout = 1).w(px(ui::DOCK_BTN)).into_any_element(),
            self.tool(cx, "cmp-col", "split-v", "Todas en una columna", cmp.layout == 2, |this, _| this.compare.layout = 2).w(px(ui::DOCK_BTN)).into_any_element(),
            self.dock_sep(),
            self.tool(cx, "cmp-pick", "open", "Elegir imágenes…", false, |this, cx| {
                let d = this.image_dialog("Elige las imágenes que quieres comparar");
                spawn_dialog(cx, async move { dialog_paths(d.pick_files().await) }, |this, paths, cx| {
                    if let Some(paths) = paths {
                        this.close_compare();
                        this.mode = Mode::Compare;
                        paths.into_iter().for_each(|p| this.compare.push(Some(p)));
                        this.load_compare(cx);
                    }
                });
            })
            .w(px(ui::DOCK_BTN))
            .into_any_element(),
            self.tool(cx, "cmp-close", "close", "Volver a una sola imagen", false, |this, _| this.close_compare()).w(px(ui::DOCK_BTN)).into_any_element(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_layout_stacks_wide_pictures_in_a_tall_window() {
        let a = layout(0, &[3.0, 3.0], 600.0, 900.0);
        assert_eq!(a[1].0, 0.0);
        let b = layout(1, &[3.0, 3.0], 600.0, 900.0);
        assert!(b[1].0 > 0.0);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_and_shift_inverts_the_link() {
        let v = zoomed(FIT, 1.0, (100.0, 100.0), (75.0, 50.0), 2.0);
        assert!((v.cx - 0.625).abs() < 1e-4);
        let mut c = Compare::default();
        c.push(None);
        c.push(None);
        c.set_view(0, v, true);
        assert_eq!(c.panes[1].view, FIT);
        c.set_linked(false);
        assert_eq!(c.panes[0].view, v);
        c.set_linked(true);
        assert_eq!(c.panes[1].view, v);
    }
}
