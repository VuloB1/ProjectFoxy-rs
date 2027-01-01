use super::ui::*;
use super::*;
use foxy_core::meta::exif_number;
use gpui::{AnyElement, Div, FontWeight, Stateful};
use platform::{UpdateRelease, VERSION};

const REPO: &str = "https://github.com/VuloB1/ProjectFoxy-rs";
const PAGES: [(&str, &str, &str); 4] = [
    ("theme", "Apariencia", "Cómo se ve el programa."),
    ("save", "Guardado", "Qué pasa al guardar una imagen editada."),
    ("folder-batch", "Procesos por lote", "Valores para exportar y renombrar carpetas enteras."),
    ("info", "Acerca de", "El programa, su autor y las licencias."),
];
const LANGS: [(&str, &str); 7] = [("system", "Según el sistema"), ("es", "Español"), ("en", "English"), ("pt", "Português"), ("ko", "한국어"), ("zh", "中文（简体）"), ("ja", "日本語")];
const STRIPS: [(&str, &str); 5] = [("manual", "Manual"), ("open", "Siempre abierta"), ("closed", "Siempre cerrada"), ("auto", "Automática"), ("off", "Desactivada")];
const FESTIVALS: [(&str, &str); 8] = [
    ("halloween", "Halloween"),
    ("muertos", "Día de los Muertos"),
    ("navidad", "Navidad"),
    ("nuevoano", "Año Nuevo"),
    ("reyes", "Noche de Reyes"),
    ("sanvalentin", "San Valentín"),
    ("sanpatricio", "San Patricio"),
    ("pascua", "Pascua"),
];

#[derive(Default, Clone, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub struct Updater {
    stage: Stage,
    release: Option<UpdateRelease>,
    banner: bool,
    progress: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn tint(color: u32, alpha: u8) -> gpui::Rgba {
    gpui::rgba((color << 8) | alpha as u32)
}

fn about_glow(accent: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let radius = (w * 0.5).max(1.0);
            let step = 3.0;
            let mut y = 0.0;
            while y < h {
                let mut x = 0.0;
                while x < w {
                    let dx = x + step * 0.5 - w * 0.5;
                    let dy = y + step * 0.5 - 52.0;
                    let t = ((dx * dx + dy * dy).sqrt() / radius).min(1.0);
                    let alpha = if t < 0.5 { 0.34 + (0.12 - 0.34) * (t / 0.5) } else { 0.12 * (1.0 - (t - 0.5) / 0.5) };
                    let a = (alpha * 255.0).round() as u8;
                    if a > 2 {
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(px(ox + x), px(oy + y)), size(px(step.min(w - x)), px(step.min(h - y)))),
                            tint(accent, a),
                        ));
                    }
                    x += step;
                }
                y += step;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn short(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(String::from).unwrap_or(s)
}

fn exif_date(text: &str) -> String {
    let n: Vec<&str> = text.split([':', '-', ' ']).collect();
    if n.len() >= 5 { format!("{}/{}/{} {}:{}", n[2], n[1], n[0], n[3], n[4]) } else { text.to_string() }
}

fn exif_rows(m: &ImageMetadata) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    let mut add = |k, v: String| {
        if !v.is_empty() {
            rows.push((k, v));
        }
    };
    let (f, focal, t) = (exif_number(&m.fnumber), exif_number(&m.focal), exif_number(&m.exposure));
    if f > 0.0 {
        add("Apertura", format!("f/{}", short(f)));
    }
    add("Cámara", format!("{} {}", m.make, m.model).trim().to_string());
    if focal > 0.0 {
        add("Distancia focal", format!("{} mm", short(focal)));
    }
    add("Fecha", exif_date(&m.datetime));
    if let Some((lat, lon)) = m.gps {
        add("GPS", format!("{lat:.5}, {lon:.5}"));
    }
    add("ISO", m.iso.clone());
    if t > 0.0 {
        add("Velocidad", if t < 1.0 { format!("1/{} s", (1.0 / t).round()) } else { format!("{} s", short(t)) });
    }
    rows
}

fn creator_photo() -> Option<Arc<RenderImage>> {
    static PHOTO: std::sync::OnceLock<Option<Arc<RenderImage>>> = std::sync::OnceLock::new();
    PHOTO
        .get_or_init(|| {
            let img = image::load_from_memory(include_bytes!("../../../assets/icons/creator.png")).ok()?.into_rgba8();
            Some(rgba_to_render(&foxy_core::Pixels::new(img.width(), img.height(), img.into_raw())))
        })
        .clone()
}

type Act = fn(&mut Viewer, &mut Context<Viewer>);

impl Viewer {
    pub fn store(&mut self, key: &str, value: impl ToString) {
        self.settings.set(key, value);
        let _ = self.settings.save();
    }

    pub fn sharp_edit(&self) -> bool {
        self.pixel_mode && self.settings.get_bool("view/pixelSharpEdit", true)
    }

    pub fn copy_current(&mut self) {
        let result = if self.ocr_on {
            let Some(text) = self.ocr_selected_text() else { return };
            platform::copy_text(&text)
        } else {
            let Some(pixels) = self.current_pixels() else { return };
            platform::copy_image_to_clipboard(&pixels)
        };
        match result {
            Ok(()) => self.status = self.t("Copiado"),
            Err(err) => self.error = err,
        }
    }

    // ---- updates

    pub fn auto_check_update(&mut self, cx: &mut Context<Self>) {
        let last = self.settings.get("update/lastCheck", "0").parse::<u64>().unwrap_or(0);
        if self.settings.get_bool("update/check", true) && now_secs().saturating_sub(last) >= 86_400 {
            self.check_update(false, cx);
        }
    }

    fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(self.updater.stage, Stage::Checking | Stage::Downloading) {
            return;
        }
        self.updater = Updater { stage: Stage::Checking, ..Default::default() };
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { platform::fetch_release() }).await;
            this.update(cx, |this, cx| {
                match found {
                    None => this.updater.stage = Stage::Failed(this.t("No se pudo comprobar la versión.")),
                    Some(r) => {
                        this.store("update/lastCheck", now_secs());
                        if platform::is_newer(&r.version, VERSION) {
                            this.updater.banner = manual || this.settings.get("update/skipped", "") != r.version;
                            this.updater.release = Some(r);
                            this.updater.stage = Stage::Available;
                        } else {
                            this.updater.stage = Stage::UpToDate;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn can_install(&self) -> bool {
        !foxy_core::settings::portable() && self.updater.release.as_ref().is_some_and(|r| !r.installer_url.is_empty() && !r.sums_url.is_empty())
    }

    fn advance_update(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.updater.release.clone() else { return };
        self.updater.banner = true;
        if !self.can_install() {
            cx.open_url(&format!("{REPO}/releases/latest"));
            return;
        }
        if self.dirty() || self.saving {
            return;
        }
        if let Stage::Ready(setup) = &self.updater.stage {
            match std::process::Command::new(setup).args(["/SILENT", "/SUPPRESSMSGBOXES", "/CLOSEAPPLICATIONS", "/LOG", "/update=1"]).spawn() {
                Ok(_) => {
                    platform::set_tray_visible(false);
                    cx.quit();
                }
                Err(_) => self.updater.stage = Stage::Failed(self.t("No se pudo iniciar el instalador.")),
            }
            return;
        }
        self.updater.stage = Stage::Downloading;
        self.updater.progress.store(0, Ordering::Relaxed);
        let progress = self.updater.progress.clone();
        let tick = progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                let stop = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        !matches!(this.updater.stage, Stage::Downloading)
                    })
                    .unwrap_or(true);
                if stop || tick.load(Ordering::Relaxed) >= 1000 {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn(async move { platform::download_setup(&release, &progress) }).await;
            this.update(cx, |this, cx| {
                this.updater.stage = match got {
                    Ok(p) => Stage::Ready(p),
                    Err(e) => Stage::Failed(e),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn update_title(&self) -> String {
        let v = self.updater.release.as_ref().map_or("", |r| r.version.as_str());
        match &self.updater.stage {
            Stage::Idle => self.t("Versión instalada: %1").replace("%1", VERSION),
            Stage::Checking => self.t("Buscando una versión nueva…"),
            Stage::UpToDate => self.t("Tienes la última versión."),
            Stage::Available => self.t("Hay una versión nueva: %1").replace("%1", v),
            Stage::Downloading => self.t("Descargando la versión %1…").replace("%1", v),
            Stage::Ready(_) => self.t("La versión %1 está lista para instalar").replace("%1", v),
            Stage::Failed(e) => self.t(e),
        }
    }

    fn update_verb(&self) -> &'static str {
        match self.updater.stage {
            Stage::Ready(_) => "Reiniciar e instalar",
            Stage::Failed(_) => "Reintentar",
            _ if self.can_install() => "Actualizar ahora",
            _ => "Descargar",
        }
    }

    pub fn update_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let u = &self.updater;
        if !u.banner || u.release.is_none() {
            return None;
        }
        let busy = u.stage == Stage::Downloading;
        let blocked = self.can_install() && self.dirty();
        let hint = if blocked { self.t("Guarda o descarta los cambios de la imagen para poder actualizar.") } else { self.t("Estás usando la %1.").replace("%1", VERSION) };
        let actions = chips()
            .gap_2()
            .child(self.button(cx, "up-go", self.update_verb(), true, |this, cx| this.advance_update(cx)).when(blocked, |el| el.opacity(0.4)))
            .child(self.button(cx, "up-news", "Novedades", false, |_, cx| cx.open_url(&format!("{REPO}/releases/latest"))))
            .when(u.stage == Stage::Available, |el| {
                el.child(self.button(cx, "up-skip", "Omitir esta versión", false, |this, _| {
                    if let Some(r) = this.updater.release.clone() {
                        this.store("update/skipped", r.version);
                    }
                    this.updater.banner = false;
                }))
            });
        Some(
            self.popup("update-banner")
                .top(px(48.0))
                .right(px(16.0))
                .w(px(440.0f32.min(self.view_w - 32.0)))
                .p(px(14.0))
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(img(app_icon()).size(px(32.0)).flex_none())
                        .child(div().flex_1().min_w(px(0.0)).child(div().font_weight(FontWeight::SEMIBOLD).child(self.update_title())).child(self.note(hint)))
                        .when(!busy, |el| el.child(self.tool(cx, "up-x", "close", "Cerrar", false, |this, _| this.updater.banner = false))),
                )
                .when(busy, |el| {
                    let p = u.progress.load(Ordering::Relaxed).min(1000) as f32 / 1000.0;
                    el.child(div().h(px(4.0)).w_full().bg(rgb(self.theme.border)).child(div().h_full().w(relative(p)).bg(rgb(self.theme.accent))))
                })
                .when(!busy, |el| el.child(actions))
                .into_any_element(),
        )
    }

    // ---- menus

    fn popup(&self, id: &'static str) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .occlude()
            .absolute()
            .flex()
            .flex_col()
            .text_sm()
            .rounded(px(theme.radius))
            .bg(rgb(theme.surface_elevated))
            .border_1()
            .border_color(rgb(theme.border))
            .shadow_lg()
    }

    fn divider(&self) -> Div {
        div().flex_none().h(px(1.0)).w_full().bg(rgb(self.theme.border)).opacity(0.6)
    }

    fn menu(&self, cx: &mut Context<Self>, items: Vec<Option<(&'static str, &'static str, bool, bool, Act)>>) -> (Stateful<Div>, f32) {
        let theme = self.theme;
        let classic = theme.skin == "win98";
        let row_h = if classic { 28.0 } else { 36.0 };
        let mut height = 10.0;
        let mut menu = self.popup("menu").w(px(280.0)).p_1();
        for (i, item) in items.into_iter().enumerate() {
            let Some((glyph, label, enabled, checked, act)) = item else {
                height += 9.0;
                menu = menu.child(self.divider().my_1());
                continue;
            };
            height += row_h;
            let danger = glyph == "trash";
            let color = if danger { 0xe5484d } else { theme.accent };
            menu = menu.child(
                div()
                    .id(("menu-item", i))
                    .h(px(row_h))
                    .flex_none()
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(theme.radius * 0.75))
                    .when(danger, |el| el.text_color(rgb(color)))
                    .when(!enabled, |el| el.opacity(0.45))
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .hover(|s| if classic { s.bg(rgb(theme.accent)).text_color(rgb(theme.accent_text)) } else { s.bg(tint(color, 0x38)) })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_context = false;
                                this.show_more = false;
                                act(this, cx);
                                cx.notify();
                            }))
                    })
                    .when(!classic, |el| el.child(icon(glyph, 18.0, if danger { color } else { theme.text_secondary })))
                    .child(div().flex_1().child(self.t(label)))
                    .when(checked, |el| el.child(icon("check", 14.0, theme.accent))),
            );
        }
        (menu, height)
    }

    fn dismiss_layer(&self, cx: &mut Context<Self>, menu: Stateful<Div>) -> AnyElement {
        let close = |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.show_context = false;
            this.show_more = false;
            cx.notify();
        };
        div()
            .id("menu-layer")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close))
            .child(menu)
            .into_any_element()
    }

    pub fn context_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let has = self.document.is_some();
        let still = self.document.as_ref().is_some_and(|d| !d.is_animated());
        let view = self.mode == Mode::View;
        let free = !self.tool_open();
        let items: Vec<Option<(&str, &str, bool, bool, Act)>> = if self.ocr_on {
            vec![
                Some(("copy", "Copiar texto", self.ocr_selection().is_some(), false, |t, _| t.copy_current())),
                Some(("text", "Seleccionar todo el texto", !self.ocr_words.is_empty(), false, |t, _| t.select_all_text())),
                None,
                Some(("close", "Salir del reconocimiento de texto", true, false, |t, cx| t.toggle_ocr(cx))),
            ]
        } else {
            vec![
                Some(("text", "Reconocer texto", still && view, false, |t, cx| t.toggle_ocr(cx))),
                None,
                Some(("copy", "Copiar imagen", has, false, |t, _| t.copy_current())),
                Some(("paste", "Pegar imagen", view, false, |t, _| t.request_paste())),
                Some(("wallpaper", "Poner como fondo de escritorio", has, false, |t, _| t.set_wallpaper_current())),
                None,
                Some(("edit", "Editar", still && free, !view, |t, cx| t.toggle_mode(Mode::Edit, cx))),
                None,
                Some(("trash", "Eliminar archivo…", self.path.is_some() && free, false, |t, _| t.show_delete = true)),
            ]
        };
        let (menu, h) = self.menu(cx, items);
        let (x, y) = xy(self.context_at);
        let menu = menu.left(px(x.min(self.view_w - 284.0).max(0.0))).top(px(y.min(self.view_h - h - 4.0).max(0.0)));
        self.dismiss_layer(cx, menu)
    }

    pub fn more_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let ok = !self.folder.is_empty() && !self.tool_open() && self.mode != Mode::Read;
        let hidden: [(&str, &str, Mode, Act); 4] = [
            ("book", "Leer un cómic o manga", Mode::Read, |t, cx| t.toggle_mode(Mode::Read, cx)),
            ("film", "GIF animado", Mode::Gif, |t, cx| t.toggle_mode(Mode::Gif, cx)),
            ("collage", "Collage", Mode::Collage, |t, cx| t.toggle_mode(Mode::Collage, cx)),
            ("multi", "Comparar", Mode::Compare, |t, cx| t.toggle_mode(Mode::Compare, cx)),
        ];
        let mut items: Vec<Option<(&str, &str, bool, bool, Act)>> =
            hidden.into_iter().skip(self.tools_shown()).map(|(g, l, m, act)| Some((g, l, self.mode_allowed(m), self.mode == m, act))).collect();
        if !items.is_empty() {
            items.push(None);
        }
        items.push(Some(("export-batch", "Exportar por lote…", ok, false, |t, _| t.open_batch("export"))));
        items.push(Some(("rename-batch", "Renombrar por lote…", ok, false, |t, _| t.open_batch("rename"))));
        let (menu, _) = self.menu(cx, items);
        self.dismiss_layer(cx, menu.top(px(36.0)).right(px(182.0)))
    }

    pub fn info_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (w, h) = self.real_size();
        let title = if self.folder.is_empty() {
            self.t("Sin imagen")
        } else {
            self.t("Imagen %1 de %2").replace("%1", &(self.index + 1).to_string()).replace("%2", &self.folder.len().to_string())
        };
        let rows = self.document.as_ref().map(|d| exif_rows(&d.metadata)).unwrap_or_default();
        let zoom = self.image_rect().map_or(100.0, |r| (r.2 / r.4 as f32 * 100.0).round());
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .text_color(rgb(theme.text_secondary))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(theme.text)).child(title))
            .child(self.t("Dimensiones: %1 x %2").replace("%1", &w.to_string()).replace("%2", &h.to_string()))
            .child(self.t("Zoom: %1%").replace("%1", &zoom.to_string()));
        if rows.is_empty() {
            body = body.child(self.t("Sin datos EXIF"));
        } else {
            body = body.child(self.divider()).children(rows.into_iter().map(|(k, v)| format!("{}: {v}", self.t(k))));
        }
        body = body.child(self.divider()).child(self.note(format!("Foxy Viewer {VERSION}")));
        if self.shown.is_some() {
            body = body.child(self.divider()).child(self.t("Histograma")).child(self.hist_bars(&self.current_histogram(), "info").h(px(70.0)).bg(rgb(theme.surface)));
        }
        self.popup("info")
            .bottom(px(36.0))
            .right(px(12.0))
            .w(px(282.0))
            .p_3()
            .on_mouse_down_out(cx.listener(|this, e: &MouseDownEvent, _, cx| {
                let (x, y) = xy(e.position);
                // The info button toggles on release.
                if !(x > this.view_w - 50.0 && y > this.view_h - 30.0) {
                    this.show_info = false;
                    cx.notify();
                }
            }))
            .child(body)
            .into_any_element()
    }

    // ---- settings

    fn card(&self, heading: &str) -> Div {
        let theme = self.theme;
        let classic = theme.radius == 0.0;
        let heading = if classic { self.t(heading).to_uppercase() } else { self.t(heading) };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(18.0))
            .py(px(10.0))
            .rounded(px(theme.radius * 1.5))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.border))
            .when(!heading.is_empty(), |el| el.child(self.note(heading).font_weight(FontWeight::SEMIBOLD).pt_1().pb_2()))
    }

    fn setting(&self, label: &str, hint: &str, control: impl IntoElement) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .min_h(px(44.0))
            .py(px(7.0))
            .child(div().flex_1().min_w(px(0.0)).flex().flex_col().gap(px(2.0)).child(self.t(label)).when(!hint.is_empty(), |el| el.child(self.note(self.t(hint)))))
            .child(div().flex_none().child(control))
    }

    fn switch(&self, cx: &mut Context<Self>, id: &'static str, on: bool, enabled: bool, act: impl Fn(&mut Self, bool) + 'static) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .relative()
            .w(px(38.0))
            .h(px(20.0))
            .rounded(px(if theme.radius == 0.0 { 0.0 } else { 10.0 }))
            .bg(rgb(if on { theme.accent } else { theme.border }))
            .child(at(if on { 21.0 } else { 3.0 }, 3.0, 14.0, 14.0).rounded(px(if theme.radius == 0.0 { 0.0 } else { 7.0 })).bg(rgb(if on { theme.accent_text } else { theme.text_secondary })))
            .when(!enabled, |el| el.opacity(0.4))
            .when(enabled, |el| {
                el.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    act(this, !on);
                    cx.notify();
                }))
            })
    }

    fn flag(&self, cx: &mut Context<Self>, key: &'static str, default: bool, enabled: bool, apply: fn(&mut Self, bool)) -> Stateful<Div> {
        self.switch(cx, key, self.settings.get_bool(key, default), enabled, move |this, v| {
            this.store(key, v);
            apply(this, v);
        })
    }

    fn pick(&self, cx: &mut Context<Self>, id: &'static str, options: &[(&'static str, &'static str)], current: &str, set: fn(&mut Self, &'static str)) -> Div {
        let at = options.iter().position(|o| o.0 == current).unwrap_or(0);
        let names: Vec<&str> = options.iter().map(|o| o.1).collect();
        let keys: Vec<&'static str> = options.iter().map(|o| o.0).collect();
        self.combo(cx, id, &names, at, move |this, i| set(this, keys[i])).w(px(190.0))
    }

    fn number(&self, cx: &mut Context<Self>, key: &'static str, value: i32, (min, max): (i32, i32), suffix: &str, apply: fn(&mut Self, i32)) -> Div {
        div()
            .w(px(190.0))
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().child(self.bare_slider(cx, key, value as f64, min as f64, max as f64, false, move |this, v| {
                let v = v.round() as i32;
                this.settings.set(key, v);
                apply(this, v);
            })))
            .child(div().w(px(48.0)).flex().justify_end().child(format!("{value}{suffix}")))
    }

    fn appearance(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let theme = self.theme;
        let mut themes = div().flex().flex_wrap().gap(px(14.0)).pb_1();
        for t in THEMES {
            let on = theme.id == t.id;
            let r = |v: f32| px(if t.radius == 0.0 { 0.0 } else { v });
            themes = themes.child(
                div()
                    .id(t.id)
                    .w(px(118.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.theme = apply_accent(t, &this.accent_id);
                        this.store("ui/theme", t.id);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(88.0))
                            .rounded(r(9.0))
                            .bg(rgb(t.background))
                            .child(at(2.0, 2.0, 114.0, 16.0).rounded_t(r(7.0)).bg(rgb(t.surface_elevated)))
                            .child(at(10.0, 7.0, 28.0, 6.0).rounded(r(3.0)).bg(rgb(t.text_secondary)))
                            .child(at(98.0, 6.0, 8.0, 8.0).rounded(r(4.0)).bg(rgb(t.accent)))
                            .child(at(2.0, 18.0, 22.0, 68.0).rounded_bl(r(7.0)).bg(rgb(t.surface)))
                            .child(at(32.0, 26.0, 74.0, 38.0).rounded(r(4.0)).bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(rgb(t.accent), 0.0), gpui::linear_color_stop(rgb(t.surface), 1.0))))
                            .child(at(41.0, 70.0, 56.0, 9.0).rounded(r(4.0)).bg(rgb(t.surface_elevated)).border_1().border_color(rgb(t.border)))
                            .child(at(0.0, 0.0, 118.0, 88.0).rounded(r(9.0)).map(|el| if on { el.border_2() } else { el.border_1() }).border_color(rgb(if on { theme.accent } else { theme.border })))
                            .when(on, |el| el.child(at(94.0, 24.0, 18.0, 18.0).rounded_full().bg(rgb(theme.accent)).flex().items_center().justify_center().child(icon("check", 12.0, theme.accent_text)))),
                    )
                    .child(div().text_xs().child(self.t(t.name))),
            );
        }
        let mut cards = vec![self.card("Tema").child(themes)];
        if theme.skin != "win98" {
            let mut row = div().flex().flex_wrap().gap_3().pb_1();
            for (id, light, dark) in ACCENTS {
                let on = self.accent_id == id;
                let c = if theme.id == "modern-dark" { dark } else { light };
                row = row.child(
                    div()
                        .id(id)
                        .size(px(32.0))
                        .rounded_full()
                        .bg(rgb(c))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(on, |el| el.border_2().border_color(rgb(theme.text)).child(icon("check", 14.0, theme.accent_text)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.accent_id = id.into();
                            this.theme = apply_accent(theme_by_id(this.theme.id), id);
                            this.store("ui/accent", id);
                            cx.notify();
                        })),
                );
            }
            cards.push(self.card("Color de acento").child(row));
        }
        let lang = self.settings.get("ui/language", "system");
        cards.push(self.card("Idioma").child(self.setting(
            "Idioma de la interfaz",
            "Se aplica al instante, sin reiniciar. «Según el sistema» usa el idioma del sistema.",
            self.pick(cx, "s-lang", &LANGS, &lang, |t, k| {
                t.lang = if k == "system" { Language::system() } else { Language::from_code(k) };
                t.store("ui/language", k);
                platform::set_tray_labels(t.t("Abrir Foxy Viewer"), t.t("Salir"));
            }),
        )));
        cards.push(self.card("Zoom").child(self.setting(
            "Tipo de zoom con la rueda",
            "«Escalonado» salta de a un paso por vez. «Suavizado» se desliza hacia el nuevo tamaño, con una sensación más fluida.",
            self.pick(cx, "s-zoom", &[("step", "Escalonado"), ("smooth", "Suavizado")], if self.smooth_zoom { "smooth" } else { "step" }, |t, k| {
                t.smooth_zoom = k == "smooth";
                t.store("view/smoothZoom", t.smooth_zoom);
            }),
        )));

        let px_on = self.pixel_mode;
        cards.push(
            self.card("Modo pixel")
                .child(self.setting("Modo pixel", "Para sprites, íconos y dibujos hechos de píxeles: se ven nítidos al ampliar, sin borrosidad, y el zoom llega a 64×.", self.flag(cx, "view/pixelMode", false, true, |t, v| t.pixel_mode = v)))
                .child(self.divider())
                .child(self.setting("Zoom en números enteros", "Pasos cortos que pasan por 1×, 2×, 3×…. Las imágenes pequeñas se abren ampliadas.", self.flag(cx, "view/pixelIntegerZoom", true, px_on, |t, v| t.pixel_integer = v)))
                .child(self.setting("Fondo de ajedrez", "Deja ver las zonas transparentes.", self.flag(cx, "view/pixelCheckerboard", true, px_on, |t, v| t.pixel_checker = v)))
                .child(self.setting("Cuadrícula entre píxeles", "Aparece al ampliar desde 8×.", self.flag(cx, "view/pixelGrid", true, px_on, |t, v| t.pixel_grid = v)))
                .child(self.setting("Editar sin suavizar", "«Tamaño» y «Enderezar» copian píxeles (vecino más cercano), así no aparecen colores nuevos.", self.flag(cx, "view/pixelSharpEdit", true, px_on, |_, _| {}))),
        );
        cards.push(
            self.card("Barra de miniaturas")
                .child(self.setting(
                    "Cuándo se muestra",
                    "«Manual» la abres y cierras tú. «Automática» se cierra al editar y en ventanas estrechas. «Desactivada» oculta la barra y no carga miniaturas ni las fotos de al lado: cada imagen se abre cuando la pides. La pestaña del borde siempre puede invertir la decisión, salvo con la barra desactivada.",
                    self.pick(cx, "s-strip", &STRIPS, &self.strip_mode, |t, k| {
                        t.strip_mode = k.into();
                        t.strip_open = true;
                        t.store("view/stripMode", k);
                    }),
                ))
                .child(self.divider())
                .child(self.setting("Tamaño de las miniaturas", "También puedes arrastrar el borde de la barra con el mouse.", self.number(cx, "view/stripThumbSize", self.strip_thumb as i32, (48, 200), " px", |t, v| t.strip_thumb = v as u32)))
                .child(self.divider())
                .child(self.setting("Columnas", "Útil con muchas imágenes en la carpeta.", self.number(cx, "view/stripColumns", self.strip_columns as i32, (1, 4), "", |t, v| t.strip_columns = v as u32))),
        );
        let mut windows = self
            .card("Ventanas")
            .child(self.setting("Una sola ventana", "Al abrir una imagen desde el Explorador se usa la ventana que ya está abierta, en vez de abrir otra. Se aplica la próxima vez que abras el programa.", self.flag(cx, "window/singleInstance", true, true, |_, _| {})))
            .child(self.divider())
            .child(self.setting(
                "Seguir abierto en la bandeja",
                "Al cerrar la ventana el programa se queda junto al reloj, sin ventana, y suelta las imágenes de la memoria. Al abrirlo de nuevo vuelve a cargar la última foto. Para salir del todo, usa «Salir» en el menú de su icono.",
                self.flag(cx, "window/keepInTray", false, true, |_, v| platform::set_tray_visible(v)),
            ))
            .child(self.divider())
            .child(self.setting(
                "Iniciar con Windows",
                "Abre Foxy Viewer al iniciar sesión.",
                self.flag(cx, "app/startWithWindows", false, true, |t, v| {
                    if let Err(e) = platform::set_autostart(v) {
                        t.error = e;
                        t.store("app/startWithWindows", false);
                    }
                }),
            ));
        if self.settings.get_bool("app/startWithWindows", false) {
            windows = windows.child(self.divider()).child(self.setting(
                "Iniciar minimizado en la bandeja",
                "Arranca sin ventana, solo con el icono junto al reloj, y se abre al instante cuando lo necesites. Si está apagado, al iniciar sesión se abre la ventana. Necesita «Seguir abierto en la bandeja».",
                self.flag(cx, "window/startMinimized", true, true, |t, v| {
                    if v {
                        t.store("window/keepInTray", true);
                        platform::set_tray_visible(true);
                    }
                }),
            ));
        }
        cards.push(windows.child(self.divider()).child(self.setting(
            "Abrir las imágenes con Foxy Viewer",
            "Windows decide con qué programa se abre cada tipo de archivo, y el icono del archivo es el de ese programa. Elige Foxy Viewer en cada formato para que se abran con él y muestren su icono.",
            self.button(cx, "s-apps", "Elegir en Windows…", false, |_, cx| cx.open_url("ms-settings:defaultapps?registeredAppUser=Foxy%20Viewer%20RS")),
        )));

        let on = self.festive_on;
        let mut festive = self
            .card("Adornos festivos")
            .child(self.setting(
                "Adornos en fechas señaladas",
                "Pone adornos discretos en la ventana en Halloween, Día de los Muertos, Navidad, Año Nuevo, Noche de Reyes, San Valentín, San Patricio y Pascua. Solo en los temas modernos.",
                self.flag(cx, "ui/festive", true, true, |t, v| t.festive_on = v),
            ))
            .child(self.divider())
            .child(self.setting("Pieza en la barra de miniaturas", "Muestra el dibujo grande de la esquina inferior de la barra de miniaturas. Apágalo si te estorba; la guirnalda se queda.", self.flag(cx, "ui/festiveCorner", true, on, |t, v| t.festive_corner = v)))
            .child(self.divider())
            .child(self.setting("Fiestas con adornos", "Elige para cuáles quieres ver adornos.", div()));
        for (key, name) in FESTIVALS {
            let lit = !self.festive_off.split(',').any(|k| k == key);
            festive = festive.child(self.setting(
                name,
                "",
                self.switch(cx, key, lit, on, move |t, _| {
                    let mut off: Vec<&str> = t.festive_off.split(',').filter(|k| !k.is_empty() && *k != key).collect();
                    if lit {
                        off.push(key);
                    }
                    t.festive_off = off.join(",");
                    t.store("ui/festiveOff", t.festive_off.clone());
                }),
            ));
        }
        let previews: Vec<_> = std::iter::once(("", "Según la fecha")).chain(FESTIVALS).collect();
        cards.push(festive.child(self.divider()).child(self.setting(
            "Ver los adornos de",
            "Para ver cómo quedan cualquier día del año. Al reiniciar vuelve a «Según la fecha».",
            self.pick(cx, "s-fest", &previews, &self.festive_preview, |t, k| t.festive_preview = k.into()),
        )));
        cards
    }

    fn link(&self, cx: &mut Context<Self>, label: &str, url: String) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(SharedString::from(url.clone()))
            .h(px(38.0))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(theme.radius / 2.0))
            .border_1()
            .border_color(rgb(theme.border))
            .hover(|s| s.border_color(rgb(theme.accent)))
            .cursor_pointer()
            .tooltip(tip(theme, url.clone()))
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
            .child(icon("link", 16.0, theme.accent))
            .child(self.t(label))
    }

    fn links(&self, cx: &mut Context<Self>, items: Vec<(&str, String)>) -> Div {
        div().grid().grid_cols(2).gap(px(10.0)).py_1().children(items.into_iter().map(|(l, u)| self.link(cx, l, u)).collect::<Vec<_>>())
    }

    fn about(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let theme = self.theme;
        let pill = |text: String| div().px_3().py(px(2.0)).rounded(px(theme.radius * 1.5)).bg(rgb(theme.surface_elevated)).text_xs().child(text);
        let badge = |name: &str, side: f32| {
            div().flex_none().size(px(side)).rounded_full().bg(tint(theme.accent, 0x30)).text_color(rgb(theme.accent)).font_weight(FontWeight::SEMIBOLD).flex().items_center().justify_center().child(name[..1].to_string())
        };
        let hero = div()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap_2()
            .px(px(18.0))
            .py(px(16.0))
            .rounded(px(if theme.radius == 0.0 { 0.0 } else { 12.0 }))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.border))
            .child(about_glow(theme.accent))
            .child(img(app_icon()).size(px(72.0)))
            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("Foxy Viewer"))
            .child(pill(self.t("Versión %1").replace("%1", VERSION)).bg(tint(theme.accent, 0x30)).text_color(rgb(theme.accent)))
            .child(div().text_color(rgb(theme.text_secondary)).child(self.t("Un visor y editor de imágenes rápido, con tus archivos siempre contigo.")))
            .child(chips().gap_2().child(self.note(self.t("Creado con"))).child(pill("Rust".into())).child(pill("GPUI".into())))
            .child(div().flex().items_center().gap(px(6.0)).child(icon("effects", 14.0, theme.accent)).child(self.note(self.t("Desarrollado con la ayuda de Claude, de Anthropic"))));
        let offer = self.updater.release.is_some() && self.updater.stage != Stage::Downloading;
        let updates = self
            .card("Actualizaciones")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(self.update_title()))
                    .child(self.button(cx, "s-check", "Buscar ahora", false, |t, cx| t.check_update(true, cx)))
                    .when(offer, |el| el.child(self.button(cx, "s-update", self.update_verb(), true, |t, cx| t.advance_update(cx)))),
            )
            .child(self.setting("Buscar actualizaciones al iniciar (una consulta a GitHub al día, nada más).", "", self.flag(cx, "update/check", true, true, |_, _| {})));
        let site = format!("{} · vulito.carrd.co", self.t("Sitio web"));
        let author = self
            .card("")
            .gap_2()
            .py_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .children(creator_photo().map(|p| img(p).flex_none().size(px(56.0))))
                    .child(div().child(self.note(self.t("Creador y autor"))).child(div().text_base().font_weight(FontWeight::SEMIBOLD).child("Vulito"))),
            )
            .child(self.link(cx, &site, "https://vulito.carrd.co".into()))
            .child(self.links(
                cx,
                [("@VulitoVT", "https://x.com/VulitoVT"), ("@VulitoVRC", "https://x.com/VulitoVRC"), ("@vulitovt", "https://www.instagram.com/vulitovt"), ("VuloB1", "https://github.com/VuloB1")].map(|(l, u)| (l, u.to_string())).into(),
            ))
            .child(self.note(self.t("Si Foxy Viewer te gusta, puedes apoyar su desarrollo.")))
            .child(self.button(cx, "s-kofi", "Invítame a un café en Ko-fi", true, |_, cx| cx.open_url("https://ko-fi.com/vulito")));
        let thanks = self.card("Agradecimientos").child(
            div().grid().grid_cols(2).gap(px(10.0)).pb_1().children(["SymphonyVR", "Emi~", "Seita!", "Ryonikku", "Tofu"].map(|n| div().flex().items_center().gap(px(10.0)).child(badge(n, 32.0)).child(n))),
        );
        let legal = self.card("Legal").child(self.links(cx, vec![("Licencia (GPL-3.0)", format!("{REPO}/blob/main/LICENSE")), ("Licencias de terceros", format!("{REPO}/blob/main/LICENCIAS.md"))]));
        vec![hero, updates, author, thanks, legal]
    }

    pub fn settings_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let classic = theme.skin == "win98";
        let page = self.settings_page.min(PAGES.len() - 1);
        let mut nav = div().w(px(196.0)).flex_none().h_full().px(px(10.0)).py_5().flex().flex_col().gap_1().bg(rgb(theme.surface)).rounded_l(px(theme.radius)).child(
            div().px(px(10.0)).pb_5().text_base().font_weight(FontWeight::SEMIBOLD).child(self.t("Configuración")),
        );
        for (i, (glyph, name, _)) in PAGES.into_iter().enumerate() {
            let on = i == page;
            let fg = if on && classic { theme.accent_text } else { theme.text };
            nav = nav.child(
                div()
                    .id(("settings-page", i))
                    .relative()
                    .h(px(40.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(theme.radius / 2.0))
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .when(on, |el| el.font_weight(FontWeight::SEMIBOLD).bg(tint(theme.accent, if classic { 255 } else { 0x29 })))
                    .when(on && !classic, |el| el.child(at(0.0, 11.0, 3.0, 18.0).rounded(px(1.5)).bg(rgb(theme.accent))))
                    .when(!on, |el| el.hover(|s| s.bg(rgb(theme.surface_elevated))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_page = i;
                        this.combo_open = None;
                        cx.notify();
                    }))
                    .child(icon(glyph, 18.0, if !on { theme.text_secondary } else if classic { fg } else { theme.accent }))
                    .child(self.t(name)),
            );
        }
        let cards = match page {
            0 => self.appearance(cx),
            1 => vec![self.card("").child(self.setting("Preguntar antes de sobrescribir", "Pide confirmación al guardar encima del archivo original.", self.flag(cx, "save/confirmOverwrite", true, true, |_, _| {})))],
            2 => {
                let q = self.settings.get_i32("batch/exportQuality", 90).clamp(1, 100);
                vec![
                    self.card("")
                        .child(self.setting("Calidad de exportación", "Para JPG y WebP al exportar por lote.", self.number(cx, "batch/exportQuality", q, (1, 100), "%", |_, _| {})))
                        .child(self.divider())
                        .child(self.setting("Dígitos de numeración", "Al renombrar por lote: 3 da imagen_001, imagen_002…", self.number(cx, "batch/renamePadding", self.rename_digits as i32, (1, 6), "", |t, v| t.rename_digits = v as usize))),
                ]
            }
            _ => self.about(cx),
        };
        div()
            .id("settings")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .bg(gpui::rgba(0x00000066))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.slider_drag.is_some() {
                    this.drag_slider(f32::from(e.position.x));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.combo_dismiss = None;
                this.end_drags(cx);
            }))
            .child(
                div()
                    .w(px((self.view_w - 40.0).min(860.0)))
                    .h(px((self.view_h - 40.0).min(620.0)))
                    .flex()
                    .rounded(px(theme.radius))
                    .bg(rgb(if classic { theme.surface } else { theme.background }))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .shadow_lg()
                    .child(nav)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .flex()
                            .flex_col()
                            .pl(px(28.0))
                            .pr(px(16.0))
                            .py_4()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .child(div().flex_1().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(self.t(PAGES[page].1))).child(self.note(self.t(PAGES[page].2))))
                                    .child(self.tool(cx, "s-close", "close", "Cerrar", false, |t, _| {
                                        t.show_settings = false;
                                        t.combo_open = None;
                                    })),
                            )
                            .child(self.divider())
                            .child(div().id(("settings-body", page)).flex_1().min_h(px(0.0)).overflow_y_scroll().pr_2().child(div().flex().flex_col().gap_4().children(cards))),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[::core::prelude::v1::test]
    fn exif_reads_like_the_original() {
        let m = foxy_core::meta::ImageMetadata { fnumber: "28/10".into(), focal: "500/10".into(), exposure: "1/250".into(), datetime: "2024:05:06 07:08:09".into(), ..Default::default() };
        let got: Vec<String> = super::exif_rows(&m).into_iter().map(|r| r.1).collect();
        assert_eq!(got, ["f/2.8", "50 mm", "06/05/2024 07:08", "1/250 s"]);
    }
}
