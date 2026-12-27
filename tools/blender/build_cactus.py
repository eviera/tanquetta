"""Chumberas (Opuntia ficus-indica) generadas por reglas, sin material externo.

Uso: blender -b --factory-startup --python tools/blender/build_cactus.py

Cada planta crece paleta sobre paleta: de un tronco corto salen de una a tres paletas por el borde de arriba, y así varias veces.
La textura la hace tools/textures/build_cactus.py: cuatro cuadros, uno por tipo de paleta.
"""

import math
import os
import random

import bpy
from mathutils import Matrix, Vector

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# Lados y anillos de cada paleta: de cerca y de lejos.
DETAIL = {"": (10, (0.62, 0.92, 1.0)), "_lod1": (6, (1.0,))}
# (semilla, troncos, niveles, largo de paleta en metros)
PLANTS = [(11, 5, 5, 0.40), (23, 4, 5, 0.37), (37, 3, 4, 0.36), (58, 6, 4, 0.38)]


def half_width(t):
    """Medio ancho de la paleta a la altura `t`, de 0 (base) a 1 (punta), para un largo de 1."""
    return 0.315 * math.sin(math.pi * min(max(t, 0), 1) ** 1.25) ** 0.62 if 0 < t < 1 else 0.0


def outline(angle):
    """Punto del borde; el ángulo se mide desde la punta."""
    t = 0.5 + 0.5 * math.cos(angle)
    return Vector((math.copysign(half_width(t), math.sin(angle)), 0, t))


def pad(place, length, thickness, tile, rng, out, detail):
    """Agrega una paleta: plana, más ancha arriba, apenas combada."""
    vertices, faces, uvs = out
    sides, radii = detail
    bend = rng.uniform(-0.10, 0.10)
    middle = Vector((0, 0, 0.55))
    corner = Vector((tile % 2, tile // 2)) * 0.5

    def add(point, bulge):
        flat = Vector((point.x, bulge * thickness / length + bend * (point.z - 0.5) ** 2, point.z))
        vertices.append(place @ (flat * length))
        uvs.append(corner + Vector((0.25 + point.x * 0.70, 0.02 + point.z * 0.46)))
        return len(vertices) - 1

    rim = [outline(2 * math.pi * (i + 0.5) / sides) for i in range(sides)]
    edge = [add(p, 0) for p in rim]
    for side in (1, -1):
        center = add(middle, side * 0.5)
        rings = [[add(middle.lerp(p, r), side * 0.5 * math.sqrt(1 - r**2.6)) for p in rim] for r in radii[:-1]] + [edge]
        for i in range(sides):
            j = (i + 1) % sides
            strip = [(center, rings[0][i], rings[0][j])]
            for inner, outer in zip(rings, rings[1:]):
                strip.append((inner[i], outer[i], outer[j], inner[j]))
            faces.extend(f if side < 0 else f[::-1] for f in strip)


def grow(seed, trunks, levels, size, detail):
    rng = random.Random(seed)
    out, centers = ([], [], []), []

    def sprout(place, length, level):
        middle = place @ Vector((0, 0, length * 0.5))
        tip = place @ Vector((0, 0, length))
        if min(middle.z, tip.z) < 0.10 or any((middle - c).length < 0.42 * length for c in centers):
            return
        centers.append(middle)
        # Abajo, leñosa y gruesa; en las puntas, más clara.
        tile = 3 if level == 0 else 2 if level >= levels - 1 and rng.random() < 0.6 else rng.randrange(2)
        pad(place, length, length * (0.22 if level == 0 else 0.10), tile, rng, out, detail)
        if level >= levels:
            return
        angles = rng.sample((-62, -28, 6, 36, 66), k=rng.choice((1, 2, 2, 3) if level else (2, 3, 3)))
        for angle in angles:
            turn = math.radians(angle + rng.uniform(-9, 9))
            joint = outline(turn) * length
            child = (
                place
                @ Matrix.Translation(joint - Vector((0, 0, 0.02)))
                @ Matrix.Rotation(turn * 0.75, 4, "Y")
                @ Matrix.Rotation(rng.uniform(-1.3, 1.3), 4, "Z")
                @ Matrix.Rotation(rng.uniform(-0.45, 0.45), 4, "X")
            )
            sprout(child, size * rng.uniform(0.72, 1.12), level + 1)

    for i in range(trunks):
        around = 2 * math.pi * (i + rng.uniform(-0.3, 0.3)) / trunks
        away = rng.uniform(0.15, 0.55)
        base = (
            Matrix.Translation((away * math.cos(around), away * math.sin(around), -0.06))
            @ Matrix.Rotation(around, 4, "Z")
            @ Matrix.Rotation(rng.uniform(0.05, 0.55), 4, "Y")
            @ Matrix.Rotation(rng.uniform(0, math.pi), 4, "Z")
        )
        sprout(base, size * 1.15, 0)
    return out


bpy.ops.wm.read_factory_settings(use_empty=True)
material = bpy.data.materials.new("scatter_cactus")
for i, suffix in ((i, suffix) for i in range(len(PLANTS)) for suffix in DETAIL):
    vertices, faces, uvs = grow(*PLANTS[i], DETAIL[suffix])
    mesh = bpy.data.meshes.new(f"cactus_{i}{suffix}")
    mesh.from_pydata(vertices, [], faces)
    layer = mesh.uv_layers.new()
    for loop in mesh.loops:
        layer.data[loop.index].uv = uvs[loop.vertex_index]
    mesh.materials.append(material)
    mesh.shade_smooth()
    mesh.validate()
    o = bpy.data.objects.new(mesh.name, mesh)
    bpy.context.collection.objects.link(o)
    mesh.calc_loop_triangles()
    print("PIEZA", o.name, len(mesh.loop_triangles), "triángulos", [round(v, 2) for v in o.dimensions])
out = f"{REPO}/assets/models/cactus.glb"
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_tangents=True, export_image_format="NONE")
print("LISTO", os.path.getsize(out) // 1024, "KiB")
