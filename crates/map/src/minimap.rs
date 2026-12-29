//! El dibujo del mapa entero, guardado al lado del mapa para no calcularlo cada vez que se juega.
//!
//! Lo escribe el editor al guardar. La imagen lleva anotada la receta del terreno con la que se hizo: si no es la del mapa que se
//! abre, no se usa. El juego la busca por esa marca y no por el nombre, así un archivo copiado o cambiado de nombre sigue andando.

use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
};

use common::Message;

use crate::{
    Ground, Land, SIZE,
    chart::{self, Style},
    scene,
};

/// Lado de la imagen, en píxeles.
pub const PIXELS: usize = 2048;
/// Metros entre curvas de nivel.
const CONTOURS: f32 = 10.0;
/// Se sube al cambiar cómo se dibuja o cómo sale el terreno de la receta: lo guardado antes deja de valer.
const EDITION: u32 = 1;
/// Con qué nombre va la marca adentro del archivo.
const MARK: &str = "tanquetta";

/// Una marca distinta para cada terreno.
fn mark(land: &Land) -> String {
    let recipe = ron::to_string(land).unwrap_or_default();
    let hash = recipe.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{EDITION}-{hash:016x}")
}

/// Dibuja el mapa entero.
pub fn draw(ground: &Ground) -> Vec<[u8; 4]> {
    let corner = (-SIZE / 2.0, -SIZE / 2.0);
    chart::paint(ground, Style::Relief, corner, SIZE / PIXELS as f32, [PIXELS; 2], CONTOURS)
}

/// Dónde va la imagen de un mapa.
pub fn beside(map: &Path) -> PathBuf {
    map.with_extension("png")
}

/// Dibuja el minimapa de este terreno y lo guarda al lado del mapa.
pub fn save(map: &Path, ground: &Ground) -> Result<(), Message> {
    let (place, draft) = (beside(map), map.with_extension("png.tmp"));
    let write = || -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = png::Encoder::new(BufWriter::new(File::create(&draft)?), PIXELS as u32, PIXELS as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.add_text_chunk(MARK.into(), mark(ground.shape().land()))?;
        let mut writer = encoder.write_header()?;
        let colors: Vec<u8> = draw(ground).into_iter().flat_map(|[r, g, b, _]| [r, g, b]).collect();
        writer.write_image_data(&colors)?;
        writer.finish()?;
        Ok(std::fs::rename(&draft, &place)?)
    };
    write().map_err(|error| {
        let place = place.display();
        (format!("could not save the minimap {place}: {error}"), format!("no se pudo guardar el minimapa {place}: {error}"))
    })
}

/// Abre la imagen si es la de este terreno.
fn open(file: &Path, land: &Land) -> Option<png::Reader<BufReader<File>>> {
    let reader = png::Decoder::new(BufReader::new(File::open(file).ok()?)).read_info().ok()?;
    let info = reader.info();
    let wanted = mark(land);
    let ours = info.uncompressed_latin1_text.iter().any(|chunk| chunk.keyword == MARK && chunk.text == wanted);
    let shape = (info.width as usize, info.height as usize, info.color_type, info.bit_depth);
    (ours && shape == (PIXELS, PIXELS, png::ColorType::Rgb, png::BitDepth::Eight)).then_some(reader)
}

/// Si el mapa tiene guardado el minimapa de este terreno.
pub fn fresh(map: &Path, land: &Land) -> bool {
    open(&beside(map), land).is_some()
}

/// Lee la imagen si es la de este terreno.
pub fn load(file: &Path, land: &Land) -> Option<Vec<[u8; 4]>> {
    let mut reader = open(file, land)?;
    let mut colors = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut colors).ok()?;
    Some(colors.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect())
}

/// Busca entre las imágenes guardadas la de este terreno.
pub fn find(land: &Land) -> Option<Vec<[u8; 4]>> {
    scene::saved().iter().find_map(|map| load(&beside(map), land))
}
