"""Simplifica rocas y arbustos de Poly Haven y los junta en un solo glTF de piezas para instanciar.

Uso: blender -b --factory-startup --python tools/blender/build_scatter.py -- CARPETA_DESCARGAS
"""

import glob
import os
import sys

import bpy
from mathutils import Matrix, Vector

SOURCE = sys.argv[sys.argv.index("--") + 1]
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# modelo: (nombre de salida, triángulos por pieza)
MODELS = {
    "namaqualand_boulder_03": ("boulder_a", 7000),
    "namaqualand_boulder_05": ("boulder_b", 5000),
    "namaqualand_boulders_01": ("rock", 2500),
    "namaqualand_stones_01": ("stone", 260),
    "shrub_02": ("shrub", 9999),
}
bpy.ops.wm.read_factory_settings(use_empty=True)
for folder, (name, budget) in MODELS.items():
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=glob.glob(f"{SOURCE}/{folder}/*.gltf")[0])
    meshes = sorted((o for o in set(bpy.data.objects) - before if o.type == "MESH"), key=lambda o: o.name)
    for i, o in enumerate(meshes):
        o.data.transform(o.matrix_world)
        o.parent, o.matrix_world = None, Matrix()
        corners = [Vector(c) for c in o.bound_box]
        low, high = (Vector(f(c[i] for c in corners) for i in range(3)) for f in (min, max))
        o.data.transform(Matrix.Translation((-(low.x + high.x) / 2, -(low.y + high.y) / 2, -low.z)))
        o.name = o.data.name = f"{name}_{i}"
        o.data.calc_loop_triangles()
        ratio = budget / len(o.data.loop_triangles)
        if ratio < 1:
            modifier = o.modifiers.new("simplificar", "DECIMATE")
            modifier.ratio = ratio
        o.data.materials[0].name = f"scatter_{name}"
        print("PIEZA", o.name, [round(v, 2) for v in o.dimensions])
out = f"{REPO}/assets/models/scatter.glb"
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_tangents=True, export_image_format="NONE")
print("LISTO", os.path.getsize(out) // 1024, "KiB")
