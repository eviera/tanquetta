//! Lo que se recuerda de una vez para la otra: archivos de una palabra en la carpeta de preferencias del sistema.

use std::path::{Path, PathBuf};

/// Dónde se guarda una preferencia en cada sistema.
pub fn file(name: &str) -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")?.into()
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".config")
    };
    Some(folder.join("Tanquetta").join(name))
}

pub fn read(file: Option<&Path>) -> Option<String> {
    Some(std::fs::read_to_string(file?).ok()?.trim().into())
}

/// Sin archivo no hace nada: es como se pide que algo no se recuerde.
pub fn write(file: Option<&Path>, text: &str) -> Result<(), String> {
    let Some(file) = file else { return Ok(()) };
    let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, text));
    saved.map_err(|error| format!("no se pudo guardar {}: {error}", file.display()))
}
