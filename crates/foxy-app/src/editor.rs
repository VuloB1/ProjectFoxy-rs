use super::ui::*;
use super::*;
use foxy_core::Pixels;
use foxy_core::edit::{apply_operation, render_live};
use foxy_core::effects::{EffectSpec, apply_preset, display_order, find_effect, presets};
use foxy_core::lens::LensProfile;
use foxy_core::meta::exif_number;
use gpui::{Div, FontWeight};

pub const PANEL_W: f32 = 330.0;
pub const HOME: usize = usize::MAX;
const FULL: (f32, f32, f32, f32) = (0.0, 0.0, 1.0, 1.0);
const WORK_SIDE: u32 = 1600;

const TOOLS: [(&str, &str, &str); 6] = [
    ("crop", "Recortar", "Recorte, giro, volteo y enderezado"),
    ("resize", "Tamaño", "Ancho, alto y escala"),
    ("sliders", "Ajustes", "Luz, color, detalle, niveles y curvas"),
    ("filters", "Filtros", "Estilos listos para aplicar"),
    ("effects", "Efectos", "Desenfoque, color, luz, dibujos, distorsión y más"),
    ("lens", "Lente", "Distorsión, franjas de color y esquinas oscuras"),
];

type AdjustField = fn(&mut AdjustOp) -> &mut f64;

#[derive(Default)]
pub struct Editor {
    /// Reduced copy of the document and its baked form.
    proxy: Option<(u64, Arc<Pixels>)>,
    base: Option<(String, Arc<Pixels>)>,
    stale: bool,
    busy: bool,
    epoch: u64,
    thumbs: HashMap<&'static str, Arc<RenderImage>>,
    thumbs_key: String,
    folded: Vec<&'static str>,
    resize_from: (u32, u32),
    pub size_text: String,
    lens: Option<LensProfile>,
    lens_guessed: bool,
    lens_ready: bool,
    pub lens_filter: String,
    focal: f64,
    aperture: f64,
    crop: f64,
    mount: String,
    lens_off: [bool; 3],
}

fn hidden(id: &str) -> bool {
    matches!(id, "frame" | "lens")
}

fn signed(v: f64, min: f64, suffix: &str) -> String {
    let n = v.round() as i64;
    format!("{}{n}{suffix}", if n > 0 && min < 0.0 { "+" } else { "" })
}

fn suffix(id: &str, label: &str) -> &'static str {
    match (id, label) {
        (_, "Giro" | "Origen" | "Dirección" | "Abertura" | "Rotar") => "°",
        _ if label.starts_with("Ángulo") => "°",
        ("median" | "posterize" | "threshold", _) | (_, "Semilla" | "Cantidad de rayos") | ("speed" | "sparkles", "Cantidad") => "",
        _ => "%",
    }
}

fn snap(v: f64, to: f64, within: f64) -> f64 {
    if (v - to).abs() < within { to } else { v }
}

fn column() -> Div {
    div().flex().flex_col().gap(px(10.0)).pb_2()
}

fn scroller(id: &'static str) -> gpui::Stateful<Div> {
    div().id(id).flex_1().min_h(px(0.0)).overflow_y_scroll().px_1()
}

/// Largest rectangle of the given normalized ratio inside the unit square, centred on (cx, cy).
fn fit_ratio(ratio: f32, w: f32, cx: f32, cy: f32) -> (f32, f32, f32, f32) {
    let w = w.min(1.0).min(ratio);
    let h = w / ratio;
    ((cx - w / 2.0).min(1.0 - w).max(0.0), (cy - h / 2.0).min(1.0 - h).max(0.0), w, h)
}

impl Viewer {
    fn work_base(&mut self) -> Option<(Arc<Pixels>, f64)> {
        let doc = self.document.as_ref()?;
        let long = doc.pixels.width.max(doc.pixels.height).max(1);
        if self.editor.proxy.as_ref().is_none_or(|(s, _)| *s != self.doc_serial) {
            self.editor.proxy = Some((self.doc_serial, Arc::new(doc.pixels.resized_max(WORK_SIDE))));
            self.editor.base = None;
        }
        let proxy = self.editor.proxy.as_ref()?.1.clone();
        let k = proxy.width.max(proxy.height) as f64 / long as f64;
        let key = self.stack.structural_key();
        if self.editor.base.as_ref().is_none_or(|(b, _)| *b != key) {
            let baked = if self.stack.has_structural() { Arc::new(self.stack.bake_scaled(&proxy, k)) } else { proxy };
            self.editor.base = Some((key, baked));
        }
        Some((self.editor.base.as_ref()?.1.clone(), k))
    }

    /// Size of the edited picture at full resolution.
    pub fn real_size(&self) -> (u32, u32) {
        let Some(s) = &self.shown else { return (0, 0) };
        let k = self.shown_scale;
        ((s.width as f32 * k).round() as u32, (s.height as f32 * k).round() as u32)
    }

    pub fn show_pixels(&mut self, pixels: Pixels, image: Option<Arc<RenderImage>>, scale: f32) {
        let src = Arc::new(pixels);
        let image = image.unwrap_or_else(|| rgba_to_render(&src));
        let old = self.preview.replace(image);
        self.retire(old);
        self.shown = Some((*src).clone());
        self.pixel_src = Some(src);
        self.pixel_job = (0, 0);
        self.hist_cache.take();
        self.shown_scale = scale;
        let old = self.pixel_preview.take();
        self.retire(old);
        self.pixel_preview_size = (0, 0);
    }

    pub fn refresh_preview(&mut self) {
        self.editor.epoch += 1;
        self.editor.stale = false;
        let Some(doc) = &self.document else {
            let old = self.preview.take();
            self.retire(old);
            self.shown = None;
            self.pixel_src = None;
            self.pixel_job = (0, 0);
            return;
        };
        let long = doc.pixels.width.max(doc.pixels.height).max(1) as f32;
        let plain = !self.stack.can_undo();
        let (mut pixels, scale) = if doc.is_animated() && !self.stack.can_undo() {
            (doc.animation_frames.get(self.anim_frame).unwrap_or(&doc.pixels).clone(), 1.0)
        } else if plain {
            let p = doc.display_proxy.as_ref().unwrap_or(&doc.pixels);
            (p.clone(), long / p.width.max(p.height).max(1) as f32)
        } else {
            let Some((base, k)) = self.work_base() else { return };
            let (look, amount, adjust) = self.stack.live();
            (render_live(&base, &look, amount, &adjust), (1.0 / k) as f32)
        };
        if self.compare_hold && self.stack.can_undo() {
            let Some(doc) = &self.document else { return };
            let mut prev = self.stack.clone();
            prev.undo();
            let proxy = doc.display_proxy.as_ref().unwrap_or(&doc.pixels);
            let k = proxy.width.max(proxy.height).max(1) as f64 / long as f64;
            let baked = if prev.has_structural() { prev.bake_scaled(proxy, k) } else { proxy.clone() };
            let (look, amount, adjust) = prev.live();
            let before = render_live(&baked, &look, amount, &adjust);
            pixels = foxy_core::resample::resize(&before, pixels.width, pixels.height, false);
        }
        let pixels = match self.view_rotation {
            90 => pixels.rotate90_cw(),
            180 => pixels.apply_orientation(3),
            270 => pixels.rotate90_ccw(),
            _ => pixels,
        };
        self.show_pixels(pixels, None, scale);
    }

    fn pending_op(&self) -> Option<Operation> {
        if self.edit_tab == 0 && self.straighten != 0.0 {
            let degrees = self.straighten;
            return Some(if self.sharp_edit() { Operation::SharpRotate { degrees } } else { Operation::Rotate { degrees } });
        }
        (!self.effect_id.is_empty()).then(|| Operation::Effect {
            id: self.effect_id.clone(),
            values: self.effect_values.clone(),
            mix: self.effect_mix,
            text: if self.effect_id == "caption" { self.caption_text.clone() } else { String::new() },
        })
    }

    pub fn preview_effect(&mut self) {
        self.editor.stale = true;
    }

    pub fn push_live(&mut self) {
        let op = Operation::Live { look_id: self.look_id.clone(), look_amount: self.look_amount, adjust: self.adjust.clone() };
        if self.session_dirty() {
            self.stack.push(op);
        } else {
            self.stack.push_new(op);
        }
        self.preview_effect();
    }

    pub fn prepare_editor(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Edit {
            return;
        }
        if matches!(self.edit_tab, 3 | 4) {
            self.ensure_thumbs(cx);
        }
        if !self.editor.stale || self.editor.busy || self.compare_hold {
            return;
        }
        self.editor.stale = false;
        let Some((base, k)) = self.work_base() else { return };
        let op = self.pending_op();
        let (look, amount, adjust) = self.stack.live();
        let epoch = self.editor.epoch;
        let shrink = self.slider_drag.is_some() && op.is_some() && self.effect_id != "denoise" && base.width.max(base.height) > 900;
        self.editor.busy = true;
        self.editor.stale = shrink;
        cx.spawn(async move |this, cx| {
            let (pixels, image, scale) = cx
                .background_executor()
                .spawn(async move {
                    let mut scale = (1.0 / k) as f32;
                    let small;
                    let src = if shrink {
                        small = base.resized_max(800);
                        scale *= base.width as f32 / small.width.max(1) as f32;
                        &small
                    } else {
                        &*base
                    };
                    let out = match op {
                        Some(op) => render_live(&apply_operation(src, &op), &look, amount, &adjust),
                        None => render_live(src, &look, amount, &adjust),
                    };
                    let image = rgba_to_render(&out);
                    (out, image, scale)
                })
                .await;
            this.update(cx, |this, cx| {
                this.editor.busy = false;
                if this.editor.epoch == epoch {
                    this.show_pixels(pixels, Some(image), scale);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn ensure_thumbs(&mut self, cx: &mut Context<Self>) {
        let effects = self.edit_tab == 4;
        let key = format!("{}|{effects}|{}", self.doc_serial, self.stack.structural_key());
        if self.editor.thumbs_key == key {
            return;
        }
        let Some((base, _)) = self.work_base() else { return };
        self.editor.thumbs_key = key.clone();
        self.retired.extend(self.editor.thumbs.drain().map(|(_, i)| i));
        cx.spawn(async move |this, cx| {
            let thumbs = cx
                .background_executor()
                .spawn(async move {
                    let side = base.width.min(base.height).max(1) as f32;
                    let (w, h) = (side / base.width.max(1) as f32, side / base.height.max(1) as f32);
                    let src = base.crop_norm((1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h).resized_max(112);
                    let mut out = vec![("", rgba_to_render(&src))];
                    if effects {
                        for e in all_effects().iter().filter(|e| !hidden(e.id)) {
                            out.push((e.id, rgba_to_render(&apply_effect(&src, e.id, &default_values(e), 1.0))));
                        }
                    } else {
                        for l in all_looks() {
                            out.push((l.id, rgba_to_render(&apply_look(&src, l.id, 1.0))));
                        }
                    }
                    out
                })
                .await;
            this.update(cx, |this, cx| {
                if this.editor.thumbs_key == key {
                    this.editor.thumbs = thumbs.into_iter().collect();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn tool_open(&self) -> bool {
        self.mode == Mode::Edit && self.edit_tab != HOME
    }

    fn session_dirty(&self) -> bool {
        self.edit_snapshot.as_ref().is_some_and(|s| s.recipe_key() != self.stack.recipe_key())
    }

    pub fn sync_live(&mut self) {
        (self.look_id, self.look_amount, self.adjust) = self.stack.live();
    }

    pub fn can_undo(&self) -> bool {
        self.stack.can_undo() && (!self.tool_open() || self.session_dirty())
    }

    pub fn step_history(&mut self, redo: bool) {
        if !redo && !self.can_undo() {
            return;
        }
        if if redo { self.stack.redo() } else { self.stack.undo() } {
            self.sync_live();
            self.after_stack_change();
        }
    }

    fn after_stack_change(&mut self) {
        if self.tool_open() {
            self.preview_effect();
        } else {
            self.refresh_preview();
        }
    }

    pub fn enter_edit(&mut self) {
        if self.document.as_ref().is_none_or(|d| d.is_animated()) {
            return;
        }
        self.mode = Mode::Edit;
        self.edit_tab = HOME;
        self.ocr_on = false;
        if self.view_rotation != 0 {
            self.view_rotation = 0;
            self.refresh_preview();
        }
    }

    fn open_tool(&mut self, tab: usize, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.edit_snapshot = Some(self.stack.clone());
        self.edit_tab = tab;
        self.sync_live();
        self.reset_tool_state();
        match tab {
            1 => {
                self.editor.resize_from = match &self.document {
                    Some(d) if !self.stack.has_structural() => (d.pixels.width, d.pixels.height),
                    _ => self.real_size(),
                };
                (self.resize_w, self.resize_h) = self.editor.resize_from;
                self.resize_keep = true;
            }
            5 => {
                self.editor.lens = None;
                self.editor.lens_filter.clear();
                self.editor.lens_off = [false; 3];
                self.editor.lens_guessed = false;
                (self.lens_distortion, self.lens_vignette, self.lens_chroma) = (0.0, 0.0, 0.0);
                self.lens_strength = 100.0;
                self.lens_autoscale = true;
                self.lens_maker.clear();
                self.camera_model.clear();
                self.lens_mode = "profile".into();
                let meta = self.document.as_ref().map(|d| d.metadata.clone()).unwrap_or_default();
                let focal = focal_mm(&meta.focal);
                self.editor.focal = if focal > 0.0 { focal } else { 35.0 };
                let aperture = exif_number(&meta.fnumber);
                self.editor.aperture = if aperture > 0.0 { aperture } else { 5.6 };
                if let Some((maker, model, crop, mount)) = guess_camera_labels(&meta.make, &meta.model) {
                    self.lens_maker = maker;
                    self.camera_model = model;
                    self.editor.crop = crop;
                    self.editor.mount = mount;
                    self.editor.lens_guessed = true;
                } else {
                    self.editor.crop = 0.0;
                    self.editor.mount.clear();
                }
                let mount = self.editor.mount.clone();
                cx.spawn(async move |this, cx| {
                    let found = cx.background_executor().spawn(async move { (foxy_core::lens::database_ready(), find_lens_for(&meta.lens, &mount)) }).await;
                    this.update(cx, |this, cx| {
                        this.editor.lens_ready = found.0;
                        if this.edit_tab == 5 {
                            if !found.0 {
                                this.lens_mode = "manual".into();
                            }
                            if let Some(l) = found.1 {
                                this.pick_lens(l);
                                this.editor.lens_guessed = true;
                            }
                            this.preview_lens();
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            _ => {}
        }
    }

    fn reset_tool_state(&mut self) {
        self.effect_id.clear();
        self.effect_values.clear();
        self.effect_mix = 1.0;
        self.straighten = 0.0;
        self.crop = FULL;
        self.crop_aspect = (0.0, 0.0);
        self.combo_open = None;
        self.text_edit = None;
    }

    pub fn close_tool(&mut self, apply: bool) {
        if self.edit_tab == HOME {
            return;
        }
        if apply {
            match self.edit_tab {
                0 => self.settle_crop(),
                1 => self.stack.push(Operation::Resize { width: self.resize_w.max(1), height: self.resize_h.max(1), nearest: self.sharp_edit(), enhance: self.resize_enhance && !self.sharp_edit() }),
                _ => {}
            }
            if let Some(op) = self.pending_op() {
                self.stack.push(op);
            }
        } else if let Some(stack) = self.edit_snapshot.take() {
            self.stack = stack;
        }
        self.edit_snapshot = None;
        self.edit_tab = HOME;
        self.reset_tool_state();
        self.sync_live();
        self.refresh_preview();
    }

    fn settle_crop(&mut self) {
        let (x, y, w, h) = self.crop;
        if self.straighten != 0.0 {
            if let Some(op) = self.pending_op() {
                self.stack.push(op);
            }
        } else if self.crop != FULL {
            self.stack.push(Operation::Crop { x, y, w, h });
        }
        self.straighten = 0.0;
        self.crop = FULL;
    }

    fn can_apply(&self) -> bool {
        match self.edit_tab {
            0 if self.effect_id.is_empty() => self.session_dirty() || self.straighten != 0.0 || self.crop != FULL,
            1 => (self.resize_w, self.resize_h) != self.editor.resize_from,
            2 | 3 => self.session_dirty(),
            4 if self.effect_id == "caption" => !self.caption_text.trim().is_empty(),
            _ => !self.effect_id.is_empty(),
        }
    }

    pub fn apply_tool(&mut self) {
        if self.can_apply() {
            self.close_tool(true);
        }
    }

    pub fn cropping(&self) -> bool {
        self.mode == Mode::Edit && self.edit_tab == 0 && self.effect_id.is_empty() && self.straighten == 0.0
    }

    fn crop_ratio(&self) -> Option<f32> {
        let (aw, ah) = self.crop_aspect;
        let (w, h) = self.real_size();
        (aw > 0.0 && ah > 0.0 && w > 0).then(|| aw / ah * h as f32 / w as f32)
    }

    pub fn lock_crop_aspect(&mut self) {
        let Some(ratio) = self.crop_ratio() else { return };
        let (x, y, w, h) = self.crop;
        let w = if matches!(self.crop_handle, Some(1 | 5)) { h * ratio } else { w };
        let w = w.min(1.0 - x).min((1.0 - y) * ratio);
        self.crop = (x, y, w, w / ratio);
    }

    pub fn end_crop_drag(&mut self) {
        if self.crop_drag.is_some() && self.crop_handle.is_none() && self.crop.2 <= 0.02 && self.crop.3 <= 0.02 {
            self.crop = FULL;
        }
    }

    pub fn edit_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let panel = div().w(px(PANEL_W)).flex_none().h_full().flex().flex_col().gap_3().p_3().bg(rgb(theme.surface)).border_l_1().border_color(rgb(theme.border));
        let title = |t: &str| div().font_weight(FontWeight::SEMIBOLD).child(self.t(t));
        let Some(&(glyph, name, _)) = TOOLS.get(self.edit_tab) else {
            let mut list = panel.child(title("Editar"));
            for (i, (glyph, name, hint)) in TOOLS.into_iter().enumerate() {
                list = list.child(
                    div()
                        .id(("tool", i))
                        .h(px(62.0))
                        .flex_none()
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_3()
                        .rounded(px(theme.radius / 2.0))
                        .bg(rgb(theme.surface_elevated))
                        .border_1()
                        .border_color(rgb(theme.border))
                        .hover(|s| s.border_color(rgb(theme.accent)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_tool(i, cx);
                            cx.notify();
                        }))
                        .child(icon(glyph, 26.0, theme.text))
                        .child(div().flex_1().min_w(px(0.0)).child(title(name).text_sm()).child(self.note(self.t(hint)).truncate()))
                        .child(icon("next", 16.0, theme.text_secondary)),
                );
            }
            return list;
        };
        let body = match self.edit_tab {
            0 => self.crop_tool(cx),
            1 => self.resize_tool(cx),
            2 => self.adjust_tool(cx),
            3 => self.filter_tool(cx),
            4 => self.effects_tool(cx),
            _ => self.lens_tool(cx),
        };
        let ready = self.can_apply();
        panel
            .child(div().flex_none().child(div().flex().items_center().gap_2().child(icon(glyph, 22.0, theme.accent)).child(title(name))).child(self.note(self.t("Aplica o cancela para volver"))))
            .child(body.flex_1().min_h(px(0.0)).flex().flex_col().gap_2())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgb(theme.border))
                    .child(self.button(cx, "tool-cancel", "Cancelar", false, |this, _| this.close_tool(false)).flex_1())
                    .child(
                        self.button(cx, "tool-apply", "Aplicar", true, move |this, _| {
                            if ready {
                                this.close_tool(true)
                            }
                        })
                        .flex_1()
                        .when(!ready, |el| el.opacity(0.4)),
                    ),
            )
    }

    pub fn button(&self, cx: &mut Context<Self>, id: impl Into<gpui::ElementId>, label: &str, primary: bool, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> gpui::Stateful<Div> {
        self.chip(cx, id, label, primary, act).flex().justify_center().py(px(6.0))
    }

    fn caption(&self, text: &str) -> Div {
        div().text_sm().text_color(rgb(self.theme.text_secondary)).child(self.t(text))
    }

    /// Slider row whose caption goes back to `def` on a double click.
    fn param_slider(&self, cx: &mut Context<Self>, id: (&'static str, usize), label: &str, shown: String, v: f64, (min, max, def): (f64, f64, f64), look: (bool, Option<[u32; 3]>), set: impl Fn(&mut Viewer, f64) + Clone + Send + Sync + 'static) -> Div {
        let theme = self.theme;
        let reset = set.clone();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .id((id.0, id.1 + 1000))
                    .flex()
                    .justify_between()
                    .text_sm()
                    .tooltip(tip(theme, self.t("Doble clic para restablecer")))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        if e.click_count() >= 2 {
                            reset(this, def);
                            cx.notify();
                        }
                    }))
                    .child(div().text_color(rgb(theme.text_secondary)).child(self.t(label)))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(if (v - def).abs() > 0.0005 { theme.accent } else { theme.text })).child(shown)),
            )
            .child(self.groove(cx, id, v, min, max, look.0, look.1, set))
    }

    fn fold(&self, cx: &mut Context<Self>, title: &'static str, closed_at_first: bool, body: impl FnOnce(&mut Context<Self>) -> Vec<gpui::AnyElement>) -> Div {
        let open = closed_at_first == self.editor.folded.contains(&title);
        let mut sec = div().flex().flex_col().flex_none().gap_2().pt_2().border_t_1().border_color(rgb(self.theme.border)).child(
            div()
                .id(title)
                .flex()
                .justify_between()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let f = &mut this.editor.folded;
                    match f.iter().position(|t| *t == title) {
                        Some(i) => drop(f.remove(i)),
                        None => f.push(title),
                    }
                    cx.notify();
                }))
                .child(self.t(title))
                .child(div().text_color(rgb(self.theme.text_secondary)).child(if open { "▴" } else { "▾" })),
        );
        if open {
            sec = sec.children(body(cx));
        }
        sec
    }

    fn crop_tool(&self, cx: &mut Context<Self>) -> Div {
        let frame = self.effect_id == "frame";
        let tabs = chips()
            .child(self.chip(cx, "c-crop", "Recorte", !frame, |this, _| {
                if !this.effect_id.is_empty() {
                    this.select_effect("");
                }
            }))
            .child(self.chip(cx, "c-frame", "Marco", frame, |this, _| {
                if this.effect_id.is_empty() {
                    this.settle_crop();
                    this.select_effect("frame");
                }
            }));
        let mut col = column();
        if frame {
            let Some(spec) = find_effect("frame") else { return col };
            let mut starts = chips();
            for (i, name) in ["Esquinas redondas", "Pegatina", "Marco blanco", "Círculo", "Insignia", "Entrada", "Con la foto de fondo"].into_iter().enumerate() {
                starts = starts.child(self.chip(cx, ("f-pre", i), name, false, move |this, _| {
                    this.effect_values = foxy_core::frame::frame_preset(name);
                    this.preview_effect();
                }));
            }
            col = col
                .child(self.note(self.t("Corta la foto con la forma que quieras y rodéala de contorno, sombra y fondo. La imagen crece para que todo entre; si quieres mantener el tamaño, actívalo abajo.")))
                .child(starts)
                .children(self.param_row(cx, &spec, 0));
            let shape = self.effect_values[0] as i32;
            if shape != 0 {
                col = col.child(self.note(self.t("La forma llena toda la foto: si quieres un círculo o un hexágono parejo, recórtala antes en 1:1.")));
            }
            if !matches!(shape, 1 | 7) {
                col = col.children(self.param_row(cx, &spec, 1)).children(self.param_row(cx, &spec, 2));
            }
            if shape == 0 {
                let mask = self.effect_values[3] as u32;
                let mut grid = div().flex().flex_wrap().gap_1().w(px(72.0)).flex_none();
                for bit in [1u32, 2, 8, 4] {
                    grid = grid.child(self.chip(cx, ("f-corner", bit as usize), "", mask & bit != 0, move |this, _| this.set_effect(3, (mask ^ bit) as f64)).w(px(34.0)).h(px(26.0)));
                }
                col = col.child(div().flex().items_center().gap_3().child(grid).child(self.note(self.t("Toca cada esquina para redondearla o dejarla recta.")).flex_1()));
            }
            for (title, range) in [("Contorno", 4..8), ("Margen", 8..10), ("Sombra", 10..15), ("Fondo", 15..21)] {
                col = col.child(self.fold(cx, title, false, |cx| range.filter_map(|i| self.param_row(cx, &spec, i)).map(|d| d.into_any_element()).collect()));
            }
            col = col.child(self.button(cx, "f-reset", "Valores iniciales", false, |this, _| this.select_effect("frame")));
        } else {
            let border = rgb(self.theme.border);
            let mut aspects = div().flex().gap_1();
            for (glyph, label, aw, ah) in [("aspect-free", "Libre", 0.0, 0.0), ("aspect-1-1", "1:1", 1.0, 1.0), ("aspect-4-3", "4:3", 4.0, 3.0), ("aspect-16-9", "16:9", 16.0, 9.0), ("aspect-3-4", "3:4", 3.0, 4.0)] {
                aspects = aspects.child(
                    self.tool(cx, glyph, glyph, label, self.crop_aspect == (aw, ah), move |this, _| {
                        this.crop_aspect = (aw, ah);
                        if let Some(r) = this.crop_ratio() {
                            let (x, y, w, h) = this.crop;
                            this.crop = fit_ratio(r, w.max(h * r), x + w / 2.0, y + h / 2.0);
                        }
                    })
                    .flex_1()
                    .border_1()
                    .border_color(border),
                );
            }
            let mut turns = div().flex().gap_1();
            for (glyph, label, op) in [
                ("rotate-left", "Rotar a la izquierda", Operation::Rotate { degrees: 270.0 }),
                ("rotate-right", "Rotar a la derecha", Operation::Rotate { degrees: 90.0 }),
                ("flip-h", "Voltear horizontal", Operation::Flip { horizontal: true, vertical: false }),
                ("flip-v", "Voltear vertical", Operation::Flip { horizontal: false, vertical: true }),
            ] {
                turns = turns.child(
                    self.tool(cx, glyph, glyph, label, false, move |this, _| {
                        this.stack.push(op.clone());
                        let (x, y, w, h) = this.crop;
                        this.crop = match op {
                            Operation::Rotate { degrees } if degrees == 90.0 => (1.0 - y - h, x, h, w),
                            Operation::Rotate { degrees } if degrees == 270.0 => (y, 1.0 - x - w, h, w),
                            Operation::Flip { horizontal: true, .. } => (1.0 - x - w, y, w, h),
                            Operation::Flip { vertical: true, .. } => (x, 1.0 - y - h, w, h),
                            _ => this.crop,
                        };
                        this.preview_effect();
                    })
                    .flex_1()
                    .border_1()
                    .border_color(border),
                );
            }
            col = col
                .child(self.caption("Recorte - arrastra el rectángulo o sus bordes/esquinas sobre la imagen"))
                .child(aspects)
                .child(self.caption("Transformar"))
                .child(turns)
                .child(self.param_slider(cx, ("c-tilt", 0), "Enderezar", signed(self.straighten, -45.0, "°"), self.straighten, (-45.0, 45.0, 0.0), (false, None), |this, v| {
                    let v = snap(v, 0.0, 2.0).round();
                    if v != this.straighten {
                        this.straighten = v;
                        this.preview_effect();
                    }
                }));
        }
        div().child(tabs).child(scroller("crop-body").child(col))
    }

    pub fn set_size(&mut self, by_width: bool, v: f64) {
        let (ow, oh) = (self.editor.resize_from.0.max(1) as f64, self.editor.resize_from.1.max(1) as f64);
        let fit = |v: f64| v.round().clamp(1.0, 20000.0) as u32;
        if by_width {
            self.resize_w = fit(v);
            if self.resize_keep {
                self.resize_h = fit(v * oh / ow);
            }
        } else {
            self.resize_h = fit(v);
            if self.resize_keep {
                self.resize_w = fit(v * ow / oh);
            }
        }
    }

    pub fn size_typed(&mut self, field: &str) {
        if let Ok(v) = self.editor.size_text.parse::<u32>()
            && v > 0
        {
            self.set_size(field == "resize-w", v.min(20000) as f64);
        }
    }

    fn resize_tool(&self, cx: &mut Context<Self>) -> Div {
        let (ow, oh) = self.editor.resize_from;
        let line = |label: &str, value: gpui::AnyElement| div().flex().items_center().gap_2().child(self.caption(label).w(px(150.0))).child(value);
        let mut col = column()
            .child(line("Tamaño original (px)", div().text_sm().child(format!("{ow} x {oh}")).into_any_element()))
            .child(line("Tamaño resultante (px)", div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} x {}", self.resize_w, self.resize_h)).into_any_element()));
        let mut sizes = div().flex().items_center().gap_2();
        let mut fields = div().flex().flex_col().gap_2().flex_1();
        for (id, label, v, by_width) in [("resize-w", "Ancho", self.resize_w, true), ("resize-h", "Alto", self.resize_h, false)] {
            let text = if self.text_edit == Some(id) { self.editor.size_text.clone() } else { v.to_string() };
            fields = fields.child(
                div().flex().items_center().gap_2().child(self.caption(label).w(px(50.0))).child(
                    self.text_field(cx, id, &text, &v.to_string()).w(px(120.0)).cursor_ew_resize().on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        this.resize_scrub = Some((by_width, f32::from(event.position.x), if by_width { this.resize_w } else { this.resize_h }));
                        cx.notify();
                    })),
                ),
            );
        }
        let theme = self.theme;
        sizes = sizes.child(fields).child(
            div()
                .id("r-keep")
                .w(px(32.0))
                .h(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme.radius / 2.0))
                .bg(rgb(if self.resize_keep { theme.accent } else { theme.surface_elevated }))
                .border_1()
                .border_color(rgb(if self.resize_keep { theme.accent } else { theme.border }))
                .cursor_pointer()
                .tooltip(tip(theme, self.t("Mantener proporción")))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.resize_keep = !this.resize_keep;
                    if this.resize_keep {
                        this.set_size(true, this.resize_w as f64);
                    }
                    cx.notify();
                }))
                .child(icon(if self.resize_keep { "link" } else { "link-off" }, 18.0, if self.resize_keep { theme.accent_text } else { theme.text })),
        );
        col = col.child(sizes);
        let pct = self.resize_w as f64 / ow.max(1) as f64 * 100.0;
        let top = if self.sharp_edit() { 800.0 } else { 120.0 };
        col = col
            .child(
                self.param_slider(cx, ("r-pct", 0), "Escala", format!("{pct:.0}%"), pct, (1.0, top, 100.0), (false, None), |this, v| {
                    if this.resize_keep {
                        let k = snap(v, 100.0, 4.0).round() / 100.0;
                        let (w, h) = this.editor.resize_from;
                        this.resize_w = ((w as f64 * k).round() as u32).max(1);
                        this.resize_h = ((h as f64 * k).round() as u32).max(1);
                    }
                })
                .when(!self.resize_keep, |el| el.opacity(0.5)),
            );
        if self.sharp_edit() {
            col = col.child(self.note(self.t("Modo pixel: se redimensiona sin suavizar (vecino más cercano), así los píxeles no se mezclan.")));
        } else {
            col = col.child(self.check(cx, "r-enhance", "Mejorar nitidez al ampliar", self.resize_enhance, |this, _| this.resize_enhance = !this.resize_enhance));
        }
        div().child(scroller("resize-body").child(col))
    }

    fn adjust_rows(&self, cx: &mut Context<Self>, id: &'static str, rows: &[(&'static str, AdjustField)]) -> Vec<gpui::AnyElement> {
        let mut copy = self.adjust.clone();
        rows.iter()
            .enumerate()
            .map(|(i, &(label, field))| {
                let v = *field(&mut copy);
                let (min, shown, look) = match label {
                    "Temperatura" => {
                        let k = 6500.0 - v * if v >= 0.0 { 4500.0 } else { 5500.0 };
                        (-1.0, format!("{} K", (k / 10.0).round() * 10.0), (true, Some([0xff8a1f, 0xdcdcdc, 0x3f8cff])))
                    }
                    "Matiz" => (-1.0, signed(v * 100.0, -1.0, ""), (false, Some([0xe040c0, 0xdcdcdc, 0x3fc850]))),
                    "Tono" => (-1.0, signed(v * 180.0, -1.0, "°"), (false, None)),
                    "Nitidez" => (0.0, signed(v * 100.0, 0.0, ""), (false, None)),
                    _ => (-1.0, signed(v * 100.0, -1.0, ""), (false, None)),
                };
                self.param_slider(cx, (id, i), label, shown, v, (min, 1.0, 0.0), look, move |this, v| {
                    let v = (snap(v, 0.0, 0.04) * 100.0).round() / 100.0;
                    let slot = field(&mut this.adjust);
                    if *slot != v {
                        *slot = v;
                        this.push_live();
                    }
                })
                .into_any_element()
            })
            .collect()
    }

    fn adjust_tool(&self, cx: &mut Context<Self>) -> Div {
        let mut auto = div().flex().gap_1();
        for (label, hint, kind) in [
            ("Color", "Neutraliza una dominante de color", AutoKind::Color),
            ("Niveles", "Estira cada canal de color por separado", AutoKind::Levels),
            ("Contraste", "Estira el brillo al rango completo", AutoKind::Contrast),
        ] {
            auto = auto.child(
                self.button(cx, ("auto", kind as usize), label, self.auto_on[kind as usize], move |this, _| {
                    if let Some((base, _)) = this.work_base() {
                        this.adjust = auto_adjusted(this.adjust.clone(), &base, kind);
                        this.auto_on[kind as usize] = true;
                        this.push_live();
                    }
                })
                .flex_1()
                .tooltip(tip(self.theme, self.t(hint))),
            );
        }
        let light: [(&str, AdjustField); 8] = [
            ("Exposición", |a| &mut a.exposure),
            ("Brillo", |a| &mut a.brightness),
            ("Contraste", |a| &mut a.contrast),
            ("Luces", |a| &mut a.highlights),
            ("Sombras", |a| &mut a.shadows),
            ("Blancos", |a| &mut a.whites),
            ("Negros", |a| &mut a.blacks),
            ("Gamma", |a| &mut a.gamma),
        ];
        let color: [(&str, AdjustField); 5] = [("Temperatura", |a| &mut a.temperature), ("Matiz", |a| &mut a.tint), ("Saturación", |a| &mut a.saturation), ("Intensidad", |a| &mut a.vibrance), ("Tono", |a| &mut a.hue)];
        let detail: [(&str, AdjustField); 2] = [("Claridad", |a| &mut a.clarity), ("Nitidez", |a| &mut a.sharpness)];
        let col = column()
            .child(self.adjust_histogram(cx))
            .child(div().flex().flex_col().gap_1().child(self.caption("Automático")).child(auto))
            .child(self.fold(cx, "Luz", false, |cx| self.adjust_rows(cx, "a-light", &light)))
            .child(self.fold(cx, "Color", false, |cx| self.adjust_rows(cx, "a-color", &color)))
            .child(self.fold(cx, "Detalle", false, |cx| self.adjust_rows(cx, "a-detail", &detail)))
            .child(self.fold(cx, "Niveles", true, |cx| {
                let (b, w) = (self.adjust.out_black, self.adjust.out_white);
                vec![
                    self.levels_editor(cx).into_any_element(),
                    self.param_slider(cx, ("a-out", 0), "Salida: negro", format!("{:.0}", b * 255.0), b, (0.0, 1.0, 0.0), (false, None), |this, v| {
                        this.adjust.out_black = v;
                        this.push_live();
                    })
                    .into_any_element(),
                    self.param_slider(cx, ("a-out", 1), "Salida: blanco", format!("{:.0}", w * 255.0), w, (0.0, 1.0, 1.0), (false, None), |this, v| {
                        this.adjust.out_white = v;
                        this.push_live();
                    })
                    .into_any_element(),
                    self.button(cx, "a-lv-reset", "Restablecer niveles", false, |this, _| {
                        let d = AdjustOp::default();
                        (this.adjust.levels, this.adjust.out_black, this.adjust.out_white) = (d.levels, d.out_black, d.out_white);
                        this.push_live();
                    })
                    .into_any_element(),
                ]
            }))
            .child(self.fold(cx, "Curvas", true, |cx| {
                vec![
                    self.curves_editor(cx).into_any_element(),
                    self.button(cx, "a-cv-reset", "Restablecer curva", false, |this, _| {
                        this.adjust.curves[this.curves_channel.min(3)].clear();
                        this.push_live();
                    })
                    .into_any_element(),
                ]
            }))
            .child(self.button(cx, "a-reset", "Restablecer ajustes", false, |this, _| {
                if !this.adjust.is_identity() {
                    this.adjust = AdjustOp::default();
                    this.push_live();
                }
            }));
        div().child(scroller("adjust-body").child(col))
    }

    fn gallery(&self, cx: &mut Context<Self>, groups: &[(&'static str, &'static str)], items: Vec<(&'static str, &'static str, &'static str)>, effects: bool) -> Div {
        let theme = self.theme;
        let (group, current) = if effects { (&self.effect_group, &self.effect_id) } else { (&self.look_group, &self.look_id) };
        let mut row = chips();
        for (i, &(id, name)) in groups.iter().enumerate() {
            row = row.child(self.chip(cx, ("grp", i), name, group == id, move |this, _| {
                *(if effects { &mut this.effect_group } else { &mut this.look_group }) = id.into();
            }));
        }
        let mut grid = div().flex().flex_wrap().gap(px(6.0));
        for (id, name, _) in std::iter::once(("", "Ninguno", "")).chain(items.into_iter().filter(|i| group.is_empty() || group == i.2)) {
            let on = current == id;
            grid = grid.child(
                div()
                    .id(if id.is_empty() { "none" } else { id })
                    .w(px(94.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .cursor_pointer()
                    .tooltip(tip(theme, self.t(name)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if effects {
                            this.select_effect(id);
                        } else if this.look_id != id {
                            this.look_id = id.into();
                            this.push_live();
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(94.0))
                            .p(px(1.0))
                            .overflow_hidden()
                            .rounded(px(theme.radius / 2.0))
                            .bg(rgb(theme.surface_elevated))
                            .border_2()
                            .border_color(rgb(if on { theme.accent } else { theme.border }))
                            .children(self.editor.thumbs.get(id).map(|t| img(t.clone()).size_full().object_fit(gpui::ObjectFit::Cover))),
                    )
                    .child(div().w_full().text_center().truncate().text_xs().text_color(rgb(if on { theme.text } else { theme.text_secondary })).child(self.t(name))),
            );
        }
        column().child(row).child(grid)
    }

    fn filter_tool(&self, cx: &mut Context<Self>) -> Div {
        let groups = [("", "Todos"), ("cine", "Cine"), ("retro", "Retro"), ("bn", "B/N"), ("duotono", "Duotono"), ("color", "Color")];
        let items = all_looks().into_iter().map(|l| (l.id, l.name, l.group)).collect();
        div().child(scroller("look-body").child(self.gallery(cx, &groups, items, false))).child(
            self.param_slider(cx, ("l-amt", 0), "Cantidad", format!("{:.0}", self.look_amount * 100.0), self.look_amount, (0.0, 1.0, 1.0), (false, None), |this, v| {
                if !this.look_id.is_empty() {
                    this.look_amount = v;
                    this.push_live();
                }
            })
            .mx_1()
            .when(self.look_id.is_empty(), |el| el.opacity(0.5)),
        )
    }

    fn select_effect(&mut self, id: &str) {
        self.effect_id = id.into();
        self.effect_mix = 1.0;
        self.combo_open = None;
        self.effect_values = if id == "frame" { foxy_core::frame::default_frame_values() } else { find_effect(id).map(|s| default_values(&s)).unwrap_or_default() };
        self.text_edit = (id == "caption").then_some("caption");
        self.preview_effect();
    }

    fn set_effect(&mut self, i: usize, v: f64) {
        if let Some(slot) = self.effect_values.get_mut(i)
            && *slot != v
        {
            *slot = v;
            self.preview_effect();
        }
    }

    fn param_row(&self, cx: &mut Context<Self>, spec: &EffectSpec, i: usize) -> Option<Div> {
        let p = spec.params.get(i)?;
        if !param_shown(spec, &self.effect_values, i) {
            return None;
        }
        let v = *self.effect_values.get(i)?;
        if let Some(options) = choice_options(spec.id, p.label) {
            let current = v.round() as usize;
            let picker = if options.len() > 5 || options.concat().chars().count() > 36 {
                self.combo(cx, p.label, options, current, move |this, o| this.set_effect(i, o as f64))
            } else {
                let mut row = chips();
                for (o, name) in options.iter().enumerate() {
                    row = row.child(self.chip(cx, ("fxc", i * 64 + o), name, o == current, move |this, _| this.set_effect(i, o as f64)));
                }
                row
            };
            return Some(div().flex().flex_col().flex_none().gap_1().child(self.caption(p.label)).child(picker));
        }
        if p.max >= 16_777_215.0 {
            return Some(self.color_well(cx, p.label, p.label, v.round() as u32, move |this, c| this.set_effect(i, c as f64)));
        }
        if param_toggle(p) {
            let on = v >= 0.5;
            return Some(div().flex_none().child(self.check(cx, ("fxt", i), p.label, on, move |this, _| this.set_effect(i, if on { 0.0 } else { 1.0 }))));
        }
        let (min, max) = (p.min, p.max);
        let row = self.param_slider(cx, ("fxs", i), p.label, signed(v, min, suffix(spec.id, p.label)), v, (min, max, p.def), (false, None), move |this, v| this.set_effect(i, v.round()));
        let row = if p.hint.is_empty() { row } else { div().child(row.id(("fxh", i)).tooltip(tip(self.theme, self.t(p.hint)))) };
        if p.label == "Semilla" {
            let dice = self
                .chip(cx, "fx-dice", "Aleatoria", false, move |this, _| {
                    let span = (max - min) as u64;
                    this.set_effect(i, min + (((v - min) as u64 + 1 + (seed() / 100) % span.max(1)) % (span + 1)) as f64);
                })
                .tooltip(tip(self.theme, self.t("Prueba otra disposición al azar")));
            return Some(div().flex().items_center().gap_3().flex_none().child(row.flex_1()).child(dice));
        }
        Some(row)
    }

    fn effects_tool(&self, cx: &mut Context<Self>) -> Div {
        let groups = [("", "Todos"), ("blur", "Desenfoque"), ("style", "Estilo"), ("color", "Color"), ("pattern", "Dibujo"), ("light", "Luz"), ("distort", "Distorsión"), ("finish", "Acabado")];
        let items = all_effects().into_iter().filter(|e| !hidden(e.id)).map(|e| (e.id, e.name, e.group)).collect();
        let spec = find_effect(&self.effect_id);
        let top = column()
            .when(spec.is_none(), |el| el.child(self.caption("Elige un efecto para ver cómo queda en toda la imagen. Hasta que lo apliques, no cambia nada.")))
            .child(self.gallery(cx, &groups, items, true));
        let page = div().child(scroller("fx-body").child(top));
        let Some(spec) = spec else { return page };
        let theme = self.theme;
        let mut col = column().child(
            div()
                .flex()
                .justify_between()
                .text_sm()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(self.t(spec.name)))
                .when(self.editor.busy, |el| el.child(div().text_color(rgb(theme.accent)).child(self.t("Calculando…")))),
        );
        let list = presets(spec.id);
        if !list.is_empty() {
            let mut row = chips();
            for (i, preset) in list.iter().enumerate() {
                let id = spec.id;
                row = row.child(self.chip(cx, ("fx-pre", i), preset.0, false, move |this, _| {
                    if let Some(s) = find_effect(id) {
                        apply_preset(&s, preset, &mut this.effect_values);
                        this.preview_effect();
                    }
                }));
            }
            col = col.child(div().flex().flex_col().gap_1().child(self.caption("Preajustes")).child(row));
        }
        if spec.id == "caption" {
            col = col.child(div().flex().flex_col().gap_1().child(self.caption("Texto")).child(self.text_field(cx, "caption", &self.caption_text, "Escribe el texto de la leyenda").min_h(px(56.0)).whitespace_normal()));
        }
        for i in display_order(&spec) {
            col = col.children(self.param_row(cx, &spec, i));
        }
        if !matches!(spec.id, "stretch" | "perspective" | "caption") {
            col = col.child(self.param_slider(cx, ("fx-mix", 0), "Mezcla", format!("{:.0}%", self.effect_mix * 100.0), self.effect_mix, (0.0, 1.0, 1.0), (false, None), |this, v| {
                this.effect_mix = snap(v, 1.0, 0.03);
                this.preview_effect();
            }));
        }
        if !spec.params.is_empty() {
            let id = spec.id;
            col = col.child(self.button(cx, "fx-reset", "Valores iniciales", false, move |this, _| this.select_effect(id)));
        }
        page.child(div().id("fx-params").flex_none().max_h(relative(0.58)).overflow_y_scroll().px_1().pt_2().border_t_1().border_color(rgb(theme.border)).child(col))
    }

    fn focal_range(&self) -> (f64, f64) {
        let Some(l) = &self.editor.lens else { return (10.0, 200.0) };
        let all = l.dist.iter().map(|d| d.focal).chain(l.tca.iter().map(|d| d.focal)).chain(l.vig.iter().map(|d| d.focal));
        all.fold((f64::MAX, 0.0), |(a, b), f| (a.min(f), b.max(f)))
    }

    fn pick_lens(&mut self, lens: LensProfile) {
        self.editor.lens = Some(lens);
        self.editor.lens_guessed = false;
        let (lo, hi) = self.focal_range();
        if lo <= hi {
            self.editor.focal = self.editor.focal.clamp(lo, hi);
        }
    }

    fn preview_lens(&mut self) {
        let manual = self.lens_mode == "manual";
        let mut values = if manual {
            manual_values(self.lens_distortion, self.lens_vignette, self.lens_chroma)
        } else if let Some(l) = &self.editor.lens {
            let mut l = l.clone();
            let [d, t, v] = self.editor.lens_off;
            if d {
                l.dist.clear();
            }
            if t {
                l.tca.clear();
            }
            if v {
                l.vig.clear();
            }
            profile_values(&l, self.editor.focal, self.editor.aperture, if self.editor.crop > 0.0 { self.editor.crop } else { l.crop }, self.lens_strength / 100.0)
        } else {
            self.effect_id.clear();
            self.preview_effect();
            return;
        };
        if !self.lens_autoscale {
            values[14] = 0.0;
        }
        self.effect_id = "lens".into();
        self.effect_values = values;
        self.preview_effect();
    }

    fn lens_tool(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.editor;
        let manual = self.lens_mode == "manual";
        let mut col = column()
            .child(self.caption("Corrige la distorsión, las franjas de color y el oscurecimiento de las esquinas con el perfil de tu cámara y tu objetivo."))
            .child(
                chips()
                    .child(self.chip(cx, "ln-p", "Con perfil", !manual, |this, _| {
                        this.lens_mode = "profile".into();
                        this.preview_lens();
                    }))
                    .child(self.chip(cx, "ln-m", "A mano", manual, |this, _| {
                        this.lens_mode = "manual".into();
                        this.preview_lens();
                    })),
            );
        let autoscale = self.check(cx, "ln-auto", "Quitar los bordes vacíos", self.lens_autoscale, |this, _| {
            this.lens_autoscale = !this.lens_autoscale;
            this.preview_lens();
        });
        if manual {
            type Field = fn(&mut Viewer) -> &mut f64;
            let rows: [(&str, f64, Field, &str); 3] = [
                ("Distorsión", self.lens_distortion, |t| &mut t.lens_distortion, "Positivo corrige un barril (líneas curvadas hacia afuera)."),
                ("Franjas de color", self.lens_chroma, |t| &mut t.lens_chroma, ""),
                ("Esquinas", self.lens_vignette, |t| &mut t.lens_vignette, "Positivo aclara las esquinas, negativo las oscurece."),
            ];
            col = col.child(self.note(self.t("Para objetivos que no están en la base: ajusta cada cosa mirando la imagen.")));
            for (i, (label, v, field, hint)) in rows.into_iter().enumerate() {
                col = col.child(self.param_slider(cx, ("ln-s", i), label, signed(v * 100.0, -1.0, ""), v, (-1.0, 1.0, 0.0), (false, None), move |this, v| {
                    *field(this) = (snap(v, 0.0, 0.04) * 100.0).round() / 100.0;
                    this.preview_lens();
                }));
                if !hint.is_empty() {
                    col = col.child(self.note(self.t(hint)));
                }
            }
            return div().child(scroller("lens-body").child(col.child(autoscale)));
        }
        if !e.lens_ready {
            return div().child(col.child(self.note(self.t("Cargando la base de cámaras y objetivos…"))));
        }
        let makers = camera_makers();
        let maker_at = makers.iter().position(|m| *m == self.lens_maker);
        let mut maker_names: Vec<String> = makers.clone();
        if maker_at.is_none() {
            maker_names.insert(0, self.t("Marca…"));
        }
        let names: Vec<&str> = maker_names.iter().map(String::as_str).collect();
        col = col.child(self.caption("Cámara")).child(self.combo(cx, "ln-maker", &names, maker_at.map(|i| i + usize::from(maker_names.len() > makers.len())).unwrap_or(0), {
            let makers = makers.clone();
            let placeholder = maker_at.is_none();
            move |this, i| {
                if placeholder && i == 0 {
                    return;
                }
                this.lens_maker = makers[i - usize::from(placeholder)].clone();
                this.camera_model.clear();
                this.editor.mount.clear();
                this.editor.lens_guessed = false;
                this.preview_lens();
            }
        }));
        if !self.lens_maker.is_empty() {
            let models = camera_models(&self.lens_maker);
            let model_at = models.iter().position(|m| *m == self.camera_model);
            let mut model_names = models.clone();
            if model_at.is_none() {
                model_names.insert(0, self.t("Modelo…"));
            }
            let names: Vec<&str> = model_names.iter().map(String::as_str).collect();
            col = col.child(self.combo(cx, "ln-camera", &names, model_at.map(|i| i + usize::from(model_names.len() > models.len())).unwrap_or(0), {
                let models = models.clone();
                let placeholder = model_at.is_none();
                move |this, i| {
                    if placeholder && i == 0 {
                        return;
                    }
                    this.camera_model = models[i - usize::from(placeholder)].clone();
                    this.editor.lens_guessed = false;
                    if let Some((crop, mount)) = camera_info(&this.lens_maker, &this.camera_model) {
                        this.editor.crop = crop;
                        this.editor.mount = mount;
                    }
                    this.preview_lens();
                }
            }));
        }
        if e.lens_guessed {
            col = col.child(self.note(self.t("Cámara y objetivo reconocidos por los datos de la foto.")));
        }
        let mut models: Vec<String> = lens_models_matching("", &e.mount, &e.lens_filter).into_iter().take(400).collect();
        let none = models.is_empty();
        let chosen = e.lens.as_ref().map(|l| l.model.clone());
        match &chosen {
            Some(c) if !models.contains(c) => models.insert(0, c.clone()),
            Some(_) => {}
            None => models.insert(0, self.t("Elige un objetivo…")),
        }
        let at = chosen.as_ref().and_then(|c| models.iter().position(|m| m == c)).unwrap_or(0);
        let names: Vec<&str> = models.iter().map(String::as_str).collect();
        col = col.child(self.caption("Objetivo")).child(self.text_field(cx, "lens-filter", &e.lens_filter, "Buscar (por ejemplo 18-55, 50mm, nikkor)…")).child(self.combo(cx, "ln-model", &names, at, {
            let models = models.clone();
            move |this, i| {
                if (i > 0 || chosen.is_some())
                    && let Some(l) = find_lens_for(&models[i], &this.editor.mount)
                {
                    this.pick_lens(l);
                    this.preview_lens();
                }
            }
        }));
        if none {
            col = col.child(self.note(self.t("No hay objetivos que coincidan.")));
        }
        if let Some(l) = &e.lens {
            let has = [!l.dist.is_empty(), !l.tca.is_empty(), !l.vig.is_empty()];
            let mark = |b: bool| if b { "✓" } else { "✗" };
            col = col.child(self.note(self.t("Perfil: distorsión %1 · aberración %2 · viñeta %3").replace("%1", mark(has[0])).replace("%2", mark(has[1])).replace("%3", mark(has[2]))));
            if calibrated_on_other_sensor(l, if e.crop > 0.0 { e.crop } else { l.crop }) {
                col = col.child(self.note(self.t("La distorsión de esta lente está calibrada en un sensor de otro tamaño.")));
            }
            let (lo, hi) = self.focal_range();
            if !l.kind.is_empty() && l.kind != "rectilinear" {
                col = col.child(self.note(self.t("Objetivo de tipo %1: solo se corrige la forma, no se cambia la proyección.").replace("%1", &l.kind)));
            }
            if lo < hi {
                col = col.child(self.slider(cx, "ln-focal", "Distancia focal", format!("{:.0} mm", e.focal), e.focal, lo, hi, |this, v| {
                    this.editor.focal = v.round();
                    this.preview_lens();
                }));
            }
            col = col.child(self.slider(cx, "ln-aperture", "Apertura", format!("f/{:.1}", e.aperture), e.aperture, 1.0, 32.0, |this, v| {
                this.editor.aperture = (v * 10.0).round() / 10.0;
                this.preview_lens();
            }));
            for (i, label) in ["Corregir la distorsión", "Quitar las franjas de color", "Corregir las esquinas oscuras"].into_iter().enumerate() {
                if has[i] {
                    col = col.child(self.check(cx, ("ln-use", i), label, !e.lens_off[i], move |this, _| {
                        this.editor.lens_off[i] ^= true;
                        this.preview_lens();
                    }));
                }
            }
            col = col.child(autoscale).child(self.param_slider(cx, ("ln-str", 0), "Fuerza", format!("{:.0}%", self.lens_strength), self.lens_strength, (0.0, 100.0, 100.0), (false, None), |this, v| {
                this.lens_strength = v.round();
                this.preview_lens();
            }));
        }
        div().child(scroller("lens-body").child(col))
    }
}

#[cfg(test)]
mod tests {
    #[::core::prelude::v1::test]
    fn crop_ratio_stays_inside() {
        let (x, y, w, h) = super::fit_ratio(0.5, 1.0, 0.9, 0.5);
        assert_eq!((x, y, w, h), (0.5, 0.0, 0.5, 1.0));
    }
}
