// Pantalla del radar: medio círculo de fósforo verde, con los semicírculos de distancia, el haz que barre y lo que devolvió.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Scope {
    // En partes del ancho del recuadro.
    center: vec2<f32>,
    radius: f32,
    // Radianes, en el sentido de las agujas del reloj. La antena y la torreta, respecto del casco.
    heading: f32,
    antenna: f32,
    turret: f32,
    way: f32,
    rings: f32,
}

@group(1) @binding(0) var<uniform> scope: Scope;
@group(1) @binding(1) var echo: texture_2d<f32>;
@group(1) @binding(2) var echo_sampler: sampler;

const TAU: f32 = 6.283185307;
const QUARTER: f32 = 1.570796327;
const GREEN: vec3<f32> = vec3(0.10, 0.85, 0.22);

// Línea fina, con el borde suave. Las distancias van en píxeles.
fn line(away: f32, half_width: f32) -> f32 {
    return clamp(half_width + 0.5 - abs(away), 0.0, 1.0);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let width = in.size.x;
    let at = vec2(in.uv.x * width, in.uv.y * in.size.y) - scope.center * width;
    let radius = scope.radius * width;
    // Un punto de la pantalla en píxeles, para que las líneas midan lo mismo en cualquier monitor.
    let dot_size = width / 304.0;
    let r = length(at);
    let angle = atan2(at.x, -at.y);
    let part = r / radius;

    // El contorno: el arco y la base.
    let border = max(line(r - radius, 0.7 * dot_size) * step(at.y, 0.0), line(at.y, 0.6 * dot_size) * step(r, radius));
    let inside = clamp(radius - r + 0.5, 0.0, 1.0) * clamp(0.5 - at.y, 0.0, 1.0);
    if (inside + border <= 0.0) {
        // El renglón de los números lleva un fondo apenas oscuro.
        let strip = step(0.0, at.y) * step(abs(at.x), radius);
        return vec4(0.003, 0.016, 0.007, 0.80 * strip);
    }

    // Semicírculos de distancia y una línea cada 30 grados.
    let gap = radius / scope.rings;
    let ring = line((fract(r / gap + 0.5) - 0.5) * gap, 0.35 * dot_size) * step(0.5, r / gap);
    let slice = TAU / 12.0;
    let spoke = line(sin((fract(angle / slice + 0.5) - 0.5) * slice) * r, 0.3 * dot_size) * step(0.06, part);
    var light = 0.15 * max(ring, 0.7 * spoke);

    // Lo que devolvió cada lugar.
    let back = textureSampleLevel(echo, echo_sampler, vec2(part, (angle + scope.heading) / TAU + 0.5 / 360.0), 0.0).r;
    light += 0.85 * back * smoothstep(0.02, 0.06, part);

    // El haz, y el resplandor que deja atrás.
    if (scope.way != 0.0) {
        let behind = (scope.antenna - angle) * scope.way;
        let trail = step(0.0, behind) * exp(-behind * 7.0);
        light += 0.13 * trail + 0.75 * line(sin(angle - scope.antenna) * r, 0.6 * dot_size) * step(abs(angle - scope.antenna), QUARTER);
    }

    var color = vec3(0.003, 0.016, 0.007) + GREEN * light;
    color = mix(color, vec3(0.85, 1.0, 0.85), 0.35 * clamp(light - 0.6, 0.0, 1.0));
    // Hacia dónde apunta la torreta, de rayas.
    let aim = angle - scope.turret;
    let dashes = step(0.45, fract(r / (7.0 * dot_size)));
    let turret = line(sin(aim) * r, 0.5 * dot_size) * step(0.0, cos(aim)) * dashes * step(0.05, part);
    color = mix(color, vec3(1.0, 0.72, 0.20), 0.55 * turret);
    // El tanque propio.
    color = mix(color, vec3(0.75, 1.0, 0.75), clamp(3.0 * dot_size + 0.5 - r, 0.0, 1.0));
    color = mix(color, GREEN * 0.55, border);
    return vec4(color, max(0.95 * inside, border));
}
