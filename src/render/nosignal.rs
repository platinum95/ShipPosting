//! Shown when no messages have arrived for a while.

use std::time::Duration;

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Arc, Circle, Line, PrimitiveStyle, Triangle};

use super::text::{BIG_35, BOLD_24, Font, REGULAR_18, Side};
use super::{CENTRE, Snapshot};
use crate::frame::Frame;

/// The antenna's tip.
const TIP: Point = Point::new(CENTRE, 230);

pub fn draw(snapshot: &Snapshot) -> Frame {
    let mut frame = Frame::new();
    // No header, because a clock would go out of date between refreshes.
    draw_antenna(&mut frame);

    let mut line = |font: &Font, text: &str, y| {
        font.draw(&mut frame, text, Point::new(CENTRE, y), Side::Middle);
    };
    line(&BIG_35, "No signal", 440);
    let (text, silence) = match snapshot.last_message {
        Some(last) => {
            let silence = format_silence(snapshot.now.saturating_sub(last));
            ("Nothing heard for", silence)
        }
        None => {
            let silence = format!("{} ago", format_silence(snapshot.now));
            ("Nothing heard since starting,", silence)
        }
    };
    line(&REGULAR_18, text, 500);
    line(&BOLD_24, &silence, 540);
    line(&REGULAR_18, "If ships are about, check the", 620);
    line(&REGULAR_18, "antenna and the receiver", 650);
    frame
}

/// A mast with radio waves, crossed out.
fn draw_antenna(frame: &mut Frame) {
    let ink = PrimitiveStyle::with_stroke(BinaryColor::On, 5);
    let below = |x, y| TIP + Point::new(x, y);
    let mast = Triangle::new(TIP, below(-36, 130), below(36, 130));
    let Ok(()) = mast.into_styled(ink).draw(frame);
    let Ok(()) = Line::new(below(-22, 80), below(22, 80))
        .into_styled(ink)
        .draw(frame);
    for radius in [36, 62, 88] {
        for side in [-36.0, 144.0] {
            let circle = Circle::with_center(TIP, radius * 2);
            let arc = Arc::from_circle(circle, side.deg(), 72.0.deg());
            let Ok(()) = arc.into_styled(ink).draw(frame);
        }
    }
    let white = PrimitiveStyle::with_stroke(BinaryColor::Off, 17);
    let cross = Line::new(below(-105, 105), below(95, -95));
    let Ok(()) = cross.into_styled(white).draw(frame);
    let Ok(()) = cross
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 7))
        .draw(frame);
}

/// Rounded down in big steps, so that it stays true for a while and the display
/// seldom has to change.
fn format_silence(silence: Duration) -> String {
    let minutes = silence.as_secs() / 60;
    match minutes {
        0..15 => format!("{minutes} min"),
        15..60 => format!("over {} min", minutes / 15 * 15),
        60..120 => "over 1 hour".into(),
        120..2880 => format!("over {} hours", minutes / 60),
        _ => format!("over {} days", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silences() {
        let text = |minutes: u64| format_silence(Duration::from_secs(minutes * 60));
        assert_eq!(text(5), "5 min");
        assert_eq!(text(15), "over 15 min");
        assert_eq!(text(44), "over 30 min");
        assert_eq!(text(60), "over 1 hour");
        assert_eq!(text(179), "over 2 hours");
        assert_eq!(text(2880), "over 2 days");
    }
}
