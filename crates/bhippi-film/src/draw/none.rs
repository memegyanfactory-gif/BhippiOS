//! Where no graphics card draws yet: nobody can make any of these, so the
//! processor draws everything.

use std::sync::Arc;

use bhippi_video::doc::Video;
use bhippi_video::seen::Seen;

use super::{Pictures, Sheet};
use crate::picture::Planes;

/// Why the card does not draw.
#[derive(Debug, Clone)]
pub struct Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("There is no graphics card that could draw")
    }
}

type Result<T> = std::result::Result<T, Error>;

/// The card, and what several painters share on it.
pub enum Easel {}

impl Easel {
    pub fn open() -> Result<Self> {
        Err(Error)
    }

    pub fn shared() -> Option<Arc<Self>> {
        None
    }

    pub fn room(&self) -> usize {
        match *self {}
    }

    pub(crate) fn film(&self, _: &Arc<Planes>) -> Result<Arc<Lies>> {
        match *self {}
    }
}

/// A picture that lies in the card's memory.
pub enum Lies {}

/// One as encoders take it.
pub enum Flat {}

impl Flat {
    pub fn fetch(&self) -> Result<Vec<u8>> {
        match *self {}
    }

    pub fn size(&self) -> [u32; 2] {
        match *self {}
    }
}

/// One on its way back.
pub enum Back {}

impl Back {
    pub fn sheet(self) -> Result<Sheet> {
        match self {}
    }

    pub fn soon(self, _: f64) -> Result<Option<Sheet>> {
        match self {}
    }
}

/// Draws one picture after the other.
pub struct Painter(Arc<Easel>);

impl Painter {
    pub fn new(easel: Arc<Easel>) -> Self {
        Self(easel)
    }

    pub fn draw(&mut self, _: &Video, _: &Seen, _: [u32; 2], _: &mut dyn Pictures) -> Result<Back> {
        match *self.0 {}
    }

    pub fn several(
        &mut self,
        _: &Video,
        _: &Seen,
        _: [u32; 2],
        _: &mut dyn Pictures,
        _: (&[[u32; 2]], bool),
    ) -> Result<(Vec<Flat>, Option<Back>)> {
        match *self.0 {}
    }

    pub fn missing(&self) -> usize {
        0
    }
}
