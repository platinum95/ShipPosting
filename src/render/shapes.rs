//! Shapes that `embedded-graphics` doesn't have.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

use crate::frame::Frame;

/// A position on the frame, in pixels, that needn't be a whole number.
pub type Spot = (f64, f64);

/// Calls `run(y, from_x, to_x)` for each row of pixels inside a polygon, where
/// `to_x` is just past the end. Rings inside other rings are holes.
pub fn polygon_rows(rings: &[Vec<Spot>], size: Size, mut run: impl FnMut(i32, i32, i32)) {
    // Where each row's centre line crosses an edge.
    let mut crossings = vec![Vec::new(); size.height as usize];
    for ring in rings {
        for (i, &(ax, ay)) in ring.iter().enumerate() {
            let (bx, by) = ring[(i + 1) % ring.len()];
            // The rows whose centres are between the two ends.
            let row = |y: f64| (y - 0.5).ceil().clamp(0.0, f64::from(size.height)) as usize;
            let rows = row(ay.min(by))..row(ay.max(by));
            for (y, crossings) in rows.clone().zip(&mut crossings[rows]) {
                let part = (y as f64 + 0.5 - ay) / (by - ay);
                crossings.push(ax + part * (bx - ax));
            }
        }
    }
    for (y, row) in crossings.iter_mut().enumerate() {
        row.sort_by(f64::total_cmp);
        for [from, to] in row.as_chunks::<2>().0 {
            let column = |x: f64| (x - 0.5).ceil().clamp(0.0, f64::from(size.width)) as i32;
            let (from, to) = (column(*from), column(*to));
            if from < to {
                run(y as i32, from, to);
            }
        }
    }
}

pub fn fill_polygon(frame: &mut Frame, points: Vec<Spot>, colour: BinaryColor) {
    let size = frame.size();
    polygon_rows(&[points], size, |y, from, to| {
        fill(
            frame,
            Rectangle::new(Point::new(from, y), Size::new((to - from) as u32, 1)),
            colour,
        );
    });
}

pub fn fill(frame: &mut Frame, area: Rectangle, colour: BinaryColor) {
    let Ok(()) = area
        .into_styled(PrimitiveStyle::with_fill(colour))
        .draw(frame);
}

/// In ink.
pub fn fill_rect(frame: &mut Frame, x: i32, y: i32, width: i32, height: i32) {
    let size = Size::new(width.max(0) as u32, height.max(0) as u32);
    fill(
        frame,
        Rectangle::new(Point::new(x, y), size),
        BinaryColor::On,
    );
}

/// A ship from the front, on waves. 46 x 48 pixels.
pub fn ship_icon(frame: &mut Frame, at: Point) {
    let mut polygon = |points: &[(i32, i32)], colour| {
        let spot = |&(x, y): &(i32, i32)| (f64::from(at.x + x), f64::from(at.y + y));
        fill_polygon(frame, points.iter().map(spot).collect(), colour);
    };
    let (ink, paper) = (BinaryColor::On, BinaryColor::Off);
    // Funnel, bridge and its windows.
    polygon(&[(18, 0), (28, 0), (28, 8), (18, 8)], ink);
    polygon(&[(10, 6), (36, 6), (36, 22), (10, 22)], ink);
    polygon(&[(14, 10), (21, 10), (21, 16), (14, 16)], paper);
    polygon(&[(25, 10), (32, 10), (32, 16), (25, 16)], paper);
    // Hull, with a gap above it and a line down the bow.
    polygon(&[(23, 15), (46, 22), (38, 42), (8, 42), (0, 22)], paper);
    polygon(&[(23, 18), (44, 24), (37, 40), (9, 40), (2, 24)], ink);
    polygon(&[(22, 22), (24, 22), (24, 40), (22, 40)], paper);
    // Waves.
    for x in 0..46 {
        let height = [0, 0, 1, 2, 3, 3, 3, 2, 1, 0][x as usize % 10];
        fill_rect(frame, at.x + x, at.y + 42 + height, 1, 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(from: f64, to: f64) -> Vec<Spot> {
        vec![(from, from), (to, from), (to, to), (from, to)]
    }

    #[test]
    fn fills_polygons_with_holes_and_clips_them() {
        let mut rows = Vec::new();
        let rings = [square(-5.0, 6.0), square(2.0, 4.0)];
        polygon_rows(&rings, Size::new(5, 4), |y, from, to| {
            rows.push((y, from, to))
        });
        let expected = [
            (0, 0, 5),
            (1, 0, 5),
            (2, 0, 2),
            (2, 4, 5),
            (3, 0, 2),
            (3, 4, 5),
        ];
        assert_eq!(rows, expected);
    }
}
