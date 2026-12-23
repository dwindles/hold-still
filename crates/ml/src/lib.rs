//! The AI tools' models. They run on this computer's processor; no picture leaves it.
//!
//! The model files are not part of the program: they are read from the `ai-models` folder beside it
//! (or the folder `PHOTOCRAFT_AI_MODELS` names), and a tool whose file is missing says so.
//!
//! - `cutout.onnx`: IS-Net, "Highly Accurate Dichotomous Image Segmentation" (Qin and others, ECCV
//!   2022), the authors' general-use weights, Apache-2.0.
//! - `enlarge.onnx`: Real-ESRGAN's `realesr-general-x4v3` (Wang and others, ICCVW 2021),
//!   BSD-3-Clause, written as ONNX by `studio/enlarge_model.py`.

#[cfg(not(target_arch = "wasm32"))]
mod run;
#[cfg(target_arch = "wasm32")]
#[path = "no_run.rs"]
mod run;

pub use run::{cutout, enlarge};

use std::path::PathBuf;

/// The folder beside the program that holds the model files.
pub const FOLDER: &str = "ai-models";

/// The side of the square picture the cutout model reads and of the mask it returns.
pub const CUTOUT_SIDE: usize = 1024;

/// How much the enlarge model enlarges.
pub const ENLARGE: usize = 4;

/// Pixels around a tile the enlarge model needs so that tiles join without a seam: one for each of
/// its 3 × 3 convolutions.
pub const ENLARGE_MARGIN: usize = 34;

/// One of the models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Finds the main person or object.
    Cutout,
    /// Enlarges four times, drawing in fine detail.
    Enlarge,
}

impl Model {
    /// The model's file name in [`FOLDER`].
    pub fn file(self) -> &'static str {
        match self {
            Model::Cutout => "cutout.onnx",
            Model::Enlarge => "enlarge.onnx",
        }
    }

    /// The model's file, or why it cannot be used.
    pub fn path(self) -> Result<PathBuf, Error> {
        folder().map(|f| f.join(self.file())).filter(|p| p.is_file()).ok_or(Error::NotInstalled(self))
    }

    /// Whether the model's file is installed.
    pub fn ready(self) -> bool {
        cfg!(not(target_arch = "wasm32")) && self.path().is_ok()
    }
}

/// Where the models are looked for.
pub fn folder() -> Option<PathBuf> {
    match std::env::var_os("PHOTOCRAFT_AI_MODELS") {
        Some(named) => Some(PathBuf::from(named)),
        None => Some(std::env::current_exe().ok()?.parent()?.join(FOLDER)),
    }
}

/// Why a model gave no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Its file is not in the models folder.
    NotInstalled(Model),
    /// The input has the wrong length for its size.
    Input,
    /// The file could not be read or run.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotInstalled(m) => write!(f, "The AI model file \"{}\" is missing. Put it in the \"{FOLDER}\" folder next to the app", m.file()),
            Error::Input => f.write_str("the picture given to the AI model has the wrong size"),
            Error::Failed(why) => write!(f, "The AI model could not be run: {why}"),
        }
    }
}

impl std::error::Error for Error {}
