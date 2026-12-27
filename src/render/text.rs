//! Bitmap fonts, and fitting text into a space. See `docs/third-party.md` for
//! the font licences.

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use u8g2_fonts::types::{FontColor, HorizontalAlignment, VerticalPosition};
use u8g2_fonts::{FontRenderer, fonts};

use crate::frame::Frame;

pub struct Font(FontRenderer);

macro_rules! fonts {
    ($($name:ident = $font:ident;)*) => {
        $(pub static $name: Font =
            Font(FontRenderer::new::<fonts::$font>().with_ignore_unknown_chars(true));)*
    };
}

// Capitals are about as many pixels tall as the number. The panel has about
// 4.9 pixels per mm.
fonts! {
    REGULAR_10 = u8g2_font_helvR10_tf;
    REGULAR_14 = u8g2_font_helvR14_tf;
    REGULAR_18 = u8g2_font_helvR18_tf;
    BOLD_12 = u8g2_font_helvB12_tf;
    BOLD_14 = u8g2_font_helvB14_tf;
    BOLD_18 = u8g2_font_helvB18_tf;
    BOLD_24 = u8g2_font_helvB24_tf;
    BIG_25 = u8g2_font_fub25_tf;
    BIG_30 = u8g2_font_fub30_tf;
    BIG_35 = u8g2_font_fub35_tf;
}

/// Which part of the text is at the given x.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

impl Font {
    /// Draws in ink. `at` is on the line that the letters stand on.
    pub fn draw(&self, frame: &mut Frame, text: &str, at: Point, side: Side) {
        self.draw_colour(frame, text, at, side, BinaryColor::On);
    }

    pub fn draw_colour(
        &self,
        frame: &mut Frame,
        text: &str,
        at: Point,
        side: Side,
        colour: BinaryColor,
    ) {
        let align = match side {
            Side::Left => HorizontalAlignment::Left,
            Side::Middle => HorizontalAlignment::Center,
            Side::Right => HorizontalAlignment::Right,
        };
        self.0
            .render_aligned(
                text,
                at,
                VerticalPosition::Baseline,
                align,
                FontColor::Transparent(colour),
                frame,
            )
            .expect("frames never fail, and unknown characters are left out");
    }

    pub fn width(&self, text: &str) -> i32 {
        self.0
            .get_rendered_dimensions(text, Point::zero(), VerticalPosition::Baseline)
            .expect("unknown characters are left out")
            .advance
            .x
    }

    /// The text, or as much of its start as fits, followed by dots.
    pub fn shorten(&self, text: &str, max_width: i32) -> String {
        if self.width(text) <= max_width {
            return text.into();
        }
        let mut start = text.to_owned();
        while start.pop().is_some() {
            let short = format!("{}...", start.trim_end());
            if self.width(&short) <= max_width {
                return short;
            }
        }
        String::new()
    }
}

/// The first font in which the text fits. If none does, the last one, with the
/// text shortened.
pub fn fit<'a>(fonts: &[&'a Font], text: &str, max_width: i32) -> (&'a Font, String) {
    let fits = fonts.iter().find(|font| font.width(text) <= max_width);
    let font = fits.or(fonts.last()).expect("there is at least one font");
    (font, font.shorten(text, max_width))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_only_when_needed() {
        assert_eq!(BOLD_14.shorten("SHORT", 200), "SHORT");
        let long = "W".repeat(20);
        let short = BOLD_14.shorten(&long, 200);
        assert!(short.starts_with("WWW") && short.ends_with("..."));
        assert!(BOLD_14.width(&short) <= 200);
        assert_eq!(BOLD_14.shorten("ANY", 1), "");
    }

    #[test]
    fn fit_prefers_the_first_font() {
        let fonts = [&BOLD_24, &BOLD_14];
        let size = |text: &str| fit(&fonts, text, 200).0.width("W");
        assert_eq!(size("SHORT"), BOLD_24.width("W"));
        assert_eq!(size("QUITE A LONG NAME"), BOLD_14.width("W"));
        assert_eq!(size(&"W".repeat(20)), BOLD_14.width("W"));
    }

    #[test]
    fn unknown_characters_are_left_out() {
        let mut frame = Frame::new();
        BOLD_14.draw(
            &mut frame,
            "A\u{4e2d}\u{1f6a2}B",
            Point::new(9, 20),
            Side::Left,
        );
        assert_eq!(BOLD_14.width("A\u{4e2d}B"), BOLD_14.width("AB"));
    }
}
