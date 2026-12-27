//! The latest ship to enter the geofence.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Polyline, PrimitiveStyle, Rectangle};

use super::shapes::fill_rect;
use super::text::{
    BIG_25, BIG_30, BIG_35, BOLD_12, BOLD_14, BOLD_18, BOLD_24, REGULAR_18, Side, fit,
};
use super::{CENTRE, HEADER_BOTTOM, LEFT, RIGHT, Snapshot, format_age, header, shiptype};
use crate::frame::Frame;
use crate::tracker::Ship;

const BOX_TOP: i32 = HEADER_BOTTOM + 18;
const BOX_HEIGHT: i32 = 260;
/// The space for the hull, inside the box and clear of the dimension lines.
const HULL_LEFT: i32 = LEFT + 102;
const HULL_WIDTH: i32 = RIGHT - 24 - HULL_LEFT;
const HULL_TOP: i32 = BOX_TOP + 24;
const HULL_HEIGHT: i32 = BOX_HEIGHT - 24 - 66;
/// Typical length divided by beam, for when we know only one of them.
const USUAL_RATIO: f64 = 6.0;

const NAME_Y: i32 = BOX_TOP + BOX_HEIGHT + 56;
const ROWS_TOP: i32 = NAME_Y + 48;
const ROW_HEIGHT: i32 = 66;

pub fn draw(snapshot: &Snapshot) -> Frame {
    let mut frame = Frame::new();
    header(&mut frame, "Latest arrival", snapshot.utc);
    let Some(ship) = snapshot.entered else {
        let at = Point::new(CENTRE, 390);
        BOLD_24.draw(&mut frame, "Waiting for a ship", at, Side::Middle);
        let text = "The next one to pass will appear here";
        REGULAR_18.draw(&mut frame, text, at + Point::new(0, 40), Side::Middle);
        return frame;
    };

    let outline = Rectangle::new(
        Point::new(LEFT, BOX_TOP),
        Size::new((RIGHT - LEFT) as u32, BOX_HEIGHT as u32),
    );
    let Ok(()) = outline
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 2))
        .draw(&mut frame);
    blueprint(&mut frame, ship);

    let fonts = [&BIG_35, &BIG_30, &BIG_25, &BOLD_18, &BOLD_14];
    let (font, name) = fit(&fonts, &ship.label(), RIGHT - LEFT);
    font.draw(&mut frame, &name, Point::new(CENTRE, NAME_Y), Side::Middle);
    let heard = format!("Last heard {}", format_age(ship.age(snapshot.now)));
    let at = Point::new(CENTRE, NAME_Y + 32);
    REGULAR_18.draw(&mut frame, &heard, at, Side::Middle);

    let report = &ship.report;
    let kind = report.shiptype.and_then(|number| {
        let hazard = if shiptype::is_hazardous(number) {
            ", hazardous"
        } else {
            ""
        };
        Some(format!("{}{hazard}", shiptype::describe(number)?))
    });
    let rows = [
        ("MMSI", Some(format!("{:09}", ship.mmsi()))),
        ("Callsign", report.callsign.clone()),
        ("Type", kind),
        ("Destination", report.destination.clone()),
        (
            "Speed",
            report.speed.map(|knots| format!("{knots:.1} knots")),
        ),
    ];
    for ((label, value), row) in rows.into_iter().zip(1..) {
        let bottom = ROWS_TOP + row * ROW_HEIGHT;
        let y = bottom - 20;
        REGULAR_18.draw(&mut frame, label, Point::new(LEFT, y), Side::Left);
        let space = RIGHT - LEFT - REGULAR_18.width(label) - 16;
        let value = value.unwrap_or_else(|| "Unknown".into());
        let (font, value) = fit(&[&BOLD_18, &BOLD_14, &BOLD_12], &value, space);
        font.draw(&mut frame, &value, Point::new(RIGHT, y), Side::Right);
        if row < 5 {
            fill_rect(&mut frame, LEFT, bottom - 1, RIGHT - LEFT, 1);
        }
    }
    frame
}

/// The hull from above, to scale, pointing right. Port is at the top.
fn blueprint(frame: &mut Frame, ship: &Ship) {
    let (length, beam) = (ship.length().map(f64::from), ship.beam().map(f64::from));
    let (real_length, real_beam) = match (length, beam) {
        (Some(length), Some(beam)) => (length, beam),
        (Some(length), None) => (length, length / USUAL_RATIO),
        (None, Some(beam)) => (beam * USUAL_RATIO, beam),
        (None, None) => (3.0, 1.0),
    };
    // One scale for both, so that the proportions are true.
    let scale = (f64::from(HULL_WIDTH) / real_length).min(f64::from(HULL_HEIGHT) / real_beam);
    // A very odd size still has to be visible.
    let pixels = |metres: f64| ((metres * scale).round() as i32).max(4);
    let (width, height) = (pixels(real_length), pixels(real_beam));
    let left = HULL_LEFT + (HULL_WIDTH - width) / 2;
    let top = HULL_TOP + (HULL_HEIGHT - height) / 2;
    let (right, bottom) = (left + width, top + height);

    let shoulder = right - height.min(width / 3);
    let hull = [
        (left, top),
        (shoulder, top),
        (right, top + height / 2),
        (shoulder, bottom),
        (left, bottom),
        (left, top),
    ]
    .map(|(x, y)| Point::new(x, y));
    let Ok(()) = Polyline::new(&hull)
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 3))
        .draw(frame);

    if length.is_none() && beam.is_none() {
        let at = Point::new((left + shoulder) / 2, (top + bottom) / 2 + 9);
        BOLD_18.draw(frame, "Size unknown", at, Side::Middle);
        return;
    }
    if let Some(antenna) = ship.antenna() {
        let x = f64::from(right) - f64::from(antenna.from_bow) * scale;
        let y = f64::from(top) + f64::from(antenna.from_port) * scale;
        let at = Point::new(x.round() as i32, y.round() as i32);
        let Ok(()) = Circle::with_center(at, 11)
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(frame);
    }

    // Dimension lines, with a short line across each end.
    let label = |metres: Option<f64>| metres.map_or("? m".into(), |m| format!("{m} m"));
    let y = bottom + 18;
    fill_rect(frame, left, y, width, 2);
    fill_rect(frame, left, y - 6, 2, 14);
    fill_rect(frame, right - 2, y - 6, 2, 14);
    let at = Point::new((left + right) / 2, y + 30);
    BOLD_18.draw(frame, &label(length), at, Side::Middle);
    let x = left - 18;
    fill_rect(frame, x, top, 2, height);
    fill_rect(frame, x - 6, top, 14, 2);
    fill_rect(frame, x - 6, bottom - 2, 14, 2);
    let at = Point::new(x - 10, (top + bottom) / 2 + 9);
    BOLD_18.draw(frame, &label(beam), at, Side::Right);
}
