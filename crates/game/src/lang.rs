//! El idioma en el juego: con cuál empieza y cuándo se guarda. Los textos y las traducciones de las piezas son de `common`.

use std::path::PathBuf;

use bevy::prelude::*;
use common::prefs;
pub use common::{Lang, Pair};

/// Dónde se recuerda el idioma. Las capturas no lo leen ni lo guardan.
#[derive(Resource)]
struct Saved(Option<PathBuf>);

pub struct LangPlugin {
    /// Idioma pedido por la línea de comandos: `en` o `es`.
    pub forced: Option<String>,
    pub remember: bool,
}

impl Plugin for LangPlugin {
    fn build(&self, app: &mut App) {
        let file = self.remember.then(Lang::file).flatten();
        let code = self.forced.clone().or_else(|| prefs::read(file.as_deref()));
        app.insert_resource(code.and_then(|code| Lang::from_code(&code)).unwrap_or_default())
            .insert_resource(Saved(file))
            .add_systems(PostUpdate, save.run_if(resource_changed::<Lang>.and_then(not(resource_added::<Lang>))));
    }
}

fn save(lang: Res<Lang>, file: Res<Saved>) {
    if let Err(error) = prefs::write(file.0.as_deref(), lang.code()) {
        warn!("{error}");
    }
}
