// Huella de una oruga. No tapa la arena: la multiplica por cuánta luz recibe el relieve de la huella respecto del suelo liso, así
// conserva la textura, el color y las sombras que ya tenía abajo.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{globals, lights, view},
};

struct Trail {
    // Mitad del ancho de la oruga, en metros.
    half_width: f32,
    // Largo de un eslabón, en metros.
    pitch: f32,
    // Cuánto se quiebra el dibujo en V: 0 es una barra recta.
    chevron: f32,
    // Segundos que tarda en borrarse, y desde cuándo empieza.
    lifetime: f32,
    fade_from: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> trail: Trail;

// El reloj de los shaders vuelve a cero cada hora.
const CLOCK: f32 = 3600.0;

fn hash(p: vec2<f32>) -> f32 {
    let q = bitcast<vec2<u32>>(vec2<i32>(p));
    var h = q.x * 0x9E3779B1u + q.y * 0x85EBCA77u;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

// Altura del suelo pisado, en metros. `p.x` va a lo ancho y `p.y` a lo largo; `detail` apaga los eslabones a lo lejos.
fn relief(p: vec2<f32>, detail: f32) -> f32 {
    // Los bordes se desmoronan un poco.
    let x = abs(p.x) + 0.018 * (noise(p * 11.0) - 0.5);
    let w = trail.half_width;
    let inside = 1.0 - smoothstep(w - 0.018, w + 0.012, x);
    let berm = (x - w - 0.034) / 0.026;
    // Cada eslabón deja un surco angosto donde se clava la garra y una zona plana.
    let along = fract((p.y + trail.chevron * x) / trail.pitch);
    let bar = smoothstep(0.0, 0.20, along) * (1.0 - smoothstep(0.34, 0.60, along));
    return 0.014 * exp(-berm * berm) - inside * (0.020 + 0.013 * bar * detail);
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let p = in.uv;
    let n = normalize(in.world_normal);
    let forward = normalize(in.world_tangent.xyz);
    let right = normalize(cross(forward, n));
    let range = distance(view.world_position.xyz, in.world_position.xyz);
    // Cuando un eslabón ocupa pocos píxeles, su dibujo solo produciría parpadeo.
    let detail = 1.0 - smoothstep(0.18, 0.45, fwidth(p.y) / trail.pitch);
    let step = 0.004;
    let h = relief(p, detail);
    let slope = vec2(relief(p + vec2(step, 0.0), detail) - h, relief(p + vec2(0.0, step), detail) - h) / step;
    let bumped = normalize(n - right * slope.x - forward * slope.y);

    // Luz del cielo respecto de la del sol.
    const SKY: f32 = 0.30;
    let sun = lights.directional_lights[0].direction_to_light;
    var light = (max(dot(bumped, sun), 0.0) + SKY) / (max(dot(n, sun), 0.05) + SKY);
    // La arena apisonada es apenas más oscura, y el fondo de los surcos ve menos cielo.
    light *= 1.0 + 7.5 * min(h, 0.0) + 3.0 * max(h, 0.0);

    let age = fract((globals.time - in.uv_b.x) / CLOCK) * CLOCK;
    let old = 1.0 - smoothstep(trail.fade_from, trail.lifetime, age);
    let patchy = mix(0.7, 1.0, noise(in.world_position.xz * 1.3));
    let edge = 1.0 - smoothstep(trail.half_width + 0.06, trail.half_width + 0.10, abs(p.x));
    let strength = in.uv_b.y * old * patchy * edge * (1.0 - smoothstep(110.0, 210.0, range));

    var out: FragmentOutput;
    out.color = vec4(vec3(mix(1.0, light, strength)), 1.0);
    return out;
}
