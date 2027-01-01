#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod batch;
mod collage_ui;
mod compare;
mod dialogs;
mod editor;
mod gif_ui;
mod icons;
mod reader;
mod ui;
mod platform;
mod theme;

use foxy_core::adjust::{apply_cas, auto_adjusted, AdjustOp, AutoKind};
use foxy_core::comic::ComicBook;
use foxy_core::decode::{decode_path, ImageDocument};
use foxy_core::edit::{EditStack, Operation};
use foxy_core::effects::{all_effects, apply_effect, choice_options, default_values, param_shown, param_toggle};
use foxy_core::rename::{apply_rename, plan_rename};
use foxy_core::lens::{calibrated_on_other_sensor, camera_info, camera_makers, camera_models, find_lens_for, focal_mm, guess_camera_labels, lens_models_matching, manual_values, profile_values};
use foxy_core::festive::{festival_from_key, festival_key, festival_today, Festival};
use foxy_core::folder::{index_of, scan_folder};
use foxy_core::histogram::{compute_histogram, Histogram};
use foxy_core::i18n::{tr, Language};
use foxy_core::looks::{all_looks, apply_look};
use foxy_core::meta::ImageMetadata;
use foxy_core::settings::{cache_dir, AppSettings};
use foxy_core::thumbs::ThumbnailCache;
use foxy_core::write::{can_save_extension, save_image, save_image_with_metadata};
use gpui::AnimationExt;
use gpui::{
    canvas, div, img, point, prelude::*, px, rgb, size, App, Bounds, Context, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    CursorStyle, DragMoveEvent, ExternalPaths, FileDropEvent, ModifiersChangedEvent, ParentElement, PathBuilder, Pixels as GpuiPixels, Point, Render, RenderImage, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, TitlebarOptions, Window, WindowBounds, WindowControlArea,
    WindowOptions, relative,
};
use icons::icon;
use gpui_platform::application;
use image::{Frame, ImageBuffer, Rgba};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use theme::{apply_accent, theme_by_id, Theme, ACCENTS, THEMES};

fn spawn_dialog<T: Send + 'static>(
    cx: &mut Context<Viewer>,
    dialog: impl std::future::Future<Output = T> + Send + 'static,
    done: impl FnOnce(&mut Viewer, T, &mut Context<Viewer>) + 'static,
) {
    if platform::dialog_busy() {
        return;
    }
    platform::set_dialog_busy(true);
    cx.spawn(async move |this, cx| {
        let picked = dialog.await;
        if this
            .update(cx, |this, cx| {
                platform::set_dialog_busy(false);
                done(this, picked, cx);
                cx.notify();
            })
            .is_err()
        {
            platform::set_dialog_busy(false);
        }
    })
    .detach();
}

fn dialog_path(file: rfd::FileHandle) -> PathBuf {
    file.path().to_path_buf()
}

fn dialog_paths(files: Option<Vec<rfd::FileHandle>>) -> Option<Vec<PathBuf>> {
    files.map(|files| files.into_iter().map(dialog_path).collect())
}

fn app_icon() -> Arc<RenderImage> {
    static ICON: std::sync::OnceLock<Arc<RenderImage>> = std::sync::OnceLock::new();
    ICON.get_or_init(load_app_icon).clone()
}

fn load_app_icon() -> Arc<RenderImage> {
    let img = image::load_from_memory(include_bytes!("../../../assets/icons/icon.png"))
        .map(|i| i.into_rgba8())
        .unwrap_or_else(|_| ImageBuffer::from_pixel(16, 16, Rgba([240, 106, 15, 255])));
    let (w, h) = img.dimensions();
    rgba_to_render(&foxy_core::Pixels::new(w, h, img.into_raw()))
}

fn rgba_to_render(pixels: &foxy_core::Pixels) -> Arc<RenderImage> {
    let mut bgra = pixels.rgba.clone();
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buf = ImageBuffer::<Rgba<u8>, _>::from_raw(pixels.width, pixels.height, bgra)
        .unwrap_or_else(|| ImageBuffer::from_pixel(1, 1, Rgba([0, 0, 0, 255])));
    Arc::new(RenderImage::new(vec![Frame::new(buf)]))
}

/// How far the dock stands above the status bar.
const DOCK_RISE: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    View,
    Edit,
    Compare,
    Gif,
    Collage,
    Read,
}

#[derive(Clone)]
enum Pending {
    Open(PathBuf),
    Paste,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnsavedIntent {
    Navigate,
    Close,
}

struct Viewer {
    focus: FocusHandle,
    theme: Theme,
    lang: Language,
    settings: AppSettings,
    thumbs: Arc<ThumbnailCache>,
    mode: Mode,
    path: Option<PathBuf>,
    folder: Vec<PathBuf>,
    index: usize,
    document: Option<ImageDocument>,
    preview: Option<Arc<RenderImage>>,
    thumb_images: Vec<Option<Arc<RenderImage>>>,
    stack: EditStack,
    saved_recipe: String,
    zoom: f32,
    fit: bool,
    pan: Point<GpuiPixels>,
    drag_from: Option<Point<GpuiPixels>>,
    view_rotation: i32,
    status: String,
    error: String,
    edit_tab: usize,
    look_id: String,
    look_amount: f64,
    adjust: AdjustOp,
    effect_id: String,
    effect_values: Vec<f64>,
    effect_mix: f64,
    crop: (f32, f32, f32, f32),
    resize_w: u32,
    resize_h: u32,
    caption_text: String,
    lens_distortion: f64,
    lens_vignette: f64,
    lens_chroma: f64,
    lens_autoscale: bool,
    lens_strength: f64,
    straighten: f64,
    preload: Arc<Mutex<HashMap<PathBuf, ImageDocument>>>,
    parked: Arc<AtomicBool>,
    reader_sharpen: i32,
    pixel_integer: bool,
    pixel_checker: bool,
    pixel_grid: bool,
    pixel_preview: Option<Arc<RenderImage>>,
    pixel_preview_size: (u32, u32),
    pixel_src: Option<Arc<foxy_core::Pixels>>,
    pixel_job: (u32, u32),
    zoom_hud: Option<Instant>,
    index_hud: Option<Instant>,
    copied_hex: Option<(String, Instant)>,
    leave_studio: Option<Mode>,
    reader_error: Option<String>,
    file_drag: bool,
    alt_held: bool,
    load_at: Option<Instant>,
    /// What the notices showed and since when.
    notices: [(String, Instant); 2],
    book: Option<ComicBook>,
    book_page: usize,
    book_rtl: bool,
    book_dual: bool,
    book_cover: bool,
    editor: editor::Editor,
    /// Real pixels per pixel of `shown`.
    shown_scale: f32,
    show_info: bool,
    show_settings: bool,
    show_more: bool,
    /// In "manual" whether the strip shows; in the other modes `false` flips the mode's choice.
    strip_open: bool,
    strip_auto: bool,
    strip_drag: bool,
    strip_scroll: gpui::ScrollHandle,
    thumbs_for: Vec<PathBuf>,
    hist_cache: std::cell::RefCell<Option<Histogram>>,
    updater: dialogs::Updater,
    anim_frame: usize,
    loading: bool,
    saving: bool,
    doc_serial: u64,
    pending: Option<Pending>,
    discard_ok: bool,
    unsaved: Option<UnsavedIntent>,
    show_overwrite: bool,
    show_delete: bool,
    overwrite_dont_ask: bool,
    allow_close: bool,
    /// Opened hidden: GPUI places the window the first time it is activated.
    unplaced: bool,
    zoom_ticking: bool,
    zoom_tick_at: Option<Instant>,
    hover_pixel: Option<(u32, u32, [u8; 4])>,
    show_context: bool,
    context_at: Point<GpuiPixels>,
    view_w: f32,
    view_h: f32,
    crop_drag: Option<(f32, f32)>,
    edit_snapshot: Option<EditStack>,
    lens_maker: String,
    camera_model: String,
    pixel_mode: bool,
    look_group: String,
    shown: Option<foxy_core::Pixels>,
    compare_hold: bool,
    crop_aspect: (f32, f32),
    crop_handle: Option<u8>,
    lens_mode: String,
    effect_group: String,
    settings_page: usize,
    ocr_words: Vec<platform::OcrWord>,
    ocr_on: bool,
    batch_kind: Option<&'static str>,
    batch_on: Vec<bool>,
    reader_fit: u8,
    reader: reader::Reader,
    compare: compare::Compare,
    collage: collage_ui::CollageStudio,
    gif: gif_ui::GifStudio,
    retired: Vec<Arc<RenderImage>>,
    anim_ticking: bool,
    batch: batch::Batch,
    combo_open: Option<&'static str>,
    combo_dismiss: Option<&'static str>,
    resize_keep: bool,
    resize_enhance: bool,
    resize_scrub: Option<(bool, f32, u32)>,
    auto_on: [bool; 3],
    slider_drag: Option<SliderDrag>,
    slider_track: Arc<Cell<(f32, f32)>>,
    effect_handle: bool,
    stretch_guide: Option<usize>,
    accent_id: String,
    smooth_zoom: bool,
    zoom_glide: Option<(f32, f32, f32)>,
    zoom_wheel: f32,
    strip_mode: String,
    strip_thumb: u32,
    strip_columns: u32,
    ocr_anchor: Option<usize>,
    ocr_active: Option<usize>,
    ocr_drag: bool,
    ocr_clicks: usize,
    ocr_click_at: Option<Instant>,
    ocr_click_pos: Option<Point<GpuiPixels>>,
    hist_luma: bool,
    levels_channel: usize,
    curves_channel: usize,
    levels_drag: Option<u8>,
    curve_drag: Option<usize>,
    levels_plot: Arc<Cell<(f32, f32)>>,
    curve_plot: Arc<Cell<(f32, f32, f32, f32)>>,
    festive_on: bool,
    festive_corner: bool,
    festive_off: String,
    festive_preview: String,
    text_edit: Option<&'static str>,
    rename_base: String,
    rename_digits: usize,
}

#[derive(Clone)]
struct SliderDrag {
    min: f64,
    max: f64,
    set: Option<ui::Setter>,
}

impl Viewer {
    fn new(cx: &mut Context<Self>, open: Option<PathBuf>) -> Self {
        let settings = AppSettings::load();
        let accent_id = settings.get("ui/accent", "orange");
        let theme = apply_accent(theme_by_id(&settings.get("ui/theme", "modern-dark")), &accent_id);
        let lang = match settings.get("ui/language", "system").as_str() {
            "system" => Language::system(),
            code => Language::from_code(code),
        };
        let pixel_mode = settings.get_bool("view/pixelMode", false);
        let pixel_integer = settings.get_bool("view/pixelIntegerZoom", true);
        let pixel_checker = settings.get_bool("view/pixelCheckerboard", true);
        let pixel_grid = settings.get_bool("view/pixelGrid", true);
        let reader_sharpen = settings.get_i32("view/sharpen", 0);
        let smooth_zoom = settings.get_bool("view/smoothZoom", false);
        let strip_mode = settings.get("view/stripMode", "manual");
        let strip_thumb = settings.get_i32("view/stripThumbSize", 88).clamp(48, 200) as u32;
        let strip_columns = settings.get_i32("view/stripColumns", 1).clamp(1, 4) as u32;
        let festive_on = settings.get_bool("ui/festive", true);
        let festive_corner = settings.get_bool("ui/festiveCorner", true);
        let festive_off = settings.get("ui/festiveOff", "");
        let rename_digits = settings.get_i32("batch/renamePadding", 3).clamp(1, 6) as usize;
        let mut viewer = Self {
            focus: cx.focus_handle(),
            theme,
            lang,
            settings,
            thumbs: Arc::new(ThumbnailCache::new(cache_dir().join("thumbs"))),
            mode: Mode::View,
            path: None,
            folder: Vec::new(),
            index: 0,
            document: None,
            preview: None,
            thumb_images: Vec::new(),
            stack: EditStack::default(),
            saved_recipe: EditStack::default().recipe_key(),
            zoom: 1.0,
            fit: true,
            pan: Point::default(),
            drag_from: None,
            view_rotation: 0,
            status: String::new(),
            error: String::new(),
            edit_tab: editor::HOME,
            look_id: String::new(),
            look_amount: 1.0,
            adjust: AdjustOp::default(),
            effect_id: String::new(),
            effect_values: Vec::new(),
            effect_mix: 1.0,
            crop: (0.0, 0.0, 1.0, 1.0),
            resize_w: 0,
            resize_h: 0,
            caption_text: String::new(),
            lens_distortion: 0.0,
            lens_vignette: 0.0,
            lens_chroma: 0.0,
            lens_autoscale: true,
            lens_strength: 100.0,
            straighten: 0.0,
            preload: Arc::new(Mutex::new(HashMap::new())),
            parked: Arc::new(AtomicBool::new(false)),
            reader_sharpen,
            pixel_integer,
            pixel_checker,
            pixel_grid,
            pixel_preview: None,
            pixel_preview_size: (0, 0),
            pixel_src: None,
            pixel_job: (0, 0),
            zoom_hud: None,
            index_hud: None,
            copied_hex: None,
            leave_studio: None,
            reader_error: None,
            file_drag: false,
            alt_held: false,
            load_at: None,
            notices: [(String::new(), Instant::now()), (String::new(), Instant::now())],
            book: None,
            book_page: 0,
            book_rtl: true,
            book_dual: false,
            book_cover: true,
            editor: Default::default(),
            shown_scale: 1.0,
            show_info: false,
            show_settings: false,
            show_more: false,
            strip_open: true,
            strip_auto: false,
            strip_drag: false,
            strip_scroll: gpui::ScrollHandle::new(),
            thumbs_for: Vec::new(),
            hist_cache: Default::default(),
            updater: Default::default(),
            anim_frame: 0,
            loading: false,
            saving: false,
            doc_serial: 0,
            pending: None,
            discard_ok: false,
            unsaved: None,
            show_overwrite: false,
            show_delete: false,
            overwrite_dont_ask: false,
            allow_close: false,
            unplaced: false,
            zoom_ticking: false,
            zoom_tick_at: None,
            hover_pixel: None,
            show_context: false,
            context_at: Point::default(),
            view_w: 1280.0,
            view_h: 800.0,
            crop_drag: None,
            edit_snapshot: None,
            lens_maker: String::new(),
            camera_model: String::new(),
            pixel_mode,
            look_group: String::new(),
            shown: None,
            compare_hold: false,
            crop_aspect: (0.0, 0.0),
            crop_handle: None,
            lens_mode: "profile".into(),
            effect_group: String::new(),
            settings_page: 0,
            ocr_words: Vec::new(),
            ocr_on: false,
            batch_kind: None,
            batch_on: Vec::new(),
            reader_fit: 0,
            reader: Default::default(),
            compare: Default::default(),
            collage: Default::default(),
            gif: Default::default(),
            retired: Vec::new(),
            anim_ticking: false,
            batch: Default::default(),
            combo_open: None,
            combo_dismiss: None,
            resize_keep: true,
            resize_enhance: true,
            resize_scrub: None,
            auto_on: [false; 3],
            slider_drag: None,
            slider_track: Arc::new(Cell::new((0.0, 256.0))),
            effect_handle: false,
            stretch_guide: None,
            accent_id,
            smooth_zoom,
            zoom_glide: None,
            zoom_wheel: 0.0,
            strip_mode,
            strip_thumb,
            strip_columns,
            ocr_anchor: None,
            ocr_active: None,
            ocr_drag: false,
            ocr_clicks: 0,
            ocr_click_at: None,
            ocr_click_pos: None,
            hist_luma: false,
            levels_channel: 0,
            curves_channel: 0,
            levels_drag: None,
            curve_drag: None,
            levels_plot: Arc::new(Cell::new((0.0, 256.0))),
            curve_plot: Arc::new(Cell::new((0.0, 0.0, 256.0, 160.0))),
            festive_on,
            festive_corner,
            festive_off,
            festive_preview: String::new(),
            text_edit: None,
            rename_base: "imagen_".into(),
            rename_digits,
        };
        viewer.load_reader_settings();
        if let Some(path) = open {
            viewer.open_path_async(path, cx);
        }
        viewer.auto_check_update(cx);
        platform::set_tray_labels(viewer.t("Abrir Foxy Viewer"), viewer.t("Salir"));
        platform::set_tray_visible(viewer.settings.get_bool("window/keepInTray", false));
        viewer
    }

    fn watch_tray(window: &Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                if platform::dialog_busy() {
                    continue;
                }
                let Some(event) = platform::take_tray_event() else { continue };
                if this.update_in(cx, |this, window, cx| this.on_tray(event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn t(&self, spanish: &str) -> String {
        tr(self.lang, spanish)
    }

    fn tf(&self, spanish: &str, args: &[&dyn std::fmt::Display]) -> String {
        ui::fill(self.t(spanish), args)
    }

    fn dirty(&self) -> bool {
        self.stack.recipe_key() != self.saved_recipe
    }

    fn request_open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.saving {
            self.pending = Some(Pending::Open(path));
            return;
        }
        if self.dirty() && !self.discard_ok {
            self.pending = Some(Pending::Open(path));
            self.unsaved = Some(UnsavedIntent::Navigate);
            return;
        }
        self.open_path_async(path, cx);
    }

    fn request_paste(&mut self) {
        if self.saving {
            self.pending = Some(Pending::Paste);
            return;
        }
        if self.dirty() && !self.discard_ok {
            self.pending = Some(Pending::Paste);
            self.unsaved = Some(UnsavedIntent::Navigate);
            return;
        }
        self.paste_now();
    }

    fn can_save_in_place(&self) -> bool {
        if self.loading || self.saving {
            return false;
        }
        self.path.as_ref().is_some_and(|p| can_save_extension(p))
    }

    fn apply_opened(&mut self, path: PathBuf, doc: ImageDocument) {
        if self.mode == Mode::Read {
            self.leave_reader();
        }
        self.clear_ocr();
        self.error.clear();
        self.zoom_glide = None;
        self.folder = scan_folder(&path);
        self.index = index_of(&self.folder, &path).unwrap_or(0);
        self.strip_scroll.scroll_to_item(self.index);
        if self.folder.len() > 1 {
            self.index_hud = Some(Instant::now());
        }
        self.resize_w = doc.pixels.width;
        self.resize_h = doc.pixels.height;
        self.document = Some(doc);
        self.path = Some(path.clone());
        self.stack.clear();
        self.saved_recipe = self.stack.recipe_key();
        self.look_id.clear();
        self.adjust = AdjustOp::default();
        self.fit = true;
        self.zoom = 1.0;
        self.pan = Point::default();
        self.view_rotation = 0;
        self.straighten = 0.0;
        self.lens_maker.clear();
        self.camera_model.clear();
        self.edit_snapshot = None;
        self.edit_tab = editor::HOME;
        if self.mode == Mode::Edit && self.document.as_ref().is_some_and(|d| d.is_animated()) {
            self.mode = Mode::View;
        }
        self.effect_id.clear();
        self.look_amount = 1.0;
        self.anim_frame = 0;
        self.doc_serial = self.doc_serial.wrapping_add(1);
        self.refresh_preview();
        self.kick_preload();
        self.status.clear();
        self.loading = false;
    }

    fn park_images(&mut self) {
        self.parked.store(true, Ordering::SeqCst);
        self.doc_serial = self.doc_serial.wrapping_add(1);
        self.loading = false;
        self.leave_mode();
        if self.path.is_some() {
            self.document = None;
            self.stack.clear();
            self.saved_recipe = self.stack.recipe_key();
            self.edit_snapshot = None;
        }
        self.refresh_preview();
        let old = self.pixel_preview.take();
        self.retire(old);
        self.pixel_preview_size = (0, 0);
        if let Ok(mut cache) = self.preload.lock() {
            cache.clear();
        }
        self.retired.extend(self.thumb_images.drain(..).flatten());
        self.thumb_images.clear();
        self.thumbs_for.clear();
        self.thumbs.clear_memory();
        self.hist_cache.take();
        self.clear_ocr();
        self.gif.release(&mut self.retired);
        self.collage.release(&mut self.retired);
        foxy_core::vips::release();
        platform::trim_memory();
    }

    fn drop_retired(&mut self, window: &mut Window) {
        for image in self.retired.drain(..) {
            let _ = window.drop_image(image);
        }
    }

    fn unpark_images(&mut self, cx: &mut Context<Self>) {
        if !self.parked.swap(false, Ordering::SeqCst) {
            return;
        }
        if self.document.is_none() {
            if let Some(path) = self.path.clone() {
                self.open_path_async(path, cx);
            }
        }
    }

    fn open_path_async(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if path.is_dir() {
            match scan_folder(&path).into_iter().next() {
                Some(first) => self.open_path_async(first, cx),
                None => self.error = self.t("La carpeta no tiene imágenes"),
            }
            return;
        }
        if gif_ui::is_video(&path) {
            if !self.tool_open() && self.mode != Mode::Collage {
                if self.mode != Mode::Gif {
                    self.toggle_mode(Mode::Gif, cx);
                }
                self.add_to_gif(vec![path], cx);
            }
            return;
        }
        if ComicBook::is_book_file(&path) {
            self.open_book(&path, cx);
            return;
        }
        if let Some(doc) = self.preload.lock().ok().and_then(|mut cache| cache.remove(&path)) {
            self.apply_opened(path, doc);
            self.refresh_thumbs_async(cx);
            return;
        }
        self.loading = true;
        self.load_at = Some(Instant::now());
        self.error.clear();
        self.status = self.t("Abriendo imagen…");
        self.doc_serial = self.doc_serial.wrapping_add(1);
        cx.notify();
        let serial = self.doc_serial;
        cx.spawn(async move |this, cx| {
            let decoding = cx.background_executor().spawn({
                let path = path.clone();
                async move { decode_path(&path, None) }
            });
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            if foxy_core::decode::is_raw_ext(&ext) {
                let early = cx
                    .background_executor()
                    .spawn({
                        let path = path.clone();
                        async move {
                            let (pixels, (w, h)) = foxy_core::native::raw_preview(&path)?;
                            let long = pixels.width.max(pixels.height);
                            if long < 480 {
                                return None;
                            }
                            let pixels = if long > foxy_core::decode::DISPLAY_PROXY_SIDE { pixels.resized_max(foxy_core::decode::DISPLAY_PROXY_SIDE) } else { pixels };
                            let scale = w.max(h) as f32 / pixels.width.max(pixels.height) as f32;
                            let image = rgba_to_render(&pixels);
                            Some((pixels, image, scale))
                        }
                    })
                    .await;
                if let Some((pixels, image, scale)) = early {
                    // Only the canvas changes: the preview never becomes the document.
                    this.update(cx, |this, cx| {
                        if this.doc_serial == serial && this.mode == Mode::View {
                            this.clear_ocr();
                            this.hover_pixel = None;
                            this.zoom_glide = None;
                            this.fit = true;
                            this.pan = Point::default();
                            this.show_pixels(pixels, Some(image), scale);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
            let decoded = decoding.await;
            this.update(cx, |this, cx| {
                if this.doc_serial != serial {
                    return;
                }
                match decoded {
                    Ok(doc) => {
                        this.apply_opened(path, doc);
                        this.refresh_thumbs_async(cx);
                    }
                    Err(err) => {
                        this.error = err.to_string();
                        this.status.clear();
                        this.loading = false;
                        if this.mode == Mode::View {
                            this.refresh_preview();
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn kick_preload(&self) {
        if self.parked.load(Ordering::SeqCst) || self.strip_mode == "off" || !self.strip_visible() || self.folder.len() < 2 {
            return;
        }
        let len = self.folder.len();
        let paths = [
            self.folder[(self.index + 1) % len].clone(),
            self.folder[(self.index + len - 1) % len].clone(),
        ];
        let cache = self.preload.clone();
        let parked = self.parked.clone();
        std::thread::spawn(move || {
            for path in paths {
                if parked.load(Ordering::SeqCst) {
                    return;
                }
                if cache.lock().map(|c| c.contains_key(&path)).unwrap_or(true) {
                    continue;
                }
                if let Ok(doc) = decode_path(&path, None) {
                    if parked.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Ok(mut slot) = cache.lock() {
                        if slot.len() >= 2 {
                            slot.clear();
                        }
                        slot.insert(path, doc);
                    }
                }
            }
        });
    }

    fn refresh_thumbs_async(&mut self, cx: &mut Context<Self>) {
        if self.parked.load(Ordering::SeqCst) || !self.strip_visible() {
            self.retired.extend(self.thumb_images.drain(..).flatten());
            self.thumb_images.clear();
            self.thumbs_for.clear();
            self.thumbs.clear_memory();
            return;
        }
        if self.thumbs_for == self.folder {
            return;
        }
        let folder = Arc::new(self.folder.clone());
        self.thumbs_for = self.folder.clone();
        let thumbs = self.thumbs.clone();
        self.retired.extend(self.thumb_images.drain(..).flatten());
        self.thumb_images = vec![None; folder.len()];
        let mut order: Vec<usize> = (0..folder.len()).collect();
        order.sort_by_key(|i| i.abs_diff(self.index));
        let edge = if self.strip_thumb > 110 { 256 } else { 160 };
        let parked = self.parked.clone();
        cx.spawn(async move |this, cx| {
            for chunk in order.chunks(12) {
                if parked.load(Ordering::SeqCst) {
                    break;
                }
                let (chunk, files, cache, parked) = (chunk.to_vec(), folder.clone(), thumbs.clone(), parked.clone());
                let images = cx
                    .background_executor()
                    .spawn(async move {
                        if parked.load(Ordering::SeqCst) {
                            return Vec::new();
                        }
                        chunk.into_iter().map(|i| (i, cache.get(&files[i], edge).map(|p| rgba_to_render(&p)))).collect::<Vec<_>>()
                    })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if this.parked.load(Ordering::SeqCst) || this.thumbs_for != *folder {
                        return false;
                    }
                    for (i, image) in images {
                        this.thumb_images[i] = image;
                    }
                    cx.notify();
                    true
                });
                if !alive.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn go(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.folder.is_empty() {
            return;
        }
        let len = self.folder.len() as isize;
        let next = (self.index as isize + delta).rem_euclid(len) as usize;
        let path = self.folder[next].clone();
        self.request_open(path, cx);
    }

    fn current_pixels(&self) -> Option<foxy_core::Pixels> {
        self.document.as_ref().map(|doc| self.stack.render(&doc.pixels))
    }

    fn save_current(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.error = self.t("Espera a que termine de cargarse la otra imagen antes de guardar.");
            return;
        }
        if self.saving {
            self.error = self.t("Ya se está guardando: espera a que termine.");
            return;
        }
        if !self.can_save_in_place() {
            self.save_as(cx);
            return;
        }
        if self.settings.get_bool("save/confirmOverwrite", true) {
            self.overwrite_dont_ask = false;
            self.show_overwrite = true;
            return;
        }
        if let Some(path) = self.path.clone() {
            self.start_save(path, cx);
        }
    }

    fn save_as(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.saving {
            self.save_current(cx);
            return;
        }
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imagen.png".into());
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("WebP", &["webp"])
            .add_filter("TIFF", &["tif", "tiff"])
            .add_filter("BMP", &["bmp"])
            .set_file_name(name);
        spawn_dialog(cx, async move { dialog.save_file().await.map(dialog_path) }, |this, path, cx| {
            let Some(path) = path else { return };
            let path = if path.extension().is_none() { path.with_extension("png") } else { path };
            this.start_save(path, cx);
        });
    }

    fn start_save(&mut self, dest: PathBuf, cx: &mut Context<Self>) {
        let Some(doc) = &self.document else { return };
        let (base, stack) = (doc.pixels.clone(), self.stack.clone());
        let recipe = self.stack.recipe_key();
        let serial = self.doc_serial;
        let source = self.path.clone();
        self.saving = true;
        self.error.clear();
        self.status = self.t("Guardando…");
        cx.spawn(async move |this, cx| {
            let dest_for_save = dest.clone();
            let result = cx
                .background_executor()
                .spawn(async move { save_image_with_metadata(&stack.render(&base), &dest_for_save, 95, source.as_deref()) })
                .await;
            this.update(cx, |this, cx| this.finish_save(result, recipe, serial, dest, cx))
                .ok();
        })
        .detach();
    }

    fn finish_save(
        &mut self,
        result: foxy_core::write::SaveResult,
        recipe: String,
        serial: u64,
        dest: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.saving = false;
        let pending = self.pending.take();
        if !result.ok {
            self.status.clear();
            self.error = self.tf("No se pudo guardar «%1»: %2", &[&dest.display(), &result.error]);
            cx.notify();
            return;
        }
        if let Ok(mut cache) = self.preload.lock() {
            cache.remove(&dest);
        }
        if let Some(path) = self.path.as_ref().filter(|_| serial == self.doc_serial && self.mode != Mode::Read) {
            self.folder = scan_folder(path);
            self.index = index_of(&self.folder, path).unwrap_or(0);
            self.thumbs_for.clear();
            self.refresh_thumbs_async(cx);
        }
        if serial == self.doc_serial {
            self.saved_recipe = recipe;
        }
        self.status = if result.warning.is_empty() {
            self.t("Guardado")
        } else {
            self.t(&result.warning)
        };
        match pending {
            Some(Pending::Open(path)) => self.open_path_async(path, cx),
            Some(Pending::Paste) => self.paste_now(),
            Some(Pending::Close) => {
                self.allow_close = true;
            }
            None => {}
        }
        cx.notify();
    }

    fn resolve_unsaved(&mut self, choice: &str, cx: &mut Context<Self>) {
        let intent = self.unsaved.take();
        let pending = self.pending.take();
        if choice == "cancel" || intent.is_none() {
            return;
        }
        if choice == "save" {
            self.pending = pending.or(match intent {
                Some(UnsavedIntent::Close) => Some(Pending::Close),
                _ => None,
            });
            if self.can_save_in_place() {
                if let Some(path) = self.path.clone() {
                    self.start_save(path, cx);
                }
            } else {
                self.save_as(cx);
                if !self.saving {
                    self.pending = None;
                }
            }
            return;
        }
        self.discard_ok = true;
        match pending {
            Some(Pending::Open(path)) => self.open_path_async(path, cx),
            Some(Pending::Paste) => self.paste_now(),
            Some(Pending::Close) | None if intent == Some(UnsavedIntent::Close) => {
                self.allow_close = true;
            }
            _ => {}
        }
        self.discard_ok = false;
    }

    fn paste_now(&mut self) {
        match platform::paste_image_from_clipboard() {
            Ok(pixels) => {
                self.clear_ocr();
                self.error.clear();
                self.zoom_glide = None;
                self.anim_frame = 0;
                self.pan = Point::default();
                self.edit_snapshot = None;
                self.edit_tab = editor::HOME;
                self.effect_id.clear();
                self.straighten = 0.0;
                self.view_rotation = 0;
                self.look_id.clear();
                self.look_amount = 1.0;
                self.adjust = AdjustOp::default();
                let width = pixels.width;
                let height = pixels.height;
                self.document = Some(ImageDocument {
                    path: String::new(),
                    pixels,
                    source_width: width,
                    source_height: height,
                    is_preview: false,
                    file_size: 0,
                    metadata: ImageMetadata::default(),
                    display_proxy: None,
                    animation_frames: Vec::new(),
                    animation_delays_ms: Vec::new(),
                });
                self.path = None;
                self.folder.clear();
                self.thumbs_for.clear();
                self.retired.extend(self.thumb_images.drain(..).flatten());
                self.stack.clear();
                self.saved_recipe = self.stack.recipe_key();
                self.doc_serial = self.doc_serial.wrapping_add(1);
                self.loading = false;
                self.resize_w = width;
                self.resize_h = height;
                self.fit = true;
                self.refresh_preview();
                self.status.clear();
            }
            Err(err) => self.error = err,
        }
    }

    fn jump_end(&mut self, last: bool, cx: &mut Context<Self>) {
        if self.folder.is_empty() {
            return;
        }
        let path = if last {
            self.folder[self.folder.len() - 1].clone()
        } else {
            self.folder[0].clone()
        };
        self.request_open(path, cx);
    }

    fn dialog_open(&self) -> bool {
        self.show_settings || self.show_more || self.show_delete || self.show_overwrite || self.unsaved.is_some() || self.batch_kind.is_some() || self.leave_studio.is_some() || self.reader_error.is_some()
    }

    fn escape(&mut self) {
        self.error.clear();
        if self.unsaved.is_some() {
            self.unsaved = None;
            self.pending = None;
            return;
        }
        if self.leave_studio.is_some() {
            self.leave_studio = None;
            return;
        }
        if self.reader_error.is_some() {
            self.reader_error = None;
            return;
        }
        if self.dialog_open() || self.show_info || self.show_context {
            self.show_settings = false;
            self.show_more = false;
            self.show_info = false;
            self.show_delete = false;
            self.show_overwrite = false;
            self.show_context = false;
            self.combo_open = None;
            self.close_batch();
            return;
        }
        if self.ocr_on {
            self.clear_ocr();
            self.status.clear();
            return;
        }
        if self.tool_open() {
            self.close_tool(false);
            return;
        }
        if (self.mode == Mode::Gif && self.gif_back()) || self.close_reader_sharpen() {
            return;
        }
        if self.studio_has_work() {
            self.leave_studio = Some(Mode::View);
            return;
        }
        self.leave_mode();
    }

    fn leave_mode(&mut self) {
        self.text_edit = None;
        self.combo_open = None;
        self.hover_pixel = None;
        self.clear_ocr();
        match self.mode {
            Mode::Read => self.leave_reader(),
            Mode::Compare => self.close_compare(),
            Mode::Edit => {
                self.close_tool(false);
                self.mode = Mode::View;
            }
            _ => self.mode = Mode::View,
        }
    }

    fn studio_has_work(&self) -> bool {
        match self.mode {
            Mode::Gif => self.gif.has_work(),
            Mode::Collage => self.collage.has_work(),
            _ => false,
        }
    }

    fn discard_studio(&mut self) {
        self.gif.release(&mut self.retired);
        self.collage.release(&mut self.retired);
    }

    fn toggle_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let same = self.mode == mode;
        if self.studio_has_work() {
            self.leave_studio = Some(if same { Mode::View } else { mode });
            cx.notify();
            return;
        }
        self.leave_mode();
        cx.notify();
        if same {
            return;
        }
        match mode {
            Mode::Edit => self.enter_edit(),
            Mode::Read => {
                if let Some(path) = self.path.clone() {
                    self.open_book(&path, cx);
                } else {
                    let title = self.t("Leer un cómic o manga");
                    let filter = self.tf("Cómics (%1)", &[&"*.cbz *.zip *.pdf"]);
                    let dialog = rfd::AsyncFileDialog::new().set_title(title).add_filter(filter, &["cbz", "zip", "pdf"]);
                    spawn_dialog(cx, async move { dialog.pick_file().await.map(dialog_path) }, |this, path, cx| {
                        if let Some(path) = path {
                            this.open_book(&path, cx);
                        }
                    });
                }
            }
            Mode::Gif => self.mode = Mode::Gif,
            Mode::Collage => self.open_collage(),
            Mode::Compare => self.open_compare(cx),
            Mode::View => {}
        }
    }

    fn dock_width(&self) -> f32 {
        match self.mode {
            Mode::Read => self.reader_dock_width(),
            Mode::Compare => compare::Compare::dock_width(),
            Mode::Edit if self.tool_open() => 3.0 * ui::DOCK_BTN + 2.0 * 4.0,
            Mode::Edit => 7.0 * ui::DOCK_BTN + 6.0 * 4.0,
            Mode::View => 9.0 * ui::DOCK_BTN + 8.0 * 4.0,
            _ => 0.0,
        }
    }

    fn viewer_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.tool_open() && !matches!(key, "z" | "y" | "=" | "+" | "-" | "0" | "1" | "f" | "i") {
            if key == "enter" {
                self.apply_tool();
            }
            return;
        }
        match key {
            "left" => self.go(-1, cx),
            "right" => self.go(1, cx),
            "home" => self.jump_end(false, cx),
            "end" => self.jump_end(true, cx),
            "t" if event.keystroke.modifiers.control => self.toggle_ocr(cx),
            "s" if event.keystroke.modifiers.control && event.keystroke.modifiers.shift => self.save_as(cx),
            "s" if event.keystroke.modifiers.control && self.mode == Mode::Edit && (self.stack.can_undo() || self.dirty()) => self.save_current(cx),
            "z" if event.keystroke.modifiers.control && self.mode == Mode::Edit => self.step_history(event.keystroke.modifiers.shift),
            "y" if event.keystroke.modifiers.control && self.mode == Mode::Edit => self.step_history(true),
            key @ ("=" | "+" | "-") if event.keystroke.modifiers.control => self.zoom_center(if key == "-" { 1.0 / 1.08 } else { 1.08 }, cx),
            "0" if event.keystroke.modifiers.control => self.fit_view(),
            "1" if event.keystroke.modifiers.control => self.toggle_actual_size(),
            "r" if self.mode == Mode::View => {
                self.turn_view(90);
            }
            "i" => self.show_info = !self.show_info,
            "e" => self.toggle_mode(Mode::Edit, cx),
            "f" => self.fit_view(),
            "delete" if self.mode == Mode::View => self.show_delete = self.path.is_some(),
            "c" if event.keystroke.modifiers.control => self.copy_current(),
            "a" if event.keystroke.modifiers.control && self.ocr_on => self.select_all_text(),
            "v" if event.keystroke.modifiers.control && self.mode == Mode::View => self.request_paste(),
            _ => {}
        }
    }

    fn clear_ocr(&mut self) {
        self.ocr_on = false;
        self.ocr_words.clear();
        self.ocr_anchor = None;
        self.ocr_active = None;
        self.ocr_drag = false;
    }

    fn select_all_text(&mut self) {
        if !self.ocr_words.is_empty() {
            self.ocr_anchor = Some(0);
            self.ocr_active = Some(self.ocr_words.len() - 1);
        }
    }

    /// Reads the picture as shown, so pasted, edited and unusual formats work too.
    fn toggle_ocr(&mut self, cx: &mut Context<Self>) {
        self.status.clear();
        if self.ocr_on {
            self.clear_ocr();
            return;
        }
        let Some(doc) = self.document.as_ref().filter(|d| self.mode == Mode::View && !d.is_animated()) else { return };
        let (base, stack, serial) = (doc.pixels.clone(), self.stack.clone(), self.doc_serial);
        self.ocr_on = true;
        self.status = self.t("Buscando texto…");
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let pixels = stack.render(&base).resized_max(4000);
                    let file = std::env::temp_dir().join(format!("foxy-ocr-{}.png", ui::seed()));
                    let saved = save_image(&pixels, &file, 95);
                    if !saved.ok {
                        return Err(saved.error);
                    }
                    let words = platform::recognize_words(&file);
                    let _ = std::fs::remove_file(&file);
                    let (w, h) = (pixels.width.max(1) as f32, pixels.height.max(1) as f32);
                    Ok(words?.into_iter().map(|o| platform::OcrWord { x: o.x / w, y: o.y / h, w: o.w / w, h: o.h / h, text: o.text }).collect::<Vec<_>>())
                })
                .await;
            this.update(cx, |this, cx| {
                if this.doc_serial != serial || !this.ocr_on {
                    return;
                }
                this.status.clear();
                match found {
                    Ok(words) if !words.is_empty() => this.ocr_words = words,
                    Ok(_) => {
                        this.ocr_on = false;
                        this.status = this.t("No se ha encontrado texto en la imagen");
                    }
                    Err(err) => {
                        this.ocr_on = false;
                        this.error = this.t(&err);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn recycle_current(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            self.error = self.t("Ya se está guardando: espera a que termine.");
            return;
        }
        let Some(path) = self.path.clone() else { return };
        if let Err(err) = platform::recycle(&path) {
            self.error = err;
            return;
        }
        self.folder.retain(|p| p != &path);
        if self.folder.is_empty() {
            self.path = None;
            self.document = None;
            self.clear_ocr();
            self.refresh_preview();
            self.refresh_thumbs_async(cx);
            self.stack.clear();
            self.saved_recipe = self.stack.recipe_key();
            return;
        }
        let next = self.index.min(self.folder.len() - 1);
        let next_path = self.folder[next].clone();
        self.open_path_async(next_path, cx);
    }

    fn request_close(&mut self, window: &mut Window) -> bool {
        if self.allow_close {
            return true;
        }
        if self.saving {
            self.pending = Some(Pending::Close);
            self.status = self.t("Guardando…");
            return false;
        }
        if self.dirty() {
            self.pending = Some(Pending::Close);
            self.unsaved = Some(UnsavedIntent::Close);
            return false;
        }
        if self.settings.get_bool("window/keepInTray", false) {
            self.park_images();
            self.drop_retired(window);
            platform::set_tray_visible(true);
            platform::hide_main_window();
            return false;
        }
        true
    }

    fn set_wallpaper_current(&mut self) {
        let Some(pixels) = self.current_pixels() else { return };
        let _ = std::fs::create_dir_all(cache_dir());
        let dest = cache_dir().join("wallpaper.png");
        let result = save_image(&pixels, &dest, 95);
        if !result.ok {
            self.error = result.error;
            return;
        }
        match platform::set_wallpaper(&dest) {
            Ok(()) => self.status = self.t("Fondo de escritorio cambiado"),
            Err(err) => self.error = err,
        }
    }

    fn handle_text_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(field) = self.text_edit else { return false };
        if self.show_settings {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        if matches!(key, "enter" | "escape") {
            if field == "caption" || (key == "escape" && self.batch_kind.is_some()) {
                return false;
            }
            if field == "col-template" && key == "enter" {
                self.save_collage_template();
            }
            self.text_edit = None;
            return true;
        }
        let typed = if ctrl {
            if key != "v" {
                return false;
            }
            cx.read_from_clipboard().and_then(|c| c.text()).map(|t| t.replace(['\r', '\n'], " ")).unwrap_or_default()
        } else if key == "backspace" {
            String::new()
        } else {
            let typed = event.keystroke.key_char.clone().filter(|ch| !ch.is_empty() && ch.chars().all(|c| !c.is_control()));
            match typed {
                Some(ch) => ch,
                None if key == "space" => " ".into(),
                None if key.chars().count() == 1 => key.into(),
                None => return field != "caption",
            }
        };
        let (text, limit) = match field {
            "rename" => (&mut self.rename_base, 80),
            "caption" => (&mut self.caption_text, 200),
            "batch-filter" => (&mut self.batch.filter, 60),
            "batch-side" => (&mut self.batch.max_side, 5),
            "batch-start" => (&mut self.batch.start, 6),
            "resize-w" | "resize-h" => (&mut self.editor.size_text, 5),
            "lens-filter" => (&mut self.editor.lens_filter, 40),
            "col-template" => (&mut self.collage.template_name, 40),
            "gif-text" => (self.gif.text_mut(), 120),
            _ => return false,
        };
        if key == "backspace" {
            text.pop();
        } else {
            let room = limit - text.chars().count().min(limit);
            let numeric = matches!(field, "batch-side" | "batch-start" | "resize-w" | "resize-h");
            text.extend(typed.chars().filter(|c| !numeric || c.is_ascii_digit()).take(room));
        }
        if field == "caption" {
            self.preview_effect();
        } else if field.starts_with("resize-") {
            self.size_typed(field);
        }
        true
    }

    fn selected_batch(&self) -> Vec<PathBuf> {
        self.folder
            .iter()
            .enumerate()
            .filter(|(i, _)| self.batch_on.get(*i).copied().unwrap_or(false))
            .map(|(_, p)| p.clone())
            .collect()
    }

    fn batch_rename(&mut self, cx: &mut Context<Self>) {
        self.error.clear();
        let selected = self.selected_batch();
        match apply_rename(&selected, &self.rename_base, self.batch.first_number(), self.rename_digits) {
            Ok(finals) => {
                let current = self.path.clone();
                let reopen = current.as_ref().and_then(|cur| {
                    selected.iter().position(|p| p == cur).and_then(|i| finals.get(i).cloned())
                });
                if let Ok(mut cache) = self.preload.lock() {
                    cache.clear();
                }
                self.thumbs_for.clear();
                if let Some(path) = reopen.or(current).or_else(|| finals.first().cloned()) {
                    if self.dirty() {
                        self.folder = scan_folder(&path);
                        self.index = index_of(&self.folder, &path).unwrap_or(0);
                        self.path = Some(path);
                        self.refresh_thumbs_async(cx);
                    } else {
                        self.open_path_async(path, cx);
                    }
                }
                self.status = self.tf("%1 archivos renombrados", &[&finals.len()]);
                self.error.clear();
            }
            Err(err) => self.error = err,
        }
    }

    fn pick_open(&mut self, cx: &mut Context<Self>) {
        let exts: Vec<&str> = foxy_core::supported_extensions().iter().copied().chain(gif_ui::VIDEOS).collect();
        let filter = self.tf("Imágenes, vídeos y cómics (%1)", &[&"*.jpg *.png *.mp4 *.cbz …"]);
        let dialog = rfd::AsyncFileDialog::new().add_filter(filter, &exts);
        spawn_dialog(cx, async move { dialog.pick_file().await.map(dialog_path) }, |this, path, cx| {
            if let Some(path) = path {
                this.request_open(path, cx);
            }
        });
    }

    /// Fed by a timer: a hidden window does not render.
    fn on_tray(&mut self, event: platform::TrayEvent, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.unplaced) {
            window.activate_window();
        } else {
            platform::show_main_window();
        }
        match event {
            platform::TrayEvent::Open => {
                if let Some(path) = platform::take_handed() {
                    self.parked.store(false, Ordering::SeqCst);
                    if matches!(self.mode, Mode::Compare | Mode::Gif | Mode::Collage) {
                        self.leave_mode();
                    }
                    self.request_open(path, cx);
                } else {
                    self.unpark_images(cx);
                }
            }
            platform::TrayEvent::Quit => {
                if self.dirty() {
                    self.pending = Some(Pending::Close);
                    self.unsaved = Some(UnsavedIntent::Close);
                } else {
                    self.allow_close = true;
                    platform::set_tray_visible(false);
                    cx.quit();
                }
            }
        }
        cx.notify();
    }

    fn tick_notices(&mut self, cx: &mut Context<Self>) {
        let wake = |after: Duration| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        };
        let hud = Duration::from_millis(900);
        if let Some(at) = self.zoom_hud {
            if at.elapsed() >= hud {
                self.zoom_hud = None;
            } else {
                wake(hud - at.elapsed().min(hud));
            }
        }
        if let Some(at) = self.index_hud {
            if at.elapsed() >= hud {
                self.index_hud = None;
            } else {
                wake(hud - at.elapsed().min(hud));
            }
        }
        if let Some((_, at)) = &self.copied_hex {
            let life = Duration::from_millis(700);
            if at.elapsed() >= life {
                self.copied_hex = None;
            } else {
                wake(life - at.elapsed().min(life));
            }
        }
        if self.loading {
            wake(Duration::from_millis(33));
        }
        let sticky = self.loading || self.saving || self.mode == Mode::Read || (self.ocr_on && self.ocr_words.is_empty());
        for (k, (text, ms)) in [(&mut self.status, 3000), (&mut self.error, 5000)].into_iter().enumerate() {
            let life = Duration::from_millis(ms);
            let (seen, since) = &mut self.notices[k];
            if seen != text {
                *seen = text.clone();
                *since = Instant::now();
                if !text.is_empty() {
                    wake(life);
                }
            } else if !text.is_empty() && since.elapsed() >= life && !(k == 0 && sticky) {
                text.clear();
                seen.clear();
            }
        }
    }

    fn tick_animation(&mut self, cx: &mut Context<Self>) {
        if self.anim_ticking || self.mode != Mode::View {
            return;
        }
        let Some(doc) = self.document.as_ref().filter(|d| d.is_animated()) else { return };
        let delay = doc.animation_delays_ms.get(self.anim_frame).copied().unwrap_or(100);
        self.anim_ticking = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(delay.max(20) as u64)).await;
            this.update(cx, |this, cx| {
                this.anim_ticking = false;
                let frames = this.document.as_ref().map_or(0, |d| d.animation_frames.len());
                if frames > 1 && this.mode == Mode::View && !this.stack.can_undo() {
                    this.anim_frame = (this.anim_frame + 1) % frames;
                    this.refresh_preview();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn end_drags(&mut self, cx: &mut Context<Self>) {
        self.resize_scrub = None;
        let sliding = self.slider_drag.take().is_some();
        if std::mem::take(&mut self.strip_drag) {
            self.settings.set("view/stripThumbSize", self.strip_thumb);
            let _ = self.settings.save();
        } else if sliding && self.show_settings {
            let _ = self.settings.save();
        }
        if self.compare_hold {
            self.compare_hold = false;
            self.refresh_preview();
            self.preview_effect();
        }
        self.levels_drag = None;
        self.curve_drag = None;
        self.end_compare_drag();
        self.end_gif_drag();
        self.end_collage_drag(sliding);
        self.end_reader_drag();
        cx.notify();
    }
}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick_animation(cx);
        self.tick_notices(cx);
        let theme = self.theme;
        let mut title = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.dirty() {
            title.push_str(" *");
        }
        if self.mode == Mode::Read {
            title = self.book.as_ref().map(|b| b.title.clone()).unwrap_or_default();
        }
        if self.allow_close {
            window.remove_window();
        }
        if !self.focus.is_focused(window) {
            self.focus.focus(window, cx);
        }
        let viewport = window.viewport_size();
        self.view_w = f32::from(viewport.width);
        self.view_h = f32::from(viewport.height);
        let auto = self.mode == Mode::Edit || self.view_w < 900.0;
        if auto != self.strip_auto {
            self.strip_auto = auto;
            if self.strip_mode == "auto" {
                self.strip_open = true;
            }
        }
        let thumbs_stale = if self.strip_visible() {
            self.thumbs_for != self.folder
        } else {
            !self.thumb_images.is_empty() || !self.thumbs_for.is_empty()
        };
        if thumbs_stale {
            cx.defer_in(window, |this, _, cx| {
                if this.strip_visible() {
                    if this.thumbs_for != this.folder {
                        this.refresh_thumbs_async(cx);
                    }
                } else if !this.thumb_images.is_empty() || !this.thumbs_for.is_empty() {
                    this.refresh_thumbs_async(cx);
                }
            });
        }
        self.prepare_editor(cx);
        self.prepare_pixel_preview(cx);
        self.prepare_collage();
        self.prepare_gif(cx);
        self.prepare_compare(cx);
        self.prefetch_reader(cx);
        for image in self.retired.drain(..) {
            let _ = window.drop_image(image);
        }
        let zoom_label = if let (Some(_), Some((_, _, dw, _, iw, ih))) = (&self.document, self.image_rect()) {
            format!("{iw} × {ih}   {}%", (dw / iw as f32 * 100.0).round() as i32)
        } else {
            String::new()
        };

        div()
            .id("root")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.text))
            .font_family(if theme.skin == "win98" { "Tahoma" } else { "Segoe UI" })
            .on_drag_move(cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                if !this.file_drag {
                    this.file_drag = true;
                    cx.notify();
                }
            }))
            .on_file_drop_exit(cx.listener(|this, _: &FileDropEvent, _, cx| {
                this.file_drag = false;
                cx.notify();
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                if this.alt_held != event.modifiers.alt {
                    this.alt_held = event.modifiers.alt;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.file_drag = false;
                let paths = paths.paths();
                match this.mode {
                    Mode::Compare => this.drop_on_compare(paths, window.mouse_position(), cx),
                    Mode::Collage => this.drop_on_collage(paths, window.mouse_position()),
                    Mode::Gif => this.add_to_gif(paths.to_vec(), cx),
                    _ if this.tool_open() || this.dialog_open() => {}
                    _ => {
                        if let Some(path) = paths.first() {
                            this.request_open(path.clone(), cx);
                        }
                    }
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.strip_drag {
                    let cols = this.strip_columns as f32;
                    this.strip_thumb = ((f32::from(event.position.x) - 16.0 - (cols - 1.0) * 6.0) / cols).clamp(48.0, 200.0) as u32;
                    cx.notify();
                }
                if this.slider_drag.is_some() {
                    this.drag_slider(f32::from(event.position.x));
                    cx.notify();
                }
                if this.levels_drag.is_some() {
                    this.drag_levels(f32::from(event.position.x));
                    cx.notify();
                }
                if this.curve_drag.is_some() {
                    this.drag_curve(event.position);
                    cx.notify();
                }
                if let Some((by_width, start, base)) = this.resize_scrub {
                    let next = (base as f32 + (f32::from(event.position.x) - start) * 2.0).round().clamp(1.0, 20000.0) as f64;
                    this.set_size(by_width, next);
                    cx.notify();
                }
                let moved = match this.mode {
                    Mode::Gif => this.drag_gif(event.position, cx),
                    Mode::Collage => this.drag_collage(event.position),
                    Mode::Compare => this.drag_compare(event),
                    Mode::Read => this.drag_reader(event.position),
                    _ => false,
                };
                if moved {
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drags(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drags(cx)))
            .on_mouse_up(MouseButton::Right, cx.listener(|this, _, _, cx| this.end_drags(cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.combo_dismiss = None))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.handle_text_key(event, cx) {
                    cx.notify();
                    return;
                }
                let key = event.keystroke.key.as_str();
                let ctrl = event.keystroke.modifiers.control;
                if this.dialog_open() {
                    if key == "escape" {
                        if this.combo_open.take().is_some() {
                            this.combo_dismiss = None;
                        } else {
                            this.escape();
                        }
                        cx.notify();
                    }
                    return;
                }
                match (this.mode, key) {
                    (_, "f11") => window.toggle_fullscreen(),
                    (_, "escape") => this.escape(),
                    (_, "o") if ctrl && !this.tool_open() => this.pick_open(cx),
                    (Mode::Read, "c") if ctrl => {
                        if let Some(pixels) = &this.shown {
                            match platform::copy_image_to_clipboard(pixels) {
                                Ok(()) => this.status = this.t("Copiado"),
                                Err(err) => this.error = err,
                            }
                        }
                    }
                    (Mode::Read, _) if !ctrl => {
                        this.reader_key(key);
                    }
                    (Mode::Gif, "s") if ctrl => this.export_gif(cx),
                    (Mode::Gif, _) if !ctrl => {
                        this.gif_key(key);
                    }
                    (Mode::Collage, "s") if ctrl => this.export_collage(cx),
                    (Mode::View | Mode::Edit, _) => this.viewer_key(event, cx),
                    _ => return,
                }
                cx.notify();
            }))
            .child(self.title_bar(window, cx, &title))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(self.sidebar(cx))
                    .child(self.canvas(cx))
                    .when(self.mode == Mode::Edit, |el| el.child(self.edit_panel(cx))),
            )
            .children(self.festive_decor())
            .children(self.strip_tab(cx))
            .child(self.status_bar(cx, &zoom_label))
            .children(self.update_banner(cx))
            .when(self.show_info, |el| el.child(self.info_dialog(cx)))
            .when(self.show_context, |el| el.child(div().absolute().inset_0().child(self.context_menu(cx)).with_animation("menu-in", gpui::Animation::new(Duration::from_millis(140)), |menu, t| menu.opacity(t))))
            .when(self.show_settings, |el| el.child(div().absolute().inset_0().child(self.settings_dialog(cx)).with_animation("settings-in", gpui::Animation::new(Duration::from_millis(160)), |menu, t| menu.opacity(t))))
            .when(self.batch_kind.is_some(), |el| el.child(self.batch_dialog(cx)))
            .when(self.show_more, |el| el.child(div().absolute().inset_0().child(self.more_dialog(cx)).with_animation("more-in", gpui::Animation::new(Duration::from_millis(140)), |menu, t| menu.opacity(t))))
            .when(self.unsaved.is_some(), |el| el.child(self.unsaved_dialog(cx)))
            .when(self.show_overwrite, |el| el.child(self.overwrite_dialog(cx)))
            .when(self.show_delete, |el| el.child(self.delete_dialog(cx)))
            .when(self.leave_studio.is_some(), |el| el.child(self.leave_studio_dialog(cx)))
            .when(self.reader_error.is_some(), |el| el.child(self.reader_error_dialog(cx)))
            .when(self.file_drag, |el| el.child(self.drop_hint()))
            .child(self.notice_stack())
    }
}

impl Viewer {
    fn notice_stack(&self) -> gpui::Div {
        let theme = self.theme;
        let (x, y, w, _) = self.canvas_box();
        let pill = |text: String| div().max_w(px(480.0)).px_3().py(px(6.0)).text_sm().text_center().rounded(px(theme.radius)).child(text);
        let hint = |text: String| pill(text).bg(dialogs::tint(theme.surface_elevated, 0xe6)).border_1().border_color(rgb(theme.border));
        let viewer = matches!(self.mode, Mode::View | Mode::Edit);
        div()
            .absolute()
            .left(px(x))
            .top(px(y + 12.0))
            .w(px(w))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .when(!self.error.is_empty(), |el| el.child(pill(self.t(&self.error)).bg(rgb(0xd5484d)).text_color(rgb(0xffffff))))
            .when(!self.status.is_empty() && self.mode != Mode::Read && !self.loading, |el| el.child(hint(self.t(&self.status))))
            .when(self.cropping() && self.crop == (0.0, 0.0, 1.0, 1.0), |el| el.child(hint(self.t("Arrastra sobre la imagen para seleccionar el área a recortar"))))
            .when_some(self.image_rect().filter(|_| viewer && self.zoom_hud.is_some()), |el, r| el.child(hint(format!("{}%", (r.2 / r.4 as f32 * 100.0).round() as i32))))
            .when(viewer && self.index_hud.is_some() && self.folder.len() > 1, |el| el.child(hint(format!("{} / {}", self.index + 1, self.folder.len()))))
            .when_some(self.copied_hex.as_ref().filter(|_| viewer), |el, (hex, _)| el.child(hint(hex.clone())))
    }

    /// How many optional tools fit in the title bar; the rest go to the "more" menu.
    fn tools_shown(&self) -> usize {
        let left = 34.0 + if self.view_w >= 760.0 { 84.0 } else { 0.0 } + if self.path.is_some() { 120.0 } else { 0.0 };
        let spare = self.view_w - 138.0 - 8.0 - 112.0 - left - 104.0;
        (spare / 40.0).clamp(0.0, 4.0) as usize
    }

    fn mode_allowed(&self, mode: Mode) -> bool {
        let free = matches!(self.mode, Mode::View | Mode::Edit) || self.mode == mode;
        !self.tool_open()
            && match mode {
                Mode::Edit => free && self.document.as_ref().is_some_and(|d| !d.is_animated()),
                Mode::Compare => free && !self.folder.is_empty(),
                Mode::Gif | Mode::Collage => free || self.mode == Mode::Compare,
                _ => free,
            }
    }

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>, file_name: &str) -> impl IntoElement {
        let theme = self.theme;
        let wide = self.view_w >= 760.0;
        let tools = [
            ("book", "Leer un cómic o manga", Mode::Read),
            ("film", "GIF animado", Mode::Gif),
            ("collage", "Collage", Mode::Collage),
            ("multi", "Comparador (varias imágenes con zoom vinculado)", Mode::Compare),
        ];
        let shown = self.tools_shown();
        let tools: Vec<_> = tools.into_iter().take(shown).map(|(name, label, mode)| self.mode_btn(cx, name, label, mode)).collect();
        div()
            .flex_none()
            .h(px(36.0))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .bg(rgb(theme.surface))
            .border_b_1()
            .border_color(rgb(theme.border))
            .child(
                div()
                    .id("drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .px_2()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
                        if event.click_count >= 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(img(app_icon()).flex_none().w(px(16.0)).h(px(16.0)))
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .when(wide, |el| el.child(div().flex_none().text_sm().child("Foxy Viewer")))
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(if wide { theme.text_secondary } else { theme.text }))
                            .child(file_name.to_string()),
                    ),
            )
            .child(self.mode_btn(cx, "edit", "Editar", Mode::Edit))
            .children(tools)
            .child(self.icon_btn(cx, "more", "Más herramientas", self.show_more, true, |this, cx| {
                this.show_more = !this.show_more;
                cx.notify();
            }))
            .child(self.icon_btn(cx, "settings", "Configuración", self.show_settings, true, |this, cx| {
                this.show_settings = !this.show_settings;
                this.combo_open = None;
                cx.notify();
            }))
            .child(caption_btn("min", theme, WindowControlArea::Min))
            .child(caption_btn(if window.is_maximized() { "restore" } else { "max" }, theme, WindowControlArea::Max))
            .child(caption_btn("close", theme, WindowControlArea::Close))
    }

    fn mode_btn(&self, cx: &mut Context<Self>, name: &'static str, label: &str, mode: Mode) -> gpui::Stateful<gpui::Div> {
        self.icon_btn(cx, name, label, self.mode == mode, self.mode_allowed(mode), move |this, cx| this.toggle_mode(mode, cx))
    }

    fn icon_btn(
        &self,
        cx: &mut Context<Self>,
        name: &'static str,
        label: &str,
        active: bool,
        enabled: bool,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme;
        let color = if active { theme.accent_text } else { theme.text };
        div()
            .id(SharedString::from(format!("tool-{label}")))
            .flex_none()
            .w(px(32.0))
            .h(px(28.0))
            .mx_1()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radius / 2.0))
            .bg(rgb(if active { theme.accent } else { theme.surface }))
            .tooltip(ui::tip(theme, self.t(label)))
            .when(!enabled, |el| el.opacity(0.4))
            .when(enabled, |el| {
                el.when(!active, |el| el.hover(|s| s.bg(rgb(theme.surface_elevated))))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            })
            .child(icon(name, 20.0, color))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        if !self.strip_visible() {
            return div().w(px(0.0));
        }
        let thumb = self.strip_cell();
        let reserve = self.hero_height();
        let mut col = div()
            .id("strip")
            .track_scroll(&self.strip_scroll)
            .size_full()
            .overflow_y_scroll()
            .p(px(8.0))
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(6.0));
        for (i, image) in self.thumb_images.iter().enumerate() {
            let name = self.folder.get(i).map(|p| ui::file_name(p)).unwrap_or_default();
            col = col.child(
                div()
                    .id(("thumb", i))
                    .flex_none()
                    .size(px(thumb))
                    .p(px(3.0))
                    .rounded(px(theme.radius / 2.0))
                    .bg(rgb(if i == self.index { theme.accent } else { theme.surface_elevated }))
                    .cursor_pointer()
                    .tooltip(ui::tip(theme, name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(path) = this.folder.get(i).cloned().filter(|_| !this.tool_open()) {
                            this.request_open(path, cx);
                        }
                        cx.notify();
                    }))
                    .children(image.clone().map(|t| img(t).size_full().object_fit(gpui::ObjectFit::Cover))),
            );
        }
        div()
            .relative()
            .flex_none()
            .w(px(self.strip_width()))
            .h_full()
            .bg(rgb(theme.surface))
            .when(self.tool_open(), |el| el.opacity(0.45))
            .when(reserve > 0.0, |el| el.pb(px(reserve + 8.0)))
            .child(col)
            .child(div().absolute().top_0().right_0().w(px(1.0)).h_full().bg(rgb(theme.border)))
    }

    fn canvas(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        match self.mode {
            Mode::Compare => return self.compare_view(cx),
            Mode::Read => return self.reader_view(cx),
            Mode::Gif => return self.gif_view(cx),
            Mode::Collage => return self.collage_view(cx),
            _ => {}
        }
        let mut canvas = div()
            .id("canvas")
            .relative()
            .flex_1()
            .h_full()
            .when(self.alt_held && self.mode == Mode::View && self.hover_pixel.is_some(), |el| el.cursor(CursorStyle::Crosshair))
            .bg(rgb(theme.background))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let dy = ui::wheel(event);
                if dy == 0.0 {
                    return;
                }
                let factor = if this.pixel_mode && this.pixel_integer {
                    if !pixel_wheel_step(&mut this.zoom_wheel, dy) {
                        return;
                    }
                    if dy > 0.0 { 1.08 } else { 1.0 / 1.08 }
                } else {
                    ui::view_zoom_factor(dy)
                };
                this.zoom_at(factor, f32::from(event.position.x), f32::from(event.position.y));
                this.tick_smooth_zoom(cx);
                if !this.smooth_zoom {
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.show_context = false;
                if event.modifiers.alt && this.mode == Mode::View {
                    if let Some((_, _, rgba)) = this.hover_pixel {
                        let mut hex = format!("{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2]);
                        if rgba[3] < 255 {
                            hex += &format!("{:02X}", rgba[3]);
                        }
                        let _ = platform::copy_text(&hex);
                        this.copied_hex = Some((hex, Instant::now()));
                        this.status = this.t("Copiado");
                        cx.notify();
                        return;
                    }
                }
                let now = Instant::now();
                let near = this.ocr_click_pos.map(|p| {
                    (f32::from(p.x) - f32::from(event.position.x)).abs() + (f32::from(p.y) - f32::from(event.position.y)).abs() < 8.0
                }).unwrap_or(false);
                if near && this.ocr_click_at.map(|t| now.duration_since(t) < Duration::from_millis(450)).unwrap_or(false) {
                    this.ocr_clicks += 1;
                } else {
                    this.ocr_clicks = 1;
                }
                this.ocr_click_at = Some(now);
                this.ocr_click_pos = Some(event.position);
                let clicks = this.ocr_clicks.max(event.click_count);
                if clicks >= 2 && !this.cropping() {
                    if this.ocr_on {
                        if let Some(i) = this.ocr_word_index(event.position) {
                            let (first, last) = if clicks >= 3 {
                                this.ocr_paragraph_of(i)
                            } else {
                                this.ocr_line_of(i)
                            };
                            this.ocr_anchor = Some(first);
                            this.ocr_active = Some(last);
                            cx.notify();
                            return;
                        }
                    }
                    this.toggle_actual_size();
                    this.drag_from = None;
                    this.crop_drag = None;
                    cx.notify();
                    return;
                }
                if this.mode == Mode::Edit && this.edit_tab == 4 && this.hit_effect_handle(event.position) {
                    this.effect_handle = true;
                    this.drag_from = None;
                    this.crop_drag = None;
                    cx.notify();
                    return;
                }
                if this.mode == Mode::Edit && this.edit_tab == 4 {
                    if let Some(guide) = this.hit_stretch_guide(event.position) {
                        this.stretch_guide = Some(guide);
                        this.drag_from = None;
                        cx.notify();
                        return;
                    }
                }
                if this.ocr_on {
                    if let Some(i) = this.ocr_word_index(event.position) {
                        this.ocr_anchor = Some(i);
                        this.ocr_active = Some(i);
                        this.ocr_drag = true;
                        cx.notify();
                        return;
                    }
                    this.ocr_anchor = None;
                    this.ocr_active = None;
                    cx.notify();
                }
                if this.cropping() {
                    // Handles on the border reach a little past the picture.
                    let grab = this.image_rect().and_then(|(x, y, w, h, _, _)| {
                        let (mx, my) = ui::xy(event.position);
                        let (nx, ny) = ((mx - x) / w, (my - y) / h);
                        let (ix, iy) = this.view_to_image(nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0));
                        this.hit_crop_handle(ix, iy).map(|_| (nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0)))
                    });
                    if let Some((vx, vy)) = grab.or_else(|| this.norm_on_image(event.position)) {
                        let (nx, ny) = this.view_to_image(vx, vy);
                        if let Some(handle) = this.hit_crop_handle(nx, ny) {
                            this.crop_handle = Some(handle);
                            this.crop_drag = None;
                            this.drag_from = None;
                        } else if this.crop != (0.0, 0.0, 1.0, 1.0) && this.inside_crop(nx, ny) {
                            this.crop_drag = Some((nx - this.crop.0, ny - this.crop.1));
                            this.crop_handle = Some(8);
                            this.drag_from = None;
                        } else {
                            this.crop_drag = Some((nx, ny));
                            this.crop = (nx, ny, 0.02, 0.02);
                            this.crop_handle = None;
                            this.drag_from = None;
                        }
                        cx.notify();
                        return;
                    }
                }
                this.drag_from = Some(event.position);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.context_at = event.position;
                this.show_context = true;
                if this.ocr_on
                    && let Some(i) = this.ocr_word_index(event.position)
                    && !this.ocr_selection().is_some_and(|(a, b)| (a..=b).contains(&i))
                {
                    this.ocr_anchor = Some(i);
                    this.ocr_active = Some(i);
                }
                cx.notify();
            }))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over && this.hover_pixel.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let before = this.hover_pixel;
                this.sample_hover(event.position);
                if this.effect_handle {
                    this.drag_effect_handle(event.position);
                    cx.notify();
                    return;
                }
                if this.stretch_guide.is_some() {
                    this.drag_stretch_guide(event.position);
                    cx.notify();
                    return;
                }
                if this.ocr_drag {
                    if let Some(i) = this.ocr_word_index(event.position) {
                        this.ocr_active = Some(i);
                    }
                    cx.notify();
                    return;
                }
                if this.crop_handle.is_some() || this.crop_drag.is_some() {
                    if let Some((x, y, w, h, _, _)) = this.image_rect() {
                        let (mx, my) = ui::xy(event.position);
                        let (nx, ny) = this.view_to_image((mx - x) / w, (my - y) / h);
                        this.drag_crop(nx, ny);
                    }
                    cx.notify();
                    return;
                }
                if let Some(from) = this.drag_from {
                    let dx = f32::from(event.position.x - from.x);
                    let dy = f32::from(event.position.y - from.y);
                    if dx.abs() + dy.abs() < 2.0 {
                        cx.notify();
                        return;
                    }
                    if let Some((x, y, dw, dh, _, _)) = this.image_rect().filter(|_| !this.fit) {
                        let (cx0, cy0, cw, ch) = this.canvas_box();
                        this.pan = point(px(clamp_pan(x + dw * 0.5 - (cx0 + cw * 0.5) + dx, dw, cw)), px(clamp_pan(y + dh * 0.5 - (cy0 + ch * 0.5) + dy, dh, ch)));
                    }
                    this.drag_from = Some(event.position);
                    cx.notify();
                } else if this.hover_pixel != before {
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                this.end_crop_drag();
                this.drag_from = None;
                this.crop_drag = None;
                this.crop_handle = None;
                this.effect_handle = false;
                this.stretch_guide = None;
                this.ocr_drag = false;
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| {
                this.end_crop_drag();
                this.drag_from = None;
                this.crop_drag = None;
                this.crop_handle = None;
                this.effect_handle = false;
                this.stretch_guide = None;
                this.ocr_drag = false;
            }));

        let sharp = self.image_rect().and_then(|(_, _, dw, dh, iw, ih)| pixel_preview_dims(dw, dh, iw, ih));
        let stale = sharp.is_some_and(|size| self.pixel_preview_size != size);
        let preview = if self.zoom_glide.is_some() || stale { self.preview.as_ref() } else { self.pixel_preview.as_ref().or(self.preview.as_ref()) };
        if let Some(image) = preview {
            if let Some((x, y, dw, dh, iw, ih)) = self.image_rect() {
                let (ox, oy, _, _) = self.canvas_box();
                let mut frame = div()
                    .absolute()
                    .left(px(x - ox))
                    .top(px(y - oy))
                    .w(px(dw))
                    .h(px(dh));
                if self.pixel_mode && self.pixel_checker {
                    frame = frame.child(self.checkerboard());
                }
                frame = frame.child(img(image.clone()).w(px(dw)).h(px(dh)));
                if self.pixel_mode && self.pixel_grid && dw / iw.max(1) as f32 >= 8.0 {
                    frame = frame.child(self.pixel_grid_overlay(iw, ih));
                }
                if self.cropping() {
                    let crop = self.crop_in_view();
                    let cx0 = crop.0 * dw;
                    let cy0 = crop.1 * dh;
                    let cw = crop.2 * dw;
                    let ch = crop.3 * dh;
                    let shade = gpui::rgba(0x00000099);
                    frame = frame
                        .child(ui::at(0.0, 0.0, dw, cy0).bg(shade))
                        .child(ui::at(0.0, cy0 + ch, dw, dh - cy0 - ch).bg(shade))
                        .child(ui::at(0.0, cy0, cx0, ch).bg(shade))
                        .child(ui::at(cx0 + cw, cy0, dw - cx0 - cw, ch).bg(shade));
                    frame = frame.child(
                        div()
                            .absolute()
                            .left(px(cx0))
                            .top(px(cy0))
                            .w(px(cw))
                            .h(px(ch))
                            .border_2()
                            .border_color(rgb(0xffffff)),
                    );
                    let small = cw.min(ch);
                    let dot = (small / 2.5).clamp(10.0, 16.0);
                    for (hx, hy) in [(cx0, cy0), (cx0 + cw, cy0), (cx0 + cw, cy0 + ch), (cx0, cy0 + ch)] {
                        frame = frame.child(
                            div()
                                .absolute()
                                .left(px(hx - dot * 0.5))
                                .top(px(hy - dot * 0.5))
                                .w(px(dot))
                                .h(px(dot))
                                .rounded(px(dot * 0.5))
                                .bg(rgb(0xffffff))
                                .border_1()
                                .border_color(gpui::rgba(0x00000055)),
                        );
                    }
                    if cw >= 56.0 {
                        for hy in [cy0, cy0 + ch] {
                            frame = frame.child(div().absolute().left(px(cx0 + cw * 0.5 - 16.0)).top(px(hy - 5.0)).w(px(32.0)).h(px(10.0)).rounded(px(3.0)).bg(rgb(0xffffff)));
                        }
                    }
                    if ch >= 56.0 {
                        for hx in [cx0, cx0 + cw] {
                            frame = frame.child(div().absolute().left(px(hx - 5.0)).top(px(cy0 + ch * 0.5 - 16.0)).w(px(10.0)).h(px(32.0)).rounded(px(3.0)).bg(rgb(0xffffff)));
                        }
                    }
                }
                if self.tool_open() && self.straighten != 0.0 {
                    for i in 1..8 {
                        let t = i as f32 / 8.0;
                        frame = frame.child(ui::at(t * dw, 0.0, 1.0, dh).bg(gpui::rgba(0xffffff66))).child(ui::at(0.0, t * dh, dw, 1.0).bg(gpui::rgba(0xffffff66)));
                    }
                }
                if self.ocr_on && !self.ocr_words.is_empty() {
                    frame = frame.child(self.ocr_veil(dw, dh));
                }
                if self.mode == Mode::Edit && self.edit_tab == 4 && self.effect_id == "stretch" {
                    for (i, value) in self.effect_values.iter().take(4).enumerate() {
                        let g = self.stretch_guide_view(i, *value) ;
                        frame = frame.child(
                            div()
                                .absolute()
                                .when(i < 2, |el| el.left(px(g * dw - 1.0)).top(px(0.0)).w(px(2.0)).h(px(dh)))
                                .when(i >= 2, |el| el.top(px(g * dh - 1.0)).left(px(0.0)).h(px(2.0)).w(px(dw)))
                                .bg(rgb(theme.accent)),
                        );
                    }
                }
                if self.mode == Mode::Edit && self.edit_tab == 4 {
                    if let Some((hx, hy)) = self.effect_handle_pos(dw, dh) {
                        frame = frame.child(
                            div()
                                .absolute()
                                .left(px(hx - 7.0))
                                .top(px(hy - 7.0))
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(7.0))
                                .bg(rgb(theme.accent))
                                .border_2()
                                .border_color(rgb(0xffffff)),
                        );
                    }
                }
                canvas = canvas.child(frame);
            } else {
                canvas = canvas.child(img(image.clone()).max_w_full().max_h_full());
            }
        } else if !self.loading {
            canvas = canvas.child(
                div()
                    .id("empty")
                    .px(px(28.0))
                    .py_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .rounded(px(theme.radius * 1.5))
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick_open(cx);
                        cx.notify();
                    }))
                    .child(icon("open", 28.0, theme.text_secondary))
                    .child(div().child(self.t("Arrastra una imagen o usa Abrir")))
                    .child(self.note("Ctrl+O")),
            );
        }
        if self.loading && self.load_at.is_some_and(|at| at.elapsed() >= Duration::from_millis(250)) {
            canvas = canvas.child(self.loading_pill());
        }
        canvas.into_any_element()
    }

    fn loading_pill(&self) -> impl IntoElement {
        let theme = self.theme;
        let radius = if theme.radius == 0.0 { 0.0 } else { 14.0 };
        let label = if self.status.is_empty() { self.t("Abriendo imagen…") } else { self.t(&self.status) };
        let elapsed = self.load_at.map(|at| at.elapsed().as_secs_f32()).unwrap_or(0.0);
        let fill = (190.0 * 0.94 * (1.0 - (-elapsed / 1.6).exp())).max(8.0);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(230.0))
                    .px(px(20.0))
                    .py(px(13.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .child(div().text_sm().child(label))
                    .child(
                        div()
                            .w_full()
                            .h(px(8.0))
                            .rounded(px(if radius == 0.0 { 0.0 } else { 4.0 }))
                            .bg(rgb(theme.border))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(px(fill))
                                    .rounded(px(if radius == 0.0 { 0.0 } else { 4.0 }))
                                    .bg(rgb(theme.accent)),
                            ),
                    ),
            )
    }

    fn drag_slider(&mut self, x: f32) {
        let Some(drag) = self.slider_drag.clone() else { return };
        let (left, width) = self.slider_track.get();
        let t = ((x - left) / width.max(1.0)).clamp(0.0, 1.0) as f64;
        let value = drag.min + t * (drag.max - drag.min);
        if let Some(set) = drag.set {
            set(self, value);
        }
    }

    fn action_btn(&self, cx: &mut Context<Self>, label: &'static str, on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> impl IntoElement {
        let primary = matches!(label, "Guardar" | "Sobrescribir" | "Eliminar");
        self.button(cx, label, label, primary, on_click).px_3()
    }

    fn decor_key(&self) -> Option<&'static str> {
        if self.theme.skin == "win98" || !matches!(self.mode, Mode::View | Mode::Edit) {
            return None;
        }
        let fest = self.festival_shown();
        (fest != Festival::None).then(|| festival_key(fest))
    }

    fn hero_height(&self) -> f32 {
        let Some(key) = self.decor_key().filter(|_| self.festive_corner && self.strip_visible()) else { return 0.0 };
        let aspect = match key {
            "halloween" => 1.106,
            "muertos" => 0.653,
            "navidad" => 1.238,
            "reyes" => 0.677,
            "sanvalentin" => 0.88,
            "sanpatricio" => 1.55,
            "pascua" => 1.25,
            _ => 1.0,
        };
        ((self.strip_width() - 8.0) / aspect).min(128.0)
    }

    fn festive_decor(&self) -> Option<gpui::Div> {
        let key = self.decor_key()?;
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let dir = DIR.get_or_init(|| {
            std::env::current_exe()
                .ok()
                .and_then(|e| Some(e.parent()?.join("festive")))
                .filter(|d| d.is_dir())
                .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/festive"))
        });
        let (x, y, w, h) = self.canvas_box();
        let h = h + DOCK_RISE;
        let tile = 680.0 / 58.0 * 48.0;
        let garland = dir.join(format!("{key}-garland.svg"));
        let hero = self.hero_height();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(
                    ui::at(x, y, w, 48.0)
                        .overflow_hidden()
                        .opacity(0.95)
                        .children((0..(w / tile).ceil() as usize).map(|i| img(garland.clone()).absolute().top_0().left(px(i as f32 * tile)).w(px(tile)).h(px(48.0)))),
                )
                .when(key == "halloween", |el| el.child(img(dir.join("halloween-web.svg")).absolute().left(px(x + w - 96.0)).top(px(y)).size(px(96.0)).opacity(0.8)))
                .when(hero > 0.0, |el| el.child(img(dir.join(format!("{key}-hero.svg"))).absolute().left(px(4.0)).top(px(y + h - hero - 4.0)).w(px(x - 8.0)).h(px(hero)))),
        )
    }

    fn strip_tab(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.strip_offered() {
            return None;
        }
        let theme = self.theme;
        let open = self.strip_visible();
        let (x, y, _, h) = self.canvas_box();
        let h = h + DOCK_RISE;
        Some(
            div()
                .absolute()
                .top(px(y))
                .left(px(x))
                .when(open, |el| {
                    el.child(
                        ui::at(-4.0, 0.0, 8.0, h)
                            .id("strip-edge")
                            .cursor_col_resize()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.strip_drag = true;
                                cx.stop_propagation();
                            })),
                    )
                })
                .child(
                    ui::at(-1.0, h / 2.0 - 20.0, 20.0, 40.0)
                        .id("strip-tab")
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_r(px(theme.radius * 0.75))
                        .bg(rgb(theme.surface))
                        .border_1()
                        .border_l_0()
                        .border_color(rgb(theme.border))
                        .hover(|s| s.bg(rgb(theme.surface_elevated)))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.strip_open = !this.strip_open;
                            cx.notify();
                        }))
                        .child(icon(if open { "prev" } else { "next" }, 14.0, theme.text)),
                ),
        )
    }

    fn turn_view(&mut self, delta: i32) {
        let step = ((delta % 360) + 360) % 360;
        let mut left = step;
        while left > 0 {
            let (x, y, w, h) = self.crop;
            self.crop = (1.0 - y - h, x, h, w);
            left -= 90;
        }
        self.view_rotation = (self.view_rotation + step) % 360;
        self.refresh_preview();
    }

    fn view_to_image(&self, nx: f32, ny: f32) -> (f32, f32) {
        match self.view_rotation {
            90 => (ny, 1.0 - nx),
            180 => (1.0 - nx, 1.0 - ny),
            270 => (1.0 - ny, nx),
            _ => (nx, ny),
        }
    }

    fn crop_in_view(&self) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = self.crop;
        match self.view_rotation {
            90 => (1.0 - y - h, x, h, w),
            180 => (1.0 - x - w, 1.0 - y - h, w, h),
            270 => (y, 1.0 - x - w, h, w),
            _ => self.crop,
        }
    }

    fn inside_crop(&self, nx: f32, ny: f32) -> bool {
        nx >= self.crop.0 && ny >= self.crop.1 && nx <= self.crop.0 + self.crop.2 && ny <= self.crop.1 + self.crop.3
    }

    fn hit_crop_handle(&self, nx: f32, ny: f32) -> Option<u8> {
        let pts = [
            (self.crop.0, self.crop.1),
            (self.crop.0 + self.crop.2 * 0.5, self.crop.1),
            (self.crop.0 + self.crop.2, self.crop.1),
            (self.crop.0 + self.crop.2, self.crop.1 + self.crop.3 * 0.5),
            (self.crop.0 + self.crop.2, self.crop.1 + self.crop.3),
            (self.crop.0 + self.crop.2 * 0.5, self.crop.1 + self.crop.3),
            (self.crop.0, self.crop.1 + self.crop.3),
            (self.crop.0, self.crop.1 + self.crop.3 * 0.5),
        ];
        pts.iter().position(|(x, y)| (nx - x).abs() < 0.03 && (ny - y).abs() < 0.03).map(|i| i as u8)
    }

    fn ocr_box(&self, word: &platform::OcrWord, dw: f32, dh: f32) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = (word.x, word.y, word.w, word.h);
        match self.view_rotation {
            90 => ((1.0 - y - h) * dw, x * dh, h * dw, w * dh),
            180 => ((1.0 - x - w) * dw, (1.0 - y - h) * dh, w * dw, h * dh),
            270 => (y * dw, (1.0 - x - w) * dh, h * dw, w * dh),
            _ => (x * dw, y * dh, w * dw, h * dh),
        }
    }

    /// Darkens the picture around the lines of text and tints the selection.
    fn ocr_veil(&self, dw: f32, dh: f32) -> impl IntoElement {
        type Rect = (f32, f32, f32, f32);
        let union = |a: usize, b: usize| -> Rect {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0.0f32, 0.0f32);
            for word in &self.ocr_words[a..=b] {
                let (x, y, w, h) = self.ocr_box(word, dw, dh);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h));
            }
            let pad = (x1 - x0).min(y1 - y0) * 0.2;
            ((x0 - pad).max(0.0), (y0 - pad).max(0.0), (x1 + pad).min(dw), (y1 + pad).min(dh))
        };
        let selected = self.ocr_selection();
        let (mut holes, mut marks): (Vec<Rect>, Vec<Rect>) = (Vec::new(), Vec::new());
        let mut a = 0;
        while a < self.ocr_words.len() {
            let b = self.ocr_line_of(a).1;
            holes.push(union(a, b));
            if let Some((s, e)) = selected
                && s <= b
                && e >= a
            {
                marks.push(union(s.max(a), e.min(b)));
            }
            a = b + 1;
        }
        let mut cuts: Vec<f32> = holes.iter().flat_map(|r| [r.1, r.3]).chain([0.0, dh]).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup();
        holes.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut veil: Vec<Rect> = Vec::new();
        for band in cuts.windows(2) {
            let (top, bottom) = (band[0], band[1]);
            let mut x = 0.0f32;
            for r in holes.iter().filter(|r| r.1 <= top && r.3 >= bottom) {
                if r.0 > x {
                    veil.push((x, top, r.0, bottom));
                }
                x = x.max(r.2);
            }
            if x < dw {
                veil.push((x, top, dw, bottom));
            }
        }
        let accent = dialogs::tint(self.theme.accent, 0x6b);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (ox, oy) = ui::xy(bounds.origin);
                let quad = |r: &Rect, c| gpui::fill(Bounds::new(point(px(ox + r.0), px(oy + r.1)), size(px(r.2 - r.0), px(r.3 - r.1))), c);
                for r in &veil {
                    window.paint_quad(quad(r, gpui::rgba(0x00000080)));
                }
                for r in &marks {
                    window.paint_quad(quad(r, accent));
                }
            },
        )
        .absolute().inset_0()
        .size_full()
    }

    fn ocr_word_index(&self, pos: Point<GpuiPixels>) -> Option<usize> {
        let (nx, ny) = self.norm_on_image(pos)?;
        let (_, _, dw, dh, _, _) = self.image_rect()?;
        let px = nx * dw;
        let py = ny * dh;
        self.ocr_words.iter().position(|w| {
            let (x, y, bw, bh) = self.ocr_box(w, dw, dh);
            px >= x - 4.0 && py >= y - 4.0 && px <= x + bw + 4.0 && py <= y + bh + 4.0
        })
    }

    fn ocr_selection(&self) -> Option<(usize, usize)> {
        let a = self.ocr_anchor?;
        let b = self.ocr_active.unwrap_or(a);
        Some((a.min(b), a.max(b)))
    }

    fn ocr_selected_text(&self) -> Option<String> {
        let (from, to) = self.ocr_selection()?;
        let mut out = String::new();
        for i in from..=to {
            let word = self.ocr_words.get(i)?;
            if i > from {
                let prev = &self.ocr_words[i - 1];
                out.push(if (word.y - prev.y).abs() > prev.h.max(word.h) * 0.6 { '\n' } else { ' ' });
            }
            out.push_str(&word.text);
        }
        Some(out)
    }

    fn festival_shown(&self) -> Festival {
        if !self.festive_on {
            return Festival::None;
        }
        let fest = if self.festive_preview.is_empty() {
            festival_today()
        } else {
            festival_from_key(&self.festive_preview)
        };
        if fest != Festival::None && self.festive_off.split(',').any(|k| k == festival_key(fest)) {
            Festival::None
        } else {
            fest
        }
    }

    fn ocr_paragraph_of(&self, index: usize) -> (usize, usize) {
        let (mut first, mut last) = self.ocr_line_of(index);
        while first > 0 {
            let prev = first - 1;
            let gap = (self.ocr_words[first].y - self.ocr_words[prev].y).abs();
            let line_h = self.ocr_words[first].h.max(self.ocr_words[prev].h);
            if gap > line_h * 1.45 {
                break;
            }
            first = self.ocr_line_of(prev).0;
        }
        while last + 1 < self.ocr_words.len() {
            let next = last + 1;
            let gap = (self.ocr_words[next].y - self.ocr_words[last].y).abs();
            let line_h = self.ocr_words[next].h.max(self.ocr_words[last].h);
            if gap > line_h * 1.45 {
                break;
            }
            last = self.ocr_line_of(next).1;
        }
        (first, last)
    }

    fn ocr_line_of(&self, index: usize) -> (usize, usize) {
        let Some(word) = self.ocr_words.get(index) else { return (index, index) };
        let mut first = index;
        let mut last = index;
        while first > 0 && (self.ocr_words[first - 1].y - word.y).abs() <= word.h.max(self.ocr_words[first - 1].h) * 0.6 {
            first -= 1;
        }
        while last + 1 < self.ocr_words.len() && (self.ocr_words[last + 1].y - word.y).abs() <= word.h.max(self.ocr_words[last + 1].h) * 0.6 {
            last += 1;
        }
        (first, last)
    }

    fn effect_axes(&self) -> Option<(usize, usize, bool)> {
        let spec = all_effects().into_iter().find(|e| e.id == self.effect_id)?;
        let x = spec.params.iter().position(|p| p.label == "Centro X" || p.label == "Posición X" || p.label == "Origen X")?;
        let y = spec.params.iter().position(|p| p.label == "Centro Y" || p.label == "Posición Y" || p.label == "Origen Y")?;
        let centered = spec.params[x].min < 0.0;
        Some((x, y, centered))
    }

    fn effect_handle_pos(&self, dw: f32, dh: f32) -> Option<(f32, f32)> {
        let (ix, iy, centered) = self.effect_axes()?;
        let vx = self.effect_values.get(ix).copied().unwrap_or(50.0);
        let vy = self.effect_values.get(iy).copied().unwrap_or(50.0);
        let fx = if centered { 0.5 + vx as f32 / 200.0 } else { vx as f32 / 100.0 };
        let fy = if centered { 0.5 + vy as f32 / 200.0 } else { vy as f32 / 100.0 };
        Some((fx.clamp(0.0, 1.0) * dw, fy.clamp(0.0, 1.0) * dh))
    }

    fn hit_effect_handle(&self, pos: Point<GpuiPixels>) -> bool {
        let Some((_, _, dw, dh, _, _)) = self.image_rect() else { return false };
        let Some((hx, hy)) = self.effect_handle_pos(dw, dh) else { return false };
        let Some((nx, ny)) = self.norm_on_image(pos) else { return false };
        let dx = nx * dw - hx;
        let dy = ny * dh - hy;
        dx * dx + dy * dy <= 144.0
    }

    fn drag_effect_handle(&mut self, pos: Point<GpuiPixels>) {
        let Some((nx, ny)) = self.norm_on_image(pos) else { return };
        let Some((ix, iy, centered)) = self.effect_axes() else { return };
        if self.effect_values.len() <= iy.max(ix) {
            self.effect_values.resize(iy.max(ix) + 1, 0.0);
        }
        if centered {
            self.effect_values[ix] = ((nx - 0.5) * 200.0) as f64;
            self.effect_values[iy] = ((ny - 0.5) * 200.0) as f64;
        } else {
            self.effect_values[ix] = (nx * 100.0) as f64;
            self.effect_values[iy] = (ny * 100.0) as f64;
        }
        self.preview_effect();
    }

    fn stretch_guide_view(&self, i: usize, value: f64) -> f32 {
        let v = |n: usize, d: f64| self.effect_values.get(n).copied().unwrap_or(d);
        let (w, h) = self.real_size();
        let frac = if i < 2 {
            foxy_core::stretch::guide_fraction(w.max(1), v(0, 35.0) / 100.0, v(1, 65.0) / 100.0, v(4, 150.0) / 100.0, v(6, 0.0) / 100.0, v(7, 0.0) >= 0.5, value / 100.0)
        } else {
            foxy_core::stretch::guide_fraction(h.max(1), v(2, 35.0) / 100.0, v(3, 65.0) / 100.0, v(5, 100.0) / 100.0, v(6, 0.0) / 100.0, v(7, 0.0) >= 0.5, value / 100.0)
        };
        frac.clamp(0.0, 1.0) as f32
    }

    fn stretch_guide_source(&self, i: usize, view: f32) -> f32 {
        let mut lo = 0.0f32;
        let mut hi = 1.0f32;
        for _ in 0..12 {
            let mid = (lo + hi) * 0.5;
            if self.stretch_guide_view(i, mid as f64 * 100.0) < view { lo = mid; } else { hi = mid; }
        }
        (lo + hi) * 0.5
    }

    fn hit_stretch_guide(&self, pos: Point<GpuiPixels>) -> Option<usize> {
        if self.effect_id != "stretch" {
            return None;
        }
        let (nx, ny) = self.norm_on_image(pos)?;
        let mut best = None;
        let mut best_d = 0.02;
        for (i, value) in self.effect_values.iter().take(4).enumerate() {
            let g = self.stretch_guide_view(i, *value);
            let d = if i < 2 { (nx - g).abs() } else { (ny - g).abs() };
            if d < best_d {
                best_d = d;
                best = Some(i);
            }
        }
        best
    }

    fn drag_stretch_guide(&mut self, pos: Point<GpuiPixels>) {
        let Some(i) = self.stretch_guide else { return };
        let Some((nx, ny)) = self.norm_on_image(pos) else { return };
        if self.effect_values.len() < 8 {
            if let Some(spec) = all_effects().into_iter().find(|e| e.id == "stretch") {
                self.effect_values = default_values(&spec);
            }
        }
        if i < self.effect_values.len() {
            let view = if i < 2 { nx } else { ny };
            self.effect_values[i] = (self.stretch_guide_source(i, view) * 100.0) as f64;
        }
        self.preview_effect();
    }

    fn drag_crop(&mut self, nx: f32, ny: f32) {
        let nx = nx.clamp(0.0, 1.0);
        let ny = ny.clamp(0.0, 1.0);
        if self.crop_handle == Some(8) {
            if let Some((ox, oy)) = self.crop_drag {
                self.crop.0 = (nx - ox).clamp(0.0, 1.0 - self.crop.2);
                self.crop.1 = (ny - oy).clamp(0.0, 1.0 - self.crop.3);
            }
            return;
        }
        if let Some(handle) = self.crop_handle {
            let mut x0 = self.crop.0;
            let mut y0 = self.crop.1;
            let mut x1 = self.crop.0 + self.crop.2;
            let mut y1 = self.crop.1 + self.crop.3;
            match handle {
                0 => { x0 = nx; y0 = ny; }
                1 => y0 = ny,
                2 => { x1 = nx; y0 = ny; }
                3 => x1 = nx,
                4 => { x1 = nx; y1 = ny; }
                5 => y1 = ny,
                6 => { x0 = nx; y1 = ny; }
                7 => x0 = nx,
                _ => {}
            }
            if x1 < x0 { std::mem::swap(&mut x0, &mut x1); }
            if y1 < y0 { std::mem::swap(&mut y0, &mut y1); }
            self.crop = (x0, y0, (x1 - x0).max(0.02), (y1 - y0).max(0.02));
            self.lock_crop_aspect();
            return;
        }
        if let Some((sx, sy)) = self.crop_drag {
            let x = sx.min(nx);
            let y = sy.min(ny);
            self.crop = (x, y, (sx - nx).abs().max(0.02), (sy - ny).abs().max(0.02));
            self.lock_crop_aspect();
        }
    }

    fn strip_offered(&self) -> bool {
        self.strip_mode != "off" && self.folder.len() > 1 && matches!(self.mode, Mode::View | Mode::Edit)
    }

    fn strip_visible(&self) -> bool {
        let wanted = match self.strip_mode.as_str() {
            "closed" => false,
            "auto" => !self.strip_auto,
            _ => true,
        };
        self.strip_offered() && wanted == self.strip_open
    }

    fn strip_cell(&self) -> f32 {
        let cols = self.strip_columns.max(1) as f32;
        let most = ((self.view_w * 0.5 - 16.0 - (cols - 1.0) * 6.0) / cols).floor().max(48.0);
        (self.strip_thumb as f32).min(most)
    }

    fn strip_width(&self) -> f32 {
        let cols = self.strip_columns.max(1) as f32;
        16.0 + cols * self.strip_cell() + (cols - 1.0) * 6.0
    }

    fn canvas_box(&self) -> (f32, f32, f32, f32) {
        let x = if self.strip_visible() { self.strip_width() } else { 0.0 };
        let edit = if self.mode == Mode::Edit { editor::PANEL_W } else { 0.0 };
        let rise = if matches!(self.mode, Mode::Gif | Mode::Collage) { 0.0 } else { DOCK_RISE };
        (x, 36.0, (self.view_w - x - edit).max(1.0), (self.view_h - 36.0 - 30.0 - rise).max(1.0))
    }

    fn prepare_pixel_preview(&mut self, cx: &mut Context<Self>) {
        if !self.pixel_mode {
            self.retired.extend(self.pixel_preview.take());
            self.pixel_preview_size = (0, 0);
            self.pixel_job = (0, 0);
            return;
        }
        if self.zoom_glide.is_some() {
            return;
        }
        let Some((_, _, dw, dh, iw, ih)) = self.image_rect() else { return };
        let Some((w, h)) = pixel_preview_dims(dw, dh, iw, ih) else {
            self.retired.extend(self.pixel_preview.take());
            self.pixel_preview_size = (0, 0);
            self.pixel_job = (0, 0);
            return;
        };
        if self.pixel_preview.is_some() && self.pixel_preview_size == (w, h) {
            return;
        }
        if self.pixel_job == (w, h) {
            return;
        }
        let Some(src) = self.pixel_src.clone() else { return };
        self.pixel_job = (w, h);
        let serial = self.doc_serial;
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move {
                    let scaled = foxy_core::resample::resize(&src, w, h, true);
                    rgba_to_render(&scaled)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.doc_serial != serial || this.pixel_job != (w, h) {
                    return;
                }
                this.retired.extend(this.pixel_preview.replace(image));
                this.pixel_preview_size = (w, h);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn checkerboard(&self) -> impl IntoElement {
        let theme = self.theme;
        let (vx, vy) = (self.view_w, self.view_h);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (ox, oy) = ui::xy(bounds.origin);
                let (dw, dh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                window.paint_quad(gpui::fill(bounds, rgb(theme.background)));
                let cell = 12.0;
                let span = |o: f32, len: f32, view: f32| ((-o / cell).floor().max(0.0) as i32)..(((view - o).min(len) / cell).ceil().max(0.0) as i32);
                for row in span(oy, dh, vy) {
                    for col in span(ox, dw, vx).filter(|c| (c + row) % 2 == 1) {
                        let (x, y) = (col as f32 * cell, row as f32 * cell);
                        let b = Bounds::new(point(px(ox + x), px(oy + y)), size(px((dw - x).min(cell)), px((dh - y).min(cell))));
                        window.paint_quad(gpui::fill(b, rgb(theme.surface)));
                    }
                }
            },
        )
        .absolute().inset_0()
        .size_full()
    }

    fn pixel_grid_overlay(&self, iw: u32, ih: u32) -> impl IntoElement {
        let (vx, vy) = (self.view_w, self.view_h);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (ox, oy) = ui::xy(bounds.origin);
                let (dw, dh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let (sx, sy) = (dw / iw.max(1) as f32, dh / ih.max(1) as f32);
                let span = |o: f32, s: f32, n: u32, view: f32| ((-o / s).max(0.0) as u32)..=(((view - o) / s).max(0.0) as u32).min(n);
                let line = gpui::rgba(0x80808080);
                for x in span(ox, sx, iw, vx) {
                    window.paint_quad(gpui::fill(Bounds::new(point(px(ox + x as f32 * sx), px(oy)), size(px(1.0), px(dh))), line));
                }
                for y in span(oy, sy, ih, vy) {
                    window.paint_quad(gpui::fill(Bounds::new(point(px(ox), px(oy + y as f32 * sy)), size(px(dw), px(1.0))), line));
                }
            },
        )
        .absolute().inset_0()
        .size_full()
    }

    fn image_rect(&self) -> Option<(f32, f32, f32, f32, u32, u32)> {
        let shown = self.shown.as_ref()?;
        let (cx, cy, cw, ch) = self.canvas_box();
        let (iw, ih) = if self.shown_scale == 1.0 { (shown.width.max(1), shown.height.max(1)) } else { self.real_size() };
        let (iw, ih) = (iw.max(1), ih.max(1));
        let mut scale = if self.fit {
            let ratio = (cw / iw as f32).min(ch / ih as f32);
            ratio
        } else {
            self.zoom
        };
        if self.fit && self.pixel_mode && self.pixel_integer && scale >= 1.0 {
            scale = scale.floor().max(1.0);
        }
        let dw = iw as f32 * scale;
        let dh = ih as f32 * scale;
        let (px_, py_) = if self.fit { (0.0, 0.0) } else { ui::xy(self.pan) };
        let (px_, py_) = (clamp_pan(px_, dw, cw), clamp_pan(py_, dh, ch));
        let x = cx + (cw - dw) * 0.5 + px_;
        let y = cy + (ch - dh) * 0.5 + py_;
        Some((x, y, dw, dh, iw, ih))
    }

    fn norm_on_image(&self, pos: Point<GpuiPixels>) -> Option<(f32, f32)> {
        let (x, y, dw, dh, _, _) = self.image_rect()?;
        let mx = f32::from(pos.x);
        let my = f32::from(pos.y);
        if mx < x || my < y || mx > x + dw || my > y + dh {
            return None;
        }
        Some((((mx - x) / dw).clamp(0.0, 1.0), ((my - y) / dh).clamp(0.0, 1.0)))
    }

    fn sample_hover(&mut self, pos: Point<GpuiPixels>) {
        let Some((nx, ny)) = self.norm_on_image(pos) else {
            self.hover_pixel = None;
            return;
        };
        let Some(shown) = &self.shown else {
            self.hover_pixel = None;
            return;
        };
        let px = ((nx * shown.width as f32) as u32).min(shown.width.saturating_sub(1));
        let py = ((ny * shown.height as f32) as u32).min(shown.height.saturating_sub(1));
        let (rw, rh) = self.real_size();
        self.hover_pixel = Some((((nx * rw as f32) as u32).min(rw.saturating_sub(1)), ((ny * rh as f32) as u32).min(rh.saturating_sub(1)), shown.pixel(px, py)));
    }

    fn fit_view(&mut self) {
        self.fit = true;
        self.pan = Point::default();
        self.zoom_glide = None;
        self.zoom_hud = Some(Instant::now());
    }

    fn toggle_actual_size(&mut self) {
        if !self.fit && (self.zoom - 1.0).abs() < 0.001 {
            self.fit_view();
            return;
        }
        self.fit = false;
        self.zoom = 1.0;
        self.pan = Point::default();
        self.zoom_glide = None;
        self.zoom_hud = Some(Instant::now());
    }

    fn zoom_center(&mut self, factor: f32, cx: &mut Context<Self>) {
        let (x, y, w, h) = self.canvas_box();
        self.zoom_at(factor, x + w / 2.0, y + h / 2.0);
        self.tick_smooth_zoom(cx);
    }

    fn zoom_at(&mut self, factor: f32, mx: f32, my: f32) {
        let Some((ix, iy, dw, dh, iw, _)) = self.image_rect() else {
            return;
        };
        let (cx, cy, cw, ch) = self.canvas_box();
        if self.fit {
            self.zoom = dw / iw as f32;
            self.fit = false;
            self.pan = Point::default();
        }
        let maxz = if self.pixel_mode { 64.0 } else { 16.0 };
        let old = self.zoom.max(0.01);
        let from = self.zoom_glide.map_or(old, |g| g.0);
        let wanted = if self.pixel_mode && self.pixel_integer {
            step_pixel_zoom(from, factor > 1.0).clamp(0.05, maxz)
        } else {
            (from * factor).clamp(0.05, maxz)
        };
        if self.smooth_zoom {
            self.zoom_glide = Some((wanted, mx, my));
            self.zoom_hud = Some(Instant::now());
            return;
        }
        self.zoom = wanted;
        self.zoom_hud = Some(Instant::now());
        let scale = self.zoom / old;
        let frac_x = if dw > 0.0 { (mx - ix) / dw } else { 0.5 };
        let frac_y = if dh > 0.0 { (my - iy) / dh } else { 0.5 };
        let new_dw = dw * scale;
        let new_dh = dh * scale;
        let new_x = mx - frac_x * new_dw;
        let new_y = my - frac_y * new_dh;
        self.pan.x = px(new_x + new_dw * 0.5 - (cx + cw * 0.5));
        self.pan.y = px(new_y + new_dh * 0.5 - (cy + ch * 0.5));
    }

    fn tick_smooth_zoom(&mut self, cx: &mut Context<Self>) {
        if self.zoom_ticking {
            return;
        }
        let Some((target, mx, my)) = self.zoom_glide else { return };
        let old = self.zoom.max(0.01);
        let rect = self.image_rect();
        let now = Instant::now();
        let dt = self.zoom_tick_at.map(|at| now.duration_since(at).as_secs_f32()).unwrap_or(1.0 / 60.0).clamp(0.001, 0.05);
        self.zoom_tick_at = Some(now);
        let next = smooth_zoom_step(old, target, dt);
        if (next - target).abs() / target.max(0.01) < 0.003 {
            self.zoom = target;
            self.zoom_glide = None;
            self.zoom_tick_at = None;
        } else {
            self.zoom = next;
        }
        if let Some((ix, iy, dw, dh, _, _)) = rect {
            let (cx0, cy0, cw, ch) = self.canvas_box();
            let scale = self.zoom / old;
            let frac_x = if dw > 0.0 { (mx - ix) / dw } else { 0.5 };
            let frac_y = if dh > 0.0 { (my - iy) / dh } else { 0.5 };
            let new_dw = dw * scale;
            let new_dh = dh * scale;
            let new_x = mx - frac_x * new_dw;
            let new_y = my - frac_y * new_dh;
            self.pan.x = px(new_x + new_dw * 0.5 - (cx0 + cw * 0.5));
            self.pan.y = px(new_y + new_dh * 0.5 - (cy0 + ch * 0.5));
        }
        cx.notify();
        if self.zoom_glide.is_some() {
            self.zoom_ticking = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                this.update(cx, |this, cx| {
                    this.zoom_ticking = false;
                    this.tick_smooth_zoom(cx);
                })
                .ok();
            })
            .detach();
        }
    }

    fn status_bar(&self, cx: &mut Context<Self>, zoom_label: &str) -> impl IntoElement {
        let theme = self.theme;
        let dock_w = self.dock_width() + if theme.radius == 0.0 { 18.0 } else { 34.0 };
        let dock_left = ((self.view_w - dock_w) * 0.5).max(0.0);
        let mut left = div().flex().items_center().gap_2().text_xs().max_w(px((dock_left - 24.0).max(0.0))).overflow_hidden();
        if self.mode == Mode::Read {
            left = left.text_color(rgb(theme.text_secondary)).child(div().truncate().child(self.status.clone()));
        } else if let Some((x, y, [r, g, b, a])) = self.hover_pixel {
            let alpha = if a < 255 { format!("  A {a}") } else { String::new() };
            left = left
                .child(div().flex_none().size(px(14.0)).rounded(px(3.0)).border_1().border_color(rgb(theme.border)).bg(gpui::rgba(u32::from_be_bytes([r, g, b, a]))))
                .child(div().truncate().child(format!("X {x}  Y {y}   #{r:02X}{g:02X}{b:02X}{}   R {r}  G {g}  B {b}{alpha}", if a < 255 { format!("{a:02X}") } else { String::new() })));
        }
        let mut dock = div()
            .flex()
            .items_center()
            .gap_1()
            .px(px(if theme.radius == 0.0 { 9.0 } else { 17.0 }))
            .h(px(52.0));
        if self.mode == Mode::Read {
            dock = dock.children(self.reader_dock(cx));
        } else if self.mode == Mode::Compare {
            dock = dock.children(self.compare_dock(cx));
        } else if self.mode == Mode::Edit {
            dock = dock
                .child(self.dock_hold(cx, "compare", "Comparar"))
                .child(self.dock_icon(cx, "undo", "Deshacer", |this, cx| { this.step_history(false); cx.notify(); }))
                .child(self.dock_icon(cx, "redo", "Rehacer", |this, cx| { this.step_history(true); cx.notify(); }));
            if !self.tool_open() {
            dock = dock
                .child(self.dock_icon(cx, "reset", "Restablecer", |this, cx| {
                    this.stack.clear();
                    this.sync_live();
                    this.refresh_preview();
                    cx.notify();
                }))
                .child(self.dock_icon(cx, "save", "Guardar", |this, cx| { this.save_current(cx); cx.notify(); }))
                .child(self.dock_icon(cx, "save-as", "Guardar como…", |this, cx| { this.save_as(cx); cx.notify(); }))
                .child(self.dock_icon(cx, "close", "Cerrar edición", |this, cx| {
                    this.leave_mode();
                    cx.notify();
                }));
            }
        } else if self.mode == Mode::View {
            dock = dock
                .child(self.dock_icon(cx, "open", "Abrir", |this, cx| { this.pick_open(cx); cx.notify(); }))
                .child(self.dock_icon(cx, "prev", "Anterior", |this, cx| { this.go(-1, cx); cx.notify(); }))
                .child(self.dock_icon(cx, "next", "Siguiente", |this, cx| { this.go(1, cx); cx.notify(); }))
                .child(self.dock_icon(cx, "zoom-out", "Alejar", |this, cx| this.zoom_center(1.0 / 1.08, cx)))
                .child(self.dock_icon(cx, "fit", "Ajustar", |this, _| this.fit_view()))
                .child(self.dock_icon(cx, "zoom-in", "Acercar", |this, cx| this.zoom_center(1.08, cx)))
                .child(self.dock_icon(cx, "rotate-left", "Girar izq.", |this, cx| { this.turn_view(270); cx.notify(); }))
                .child(self.dock_icon(cx, "rotate-right", "Girar der.", |this, cx| { this.turn_view(90); cx.notify(); }))
                .child(self.dock_icon(cx, "text", "Reconocer texto", |this, cx| this.toggle_ocr(cx)));
        }
        let mut right = if self.mode == Mode::Read {
            self.reader_position()
        } else {
            zoom_label.to_string()
        };
        if self.dock_width() > 0.0 && right.chars().count() as f32 * 6.5 > dock_left - 60.0 {
            right.clear();
        }
        div()
            .relative()
            .flex_none()
            .h(px(30.0))
            .w_full()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(30.0))
                    .bg(rgb(theme.surface))
                    .border_t_1()
                    .border_color(rgb(theme.border)),
            )
            .child(self.dock_fillet())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .child(left)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(theme.text_secondary)).child(right))
                            .child(if self.mode == Mode::Read {
                                self.dock_icon(cx, "sharpen", "Nitidez de la vista", |this, _| this.toggle_reader_sharpen())
                            } else {
                                self.dock_icon(cx, "info", "Información", |this, _| this.show_info = !this.show_info)
                            }
                            .w(px(30.0))
                            .h(px(26.0))),
                    ),
            )
            .child(
                dock
                    .occlude()
                    .absolute()
                    .left(px(dock_left))
                    .bottom_0()
                    .w(px(dock_w.max(1.0))),
            )
    }

    fn dock_fillet(&self) -> impl IntoElement {
        let theme = self.theme;
        let inner = self.dock_width();
        if inner == 0.0 {
            return div().w(px(0.0)).into_any_element();
        }
        let fillet = if theme.radius == 0.0 { 0.0 } else { 8.0 };
        let left = ((self.view_w - inner - 18.0 - 2.0 * fillet) * 0.5).max(0.0);
        let corner = if theme.radius == 0.0 { 0.0 } else { 10.0 };
        let width = inner + 18.0 + 2.0 * fillet;
        let surface = theme.surface;
        let border = theme.border;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let ox = f32::from(bounds.origin.x);
                let oy = f32::from(bounds.origin.y);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let rise = 22.0;
                let mut path = PathBuilder::fill();
                let p = |x: f32, y: f32| point(px(ox + x), px(oy + y));
                path.move_to(p(0.0, rise));
                if fillet > 0.0 {
                    path.arc_to(point(px(fillet), px(fillet)), px(0.0), false, false, p(fillet, rise - fillet));
                } else {
                    path.line_to(p(fillet, rise));
                }
                path.line_to(p(fillet, corner));
                if corner > 0.0 {
                    path.arc_to(point(px(corner), px(corner)), px(0.0), false, true, p(fillet + corner, 0.0));
                }
                path.line_to(p(w - fillet - corner, 0.0));
                if corner > 0.0 {
                    path.arc_to(point(px(corner), px(corner)), px(0.0), false, true, p(w - fillet, corner));
                }
                path.line_to(p(w - fillet, rise - fillet));
                if fillet > 0.0 {
                    path.arc_to(point(px(fillet), px(fillet)), px(0.0), false, false, p(w, rise));
                }
                path.line_to(p(w, h));
                path.line_to(p(0.0, h));
                path.close();
                if let Ok(built) = path.build() {
                    window.paint_path(built, rgb(surface));
                }
                let mut stroke = PathBuilder::stroke(px(1.0));
                stroke.move_to(p(0.0, rise));
                if fillet > 0.0 {
                    stroke.arc_to(point(px(fillet), px(fillet)), px(0.0), false, false, p(fillet, rise - fillet));
                }
                stroke.line_to(p(fillet, corner));
                if corner > 0.0 {
                    stroke.arc_to(point(px(corner), px(corner)), px(0.0), false, true, p(fillet + corner, 0.0));
                }
                stroke.line_to(p(w - fillet - corner, 0.0));
                if corner > 0.0 {
                    stroke.arc_to(point(px(corner), px(corner)), px(0.0), false, true, p(w - fillet, corner));
                }
                stroke.line_to(p(w - fillet, rise - fillet));
                if fillet > 0.0 {
                    stroke.arc_to(point(px(fillet), px(fillet)), px(0.0), false, false, p(w, rise));
                }
                if let Ok(built) = stroke.build() {
                    window.paint_path(built, rgb(border));
                }
            },
        )
        .absolute()
        .left(px(left))
        .bottom(px(0.0))
        .w(px(width))
        .h(px(52.0))
        .into_any_element()
    }

    fn dock_icon(
        &self,
        cx: &mut Context<Self>,
        name: &'static str,
        label: &str,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme;
        let enabled = match name {
            "prev" | "next" => self.folder.len() > 1,
            "undo" => self.can_undo(),
            "redo" => self.stack.can_redo(),
            "reset" => self.stack.can_undo(),
            "save" => (self.stack.can_undo() || self.dirty()) && !self.loading && !self.saving,
            "save-as" => !self.saving,
            "text" => self.document.as_ref().is_some_and(|d| !d.is_animated()),
            _ => true,
        };
        let lit = (name == "text" && self.ocr_on) || (name == "info" && self.show_info) || (name == "sharpen" && self.reader_sharpen > 0);
        div()
            .id(SharedString::from(format!("dock-{label}")))
            .w(px(ui::DOCK_BTN))
            .h(px(30.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radius / 2.0))
            .tooltip(ui::tip(theme, self.t(label)))
            .when(!enabled, |el| el.opacity(0.4))
            .when(enabled, |el| {
                el.cursor_pointer().hover(|s| s.bg(rgb(theme.surface_elevated))).on_click(cx.listener(move |this, _, _, cx| {
                    on_click(this, cx);
                    cx.notify();
                }))
            })
            .child(icon(name, if matches!(name, "info" | "sharpen") { 18.0 } else { 22.0 }, if lit { theme.accent } else { theme.text }))
    }

    fn dock_hold(&self, cx: &mut Context<Self>, name: &'static str, label: &str) -> impl IntoElement {
        let theme = self.theme;
        let color = if self.compare_hold { theme.accent } else { theme.text };
        div()
            .id(SharedString::from(format!("dock-{label}")))
            .w(px(ui::DOCK_BTN))
            .h(px(30.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radius / 2.0))
            .tooltip(ui::tip(theme, self.t(label)))
            .when(!self.stack.can_undo() && self.effect_id.is_empty() && self.straighten == 0.0, |el| el.opacity(0.4))
            .when(self.stack.can_undo() || !self.effect_id.is_empty() || self.straighten != 0.0, |el| el.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.compare_hold = true;
                this.refresh_preview();
                cx.notify();
            })))
            .child(icon(name, 22.0, color))
    }

    fn current_histogram(&self) -> Histogram {
        let Some(pixels) = &self.shown else { return Histogram::default() };
        self.hist_cache.borrow_mut().get_or_insert_with(|| compute_histogram(pixels)).clone()
    }

    fn hist_bars(&self, hist: &Histogram, mode: &str) -> gpui::Div {
        let series: Vec<([u32; 256], u32)> = match mode {
            "info" => vec![(hist.luma, self.theme.text_secondary)],
            "luma" => vec![(hist.luma, 0xb8bcc4)],
            "r" => vec![(hist.r, 0xe5534b)],
            "g" => vec![(hist.g, 0x4caf50)],
            "b" => vec![(hist.b, 0x5b8def)],
            _ => vec![(hist.r, 0xe5534b), (hist.g, 0x4caf50), (hist.b, 0x4285f4)],
        };
        let alpha = if series.len() > 1 { 0xa0 } else { 0xff };
        let peak = series.iter().flat_map(|(s, _)| s[1..255].iter().copied()).max().unwrap_or(0).max(1) as f32;
        div().h(px(64.0)).w_full().flex_none().bg(rgb(0x17181a)).child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let (ox, oy) = ui::xy(bounds.origin);
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    for (data, color) in &series {
                        let mut path = PathBuilder::fill();
                        path.move_to(point(px(ox), px(oy + h)));
                        for (i, n) in data.iter().enumerate() {
                            let v = (*n as f32 / peak).min(1.0);
                            path.line_to(point(px(ox + i as f32 / 255.0 * w), px(oy + h - v * (h - 3.0))));
                        }
                        path.line_to(point(px(ox + w), px(oy + h)));
                        path.close();
                        if let Ok(built) = path.build() {
                            window.paint_path(built, dialogs::tint(*color, alpha));
                        }
                    }
                },
            )
            .size_full(),
        )
    }

    fn adjust_histogram(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hist = self.current_histogram();
        let mode = if self.hist_luma { "luma" } else { "rgb" };
        div()
            .id("adjust-hist")
            .flex()
            .flex_col()
            .gap_1()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.hist_luma = !this.hist_luma;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().text_sm().child(self.t("Histograma")))
                    .child(div().text_sm().child(self.t(if self.hist_luma { "Luminosidad" } else { "RGB" }))),
            )
            .child(self.hist_bars(&hist, mode))
    }

    fn channel_chips(&self, cx: &mut Context<Self>, selected: usize, levels: bool) -> impl IntoElement {
        let mut row = ui::chips();
        for (i, name) in ["RGB", "R", "G", "B"].into_iter().enumerate() {
            row = row.child(self.chip(cx, (if levels { "lv" } else { "cv" }, i), name, selected == i, move |this, _| {
                *(if levels { &mut this.levels_channel } else { &mut this.curves_channel }) = i;
            }));
        }
        row
    }

    fn levels_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let hist = self.current_histogram();
        let mode = ["luma", "r", "g", "b"][self.levels_channel.min(3)];
        let lv = &self.adjust.levels[self.levels_channel.min(3)];
        let black = lv.in_black as f32;
        let white = lv.in_white as f32;
        let gamma_pos = (black + (white - black) * (0.5_f64.powf(lv.gamma) as f32)).clamp(0.0, 1.0);
        let plot = self.levels_plot.clone();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.channel_chips(cx, self.levels_channel, true))
            .child(self.hist_bars(&hist, mode))
            .child(
                div()
                    .id("levels-strip")
                    .h(px(18.0))
                    .w_full()
                    .relative()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.pick_levels(f32::from(event.position.x));
                        this.drag_levels(f32::from(event.position.x));
                        cx.notify();
                    }))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                plot.set((f32::from(bounds.origin.x), f32::from(bounds.size.width).max(1.0)));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute().inset_0()
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(6.0))
                            .h(px(6.0))
                            .w_full()
                            .bg(rgb(0x808080)),
                    )
                    .child(div().absolute().left(relative(black)).ml(px(-4.0)).top(px(2.0)).w(px(8.0)).h(px(14.0)).bg(rgb(0x111111)).border_1().border_color(rgb(theme.text)))
                    .child(div().absolute().left(relative(gamma_pos)).ml(px(-4.0)).top(px(2.0)).w(px(8.0)).h(px(14.0)).bg(rgb(0x808080)).border_1().border_color(rgb(theme.text)))
                    .child(div().absolute().left(relative(white)).ml(px(-4.0)).top(px(2.0)).w(px(8.0)).h(px(14.0)).bg(rgb(0xf2f2f4)).border_1().border_color(rgb(theme.text))),
            )
            .child(div().flex().justify_between().child(self.note(format!("{} {:.0}", self.t("Negro"), black * 255.0))).child(self.note(format!("{} {:.2}", self.t("Gamma"), lv.gamma))).child(self.note(format!("{} {:.0}", self.t("Blanco"), white * 255.0))))
    }

    fn curve_points(&self) -> Vec<(f64, f64)> {
        let pts = &self.adjust.curves[self.curves_channel.min(3)];
        if pts.len() >= 2 {
            pts.clone()
        } else {
            vec![(0.0, 0.0), (1.0, 1.0)]
        }
    }

    fn curves_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pts = self.curve_points();
        let plot = self.curve_plot.clone();
        let color = [0xf2f2f4, 0xe5534b, 0x4caf50, 0x4285f4][self.curves_channel.min(3)];
        let mut marks = div().id("curve-plot").h(px(220.0)).w_full().relative().bg(rgb(0x17181a)).cursor_pointer();
        marks = marks
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.pick_curve(event.position, event.click_count);
                cx.notify();
            }))
            .child(
                canvas(
                    {
                        let plot = plot.clone();
                        move |bounds, _, _| {
                            plot.set((
                                f32::from(bounds.origin.x),
                                f32::from(bounds.origin.y),
                                f32::from(bounds.size.width).max(1.0),
                                f32::from(bounds.size.height).max(1.0),
                            ));
                        }
                    },
                    move |bounds, _, window, _| {
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        let w = f32::from(bounds.size.width);
                        let h = f32::from(bounds.size.height);
                        let mut path = PathBuilder::stroke(px(1.5));
                        for i in 0..=64 {
                            let x = i as f64 / 64.0;
                            let y = foxy_core::adjust::sample_curve(&pts, x);
                            let px_x = ox + x as f32 * w;
                            let px_y = oy + (1.0 - y as f32) * h;
                            if i == 0 {
                                path.move_to(point(px(px_x), px(px_y)));
                            } else {
                                path.line_to(point(px(px_x), px(px_y)));
                            }
                        }
                        if let Ok(built) = path.build() {
                            window.paint_path(built, rgb(color));
                        }
                    },
                )
                .absolute().inset_0()
                .size_full(),
            );
        for (x, y) in self.curve_points() {
            marks = marks.child(
                div()
                    .absolute()
                    .left(relative(x as f32))
                    .top(relative((1.0 - y) as f32))
                    .ml(px(-4.0))
                    .mt(px(-4.0))
                    .w(px(8.0))
                    .h(px(8.0))
                    .bg(rgb(color)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.channel_chips(cx, self.curves_channel, false))
            .child(marks)
    }

    fn pick_levels(&mut self, x: f32) {
        let (left, width) = self.levels_plot.get();
        let t = ((x - left) / width).clamp(0.0, 1.0);
        let lv = &self.adjust.levels[self.levels_channel.min(3)];
        let black = lv.in_black as f32;
        let white = lv.in_white as f32;
        let gamma = (black + (white - black) * 0.5_f64.powf(lv.gamma) as f32).clamp(0.0, 1.0);
        let mut best = 0u8;
        let mut dist = (t - black).abs();
        if (t - gamma).abs() < dist {
            best = 1;
            dist = (t - gamma).abs();
        }
        if (t - white).abs() < dist {
            best = 2;
        }
        self.levels_drag = Some(best);
    }

    fn drag_levels(&mut self, x: f32) {
        let Some(handle) = self.levels_drag else { return };
        let (left, width) = self.levels_plot.get();
        let t = ((x - left) / width).clamp(0.0, 1.0) as f64;
        let ch = self.levels_channel.min(3);
        let lv = &mut self.adjust.levels[ch];
        match handle {
            0 => lv.in_black = t.min(lv.in_white - 0.01).max(0.0),
            2 => lv.in_white = t.max(lv.in_black + 0.01).min(1.0),
            _ => {
                let span = (lv.in_white - lv.in_black).max(0.01);
                let pos = ((t - lv.in_black) / span).clamp(0.05, 0.95);
                lv.gamma = (pos.ln() / 0.5_f64.ln()).clamp(0.1, 10.0);
            }
        }
        self.push_live();
    }

    fn pick_curve(&mut self, pos: Point<GpuiPixels>, clicks: usize) {
        let (ox, oy, w, h) = self.curve_plot.get();
        let x = ((f32::from(pos.x) - ox) / w).clamp(0.0, 1.0) as f64;
        let y = (1.0 - ((f32::from(pos.y) - oy) / h).clamp(0.0, 1.0)) as f64;
        let ch = self.curves_channel.min(3);
        let mut pts = self.curve_points();
        let mut hit = None;
        for (i, (px0, py0)) in pts.iter().enumerate() {
            if (px0 - x).abs() < 0.04 && (py0 - y).abs() < 0.06 {
                hit = Some(i);
                break;
            }
        }
        if clicks >= 2 {
            if let Some(i) = hit {
                if i > 0 && i + 1 < pts.len() {
                    pts.remove(i);
                    self.adjust.curves[ch] = pts;
                    self.push_live();
                }
            }
            self.curve_drag = None;
            return;
        }
        let index = if let Some(i) = hit {
            i
        } else {
            pts.push((x, y));
            pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            pts.iter().position(|p| (p.0 - x).abs() < 1e-9 && (p.1 - y).abs() < 1e-9).unwrap_or(1)
        };
        self.adjust.curves[ch] = pts;
        self.curve_drag = Some(index);
        self.push_live();
    }

    fn drag_curve(&mut self, pos: Point<GpuiPixels>) {
        let Some(index) = self.curve_drag else { return };
        let (ox, oy, w, h) = self.curve_plot.get();
        let x = ((f32::from(pos.x) - ox) / w).clamp(0.0, 1.0) as f64;
        let y = (1.0 - ((f32::from(pos.y) - oy) / h).clamp(0.0, 1.0)) as f64;
        let ch = self.curves_channel.min(3);
        let mut pts = self.curve_points();
        if index >= pts.len() {
            return;
        }
        if index == 0 {
            pts[0] = (0.0, y);
        } else if index + 1 == pts.len() {
            pts[index] = (1.0, y);
        } else {
            let lo = pts[index - 1].0 + 0.01;
            let hi = pts[index + 1].0 - 0.01;
            pts[index] = (x.min(hi).max(lo), y);
        }
        self.adjust.curves[ch] = pts;
        self.push_live();
    }

    fn unsaved_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.t("esta imagen"));
        let question = if self.unsaved == Some(UnsavedIntent::Close) {
            self.t("¿Quieres guardarlos antes de cerrar?")
        } else {
            self.t("¿Quieres guardarlos antes de abrir otra imagen?")
        };
        let body = self
            .t("«%1» tiene cambios que no se han guardado.")
            .replace("%1", &name);
        div()
            .id("unsaved")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000088))
            .child(
                div()
                    .w(px(380.0))
                    .p_4()
                    .text_sm()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(self.t("Cambios sin guardar")))
                    .child(div().child(body))
                    .child(div().text_sm().text_color(rgb(theme.text_secondary)).child(question))
                    .when(!self.can_save_in_place() && self.path.is_some(), |el| {
                        el.child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme.text_secondary))
                                .child(self.t("Este archivo no se puede sobrescribir. Cancela y usa «Guardar como…» si quieres conservarlos.")),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .when(self.path.is_some(), |el| {
                                el.child(self.action_btn(cx, "Guardar", |this, cx| {
                                    this.resolve_unsaved("save", cx);
                                    cx.notify();
                                }))
                            })
                            .child(self.action_btn(cx, "Descartar", |this, cx| {
                                this.resolve_unsaved("discard", cx);
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Cancelar", |this, cx| {
                                this.resolve_unsaved("cancel", cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn overwrite_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = self
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let note = if ext == "jpg" || ext == "jpeg" || ext == "webp" {
            self.t("Al ser JPEG/WebP se vuelve a comprimir (con calidad alta). Se conservan los datos de la cámara, la fecha, el GPS y el perfil de color. Si quieres quedarte también con la foto original, guarda una copia.")
        } else {
            self.t("Se conservan los datos de la cámara, la fecha, el GPS y el perfil de color. Si quieres quedarte también con la foto original, guarda una copia.")
        };
        div()
            .id("overwrite")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000088))
            .child(
                div()
                    .w(px(400.0))
                    .p_4()
                    .text_sm()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(self.t("Sobrescribir el original")))
                    .child(div().child(self.t("«%1» se va a reemplazar por la imagen editada.").replace("%1", &name)))
                    .child(div().text_sm().text_color(rgb(theme.text_secondary)).child(note))
                    .child(self.check(cx, "dont-ask", "No volver a preguntar", self.overwrite_dont_ask, |this, _| this.overwrite_dont_ask ^= true))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.action_btn(cx, "Sobrescribir", |this, cx| {
                                if this.overwrite_dont_ask {
                                    this.settings.set("save/confirmOverwrite", false);
                                    let _ = this.settings.save();
                                }
                                this.show_overwrite = false;
                                if let Some(path) = this.path.clone() {
                                    this.start_save(path, cx);
                                }
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Guardar copia…", |this, cx| {
                                this.show_overwrite = false;
                                this.save_as(cx);
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Cancelar", |this, cx| {
                                this.show_overwrite = false;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn delete_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let trash = self.path.as_ref().is_some_and(|p| platform::goes_to_trash(p));
        let message = if trash { "«%1» se enviará a la Papelera de reciclaje." } else { "«%1» se eliminará de forma permanente." };
        let detail = if trash { "Podrás recuperarlo desde la Papelera si cambias de idea." } else { "No podrás recuperarlo: esta unidad no tiene Papelera de reciclaje." };
        div()
            .id("delete")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000088))
            .child(
                div()
                    .w(px(400.0))
                    .p_4()
                    .text_sm()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(self.t("¿Eliminar este archivo?")))
                    .child(div().child(self.t(message).replace("%1", &name)))
                    .child(self.note(self.t(detail)))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.action_btn(cx, "Eliminar", |this, cx| {
                                this.show_delete = false;
                                this.recycle_current(cx);
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Cancelar", |this, cx| {
                                this.show_delete = false;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn leave_studio_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("leave-studio")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000088))
            .child(
                div()
                    .w(px(400.0))
                    .p_4()
                    .text_sm()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(self.t("¿Salir sin guardar?")))
                    .child(div().child(self.t("Lo que armaste en este estudio se va a descartar.")))
                    .child(self.note(self.t("Si quieres conservarlo, vuelve y usa «Guardar como…».")))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.action_btn(cx, "Salir sin guardar", |this, cx| {
                                let next = this.leave_studio.take().unwrap_or(Mode::View);
                                this.discard_studio();
                                this.leave_mode();
                                this.toggle_mode(next, cx);
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Seguir aquí", |this, cx| {
                                this.leave_studio = None;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn reader_error_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let message = self.reader_error.clone().unwrap_or_default();
        div()
            .id("reader-error")
            .occlude()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000088))
            .child(
                div()
                    .w(px(400.0))
                    .p_4()
                    .text_sm()
                    .rounded(px(theme.radius))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(self.t("No se pudo abrir para leer")))
                    .child(div().child(message))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(self.action_btn(cx, "Aceptar", |this, cx| {
                                this.reader_error = None;
                                cx.notify();
                            }))
                            .child(self.action_btn(cx, "Cerrar", |this, cx| {
                                this.reader_error = None;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn drop_hint(&self) -> impl IntoElement {
        let theme = self.theme;
        let (icon_name, text) = match self.mode {
            Mode::Read => ("book", "Suelta el cómic para abrirlo"),
            Mode::Gif => ("film", "Suelta las imágenes o el vídeo para añadirlos"),
            Mode::Collage => ("open", "Suelta las fotos para añadirlas al collage"),
            Mode::Compare => ("open", "Suelta una imagen aquí"),
            _ => ("open", "Suelta una imagen aquí"),
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset(px(6.0))
                    .rounded(px(if theme.radius == 0.0 { 0.0 } else { 14.0 }))
                    .border_2()
                    .border_color(rgb(theme.accent))
                    .bg(gpui::rgba((theme.accent << 8) | 0x1a)),
            )
            .child(
                div()
                    .px(px(28.0))
                    .py(px(20.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(if theme.radius == 0.0 { 0.0 } else { 16.0 }))
                    .bg(rgb(theme.surface_elevated))
                    .border_1()
                    .border_color(rgb(theme.accent))
                    .child(icon(icon_name, 40.0, theme.accent))
                    .child(div().text_base().child(self.t(text))),
            )
    }

}

fn pixel_wheel_step(accum: &mut f32, dy: f32) -> bool {
    if *accum != 0.0 && accum.signum() != dy.signum() {
        *accum = 0.0;
    }
    let pending = *accum != 0.0;
    *accum += dy;
    if pending {
        if accum.abs() >= 120.0 {
            *accum = 0.0;
        }
        return false;
    }
    if accum.abs() >= 120.0 {
        *accum = 0.0;
    }
    true
}

fn pixel_preview_dims(dw: f32, dh: f32, iw: u32, ih: u32) -> Option<(u32, u32)> {
    if dw / iw.max(1) as f32 <= 1.0 && dh / ih.max(1) as f32 <= 1.0 {
        return None;
    }
    let cap = (4096.0 / dw.max(dh)).min(1.0);
    Some(((dw * cap).round().max(1.0) as u32, (dh * cap).round().max(1.0) as u32))
}

fn step_pixel_zoom(current: f32, zoom_in: bool) -> f32 {
    const STEPS: [f32; 30] = [0.05, 0.1, 0.125, 0.25, 0.5, 0.67, 0.8, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 32.0, 40.0, 48.0, 64.0];
    if zoom_in {
        STEPS.iter().copied().find(|step| *step > current * 1.0001).unwrap_or(current)
    } else {
        STEPS.iter().rev().copied().find(|step| *step < current / 1.0001).unwrap_or(current)
    }
}

fn caption_btn(name: &'static str, theme: Theme, area: WindowControlArea) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("cap-{name}")))
        .flex_none()
        .w(px(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(area)
        .hover(|s| s.bg(rgb(if name == "close" { 0xe81123 } else { theme.surface_elevated })))
        .child(icon(if name == "close" { "cap-close" } else { name }, 24.0, theme.text))
}

fn smooth_zoom_step(cur: f32, target: f32, dt: f32) -> f32 {
    let k = 1.0 - (-dt / 0.06).exp();
    cur * (target / cur.max(0.01)).powf(k)
}

fn main() {
    let boot = AppSettings::load();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let open = args.iter().find(|a| !a.starts_with("--")).map(|a| std::path::absolute(a).unwrap_or_else(|_| PathBuf::from(a)));
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let _ = std::env::set_current_dir(dir);
    }
    let hidden = flag("--background") && boot.get_bool("window/startMinimized", true) && boot.get_bool("window/keepInTray", false);
    if !flag("--new-window") && boot.get_bool("window/singleInstance", true) && !platform::claim_single_instance() {
        if !hidden {
            platform::hand_over(open.as_deref());
        }
        return;
    }
    application().run(move |cx: &mut App| {
        let settings = AppSettings::load();
        let w = settings.get("window/width", "1280").parse::<f32>().unwrap_or(1280.0).max(480.0);
        let h = settings.get("window/height", "800").parse::<f32>().unwrap_or(800.0).max(320.0);
        let saved = match (settings.get("window/x", "").parse::<f32>(), settings.get("window/y", "").parse::<f32>()) {
            (Ok(x), Ok(y)) => Some(point(px(x), px(y))),
            _ => None,
        };
        let on_screen = saved.filter(|o| cx.displays().iter().any(|d| d.bounds().contains(&point(o.x + px(80.0), o.y + px(18.0)))));
        let bounds = match on_screen {
            Some(origin) => Bounds { origin, size: size(px(w), px(h)) },
            None => Bounds::centered(None, size(px(w), px(h)), cx),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(if settings.get_bool("window/maximized", false) { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
                titlebar: Some(TitlebarOptions {
                    title: Some("Foxy Viewer".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(480.0), px(320.0))),
                app_id: Some("ProjectFoxyRs".into()),
                show: !hidden,
                focus: !hidden,
                ..Default::default()
            },
            {
                let open = open.clone();
                move |window, cx| {
                    let view = cx.new(|cx| {
                        Viewer::watch_tray(window, cx);
                        let mut viewer = Viewer::new(cx, if hidden { None } else { open.clone() });
                        viewer.unplaced = hidden;
                        if hidden {
                            viewer.path = open.clone();
                            viewer.park_images();
                        }
                        viewer
                    });
                    window.on_window_should_close(cx, {
                        let view = view.clone();
                        move |window, cx| {
                            view.update(cx, |this, cx| {
                                this.settings.set("window/maximized", window.is_maximized());
                                let bounds = match window.window_bounds() {
                                    WindowBounds::Windowed(b) | WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b,
                                };
                                this.settings.set("window/x", f32::from(bounds.origin.x).round() as i32);
                                this.settings.set("window/y", f32::from(bounds.origin.y).round() as i32);
                                this.settings.set("window/width", f32::from(bounds.size.width).round() as i32);
                                this.settings.set("window/height", f32::from(bounds.size.height).round() as i32);
                                let _ = this.settings.save();
                                let close = this.request_close(window);
                                cx.notify();
                                close
                            })
                        }
                    });
                    view
                }
            },
        )
        .detach_and_log_err(cx);
    });
}

/// Keeps a picture that fits centred and stops a larger one at its edges.
#[cfg(test)]
mod tests {
    use super::smooth_zoom_step;

    #[test]
    fn smooth_zoom_moves_toward_the_target() {
        let next = smooth_zoom_step(1.0, 1.1, 1.0 / 60.0);
        assert!(next > 1.0 && next < 1.1);
        assert!((smooth_zoom_step(1.1, 1.1, 1.0 / 60.0) - 1.1).abs() < 0.0001);
    }

    #[test]
    fn one_wheel_notch_zooms_about_eight_percent() {
        let factor = crate::ui::view_zoom_factor(120.0);
        assert!((factor - 1.08).abs() < 0.002);
        assert!((crate::ui::view_zoom_factor(-120.0) * factor - 1.0).abs() < 0.0001);
    }

    #[test]
    fn pixel_zoom_steps_stay_near_the_current_scale() {
        let next = super::step_pixel_zoom(1.0, true);
        assert!(next > 1.0 && next < 1.25);
        assert_eq!(super::step_pixel_zoom(next, false), 1.0);
    }

    #[test]
    fn pixel_preview_starts_above_actual_size_and_caps_at_4096() {
        assert_eq!(super::pixel_preview_dims(800.0, 600.0, 800, 600), None);
        assert_eq!(super::pixel_preview_dims(920.0, 690.0, 800, 600), Some((920, 690)));
        assert_eq!(super::pixel_preview_dims(8192.0, 4096.0, 800, 400), Some((4096, 2048)));
    }

    #[test]
    fn pixel_wheel_zooms_on_the_first_move_of_a_notch() {
        let mut accum = 0.0;
        assert!(super::pixel_wheel_step(&mut accum, 30.0));
        assert!(!super::pixel_wheel_step(&mut accum, 30.0));
        assert!(!super::pixel_wheel_step(&mut accum, 60.0));
        assert!(super::pixel_wheel_step(&mut accum, 120.0));
    }
}

fn clamp_pan(pan: f32, size: f32, view: f32) -> f32 {
    let slack = ((size - view) * 0.5).max(0.0);
    pan.clamp(-slack, slack)
}

fn spread(left: &foxy_core::Pixels, right: &foxy_core::Pixels) -> foxy_core::Pixels {
    let h = left.height.max(right.height).max(1);
    let lw = ((left.width as f32) * (h as f32) / left.height.max(1) as f32).round() as u32;
    let rw = ((right.width as f32) * (h as f32) / right.height.max(1) as f32).round() as u32;
    let left = foxy_core::resample::resize_with(left, lw.max(1), h, false, false);
    let right = foxy_core::resample::resize_with(right, rw.max(1), h, false, false);
    let mut out = foxy_core::Pixels::blank(left.width + right.width, h);
    paste(&mut out, &left, 0, 0);
    paste(&mut out, &right, left.width, 0);
    out
}

fn paste(dst: &mut foxy_core::Pixels, src: &foxy_core::Pixels, x: u32, y: u32) {
    for sy in 0..src.height {
        for sx in 0..src.width {
            let dx = x + sx;
            let dy = y + sy;
            if dx >= dst.width || dy >= dst.height {
                continue;
            }
            let si = ((sy * src.width + sx) * 4) as usize;
            let di = ((dy * dst.width + dx) * 4) as usize;
            dst.rgba[di..di + 4].copy_from_slice(&src.rgba[si..si + 4]);
        }
    }
}

