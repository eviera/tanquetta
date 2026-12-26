// Suelo del desierto: mezcla arena, pedregullo y roca según pendiente, altura y ruido.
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

    let flat_tilt = mix(sand.tilt * 0.65, gravel.tilt * 1.1, gravel_w);
    let flat_n = normalize(n + vec3(flat_tilt.x, 0.0, -flat_tilt.y));
    let cliff_n = normalize(n + rock_n * mix(1.2, 0.6, distance_fade));
    let ao = mix(mix(sand.ao, gravel.ao, gravel_w), rock_ao, rock_w);

    pbr_input.material.base_color = vec4(color, 1.0);
    pbr_input.material.perceptual_roughness = 0.94;
    pbr_input.N = normalize(mix(flat_n, cliff_n, rock_w));
    pbr_input.diffuse_occlusion *= vec3(mix(1.0, ao, 0.8));

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
