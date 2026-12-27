//! Imitates how the panel looks during and after a refresh.
//!
//! The ghosting is only a rough reminder that partial refreshes leave traces.
//! The real panel decides what is acceptable.

use super::RefreshMode;
use crate::frame::Frame;

/// Brightness of a pixel, from solid ink to clean paper.
const INK: u8 = 0;
const PAPER: u8 = 255;
const INK_RGB: [u8; 3] = [0x26, 0x26, 0x2a];
const PAPER_RGB: [u8; 3] = [0xd9, 0xd9, 0xd2];

/// How much of the old image a changed pixel keeps after a partial refresh.
const GHOST_STEP: u8 = 14;
const GHOST_MAX: u8 = 56;

pub struct Emulator {
    old: Vec<bool>,
    new: Vec<bool>,
    ghost: Vec<u8>,
    mode: RefreshMode,
}

impl Emulator {
    pub fn new() -> Self {
        let blank: Vec<bool> = Frame::new().pixels().collect();
        Self {
            ghost: vec![0; blank.len()],
            old: blank.clone(),
            new: blank,
            mode: RefreshMode::Full,
        }
    }

    pub fn start(&mut self, frame: &Frame, mode: RefreshMode) {
        self.old = std::mem::replace(&mut self.new, frame.pixels().collect());
        self.mode = mode;
        for ((ghost, old), new) in self.ghost.iter_mut().zip(&self.old).zip(&self.new) {
            if mode != RefreshMode::Partial {
                *ghost = 0;
            } else if old != new {
                *ghost = (*ghost + GHOST_STEP).min(GHOST_MAX);
            }
        }
    }

    /// The panel's colours (0RGB) when the refresh is this far along, from 0 to 1.
    pub fn colours(&self, progress: f32) -> impl Iterator<Item = u32> + '_ {
        self.old
            .iter()
            .zip(&self.new)
            .zip(&self.ghost)
            .map(move |((&old, &new), &ghost)| {
                colour(brightness(self.mode, progress, old, new, ghost))
            })
    }
}

fn brightness(mode: RefreshMode, progress: f32, old: bool, new: bool, ghost: u8) -> u8 {
    let solid = |ink: bool| if ink { INK } else { PAPER };
    let settled = if new { INK + ghost } else { PAPER - ghost };
    match mode {
        RefreshMode::Full => match progress {
            p if p < 0.2 => solid(!old),
            p if p < 0.4 => INK,
            p if p < 0.6 => PAPER,
            p if p < 0.8 => solid(!new),
            _ => settled,
        },
        RefreshMode::Fast => match progress {
            p if p < 0.35 => solid(!new),
            p if p < 0.6 => PAPER,
            _ => settled,
        },
        RefreshMode::Partial => {
            let from = f32::from(solid(old));
            (from + (f32::from(settled) - from) * progress.clamp(0.0, 1.0)) as u8
        }
    }
}

fn colour(brightness: u8) -> u32 {
    let mix = |i: usize| {
        let (ink, paper) = (u32::from(INK_RGB[i]), u32::from(PAPER_RGB[i]));
        ink + (paper - ink) * u32::from(brightness) / 255
    };
    mix(0) << 16 | mix(1) << 8 | mix(2)
}

#[cfg(test)]
mod tests {
    use embedded_graphics::pixelcolor::BinaryColor;
    use embedded_graphics::prelude::*;

    use super::*;

    fn black() -> Frame {
        let mut frame = Frame::new();
        frame.clear(BinaryColor::On).unwrap();
        frame
    }

    fn first(emulator: &Emulator, progress: f32) -> u32 {
        emulator.colours(progress).next().unwrap()
    }

    #[test]
    fn only_full_refreshes_flash() {
        let mut emulator = Emulator::new();
        // White to white: any change along the way is a flash.
        emulator.start(&Frame::new(), RefreshMode::Partial);
        assert!((0..=10).all(|i| first(&emulator, i as f32 / 10.0) == colour(PAPER)));
        emulator.start(&Frame::new(), RefreshMode::Full);
        assert_eq!(first(&emulator, 0.3), colour(INK));
        assert_eq!(first(&emulator, 1.0), colour(PAPER));
    }

    #[test]
    fn ghosting_builds_up_until_a_full_refresh() {
        let mut emulator = Emulator::new();
        emulator.start(&black(), RefreshMode::Full);
        assert_eq!(first(&emulator, 1.0), colour(INK));
        emulator.start(&Frame::new(), RefreshMode::Partial);
        let once = first(&emulator, 1.0);
        assert_ne!(once, colour(PAPER));
        emulator.start(&black(), RefreshMode::Partial);
        emulator.start(&Frame::new(), RefreshMode::Partial);
        assert!(first(&emulator, 1.0) < once, "should get darker");
        emulator.start(&Frame::new(), RefreshMode::Full);
        assert_eq!(first(&emulator, 1.0), colour(PAPER));
    }
}
