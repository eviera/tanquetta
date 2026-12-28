// Luna, Vía Láctea y nubes, por delante del cielo que calcula la atmósfera; y la sombra de las nubes sobre lo que hay en el suelo.
//
// Es un rectángulo que tapa la pantalla. Donde se ve cielo, recorre la capa de nubes de a pasos, juntando la luz que llega a cada punto.
// Donde hay terreno o tanques, oscurece lo que queda a la sombra de una nube.

import bevy_pbr::{
    prepass::utils::prepass_depth,
    render::{
        mesh_view_bindings::{globals, view},
        view_transformations::{frag_coord_to_uv, position_ndc_to_world, uv_to_ndc},
    },
};

struct Look {
    sun: vec4<f32>,
    moon: vec4<f32>,
    moon_north: vec4<f32>,
    key: vec4<f32>,
    beam: vec4<f32>,
    ambient: vec4<f32>,
    clouds: vec4<f32>,
    galaxy_pole: vec4<f32>,
    galaxy_heart: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var noise: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var noise_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var moon: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var moon_sampler: sampler;

// Radio de la Tierra, y altura de la base y del tope de las nubes, en metros. Cúmulos de buen tiempo.
const EARTH: f32 = 6.36e6;
const BASE: f32 = 1500.0;
const DEPTH: f32 = 1100.0;
// Cuánto frena la luz un metro de nube espesa.
const THICKNESS: f32 = 0.016;
// Viento a esa altura, en m/s. Va para el mismo lado que la brisa que mueve el humo.
const WIND: vec2<f32> = vec2(6.2, 3.3);

@vertex
fn vertex(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return vec4(position.xy, 1.0, 1.0);
}

fn sample(p: vec3<f32>) -> vec2<f32> {
    return textureSampleLevel(noise, noise_sampler, p, 0.0).rg;
}

// Cuánta nube hay en un punto, de 0 a 1. `h` va de 0 en la base a 1 en el tope.
fn density(xz: vec2<f32>, h: f32, fine: bool) -> f32 {
    let at = xz + WIND * globals.time;
    // En unas zonas del cielo hay más que en otras.
    let region = sample(vec3(at / 26000.0, 0.31)).r - 0.5;
    let covered = look.clouds.x;
    let wanted = clamp(covered + region * 1.9 * covered * (1.0 - covered), 0.0, 1.0);
    let shape = sample(vec3(at.x / 7200.0, h * 0.16 + 0.1, at.y / 7200.0)).r;
    // Base plana y copa redondeada; cuanto más cubierto, más pareja.
    let profile = smoothstep(0.0, 0.10, h) * (1.0 - smoothstep(0.30 + 0.35 * shape, 1.0, h));
    var body = clamp((shape - (1.0 - 0.92 * wanted)) / 0.24, 0.0, 1.0) * profile;
    if (fine && body > 0.0) {
        let worn = sample(vec3(at.x, h * DEPTH, at.y) / 1500.0).g;
        let frayed = sample(vec3(at.y, h * DEPTH, at.x) / 410.0).g;
        body = clamp(body - ((1.0 - worn) * 0.42 + (1.0 - frayed) * 0.20) * (1.0 - body), 0.0, 1.0);
    }
    return body;
}

// Distancia hasta cierta altura mirando con la inclinación `y`, contando la curva de la Tierra.
fn reach(y: f32, height: f32) -> f32 {
    let b = EARTH * y;
    return sqrt(b * b + 2.0 * EARTH * height + height * height) - b;
}

fn scatter(cosine: f32, g: f32) -> f32 {
    return (1.0 - g * g) / pow(1.0 + g * g - 2.0 * g * cosine, 1.5);
}

struct Veil {
    light: vec3<f32>,
    alpha: f32,
}

fn clouds(ray: vec3<f32>, jitter: f32) -> Veil {
    let near = reach(ray.y, BASE);
    let far = min(reach(ray.y, BASE + DEPTH), near + 14000.0);
    let steps = look.key.w;
    let step = (far - near) / steps;
    let rise = 1.0 / steps * (far - near) / max(reach(ray.y, BASE + DEPTH) - near, 1.0);
    let facing = dot(ray, look.key.xyz);
    // Los bordes brillan cuando el astro está detrás.
    let phase = mix(scatter(facing, -0.12), scatter(facing, 0.72), 0.32);
    // Hacia el astro, sin estirarse de más cuando está bajo.
    let toward = look.key.xz / max(look.key.y, 0.16);

    var light = vec3(0.0);
    var clear = 1.0;
    var h = jitter * rise;
    var t = near + jitter * step;
    for (var i = 0.0; i < steps; i += 1.0) {
        let xz = view.world_position.xz + ray.xz * t;
        let bulk = density(xz, h, true);
        if (bulk > 0.004) {
            var above = 0.0;
            for (var k = 1.0; k < 4.5; k += 1.0) {
                let up = 0.035 * k * k;
                above += density(xz + toward * up * DEPTH, h + up, false) * 0.07 * k;
            }
            let depth = above * DEPTH * THICKNESS / max(look.key.y, 0.3);
            // La luz rebota muchas veces adentro: lo de abajo no queda negro.
            let lit = max(exp(-depth), 0.42 * exp(-0.22 * depth)) * mix(1.0, phase, exp(-0.5 * depth));
            let around = look.ambient.rgb * mix(0.62, 1.15, h);
            let color = look.beam.rgb * look.beam.w * lit + around;
            let through = exp(-bulk * THICKNESS * step);
            light += color * clear * (1.0 - through);
            clear *= through;
            if (clear < 0.01) {
                clear = 0.0;
                break;
            }
        }
        t += step;
        h += rise;
    }
    // A lo lejos se pierden en la bruma.
    let seen = exp(-near / 38000.0);
    return Veil(light * seen, (1.0 - clear) * seen);
}

// La luna: una bola con su mapa, alumbrada desde donde está el sol.
fn moonlight(ray: vec3<f32>) -> vec4<f32> {
    let toward = look.moon.xyz;
    let radius = look.moon.w * 0.5;
    if (radius == 0.0 || dot(ray, toward) < 0.9) {
        return vec4(0.0);
    }
    let right = normalize(cross(toward, look.moon_north.xyz));
    let up = cross(right, toward);
    let q = vec2(dot(ray, right), dot(ray, up)) / radius;
    let r = length(q);
    let edge = 1.0 - smoothstep(0.97, 1.03, r);
    if (edge == 0.0) {
        return vec4(0.0);
    }
    let bulge = sqrt(max(1.0 - r * r, 0.0));
    let n = right * q.x + up * q.y - toward * bulge;
    let map = textureSampleLevel(moon, moon_sampler, q * vec2(0.5, -0.5) + 0.5, 0.0).rgb;
    // La superficie es tan áspera que la llena se ve pareja hasta el borde.
    let lit = smoothstep(-0.02, 0.22, dot(n, look.sun.xyz));
    let air = exp(-vec3(0.05, 0.11, 0.27) / max(toward.y + 0.03, 0.03));
    // De noche el lado oscuro tapa las estrellas; de día no se distingue del cielo.
    let bright = map * 2.2 * air * look.moon_north.w * (lit + 0.006 * look.sun.w);
    return vec4(bright * edge, edge * max(look.sun.w, 0.35 * lit));
}

// Resplandor de la galaxia, donde corresponde en el cielo. El dibujo de las manchas es inventado.
fn milky_way(ray: vec3<f32>) -> vec3<f32> {
    let height = dot(ray, look.galaxy_pole.xyz);
    let toward_heart = dot(ray, look.galaxy_heart.xyz) * 0.5 + 0.5;
    let blur = sample(ray * 0.9 + 0.5).r * 0.6 + sample(ray * 2.3 + 0.2).r * 0.4;
    let band = exp(-pow(height / (0.11 + 0.10 * toward_heart), 2.0));
    let dust = 1.0 - 0.75 * exp(-pow((height - 0.012) / 0.045, 2.0)) * smoothstep(0.35, 0.75, blur);
    let glow = band * dust * (0.35 + 0.95 * blur) * mix(0.45, 1.6, toward_heart * toward_heart);
    return vec3(0.075, 0.082, 0.105) * glow * exp(-0.3 / max(ray.y + 0.02, 0.02));
}

fn grain(at: vec2<f32>) -> f32 {
    let moved = at + 5.588238 * f32(globals.frame_count % 64u);
    return fract(52.9829189 * fract(dot(moved, vec2(0.06711056, 0.00583715))));
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let ndc = uv_to_ndc(frag_coord_to_uv(position.xy));
    var depth = 0.0;
@if(DEPTH_PREPASS) {
    depth = prepass_depth(position, 0u);
}
    if (depth > 0.0) {
        let shade = look.clouds.y;
        if (shade * look.clouds.x < 0.004) {
            discard;
        }
        let place = position_ndc_to_world(vec3(ndc, depth));
        let climb = (BASE + 0.28 * DEPTH - place.y) / max(look.key.y, 0.16);
        let shadow = clamp(density(place.xz + look.key.xz * climb, 0.28, false) * 1.7, 0.0, 1.0);
        let far = exp(-distance(place, view.world_position.xyz) / 9000.0);
        return vec4(0.0, 0.0, 0.0, shadow * shade * far);
    }

    let ray = normalize(position_ndc_to_world(vec3(ndc, 0.5)) - view.world_position.xyz);
    if (ray.y < -0.02) {
        discard;
    }
    var light = vec3(0.0);
    var alpha = 0.0;
    let night = look.sun.w;
    if (night > 0.3) {
        // El aire también brilla un poco: el cielo sin luna es azul muy oscuro, no negro.
        light += (milky_way(ray) + vec3(0.016, 0.026, 0.048) * (1.0 + 0.6 * exp(-4.0 * max(ray.y, 0.0)))) * night * night * night;
    }
    let disc = moonlight(ray);
    light = light * (1.0 - disc.a) + disc.rgb;
    alpha = disc.a;

    if (look.clouds.x > 0.0) {
        let y = max(ray.y, 0.0);
        let veil = clouds(normalize(vec3(ray.x, max(y, 0.004), ray.z)), grain(position.xy));
        light = light * (1.0 - veil.alpha) + veil.light;
        alpha = 1.0 - (1.0 - alpha) * (1.0 - veil.alpha);

        let closed = look.ambient.w;
        if (closed > 0.0) {
            // Cielo cubierto: más claro arriba que en el horizonte, con manchas apenas marcadas.
            let at = (view.world_position.xz + ray.xz * reach(y, BASE)) + WIND * globals.time;
            let soft = sample(vec3(at / 15000.0, 0.6)).r * 0.6 + sample(vec3(at / 5200.0, 0.2)).r * 0.4;
            let relief = mix(1.0, 0.80 + 0.40 * soft, smoothstep(0.02, 0.25, y));
            let glow = look.beam.rgb * look.beam.w * scatter(dot(ray, look.key.xyz), 0.55) * 0.25;
            let grey = look.ambient.rgb * mix(0.85, 1.05, y) * relief + glow;
            // Las nubes de abajo todavía se adivinan hasta que se cierra del todo.
            light = mix(light, grey, closed * closed);
            alpha = mix(alpha, 1.0, smoothstep(0.0, 0.6, closed));
        }
    }
    return vec4(light, alpha);
}
