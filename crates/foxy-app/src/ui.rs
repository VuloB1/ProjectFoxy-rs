use super::*;
use gpui::{anchored, deferred, Anchor, AnchoredPositionMode, AnyElement, AnyView, Div, ElementId, Stateful};

pub const DOCK_BTN: f32 = 42.0;

pub type Track = Arc<Cell<(f32, f32)>>;
pub type Setter = Arc<dyn Fn(&mut Viewer, f64)>;

pub fn track() -> Track {
    Arc::new(Cell::new((0.0, 1.0)))
}

pub fn measure(slot: &Arc<Cell<(f32, f32, f32, f32)>>) -> impl IntoElement {
    let slot = slot.clone();
    canvas(
        move |b, _, _| {
            slot.set((f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width).max(1.0), f32::from(b.size.height).max(1.0)))
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn xy(p: Point<GpuiPixels>) -> (f32, f32) {
    (f32::from(p.x), f32::from(p.y))
}

/// Wheel movement in the 120-per-notch units Qt uses. Windows reports Shift+wheel on the x axis.
pub fn wheel(event: &ScrollEvent) -> f32 {
    let (x, y) = match event.delta {
        gpui::ScrollDelta::Lines(d) => (d.x * 40.0, d.y * 40.0),
        gpui::ScrollDelta::Pixels(d) => (f32::from(d.x) * 2.0, f32::from(d.y) * 2.0),
    };
    if y != 0.0 { y } else { x }
}

pub fn wheel_zoom(event: &ScrollEvent) -> f32 {
    1.0016f32.powf(wheel(event).clamp(-480.0, 480.0))
}

/// One Windows notch is about 120 of these units and lands near 8%.
pub fn view_zoom_factor(wheel: f32) -> f32 {
    1.00064f32.powf(wheel.clamp(-360.0, 360.0))
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn is_image(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ext != "pdf" && foxy_core::decode::is_image_ext(&ext)
}

/// Fills %1, %2… in a translated text.
pub fn fill(mut text: String, args: &[&dyn std::fmt::Display]) -> String {
    for (i, a) in args.iter().enumerate().rev() {
        text = text.replace(&format!("%{}", i + 1), &a.to_string());
    }
    text
}

impl Viewer {
    pub fn image_dialog(&self, title: &str) -> rfd::AsyncFileDialog {
        image_dialog(&self.t(title), self.tf("Imágenes (%1)", &[&"*.jpg *.png *.webp …"]))
    }

    pub fn saved_text(&self, path: &Path) -> String {
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        self.tf("Guardado: %1 (%2)", &[&file_name(path), &size_text(bytes)])
    }
}

fn image_dialog(title: &str, filter: String) -> rfd::AsyncFileDialog {
    let exts: Vec<&str> = foxy_core::supported_extensions().iter().copied().filter(|e| !matches!(*e, "cbz" | "zip" | "pdf")).collect();
    rfd::AsyncFileDialog::new().set_title(title).add_filter(filter, &exts)
}

pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_048_576 { format!("{:.1} MB", bytes as f64 / 1_048_576.0) } else { format!("{} KB", (bytes / 1024).max(1)) }
}

pub fn reveal(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

pub fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7)
}

struct Tip {
    text: SharedString,
    theme: Theme,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .text_xs()
            .font_family("Segoe UI")
            .rounded(px(self.theme.radius / 2.0))
            .bg(rgb(self.theme.surface_elevated))
            .border_1()
            .border_color(rgb(self.theme.border))
            .text_color(rgb(self.theme.text))
            .child(self.text.clone())
    }
}

pub fn tip(theme: Theme, text: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = SharedString::from(text);
    move |_, cx| cx.new(|_| Tip { text: text.clone(), theme }).into()
}

pub fn overlay_label(theme: Theme, text: String) -> Div {
    div().px_2().py(px(3.0)).rounded(px(theme.radius / 2.0)).bg(gpui::rgba(0x0000008c)).text_color(rgb(0xffffff)).text_xs().child(text)
}

pub fn at(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w.max(0.0))).h(px(h.max(0.0)))
}

impl Viewer {
    pub fn tool(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, name: &str, label: &str, on: bool, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .w(px(34.0))
            .h(px(30.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radius / 2.0))
            .when(on, |el| el.bg(rgb(theme.accent)))
            .when(!on, |el| el.hover(|s| s.bg(rgb(theme.surface_elevated))))
            .cursor_pointer()
            .tooltip(tip(theme, self.t(label)))
            .on_click(cx.listener(move |this, _, _, cx| {
                act(this, cx);
                cx.notify();
            }))
            .child(icon(name, 20.0, if on { theme.accent_text } else { theme.text }))
    }

    pub fn chip(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, label: &str, on: bool, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .flex_none()
            .px_2()
            .py_1()
            .text_sm()
            .rounded(px(theme.radius / 2.0))
            .bg(rgb(if on { theme.accent } else { theme.surface_elevated }))
            .text_color(rgb(if on { theme.accent_text } else { theme.text }))
            .border_1()
            .border_color(rgb(if on { theme.accent } else { theme.border }))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                act(this, cx);
                cx.notify();
            }))
            .child(self.t(label))
    }

    pub fn check(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, label: &str, on: bool, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Stateful<Div> {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                act(this, cx);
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
            .child(self.t(label))
    }

    pub fn note(&self, text: impl Into<SharedString>) -> Div {
        div().text_xs().text_color(rgb(self.theme.text_secondary)).child(text.into())
    }

    pub fn section(&self, title: &str) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(rgb(self.theme.border))
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(self.t(title)))
    }

    /// A bare slider; `mirrored` puts the minimum on the right.
    pub fn bare_slider(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, value: f64, min: f64, max: f64, mirrored: bool, set: impl Fn(&mut Viewer, f64) + Send + Sync + 'static) -> Stateful<Div> {
        self.groove(cx, id, value, min, max, mirrored, None, set)
    }

    pub fn groove(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, value: f64, min: f64, max: f64, mirrored: bool, colors: Option<[u32; 3]>, set: impl Fn(&mut Viewer, f64) + Send + Sync + 'static) -> Stateful<Div> {
        let theme = self.theme;
        let at_frac = |v: f64| {
            let f = ((v - min) / (max - min).max(1e-9)).clamp(0.0, 1.0) as f32;
            if mirrored { 1.0 - f } else { f }
        };
        let frac = at_frac(value);
        let from = at_frac(if min < 0.0 && max > 0.0 { 0.0 } else { min });
        let half = |a: u32, b: u32| div().flex_1().h_full().bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(rgb(a), 0.0), gpui::linear_color_stop(rgb(b), 1.0)));
        let bar = div().relative().h(px(4.0)).w_full().flex().rounded(px(2.0)).overflow_hidden().bg(rgb(theme.border));
        let bar = match colors {
            Some([a, b, c]) => bar.child(half(a, b)).child(half(b, c)),
            None => bar.child(div().absolute().top_0().h_full().left(relative(from.min(frac))).w(relative((frac - from).abs())).bg(rgb(theme.accent))),
        };
        let slot = track();
        let measured = slot.clone();
        let set: Setter = Arc::new(set);
        div()
            .id(id)
            .relative()
            .h(px(18.0))
            .w_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.slider_track.set(slot.get());
                let (a, b) = if mirrored { (max, min) } else { (min, max) };
                this.slider_drag = Some(SliderDrag { min: a, max: b, set: Some(set.clone()) });
                this.drag_slider(f32::from(event.position.x));
                cx.notify();
            }))
            .child(
                canvas(move |b, _, _| measured.set((f32::from(b.origin.x), f32::from(b.size.width).max(1.0))), |_, _, _, _| {})
                    .absolute().inset_0()
                    .size_full(),
            )
            .child(bar)
            .child(div().absolute().top(px(3.0)).left(relative(frac)).ml(px(-6.0)).size(px(12.0)).rounded(px(if theme.radius == 0.0 { 0.0 } else { 6.0 })).bg(rgb(theme.accent)).border_2().border_color(rgb(theme.surface)))
    }

    pub fn slider(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, label: &str, shown: String, value: f64, min: f64, max: f64, set: impl Fn(&mut Viewer, f64) + Send + Sync + 'static) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_sm()
                    .child(div().text_color(rgb(self.theme.text_secondary)).child(self.t(label)))
                    .child(shown),
            )
            .child(self.bare_slider(cx, id, value, min, max, false, set))
    }

    pub fn combo(&self, cx: &mut Context<Self>, id: &'static str, options: &[&str], current: usize, pick: impl Fn(&mut Viewer, usize) + Clone + 'static) -> Div {
        let theme = self.theme;
        let open = self.combo_open == Some(id);
        let head = div()
            .id("head")
            .w_full()
            .flex()
            .justify_between()
            .px_2()
            .py_1()
            .text_sm()
            .rounded(px(theme.radius / 2.0))
            .bg(rgb(theme.surface_elevated))
            .border_1()
            .border_color(rgb(if open { theme.accent } else { theme.border }))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.combo_dismiss == Some(id) {
                    this.combo_dismiss = None;
                    return;
                }
                this.combo_open = if this.combo_open == Some(id) { None } else { Some(id) };
                cx.notify();
            }))
            .child(div().truncate().child(self.t(options.get(current).copied().unwrap_or(""))))
            .child(div().text_color(rgb(theme.text_secondary)).child("▾"));
        let mut wrap = div().id(id).relative().flex_none().w_full().child(head);
        if open {
            let mut list = div()
                .id("list")
                .w_full()
                .max_h(px(240.0))
                .overflow_y_scroll()
                .rounded(px(theme.radius.max(1.0) / 2.0))
                .border_1()
                .border_color(rgb(theme.border))
                .bg(rgb(theme.surface_elevated))
                .occlude()
                .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                    if this.combo_open == Some(id) {
                        this.combo_open = None;
                        this.combo_dismiss = Some(id);
                        cx.notify();
                    }
                }));
            for (i, name) in options.iter().enumerate() {
                let pick = pick.clone();
                list = list.child(
                    div()
                        .id(("opt", i))
                        .px_2()
                        .py(px(3.0))
                        .text_sm()
                        .cursor_pointer()
                        .when(i == current, |el| el.bg(dialogs::tint(theme.accent, 0x40)))
                        .hover(|s| s.bg(dialogs::tint(theme.accent, 0x40)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.combo_open = None;
                            this.combo_dismiss = None;
                            pick(this, i);
                            cx.notify();
                        }))
                        .child(self.t(name)),
                );
            }
            wrap = wrap.child(
                div().absolute().left_0().top_full().w_full().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .position_mode(AnchoredPositionMode::Local)
                            .snap_to_window()
                            .child(list),
                    )
                    .with_priority(2),
                ),
            );
        }
        div().flex_none().w_full().child(wrap)
    }

    /// A colour well that unfolds swatches and hue / saturation / brightness sliders.
    pub fn color_well(&self, cx: &mut Context<Self>, id: &'static str, label: &str, current: u32, set: impl Fn(&mut Viewer, u32) + Clone + Send + Sync + 'static) -> Div {
        let theme = self.theme;
        let open = self.combo_open == Some(id);
        let mut col = div().flex().flex_col().flex_none().gap_2().child(
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_between()
                .text_sm()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.combo_open = if open { None } else { Some(id) };
                    cx.notify();
                }))
                .child(div().text_color(rgb(theme.text_secondary)).child(self.t(label)))
                .child(div().w(px(76.0)).h(px(24.0)).rounded(px(theme.radius / 2.0)).bg(rgb(current)).border_2().border_color(rgb(if open { theme.accent } else { theme.border }))),
        );
        if open {
            let hsv = to_hsv(current);
            col = col.child(self.swatches(cx, (id, 0usize), &format!("#{current:06X}"), current, set.clone()));
            for (k, (name, top)) in [("Tono", 360.0), ("Saturación", 100.0), ("Brillo", 100.0)].into_iter().enumerate() {
                let set = set.clone();
                let v = hsv[k] * top;
                col = col.child(self.slider(cx, (id, k + 1), name, format!("{v:.0}"), v, 0.0, top, move |this, v| {
                    let mut next = hsv;
                    next[k] = v / top;
                    set(this, from_hsv(next));
                }));
            }
        }
        col
    }

    pub fn swatches(&self, cx: &mut Context<Self>, id: impl Into<ElementId>, label: &str, current: u32, set: impl Fn(&mut Viewer, u32) + Clone + 'static) -> Div {
        const COLORS: [u32; 12] = [0xffffff, 0x000000, 0x303030, 0xbec3d2, 0xf5ecd7, 0xf06a0f, 0xe5534b, 0xf2c230, 0x4caf50, 0x4285f4, 0x8b5cf6, 0xec4899];
        let theme = self.theme;
        let mut row = div().id(id).flex().flex_wrap().gap_1();
        let extra = (!COLORS.contains(&current)).then_some(current);
        for (i, c) in extra.into_iter().chain(COLORS).enumerate() {
            let set = set.clone();
            row = row.child(
                div()
                    .id(("c", i))
                    .size(px(20.0))
                    .rounded(px(theme.radius / 2.0))
                    .bg(rgb(c))
                    .border_2()
                    .border_color(rgb(if c == current { theme.accent } else { theme.border }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set(this, c);
                        cx.notify();
                    })),
            );
        }
        div().flex().flex_col().flex_none().gap_1().child(self.note(self.t(label))).child(row)
    }

    pub fn text_field(&self, cx: &mut Context<Self>, id: &'static str, value: &str, placeholder: &str) -> Stateful<Div> {
        let theme = self.theme;
        let on = self.text_edit == Some(id);
        div()
            .id(id)
            .px_2()
            .py_1()
            .text_sm()
            .overflow_hidden()
            .whitespace_nowrap()
            .rounded(px(theme.radius / 2.0))
            .bg(rgb(theme.surface_elevated))
            .border_1()
            .border_color(rgb(if on { theme.accent } else { theme.border }))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                if id.starts_with("resize-") && this.text_edit != Some(id) {
                    this.editor.size_text.clear();
                }
                this.text_edit = Some(id);
                this.focus.focus(window, cx);
                cx.notify();
            }))
            .child(if on {
                div().child(format!("{value}|"))
            } else if value.is_empty() {
                div().text_color(rgb(theme.text_secondary)).child(self.t(placeholder))
            } else {
                div().child(value.to_string())
            })
    }

    pub fn side_panel(&self, name: &str, title: &str, body: impl IntoElement, footer: impl IntoElement) -> Div {
        let theme = self.theme;
        div()
            .w(px(330.0))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.surface))
            .border_l_1()
            .border_color(rgb(theme.border))
            .child(div().flex_none().h(px(52.0)).px_4().flex().items_center().gap_2().text_lg().child(icon(name, 22.0, theme.accent)).child(self.t(title)))
            .child(div().id("studio-side").flex_1().min_h(px(0.0)).overflow_y_scroll().px_4().pb_3().child(body))
            .child(div().flex_none().p_3().flex().flex_col().gap_2().border_t_1().border_color(rgb(theme.border)).child(footer))
    }

    pub fn export_footer(&self, cx: &mut Context<Self>, result: &str, saved: bool, busy: bool, label: &str, save: fn(&mut Self, &mut Context<Self>), show: fn(&mut Self)) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!result.is_empty(), |el| el.child(self.note(result.to_string())))
            .when(saved, |el| el.child(self.chip(cx, "studio-reveal", "Mostrar en la carpeta", false, move |this, _| show(this)).flex().justify_center()))
            .child(
                self.chip(cx, "studio-save", label, true, move |this, cx| {
                    if !busy {
                        save(this, cx)
                    }
                })
                .flex()
                .justify_center()
                .py_2()
                .when(busy, |el| el.opacity(0.5)),
            )
    }

    pub fn retire(&mut self, image: Option<Arc<RenderImage>>) {
        self.retired.extend(image);
    }

    pub fn dock_sep(&self) -> AnyElement {
        div().w(px(1.0)).h(px(24.0)).flex_none().bg(rgb(self.theme.border)).into_any_element()
    }
}

fn to_hsv(c: u32) -> [f64; 3] {
    let [r, g, b] = [16, 8, 0].map(|s| ((c >> s) & 255) as f64 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if hi == 0.0 { 0.0 } else { d / hi }, hi]
}

fn from_hsv([h, s, v]: [f64; 3]) -> u32 {
    [5.0, 3.0, 1.0].into_iter().fold(0, |acc, n| {
        let k = (n + h * 6.0) % 6.0;
        let c = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (acc << 8) | (c * 255.0).round() as u32
    })
}

pub fn chips() -> Div {
    div().flex().flex_wrap().items_center().gap_1().flex_none()
}
