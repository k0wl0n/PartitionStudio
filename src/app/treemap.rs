//! Squarified treemap layout: nested rectangles whose areas follow sizes.

use eframe::egui::{Pos2, Rect, Vec2};

/// Splits `rect` into one rectangle per size (largest first works best), keeping them close to square.
/// Returns (index into `sizes`, rectangle); zero sizes are left out.
pub fn squarify(sizes: &[u64], rect: Rect) -> Vec<(usize, Rect)> {
    let total: f64 = sizes.iter().map(|&s| s as f64).sum();
    if total <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Vec::new();
    }
    let scale = (rect.width() as f64 * rect.height() as f64) / total;
    let items: Vec<(usize, f64)> = sizes
        .iter()
        .enumerate()
        .filter(|(_, &s)| s > 0)
        .map(|(i, &s)| (i, s as f64 * scale))
        .collect();

    let mut out = Vec::with_capacity(items.len());
    let mut free = rect;
    let mut start = 0;
    while start < items.len() {
        let short = free.width().min(free.height()).max(1.0) as f64;
        let mut end = start + 1;
        let mut best = worst(&items[start..end], short);
        while end < items.len() {
            let candidate = worst(&items[start..=end], short);
            if candidate > best {
                break;
            }
            best = candidate;
            end += 1;
        }
        let row = &items[start..end];
        let row_area: f64 = row.iter().map(|(_, a)| a).sum();
        let last_row = end == items.len();
        if free.width() >= free.height() {
            // A column on the left.
            let column = if last_row { free.width() } else { (row_area / free.height() as f64) as f32 };
            let mut y = free.top();
            for (k, (index, area)) in row.iter().enumerate() {
                let h = if k + 1 == row.len() { free.bottom() - y } else { (*area / column as f64) as f32 };
                out.push((*index, Rect::from_min_size(Pos2::new(free.left(), y), Vec2::new(column, h))));
                y += h;
            }
            free.min.x += column;
        } else {
            // A row along the top.
            let height = if last_row { free.height() } else { (row_area / free.width() as f64) as f32 };
            let mut x = free.left();
            for (k, (index, area)) in row.iter().enumerate() {
                let w = if k + 1 == row.len() { free.right() - x } else { (*area / height as f64) as f32 };
                out.push((*index, Rect::from_min_size(Pos2::new(x, free.top()), Vec2::new(w, height))));
                x += w;
            }
            free.min.y += height;
        }
        start = end;
    }
    out
}

/// The worst aspect ratio in a row laid along a side of length `side`.
fn worst(row: &[(usize, f64)], side: f64) -> f64 {
    let sum: f64 = row.iter().map(|(_, a)| a).sum();
    let max = row.iter().map(|(_, a)| *a).fold(0.0, f64::max);
    let min = row.iter().map(|(_, a)| *a).fold(f64::INFINITY, f64::min);
    if sum <= 0.0 || min <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = sum * sum;
    let w2 = side * side;
    (w2 * max / s2).max(s2 / (w2 * min))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_follow_sizes_and_fill_the_space() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 400.0));
        let sizes = [600, 300, 100, 0, 200];
        let boxes = squarify(&sizes, rect);
        assert_eq!(boxes.len(), 4);
        let total: f32 = boxes.iter().map(|(_, r)| r.area()).sum();
        assert!((total - rect.area()).abs() < 1.0);
        let first = boxes.iter().find(|(i, _)| *i == 0).unwrap().1.area();
        assert!((first / rect.area() - 0.5).abs() < 0.01);
        for (_, r) in &boxes {
            assert!(rect.expand(0.5).contains_rect(*r));
        }
    }
}
