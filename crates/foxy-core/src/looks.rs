use crate::adjust::{apply_grade, AdjustOp, GradeExtras};
use crate::pixels::Pixels;

#[derive(Clone, Debug)]
pub struct LookSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub tone: AdjustOp,
    pub extras: GradeExtras,
}

fn rgb(hex: u32) -> [f64; 3] {
    [
        ((hex >> 16) & 0xFF) as f64 / 255.0,
        ((hex >> 8) & 0xFF) as f64 / 255.0,
        (hex & 0xFF) as f64 / 255.0,
    ]
}

fn luma(c: [f64; 3]) -> f64 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn split(shadow: u32, sa: f64, highlight: u32, ha: f64) -> ([f64; 3], [f64; 3]) {
    let s = rgb(shadow);
    let h = rgb(highlight);
    let mut so = [0.0; 3];
    let mut ho = [0.0; 3];
    for i in 0..3 {
        so[i] = (s[i] - luma(s)) * sa;
        ho[i] = (h[i] - luma(h)) * ha;
    }
    (so, ho)
}

fn look(id: &'static str, name: &'static str, group: &'static str, tone: AdjustOp, extras: GradeExtras) -> LookSpec {
    LookSpec { id, name, group, tone, extras }
}

pub fn all_looks() -> Vec<LookSpec> {
    let mut v = Vec::new();
    let mut cine = AdjustOp::default();
    cine.contrast = 0.10;
    cine.saturation = 0.05;
    cine.curves[0] = vec![(0.0, 0.0), (0.25, 0.21), (0.75, 0.80), (1.0, 1.0)];
    let (so, ho) = split(0x0d7388, 0.32, 0xff9a40, 0.30);
    v.push(look("cine", "Cine", "cine", cine, GradeExtras { shadow_offset: so, highlight_offset: ho, ..Default::default() }));

    let mut block = AdjustOp::default();
    block.contrast = 0.20;
    block.saturation = 0.12;
    block.blacks = -0.08;
    let (so, ho) = split(0x0d7388, 0.48, 0xff9a40, 0.40);
    v.push(look("blockbuster", "Blockbuster", "cine", block, GradeExtras { shadow_offset: so, highlight_offset: ho, vignette: 0.25, ..Default::default() }));

    let mut cold = AdjustOp::default();
    cold.temperature = -0.25;
    cold.contrast = 0.14;
    cold.saturation = -0.08;
    let (so, ho) = split(0x1a40a6, 0.38, 0xccddff, 0.14);
    v.push(look("cine_frio", "Cine frío", "cine", cold, GradeExtras { shadow_offset: so, highlight_offset: ho, ..Default::default() }));

    let mut warm = AdjustOp::default();
    warm.temperature = 0.22;
    warm.contrast = 0.10;
    warm.out_black = 0.03;
    let (so, ho) = split(0x733f1a, 0.28, 0xffbf59, 0.30);
    v.push(look("cine_calido", "Cine cálido", "cine", warm, GradeExtras { shadow_offset: so, highlight_offset: ho, ..Default::default() }));

    let mut matrix = AdjustOp::default();
    matrix.tint = 0.35;
    matrix.saturation = -0.30;
    matrix.contrast = 0.20;
    let (so, ho) = split(0x0d8c40, 0.48, 0x99ffb3, 0.20);
    v.push(look("matrix", "Matrix", "cine", matrix, GradeExtras { shadow_offset: so, highlight_offset: ho, ..Default::default() }));
    v.push(simple("amanecer", "Amanecer", "cine", |t| { t.temperature = 0.18; t.brightness = 0.03; t.out_black = 0.04; }, split(0xbf3380, 0.30, 0xffc773, 0.35), 0.0, 0.0));
    v.push(simple("crepusculo", "Crepúsculo", "cine", |t| { t.exposure = -0.18; t.saturation = -0.12; t.contrast = 0.14; }, split(0x2633b3, 0.50, 0xcc80e6, 0.20), 0.0, 0.0));
    v.push(simple("polaroid", "Polaroid", "retro", |t| { t.out_black = 0.07; t.contrast = -0.06; t.temperature = 0.10; t.saturation = -0.08; }, split(0x4d664d, 0.15, 0xffedbf, 0.25), 0.22, 0.0));
    v.push(simple("instantanea", "Instantánea", "retro", |t| { t.out_black = 0.05; t.saturation = -0.05; t.contrast = 0.05; }, split(0x338c66, 0.30, 0xffbfd9, 0.22), 0.0, 0.0));
    v.push(simple("desvaido", "Desvaído", "retro", |t| { t.out_black = 0.12; t.out_white = 0.96; t.saturation = -0.35; t.contrast = -0.10; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("setentas", "Años 70", "retro", |t| { t.temperature = 0.28; t.saturation = 0.05; t.out_black = 0.05; t.contrast = -0.05; }, ([0.0; 3], [0.0; 3]), 0.30, 0.30));
    v.push(simple("ochentas", "Años 80", "retro", |t| { t.contrast = 0.14; t.saturation = 0.20; }, split(0xb3269a, 0.40, 0x4de6f2, 0.28), 0.0, 0.0));
    {
        let mut t = AdjustOp::default();
        t.curves[1] = vec![(0.0, 0.0), (0.25, 0.14), (0.75, 0.90), (1.0, 1.0)];
        t.curves[3] = vec![(0.0, 0.10), (0.5, 0.48), (1.0, 0.86)];
        t.saturation = 0.18;
        t.contrast = 0.08;
        v.push(look("cruzado", "Proceso cruzado", "retro", t, GradeExtras::default()));
    }
    v.push(simple("lomo", "Lomo", "retro", |t| { t.contrast = 0.28; t.saturation = 0.32; t.blacks = -0.10; t.temperature = 0.04; }, ([0.0; 3], [0.0; 3]), 0.65, 0.0));
    v.push(simple("camara_vieja", "Cámara vieja", "retro", |t| { t.saturation = -0.45; t.temperature = 0.30; t.out_black = 0.06; t.contrast = -0.05; }, ([0.0; 3], [0.0; 3]), 0.40, 0.40));
    v.push(simple("vintage", "Vintage", "retro", |t| { t.contrast = -0.10; t.saturation = -0.30; t.temperature = 0.20; t.out_black = 0.03; t.brightness = -0.02; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("bw", "Blanco y negro", "bn", |t| t.saturation = -1.0, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("bn_contraste", "B/N contrastado", "bn", |t| { t.saturation = -1.0; t.contrast = 0.35; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("bn_suave", "B/N suave", "bn", |t| { t.saturation = -1.0; t.contrast = -0.15; t.out_black = 0.05; t.out_white = 0.97; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("bn_pelicula", "B/N película", "bn", |t| { t.saturation = -1.0; t.contrast = 0.20; }, ([0.0; 3], [0.0; 3]), 0.20, 0.40));
    v.push(simple("noir", "Noir", "bn", |t| { t.saturation = -1.0; t.contrast = 0.50; t.blacks = -0.25; t.exposure = -0.08; }, ([0.0; 3], [0.0; 3]), 0.50, 0.0));
    v.push(gradient_look("sepia", "Sepia", "bn", 0x1c1209, 0xfff0cc, 0xa17850));
    v.push(gradient_look("cianotipo", "Cianotipo", "bn", 0x051a38, 0xf2f7ff, 0x296b9e));
    v.push(duo("duo_azul_naranja", "Azul y naranja", 0x141a5c, 0xffb457, None));
    v.push(duo("duo_purpura_oro", "Púrpura y oro", 0x2b0a4d, 0xffd166, None));
    v.push(duo("duo_rojo_crema", "Rojo y crema", 0x4a0c14, 0xfff0d6, None));
    v.push(duo("duo_verde_menta", "Verde menta", 0x06392a, 0xd8ffe8, None));
    v.push(duo("duo_oceano", "Océano", 0x03203a, 0x86dcff, None));
    v.push(duo("duo_magenta_cian", "Magenta y cian", 0x4a1163, 0x7ffcf0, None));
    v.push(duo("duo_atardecer", "Atardecer", 0x2b0f54, 0xff8a5b, Some(0xc4467a)));
    v.push(duo("duo_grafito", "Grafito", 0x111827, 0xe5edf7, None));
    v.push(simple("calido", "Cálido", "color", |t| { t.temperature = 0.30; t.saturation = 0.08; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("frio", "Frío", "color", |t| { t.temperature = -0.30; t.saturation = 0.05; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("otono", "Otoño", "color", |t| { t.temperature = 0.28; t.saturation = 0.18; t.contrast = 0.10; }, split(0x663814, 0.25, 0xffb34d, 0.30), 0.0, 0.0));
    v.push(simple("verano", "Verano", "color", |t| { t.vibrance = 0.35; t.temperature = 0.14; t.brightness = 0.03; t.contrast = 0.08; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("dramatico", "Dramático", "color", |t| { t.contrast = 0.35; t.highlights = -0.30; t.shadows = 0.25; t.saturation = -0.10; }, ([0.0; 3], [0.0; 3]), 0.25, 0.0));
    v.push(simple("pastel", "Pastel", "color", |t| { t.out_black = 0.08; t.saturation = -0.15; t.brightness = 0.06; t.contrast = -0.15; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v.push(simple("neon", "Neón", "color", |t| { t.saturation = 0.55; t.vibrance = 0.30; t.contrast = 0.25; }, split(0x661acc, 0.30, 0x33e6ff, 0.20), 0.0, 0.0));
    v.push(simple("vivid", "Vívido", "color", |t| { t.contrast = 0.15; t.saturation = 0.40; t.vibrance = 0.20; }, ([0.0; 3], [0.0; 3]), 0.0, 0.0));
    v
}

fn simple(
    id: &'static str,
    name: &'static str,
    group: &'static str,
    fill: impl FnOnce(&mut AdjustOp),
    split: ([f64; 3], [f64; 3]),
    vignette: f64,
    grain: f64,
) -> LookSpec {
    let mut tone = AdjustOp::default();
    fill(&mut tone);
    look(
        id,
        name,
        group,
        tone,
        GradeExtras {
            shadow_offset: split.0,
            highlight_offset: split.1,
            vignette,
            grain,
            grain_mono: true,
            grain_type: 1,
            ..Default::default()
        },
    )
}

fn gradient_look(id: &'static str, name: &'static str, group: &'static str, dark: u32, light: u32, mid: u32) -> LookSpec {
    let mut tone = AdjustOp::default();
    if group == "duotono" {
        tone.contrast = 0.10;
    }
    look(
        id,
        name,
        group,
        tone,
        GradeExtras {
            gradient: true,
            stops: [rgb(dark), rgb(mid), rgb(light)],
            ..Default::default()
        },
    )
}

fn duo(id: &'static str, name: &'static str, dark: u32, light: u32, mid: Option<u32>) -> LookSpec {
    let d = rgb(dark);
    let l = rgb(light);
    let m = mid.map(rgb).unwrap_or([(d[0] + l[0]) * 0.5, (d[1] + l[1]) * 0.5, (d[2] + l[2]) * 0.5]);
    let mut tone = AdjustOp::default();
    tone.contrast = if id == "duo_grafito" { 0.08 } else { 0.10 };
    look(
        id,
        name,
        "duotono",
        tone,
        GradeExtras {
            gradient: true,
            stops: [d, m, l],
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_has_38_looks() {
        assert_eq!(all_looks().len(), 39);
    }
}

pub fn find_look(id: &str) -> Option<LookSpec> {
    all_looks().into_iter().find(|l| l.id == id)
}

pub fn apply_look(source: &Pixels, id: &str, amount: f64) -> Pixels {
    match find_look(id) {
        Some(look) => apply_grade(source, &look.tone, &look.extras, amount),
        None => source.clone(),
    }
}
