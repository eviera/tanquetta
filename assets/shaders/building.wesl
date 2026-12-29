// Las casas. Cada vértice trae su material (uv_b.x, el orden de `Stuff`), un dato propio (uv_b.y: la luz de una ventana), su color y, en la
// transparencia, su altura sobre el piso, para ensuciar las paredes abajo.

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

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var stuff_color: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var stuff_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var stuff_normal: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var signs: texture_2d<f32>;

struct Evening {
    lit: f32,
    pad: vec3<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> evening: Evening;

const PLASTER: i32 = 0;
const OLD_PLASTER: i32 = 1;
const BRICK: i32 = 4;
const TILE: i32 = 5;
const SLATE: i32 = 7;
const GLASS: i32 = 12;
const PLAIN: i32 = 13;
const SIGN: i32 = 14;

fn hash(p: vec2<f32>) -> f32 {
    let q = bitcast<vec2<u32>>(vec2<i32>(floor(p)));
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
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return 0.55 * noise(p) + 0.28 * noise(p * 2.03 + 17.1) + 0.17 * noise(p * 4.01 + 5.7);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let tint = in.color.rgb;
    let above = in.color.a;
    let stuff = i32(in.uv_b.x + 0.5);
    let layer = clamp(stuff, 0, 11);

    // Las texturas se leen siempre: así las derivadas valen en toda la cara.
    let texel = textureSample(stuff_color, stuff_sampler, in.uv, layer);
    let bumps = textureSample(stuff_normal, stuff_sampler, in.uv, layer).rgb;
    let board = textureSample(signs, stuff_sampler, in.uv).rgb;
    let dp1 = dpdx(p);
    let dp2 = dpdy(p);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);

    var color = texel.rgb * tint;
    var rough = clamp(texel.a, 0.25, 1.0);
    var ao = bumps.z;
    var glow = vec3(0.0);
    var normal = n;

    // Coordenadas sobre la pared, para manchas que no se repitan de casa en casa.
    let wall = vec2(p.x + p.z, p.y);
    if stuff < GLASS {
        // Ejes de la textura en el mundo, sin tangentes en la malla.
        let across = cross(dp2, n) * duv1.x + cross(n, dp1) * duv2.x;
        let down = cross(dp2, n) * duv1.y + cross(n, dp1) * duv2.y;
        let scale = inverseSqrt(max(max(dot(across, across), dot(down, down)), 1e-20));
        let tilt = bumps.xy * 2.0 - 1.0;
        let strength = select(1.0, 0.7, stuff == PLASTER);
        normal = normalize(n + (across * tilt.x - down * tilt.y) * scale * strength);

        let upright = 1.0 - smoothstep(0.3, 0.7, abs(n.y));
        let blotches = fbm(wall / vec2(1.9, 2.6));
        color *= 0.84 + 0.32 * blotches;
        if stuff <= OLD_PLASTER {
            // Revoque saltado: abajo se ve el ladrillo, sobre todo cerca del piso.
            let bare = fbm(wall / 0.9 + 31.0) + 0.16 * smoothstep(1.6, 0.0, above);
            let gone = smoothstep(0.735, 0.76, bare + select(0.0, 0.045, stuff == OLD_PLASTER)) * upright;
            let at = wall / 1.15;
            let brick = textureSampleGrad(stuff_color, stuff_sampler, vec2(at.x, -at.y), BRICK, vec2(dp1.x + dp1.z, -dp1.y) / 1.15, vec2(dp2.x + dp2.z, -dp2.y) / 1.15).rgb;
            color = mix(color, brick * 0.95, gone);
            // El borde del revoque, que tiene espesor.
            color *= 1.0 - 0.45 * smoothstep(0.72, 0.745, bare + select(0.0, 0.045, stuff == OLD_PLASTER)) * (1.0 - gone) * upright;
            rough = mix(rough, 0.95, gone);
        }
        // Chorreaduras y humedad que sube desde el suelo.
        let streaks = smoothstep(0.52, 0.85, noise(vec2(wall.x * 3.1, wall.y * 0.32))) * upright;
        color *= 1.0 - 0.22 * streaks;
        let damp = smoothstep(1.5, 0.0, above + (blotches - 0.5) * 1.3) * upright;
        color = mix(color, color * vec3(0.52, 0.48, 0.41), damp * 0.8);
        // En los techos, musgo del lado de la sombra.
        if stuff >= TILE && stuff <= SLATE {
            let moss = smoothstep(0.55, 0.78, fbm(p.xz / 1.4 + 5.0)) * smoothstep(0.2, -0.6, n.z * -1.0) * 0.45;
            color = mix(color, vec3(0.075, 0.085, 0.035), moss);
            color *= 0.82 + 0.36 * hash(vec2(in.uv.x * 7.0, in.uv.y * 9.0));
        }
    } else if stuff == GLASS {
        let id = floor(in.uv.x);
        let at = vec2(fract(in.uv.x), in.uv.y);
        let luck = hash(vec2(id * 7.0 + 3.0, floor(p.x * 0.4) + 13.0 * floor(p.z * 0.4)));
        // Cortinas corridas a los costados, o un visillo entero.
        let side = min(at.x, 1.0 - at.x);
        let open = 0.10 + 0.22 * luck;
        let folds = 0.75 + 0.25 * sin(at.x * 70.0 + luck * 20.0);
        let curtain = max(smoothstep(open + 0.02, open - 0.02, side), select(0.0, 0.55, luck > 0.62)) * select(0.0, 1.0, luck > 0.18);
        color = mix(vec3(0.014, 0.016, 0.018), vec3(0.30, 0.28, 0.24) * folds, curtain * 0.55) * tint;
        rough = 0.10;
        ao = 1.0;
        // Vidrios viejos: no son del todo planos.
        normal = normalize(n + vec3(noise(wall * 3.3) - 0.5, 0.6 * noise(wall * 2.7 + 9.0) - 0.3, noise(wall * 3.3 + 40.0) - 0.5) * 0.045);
        let power = in.uv_b.y * evening.lit;
        // La lámpara cuelga arriba, en el medio del cuarto.
        let lamp = exp(-dot((at - vec2(0.5, 0.35)) * vec2(1.6, 1.3), (at - vec2(0.5, 0.35)) * vec2(1.6, 1.3)) * 2.2);
        let warm = mix(vec3(1.0, 0.50, 0.17), vec3(1.0, 0.66, 0.34), luck);
        glow = warm * power * (0.35 + 0.95 * lamp) * mix(1.0, 0.55 * folds, curtain) * 1.15;
    } else if stuff == PLAIN {
        color = tint * (0.8 + 0.4 * fbm(wall * 2.0));
        rough = 0.62;
        ao = 1.0;
    } else {
        color = board;
        rough = 0.7;
        ao = 1.0;
    }

    pbr_input.material.base_color = vec4(color, 1.0);
    pbr_input.material.perceptual_roughness = rough;
    // Sin exposición: es brillo en la pantalla, como el del fuego.
    pbr_input.material.emissive = vec4(glow, 0.0);
    pbr_input.N = normal;
    // Un pueblo claro se ilumina a sí mismo: la luz rebota de una pared a la otra. `ESTIMADO`, mirando el resultado.
    pbr_input.diffuse_occlusion *= vec3(1.75, 1.66, 1.52) * mix(1.0, ao, 0.85);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
