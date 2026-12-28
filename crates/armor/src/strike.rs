use ballistics::Kind as Ammunition;
use glam::{DQuat, DVec3};

use crate::{Armor, Kind, Mount, Part, Penetrator, Side};

/// Energía de un gramo de explosivo, en joules.
const EXPLOSIVE: f64 = 4600.0;
/// Alcance de las esquirlas contra lo que está afuera del blindaje, en metros, para los 6,2 g de explosivo de una de 2 cm. Crece con la
/// raíz cúbica de la carga.
const BLAST: (f64, f64) = (0.55, 6.2);
/// Parte de la energía de una carga hueca que se lleva el chorro de cobre. ESTIMADO.
const JET: f64 = 0.10;

/// Dónde está la torreta: eje de giro y ángulo, positivo hacia la izquierda.
#[derive(Clone, Copy, Debug)]
pub struct Turret {
    pub pivot: DVec3,
    pub yaw: f64,
}

/// Un impacto, en los ejes del tanque.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub part: Part,
    /// De qué lado, si pegó en una oruga o una rueda.
    pub side: Option<Side>,
    pub point: DVec3,
    /// Hacia dónde iba el proyectil.
    pub direction: DVec3,
    /// Perpendicular a la chapa, hacia afuera.
    pub normal: DVec3,
    pub speed: f64,
    pub turret: Turret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ricochet,
    /// Pegó y no pasó.
    Stopped,
    /// No pasó, pero desprendió esquirlas adentro.
    Partial,
    Penetrated,
    /// Explotó contra la chapa sin atravesarla.
    Burst,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub verdict: Verdict,
    pub plate: String,
    /// Espesor real y equivalente por la inclinación, en milímetros.
    pub thickness: f64,
    pub effective: f64,
    /// Lo que podía perforar, en milímetros.
    pub capacity: f64,
    /// Grados desde la perpendicular.
    pub angle: f64,
    /// Joules al llegar, con el explosivo.
    pub energy: f64,
    /// Pegó en una oruga o una rueda, y no pasó de ahí.
    pub running_gear: bool,
    /// (pieza, joules recibidos)
    pub damage: Vec<(usize, f64)>,
    /// Lo que recorrió el proyectil adentro del tanque, desde la chapa hasta donde se frenó. En los ejes del tanque.
    pub core: Option<(DVec3, DVec3)>,
    /// Lo mismo, para cada esquirla.
    pub splinters: Vec<(DVec3, DVec3)>,
}

impl Report {
    fn hurt(&mut self, component: usize, energy: f64) {
        match self.damage.iter_mut().find(|(i, _)| *i == component) {
            Some((_, total)) => *total += energy,
            None => self.damage.push((component, energy)),
        }
    }
}

/// Resuelve un impacto. `roll` da números al azar entre 0 y 1.
pub fn strike(armor: &Armor, penetrator: &Penetrator, hit: &Hit, roll: &mut dyn FnMut() -> f64) -> Report {
    let spin = DQuat::from_rotation_y(-hit.turret.yaw);
    // Pasa del casco a los ejes de la torreta.
    let on_turret = |point: DVec3| spin * (point - hit.turret.pivot);
    let turning = matches!(hit.part, Part::Turret | Part::Gun);
    let direction = hit.direction.normalize_or(DVec3::NEG_Z);
    let (point, normal) = if turning { (on_turret(hit.point), spin * hit.normal) } else { (hit.point, hit.normal) };

    let plate = armor.plate(hit.part, point, normal);
    let mut layers = plate.map_or(&[][..], |plate| plate.against(penetrator.kind));
    let cosine = (-direction.dot(hit.normal.normalize_or(-direction))).clamp(0.0, 1.0);
    let angle = cosine.acos();
    let mut slope = penetrator.slope(angle);

    // Las chapas y los proyectiles no son todos iguales: unos puntos porcentuales de diferencia entre tiros.
    let quality = 1.0 + 0.04 * normal_roll(roll);
    let mut speed = hit.speed;
    let mut left = 1.0;
    let mut closeness = f64::INFINITY;
    let mut pass = |layers: &[f64], slope: f64, speed: &mut f64, left: &mut f64| {
        layers.iter().all(|layer| {
            closeness = penetrator.capacity(*speed) * *left * quality / (layer * slope);
            penetrator.pass(layer * slope / quality, speed, left)
        })
    };
    let through = pass(layers, slope, &mut speed, &mut left);
    let mut plate = plate;
    let mut running_gear = matches!(hit.part, Part::Track | Part::Wheel);
    // Detrás de la oruga está el casco. A una de 2 cm no le queda con qué pasarlo; a una de 75 mm, sí. El chorro de una carga hueca
    // también sigue.
    if running_gear && through && penetrator.kind != Ammunition::Explosive {
        let outward = DVec3::X * hit.point.x.signum();
        if let Some(hull) = armor.plate(Part::Hull, hit.point, outward) {
            let behind = penetrator.slope((-direction.dot(outward)).clamp(0.0, 1.0).acos());
            let inner = hull.against(penetrator.kind);
            let (mut slower, mut shorter) = (speed, left);
            if pass(inner, behind, &mut slower, &mut shorter) {
                (speed, left, plate, layers, slope, running_gear) = (slower, shorter, Some(hull), inner, behind, false);
            }
        }
    }
    let thickness = layers.iter().sum::<f64>();

    let explosive = penetrator.kind.explodes();
    let energy = penetrator.energy(hit.speed) + penetrator.explosive * EXPLOSIVE;
    let (first, span) = penetrator.bounce();
    let steepness = (angle.to_degrees() - first) / span;
    let verdict = match through {
        true => Verdict::Penetrated,
        false if explosive => Verdict::Burst,
        false if roll() < steepness => Verdict::Ricochet,
        false if closeness > 0.93 => Verdict::Partial,
        false => Verdict::Stopped,
    };
    let mut report = Report {
        verdict,
        plate: plate.map_or_else(|| "exterior".into(), |plate| plate.name.clone()),
        thickness,
        effective: thickness * slope,
        capacity: penetrator.capacity(hit.speed),
        angle: angle.to_degrees(),
        energy,
        running_gear,
        damage: Vec::new(),
        core: None,
        splinters: Vec::new(),
    };

    outside(armor, hit, &mut report, on_turret, penetrator.explosive);
    // Atravesar una oruga y nada más no es llegar adentro.
    if !report.running_gear {
        let inside = match verdict {
            // Una carga hueca explota afuera: adentro llega lo que queda del chorro.
            Verdict::Penetrated if penetrator.kind == Ammunition::ShapedCharge => energy * JET * left,
            Verdict::Penetrated if explosive => penetrator.energy(speed) + penetrator.explosive * EXPLOSIVE,
            Verdict::Penetrated => penetrator.energy(speed) * left,
            // Esquirlas de la cara de adentro.
            Verdict::Partial => 0.12 * penetrator.energy(hit.speed),
            _ => 0.0,
        };
        if inside > 0.0 {
            spall(armor, hit, inside, verdict == Verdict::Penetrated, &mut report, on_turret, roll);
        }
    }
    report
}

/// Daño a lo que está afuera del blindaje.
fn outside(armor: &Armor, hit: &Hit, report: &mut Report, on_turret: impl Fn(DVec3) -> DVec3, explosive: f64) {
    let grazing = if report.verdict == Verdict::Ricochet { 0.25 } else { 1.0 };
    for (i, component) in armor.components.iter().enumerate().filter(|(_, component)| component.exposed) {
        let share = if let Kind::Track(side) = component.kind {
            let struck = matches!(hit.part, Part::Track | Part::Wheel) && hit.side == Some(side);
            if struck { 1.0 } else { 0.0 }
        } else {
            let local = if component.mount == Mount::Turret { on_turret(hit.point) } else { hit.point };
            let reach = if explosive > 0.0 { BLAST.0 * (explosive / BLAST.1).cbrt() } else { 0.04 };
            (1.0 - component.distance(local) / reach).max(0.0)
        };
        if share > 0.0 {
            report.hurt(i, report.energy * share * grazing);
        }
    }
}

/// Lo que pasa del lado de adentro: el proyectil sigue derecho y arrastra un cono de esquirlas.
fn spall(
    armor: &Armor,
    hit: &Hit,
    energy: f64,
    projectile: bool,
    report: &mut Report,
    on_turret: impl Fn(DVec3) -> DVec3,
    roll: &mut dyn FnMut() -> f64,
) {
    let axis = hit.direction.normalize_or(DVec3::NEG_Z);
    let origin = hit.point + axis * 0.02;
    // Piezas que cruza un rayo, de la más cercana a la más lejana.
    let crossed = |direction: DVec3| {
        let turned = on_turret(origin + direction) - on_turret(origin);
        let mut found: Vec<(f64, usize)> = armor
            .components
            .iter()
            .enumerate()
            .filter(|(_, component)| !component.exposed)
            .filter_map(|(i, component)| {
                let entry = match component.mount {
                    Mount::Hull => component.entry(origin, direction),
                    Mount::Turret => component.entry(on_turret(origin), turned),
                };
                entry.filter(|&distance| distance < 4.0).map(|distance| (distance, i))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    };
    if projectile {
        // El proyectil deja la mitad de lo que le queda en cada cosa que atraviesa.
        let mut left = energy * 0.65;
        // Para dibujarlo: llega hasta la última pieza a la que le quedaba con qué dañar.
        let mut reach = None;
        for (distance, i) in crossed(axis) {
            if left > 0.1 * energy {
                reach = Some(distance + 0.15);
            }
            report.hurt(i, left / 2.0);
            left /= 2.0;
        }
        report.core = Some((hit.point, origin + axis * reach.unwrap_or(1.5)));
    }
    let count = 5 + (energy / 2000.0).min(9.0) as usize;
    let share = energy * if projectile { 0.35 } else { 1.0 } / count as f64;
    let (side, up) = axis.any_orthonormal_pair();
    for k in 0..count {
        let spread = 0.45 * roll().sqrt();
        let (sin, cos) = (std::f64::consts::TAU * roll()).sin_cos();
        let direction = (axis + (side * cos + up * sin) * spread).normalize();
        // Las que no encuentran nada se pierden de vista, unas antes que otras.
        let mut reach = 0.7 + 0.6 * (k as f64 * 0.618).fract();
        if let Some(&(distance, i)) = crossed(direction).first() {
            report.hurt(i, share);
            reach = distance;
        }
        report.splinters.push((hit.point, origin + direction * reach));
    }
}

/// Valor de una distribución normal estándar.
fn normal_roll(roll: &mut dyn FnMut() -> f64) -> f64 {
    (-2.0 * (1.0 - roll()).max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * roll()).cos()
}
