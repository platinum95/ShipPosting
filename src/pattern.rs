//! A test pattern that shows whether an output gets every pixel right.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

use crate::app::Event;
use crate::clock::Clock;
use crate::frame::Frame;
use crate::output::RefreshMode;

const WIDTH: i32 = Frame::WIDTH as i32;
const HEIGHT: i32 = Frame::HEIGHT as i32;

/// Sends one pattern for each mode, waiting `gap` after each refresh.
pub fn run(
    modes: &[RefreshMode],
    frames: &Sender<(Frame, RefreshMode)>,
    events: &Receiver<Event>,
    clock: &Clock,
    gap: Duration,
) {
    for (i, &mode) in modes.iter().enumerate() {
        if i > 0 {
            clock.sleep_until(clock.now() + gap);
        }
        // Either fails only if the output has stopped.
        if frames.send((draw(i + 1, mode), mode)).is_err() || events.recv().is_err() {
            return;
        }
    }
}

/// `number` counts from 1. The number, mode and black square change each time,
/// and nothing else does.
pub fn draw(number: usize, mode: RefreshMode) -> Frame {
    let mut frame = Frame::new();
    // Lines on the outermost pixels show if anything is cut off or shifted.
    outline(&mut frame, 0, 0, WIDTH, HEIGHT);

    let (left, right, bottom) = (12, WIDTH - 12, HEIGHT - 32);
    text(&mut frame, "TOP LEFT", left, 12, Alignment::Left);
    text(&mut frame, "TOP RIGHT", right, 12, Alignment::Right);
    text(&mut frame, "BOTTOM LEFT", left, bottom, Alignment::Left);
    text(&mut frame, "BOTTOM RIGHT", right, bottom, Alignment::Right);

    let middle = WIDTH / 2;
    text(
        &mut frame,
        "ShipPosting test",
        middle,
        70,
        Alignment::Center,
    );
    let label = format!("Refresh {number}: {mode}");
    text(&mut frame, &label, middle, 100, Alignment::Center);
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let line = "Small text: ABCDEFGHIJKLM abcdefghijklm 0123456789";
    let Ok(_) = Text::new(line, Point::new(90, 146), small).draw(&mut frame);

    // Every pixel differs from its neighbours, so it looks evenly grey.
    text(
        &mut frame,
        "1-pixel checkerboard",
        middle,
        180,
        Alignment::Center,
    );
    let checks = Rectangle::new(Point::new(120, 210), Size::new(240, 240));
    let pixels = checks
        .points()
        .filter(|p| (p.x + p.y) % 2 == 0)
        .map(|p| Pixel(p, BinaryColor::On));
    let Ok(()) = frame.draw_iter(pixels);

    // The black square moves one box to the right each time.
    text(
        &mut frame,
        "The black square moves",
        middle,
        490,
        Alignment::Center,
    );
    let black = (number - 1) % 6;
    for i in 0..6 {
        let x = 45 + 65 * i as i32;
        outline(&mut frame, x, 530, 60, 60);
        if i == black {
            fill(&mut frame, x, 530, 60, 60);
        }
    }

    fill(&mut frame, 45, 630, 385, 40);
    let white = MonoTextStyle::new(&FONT_10X20, BinaryColor::Off);
    let centred = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    let Ok(_) = Text::with_text_style(
        "White text on black",
        Point::new(middle, 650),
        white,
        centred,
    )
    .draw(&mut frame);
    frame
}

fn text(frame: &mut Frame, text: &str, x: i32, top: i32, alignment: Alignment) {
    let font = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let style = TextStyleBuilder::new()
        .alignment(alignment)
        .baseline(Baseline::Top)
        .build();
    let Ok(_) = Text::with_text_style(text, Point::new(x, top), font, style).draw(frame);
}

fn fill(frame: &mut Frame, x: i32, y: i32, width: u32, height: u32) {
    let area = Rectangle::new(Point::new(x, y), Size::new(width, height));
    let Ok(()) = frame.fill_solid(&area, BinaryColor::On);
}

fn outline(frame: &mut Frame, x: i32, y: i32, width: i32, height: i32) {
    let area = Rectangle::new(Point::new(x, y), Size::new(width as u32, height as u32));
    let Ok(()) = area
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(frame);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_every_edge() {
        let frame = draw(1, RefreshMode::Full);
        let ink: Vec<bool> = frame.pixels().collect();
        let at = |x: i32, y: i32| ink[(y * WIDTH + x) as usize];
        assert!((0..WIDTH).all(|x| at(x, 0) && at(x, HEIGHT - 1)));
        assert!((0..HEIGHT).all(|y| at(0, y) && at(WIDTH - 1, y)));
    }

    #[test]
    fn each_refresh_looks_different() {
        let first = draw(1, RefreshMode::Partial);
        assert_ne!(first, draw(2, RefreshMode::Partial));
        assert_ne!(first, draw(7, RefreshMode::Partial));
    }
}
