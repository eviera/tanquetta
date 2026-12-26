"""Renderiza un tanque ya exportado con sus texturas repintadas, para compararlo con fotos.

Uso: blender -b --factory-startup --python tools/blender/preview.py -- MODELO CARPETA_PNG SALIDA_PREFIJO
"""

import math
import os
import sys

import bpy
from mathutils import Vector

model, textures, out = sys.argv[sys.argv.index("--") + 1 :][:3]
repo = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=f"{repo}/assets/models/{model}.glb")
for m in bpy.data.materials:
    m.use_nodes = True
    tree = m.node_tree
    tree.nodes.clear()
    shader, output = tree.nodes.new("ShaderNodeBsdfPrincipled"), tree.nodes.new("ShaderNodeOutputMaterial")
    tree.links.new(shader.outputs[0], output.inputs[0])

    def texture(kind):
        node = tree.nodes.new("ShaderNodeTexImage")
        node.image = bpy.data.images.load(f"{textures}/{m.name.split('.')[0]}_{kind}.png")
        if kind != "color":
            node.image.colorspace_settings.name = "Non-Color"
        return node.outputs[0]

    tree.links.new(texture("color"), shader.inputs["Base Color"])
    normal, split = tree.nodes.new("ShaderNodeNormalMap"), tree.nodes.new("ShaderNodeSeparateColor")
    tree.links.new(texture("normal"), normal.inputs[1])
    tree.links.new(normal.outputs[0], shader.inputs["Normal"])
    tree.links.new(texture("orm"), split.inputs[0])
    tree.links.new(split.outputs[1], shader.inputs["Roughness"])
    tree.links.new(split.outputs[2], shader.inputs["Metallic"])

scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.samples, scene.cycles.use_denoising = 32, True
prefs = bpy.context.preferences.addons["cycles"].preferences
try:
    prefs.compute_device_type = "METAL" if sys.platform == "darwin" else "OPTIX"
    prefs.get_devices()
    for d in prefs.devices:
        d.use = True
    scene.cycles.device = "GPU"
except TypeError:
    pass
world = bpy.data.worlds.new("cielo")
scene.world = world
world.use_nodes = True
world.node_tree.nodes["Background"].inputs[0].default_value = (0.42, 0.56, 0.80, 1)
sun = bpy.data.objects.new("sol", bpy.data.lights.new("sol", "SUN"))
sun.data.energy, sun.data.angle, sun.data.color = 4.5, 0.01, (1.0, 0.94, 0.84)
sun.rotation_euler = (math.radians(48), 0, math.radians(150))
scene.collection.objects.link(sun)
bpy.ops.mesh.primitive_plane_add(size=80)
sand = bpy.data.materials.new("arena")
sand.use_nodes = True
sand.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.50, 0.35, 0.20, 1)
sand.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 1
bpy.context.object.data.materials.append(sand)

scene.render.resolution_x, scene.render.resolution_y = 1200, 750
scene.view_settings.view_transform = "AgX"
camera = bpy.data.objects.new("camara", bpy.data.cameras.new("camara"))
scene.collection.objects.link(camera)
scene.camera, camera.data.lens = camera, 55
target = Vector((0, 0, 1.05))
for name, d in {"frente": (0.75, 1, 0.32), "atras": (-0.8, -1, 0.5), "lado": (1, 0.1, 0.12)}.items():
    d = Vector(d).normalized()
    camera.location = target + d * (8.6 if model == "panzer_ii" else 10.4)
    camera.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    scene.render.filepath = f"{out}_{name}.png"
    bpy.ops.render.render(write_still=True)
