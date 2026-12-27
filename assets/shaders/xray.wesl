// Recuadro de impactos: el tanque se ve como una radiografía, con los bordes marcados y el interior transparente. Las piezas de
// adentro son macizas, con una luz simple que viene de la cámara.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
};

struct Xray {
    color: vec4<f32>,
    // Cuánto se transparenta de frente: 0 es macizo.
    hollow: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> xray: Xray;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let to_eye = normalize(view.world_position.xyz - in.world_position.xyz);
    let facing = abs(dot(n, to_eye));
    if (xray.hollow > 0.0) {
        let rim = pow(1.0 - facing, 2.4);
        return vec4(xray.color.rgb * (0.55 + 0.9 * rim), xray.color.a * mix(1.0 - xray.hollow, 1.0, rim));
    }
    let light = 0.30 + 0.55 * facing + 0.25 * max(n.y, 0.0);
    return vec4(xray.color.rgb * light, xray.color.a);
}
