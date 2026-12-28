// Bocanadas de humo, polvo y fuego. Reciben el sol y la sombra de lo que las rodea, se deshilachan al envejecer y se funden con lo
// que tocan en vez de cortarse contra el suelo.

import bevy_pbr::{
    prepass::utils::prepass_depth,
    render::{
        mesh_view_bindings::{lights, view},
        shadow_sampling::sample_shadow_map_hardware,
        shadows::{get_cascade_index, world_to_directional_light_local},
        view_transformations::{depth_ndc_to_view_z, position_world_to_clip, position_world_to_view},
    },
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var puffs: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var puffs_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var noise: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var noise_sampler: sampler;
// Luz directa y del cielo, respecto de una tarde despejada.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> light: array<vec4<f32>, 2>;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    // Número propio de la bocanada, y cuánto la alumbra el fuego cercano.
    @location(2) extra: vec2<f32>,
    @location(3) right: vec4<f32>,
    @location(4) color: vec4<f32>,
    // Vida gastada, temperatura (−1 si es un pedazo macizo, −2 si es un brillo), sol que le llega y radio.
    @location(5) puff: vec4<f32>,
}

struct Puff {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) extra: vec2<f32>,
    @location(3) @interpolate(flat) right: vec3<f32>,
    @location(4) color: vec4<f32>,
    @location(5) @interpolate(flat) puff: vec4<f32>,
}

// Luz que recibe una superficie clara, en la misma escala que los colores de las partículas.
const FULL_SUN: vec3<f32> = vec3(1.22, 1.08, 0.90);
const BLUE_SKY: vec3<f32> = vec3(0.30, 0.37, 0.48);
// Lo que devuelve la arena iluminada.
const SAND: vec3<f32> = vec3(0.30, 0.21, 0.12);
const FIRE: vec3<f32> = vec3(7.5, 3.5, 0.95);

@vertex
fn vertex(in: Vertex) -> Puff {
    var out: Puff;
    // La malla ya está en coordenadas del mundo.
    out.position = position_world_to_clip(in.position);
    out.world_position = in.position;
    out.uv = in.uv;
    out.extra = in.extra;
    out.right = in.right.xyz;
    out.color = in.color;
    out.puff = in.puff;
    return out;
}

// Sombra del tanque, las rocas y los cerros. Con una sola muestra alcanza: el borde lo disimula el propio humo.
fn sunlit(position: vec3<f32>, view_z: f32) -> f32 {
    let cascade = get_cascade_index(0u, view_z);
    if (cascade >= lights.directional_lights[0].num_cascades) {
        return 1.0;
    }
    let local = world_to_directional_light_local(0u, cascade, vec4(position, 1.0));
    if (local.w == 0.0) {
        return 1.0;
    }
    let layer = i32(lights.directional_lights[0].depth_texture_base_index + cascade);
    return sample_shadow_map_hardware(local.xy, local.z, layer);
}

@fragment
fn fragment(in: Puff) -> @location(0) vec4<f32> {
    let life = in.puff.x;
    let heat = in.puff.y;
    let radius = in.puff.w;
    let seed = in.extra.x;
    let to_eye = normalize(view.world_position.xyz - in.world_position);
    let up = normalize(cross(to_eye, in.right));
    let sun = lights.directional_lights[0].direction_to_light;
    let q = in.uv * 2.0 - 1.0;
    let SUN = FULL_SUN * light[0].rgb;
    let SKY = BLUE_SKY * light[1].rgb;
    let GROUND = SAND * mix(light[1].rgb, light[0].rgb, 0.6);

    if (heat < -1.5) {
        // Chispa, destello o trazadora: solo suma luz.
        return vec4(in.color.rgb * in.color.a * pow(max(1.0 - length(q), 0.0), 2.2), 0.0);
    }
    if (heat < 0.0) {
        // Cascote o pedazo de chapa.
        let round = dot(q, q);
        if (round > 1.0) {
            discard;
        }
        let n = in.right * q.x - up * q.y + to_eye * sqrt(1.0 - round);
        let lit = SUN * max(dot(n, sun), 0.0) + SKY;
        return vec4(in.color.rgb * lit, 1.0) * in.color.a;
    }

    // Se retuerce sobre sí misma mientras vive.
    let flow = textureSample(noise, noise_sampler, in.uv * 0.45 + vec2(seed * 0.37 + life * 0.22, seed * 0.61 - life * 0.30)).rg - 0.5;
    let p = clamp(in.uv + flow * (0.10 + 0.22 * life), vec2(0.004), vec2(0.996));
    let which = u32(seed) % 4u;
    let cell = vec2(f32(which % 2u), f32(which / 2u));
    let puff = textureSample(puffs, puffs_sampler, (cell + p) * 0.5);

    // Al envejecer se abre en jirones: primero desaparece lo menos espeso.
    let body = puff.b * (0.45 + 1.1 * puff.a);
    let worn = 0.03 + 0.36 * life * life;
    var alpha = pow(clamp((body - worn) / 0.85, 0.0, 1.0), 1.25) * in.color.a;

    let view_z = -position_world_to_view(in.world_position).z;
@if(DEPTH_PREPASS) {
    // Se funde con lo que toca, y no llega de golpe a la cara.
    let behind = -depth_ndc_to_view_z(prepass_depth(in.position, 0u));
    alpha *= clamp((behind - view_z) / (0.55 * radius + 0.02), 0.0, 1.0);
}
    alpha *= smoothstep(0.3, 0.9 + 1.6 * radius, view_z);
    if (alpha < 0.003) {
        discard;
    }

    let xy = puff.rg * 2.0 - 1.0;
    let n = in.right * xy.x + up * xy.y + to_eye * sqrt(max(1.0 - dot(xy, xy), 0.0));
    // La luz entra en la nube: también llega algo a los costados.
    let facing = clamp(dot(n, sun) * 0.62 + 0.38, 0.0, 1.0);
    let shadow = sunlit(in.world_position + (n + flow.xyx) * radius * 0.4, -view_z);
    // A contraluz los bordes finos brillan.
    let through = pow(max(dot(-to_eye, sun), 0.0), 5.0) * (1.0 - 0.7 * alpha);
    let direct = SUN * shadow * in.puff.z * (facing + 0.55 * through);
    let around = mix(GROUND, SKY, n.y * 0.5 + 0.5) * (0.55 + 0.45 * in.puff.z) + SKY * 0.35;
    let ember = FIRE * in.extra.y * (0.16 + 0.22 * max(-n.y, 0.0));
    let smoke = in.color.rgb * (direct + around + ember);

    if (heat <= 0.0) {
        return vec4(smoke * alpha, alpha);
    }
    // El centro de la llama está más caliente; al enfriarse pasa de amarillo a rojo y termina en humo.
    let t = clamp(heat * (0.28 + 0.75 * body + 0.5 * (puff.a - 0.5)), 0.0, 1.0);
    let burning = smoothstep(0.10, 0.42, t);
    let glow = FIRE * vec3(pow(t, 1.4), pow(t, 2.5), pow(t, 4.0));
    // Las llamas son transparentes: tapan poco y suman luz.
    let cover = alpha * mix(1.0, 0.8, burning);
    return vec4(smoke * cover * (1.0 - burning) + glow * burning * alpha, cover);
}
