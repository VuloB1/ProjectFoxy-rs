use crate::adjust::{apply_adjust, AdjustOp};
use crate::looks::apply_look;
use crate::pixels::Pixels;
use crate::resample::resize_with;

#[derive(Clone, Debug)]
pub enum Operation {
    Crop { x: f32, y: f32, w: f32, h: f32 },
    Resize { width: u32, height: u32, nearest: bool, enhance: bool },
    Rotate { degrees: f64 },
    SharpRotate { degrees: f64 },
    Flip { horizontal: bool, vertical: bool },
    Effect { id: String, values: Vec<f64>, mix: f64, text: String },
    Live { look_id: String, look_amount: f64, adjust: AdjustOp },
}

#[derive(Clone, Debug, Default)]
pub struct EditStack {
    ops: Vec<Operation>,
    undo_position: usize,
}

impl EditStack {
    /// Like `push`, but keeps an earlier session's live values as their own undo step.
    pub fn push_new(&mut self, op: Operation) {
        self.ops.truncate(self.undo_position);
        self.ops.push(op);
        self.undo_position = self.ops.len();
    }

    pub fn push(&mut self, op: Operation) {
        self.ops.truncate(self.undo_position);
        if let (Some(Operation::Live { .. }), Operation::Live { .. }) = (self.ops.last(), &op) {
            *self.ops.last_mut().unwrap() = op;
        } else {
            self.ops.push(op);
            self.undo_position = self.ops.len();
        }
        self.undo_position = self.ops.len();
    }

    pub fn undo(&mut self) -> bool {
        if self.undo_position == 0 {
            return false;
        }
        self.undo_position -= 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.undo_position >= self.ops.len() {
            return false;
        }
        self.undo_position += 1;
        true
    }

    pub fn can_undo(&self) -> bool {
        self.undo_position > 0
    }

    pub fn can_redo(&self) -> bool {
        self.undo_position < self.ops.len()
    }

    pub fn clear(&mut self) {
        self.ops.clear();
        self.undo_position = 0;
    }

    pub fn live(&self) -> (String, f64, AdjustOp) {
        for op in self.ops[..self.undo_position].iter().rev() {
            if let Operation::Live { look_id, look_amount, adjust } = op {
                return (look_id.clone(), *look_amount, adjust.clone());
            }
        }
        (String::new(), 1.0, AdjustOp::default())
    }

    pub fn bake_structural(&self, source: &Pixels) -> Pixels {
        bake_operations(source, &self.ops[..self.undo_position])
    }

    pub fn render(&self, source: &Pixels) -> Pixels {
        let structural = self.bake_structural(source);
        let (look, amount, adjust) = self.live();
        render_live(&structural, &look, amount, &adjust)
    }

    pub fn recipe_key(&self) -> String {
        format!("{:?}", &self.ops[..self.undo_position])
    }

    pub fn structural_key(&self) -> String {
        let ops: Vec<_> = self.ops[..self.undo_position].iter().filter(|op| !matches!(op, Operation::Live { .. })).collect();
        format!("{ops:?}")
    }

    pub fn has_structural(&self) -> bool {
        self.ops[..self.undo_position].iter().any(|op| !matches!(op, Operation::Live { .. }))
    }

    /// Bakes onto a reduced copy; sizes in the recipe are scaled by `k`.
    pub fn bake_scaled(&self, source: &Pixels, k: f64) -> Pixels {
        let mut img = source.clone();
        for op in &self.ops[..self.undo_position] {
            img = match op {
                Operation::Live { .. } => continue,
                Operation::Resize { width, height, nearest, enhance } if k < 1.0 => {
                    resize_with(&img, ((*width as f64 * k).round() as u32).max(1), ((*height as f64 * k).round() as u32).max(1), *nearest, *enhance)
                }
                _ => apply_operation(&img, op),
            };
        }
        img
    }

    pub fn has_resize(&self) -> bool {
        self.ops[..self.undo_position]
            .iter()
            .any(|op| matches!(op, Operation::Resize { .. }))
    }
}

pub fn bake_operations(source: &Pixels, ops: &[Operation]) -> Pixels {
    let mut img = source.clone();
    for op in ops {
        img = apply_operation(&img, op);
    }
    img
}

pub fn apply_operation(source: &Pixels, op: &Operation) -> Pixels {
    match op {
        Operation::Crop { x, y, w, h } => source.crop_norm(*x, *y, *w, *h),
        Operation::Resize { width, height, nearest, enhance } => resize_with(source, *width, *height, *nearest, *enhance),
        Operation::Rotate { degrees } => {
            let turn = ((*degrees % 360.0) + 360.0) % 360.0;
            if (turn - 90.0).abs() < 1e-6 {
                source.rotate90_cw()
            } else if (turn - 180.0).abs() < 1e-6 {
                source.apply_orientation(3)
            } else if (turn - 270.0).abs() < 1e-6 {
                source.rotate90_ccw()
            } else if turn.abs() < 1e-6 {
                source.clone()
            } else {
                source.rotate_degrees(*degrees, false)
            }
        }
        Operation::SharpRotate { degrees } => source.rotate_degrees(*degrees, true),
        Operation::Flip { horizontal, vertical } => {
            let mut img = source.clone();
            if *horizontal {
                img = img.flip_h();
            }
            if *vertical {
                img = img.flip_v();
            }
            img
        }
        Operation::Effect { id, values, mix, text } => crate::effects::apply_effect_text(source, id, values, *mix, text),
        Operation::Live { .. } => source.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straighten_expands_the_canvas() {
        let src = Pixels::new(20, 10, vec![255; 20 * 10 * 4]);
        let out = apply_operation(&src, &Operation::Rotate { degrees: 15.0 });
        assert!(out.width > 20 || out.height > 10);
        assert_eq!(out.rgba.len(), out.width as usize * out.height as usize * 4);
    }
}

pub fn render_live(structural: &Pixels, look_id: &str, look_amount: f64, adjust: &AdjustOp) -> Pixels {
    let looked = if look_id.is_empty() {
        structural.clone()
    } else {
        apply_look(structural, look_id, look_amount)
    };
    apply_adjust(&looked, adjust)
}
