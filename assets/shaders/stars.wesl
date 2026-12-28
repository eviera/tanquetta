// Estrellas a simple vista: un punto redondo por cada una, del mismo tamaño en pantalla se mire por donde se mire.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

struct Look {
    turn: mat3x3<f32>,
    brightness: f32,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;

struct Star {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
}

@vertex
fn vertex(@location(0) place: vec3<f32>, @location(1) corner: vec2<f32>, @location(2) color: vec4<f32>) -> Star {
    var out: Star;
    let toward = look.turn * place;
    // La escala de magnitudes comprimida: en pantalla no entra la diferencia real entre Sirio y las más débiles.
    let light = pow(10.0, -0.30 * color.w);
    // Cerca del horizonte hay más aire de por medio.
    let air = exp(-0.22 / max(toward.y + 0.03, 0.02));
    let radius = (1.25 + 1.0 * clamp(light, 0.0, 2.8)) * max(view.viewport.w / 1080.0, 0.75);
    var clip = position_world_to_clip(view.world_position.xyz + toward);
    clip = vec4(clip.xy + corner * radius * 2.0 / view.viewport.zw * clip.w, 0.0, clip.w);
    // En el infinito: cualquier cosa las tapa.
    out.position = select(vec4(2.0, 2.0, 2.0, 1.0), clip, toward.y > -0.05);
    out.corner = corner;
    out.color = color.rgb * light * air * look.brightness;
    return out;
}

@fragment
fn fragment(in: Star) -> @location(0) vec4<f32> {
    let spot = max(1.0 - dot(in.corner, in.corner), 0.0);
    return vec4(in.color * spot * spot * 12.0, 0.0);
}
