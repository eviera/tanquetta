# Créditos de los recursos

## Modelos con licencia CC-BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>)

| Archivo | Obra original | Autor |
|---|---|---|
| `models/panzer_ii.glb`, `textures/tanks/panzer_ii_*` | [Panzer II (Pz.Kpfw. II)](https://sketchfab.com/3d-models/panzer-ii-pzkpfw-ii-c45f980006a541ebbecb4ccdf1a8f54d) | [vmatthew](https://sketchfab.com/vmatthew) |
| `models/sherman.glb`, `textures/tanks/sherman_{frame,turret,wheels,tracks}_*` | [M4A1E9 Sherman](https://sketchfab.com/3d-models/m4a1e9-sherman-free-b906b6c5bba14650a54b51b9299b20ae) | [Sem-Hofstede](https://sketchfab.com/Sem-Hofstede) |
| `models/sherman_wreck.glb`, `textures/tanks/sherman_wreck_*` | [Destroyed M4A1E9 Sherman](https://sketchfab.com/3d-models/destroyed-m4a1e9-sherman-free-931f910486234ea683ce9fde5f9d008e) | [Sem-Hofstede](https://sketchfab.com/Sem-Hofstede) |
| `models/tiger.glb`, `textures/tanks/tiger_*` | [Tiger I (PzKpfw VI Ausf. E)](https://sketchfab.com/3d-models/tiger-i-pzkpfw-vi-ausf-e-5dde7ae017584613a823784f744935fc) | [M1RON](https://sketchfab.com/M1RON) |
| `models/m1a2.glb`, `textures/tanks/m1a2_*` | [abrams m1a2](https://sketchfab.com/3d-models/abrams-m1a2-0e98541f6f684311ac7a8abe08c9449e) | [coderslava402](https://sketchfab.com/coderslava402) |

**Modificaciones:** separados en piezas móviles, llevados a escala real y repintados con los colores de Túnez 1943 (pintura del
Afrika Korps, verde oliva, marcas, polvo y desgaste) con los scripts de `tools/`. Al Sherman se le plegaron los
faldones laterales de posguerra. El Abrams conserva su pintura arena original, con polvo agregado. Los autores originales no avalan estos cambios.
Los archivos `models/*_lod.glb` son versiones simplificadas de esos mismos modelos, con la misma licencia y autoría.

## CC0, de [Poly Haven](https://polyhaven.com)

- Suelo (`textures/terrain/{sand,gravel,rock}_*`): `dense_sand`, `dry_ground_rocks`, `rock_boulder_dry`.
- Rocas y arbustos (`models/scatter.glb`, `textures/terrain/scatter_*`): `namaqualand_boulder_03`,
  `namaqualand_boulder_05`, `namaqualand_boulders_01`, `namaqualand_stones_01`, `shrub_02`.

- Campo, calles y casas del pueblo (`textures/terrain/{grass,meadow,crag,street}_*`, `textures/town/house_*`): `leafy_grass`
  (Charlotte Baglioni), `forrest_ground_01`, `brown_mud_03`, `asphalt_02`, `cobblestone_floor_04`, `mossy_rock`, `white_plaster_02`,
  `white_plaster_rough_01`, `castle_wall_varriation`, `white_sandstone_blocks_02`, `red_brick_03`, `roof_07`, `roof_slates_03`,
  `wood_planks_grey`, `plastered_wall_04` (Rob Tuytel), `clay_roof_tiles_03` (Amal Kumar), `weathered_planks`, `bark_willow` (Dario
  Barresi y Dimitrios Savva) y `corrugated_iron_02` (Jenelle van Heerden y Sergej Majboroda).
- Follaje de árboles y setos (`textures/terrain/foliage_*`): ramas dibujadas a partir de `tree_small_02` (Rico Cilliers) e
  `island_tree_01` (Rob Tuytel y Rico Cilliers).

## Cielo

- Estrellas (`data/stars.csv`): *Yale Bright Star Catalogue*, 5.ª edición, de D. Hoffleit y W. H. Warren Jr. (1991), en la
  [versión de Harvard](http://tdc-www.harvard.edu/catalogs/bsc5.html). Son datos astronómicos de acceso libre. Posiciones llevadas a 1943.
- Luna (`textures/sky/moon.png`): mapa del [CGI Moon Kit](https://svs.gsfc.nasa.gov/4720/), del Scientific Visualization Studio de la
  NASA (Ernie Wright), hecho con datos del Lunar Reconnaissance Orbiter. Dominio público.

## Sonidos (`audio/*`), todos CC0

Mezclados, recortados y filtrados con `tools/audio/build_audio.py`. Los golpes contra acero, arena y roca y los ruidos del
cargador están en su mayor parte sintetizados en ese script.

| Uso | Grabación original | Autor |
|---|---|---|
| Disparos (fusil Mosin Nagant) | [The Free Firearm Sound Library](https://opengameart.org/content/the-free-firearm-sound-library) | publicada por bart |
| Disparos (cañón antitanque de 37 mm) | [G33-02_37mm Anti-Tank Gun](https://freesound.org/people/craigsmith/sounds/438508/) | craigsmith |
| Disparos | [Autocannon Three Shot Burst](https://freesound.org/people/qubodup/sounds/854186/) | qubodup |
| Impactos y estallidos | [25 CC0 bang / firework SFX](https://opengameart.org/content/25-cc0-bang-firework-sfx) | rubberduck |
| Rebotes | [S20-20 Bonanza ricochets](https://freesound.org/people/craigsmith/sounds/675954/) | craigsmith |
| Vainas | [Brass bullet shell casing drop onto concrete](https://freesound.org/people/GrayJoy/sounds/210102/) | GrayJoy |
| Explosión | [explosion_near](https://freesound.org/people/derplayer/sounds/587180/) | derplayer |
| Explosión | [S20-12 Distant cannon fire](https://freesound.org/people/craigsmith/sounds/675613/) | craigsmith |
| Motor del Panzer y, más grave, parte del del Tiger (un T-26 real) | [t26_moving_01](https://freesound.org/people/greatmganga/sounds/329800/) | greatmganga |
| Orugas del Panzer y del Tiger | [tracked vehicle](https://freesound.org/people/cognito%20perceptu/sounds/121531/) | cognito perceptu |
| Motor y orugas del Sherman y, más grave, motor del Tiger (un M4 real) | [G15-24-M-4 Squeaky Pass By](https://freesound.org/people/craigsmith/sounds/438120/) | craigsmith |
| Motor del Abrams (la turbina de un M1A1 real) | [Start-up Sound - U.S. Army M1A1 Tank - Gas Turbine Engine](https://freesound.org/people/adr1911/sounds/542582/) | adr1911 |
| Fuego | [S30-37 Napalm bomb burning after hitting tank](https://freesound.org/people/craigsmith/sounds/674901/) | craigsmith |

## Propios

- Casas, calles, tapias y muebles del pueblo: los arma el juego por código (`crates/game/src/town/`). Los carteles
  (`textures/town/signs.ktx2`) se dibujaron con [Oswald](https://fonts.google.com/specimen/Oswald), con licencia OFL, que no se incluye.
- Árboles y setos (`models/trees.glb`): generados con `tools/blender/build_trees.py`. CC0.
- Chumberas (`models/cactus.glb`, `textures/terrain/scatter_cactus_*`): generadas para el juego con
  `tools/blender/build_cactus.py` y `tools/textures/build_cactus.py`. CC0.
- Imágenes e iconos de las municiones (`textures/hud/*`): hechos para el juego con `tools/blender/build_ammo_icons.py` y
  `tools/textures/build_hud_icons.py`. CC0.
- Binoculares (`textures/hud/binoculars_*`): dibujados para el juego con `tools/textures/build_binoculars.py`. CC0.
- Miras (`textures/hud/sight_*`): dibujadas para el juego con `tools/textures/build_sight.py`. CC0. Fuentes en el script; la del
  Sherman reproduce la retícula del manual TM 9-759 del ejército de Estados Unidos, de dominio público. La del Abrams y las alemanas son reconstrucciones.
- Fotos del editor para empezar un mapa (`textures/editor/*`): capturas del propio juego, recortadas.
- Presentación (`textures/menu/*`): el fondo es una captura del propio juego, retocada con `tools/textures/build_title.py`; usa el
  modelo del Panzer II de vmatthew (CC-BY 4.0, ver arriba). El mouse lo dibuja `tools/textures/build_controls.py`. CC0.
  Las letras se dibujaron con [UnifrakturCook](https://fonts.google.com/specimen/UnifrakturCook) y
  [Germania One](https://fonts.google.com/specimen/Germania+One), con licencia OFL. Los archivos de las tipografías no se incluyen.
- Contorno del control de Xbox (`textures/menu/gamepad.png` y `pad_*.png`): de
  [Xelu's FREE Controller Prompts](https://thoseawesomeguys.com/prompts/), de Nicolae (Xelu) Berbece. CC0. Se separó en piezas y se le
  quitó el logo de Xbox.
- Voces del comandante (`audio/commander_*`): generadas para el juego con `tools/audio/build_commander.py` y
  [Qwen3-TTS](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign), de Alibaba, con licencia Apache 2.0. No imitan a nadie: cada
  una se inventó a partir de una descripción. El modelo no se incluye.
- Viento (`audio/wind_1.ogg`): sintetizado con `tools/audio/build_wind.py`. CC0.
