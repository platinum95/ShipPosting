//! Where ships were in the last few minutes, over the local coastline.

use std::time::Duration;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};

use super::shapes::{Spot, fill, fill_polygon, fill_rect, polygon_rows};
use super::text::{BOLD_12, BOLD_14, BOLD_18, Font, REGULAR_10, Side};
use super::{CENTRE, Snapshot};
use crate::coast::CoastMap;
use crate::config::{Geofence, Position};
use crate::frame::Frame;
use crate::tracker::{MOVING_KNOTS, Ship};

/// Positions older than this are left out.
const MAX_AGE: Duration = Duration::from_secs(5 * 60);
const KM_PER_DEGREE: f64 = 111.32;

/// A white strip along the bottom, for the ship count and attribution.
const FOOTER_HEIGHT: i32 = 26;
const MAP_HEIGHT: i32 = Frame::HEIGHT as i32 - FOOTER_HEIGHT;

/// Half the size of the square that a ship's marker needs.
const MARKER_REACH: i32 = 12;
const LABEL_FONT: &Font = &BOLD_14;
const LABEL_ASCENT: i32 = 14;
const MAX_LABEL_WIDTH: i32 = 240;

/// What the map shows apart from ships.
#[derive(Debug, Clone)]
pub struct MapSettings {
    pub coast: CoastMap,
    pub home: Position,
    pub geofence: Geofence,
}

pub fn draw(snapshot: &Snapshot, map: &MapSettings) -> Frame {
    let mut frame = Frame::new();
    let view = View::new(&map.coast);
    draw_sea(&mut frame, &view, &map.coast);
    draw_geofence(&mut frame, &view, &map.geofence);

    let home = view.spot(map.home);
    let home_area = is_on_map(home).then(|| draw_home(&mut frame, home));

    let ships = ships_on_map(snapshot, &view);
    // The latest go on top.
    for (ship, spot) in ships.iter().rev() {
        draw_marker(&mut frame, ship, *spot);
    }
    draw_labels(&mut frame, &ships, home_area);
    draw_footer(&mut frame, ships.len(), &map.coast.attribution);
    if ships.is_empty() {
        let text = "No ships in the last 5 minutes";
        let width = BOLD_18.width(text) + 40;
        let area = Rectangle::with_center(Point::new(CENTRE, 390), Size::new(width as u32, 60));
        fill(&mut frame, area, BinaryColor::Off);
        let Ok(()) = area
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 2))
            .draw(&mut frame);
        BOLD_18.draw(&mut frame, text, Point::new(CENTRE, 399), Side::Middle);
    }
    frame
}

/// Turns positions into places on the frame.
struct View {
    centre: Position,
    /// Pixels per degree.
    scale_x: f64,
    scale_y: f64,
}

impl View {
    fn new(coast: &CoastMap) -> Self {
        let scale_y = f64::from(Frame::WIDTH) / coast.width_km * KM_PER_DEGREE;
        Self {
            centre: coast.centre,
            // Degrees of longitude get narrower towards the poles.
            scale_x: scale_y * coast.centre.lat.to_radians().cos(),
            scale_y,
        }
    }

    fn spot(&self, position: Position) -> Spot {
        (
            f64::from(Frame::WIDTH) / 2.0 + (position.lon - self.centre.lon) * self.scale_x,
            f64::from(MAP_HEIGHT) / 2.0 - (position.lat - self.centre.lat) * self.scale_y,
        )
    }
}

fn point((x, y): Spot) -> Point {
    Point::new(x.round() as i32, y.round() as i32)
}

fn is_on_map((x, y): Spot) -> bool {
    (0.0..f64::from(Frame::WIDTH)).contains(&x) && (0.0..f64::from(MAP_HEIGHT)).contains(&y)
}

/// Dots on the water, and a line along the coast.
fn draw_sea(frame: &mut Frame, view: &View, coast: &CoastMap) {
    let (width, height) = (Frame::WIDTH as i32, MAP_HEIGHT);
    let mut land = vec![false; (width * height) as usize];
    for area in &coast.land {
        let project = |&(lon, lat): &(f64, f64)| view.spot(Position { lat, lon });
        let rings: Vec<Vec<Spot>> = area
            .iter()
            .map(|ring| ring.iter().map(project).collect())
            .collect();
        let size = Size::new(width as u32, height as u32);
        polygon_rows(&rings, size, |y, from, to| {
            land[(y * width + from) as usize..(y * width + to) as usize].fill(true);
        });
    }
    // Outside the map counts as the same as the edge, so that land cut off
    // there has no line.
    let is_land =
        |x: i32, y: i32| land[(y.clamp(0, height - 1) * width + x.clamp(0, width - 1)) as usize];
    let ink = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    let ink = ink.filter(|&(x, y)| {
        if is_land(x, y) {
            // Two pixels thick.
            [
                (-2, 0),
                (2, 0),
                (0, -2),
                (0, 2),
                (-1, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
            ]
            .iter()
            .any(|(dx, dy)| !is_land(x + dx, y + dy))
        } else {
            y % 4 == 0 && (x + y / 4 % 2 * 4) % 8 == 0
        }
    });
    let Ok(()) = frame.draw_iter(ink.map(|(x, y)| Pixel(Point::new(x, y), BinaryColor::On)));
}

/// A dashed outline.
fn draw_geofence(frame: &mut Frame, view: &View, geofence: &Geofence) {
    const DASH: f64 = 10.0;
    const GAP: f64 = 7.0;
    let corners: Vec<Spot> = geofence.points.iter().map(|p| view.spot(*p)).collect();
    // How far around the outline we are.
    let mut done = 0.0;
    for (i, &(ax, ay)) in corners.iter().enumerate() {
        let (bx, by) = corners[(i + 1) % corners.len()];
        let length = (bx - ax).hypot(by - ay);
        // A geofence can be far bigger than the map.
        let steps = (length.ceil() as u32).min(100_000);
        for step in 0..steps {
            let part = f64::from(step) / f64::from(steps);
            let spot = (ax + (bx - ax) * part, ay + (by - ay) * part);
            if is_on_map(spot) && (done + length * part) % (DASH + GAP) < DASH {
                let Point { x, y } = point(spot);
                fill_rect(frame, x, y, 2, 2);
            }
        }
        done += length;
    }
}

/// A small house. Returns the space it takes.
fn draw_home(frame: &mut Frame, at: Spot) -> Rectangle {
    let Point { x, y } = point(at);
    let mut polygon = |points: &[(i32, i32)], colour| {
        let spot = |&(dx, dy): &(i32, i32)| (f64::from(x + dx), f64::from(y + dy));
        fill_polygon(frame, points.iter().map(spot).collect(), colour);
    };
    let paper = [
        (0, -14),
        (14, 0),
        (10, 2),
        (10, 12),
        (-10, 12),
        (-10, 2),
        (-14, 0),
    ];
    polygon(&paper, BinaryColor::Off);
    let house = [
        (0, -11),
        (11, 0),
        (7, 0),
        (7, 9),
        (-7, 9),
        (-7, 0),
        (-11, 0),
    ];
    polygon(&house, BinaryColor::On);
    polygon(&[(-2, 3), (2, 3), (2, 9), (-2, 9)], BinaryColor::Off);
    Rectangle::with_center(Point::new(x, y), Size::new(26, 26))
}

/// Ships with a recent enough position, latest position first.
fn ships_on_map<'a>(snapshot: &Snapshot<'a>, view: &View) -> Vec<(&'a Ship, Spot)> {
    let mut ships: Vec<(Duration, &Ship, Spot)> = snapshot
        .ships
        .iter()
        .filter_map(|ship| {
            let age = snapshot.now.saturating_sub(ship.last_position?);
            let spot = view.spot(ship.report.position?);
            (age <= MAX_AGE && is_on_map(spot)).then_some((age, *ship, spot))
        })
        .collect();
    ships.sort_by_key(|(age, ship, _)| (*age, ship.mmsi()));
    ships
        .into_iter()
        .map(|(_, ship, spot)| (ship, spot))
        .collect()
}

/// Which way the bow points, if we can tell.
fn direction(ship: &Ship) -> Option<f64> {
    // The course of a stopped ship is only GPS noise.
    let moving = ship.report.speed.is_none_or(|knots| knots >= MOVING_KNOTS);
    ship.report
        .heading
        .or(ship.report.course.filter(|_| moving))
}

/// An arrow, or a circle if we don't know the direction.
fn draw_marker(frame: &mut Frame, ship: &Ship, (x, y): Spot) {
    let Some(degrees) = direction(ship) else {
        for (diameter, colour) in [(17, BinaryColor::Off), (13, BinaryColor::On)] {
            let Ok(()) = Circle::with_center(point((x, y)), diameter)
                .into_styled(PrimitiveStyle::with_fill(colour))
                .draw(frame);
        }
        return;
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut arrow = |points: [Spot; 4], colour| {
        // `right` and `back` are from the ship's point of view.
        let turn =
            |(right, back): Spot| (x + right * cos - back * sin, y + right * sin + back * cos);
        fill_polygon(frame, points.map(turn).to_vec(), colour);
    };
    let paper = [(0.0, -16.0), (10.0, 12.0), (0.0, 8.0), (-10.0, 12.0)];
    arrow(paper, BinaryColor::Off);
    let ink = [(0.0, -11.0), (7.0, 9.0), (0.0, 5.0), (-7.0, 9.0)];
    arrow(ink, BinaryColor::On);
}

/// Names the ships, latest first. A name that would cover something is left
/// out if there is no free place next to its ship.
fn draw_labels(frame: &mut Frame, ships: &[(&Ship, Spot)], home: Option<Rectangle>) {
    let marker = |spot: Spot| {
        Rectangle::with_center(point(spot), Size::new_equal(2 * MARKER_REACH as u32 - 1))
    };
    let mut taken: Vec<Rectangle> = ships.iter().map(|(_, spot)| marker(*spot)).collect();
    taken.extend(home);
    let map = Rectangle::new(Point::zero(), Size::new(Frame::WIDTH, MAP_HEIGHT as u32));
    for (ship, spot) in ships {
        let name = LABEL_FONT.shorten(&ship.label(), MAX_LABEL_WIDTH);
        let size = Size::new(LABEL_FONT.width(&name) as u32 + 2, LABEL_ASCENT as u32 + 4);
        let place = label_places(point(*spot), size).into_iter().find(|place| {
            let inside = place.intersection(&map) == *place;
            inside
                && taken
                    .iter()
                    .all(|other| place.intersection(other).is_zero_sized())
        });
        if let Some(place) = place {
            let at = place.top_left + Point::new(1, LABEL_ASCENT + 2);
            draw_label(frame, &name, at);
            taken.push(place);
        }
    }
}

/// Places to put a label of this size, best first.
fn label_places(ship: Point, size: Size) -> [Rectangle; 8] {
    let (width, height) = (size.width as i32, size.height as i32);
    let gap = MARKER_REACH + 1;
    let (right, left) = (gap, -gap - width);
    let (above, below) = (-gap - height, gap);
    // Near the side of the screen, slide along to stay on it.
    let furthest = (Frame::WIDTH as i32 - width).max(0);
    let middle = (ship.x - width / 2).clamp(0, furthest) - ship.x;
    [
        (right, -height / 2),
        (left, -height / 2),
        (middle, above),
        (middle, below),
        (right - 6, above + 6),
        (right - 6, below - 6),
        (left + 6, above + 6),
        (left + 6, below - 6),
    ]
    .map(|(x, y)| Rectangle::new(ship + Point::new(x, y), size))
}

/// Text with a white edge, so that it stands out from the dots and lines.
fn draw_label(frame: &mut Frame, name: &str, at: Point) {
    for dx in -2..=2 {
        for dy in -2..=2 {
            let at = at + Point::new(dx, dy);
            LABEL_FONT.draw_colour(frame, name, at, Side::Left, BinaryColor::Off);
        }
    }
    LABEL_FONT.draw(frame, name, at, Side::Left);
}

fn draw_footer(frame: &mut Frame, ships: usize, attribution: &str) {
    let area = Rectangle::new(
        Point::new(0, MAP_HEIGHT),
        Size::new(Frame::WIDTH, FOOTER_HEIGHT as u32),
    );
    fill(frame, area, BinaryColor::Off);
    fill_rect(frame, 0, MAP_HEIGHT, Frame::WIDTH as i32, 1);
    let y = Frame::HEIGHT as i32 - 7;
    let s = if ships == 1 { "" } else { "s" };
    let count = format!("{ships} ship{s} in 5 min");
    BOLD_12.draw(frame, &count, Point::new(8, y), Side::Left);
    let at = Point::new(Frame::WIDTH as i32 - 8, y);
    let space = at.x - 8 - BOLD_12.width(&count) - 12;
    let attribution = REGULAR_10.shorten(attribution, space);
    REGULAR_10.draw(frame, &attribution, at, Side::Right);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_above_and_below_stay_on_the_screen() {
        let size = Size::new(200, 18);
        for (x, left) in [(5, 0), (240, 140), (470, 280)] {
            let places = label_places(Point::new(x, 300), size);
            assert_eq!(places[2].top_left.x, left);
            assert_eq!(places[3].top_left.x, left);
        }
    }
}
