use super::ui::*;
use super::*;
use foxy_core::write::batch_destination;
use gpui::AnyElement;

const FORMATS: [&str; 5] = ["png", "jpg", "bmp", "tif", "webp"];

#[derive(Default)]
pub struct Batch {
    pub filter: String,
    pub max_side: String,
    pub start: String,
    format: usize,
    dest: Option<PathBuf>,
    anchor: usize,
    /// (done, total) while exporting.
    running: Option<(usize, usize)>,
    stop: bool,
    result: String,
    failed: bool,
}

impl Batch {
    fn side(&self) -> u32 {
        self.max_side.parse::<u32>().unwrap_or(0).min(20000)
    }
    pub fn first_number(&self) -> i32 {
        self.start.parse::<i32>().unwrap_or(0)
    }
}

fn export_one(path: &Path, dest: &Path, max_side: u32, quality: u8) -> bool {
    let Ok(doc) = decode_path(path, None) else { return false };
    let long = doc.pixels.width.max(doc.pixels.height);
    let pixels = if max_side > 0 && long > max_side {
        let k = max_side as f64 / long as f64;
        foxy_core::resample::resize(&doc.pixels, (doc.pixels.width as f64 * k).round() as u32, (doc.pixels.height as f64 * k).round() as u32, false)
    } else {
        doc.pixels
    };
    save_image_with_metadata(&pixels, dest, quality, Some(path)).ok
}

impl Viewer {
    pub fn open_batch(&mut self, kind: &'static str) {
        let rename = kind == "rename";
        self.batch_kind = Some(kind);
        self.batch_on = vec![!rename; self.folder.len()];
        self.batch = Batch { dest: self.batch.dest.take(), start: "1".into(), ..Batch::default() };
        self.text_edit = None;
        if rename {
            self.rename_base = "imagen_".into();
            self.text_edit = Some("rename");
        }
        self.show_more = false;
        self.error.clear();
    }

    pub fn close_batch(&mut self) {
        if self.batch_kind.is_none() {
            return;
        }
        if self.batch.running.is_some() {
            self.batch.stop = true;
            return;
        }
        self.batch_kind = None;
        self.text_edit = None;
    }

    fn batch_quality(&self) -> u8 {
        self.settings.get_i32("batch/exportQuality", 90).clamp(1, 100) as u8
    }

    fn batch_export(&mut self, cx: &mut Context<Self>) {
        let files = self.selected_batch();
        let Some(dir) = self.batch.dest.clone() else { return };
        if files.is_empty() || self.batch.running.is_some() {
            return;
        }
        let (ext, side, quality) = (FORMATS[self.batch.format], self.batch.side(), self.batch_quality());
        let total = files.len();
        self.batch.running = Some((0, total));
        self.batch.stop = false;
        self.batch.result.clear();
        self.text_edit = None;
        let mut used = Default::default();
        let jobs: Vec<_> = files.into_iter().map(|f| (batch_destination(&f, &dir, ext, &mut used), f)).collect();
        cx.spawn(async move |this, cx| {
            let (mut ok, mut bad) = (0, 0);
            for (dest, src) in jobs {
                if this.update(cx, |this, _| this.batch.stop).unwrap_or(true) {
                    break;
                }
                if cx.background_executor().spawn(async move { export_one(&src, &dest, side, quality) }).await {
                    ok += 1;
                } else {
                    bad += 1;
                }
                this.update(cx, |this, cx| {
                    this.batch.running = Some((ok + bad, total));
                    cx.notify();
                })
                .ok();
            }
            this.update(cx, |this, cx| {
                this.batch.running = None;
                this.batch.failed = bad > 0;
                this.batch.result = if bad == 0 { this.tf("Listo: %1 imágenes exportadas.", &[&ok]) } else { this.tf("Terminado: %1 exportadas y %2 con error.", &[&ok, &bad]) };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn batch_shown(&self) -> Vec<usize> {
        let f = self.batch.filter.to_lowercase();
        (0..self.folder.len()).filter(|&i| f.is_empty() || file_name(&self.folder[i]).to_lowercase().contains(&f)).collect()
    }

    pub fn batch_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let b = &self.batch;
        let rename = self.batch_kind == Some("rename");
        let busy = b.running.is_some();
        let selected = self.selected_batch();
        let n = selected.len();

        let mut ticks = chips();
        for (i, (label, how)) in [("Todos", Some(true)), ("Ninguno", Some(false)), ("Invertir", None)].into_iter().enumerate() {
            ticks = ticks.child(self.chip(cx, ("b-tick", i), label, false, move |this, _| {
                if this.batch.running.is_none() {
                    for k in this.batch_shown() {
                        if let Some(on) = this.batch_on.get_mut(k) {
                            *on = how.unwrap_or(!*on);
                        }
                    }
                }
            }));
        }
        let shown = self.batch_shown();
        let mut list = div().id("batch-list").flex_1().min_h(px(0.0)).overflow_y_scroll().flex().flex_col().border_1().border_color(rgb(theme.border)).rounded(px(theme.radius / 2.0));
        if shown.is_empty() {
            list = list.child(self.note(self.t(if self.folder.is_empty() { "No hay imágenes en la carpeta." } else { "Ningún archivo coincide." })).p_3());
        }
        for i in shown {
            let on = self.batch_on.get(i).copied().unwrap_or(false);
            let thumb = self.thumb_images.get(i).cloned().flatten();
            list = list.child(
                div()
                    .id(("batch-file", i))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(3.0))
                    .text_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme.surface_elevated)))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        if this.batch.running.is_some() || i >= this.batch_on.len() {
                            return;
                        }
                        let (a, z) = if e.modifiers().shift { (this.batch.anchor.min(i), this.batch.anchor.max(i)) } else { (i, i) };
                        let value = !this.batch_on[i];
                        for k in this.batch_shown().into_iter().filter(|k| (a..=z).contains(k)) {
                            this.batch_on[k] = value;
                        }
                        this.batch.anchor = i;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_none()
                            .size(px(16.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(theme.radius / 3.0))
                            .border_1()
                            .border_color(rgb(if on { theme.accent } else { theme.text_secondary }))
                            .when(on, |el| el.bg(rgb(theme.accent)).child(icon("check", 12.0, theme.accent_text))),
                    )
                    .child(div().flex_none().size(px(32.0)).children(thumb.map(|t| img(t).size_full().object_fit(gpui::ObjectFit::Cover))))
                    .child(div().flex_1().min_w(px(0.0)).truncate().child(file_name(&self.folder[i]))),
            );
        }
        let left = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.text_field(cx, "batch-filter", &b.filter, "Buscar por nombre…"))
            .child(ticks)
            .child(list)
            .child(div().flex().justify_between().child(self.note(self.tf("%1 de %2 elegidos", &[&n, &self.folder.len()]))).child(self.note(self.t("Mayús + clic: un tramo"))));

        let mut right = div().flex_1().min_w(px(0.0)).h_full().flex().flex_col().gap_3();
        let ready;
        if rename {
            let plan = plan_rename(&selected, &self.rename_base, b.first_number(), self.rename_digits);
            ready = n > 0 && plan.ok;
            let mut digits = chips();
            for d in 1..=6usize {
                digits = digits.child(self.chip(cx, ("b-digits", d), &d.to_string(), self.rename_digits == d, move |this, _| {
                    this.rename_digits = d;
                    this.settings.set("batch/renamePadding", d as i32);
                    let _ = this.settings.save();
                }));
            }
            let mut preview = div().id("rename-preview").flex_1().min_h(px(0.0)).overflow_y_scroll().flex().flex_col().gap_1().text_sm();
            if n == 0 {
                preview = preview.child(self.note(self.t("Elige al menos una imagen.")));
            } else if plan.ok {
                preview = preview.children(selected.iter().zip(&plan.names).map(|(p, name)| div().flex_none().truncate().child(format!("{}  →  {name}", file_name(p)))));
            } else {
                preview = preview.child(div().text_color(rgb(0xe5484d)).child(plan.error.clone()));
            }
            right = right
                .child(
                    self.section("Nombre")
                        .child(self.note(self.t("Nombre base")))
                        .child(self.text_field(cx, "rename", &self.rename_base, "Escribe el nombre base."))
                        .child(self.note(self.t("Empezar en")))
                        .child(self.text_field(cx, "batch-start", &b.start, "0"))
                        .child(self.note(self.t("Dígitos")))
                        .child(digits),
                )
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(self.t("Así quedarán")))
                .child(preview);
        } else {
            ready = n > 0 && b.dest.is_some();
            let mut formats = chips();
            for (i, f) in FORMATS.into_iter().enumerate() {
                formats = formats.child(self.chip(cx, ("b-fmt", i), f, b.format == i, move |this, _| this.batch.format = i));
            }
            let dest = b.dest.as_ref().map_or_else(|| "Elegir carpeta…".to_string(), |d| d.to_string_lossy().into_owned());
            right = right
                .child(
                    self.section("Conversión")
                        .child(self.note(self.t("Formato")))
                        .child(formats)
                        .child(self.note(self.t("Lado mayor máximo (px)")))
                        .child(self.text_field(cx, "batch-side", &b.max_side, "0"))
                        .child(self.note(self.t("0 = conservar el tamaño original")))
                        .child(self.note(self.tf("Calidad JPG y WebP: %1 % (se cambia en Configuración).", &[&self.batch_quality()]))),
                )
                .child(self.section("Destino").child(self.chip(cx, "b-dest", &dest, false, |this, cx| {
                    if this.batch.running.is_some() {
                        return;
                    }
                    let title = this.t("Elegir carpeta de destino");
                    let dialog = rfd::AsyncFileDialog::new().set_title(title);
                    spawn_dialog(cx, async move { dialog.pick_folder().await.map(dialog_path) }, |this, dir, _| {
                        if let Some(dir) = dir {
                            this.batch.dest = Some(dir);
                        }
                    });
                }).truncate()))
                .child(div().flex_1());
            if let Some((done, total)) = b.running {
                right = right
                    .child(div().h(px(4.0)).w_full().bg(rgb(theme.border)).child(div().h_full().w(relative(done as f32 / total.max(1) as f32)).bg(rgb(theme.accent))))
                    .child(self.note(self.tf("Exportando %1 de %2…", &[&done, &total])));
            } else if !b.result.is_empty() {
                right = right.child(div().text_sm().text_color(rgb(if b.failed { 0xe5484d } else { theme.accent })).child(b.result.clone()));
            }
        }
        let verb = self.t(if rename { "Renombrar" } else { "Exportar" });
        let go = if n > 0 { self.tf(if rename { "Renombrar %1" } else { "Exportar %1" }, &[&n]) } else { verb };
        right = right.child(
            chips()
                .gap_2()
                .justify_end()
                .child(self.chip(cx, "b-close", if busy { "Detener" } else if rename { "Cancelar" } else { "Cerrar" }, false, |this, _| this.close_batch()))
                .when(!busy, |el| {
                    el.child(
                        self.chip(cx, "b-go", &go, true, move |this, cx| {
                            if !ready {
                                return;
                            }
                            if rename {
                                this.batch_rename(cx);
                                if this.error.is_empty() {
                                    this.close_batch();
                                }
                            } else {
                                this.batch_export(cx);
                            }
                        })
                        .when(!ready, |el| el.opacity(0.4)),
                    )
                }),
        );

        let (name, title, hint) = if rename {
            ("rename-batch", "Renombrar por lote", "Elige las imágenes que quieres renombrar; se numeran en el orden de la lista.")
        } else {
            ("export-batch", "Exportar por lote", "Elige las imágenes de esta carpeta que quieres convertir.")
        };
        div()
            .id("batch")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .child(
                div()
                    .w(px((self.view_w - 40.0).min(860.0)))
                    .h(px((self.view_h - 40.0).min(580.0)))
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(icon(name, 26.0, theme.accent))
                            .child(div().flex_1().child(div().text_lg().child(self.t(title))).child(self.note(self.t(hint))))
                            .child(self.tool(cx, "b-x", "close", "Cerrar", false, |this, _| this.close_batch())),
                    )
                    .child(div().flex_1().min_h(px(0.0)).flex().gap_4().child(left).child(div().w(px(1.0)).h_full().bg(rgb(theme.border))).child(right)),
            )
            .into_any_element()
    }
}
