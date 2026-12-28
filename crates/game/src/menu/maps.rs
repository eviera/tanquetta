//! Los mapas que se pueden elegir en el menú: el de la demo y los de la carpeta `maps`.

use bevy::prelude::*;
use common::Message as Text;
use map::Map;

use super::{
    Choice, Menu, Press,
    view::{AMBER, CREAM, Item, picture, u, words},
};
use crate::lang::Lang;

/// Cuántos se ven a la vez. Si hay más, la lista se corre.
pub const SHOWN: usize = 6;

/// Un mapa de la lista.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Archivo, sin la carpeta. El de la demo no tiene.
    file: Option<String>,
    /// El mapa, o por qué no se puede jugar.
    pub map: Result<Map, Text>,
}

impl Entry {
    fn name(&self) -> &str {
        let file = self.file.as_deref().unwrap_or_default();
        match &self.map {
            Ok(map) if !map.name.trim().is_empty() => &map.name,
            _ => file.strip_suffix(".ron").unwrap_or(file),
        }
    }

    /// Qué hay que hacer en ese mapa y de dónde sale: dos mapas se pueden llamar igual.
    fn details(&self, lang: Lang) -> String {
        let source = self.file.as_deref().unwrap_or(lang.of(("the demo map", "el mapa de la demo")));
        match &self.map {
            Ok(map) => {
                let task = match map.enemies.iter().filter(|unit| unit.counts()).count() {
                    0 => lang.of(("No enemies: free roam", "Sin enemigos: recorrido libre")).into(),
                    1 => lang.of(("1 tank to destroy", "1 tanque por destruir")).into(),
                    n => lang.of((format!("{n} tanks to destroy"), format!("{n} tanques por destruir"))),
                };
                let own = &map.player.model.sheet().short;
                let drive = lang.of((format!("you drive the {own}"), format!("manejás el {own}")));
                format!("{task}  ·  {drive}  ·  {source}")
            }
            Err(error) => format!("{}: {}", lang.of(("Cannot be played", "No se puede jugar")), lang.read(error)),
        }
    }
}

/// Lee los mapas que hay en este momento: alguno puede ser recién hecho en el editor.
pub fn library() -> Vec<Entry> {
    let demo = Entry { file: None, map: Ok(Map::demo()) };
    let saved = map::saved().into_iter().map(|path| Entry {
        file: path.file_name().map(|name| name.to_string_lossy().into_owned()),
        map: std::fs::read_to_string(&path)
            .map_err(|error| (error.to_string(), error.to_string()))
            .and_then(|text| Map::parse(&text)),
    });
    std::iter::once(demo).chain(saved).collect()
}

/// La parte visible de la lista, corrida lo justo para que se vea la elegida.
pub fn scroll(first: usize, cursor: usize, count: usize) -> usize {
    // El renglón que sigue a los mapas es «Volver»: ahí la lista se queda en el final.
    let cursor = cursor.min(count.saturating_sub(1));
    first.clamp((cursor + 1).saturating_sub(SHOWN), cursor).min(count.saturating_sub(SHOWN))
}

/// Dibuja la lista. Los nombres los pone cada uno, así que van con la letra del sistema.
pub fn spawn(column: &mut ChildSpawnerCommands, menu: &Menu, assets: &AssetServer, lang: Lang) {
    let count = menu.maps.len();
    let more = |column: &mut ChildSpawnerCommands, hidden: usize, way: (&str, &str)| {
        let text = if hidden > 0 { format!("{hidden} {}", lang.of(way)) } else { String::new() };
        column.spawn(Node { height: u(18.0), ..default() }).with_child(words(text, 14.0, CREAM.with_alpha(0.62)));
    };
    more(column, menu.first, ("more above", "más arriba"));
    for (index, entry) in menu.maps.iter().enumerate().skip(menu.first).take(SHOWN) {
        let row =
            Node { width: u(760.0), height: u(54.0), align_items: AlignItems::Center, overflow: Overflow::clip_x(), ..default() };
        let glow = (index == menu.cursor()) as u32 as f32;
        column.spawn((Item { index, glow }, Press::Choice(index), row)).with_children(|row| {
            row.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|lines| {
                let fade = if entry.map.is_ok() { 1.0 } else { 0.5 };
                lines.spawn((words(entry.name(), 27.0, CREAM), MapName { index, fade }));
                lines.spawn(words(entry.details(lang), 14.5, CREAM.with_alpha(0.62 * fade)));
            });
            if entry.map.as_ref().is_ok_and(|map| *map == menu.map) {
                // El que está puesto.
                let node = Node { height: u(24.0), margin: UiRect::left(u(18.0)), flex_shrink: 0.0, ..default() };
                row.spawn((picture(assets, "check").with_color(AMBER), node));
            }
        });
    }
    more(column, count - (menu.first + SHOWN).min(count), ("more below", "más abajo"));
}

/// El nombre de un mapa en la lista, que se ilumina al elegirlo.
#[derive(Component)]
pub struct MapName {
    pub index: usize,
    pub fade: f32,
}

/// Qué opción es un renglón de la pantalla de mapas.
pub fn choices(count: usize) -> Vec<Choice> {
    (0..count).map(Choice::Map).chain([Choice::Back]).collect()
}

#[cfg(test)]
pub fn sample(names: &[&str]) -> Vec<Entry> {
    let entry = |name: &&str| {
        let map = if name.is_empty() {
            Err(("broken".into(), "roto".into()))
        } else {
            Ok(Map { name: name.to_string(), ..Map::new(1) })
        };
        Entry { file: Some(format!("{name}.ron")), map }
    };
    std::iter::once(Entry { file: None, map: Ok(Map::demo()) }).chain(names.iter().map(entry)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_scrolls_only_when_needed() {
        assert_eq!((scroll(0, 0, 3), scroll(0, 3, 3)), (0, 0));
        // Diez mapas: se corre al salir por abajo, y no vuelve hasta salir por arriba.
        let mut first = 0;
        let seen: Vec<usize> = [0, 5, 6, 9, 10, 9, 5, 4, 3, 0]
            .map(|cursor| {
                first = scroll(first, cursor, 10);
                first
            })
            .to_vec();
        assert_eq!(seen, [0, 0, 1, 4, 4, 4, 4, 4, 3, 0]);
        assert_eq!(scroll(4, 0, 0), 0);
    }

    #[test]
    fn maps_with_the_same_name_are_told_apart() {
        let entries = sample(&["Kasserine"]);
        assert_eq!(entries[0].details(Lang::English), "4 tanks to destroy  ·  you drive the Panzer II  ·  the demo map");
        assert_eq!(entries[1].details(Lang::Spanish), "Sin enemigos: recorrido libre  ·  manejás el Panzer II  ·  Kasserine.ron");
        assert!(sample(&[""])[1].details(Lang::Spanish).starts_with("No se puede jugar"));
        // Los de verdad se leen todos.
        assert!(library().iter().all(|entry| entry.map.is_ok() && !entry.name().is_empty()));
    }
}
