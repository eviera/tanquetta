//! Dibuja el plano de un pueblo en una imagen PPM: `cargo run --release -p map --example plano -- archivo semilla lado estilo`.

use map::{Climate, Ground, KINDS, Land, Town, chart, sow};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let number = |i: usize, usual: f32| args.get(i).and_then(|text| text.parse().ok()).unwrap_or(usual);
    let (seed, side) = (number(2, 0.0) as u32, number(3, 440.0));
    let mut land = Land { climate: Climate::Countryside, mountains: 0.3, ..Land::default() };
    land.reseed(seed);
    land.town = Some(Town { seed, ..Town::default() });
    let start = std::time::Instant::now();
    let ground = Ground::new(&land);
    println!("terreno y pueblo: {:?}", start.elapsed());
    let start = std::time::Instant::now();
    for (index, kind) in KINDS.iter().enumerate() {
        let count = sow(&ground, index, &[]).len();
        if count > 0 {
            println!("{}: {count}", kind.name);
        }
    }
    println!("siembra: {:?}", start.elapsed());
    let size = 1500;
    let style = if number(4, 0.0) > 0.0 { chart::Style::Satellite } else { chart::Style::Relief };
    let pixels = chart::paint(&ground, style, (-side / 2.0, -side / 2.0), side / size as f32, [size, size], 5.0);
    let mut image = format!("P6 {size} {size} 255\n").into_bytes();
    image.extend(pixels.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]));
    std::fs::write(args.get(1).map_or("plano.ppm", String::as_str), image).expect("no se pudo guardar la imagen");
}
