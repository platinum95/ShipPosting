//! The most recently heard ships.

use embedded_graphics::prelude::*;

use super::shapes::fill_rect;
use super::text::{BOLD_14, BOLD_18, REGULAR_14, Side};
use super::{CENTRE, HEADER_BOTTOM, LEFT, RIGHT, Snapshot, format_age, header, shiptype};
use crate::frame::Frame;

const ROWS: usize = 20;
const ROW_HEIGHT: i32 = 34;
/// Bottom of the column names.
const TOP: i32 = HEADER_BOTTOM + 36;
const TYPE_X: i32 = LEFT + 204;
/// Between columns.
const GAP: i32 = 8;
const AGE_WIDTH: i32 = 96;

pub fn draw(snapshot: &Snapshot) -> Frame {
    let mut frame = Frame::new();
    header(&mut frame, "Recent ships", snapshot.utc);
    if snapshot.ships.is_empty() {
        let at = Point::new(CENTRE, 400);
        BOLD_18.draw(&mut frame, "No ships heard yet", at, Side::Middle);
        return frame;
    }

    let y = TOP - 11;
    REGULAR_14.draw(&mut frame, "Name", Point::new(LEFT, y), Side::Left);
    REGULAR_14.draw(&mut frame, "Type", Point::new(TYPE_X, y), Side::Left);
    REGULAR_14.draw(&mut frame, "Last heard", Point::new(RIGHT, y), Side::Right);
    fill_rect(&mut frame, LEFT, TOP - 1, RIGHT - LEFT, 1);

    for (ship, row) in snapshot.ships.iter().take(ROWS).zip(1..) {
        let bottom = TOP + row * ROW_HEIGHT;
        let y = bottom - 11;
        let name = BOLD_14.shorten(&ship.label(), TYPE_X - GAP - LEFT);
        BOLD_14.draw(&mut frame, &name, Point::new(LEFT, y), Side::Left);
        let kind = ship.report.shiptype.and_then(shiptype::describe);
        let kind = REGULAR_14.shorten(kind.unwrap_or("-"), RIGHT - AGE_WIDTH - GAP - TYPE_X);
        REGULAR_14.draw(&mut frame, &kind, Point::new(TYPE_X, y), Side::Left);
        let age = format_age(ship.age(snapshot.now));
        REGULAR_14.draw(&mut frame, &age, Point::new(RIGHT, y), Side::Right);
        fill_rect(&mut frame, LEFT, bottom - 1, RIGHT - LEFT, 1);
    }
    frame
}
