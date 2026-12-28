//! Motor de físicas: capas de colisión, paso de simulación y suelo sólido.

use avian3d::prelude::*;
use bevy::prelude::*;

use map::SIZE;

use crate::{
    terrain::{Terrain, horizon_collider},
    world::{LayOut, Scenery},
};

pub const GRAVITY: f32 = 9.81;
/// Pasos de simulación por segundo. La oruga y la suspensión son rígidas y necesitan más que los 64 de Bevy.
pub const TICK_RATE: f64 = 120.0;

#[derive(PhysicsLayer, Clone, Copy, Default)]
pub enum Layer {
    /// Terreno, rocas y restos: todo lo que se puede pisar.
    #[default]
    Ground,
    Tank,
    /// Borde invisible del mapa: frena a los tanques pero no a los proyectiles.
    Edge,
}

/// Plugins que necesitan tanto el juego como los tests sin ventana.
pub struct PhysicsCorePlugin;

impl Plugin for PhysicsCorePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
            .insert_resource(Time::<Fixed>::from_hz(TICK_RATE));
    }
}

/// Suelo del mapa y bordes invisibles.
pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(LayOut, spawn_ground)
            // Arma el primer mapa.
            .add_systems(Startup, (spawn_edges, |world: &mut World| world.run_schedule(LayOut)));
    }
}

pub fn ground_layers() -> CollisionLayers {
    CollisionLayers::new(Layer::Ground, Layer::Tank)
}

pub fn tank_layers() -> CollisionLayers {
    CollisionLayers::new(Layer::Tank, [Layer::Ground, Layer::Tank, Layer::Edge])
}

fn spawn_ground(mut commands: Commands, terrain: Res<Terrain>) {
    commands.spawn((
        Name::new("Suelo"),
        Scenery,
        RigidBody::Static,
        terrain.collider(),
        ground_layers(),
        Friction::new(0.6),
        // Son 2,5 millones de cuadros: dibujarlos con F3 congela el juego.
        DebugRender::none(),
    ));
    commands.spawn((
        Name::new("Montañas"),
        Scenery,
        RigidBody::Static,
        horizon_collider(terrain.shape()),
        ground_layers(),
        Friction::new(0.6),
        DebugRender::none(),
    ));
}

/// Son los mismos en todos los mapas.
fn spawn_edges(mut commands: Commands) {
    let (edge, height, thickness) = (SIZE / 2.0 - 10.0, 400.0, 4.0);
    for (x, z) in [(edge, 0.0), (-edge, 0.0), (0.0, edge), (0.0, -edge)] {
        let size = if x == 0.0 { Vec3::new(SIZE, height, thickness) } else { Vec3::new(thickness, height, SIZE) };
        commands.spawn((
            Name::new("Borde del mapa"),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_xyz(x, 0.0, z),
            CollisionLayers::new(Layer::Edge, Layer::Tank),
            Friction::new(0.1),
        ));
    }
}
