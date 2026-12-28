//! Objetivo de la partida: dejar fuera de combate a los tanques que el mapa marca. Lleva la cuenta, anuncia la victoria y permite
//! empezar de nuevo.

use bevy::prelude::*;

use crate::{
    controls::Player,
    damage::Dying,
    lang::Lang,
    weapons::{Armament, Fired, Impact},
    world::{Restart, Restarting},
};

/// Segundos entre el último tanque y el cartel, para ver cómo termina.
const SAVOUR: f32 = 4.0;
/// Calibre desde el que un tiro cuenta como de cañón, en metros.
const CANNON: f32 = 0.015;

/// Tanque que hay que dejar fuera de combate.
#[derive(Component)]
pub struct Objective;

#[derive(Resource, Default, Debug)]
pub struct Mission {
    pub total: usize,
    pub destroyed: usize,
    /// Segundos de partida hasta ahora, o hasta la victoria.
    pub time: f32,
    /// Segundos desde que cayó el último.
    since: Option<f32>,
    shots: u32,
    hits: u32,
}

impl Mission {
    /// Si ya se muestra el cartel de victoria.
    pub fn won(&self) -> bool {
        self.since.is_some_and(|since| since > SAVOUR)
    }

    fn summary(&self, lang: Lang) -> String {
        let seconds = self.time as u32;
        // Un tiro que rebota puede pegar dos veces.
        let hits = self.hits.min(self.shots);
        let share = 100.0 * hits as f32 / self.shots.max(1) as f32;
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let (total, shots) = (self.total, self.shots);
        let down = match total {
            1 => lang.of(("The enemy tank was knocked out", "El tanque enemigo quedó fuera de combate")).into(),
            _ => lang.of((
                format!("All {total} enemy tanks knocked out"),
                format!("Los {total} tanques enemigos quedaron fuera de combate"),
            )),
        };
        lang.of((
            format!("{down} in {time}\nCannon shots: {shots}     Hits: {hits} ({share:.0}%)\n\nEnter or Menu: play again"),
            format!(
                "{down} en {time}\nTiros de cañón: {shots}     Aciertos: {hits} ({share:.0} %)\n\nEnter o Menú: jugar de nuevo"
            ),
        ))
    }
}

/// La cuenta, sin nada en pantalla.
pub struct MissionPlugin;

impl Plugin for MissionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mission>().add_message::<Restart>().add_systems(Update, keep_score.after(Restarting));
    }
}

pub struct MissionHudPlugin;

impl Plugin for MissionHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_signs)
            .add_systems(Update, (update_signs.after(keep_score), name_victory.run_if(resource_changed::<Lang>)));
    }
}

fn keep_score(
    time: Res<Time>,
    mut restarts: MessageReader<Restart>,
    mut fired: MessageReader<Fired>,
    mut impacts: MessageReader<Impact>,
    mut mission: ResMut<Mission>,
    targets: Query<Has<Dying>, With<Objective>>,
    players: Query<(), With<Player>>,
) {
    if restarts.read().count() > 0 {
        *mission = Mission::default();
        fired.clear();
        impacts.clear();
        return;
    }
    let shots = fired.read().filter(|shot| shot.caliber > CANNON).count() as u32;
    let hits = impacts
        .read()
        .filter(|impact| impact.caliber > CANNON && impact.target.is_some_and(|tank| !players.contains(tank)))
        .count() as u32;
    mission.total = targets.iter().len();
    mission.destroyed = targets.iter().filter(|&dying| dying).count();
    if mission.destroyed < mission.total {
        mission.since = None;
    }
    if let Some(since) = &mut mission.since {
        *since += time.delta_secs();
        return;
    }
    mission.shots += shots;
    mission.hits += hits;
    mission.time += time.delta_secs();
    if mission.total > 0 && mission.destroyed == mission.total {
        mission.since = Some(0.0);
    }
}

#[derive(Component)]
struct Tally;
#[derive(Component)]
struct Banner;
#[derive(Component)]
struct Victory;
#[derive(Component)]
struct Summary;

fn spawn_signs(mut commands: Commands) {
    let text = |size: f32, color: Color| {
        (Text::default(), TextFont::from(FontSource::sans_serif()).with_font_size(FontSize::Px(size)), TextColor(color))
    };
    let white = Color::srgba(1.0, 1.0, 1.0, 0.92);
    let shade = |alpha: f32| BackgroundColor(Color::srgba(0.0, 0.0, 0.0, alpha));
    commands.spawn((
        Tally,
        text(15.0, white),
        TextLayout::justify(Justify::Right),
        shade(0.42),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            padding: UiRect::axes(px(10), px(7)),
            ..default()
        },
    ));
    commands
        .spawn((
            Banner,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                top: percent(20),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|banner| {
            banner
                .spawn((
                    shade(0.62),
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(12),
                        padding: UiRect::axes(px(44), px(26)),
                        border_radius: BorderRadius::all(px(6)),
                        ..default()
                    },
                ))
                .with_children(|panel| {
                    panel.spawn((Victory, text(46.0, Color::srgb(1.0, 0.82, 0.38))));
                    panel.spawn((Summary, text(18.0, white), TextLayout::justify(Justify::Center)));
                });
        });
}

fn name_victory(lang: Res<Lang>, mut title: Single<&mut Text, With<Victory>>) {
    title.0 = lang.of(("VICTORY", "VICTORIA")).into();
}

fn update_signs(
    mission: Res<Mission>,
    lang: Res<Lang>,
    player: Query<&Armament, With<Player>>,
    mut tally: Single<&mut Text, (With<Tally>, Without<Summary>)>,
    mut banner: Single<&mut Visibility, With<Banner>>,
    mut summary: Single<&mut Text, (With<Summary>, Without<Tally>)>,
) {
    let dry = player.iter().any(|armament| (0..armament.slots() - 1).all(|slot| armament.remaining(slot) == 0));
    // Un mapa puede no tener enemigos: es para recorrerlo.
    let mut line = match mission.total {
        0 => lang.of(("No enemies: free roam", "Sin enemigos: recorrido libre")).into(),
        total => {
            let down = mission.destroyed;
            lang.of((format!("Tanks knocked out: {down} of {total}"), format!("Tanques fuera de combate: {down} de {total}")))
        }
    };
    if dry && mission.since.is_none() {
        line += lang.of(("\nOut of cannon ammunition. F5: restart", "\nCañón sin munición. F5: empezar de nuevo"));
    }
    tally.set_if_neq(Text(line));
    let shown = if mission.won() { Visibility::Inherited } else { Visibility::Hidden };
    if banner.set_if_neq(shown) && mission.won() {
        summary.0 = mission.summary(*lang);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use armor::Fate;
    use bevy::time::TimeUpdateStrategy;

    use super::*;

    #[test]
    fn four_tanks_down_is_a_victory_and_restarting_clears_it() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, MissionPlugin))
            .add_message::<Fired>()
            .add_message::<Impact>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)));
        let tanks: Vec<Entity> = (0..4).map(|_| app.world_mut().spawn(Objective).id()).collect();
        // Uno que no cuenta.
        app.world_mut().spawn(Dying::new(Fate::Burn));
        let shot = |caliber| Fired { muzzle: Vec3::ZERO, direction: Vec3::X, caliber, round: String::new(), carrier: Vec3::ZERO };
        app.world_mut().write_message(shot(0.02));
        app.world_mut().write_message(shot(0.00792));
        app.update();
        for (i, &tank) in tanks.iter().enumerate() {
            assert_eq!(app.world().resource::<Mission>().destroyed, i);
            app.world_mut().entity_mut(tank).insert(Dying::new(Fate::Burn));
            app.update();
        }
        let mission = app.world().resource::<Mission>();
        assert!(mission.destroyed == 4 && !mission.won() && mission.shots == 1);
        (0..45).for_each(|_| app.update());
        let mission = app.world().resource::<Mission>();
        assert!(mission.won() && mission.time < 1.0);

        // Aunque los tanques viejos tarden un cuadro en irse, la victoria no vuelve.
        app.world_mut().write_message(Restart);
        app.update();
        app.update();
        tanks.iter().for_each(|&tank| app.world_mut().entity_mut(tank).despawn());
        (0..4).for_each(|_| _ = app.world_mut().spawn(Objective));
        (0..60).for_each(|_| app.update());
        let mission = app.world().resource::<Mission>();
        assert!(!mission.won() && mission.destroyed == 0 && mission.time > 5.0);
    }
}
