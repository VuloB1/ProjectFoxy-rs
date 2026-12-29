use crate::pixels::Pixels;

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn color_burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn color_dodge(b: f32, s: f32) -> f32 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

fn overlay(b: f32, s: f32) -> f32 {
    if b <= 0.5 {
        2.0 * b * s
    } else {
        1.0 - 2.0 * (1.0 - b) * (1.0 - s)
    }
}

fn soft_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 {
            ((16.0 * b - 12.0) * b + 4.0) * b
        } else {
            b.sqrt()
        };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

fn separable(mode: i32, b: f32, s: f32) -> f32 {
    match mode {
        1 => b.min(s),
        2 => b * s,
        3 => color_burn(b, s),
        4 => (b + s - 1.0).max(0.0),
        5 => b.max(s),
        6 => b + s - b * s,
        7 => color_dodge(b, s),
        8 => (b + s).min(1.0),
        9 => overlay(b, s),
        10 => soft_light(b, s),
        11 => overlay(s, b),
        12 => {
            if s < 0.5 {
                color_burn(b, 2.0 * s)
            } else {
                color_dodge(b, 2.0 * (s - 0.5))
            }
        }
        13 => {
            if s < 0.5 {
                b.min(2.0 * s)
            } else {
                b.max(2.0 * s - 1.0)
            }
        }
        14 => {
            if b + s >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        15 => (b - s).abs(),
        16 => b + s - 2.0 * b * s,
        17 => {
            let a8 = (clamp01(b) * 255.0).round() as i32;
            let b8 = (clamp01(s) * 255.0).round() as i32;
            (a8 ^ b8) as f32 / 255.0
        }
        _ => s,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: &mut [f32; 3]) {
    let l = lum(*c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        for i in 0..3 {
            c[i] = l + (c[i] - l) * l / (l - n);
        }
    }
    if x > 1.0 {
        for i in 0..3 {
            c[i] = l + (c[i] - l) * (1.0 - l) / (x - l);
        }
    }
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let mut out = [c[0] + d, c[1] + d, c[2] + d];
    clip_color(&mut out);
    out
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut mx = 0;
    let mut mn = 0;
    for i in 1..3 {
        if c[i] > c[mx] {
            mx = i;
        }
        if c[i] < c[mn] {
            mn = i;
        }
    }
    if mx == mn {
        return [0.0, 0.0, 0.0];
    }
    let mid = 3 - mx - mn;
    let mut out = [0.0; 3];
    out[mid] = (c[mid] - c[mn]) * s / (c[mx] - c[mn]);
    out[mx] = s;
    out[mn] = 0.0;
    out
}

pub fn blend_rgb(mode: i32, base: [f32; 3], top: [f32; 3]) -> [f32; 3] {
    match mode {
        18 => set_lum(set_sat(top, sat(base)), lum(base)),
        19 => set_lum(set_sat(base, sat(top)), lum(base)),
        20 => set_lum(top, lum(base)),
        21 => set_lum(base, lum(top)),
        _ => [
            clamp01(separable(mode, base[0], top[0])),
            clamp01(separable(mode, base[1], top[1])),
            clamp01(separable(mode, base[2], top[2])),
        ],
    }
}

pub fn blend_images(base: &Pixels, top: &Pixels, mode: f64) -> Pixels {
    let mode = mode.round().clamp(0.0, 21.0) as i32;
    if mode == 0 || base.width != top.width || base.height != top.height {
        return top.clone();
    }
    let mut out = top.clone();
    out.par_pixels(|i, px| {
        let b = [
            base.rgba[i] as f32 / 255.0,
            base.rgba[i + 1] as f32 / 255.0,
            base.rgba[i + 2] as f32 / 255.0,
        ];
        let t = [
            top.rgba[i] as f32 / 255.0,
            top.rgba[i + 1] as f32 / 255.0,
            top.rgba[i + 2] as f32 / 255.0,
        ];
        let mixed = blend_rgb(mode, b, t);
        px[0] = (mixed[0] * 255.0).round() as u8;
        px[1] = (mixed[1] * 255.0).round() as u8;
        px[2] = (mixed[2] * 255.0).round() as u8;
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiply_darkens_a_gray_pair() {
        let base = Pixels::new(2, 2, vec![180; 16]);
        let top = Pixels::new(2, 2, vec![180; 16]);
        let out = blend_images(&base, &top, 2.0);
        assert!(out.pixel(0, 0)[0] < 180);
        let screen = blend_images(&base, &top, 6.0);
        assert!(screen.pixel(0, 0)[0] > 180);
    }
}
