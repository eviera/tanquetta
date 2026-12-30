"""Versiones livianas de cada pieza de los tanques, para cuando están lejos.

Uso: blender -b --factory-startup --python tools/blender/build_lods.py [-- MODELO ...]

Lee assets/models/NOMBRE.glb y deja assets/models/NOMBRE_lod.glb, con las mallas de cada pieza simplificadas. Cada una se llama
como la original más `_lod1` o `_lod2`.
"""

import os
import sys

import bpy

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# (parte de los triángulos que queda, mínimo por malla)
LEVELS = [(0.26, 160), (0.055, 36)]


def triangles(mesh):
    mesh.calc_loop_triangles()
    return len(mesh.loop_triangles)


# Se pueden pedir solo algunos: ... -- m1a2
asked = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
for name in asked or ("panzer_ii", "tiger", "sherman", "sherman_wreck", "m1a2"):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=f"{REPO}/assets/models/{name}.glb")
    meshes = sorted({o.data for o in bpy.data.objects if o.type == "MESH"}, key=lambda mesh: mesh.name)
    # A veces Blender repite un material al leer el archivo («tiger_chassis.001»), y el juego los busca por el nombre.
    for mesh in meshes:
        for i, material in enumerate(mesh.materials):
            mesh.materials[i] = bpy.data.materials[material.name.split(".")[0]]
    names = [mesh.name for mesh in meshes]
    totals = [0] * (len(LEVELS) + 1)
    made = []
    for mesh, own in zip(meshes, names):
        totals[0] += triangles(mesh)
        for level, (ratio, least) in enumerate(LEVELS, 1):
            o = bpy.data.objects.new(f"{own}_lod{level}", mesh.copy())
            o.data.name = o.name
            bpy.context.collection.objects.link(o)
            bpy.ops.object.select_all(action="DESELECT")
            bpy.context.view_layer.objects.active = o
            o.select_set(True)
            # El formato duplica vértices en las costuras; sin unirlos, al simplificar se abren grietas.
            bpy.ops.object.mode_set(mode="EDIT")
            bpy.ops.mesh.select_all(action="SELECT")
            bpy.ops.mesh.customdata_custom_splitnormals_clear()
            bpy.ops.mesh.remove_doubles(threshold=0.0002)
            bpy.ops.object.mode_set(mode="OBJECT")
            bpy.ops.object.shade_auto_smooth(angle=0.7)
            bpy.ops.object.modifier_apply(modifier=o.modifiers[0].name)
            count = triangles(o.data)
            modifier = o.modifiers.new("simplificar", "DECIMATE")
            modifier.ratio = min(1.0, max(ratio, least / count))
            bpy.ops.object.modifier_apply(modifier=modifier.name)
            totals[level] += triangles(o.data)
            made.append(o)
    for o in [o for o in bpy.data.objects if o not in made]:
        bpy.data.objects.remove(o)
    out = f"{REPO}/assets/models/{name}_lod.glb"
    bpy.ops.export_scene.gltf(
        filepath=out, export_format="GLB", export_tangents=True, export_image_format="NONE", export_animations=False
    )
    print("LISTO", name, "triángulos de las mallas:", totals, os.path.getsize(out) // 1024, "KiB")
