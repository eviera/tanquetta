// Suelo: mezcla arena, pedregullo y roca (o pasto, prado y roca con musgo) según pendiente, altura y ruido. Encima van los cultivos de
// cada lote y, en el pueblo, las calles: barro con charcos y huellas, asfalto cuarteado y adoquines.
// Cada textura se muestrea en dos orientaciones y dos escalas para que no se note la repetición.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var sand_color: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var terrain_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var sand_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var gravel_color: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var gravel_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var rock_color: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var rock_normal: texture_2d<f32>;
// Distancia al barro, al asfalto, a la plaza y a las paredes.
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var town_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var street_color: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var street_normal: texture_2d_array<f32>;
// Trigo, tierra arada, pasto alto y setos.
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var fields: texture_2d<f32>;
// Distancia a las carreteras, y barro de las manzanas verdes.
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var roads: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var map_sampler: sampler;

struct Place {
    corner: vec2<f32>,
    span: f32,
    green: f32,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var<uniform> place: Place;

// Los mismos que en `terrain.rs`.
const REACH: f32 = 6.0;
const FIELDS: f32 = 4000.0;
const ROADS: f32 = 6000.0;
const ROADSIDE: f32 = 12.0;

const MUD: i32 = 0;
const ASPHALT: i32 = 1;
const COBBLES: i32 = 2;

struct Layer {
    color: vec3<f32>,
    // Inclinación de la normal en el plano de la textura.
    tilt: vec2<f32>,
    ao: f32,
}

// Con enteros: las variantes con fract() casi se repiten cada pocas celdas y dejan una trama visible.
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

fn fbm(p: vec2<f32>) -> f32 {
    return 0.533 * noise(p) + 0.267 * noise(p * 2.03 + 17.1) + 0.133 * noise(p * 4.01 + 5.7) + 0.067 * noise(p * 8.05 + 3.3);
}

fn sample_layer(color: texture_2d<f32>, normal: texture_2d<f32>, uv: vec2<f32>, blend: f32, distance_fade: f32, horizon_fade: f32) -> Layer {
    // Segunda muestra rotada 37°, elegida por ruido.
    const C: f32 = 0.7986;
    const S: f32 = 0.6018;
    let uv_b = vec2(C * uv.x - S * uv.y, S * uv.x + C * uv.y) * 0.83 + 0.37;
    let far_uv = uv * 0.137;
    // A cientos de metros se usa una escala todavía mayor.
    let horizon_uv = vec2(C * uv.x + S * uv.y, C * uv.y - S * uv.x) * 0.0171;

    let near = mix(textureSample(color, terrain_sampler, uv).rgb, textureSample(color, terrain_sampler, uv_b).rgb, blend);
    // A lo lejos queda casi el color promedio (el último mipmap, de un solo píxel); la variación la pone el ruido, que no se repite.
    let average = textureSampleLevel(color, terrain_sampler, uv, 16.0).rgb;
    let detail = mix(textureSample(color, terrain_sampler, far_uv).rgb, textureSample(color, terrain_sampler, horizon_uv).rgb, 0.5);
    let far = mix(detail, average, mix(0.72, 0.96, horizon_fade));

    let a = textureSample(normal, terrain_sampler, uv).rgb;
    let b = textureSample(normal, terrain_sampler, uv_b).rgb;
    let c = textureSample(normal, terrain_sampler, far_uv).rgb;
    let tilt_a = a.xy * 2.0 - 1.0;
    let raw_b = b.xy * 2.0 - 1.0;
    // Se deshace la rotación (la V de la textura crece hacia abajo).
    let tilt_b = vec2(C * raw_b.x - S * raw_b.y, S * raw_b.x + C * raw_b.y);
    let near_tilt = mix(tilt_a, tilt_b, blend);

    var layer: Layer;
    layer.color = mix(near, far, max(distance_fade * 0.92, horizon_fade));
    // El relieve se atenúa con la distancia: repetido, se leería como surcos.
    layer.tilt = (near_tilt + (c.xy * 2.0 - 1.0) * 0.3) * (1.0 - 0.8 * distance_fade) * (1.0 - horizon_fade);
    layer.ao = mix(mix(a.z, b.z, blend), c.z, distance_fade) * (1.0 - horizon_fade) + 0.8 * horizon_fade;
    return layer;
}

// Una textura de la calle. Las derivadas vienen calculadas de afuera: así se puede leer solo donde hace falta.
fn street(index: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, distance_fade: f32) -> Layer {
    let color = textureSampleGrad(street_color, terrain_sampler, uv, index, dx, dy);
    let bumps = textureSampleGrad(street_normal, terrain_sampler, uv, index, dx, dy).rgb;
    let average = textureSampleLevel(street_color, terrain_sampler, uv, index, 16.0).rgb;
    var layer: Layer;
    layer.color = mix(color.rgb, average, distance_fade * 0.45);
    layer.tilt = (bumps.xy * 2.0 - 1.0) * (1.0 - 0.7 * distance_fade);
    layer.ao = bumps.z;
    return layer;
}

// Metros hasta el barro, el asfalto, la plaza y las paredes.
fn town_at(p: vec2<f32>) -> vec4<f32> {
    let uv = clamp((p - place.corner) / max(place.span, 1.0), vec2(0.0), vec2(1.0));
    return (textureSampleLevel(town_map, map_sampler, uv, 0.0) - 0.5) * 2.0 * REACH;
}

struct Surface {
    color: vec3<f32>,
    tilt: vec2<f32>,
    ao: f32,
    rough: f32,
}

fn over(under: Surface, layer: Layer, rough: f32, weight: f32) -> Surface {
    return Surface(
        mix(under.color, layer.color, weight),
        mix(under.tilt, layer.tilt, weight),
        mix(under.ao, layer.ao, weight),
        mix(under.rough, rough, weight),
    );
}

// Las calles y los patios del pueblo, sobre el suelo que ya había.
fn paint_town(ground: Surface, p: vec2<f32>, near: vec4<f32>, green: f32, dx: vec2<f32>, dy: vec2<f32>, distance_fade: f32) -> Surface {
    let rough_edge = (fbm(p / 1.7 + 7.0) - 0.5) * 2.4;
    let patches = fbm(p / 5.3 + 70.0);
    var out = ground;

    // Tierra pisada alrededor de las casas y al borde de las calles.
    let mud = street(MUD, p / 2.7, dx / 2.7, dy / 2.7, distance_fade);
    let street_edge = min(near.x, near.y);
    let worn = smoothstep(4.6, 0.4, min(near.w + 0.6, street_edge + 1.0) + rough_edge * 1.1);
    var dry = mud;
    dry.color = mud.color * vec3(1.42, 1.34, 1.22);
    dry.tilt = mud.tilt * 0.6;
    out = over(out, dry, 0.95, worn * 0.86);

    // Una manzana verde: pasto pisado, y barro donde se gastó.
    let bare = smoothstep(0.52, 0.86, green + rough_edge * 0.10) * smoothstep(0.0, 0.4, green);
    if bare > 0.0 {
        var field = mud;
        let wetness = smoothstep(0.42, 0.62, patches);
        field.color = mud.color * mix(1.25, 0.70, wetness);
        out = over(out, field, mix(0.92, 0.55, wetness), bare * 0.94);
    }

    // Barro: dos huellas hondas a lo largo de la calle y charcos donde está más bajo.
    let mud_w = smoothstep(0.7, -0.6, near.x + rough_edge * 0.8);
    if mud_w > 0.0 {
        // La calle mide 8,2 m: las huellas van a poco más de un metro del medio.
        let across = near.x + 3.0 + (noise(p / 6.0) - 0.5) * 1.1;
        let rut = exp(-across * across * 5.0) * (0.45 + 0.75 * noise(p / 4.1 + 9.0));
        let slope = vec2(town_at(p + vec2(0.7, 0.0)).x - near.x, town_at(p + vec2(0.0, 0.7)).x - near.x) / 0.7;
        let low = rut * 0.75 + (0.62 - patches) * 1.25;
        let puddle = smoothstep(0.52, 0.66, low) * (1.0 - 0.25 * distance_fade);
        let damp = smoothstep(0.05, 0.5, low);
        var wet = mud;
        wet.color = mix(mud.color * 1.12, mud.color * 0.58, damp);
        wet.color = mix(wet.color, mud.color * 0.34, puddle);
        wet.tilt = (mud.tilt * 1.35 + slope * rut * across * 3.2 * (1.0 - distance_fade)) * (1.0 - puddle * 0.97);
        out = over(out, wet, mix(mix(0.88, 0.5, damp), 0.09, puddle), mud_w);
    }

    // Adoquines: la plaza y las veredas de la calle principal.
    let walk = smoothstep(2.35, 2.05, near.y + rough_edge * 0.12) * smoothstep(6.0, 5.0, abs(near.w - 0.0));
    let cobbles_w = max(smoothstep(0.12, -0.12, near.z), walk) * smoothstep(-0.4, 0.5, near.x + rough_edge * 0.7);
    if cobbles_w > 0.0 {
        var cobbles = street(COBBLES, p / 1.9, dx / 1.9, dy / 1.9, distance_fade);
        // Con tierra entre las piedras, y más donde se pisa poco.
        let dirt = smoothstep(0.45, 0.75, patches) * 0.55;
        cobbles.color = mix(cobbles.color * (0.88 + 0.24 * patches), mud.color * 1.25, dirt);
        out = over(out, cobbles, 0.82, cobbles_w);
    }

    let paved_w = smoothstep(0.14, -0.14, near.y + rough_edge * 0.10);
    if paved_w > 0.0 {
        var asphalt = street(ASPHALT, p / 3.6, dx / 3.6, dy / 3.6, distance_fade);
        // Barro que trajeron las ruedas, sobre todo en los bordes y en los cruces.
        let carried = smoothstep(0.50, 0.80, patches + 0.32 * smoothstep(-2.2, 0.0, near.y) + 0.45 * smoothstep(2.0, -4.0, near.x));
        asphalt.color = mix(asphalt.color * (0.86 + 0.28 * patches), mud.color * 0.95, carried * 0.8);
        asphalt.tilt = mix(asphalt.tilt, mud.tilt * 0.6, carried);
        out = over(out, asphalt, mix(0.80, 0.90, carried), paved_w);
    }
    // Cordón de piedra entre el asfalto y la vereda.
    let curb = smoothstep(0.10, 0.03, abs(near.y - 0.17)) * smoothstep(0.0, 0.5, near.x) * smoothstep(5.9, 5.0, near.w) * (1.0 - distance_fade);
    out.color = mix(out.color, vec3(0.30, 0.29, 0.27), curb * 0.8);
    // Al pie de las paredes hay humedad y sombra.
    out.color *= mix(0.72, 1.0, smoothstep(0.0, 0.7, near.w));
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let range = distance(view.world_position.xyz, p);
    let distance_fade = smoothstep(8.0, 75.0, range);
    let horizon_fade = smoothstep(140.0, 650.0, range);

    let macro_a = fbm(p.xz / 63.0);
    let macro_b = fbm(p.xz / 9.0 + 41.0);
    let blend = smoothstep(0.36, 0.64, noise(p.xz / 3.7));

    let sand = sample_layer(sand_color, sand_normal, p.xz / 3.1, blend, distance_fade, horizon_fade);
    let gravel = sample_layer(gravel_color, gravel_normal, p.xz / 2.6, blend, distance_fade, horizon_fade);

    // Roca: proyección lateral según la cara dominante, sin estirarse en los barrancos.
    let side = smoothstep(0.42, 0.58, abs(n.x) / (abs(n.x) + abs(n.z) + 0.0001));
    let rock_x = sample_layer(rock_color, rock_normal, vec2(p.z, -p.y) / 7.0, blend, distance_fade, horizon_fade);
    let rock_z = sample_layer(rock_color, rock_normal, vec2(p.x, -p.y) / 7.0, blend, distance_fade, horizon_fade);
    let rock_c = mix(rock_z.color, rock_x.color, side);
    let rock_ao = mix(rock_z.ao, rock_x.ao, side);
    let rock_n = mix(vec3(rock_z.tilt.x, rock_z.tilt.y, 0.0), vec3(0.0, rock_x.tilt.y, rock_x.tilt.x), side);

    let slope = 1.0 - n.y;
    let rock_w = smoothstep(0.07, 0.20, slope + (macro_b - 0.5) * 0.10);
    let gravel_w = smoothstep(0.42, 0.62, macro_a * 0.72 + macro_b * 0.38 + slope * 1.6);

    // Estratos horizontales en la roca.
    let strata = 0.90 + 0.20 * noise(vec2(p.y * 0.55 + macro_a * 3.0, 0.5));
    // En la roca lejana, vetas y manchas de ruido en lugar de la textura.
    let blotches = 0.78 + 0.44 * fbm(vec2(p.x + p.z, p.y * 2.2) / 21.0);
    var color = mix(sand.color, gravel.color, gravel_w);
    color = mix(color, rock_c * vec3(0.80, 0.77, 0.75) * strata * mix(1.0, blotches, distance_fade), rock_w);
    // Variación amplia de tono: arena más clara en lomas, más tostada en bajos.
    color *= mix(vec3(0.84, 0.82, 0.80), vec3(1.10, 1.08, 1.04), smoothstep(0.25, 0.75, macro_a));
    color *= 0.90 + 0.20 * macro_b;
    color *= 0.93 + 0.14 * fbm(p.xz / 2.3 + 90.0);

    // El campo: cada lote con lo suyo. Más allá de la imagen siguen los pastos.
    let dx = dpdx(p.xz);
    let dy = dpdy(p.xz);
    var furrows = vec2(0.0);
    if place.green > 0.5 {
        color *= 1.22;
        let at = p.xz / FIELDS + 0.5;
        let known = smoothstep(0.0, 0.03, min(min(at.x, at.y), min(1.0 - at.x, 1.0 - at.y)));
        let lot = textureSampleLevel(fields, map_sampler, at, 0.0) * known * (1.0 - rock_w);
        let ragged = fbm(p.xz / 1.3 + 13.0);
        color = mix(color, color * vec3(0.90, 1.10, 0.72), lot.z);
        // Trigo: hileras finas, con manchas donde el viento lo acostó.
        let straw = vec3(0.46, 0.35, 0.145) * (0.62 + 0.7 * ragged) * (0.85 + 0.3 * macro_b);
        color = mix(color, straw, lot.x * 0.92);
        // Tierra arada: surcos que de lejos se pierden.
        let line = dot(p.xz, vec2(0.917, 0.399)) * 7.2 + 1.2 * noise(p.xz / 5.0);
        let soil = vec3(0.165, 0.112, 0.072) * (0.7 + 0.6 * ragged);
        color = mix(color, soil * mix(0.82 + 0.3 * sin(line), 1.0, distance_fade), lot.y * 0.95);
        furrows = vec2(0.917, 0.399) * cos(line) * 0.55 * lot.y * (1.0 - distance_fade);
        // La sombra de los setos que ya no se dibujan.
        color = mix(color, vec3(0.045, 0.062, 0.022), lot.w * mix(0.45, 0.95, smoothstep(400.0, 900.0, range)));
    }

    let flat_tilt = mix(sand.tilt * 0.65, gravel.tilt * 1.1, gravel_w);
    let cliff_n = normalize(n + rock_n * mix(1.2, 0.6, distance_fade));
    var top = Surface(color, flat_tilt + vec2(furrows.x, -furrows.y), mix(mix(sand.ao, gravel.ao, gravel_w), rock_ao, rock_w), 0.94);
    if place.span > 0.0 {
        let on_map = p.xz / ROADS + 0.5;
        // Más allá de la imagen no queda nada.
        let far = max(abs(on_map.x - 0.5), abs(on_map.y - 0.5));
        let road = textureSampleLevel(roads, map_sampler, on_map, 0.0).rg;
        let in_town = (p.xz - place.corner) / place.span;
        var near = vec4(REACH);
        if all(in_town > vec2(0.0)) && all(in_town < vec2(1.0)) {
            near = town_at(p.xz);
        } else if far < 0.499 {
            near.y = min(REACH, (road.r - 0.5) * 2.0 * ROADSIDE);
        }
        if any(near < vec4(REACH * 0.99)) || road.g > 0.0 {
            top = paint_town(top, p.xz, near, road.g, dx, dy, distance_fade);
        }
    }
    let flat_n = normalize(n + vec3(top.tilt.x, 0.0, -top.tilt.y));

    pbr_input.material.base_color = vec4(top.color, 1.0);
    pbr_input.material.perceptual_roughness = top.rough;
    pbr_input.N = normalize(mix(flat_n, cliff_n, rock_w));
    // En el campo verde la luz del cielo rinde más, igual que en las casas (`building.wesl`).
    pbr_input.diffuse_occlusion *= vec3(mix(1.0, top.ao, 0.8)) * mix(vec3(1.0), vec3(1.6, 1.54, 1.44), place.green);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
