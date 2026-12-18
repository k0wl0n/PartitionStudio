//! The program icon, drawn in code so the build (for the .exe file's icon) and the running program
//! (for the window) use the same picture: a blue rounded square with a drive ring and a used-space arc,
//! like the mark on the About page. Shared with build.rs through `#[path]`.

/// How much of the ring the white arc covers.
const ARC_SHARE: f32 = 0.68;

/// The icon at `size`×`size` pixels as straight (non-premultiplied) RGBA, rows top to bottom.
pub fn render(size: u32) -> Vec<u8> {
    let s = size as f32;
    let center = s / 2.0;
    let margin = if size <= 24 { 0.0 } else { s * 0.03 };
    let half = s / 2.0 - margin;
    let corner = s * 0.22;
    let ring_radius = s * 0.28;
    let ring_width = (s * 0.1).max(1.6);
    let dot_radius = (s * 0.075).max(1.2);

    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - center;
            let py = y as f32 + 0.5 - center;
            let cover = |distance: f32| (0.5 - distance).clamp(0.0, 1.0);

            let square = cover(rounded_square_distance(px, py, half, corner));
            if square <= 0.0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            // Lighter blue at the top, deeper at the bottom.
            let t = (y as f32 + 0.5) / s;
            let mut color = [mix(0x3D, 0x00, t), mix(0x9B, 0x6A, t), mix(0xFF, 0xE6, t)];

            let length = (px * px + py * py).sqrt();
            let track = cover((length - ring_radius).abs() - ring_width / 2.0);
            blend_white(&mut color, track * 0.35);
            let arc = cover(arc_distance(px, py, length, ring_radius) - ring_width / 2.0);
            blend_white(&mut color, arc);
            blend_white(&mut color, cover(length - dot_radius));

            rgba.extend_from_slice(&[color[0].round() as u8, color[1].round() as u8, color[2].round() as u8, (square * 255.0).round() as u8]);
        }
    }
    rgba
}

fn mix(from: u8, to: u8, t: f32) -> f32 {
    from as f32 + (to as f32 - from as f32) * t
}

fn blend_white(color: &mut [f32; 3], amount: f32) {
    for channel in color.iter_mut() {
        *channel += (255.0 - *channel) * amount;
    }
}

/// Signed distance from a point to a rounded square centred on the origin.
fn rounded_square_distance(x: f32, y: f32, half: f32, corner: f32) -> f32 {
    let qx = x.abs() - (half - corner);
    let qy = y.abs() - (half - corner);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - corner
}

/// Distance from a point to the arc's centre line, which starts at the top and runs clockwise.
/// Past its ends the distance is to the nearer end, which gives the arc round caps.
fn arc_distance(x: f32, y: f32, length: f32, radius: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let angle = x.atan2(-y).rem_euclid(tau);
    let end = ARC_SHARE * tau;
    if angle <= end {
        return (length - radius).abs();
    }
    let end_point = (radius * end.sin(), -radius * end.cos());
    let start_point = (0.0, -radius);
    let to = |(ex, ey): (f32, f32)| ((x - ex).powi(2) + (y - ey).powi(2)).sqrt();
    to(end_point).min(to(start_point))
}
