//! Procedural RGBA icon renderer shared by the app window and system tray.

/// Renders a crisp `size x size` RGBA8 VoxLink icon matching the app's dark palette.
pub fn build_icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let pad = s * 0.06;
    let corner_r = s * 0.22;
    let border_w = (s * 0.055).max(1.2);

    let half_w = s * 0.5 - pad;
    let cx = s * 0.5;
    let cy = s * 0.5;

    let bar_w = (s * 0.13).max(2.0);
    let bar_r = bar_w * 0.5;
    let gap = s * 0.08;

    let bars = [
        (cx - bar_w - gap, s * 0.30, [88u8, 101, 242]),
        (cx, s * 0.50, [34u8, 197, 94]),
        (cx + bar_w + gap, s * 0.34, [88u8, 101, 242]),
    ];

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            // Signed distance to rounded rectangle centered at (cx, cy)
            let dx = (px - cx).abs() - (half_w - corner_r);
            let dy = (py - cy).abs() - (half_w - corner_r);
            let out_dist = (dx.max(0.0).hypot(dy.max(0.0))) + dx.max(dy).min(0.0) - corner_r;

            let idx = ((y * size + x) * 4) as usize;
            if out_dist > 0.75 {
                continue; // transparent outside rounded square
            }

            let mut color = if out_dist >= -border_w {
                [88u8, 101, 242, 255] // blurple border
            } else {
                [17u8, 19, 24, 255] // dark background
            };

            // Anti-aliased outer edge alpha
            if out_dist > -0.75 {
                let cov = (0.75 - out_dist) / 1.5;
                color[3] = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
            }

            // Draw the 3 rounded vertical voice bars
            for &(bx, bh, bcol) in &bars {
                let half_h = (bh * 0.5 - bar_r).max(0.0);
                let qx = (px - bx).abs();
                let qy = (py - cy).abs() - half_h;
                let dist = qx.hypot(qy.max(0.0)) - bar_r;
                if dist <= 0.5 {
                    let cov = if dist <= -0.5 { 1.0 } else { 0.5 - dist };
                    let a = cov.clamp(0.0, 1.0);
                    color[0] = ((1.0 - a) * color[0] as f32 + a * bcol[0] as f32).round() as u8;
                    color[1] = ((1.0 - a) * color[1] as f32 + a * bcol[1] as f32).round() as u8;
                    color[2] = ((1.0 - a) * color[2] as f32 + a * bcol[2] as f32).round() as u8;
                }
            }

            rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }

    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_rgba_has_expected_dimensions_and_alpha() {
        let data = build_icon_rgba(32);
        assert_eq!(data.len(), 32 * 32 * 4);
        assert!(data.chunks_exact(4).any(|px| px[3] == 255));
        assert_eq!(data[3], 0); // corner is transparent
    }
}
