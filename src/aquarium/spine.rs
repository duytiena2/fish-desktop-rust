//! 3D depth-scale mapping, underwater haze, 3D yaw U-turn steering, and FABRIK spine kinematics.

use std::f32::consts::{PI, TAU};

use super::entities::{Rgb, TANK_DEPTH_PX};
use crate::species::FishSpecies;

/// Map continuous 3D depth `z` in `[0.0, 1.0]` to one of 5 smooth font-scale planes `0..=4`.
#[inline]
pub(super) fn z_to_scale_idx(z: f32) -> usize {
    ((z.clamp(0.0, 0.999)) * 5.0) as usize
}

/// Continuously blend color toward deep underwater haze based on 3D depth `z` (`0.0 = far, 1.0 = near`).
#[inline]
pub(super) fn apply_depth_haze_z(rgb: Rgb, haze: Rgb, z: f32) -> Rgb {
    let fog = (1.0 - z.clamp(0.0, 1.0)).powf(1.45) * 0.54;
    if fog <= 0.01 {
        return rgb;
    }
    let inv = 1.0 - fog;
    (
        ((rgb.0 as f32) * inv + (haze.0 as f32) * fog) as u8,
        ((rgb.1 as f32) * inv + (haze.1 as f32) * fog) as u8,
        ((rgb.2 as f32) * inv + (haze.2 as f32) * fog) as u8,
    )
}

/// Estimate real pixel body length of a fish at depth `z` so 3D spine segments match glyph width.
#[inline]
pub(super) fn fish_body_length_px(species: FishSpecies, z: f32) -> f32 {
    let approx_cw = 6.2 + z.clamp(0.0, 1.0) * 6.8;
    let spans = species.approx_char_width().saturating_sub(1).max(2) as f32;
    spans * approx_cw
}

/// Initialize a straight trailing spine chain extending behind `(x, y, z)` along `dir` (`+1.0` or `-1.0`).
#[inline]
pub(super) fn init_straight_spine<const N: usize>(
    x: f32,
    y: f32,
    z: f32,
    dir: f32,
    body_len_px: f32,
) -> ([f32; N], [f32; N], [f32; N]) {
    let seg_len = body_len_px / ((N.saturating_sub(1)).max(1) as f32);
    let mut sx = [x; N];
    for (k, slot) in sx.iter_mut().enumerate().skip(1) {
        *slot = x - dir * seg_len * (k as f32);
    }
    (sx, [y; N], [z; N])
}

/// Translate every joint of a spine chain by `(dx, dy)` (used when clamping entities on monitor resize).
#[inline]
pub(super) fn shift_spine(sx: &mut [f32], sy: &mut [f32], dx: f32, dy: f32) {
    for v in sx.iter_mut() {
        *v += dx;
    }
    for v in sy.iter_mut() {
        *v += dy;
    }
}

/// Rotate 3D `yaw` smoothly toward `target_yaw`; when reversing ~180°, bias the arc deeper if near
/// the front glass (`z > 0.5`) or closer if in the back (`z <= 0.5`) to form a true 3D U-turn.
#[inline]
pub(super) fn step_yaw_3d(current: f32, target: f32, z: f32, max_step: f32) -> f32 {
    let mut diff = (target - current + PI).rem_euclid(TAU) - PI;
    if diff.abs() > 2.65 {
        let preferred_sign = if z > 0.5 { -1.0 } else { 1.0 };
        let away_dir = if current.cos() >= 0.0 {
            preferred_sign
        } else {
            -preferred_sign
        };
        diff = away_dir * diff.abs();
    }
    let next = if diff.abs() <= max_step {
        target
    } else {
        current + diff.signum() * max_step
    };
    (next + PI).rem_euclid(TAU) - PI
}

/// True 3D distance-constrained spine solver (Follow-the-Leader FABRIK pass in `(X, Y, Z)`).
#[allow(clippy::too_many_arguments)]
pub(super) fn update_spine_3d(
    sx: &mut [f32],
    sy: &mut [f32],
    sz: &mut [f32],
    head_x: f32,
    head_y: f32,
    head_z: f32,
    head_yaw: f32,
    body_len_px: f32,
) {
    let n = sx.len();
    if n < 2 {
        return;
    }
    let seg_len = (body_len_px / ((n - 1) as f32)).max(2.0);
    let back_x = -head_yaw.cos();
    let back_z = -head_yaw.sin();

    sx[0] = head_x;
    sy[0] = head_y;
    sz[0] = head_z;

    for k in 1..n {
        let mut dx = sx[k] - sx[k - 1];
        let mut dy = sy[k] - sy[k - 1];
        let mut dz_px = (sz[k] - sz[k - 1]) * TANK_DEPTH_PX;

        if k == 1 {
            dx = dx * 0.72 + back_x * seg_len * 0.28;
            dz_px = dz_px * 0.72 + back_z * seg_len * 0.28;
        }
        dy *= 0.88;

        let dist = (dx * dx + dy * dy + dz_px * dz_px).sqrt();
        if dist > 0.001 {
            let inv = seg_len / dist;
            sx[k] = sx[k - 1] + dx * inv;
            sy[k] = sy[k - 1] + dy * inv;
            sz[k] = (sz[k - 1] + (dz_px * inv) / TANK_DEPTH_PX).clamp(0.02, 0.98);
        } else {
            sx[k] = sx[k - 1] + back_x * seg_len;
            sy[k] = sy[k - 1];
            sz[k] = (sz[k - 1] + (back_z * seg_len) / TANK_DEPTH_PX).clamp(0.02, 0.98);
        }
    }
}

/// Sample 3D spine point `(x, y, z)` and normalized `(tx, tz)` horizontal tangent at `s in [0, 1]`.
#[inline]
pub(super) fn sample_spine_3d(
    sx: &[f32],
    sy: &[f32],
    sz: &[f32],
    s: f32,
) -> (f32, f32, f32, f32, f32) {
    let n = sx.len();
    if n < 2 {
        return (sx[0], sy[0], sz[0], 1.0, 0.0);
    }
    let scaled = s.clamp(0.0, 1.0) * ((n - 1) as f32);
    let idx = (scaled as usize).min(n - 2);
    let frac = scaled - (idx as f32);

    let px = sx[idx] + (sx[idx + 1] - sx[idx]) * frac;
    let py = sy[idx] + (sy[idx + 1] - sy[idx]) * frac;
    let pz = sz[idx] + (sz[idx + 1] - sz[idx]) * frac;

    let tx_raw = sx[idx] - sx[idx + 1];
    let tz_raw = (sz[idx] - sz[idx + 1]) * TANK_DEPTH_PX;
    let tlen = (tx_raw * tx_raw + tz_raw * tz_raw).sqrt();
    let (tx, tz) = if tlen > 0.001 {
        (tx_raw / tlen, tz_raw / tlen)
    } else {
        (1.0, 0.0)
    };
    (px, py, pz, tx, tz)
}
