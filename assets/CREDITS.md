# Créditos de los recursos

## Modelos con licencia CC-BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>)

| Archivo | Obra original | Autor |
|---|---|---|
| `models/panzer_ii.glb`, `textures/tanks/panzer_ii_*` | [Panzer II (Pz.Kpfw. II)](https://sketchfab.com/3d-models/panzer-ii-pzkpfw-ii-c45f980006a541ebbecb4ccdf1a8f54d) | [vmatthew](https://sketchfab.com/vmatthew) |
| `models/sherman.glb`, `textures/tanks/sherman_{frame,turret,wheels,tracks}_*` | [M4A1E9 Sherman](https://sketchfab.com/3d-models/m4a1e9-sherman-free-b906b6c5bba14650a54b51b9299b20ae) | [Sem-Hofstede](https://sketchfab.com/Sem-Hofstede) |
| `models/sherman_wreck.glb`, `textures/tanks/sherman_wreck_*` | [Destroyed M4A1E9 Sherman](https://sketchfab.com/3d-models/destroyed-m4a1e9-sherman-free-931f910486234ea683ce9fde5f9d008e) | [Sem-Hofstede](https://sketchfab.com/Sem-Hofstede) |

**Modificaciones:** separados en piezas móviles, llevados a escala real y repintados para Túnez 1943 (pintura del
Afrika Korps, verde oliva, marcas, polvo y desgaste) con los scripts de `tools/`. Al Sherman se le plegaron los
faldones laterales de posguerra. Los autores originales no avalan estos cambios.

## CC0, de [Poly Haven](https://polyhaven.com)

- Suelo (`textures/terrain/{sand,gravel,rock}_*`): `dense_sand`, `dry_ground_rocks`, `rock_boulder_dry`.
- Rocas y arbustos (`models/scatter.glb`, `textures/terrain/scatter_*`): `namaqualand_boulder_03`,
  `namaqualand_boulder_05`, `namaqualand_boulders_01`, `namaqualand_stones_01`, `shrub_02`.

## Propios

- Imágenes e iconos de las municiones (`textures/hud/*`): hechos para el juego con `tools/blender/build_ammo_icons.py` y
  `tools/textures/build_hud_icons.py`. CC0.
- Mira (`textures/hud/sight_*`): dibujada para el juego con `tools/textures/build_sight.py`. CC0. Fuentes en el script.
