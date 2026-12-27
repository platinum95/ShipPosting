//! Saves each refresh as a PNG file.

use std::fs::{self, File};
use std::io::{self, BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

use log::info;

use super::{DisplayOutput, OutputError, RefreshMode};
use crate::clock::Clock;
use crate::frame::Frame;

pub struct PngOutput {
    dir: PathBuf,
    clock: Clock,
    count: u32,
}

impl PngOutput {
    /// Saves into a new numbered folder under `parent`, so that earlier runs
    /// are never overwritten.
    pub fn create(parent: &Path, clock: Clock) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        let dir = (1..)
            .map(|n| parent.join(format!("run-{n:03}")))
            .find_map(|dir| match fs::create_dir(&dir) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
                result => Some(result.map(|()| dir)),
            })
            .expect("the numbers don't run out")?;
        info!("saving PNGs to {}", dir.display());
        Ok(Self {
            dir,
            clock,
            count: 0,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl DisplayOutput for PngOutput {
    fn show(&mut self, frame: &Frame, mode: RefreshMode) -> Result<(), OutputError> {
        self.count += 1;
        let seconds = self.clock.now().as_secs();
        let path = self
            .dir
            .join(format!("{:04}-{seconds:06}s-{mode}.png", self.count));
        save(frame, &path)
            .map_err(|e| OutputError::Failed(format!("can't save {}: {e}", path.display())))
    }
}

pub fn save(frame: &Frame, path: &Path) -> io::Result<()> {
    let file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(file, frame.width(), frame.height());
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::One);
    // In a PNG, 1 is white.
    let data: Vec<u8> = frame.bits().iter().map(|byte| !byte).collect();
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    Ok(())
}
