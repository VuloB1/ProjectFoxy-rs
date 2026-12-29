#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub skin: &'static str,
    pub background: u32,
    pub surface: u32,
    pub surface_elevated: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub border: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub radius: f32,
}

pub const THEMES: [Theme; 4] = [
    Theme {
        id: "modern-light",
        name: "Moderno Claro",
        skin: "modern",
        background: 0xf3f4f6,
        surface: 0xffffff,
        surface_elevated: 0xeceef1,
        text: 0x1a1a1a,
        text_secondary: 0x66707a,
        border: 0xdde1e6,
        accent: 0xf06a0f,
        accent_text: 0xffffff,
        radius: 8.0,
    },
    Theme {
        id: "modern-dark",
        name: "Moderno Oscuro",
        skin: "modern",
        background: 0x1b1c1f,
        surface: 0x232427,
        surface_elevated: 0x2b2d31,
        text: 0xf2f2f2,
        text_secondary: 0x9a9fa6,
        border: 0x3a3c40,
        accent: 0xff8126,
        accent_text: 0x1a1a1a,
        radius: 8.0,
    },
    Theme {
        id: "win98",
        name: "Classic Claro",
        skin: "win98",
        background: 0x808080,
        surface: 0xc0c0c0,
        surface_elevated: 0xc0c0c0,
        text: 0x000000,
        text_secondary: 0x000000,
        border: 0x000000,
        accent: 0x000080,
        accent_text: 0xffffff,
        radius: 0.0,
    },
    Theme {
        id: "win98-dark",
        name: "Classic Oscuro",
        skin: "win98",
        background: 0x1c1c1c,
        surface: 0x3a3a3a,
        surface_elevated: 0x3a3a3a,
        text: 0xf0f0f0,
        text_secondary: 0xf0f0f0,
        border: 0x000000,
        accent: 0x2a52a8,
        accent_text: 0xffffff,
        radius: 0.0,
    },
];

pub const ACCENTS: [(&str, u32, u32); 7] = [
    ("orange", 0xf06a0f, 0xff8126),
    ("blue", 0x3d8bfd, 0x4cc2ff),
    ("teal", 0x0d9aa8, 0x2dd4bf),
    ("green", 0x2f9e5b, 0x4ade80),
    ("violet", 0x7c5cf0, 0xa78bfa),
    ("pink", 0xe0488a, 0xf472b6),
    ("red", 0xd93a3f, 0xff6b6b),
];

pub fn theme_by_id(id: &str) -> Theme {
    THEMES.iter().copied().find(|t| t.id == id).unwrap_or(THEMES[1])
}

pub fn apply_accent(mut theme: Theme, accent_id: &str) -> Theme {
    if theme.skin == "win98" {
        return theme;
    }
    let accent = ACCENTS.iter().find(|a| a.0 == accent_id).copied().unwrap_or(ACCENTS[0]);
    theme.accent = if theme.id == "modern-dark" { accent.2 } else { accent.1 };
    theme.accent_text = if luminance(theme.accent) > 0.18 { 0x1a1a1a } else { 0xffffff };
    theme
}

fn luminance(color: u32) -> f64 {
    let lin = |v: f64| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let r = lin(((color >> 16) & 255) as f64 / 255.0);
    let g = lin(((color >> 8) & 255) as f64 / 255.0);
    let b = lin((color & 255) as f64 / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
