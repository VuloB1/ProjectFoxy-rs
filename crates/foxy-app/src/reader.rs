use super::ui::*;
use super::*;
use foxy_core::comic::{build_spreads, page_size, spread_of_page};
use gpui::AnyElement;

const SLIDER_W: f32 = 260.0;
const FITS: [&str; 3] = ["screen", "height", "width"];

#[derive(Default)]
pub struct Reader {
    key: String,
    sizes: Vec<(u32, u32)>,
    spreads: Vec<(usize, usize)>,
    spread: usize,
    scanned: bool,
    cas_open: bool,
    scroll: (f32, f32),
    wheel_at: Option<Instant>,
    drag: Option<(f32, f32, f32, f32, bool)>,
    cache: HashMap<PathBuf, Arc<foxy_core::Pixels>>,
    side: u32,
    want_page: bool,
    page_job: u32,
    page_loading: u32,
    /// The viewer's document and status, put back on leaving.
    behind: Option<(Option<ImageDocument>, String)>,
}

/// Stable across runs, unlike the standard hasher.
fn book_key(path: &Path) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in path.to_string_lossy().to_lowercase().bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    format!("reader/pos_{h:016x}")
}

fn spread_size(fit: u8, ratio: f32, w: f32, h: f32) -> (f32, f32) {
    let sh = match fit {
        1 => h,
        2 => w / ratio,
        _ => h.min(w / ratio),
    };
    (sh * ratio, sh)
}

impl Viewer {
    pub fn load_reader_settings(&mut self) {
        self.book_rtl = self.settings.get_bool("reader/rightToLeft", true);
        self.book_dual = self.settings.get_bool("reader/doublePage", false);
        self.book_cover = self.settings.get_bool("reader/coverAlone", true);
        let fit = self.settings.get("reader/fit", "screen");
        self.reader_fit = FITS.iter().position(|f| *f == fit).unwrap_or(0) as u8;
    }

    fn save_reader_settings(&mut self) {
        self.settings.set("reader/rightToLeft", self.book_rtl);
        self.settings.set("reader/doublePage", self.book_dual);
        self.settings.set("reader/coverAlone", self.book_cover);
        self.settings.set("reader/fit", FITS[self.reader_fit as usize % 3]);
        let _ = self.settings.save();
    }

    pub fn open_book(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.dirty() && !self.discard_ok {
            self.error = self.t("Guarda o descarta los cambios antes de abrir el lector.");
            return;
        }
        let root = cache_dir().join("comic");
        if !ComicBook::is_book_file(path) {
            match ComicBook::open(path, root) {
                Ok(book) => self.enter_reader(path, book),
                Err(err) => self.reader_error = Some(err),
            }
            return;
        }
        if self.dirty() {
            self.discard_edits();
        }
        self.doc_serial = self.doc_serial.wrapping_add(1);
        let serial = self.doc_serial;
        if self.loading && self.mode == Mode::View {
            self.refresh_preview();
        }
        let before = if self.loading { String::new() } else { self.status.clone() };
        self.loading = true;
        self.load_at = Some(Instant::now());
        self.error.clear();
        self.status = self.t("Cargando…");
        let path = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            // A folder of its own, so an abandoned extraction cannot mix pages with this one.
            let cache = root.join(format!("{}-{serial}", std::process::id()));
            let opened = cx
                .background_executor()
                .spawn({
                    let (path, cache) = (path.clone(), cache.clone());
                    async move {
                        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                            platform::render_pdf_pages(&path, &cache)?;
                            let mut book = ComicBook::open(&cache, cache.join("pages"))?;
                            book.title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                            Ok(book)
                        } else {
                            ComicBook::open(&path, cache)
                        }
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.doc_serial != serial {
                    let _ = std::fs::remove_dir_all(&cache);
                    return;
                }
                this.loading = false;
                this.status = before;
                match opened {
                    Ok(_) if this.dirty() => {
                        this.error = this.t("Guarda o descarta los cambios antes de abrir el lector.");
                    }
                    Ok(book) => {
                        if !matches!(this.mode, Mode::View | Mode::Read | Mode::Edit) {
                            this.leave_mode();
                        }
                        for old in std::fs::read_dir(&root).into_iter().flatten().flatten() {
                            if old.path() != cache {
                                let _ = std::fs::remove_dir_all(old.path()).or_else(|_| std::fs::remove_file(old.path()));
                            }
                        }
                        this.enter_reader(&path, book);
                    }
                    Err(err) => {
                        let _ = std::fs::remove_dir_all(&cache);
                        this.reader_error = Some(err);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn discard_edits(&mut self) {
        self.stack.clear();
        self.saved_recipe = self.stack.recipe_key();
        self.look_id.clear();
        self.adjust = AdjustOp::default();
        self.edit_snapshot = None;
    }

    fn enter_reader(&mut self, path: &Path, book: ComicBook) {
        let archive = ComicBook::is_book_file(path);
        let picture = !archive && path.is_file();
        let key = book_key(if picture { path.parent().unwrap_or(path) } else { path });
        let n = book.page_count();
        self.book_page = if picture {
            let pages: Vec<PathBuf> = (0..n).filter_map(|i| book.page_file(i).map(Path::to_path_buf)).collect();
            index_of(&pages, path).unwrap_or(0)
        } else {
            (self.settings.get_i32(&key, 0).max(0) as usize).min(n.saturating_sub(1))
        };
        if self.dirty() {
            self.discard_edits();
        }
        let behind = self.reader.behind.take().or_else(|| Some((self.document.take(), self.status.clone())));
        self.reader = Reader { key, sizes: vec![(0, 0); n], behind, ..Reader::default() };
        self.status = if archive { file_name(path) } else { book.title.clone() };
        self.hover_pixel = None;
        self.error.clear();
        self.book = Some(book);
        self.mode = Mode::Read;
        self.relayout_reader();
        self.show_book_page();
    }

    pub fn leave_reader(&mut self) {
        self.book = None;
        self.mode = Mode::View;
        if let Some((doc, status)) = std::mem::take(&mut self.reader).behind {
            self.document = doc;
            self.status = status;
        }
        self.shown = None;
        self.refresh_preview();
    }

    fn relayout_reader(&mut self) {
        if self.book_dual && !self.reader.scanned {
            if let Some(book) = &self.book {
                for (i, size) in self.reader.sizes.iter_mut().enumerate() {
                    if let Some(file) = book.page_file(i) {
                        *size = page_size(file);
                    }
                }
            }
            self.reader.scanned = true;
        }
        self.reader.spreads = build_spreads(&self.reader.sizes, self.book_dual, self.book_cover);
        self.reader.spread = spread_of_page(&self.reader.spreads, self.book_page);
    }

    fn current_spread(&self) -> (usize, usize) {
        self.reader.spreads.get(self.reader.spread).copied().unwrap_or((0, 1))
    }

    pub fn close_reader_sharpen(&mut self) -> bool {
        self.mode == Mode::Read && std::mem::take(&mut self.reader.cas_open)
    }

    pub fn toggle_reader_sharpen(&mut self) {
        self.reader.cas_open = !self.reader.cas_open;
    }

    pub fn reader_position(&self) -> String {
        let (first, count) = self.current_spread();
        let last = if count == 2 { format!("–{}", first + 2) } else { String::new() };
        format!("{}{last} / {}", first + 1, self.reader.sizes.len())
    }

    fn go_to_page(&mut self, page: usize) {
        let Some(n) = self.book.as_ref().map(ComicBook::page_count) else { return };
        self.book_page = page.min(n.saturating_sub(1));
        let next = spread_of_page(&self.reader.spreads, self.book_page);
        if next != self.reader.spread {
            self.reader.spread = next;
            self.show_book_page();
        }
    }

    fn turn_page(&mut self, delta: isize) {
        let next = self.reader.spread as isize + delta;
        if let Some(&(first, _)) = usize::try_from(next).ok().and_then(|i| self.reader.spreads.get(i)) {
            self.go_to_page(first);
        }
    }

    fn turn_left(&mut self, left: bool) {
        self.turn_page(if left == self.book_rtl { 1 } else { -1 });
    }

    pub fn show_book_page(&mut self) {
        let side = self.reader_side();
        if self.reader.side != side {
            self.reader.cache.clear();
            self.reader.side = side;
        }
        if self.paint_cached_spread() {
            self.reader.want_page = false;
            return;
        }
        self.reader.want_page = true;
        self.reader.page_job = self.reader.page_job.wrapping_add(1);
    }

    fn spread_files(&self) -> Option<(usize, PathBuf, Option<PathBuf>)> {
        let (first, count) = self.current_spread();
        let book = self.book.as_ref()?;
        let file = book.page_file(first).map(Path::to_path_buf)?;
        let other = (count == 2).then(|| book.page_file(first + 1).map(Path::to_path_buf)).flatten();
        Some((first, file, other))
    }

    fn paint_cached_spread(&mut self) -> bool {
        let Some((first, file, other)) = self.spread_files() else { return false };
        let Some(doc) = self.reader.cache.get(&file).cloned() else { return false };
        if other.as_ref().is_some_and(|f| !self.reader.cache.contains_key(f)) {
            return false;
        }
        let sharpen = self.reader_sharpen;
        let prep = |p: &foxy_core::Pixels| if sharpen > 0 { apply_cas(p, sharpen as f32 / 100.0) } else { p.clone() };
        let mut pixels = prep(&doc);
        if let Some(second) = other.as_ref().and_then(|f| self.reader.cache.get(f)).map(|p| prep(p)) {
            pixels = if self.book_rtl { spread(&second, &pixels) } else { spread(&pixels, &second) };
        }
        let old = self.preview.replace(rgba_to_render(&pixels));
        self.retire(old);
        self.shown = Some(pixels);
        self.reset_reader_scroll();
        if !self.reader.key.is_empty() {
            self.settings.set(&self.reader.key, first);
            let _ = self.settings.save();
        }
        true
    }

    fn reader_side(&self) -> u32 {
        let (_, _, w, h) = self.canvas_box();
        (w.max(h) * 2.0).round().clamp(800.0, 4096.0) as u32
    }

    pub fn prefetch_reader(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Read {
            return;
        }
        if self.book.is_none() {
            return;
        }
        let side = self.reader_side();
        if self.reader.want_page {
            let files: Vec<PathBuf> = self.spread_files().into_iter().flat_map(|(_, file, other)| std::iter::once(file).chain(other)).filter(|p| !self.reader.cache.contains_key(p)).collect();
            if files.is_empty() {
                if self.paint_cached_spread() {
                    self.reader.want_page = false;
                }
            } else if self.reader.page_loading != self.reader.page_job {
                self.reader.page_loading = self.reader.page_job;
                let job = self.reader.page_job;
                let serial = self.doc_serial;
                let spread = self.reader.spread;
                cx.spawn(async move |this, cx| {
                    let loaded = cx.background_executor().spawn(async move {
                        files.into_iter().map(|file| {
                            let pixels = decode_path(&file, Some(side)).map(|d| d.pixels.resized_max(side)).map_err(|e| e.to_string());
                            (file, pixels)
                        }).collect::<Vec<_>>()
                    }).await;
                    this.update(cx, |this, cx| {
                        if this.reader.page_loading == job {
                            this.reader.page_loading = 0;
                        }
                        if this.doc_serial != serial || this.mode != Mode::Read || this.reader.page_job != job || this.reader.spread != spread {
                            return;
                        }
                        for (file, pixels) in loaded {
                            match pixels {
                                Ok(pixels) => {
                                    this.reader.cache.insert(file, Arc::new(pixels));
                                }
                                Err(err) => {
                                    this.error = err;
                                    this.reader.want_page = false;
                                    cx.notify();
                                    return;
                                }
                            }
                        }
                        if this.paint_cached_spread() {
                            this.reader.want_page = false;
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
        let mut pages = Vec::new();
        for s in [self.reader.spread + 1, self.reader.spread + 2, self.reader.spread.wrapping_sub(1)] {
            if let Some(&(first, count)) = self.reader.spreads.get(s) {
                pages.extend(first..first + count);
            }
        }
        let files: Vec<PathBuf> = pages.into_iter().filter_map(|i| self.book.as_ref().and_then(|book| book.page_file(i).map(Path::to_path_buf))).filter(|p| !self.reader.cache.contains_key(p)).collect();
        if files.is_empty() {
            return;
        }
        let serial = self.doc_serial;
        cx.spawn(async move |this, cx| {
            let loaded = cx.background_executor().spawn(async move {
                files.into_iter().filter_map(|file| decode_path(&file, Some(side)).ok().map(|d| (file, d.pixels.resized_max(side)))).collect::<Vec<_>>()
            }).await;
            this.update(cx, |this, cx| {
                if this.doc_serial != serial || this.mode != Mode::Read {
                    return;
                }
                for (file, pixels) in loaded {
                    this.reader.cache.insert(file, Arc::new(pixels));
                }
                if this.reader.cache.len() > 12 {
                    let mut keep: Vec<PathBuf> = this.spread_files().into_iter().flat_map(|(_, file, other)| std::iter::once(file).chain(other)).collect();
                    let extra: Vec<PathBuf> = this.reader.cache.keys().filter(|k| !keep.contains(k)).take(12usize.saturating_sub(keep.len())).cloned().collect();
                    keep.extend(extra);
                    this.reader.cache.retain(|k, _| keep.contains(k));
                }
                if this.reader.want_page && this.paint_cached_spread() {
                    this.reader.want_page = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// (spread width, spread height, view width, view height)
    fn reader_geometry(&self) -> (f32, f32, f32, f32) {
        let (_, _, w, h) = self.canvas_box();
        let ratio = self.shown.as_ref().map(|p| p.width.max(1) as f32 / p.height.max(1) as f32).unwrap_or(0.7);
        let (sw, sh) = spread_size(self.reader_fit, ratio, w, h);
        (sw, sh, w, h)
    }

    fn reset_reader_scroll(&mut self) {
        let (sw, _, w, _) = self.reader_geometry();
        self.reader.scroll = (if self.book_rtl { (sw - w).max(0.0) } else { 0.0 }, 0.0);
    }

    fn reader_scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        let (sw, sh, w, h) = self.reader_geometry();
        let (x, y) = self.reader.scroll;
        let next = ((x + dx).clamp(0.0, (sw - w).max(0.0)), (y + dy).clamp(0.0, (sh - h).max(0.0)));
        self.reader.scroll = next;
        (next.0 - x).abs() > 0.5 || (next.1 - y).abs() > 0.5
    }

    fn reader_step(&mut self, forward: bool) {
        let d = self.canvas_box().3 * 0.85 * if forward { 1.0 } else { -1.0 };
        if !self.reader_scroll_by(0.0, d) {
            self.turn_page(if forward { 1 } else { -1 });
        }
    }

    fn reader_change(&mut self, change: impl FnOnce(&mut Self)) {
        change(self);
        self.save_reader_settings();
        self.relayout_reader();
        self.show_book_page();
    }

    fn set_reader_fit(&mut self, fit: u8) {
        self.reader_fit = fit;
        self.save_reader_settings();
        self.reset_reader_scroll();
    }

    pub fn reader_key(&mut self, key: &str) -> bool {
        match key {
            "left" => self.turn_left(true),
            "right" => self.turn_left(false),
            "space" | "pagedown" | "down" => self.reader_step(true),
            "backspace" | "pageup" | "up" => self.reader_step(false),
            "home" => self.go_to_page(0),
            "end" => self.go_to_page(usize::MAX),
            "escape" => self.leave_reader(),
            "d" => self.reader_change(|v| v.book_dual = !v.book_dual),
            "r" => self.reader_change(|v| v.book_rtl = !v.book_rtl),
            "c" => self.reader_change(|v| v.book_cover = !v.book_cover),
            "1" => self.set_reader_fit(0),
            "2" => self.set_reader_fit(1),
            "3" => self.set_reader_fit(2),
            _ => return false,
        }
        true
    }

    pub fn drag_reader(&mut self, pos: Point<GpuiPixels>) -> bool {
        let Some((sx, sy, lx, ly, moved)) = self.reader.drag else { return false };
        let (x, y) = xy(pos);
        let moved = moved || (x - sx).abs() + (y - sy).abs() > 6.0;
        if !moved {
            return false;
        }
        self.reader.drag = Some((sx, sy, x, y, true));
        self.reader_scroll_by(lx - x, ly - y)
    }

    pub fn end_reader_drag(&mut self) -> bool {
        if self.mode == Mode::Read && self.reader_sharpen != self.settings.get_i32("view/sharpen", 0) {
            self.settings.set("view/sharpen", self.reader_sharpen);
            let _ = self.settings.save();
            let scroll = self.reader.scroll;
            self.show_book_page();
            self.reader.scroll = scroll;
        }
        let Some((x, _, _, _, false)) = self.reader.drag.take() else { return false };
        let w = self.view_w;
        if x < w * 0.3 {
            self.turn_left(true);
        } else if x > w * 0.7 {
            self.turn_left(false);
        }
        true
    }

    pub fn reader_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (sw, sh, w, h) = self.reader_geometry();
        let (first, count) = self.current_spread();
        let total = self.reader.sizes.len();
        let x = if sw > w { -self.reader.scroll.0.min(sw - w) } else { (w - sw) / 2.0 };
        let y = if sh > h { -self.reader.scroll.1.min(sh - h) } else { (h - sh) / 2.0 };
        let mut root = div()
            .id("reader")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(rgb(theme.background))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let d = wheel(e);
                if d == 0.0 {
                    return;
                }
                if !this.reader_scroll_by(0.0, -d * 0.8) {
                    if this.reader.wheel_at.is_some_and(|t| t.elapsed() < Duration::from_millis(140)) {
                        return;
                    }
                    this.reader.wheel_at = Some(Instant::now());
                    this.turn_page(if d < 0.0 { 1 } else { -1 });
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if std::mem::take(&mut this.reader.cas_open) {
                    cx.notify();
                    return;
                }
                let (x, y) = xy(e.position);
                this.reader.drag = Some((x, y, x, y, false));
            }));
        if let Some(image) = &self.preview {
            root = root.child(img(image.clone()).absolute().left(px(x)).top(px(y)).w(px(sw)).h(px(sh)).object_fit(gpui::ObjectFit::Fill));
        }
        if total > 1 {
            let done = w * (first + count) as f32 / total as f32;
            root = root.child(at(if self.book_rtl { w - done } else { 0.0 }, 0.0, done, 3.0).bg(rgb(theme.accent)).opacity(0.85));
        }
        if self.reader.cas_open {
            let shown = if self.reader_sharpen > 0 { format!("{} %", self.reader_sharpen) } else { self.t("Apagada") };
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(6.0))
                    .right(px(12.0))
                    .w(px(300.0))
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.slider(cx, "rd-cas-level", "Nitidez de la vista", shown, self.reader_sharpen as f64, 0.0, 100.0, |this, v| {
                        this.reader_sharpen = v.round() as i32;
                    }))
                    .child(self.note(self.t("Afila lo que ves en pantalla con FSR CAS, de AMD. No cambia el archivo."))),
            );
        }
        let label = if count == 2 { self.tf("Páginas %1-%2 de %3", &[&(first + 1), &(first + 2), &total]) } else { self.tf("Página %1 de %2", &[&(first + 1), &total]) };
        root.child(
            div().absolute().top(px(12.0)).left_0().w_full().flex().justify_center().child(
                div().px_3().py_1().text_sm().rounded(px(theme.radius / 2.0)).bg(rgb(theme.surface)).border_1().border_color(rgb(theme.border)).opacity(0.92).child(label),
            ),
        )
        .into_any_element()
    }

    pub fn reader_dock_width(&self) -> f32 {
        let n = if self.book_dual { 7.0 } else { 6.0 };
        n * ui::DOCK_BTN + SLIDER_W + 1.0 + (n + 1.0) * 4.0
    }

    pub fn reader_dock(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let total = self.reader.sizes.len();
        let (first, _) = self.current_spread();
        let (fit_icon, fit_tip) = match self.reader_fit {
            1 => ("fit-height", "Ajustar al alto (1, 2, 3)"),
            2 => ("fit-width", "Ajustar al ancho (1, 2, 3)"),
            _ => ("fit", "Ajustar a la pantalla (1, 2, 3)"),
        };
        let mut out = vec![
            self.tool(cx, "rd-left", "prev", "Hacia la izquierda", false, |this, _| this.turn_left(true)).w(px(ui::DOCK_BTN)).into_any_element(),
            div()
                .w(px(SLIDER_W))
                .flex_none()
                .child(self.bare_slider(cx, "rd-page", first as f64, 0.0, total.saturating_sub(1).max(1) as f64, self.book_rtl, |this, v| this.go_to_page(v.round() as usize)))
                .into_any_element(),
            self.tool(cx, "rd-right", "next", "Hacia la derecha", false, |this, _| this.turn_left(false)).w(px(ui::DOCK_BTN)).into_any_element(),
            self.dock_sep(),
            self.tool(
                cx,
                "rd-dir",
                if self.book_rtl { "dir-rtl" } else { "dir-ltr" },
                if self.book_rtl { "Lectura de derecha a izquierda (R)" } else { "Lectura de izquierda a derecha (R)" },
                false,
                |this, _| this.reader_change(|v| v.book_rtl = !v.book_rtl),
            )
            .w(px(ui::DOCK_BTN))
            .into_any_element(),
            self.tool(cx, "rd-dual", "multi", "Página doble (D)", self.book_dual, |this, _| this.reader_change(|v| v.book_dual = !v.book_dual)).w(px(ui::DOCK_BTN)).into_any_element(),
        ];
        if self.book_dual {
            out.push(self.tool(cx, "rd-cover", "page", "La portada va sola (C)", self.book_cover, |this, _| this.reader_change(|v| v.book_cover = !v.book_cover)).w(px(ui::DOCK_BTN)).into_any_element());
        }
        out.push(self.tool(cx, "rd-fit", fit_icon, fit_tip, false, |this, _| this.set_reader_fit((this.reader_fit + 1) % 3)).w(px(ui::DOCK_BTN)).into_any_element());
        out.push(self.tool(cx, "rd-close", "close", "Cerrar el lector (Esc)", false, |this, _| this.leave_reader()).w(px(ui::DOCK_BTN)).into_any_element());
        out
    }
}
