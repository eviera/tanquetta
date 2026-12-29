"""Saca una «foto» de una rama de un árbol de Poly Haven: color y relieve, con fondo transparente.

Los árboles originales tienen millones de triángulos. Con estas ramas, `build_trees.py` arma otros livianos.
Uso: blender -b --factory-startup --python tools/blender/render_foliage.py -- CARPETA_DEL_ÁRBOL SALIDA NOMBRE RADIO SEMILLA
"""

import glob
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Vector

source, out, name, radius, seed = sys.argv[sys.argv.index("--") + 1 :]
radius, seed = float(radius), int(seed)
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=glob.glob(f"{source}/*.gltf")[0])
tree = next(o for o in bpy.context.scene.objects if o.type == "MESH")
mesh = tree.data
points = np.empty(len(mesh.vertices) * 3, np.float32)
mesh.vertices.foreach_get("co", points)
place = np.array(tree.matrix_world)
points = points.reshape(-1, 3) @ place[:3, :3].T + place[:3, 3]
low, high = points.min(0), points.max(0)
tall = high[2] - low[2]

# Un punto del borde de la copa, y la cámara mirándolo desde afuera.
crown = points[points[:, 2] > low[2] + 0.45 * tall]
middle = crown.mean(0)
away = np.linalg.norm(crown - middle, axis=1)
rim = crown[away > np.quantile(away, 0.86)]
rim = rim[np.abs(rim[:, 2] - middle[2]) < 0.35 * tall]
spot = rim[np.random.default_rng(seed).integers(len(rim))]
spot = middle + (spot - middle) * (1 - radius * 0.75 / np.linalg.norm(spot - middle))
view = Vector(spot - middle).normalized()

faces = np.empty(len(mesh.polygons) * 3, np.int32)
mesh.polygons.foreach_get("vertices", faces)
far = np.linalg.norm(points[faces.reshape(-1, 3)].mean(1) - spot, axis=1) > radius * 0.92
edit = bmesh.new()
edit.from_mesh(mesh)
edit.faces.ensure_lookup_table()
bmesh.ops.delete(edit, geom=[edit.faces[i] for i in np.flatnonzero(far)], context="FACES")
edit.to_mesh(mesh)
edit.free()

scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.device, scene.cycles.samples = "CPU", 24
scene.cycles.max_bounces = scene.cycles.transparent_max_bounces = 64
scene.render.film_transparent = True
scene.render.resolution_x = scene.render.resolution_y = 512
scene.view_settings.view_transform = "Raw"
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
camera = bpy.data.objects.new("camara", bpy.data.cameras.new("camara"))
scene.collection.objects.link(camera)
scene.camera = camera
camera.data.type, camera.data.ortho_scale = "ORTHO", 1.96 * radius
camera.location, camera.rotation_euler = Vector(spot) + view * 20, view.to_track_quat("Z", "Y").to_euler()


def flat(material, kind):
    """El material pasa a emitir su color, o la orientación de cada punto, sin luces ni sombras."""
    tree = material.node_tree
    add, link = tree.nodes.new, tree.links.new
    base = next(node for node in tree.nodes if node.type == "BSDF_PRINCIPLED")
    end = next(node for node in tree.nodes if node.type == "OUTPUT_MATERIAL")
    glow, mix = add("ShaderNodeEmission"), add("ShaderNodeMixShader")
    if kind == "color" and base.inputs["Base Color"].is_linked:
        gamma = add("ShaderNodeGamma")
        gamma.inputs[1].default_value = 1 / 2.2
        link(base.inputs["Base Color"].links[0].from_socket, gamma.inputs[0])
        link(gamma.outputs[0], glow.inputs[0])
    elif kind == "normal":
        geometry, turn, scale = add("ShaderNodeNewGeometry"), add("ShaderNodeVectorTransform"), add("ShaderNodeVectorMath")
        turn.vector_type, turn.convert_from, turn.convert_to = "NORMAL", "WORLD", "CAMERA"
        scale.operation = "MULTIPLY_ADD"
        scale.inputs[1].default_value, scale.inputs[2].default_value = (0.5, 0.5, -0.5), (0.5, 0.5, 0.5)
        link(geometry.outputs["Normal"], turn.inputs[0])
        link(turn.outputs[0], scale.inputs[0])
        link(scale.outputs[0], glow.inputs[0])
    alpha = base.inputs["Alpha"]
    if alpha.is_linked:
        link(alpha.links[0].from_socket, mix.inputs[0])
    else:
        mix.inputs[0].default_value = 1
    link(add("ShaderNodeBsdfTransparent").outputs[0], mix.inputs[1])
    link(glow.outputs[0], mix.inputs[2])
    link(mix.outputs[0], end.inputs[0])


for kind in ("color", "normal"):
    for material in mesh.materials:
        flat(material, kind)
    scene.render.filepath = f"{out}/{name}_{kind}.png"
    bpy.ops.render.render(write_still=True)
