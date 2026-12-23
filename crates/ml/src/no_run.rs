//! The browser build: no models.

use crate::{Error, Model};

/// Not available in the browser build.
pub fn cutout(_rgb: &[[f32; 3]]) -> Result<Vec<f32>, Error> {
    Err(Error::NotInstalled(Model::Cutout))
}

/// Not available in the browser build.
pub fn enlarge(_rgb: &[[f32; 3]], _width: usize, _height: usize) -> Result<Vec<[f32; 3]>, Error> {
    Err(Error::NotInstalled(Model::Enlarge))
}
