"""Árboles, setos y arbustos del campo: tronco y ramas con volumen, y la copa hecha con planos que llevan la foto de una rama.

Todo usa una sola imagen de 2 × 2 cuadros (`tools/textures/build_countryside.py`): tres ramas y la corteza.
Uso: blender -b --factory-startup --python tools/blender/build_trees.py
"""

import math
import os
import random

import bpy
from mathutils import Matrix, Vector

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# Esquina de cada cuadro de la imagen, con el origen abajo a la izquierda.
SPRAYS = [(0.0, 0.5), (0.5, 0.5), (0.0, 0.0)]
BARK = (0.5, 0.0)
EDGE = 0.004


class Shape:
    def __init__(self, seed):
        self.random = random.Random(seed)
        self.points, self.faces, self.uvs, self.normals, self.shades = [], [], [], [], []

    def face(self, corners, uvs, normals, shades):
        first = len(self.points)
        self.points += corners
        self.faces.append(tuple(range(first, first + len(corners))))
        self.uvs += uvs
        self.normals += normals
        self.shades += shades

    def limb(self, path, radii, sides=7, shade=0.8):
        """Tronco o rama: un tubo que se afina, con la corteza repetida en cada tramo."""
        rings = []
        for i, point in enumerate(path):
            way = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
            side = way.orthogonal().normalized()
            other = way.cross(side)
            rings.append([(side * math.cos(a) + other * math.sin(a)) for a in (math.tau * k / sides for k in range(sides + 1))])
        for i in range(len(path) - 1):
            for k in range(sides):
                corners = [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)]
                across = lambda k: BARK[0] + EDGE + (0.5 - 2 * EDGE) * k / sides
                up = lambda j: BARK[1] + EDGE + (0.5 - 2 * EDGE) * (j - i)
                self.face([path[j] + rings[j][q] * radii[j] for j, q in corners], [(across(q), up(j)) for j, q in corners],
                          [rings[j][q] for j, q in corners], [shade] * 4)

    def spray(self, at, size, outward, center, shade, kinds):
        """Un plano con una rama. La luz le da como si fuera parte de una copa redonda, y no como a un cartón."""
        r = self.random
        facing = (outward + Vector((r.uniform(-1, 1), r.uniform(-1, 1), r.uniform(-0.6, 1.0))) * 0.75).normalized()
        turn = Matrix.Rotation(r.uniform(-0.7, 0.7), 3, facing)
        across = turn @ facing.cross(Vector((0, 0, 1))).normalized()
        up = across.cross(facing).normalized() * -1
        if up.z < 0:
            up, across = -up, -across
        u, v = SPRAYS[r.choice(kinds)]
        flip = r.random() < 0.5
        corners, uvs, normals = [], [], []
        for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            point = at + across * x * size / 2 + up * y * size / 2
            corners.append(point)
            s = (-x if flip else x) * 0.5 + 0.5
            uvs.append((u + EDGE + (0.5 - 2 * EDGE) * s, v + EDGE + (0.5 - 2 * EDGE) * (y * 0.5 + 0.5)))
            normals.append(((point - center).normalized() + Vector((0, 0, 0.35))).normalized())
        self.face(corners, uvs, normals, [shade] * 4)

    def crown(self, blobs, count, size, kinds, hollow=0.45):
        """Reparte ramas en varias masas redondas: centro, radio y cuánto de las ramas lleva cada una."""
        r = self.random
        whole = sum(blob[2] for blob in blobs)
        middle = sum((blob[0] * blob[2] for blob in blobs), Vector()) / whole
        bottom = min(blob[0].z - blob[1].z for blob in blobs)
        top = max(blob[0].z + blob[1].z for blob in blobs)
        for center, radius, share in blobs:
            for _ in range(round(count * share / whole)):
                way = Vector((r.gauss(0, 1), r.gauss(0, 1), r.gauss(0, 1))).normalized()
                deep = r.uniform(hollow, 1.0) ** 0.5
                at = center + Vector((way.x * radius.x, way.y * radius.y, way.z * radius.z)) * deep
                lit = 0.42 + 0.34 * (at.z - bottom) / (top - bottom) + 0.30 * (deep - 0.67) / 0.33
                self.spray(at, size * r.uniform(0.8, 1.25), way, middle.lerp(center, 0.6), max(0.3, min(lit, 1.0)), kinds)

    def build(self, name):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.points, [], self.faces)
        layer = mesh.uv_layers.new(name="UVMap")
        color = mesh.color_attributes.new("Color", "BYTE_COLOR", "CORNER")
        for i in range(len(mesh.loops)):
            layer.data[i].uv = self.uvs[i]
            color.data[i].color = (*(self.shades[i] ** 2.2,) * 3, 1)
        mesh.normals_split_custom_set(self.normals)
        mesh.materials.append(MATERIAL)
        thing = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(thing)
        mesh.calc_loop_triangles()
        print("PIEZA", name, len(mesh.loop_triangles), "triángulos", [round(v, 1) for v in thing.dimensions])


def tree(name, seed, height, spread, trunk, blobs, sprays, size, kinds):
    """`blobs`: masas de la copa como (distancia al tronco, altura, radio, alto), en partes de `spread` y de `height`."""
    for level, (share, bigger) in enumerate([(1.0, 1.0), (0.24, 1.75)]):
        shape = Shape(seed)
        r = shape.random
        lean = Vector((r.uniform(-0.04, 0.04), r.uniform(-0.04, 0.04), 1)) * height
        path = [lean * t + Vector((r.uniform(-1, 1), r.uniform(-1, 1), 0)) * 0.012 * height * (t > 0) for t in (0, 0.03, 0.14, 0.3, 0.46, 0.62, 0.78)]
        path[0].z -= 0.4
        shape.limb(path, [trunk * k for k in (1.9, 1.25, 1.0, 0.86, 0.66, 0.42, 0.12)], 8 if level == 0 else 5)
        masses = []
        for i, (away, up, radius, tall) in enumerate(blobs):
            angle = math.tau * (i * 0.38 + r.uniform(-0.05, 0.05))
            center = Vector((math.cos(angle) * away * spread, math.sin(angle) * away * spread, up * height)) + Vector((lean.x, lean.y, 0)) * up
            masses.append((center, Vector((radius * spread, radius * spread, tall * height)), radius * radius * tall))
            if away > 0.1 and level == 0:
                start = path[2].lerp(path[4], min(1, max(0, (up - 0.35) * 2)))
                bend = start.lerp(center, 0.5) + Vector((0, 0, -0.03 * height))
                shape.limb([start, bend, center], [trunk * 0.42, trunk * 0.28, trunk * 0.08], 5, 0.7)
        shape.crown(masses, sprays * share, size * bigger, kinds)
        shape.build(f"{name}_{seed}" + ("_lod1" if level else ""))


def hedge(name, index, long, thick, tall, sprays, size, kinds, seed):
    for level, (share, bigger) in enumerate([(1.0, 1.0), (0.3, 1.6)]):
        shape = Shape(seed)
        r = shape.random
        masses = [(Vector((x * long, r.uniform(-0.15, 0.15) * thick, tall * r.uniform(0.44, 0.56))),
                   Vector((0.42 * long, 0.5 * thick, tall * r.uniform(0.44, 0.52))), 1) for x in (-0.3, 0, 0.3)]
        shape.crown(masses, sprays * share, size * bigger, kinds, 0.3)
        shape.build(f"{name}_{index}" + ("_lod1" if level else ""))


bpy.ops.wm.read_factory_settings(use_empty=True)
MATERIAL = bpy.data.materials.new("foliage")
ROUND = [(0, 0.80, 0.62, 0.20), (0.55, 0.58, 0.52, 0.17), (0.58, 0.62, 0.50, 0.16), (0.52, 0.55, 0.52, 0.16), (0.56, 0.66, 0.46, 0.15), (0.5, 0.6, 0.5, 0.15)]
TALL = [(0, 0.86, 0.5, 0.14), (0.42, 0.66, 0.55, 0.16), (0.46, 0.58, 0.55, 0.16), (0.44, 0.74, 0.48, 0.14), (0.4, 0.48, 0.5, 0.12), (0.36, 0.8, 0.4, 0.12)]
SLIM = [(0.05, 0.92, 0.55, 0.10), (0.12, 0.78, 0.85, 0.13), (0.12, 0.62, 1.0, 0.14), (0.12, 0.46, 1.0, 0.14), (0.1, 0.31, 0.9, 0.12)]
tree("tree", 0, 9.0, 3.6, 0.20, ROUND, 330, 1.75, [0, 1])
tree("tree", 1, 12.5, 4.2, 0.26, TALL, 400, 2.0, [0, 1])
tree("tree", 2, 14.5, 1.5, 0.19, SLIM, 260, 1.6, [1, 0])
for i in range(3):
    hedge("hedge", i, 3.6, 2.0, 2.5, 74, 1.35, [2, 2, 0], 40 + i)
for i in range(2):
    hedge("bush", i, 1.9, 1.7, 1.5, 34, 1.0, [2, 1], 60 + i)
out = f"{REPO}/assets/models/trees.glb"
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_tangents=True, export_vertex_color="ACTIVE", export_image_format="NONE")
print("LISTO", os.path.getsize(out) // 1024, "KiB")
