use super::ui::*;
use super::*;
use foxy_core::collage::{self, Collage, Content, Divider, Rect, Style, Template};
use gpui::AnyElement;

const FORMATS: [(&str, &str); 3] = [("PNG", "png"), ("JPG", "jpg"), ("WebP", "webp")];
const HANDLES: [(f32, f32); 8] = [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (1.0, 0.5), (1.0, 1.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.5)];

enum Drag {
    Pan(usize),
    Move(usize),
    Resize(usize),
    Divider(Divider),
}

pub struct CollageStudio {
    doc: Collage,
    cache: HashMap<PathBuf, Option<Arc<foxy_core::Pixels>>>,
    preview: Option<Arc<RenderImage>>,
    stale: bool,
    frame: Arc<Cell<(f32, f32, f32, f32)>>,
    drag: Option<(Drag, f32, f32)>,
    format: usize,
    quality: u8,
    templates: Vec<Template>,
    pub template_name: String,
    confirm_clear: bool,
    exporting: bool,
    result: String,
    saved: Option<PathBuf>,
    opened: bool,
    pub dirty: bool,
}

fn templates_file() -> PathBuf {
    foxy_core::settings::config_dir().join("collage-templates.json")
}

impl Default for CollageStudio {
    fn default() -> Self {
        Self {
            doc: Collage::default(),
            cache: HashMap::new(),
            preview: None,
            stale: true,
            frame: Arc::new(Cell::new((0.0, 0.0, 1.0, 1.0))),
            drag: None,
            format: 0,
            quality: 92,
            templates: Vec::new(),
            template_name: String::new(),
            confirm_clear: false,
            exporting: false,
            result: String::new(),
            saved: None,
            opened: false,
            dirty: false,
        }
    }
}

/// Divider in canvas fractions: (position, from, to).
fn divider_on_canvas(d: &Divider, a: Rect) -> (f32, f32, f32) {
    if d.vertical {
        (a.x + d.pos * a.w, a.y + d.from * a.h, a.y + d.to * a.h)
    } else {
        (a.y + d.pos * a.h, a.x + d.from * a.w, a.x + d.to * a.w)
    }
}

fn mini_layout(rects: &[Rect], color: u32) -> gpui::Div {
    let s = 40.0;
    div().relative().size(px(s)).children(rects.iter().map(|r| at(r.x * s + 1.0, r.y * s + 1.0, r.w * s - 2.0, r.h * s - 2.0).bg(rgb(color)).rounded(px(1.5))))
}

impl CollageStudio {
    pub fn release(&mut self, retired: &mut Vec<Arc<RenderImage>>) {
        retired.extend(self.preview.take());
        self.cache.clear();
        self.doc = Collage::default();
        self.stale = true;
        self.opened = false;
        self.dirty = false;
    }

    pub fn has_work(&self) -> bool {
        self.dirty && self.doc.cells.iter().any(|c| c.content.path.is_some())
    }

    fn local(&self, pos: Point<GpuiPixels>) -> (f32, f32, f32, f32) {
        let (bx, by, bw, bh) = self.frame.get();
        let (x, y) = xy(pos);
        (x - bx, y - by, bw, bh)
    }

    fn edit(&mut self, f: impl FnOnce(&mut Collage)) {
        f(&mut self.doc);
        self.stale = true;
        self.dirty = true;
    }

    fn content(&mut self) -> &mut Content {
        self.stale = true;
        self.dirty = true;
        let i = self.doc.selected.min(self.doc.cells.len() - 1);
        &mut self.doc.cells[i].content
    }

    fn style(&mut self) -> &mut Style {
        self.stale = true;
        self.dirty = true;
        &mut self.doc.style
    }

    fn press(&mut self, e: &MouseDownEvent) {
        let (x, y, w, h) = self.local(e.position);
        let (nx, ny) = (x / w, y / h);
        let left = e.button == MouseButton::Left;
        if left && self.doc.free {
            let r = self.doc.canvas_rect(self.doc.selected);
            if let Some(k) = HANDLES.iter().position(|(fx, fy)| ((r.x + r.w * fx) * w - x).abs() < 9.0 && ((r.y + r.h * fy) * h - y).abs() < 9.0) {
                self.drag = Some((Drag::Resize(k), x, y));
                return;
            }
        }
        if left {
            let a = self.doc.canvas_area();
            let hit = self.doc.dividers().into_iter().find(|d| {
                let (p, from, to) = divider_on_canvas(d, a);
                let (across, along, sa, sl) = if d.vertical { (x, y, w, h) } else { (y, x, h, w) };
                (across - p * sa).abs() < 9.0 && along >= from * sl - 4.0 && along <= to * sl + 4.0
            });
            if let Some(d) = hit {
                self.drag = Some((Drag::Divider(d), x, y));
                return;
            }
        }
        let Some(i) = self.doc.cell_at(nx, ny) else { return };
        self.doc.selected = i;
        if left && e.click_count >= 2 {
            self.edit(|c| c.reset(i));
            return;
        }
        let pan = !left || e.modifiers.shift || !self.doc.free;
        self.drag = Some((if pan { Drag::Pan(i) } else { Drag::Move(i) }, x, y));
    }

    fn store(&self) {
        let _ = collage::store_templates(&templates_file(), &self.templates);
    }
}

impl Viewer {
    pub fn open_collage(&mut self) {
        self.mode = Mode::Collage;
        let s = &mut self.collage;
        if !s.opened {
            s.opened = true;
            let file = templates_file();
            s.templates = collage::load_templates(&file);
            if s.templates.is_empty() {
                s.templates = collage::load_templates(&file.with_extension("txt"));
            }
        }
        if s.doc.cells.iter().all(|c| c.content.path.is_none()) {
            let start = self.index.min(self.folder.len());
            let paths: Vec<PathBuf> = self.folder[start..].iter().chain(&self.folder[..start]).filter(|p| is_image(p)).take(4).cloned().collect();
            s.edit(|c| c.add_paths(&paths));
        }
        s.stale = true;
    }

    pub fn prepare_collage(&mut self) {
        let s = &mut self.collage;
        if self.mode != Mode::Collage || !s.stale {
            return;
        }
        s.stale = false;
        let used: Vec<PathBuf> = s.doc.cells.iter().filter_map(|c| c.content.path.clone()).collect();
        s.cache.retain(|p, _| used.contains(p));
        let images: Vec<_> = s
            .doc
            .cells
            .iter()
            .map(|c| {
                let path = c.content.path.as_ref()?;
                s.cache.entry(path.clone()).or_insert_with(|| decode_path(path, Some(900)).ok().map(|d| Arc::new(d.pixels.resized_max(900)))).clone()
            })
            .collect();
        let st = s.doc.style;
        let side = if s.drag.is_some() || self.slider_drag.is_some() { 520.0 } else { 900.0 };
        let k = side / st.width.max(st.height) as f32;
        let mut out = collage::render(&s.doc.cells, &images, &st, (st.width as f32 * k).round() as u32, (st.height as f32 * k).round() as u32);
        if st.transparent {
            let w = out.width as usize;
            for (i, p) in out.rgba.chunks_exact_mut(4).enumerate() {
                if p[3] < 255 {
                    let shade = if ((i % w) / 14 + (i / w) / 14) % 2 == 0 { 207 } else { 154 };
                    let a = p[3] as u32;
                    for c in &mut p[..3] {
                        *c = ((*c as u32 * a + shade * (255 - a)) / 255) as u8;
                    }
                    p[3] = 255;
                }
            }
        }
        let old = s.preview.replace(rgba_to_render(&out));
        self.retire(old);
    }

    pub fn drag_collage(&mut self, pos: Point<GpuiPixels>) -> bool {
        let s = &mut self.collage;
        let (x, y, w, h) = s.local(pos);
        let Some((drag, lx, ly)) = s.drag.as_mut() else { return false };
        let (dx, dy) = ((x - *lx) / w, (y - *ly) / h);
        (*lx, *ly) = (x, y);
        let sel = s.doc.selected;
        match drag {
            Drag::Pan(i) => s.doc.pan(*i, dx, dy),
            Drag::Move(i) => s.doc.move_cell(*i, dx, dy),
            Drag::Resize(k) => s.doc.resize_cell(sel, *k, dx, dy),
            Drag::Divider(d) => s.doc.drag_divider(d, x / w, y / h),
        }
        s.stale = true;
        s.dirty = true;
        true
    }

    pub fn end_collage_drag(&mut self, was_sliding: bool) -> bool {
        let ended = self.collage.drag.take().is_some() || (was_sliding && self.mode == Mode::Collage);
        self.collage.stale |= ended;
        ended
    }

    pub fn drop_on_collage(&mut self, paths: &[PathBuf], pos: Point<GpuiPixels>) {
        let paths: Vec<PathBuf> = paths.iter().filter(|p| is_image(p)).cloned().collect();
        let s = &mut self.collage;
        let (x, y, w, h) = s.local(pos);
        match (s.doc.cell_at(x / w, y / h), paths.split_first()) {
            (Some(i), Some((first, rest))) => s.edit(|c| {
                c.cells[i].content = Content::of(first.clone());
                c.selected = i;
                c.add_paths(rest);
            }),
            _ => s.edit(|c| c.add_paths(&paths)),
        }
    }

    pub fn save_collage_template(&mut self) {
        let s = &mut self.collage;
        let Some(t) = s.doc.to_template(&s.template_name) else { return };
        match s.templates.iter_mut().find(|o| o.name.to_lowercase() == t.name.to_lowercase()) {
            Some(old) => *old = t,
            None => s.templates.push(t),
        }
        s.template_name.clear();
        s.store();
        self.text_edit = None;
    }

    pub fn export_collage(&mut self, cx: &mut Context<Self>) {
        if self.collage.exporting {
            return;
        }
        let (label, ext) = FORMATS[self.collage.format];
        let title = self.t("Guardar el collage");
        let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(label, &[ext]).set_file_name(format!("collage.{ext}"));
        spawn_dialog(cx, async move { dialog.save_file().await.map(dialog_path) }, move |this, dest, cx| {
            let Some(mut dest) = dest else { return };
            if this.collage.exporting {
                return;
            }
            if dest.extension().is_none() {
                dest.set_extension(ext);
            }
            let s = &mut this.collage;
            s.exporting = true;
            s.result = tr(this.lang, "Guardando…");
            s.saved = None;
            let (cells, style, quality, cache) = (s.doc.cells.clone(), s.doc.style, s.quality, s.cache.clone());
            cx.spawn(async move |this, cx| {
                let file = dest.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let images: Vec<_> = cells
                            .iter()
                            .map(|c| {
                                let path = c.content.path.as_ref()?;
                                let r = style.cell_rect(c.rect, style.width as f32, style.height as f32);
                                let side = cache.get(path).cloned().flatten().map(|p| collage::needed_side(p.width, p.height, &c.content, r).clamp(640, 8192));
                                decode_path(path, side).ok().map(|d| Arc::new(d.pixels))
                            })
                            .collect();
                        save_image(&collage::render(&cells, &images, &style, style.width, style.height), &file, quality)
                    })
                    .await;
                this.update(cx, |this, cx| {
                    this.collage.exporting = false;
                    if result.ok {
                        this.collage.result = this.saved_text(&dest);
                        this.collage.saved = Some(dest);
                        this.collage.dirty = false;
                    } else {
                        this.collage.result = result.error;
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        });
    }

    fn col_slider(&self, cx: &mut Context<Self>, id: &'static str, label: &str, field: fn(&mut Style) -> &mut f32, min: f64, max: f64, suffix: &str, decimals: usize) -> gpui::Div {
        let mut st = self.collage.doc.style;
        let v = *field(&mut st) as f64;
        let step = 10f64.powi(decimals as i32);
        self.slider(cx, id, label, format!("{v:.decimals$}{suffix}"), v, min, max, move |this, v| *field(this.collage.style()) = ((v * step).round() / step) as f32)
    }

    pub fn collage_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let s = &self.collage;
        let doc = &s.doc;
        let st = doc.style;
        let (_, _, cw, ch) = self.canvas_box();
        let aspect = st.width as f32 / st.height as f32;
        let bw = (cw - 330.0 - 36.0).min((ch - 14.0 - 56.0) * aspect).max(40.0);
        let bh = bw / aspect;

        let mut stage = div()
            .id("collage-stage")
            .relative()
            .flex_none()
            .w(px(bw))
            .h(px(bh))
            .child(measure(&s.frame))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.text_edit = None;
                this.collage.press(e);
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.collage.press(e);
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let (x, y, w, h) = this.collage.local(e.position);
                if let Some(i) = this.collage.doc.cell_at(x / w, y / h) {
                    this.collage.edit(|c| {
                        c.selected = i;
                        c.zoom_at(i, wheel_zoom(e), x / w, y / h);
                    });
                    cx.notify();
                }
            }));
        if let Some(image) = &s.preview {
            stage = stage.child(img(image.clone()).absolute().size_full().object_fit(gpui::ObjectFit::Fill));
        }
        let place = |r: Rect| at(r.x * bw, r.y * bh, r.w * bw, r.h * bh);
        for (i, c) in doc.cells.iter().enumerate() {
            if c.content.path.is_none() {
                let r = doc.canvas_rect(i);
                stage = stage.child(
                    place(r).flex().items_center().justify_center().bg(gpui::rgba(0x80808c40)).border_1().border_color(gpui::rgba(0x80808080)).child(icon("plus", ((r.w * bw).min(r.h * bh) * 0.4).min(34.0), 0x808080)),
                );
            }
        }
        let sel = doc.selected;
        let r = doc.canvas_rect(sel);
        stage = stage.child(place(r).border_2().border_color(rgb(theme.accent)));
        if doc.free {
            for (fx, fy) in HANDLES {
                stage = stage.child(at((r.x + r.w * fx) * bw - 5.0, (r.y + r.h * fy) * bh - 5.0, 10.0, 10.0).rounded(px(2.0)).bg(rgb(theme.accent)).border_1().border_color(rgb(0xffffff)));
            }
        }
        let area = doc.canvas_area();
        for d in doc.dividers() {
            let (p, from, to) = divider_on_canvas(&d, area);
            let line = gpui::rgba((theme.accent << 8) | 0x48);
            let grip = |x, y, w, h| at(x, y, w, h).rounded(px(4.0)).bg(rgb(theme.accent)).border_1().border_color(rgb(0xffffff));
            stage = if d.vertical {
                let (x, y0, len) = (p * bw, from * bh, (to - from) * bh);
                stage.child(at(x - 1.5, y0, 3.0, len).bg(line)).child(grip(x - 4.0, y0 + len / 2.0 - 17.0, 8.0, 34.0))
            } else {
                let (y, x0, len) = (p * bh, from * bw, (to - from) * bw);
                stage.child(at(x0, y - 1.5, len, 3.0).bg(line)).child(grip(x0 + len / 2.0 - 17.0, y - 4.0, 34.0, 8.0))
            };
        }
        let hint = if doc.free {
            "Arrastra una celda para moverla y sus puntos para cambiarle el tamaño. Shift o botón derecho: mover la foto dentro. Rueda: acercar la foto. Doble clic: restablecerla."
        } else {
            "Arrastra una foto para moverla dentro de su celda y usa la rueda para acercarla (sin límites: puede quedar más chica que la celda). Arrastra las líneas para cambiar el tamaño de las celdas."
        };
        let left = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .child(div().flex_1().pt(px(14.0)).flex().items_center().justify_center().child(stage))
            .child(div().h(px(56.0)).flex_none().px_4().flex().items_center().justify_center().child(self.note(self.t(hint)).w_full().text_center()));

        // Diseño
        let n = doc.cells.len();
        let mut design = self
            .section("Diseño")
            .child(
                chips()
                    .child(div().text_sm().mr_2().text_color(rgb(theme.text_secondary)).child(self.t("Fotos")))
                    .child(self.tool(cx, "col-less", "minus", "Una menos", false, |this, _| this.collage.edit(|c| c.set_count(c.cells.len() - 1))))
                    .child(div().w(px(24.0)).flex().justify_center().child(n.to_string()))
                    .child(self.tool(cx, "col-more", "plus", "Una más", false, |this, _| this.collage.edit(|c| c.set_count(c.cells.len() + 1)))),
            )
            .child(
                chips()
                    .child(self.tool(cx, "col-add", "plus", "Agregar fotos…", false, |this, cx| {
                        let d = this.image_dialog("Elige las fotos del collage");
                        spawn_dialog(cx, async move { dialog_paths(d.pick_files().await) }, |this, paths, _| {
                            if let Some(paths) = paths {
                                this.collage.edit(|c| c.add_paths(&paths));
                            }
                        });
                    }))
                    .child(self.tool(cx, "col-folder", "folder-batch", "Toda la carpeta", false, |this, _| {
                        let paths: Vec<PathBuf> = this.folder.iter().filter(|p| is_image(p)).cloned().collect();
                        this.collage.edit(|c| c.add_paths(&paths));
                    }))
                    .child(self.tool(cx, "col-shuffle", "shuffle", "Mezclar fotos", false, |this, _| this.collage.edit(|c| c.shuffle(seed()))))
                    .child(self.tool(cx, "col-clear", "trash", "Quitar fotos", false, |this, _| this.collage.confirm_clear = true)),
            );
        if s.confirm_clear {
            design = design.child(self.note(self.t("¿Quitar todas las fotos?"))).child(
                chips()
                    .child(self.chip(cx, "col-clear-yes", "Quitar fotos", true, |this, _| {
                        this.collage.confirm_clear = false;
                        this.collage.edit(|c| c.cells.iter_mut().for_each(|c| c.content = Content::default()));
                    }))
                    .child(self.chip(cx, "col-clear-no", "Cancelar", false, |this, _| this.collage.confirm_clear = false)),
            );
        }
        design = design.child(
            chips()
                .child(self.chip(cx, "col-grid", "Rejilla", !doc.free, |this, _| this.collage.edit(|c| c.free = false)))
                .child(self.chip(cx, "col-free", "Libre", doc.free, |this, _| this.collage.edit(|c| c.free = true)))
                .when(!doc.free, |el| el.child(self.chip(cx, "col-mosaic", "Otro mosaico", false, |this, _| this.collage.edit(Collage::new_mosaic)))),
        );
        if !doc.free {
            let mut grid = chips();
            for (i, l) in doc.presets.iter().enumerate() {
                let on = doc.preset == Some(i);
                grid = grid.child(
                    div()
                        .id(("col-preset", i))
                        .p(px(3.0))
                        .rounded(px(theme.radius / 2.0))
                        .bg(rgb(theme.surface_elevated))
                        .cursor_pointer()
                        .tooltip(tip(theme, self.t(&l.name)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.collage.edit(|c| c.apply_preset(i));
                            cx.notify();
                        }))
                        .child(mini_layout(&l.rects, if on { theme.accent } else { theme.text_secondary })),
                );
            }
            design = design.child(grid);
        }
        design = design.child(self.note(self.t("Mis plantillas"))).child(
            div()
                .flex()
                .gap_1()
                .items_center()
                .child(self.text_field(cx, "col-template", &s.template_name, "Nombre de la plantilla").flex_1())
                .child(self.chip(cx, "col-template-save", "Guardar", false, |this, _| this.save_collage_template())),
        );
        if s.templates.is_empty() {
            design = design.child(self.note(self.t("Todavía no guardaste ninguna.")));
        } else {
            let mut row = chips();
            for (i, t) in s.templates.iter().enumerate() {
                let rects: Vec<Rect> = t.cells.iter().map(|c| c.rect).collect();
                row = row.child(
                    div()
                        .id(("col-tpl", i))
                        .relative()
                        .p(px(3.0))
                        .rounded(px(theme.radius / 2.0))
                        .bg(rgb(theme.surface_elevated))
                        .cursor_pointer()
                        .tooltip(tip(theme, format!("{} ({} fotos)", t.name, rects.len())))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(t) = this.collage.templates.get(i).cloned() {
                                this.collage.edit(|c| c.apply_template(&t));
                            }
                            cx.notify();
                        }))
                        .child(mini_layout(&rects, theme.text_secondary))
                        .child(
                            div()
                                .id(("col-tpl-del", i))
                                .absolute()
                                .top_0()
                                .right_0()
                                .size(px(14.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(gpui::rgba(0x000000aa))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if i < this.collage.templates.len() {
                                        this.collage.templates.remove(i);
                                        this.collage.store();
                                    }
                                    cx.notify();
                                }))
                                .child(icon("close", 10.0, 0xffffff)),
                        ),
                );
            }
            design = design.child(row);
        }

        // Foto
        let c = &doc.cells[sel].content;
        let mut tools = chips()
            .child(self.tool(cx, "col-fliph", "flip-h", "Espejo horizontal", c.flip_h, |this, _| {
                let c = this.collage.content();
                c.flip_h = !c.flip_h;
            }))
            .child(self.tool(cx, "col-flipv", "flip-v", "Espejo vertical", c.flip_v, |this, _| {
                let c = this.collage.content();
                c.flip_v = !c.flip_v;
            }))
            .child(self.tool(cx, "col-change", "open", "Cambiar foto…", false, |this, cx| {
                let d = this.image_dialog("Elige la foto de esta celda");
                spawn_dialog(cx, async move { d.pick_file().await.map(dialog_path) }, |this, path, _| {
                    if let Some(path) = path {
                        *this.collage.content() = Content::of(path);
                    }
                });
            }))
            .child(self.tool(cx, "col-reset", "reset", "Restablecer", false, |this, _| this.collage.edit(|c| c.reset(c.selected))));
        if doc.free {
            tools = tools.child(self.tool(cx, "col-front", "front", "Traer al frente", false, |this, _| this.collage.edit(|c| c.bring_to_front(c.selected))));
        }
        tools = tools.child(self.tool(cx, "col-remove", "trash", "Quitar foto", false, |this, _| *this.collage.content() = Content::default()));
        let photo = self
            .section(&format!("{} {}", self.t("Foto"), sel + 1))
            .child(self.note(c.path.as_deref().map(file_name).unwrap_or_else(|| self.t("Celda vacía"))).truncate())
            .child(self.slider(cx, "col-zoom", "Zoom", format!("{:.2}×", c.zoom), c.zoom as f64, 0.1, 5.0, |this, v| this.collage.content().zoom = v as f32))
            .child(self.slider(cx, "col-rot", "Giro", format!("{:.0}°", c.rotation), c.rotation as f64, -180.0, 180.0, |this, v| this.collage.content().rotation = v.round() as f32))
            .child(tools)
            .child(self.check(cx, "col-over", "Dejar que la foto salga de su celda", c.overflow, |this, _| {
                let c = this.collage.content();
                c.overflow = !c.overflow;
            }));

        // Celdas
        let mut cells = self
            .section("Celdas")
            .child(self.col_slider(cx, "col-gap", "Separación", |s| &mut s.spacing, 0.0, 15.0, "%", 1))
            .child(self.col_slider(cx, "col-margin", "Margen", |s| &mut s.margin, 0.0, 25.0, "%", 1))
            .child(self.col_slider(cx, "col-radius", "Esquinas redondeadas", |s| &mut s.radius, 0.0, 100.0, "%", 0))
            .child(self.col_slider(cx, "col-border", "Borde", |s| &mut s.border_width, 0.0, 8.0, "%", 1));
        if st.border_width > 0.0 {
            cells = cells.child(self.swatches(cx, "col-border-c", "Color del borde", st.border_color, |this, c| this.collage.style().border_color = c));
        }
        cells = cells.child(self.col_slider(cx, "col-shadow", "Sombra", |s| &mut s.shadow, 0.0, 100.0, "%", 0));
        if st.shadow > 0.0 {
            cells = cells
                .child(self.col_slider(cx, "col-sblur", "Desenfoque de la sombra", |s| &mut s.shadow_blur, 0.0, 10.0, "%", 1))
                .child(self.col_slider(cx, "col-soff", "Distancia de la sombra", |s| &mut s.shadow_offset, 0.0, 6.0, "%", 1));
        }
        cells = cells.child(self.check(cx, "col-fill", "Relleno de las celdas", st.cell_fill_on, |this, _| {
            let s = this.collage.style();
            s.cell_fill_on = !s.cell_fill_on;
        }));
        if st.cell_fill_on {
            cells = cells.child(self.swatches(cx, "col-fill-c", "Color", st.cell_fill, |this, c| this.collage.style().cell_fill = c));
        }

        // Fondo
        let mut modes = chips();
        for (i, name) in ["Color", "Degradado", "Foto desenfocada"].into_iter().enumerate() {
            modes = modes.child(self.chip(cx, ("col-bg", i), name, st.background == i as u8, move |this, _| this.collage.style().background = i as u8));
        }
        let mut back = self.section("Fondo").child(modes);
        match st.background {
            0 => {
                back = back.child(self.check(cx, "col-alpha", "Transparente", st.transparent, |this, _| {
                    let s = this.collage.style();
                    s.transparent = !s.transparent;
                }));
                if !st.transparent {
                    back = back.child(self.swatches(cx, "col-c1", "Color", st.color1, |this, c| this.collage.style().color1 = c));
                }
            }
            1 => {
                back = back
                    .child(self.swatches(cx, "col-c1", "Color inicial", st.color1, |this, c| this.collage.style().color1 = c))
                    .child(self.swatches(cx, "col-c2", "Color final", st.color2, |this, c| this.collage.style().color2 = c))
                    .child(self.col_slider(cx, "col-angle", "Ángulo del degradado", |s| &mut s.gradient_angle, -180.0, 180.0, "°", 0));
            }
            _ => back = back.child(self.col_slider(cx, "col-pblur", "Desenfoque", |s| &mut s.photo_blur, 0.0, 30.0, "%", 0)),
        }

        // Tamaño y archivo
        let mut sizes = chips();
        for (i, (name, w, h)) in [("Cuadrado", 2000, 2000), ("4:3", 2400, 1800), ("3:4", 1800, 2400), ("16:9", 3200, 1800), ("9:16", 1800, 3200), ("A4 vertical", 2480, 3508), ("A4 horizontal", 3508, 2480)].into_iter().enumerate() {
            sizes = sizes.child(self.chip(cx, ("col-size", i), name, (st.width, st.height) == (w, h), move |this, _| {
                let s = this.collage.style();
                (s.width, s.height) = (w, h);
            }));
        }
        let mut formats = chips();
        for (i, (name, _)) in FORMATS.into_iter().enumerate() {
            formats = formats.child(self.chip(cx, ("col-fmt", i), name, s.format == i, move |this, _| this.collage.format = i));
        }
        let snap = |v: f64| ((v / 10.0).round() * 10.0) as u32;
        let mut file = self
            .section("Tamaño y archivo")
            .child(sizes)
            .child(self.slider(cx, "col-w", "Ancho", format!("{} px", st.width), st.width as f64, 100.0, 8000.0, move |this, v| this.collage.style().width = snap(v)))
            .child(self.slider(cx, "col-h", "Alto", format!("{} px", st.height), st.height as f64, 100.0, 8000.0, move |this, v| this.collage.style().height = snap(v)))
            .child(formats);
        if s.format > 0 {
            file = file.child(self.slider(cx, "col-q", "Calidad", s.quality.to_string(), s.quality as f64, 40.0, 100.0, |this, v| this.collage.quality = v.round() as u8));
        }

        let body = div().flex().flex_col().gap_3().child(design).child(photo).child(cells).child(back).child(file);
        let footer = self.export_footer(cx, &s.result, s.saved.is_some(), s.exporting, &self.tf("Guardar como %1…", &[&FORMATS[s.format].0]), |this, cx| this.export_collage(cx), |this| {
            if let Some(p) = &this.collage.saved {
                reveal(p);
            }
        });
        div().flex_1().h_full().flex().overflow_hidden().bg(rgb(theme.background)).child(left).child(self.side_panel("collage", "Crear collage", body, footer)).into_any_element()
    }
}
