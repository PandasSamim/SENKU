//! SenkuStudio library surface: the GUI shell, session layer and workspace
//! views. The `senku-studio` binary is a thin wrapper around [`app::StudioApp`].

pub mod app;
pub mod session;
pub mod theme;
pub mod views;
pub mod workbook;

use std::path::PathBuf;

/// Command-line launch settings for the native window.
#[derive(Clone, Debug)]
pub struct LaunchOptions {
    pub db_path: PathBuf,
    pub ephemeral: bool,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        LaunchOptions {
            db_path: PathBuf::from("senkustudio.db"),
            ephemeral: false,
        }
    }
}
