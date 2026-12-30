"""Convierte los modelos originales de Sketchfab en los tanques del juego.

Separa cada tanque en piezas móviles, lo lleva a escala real y lo exporta a glTF. También hornea mapas de
posición, normal y oclusión en espacio de tanque, que usa `tools/textures/paint_tanks.py` para repintar.

Uso (una carpeta por modelo, con `source/` y `textures/`, tal como los baja Sketchfab):
    blender -b --factory-startup --python tools/blender/build_tanks.py -- MODELO CARPETA_MODELO CARPETA_HORNEADO [--sin-hornear]

MODELO: panzer_ii | tiger | sherman | sherman_wreck | m1a2

El del Abrams viene en glTF: en su carpeta va directamente lo que trae el .zip.

Convención de salida: metros, origen en el suelo y en el centro del casco. En Blender el frente mira a +Y,
que glTF convierte en −Z, el "adelante" de Bevy.
"""

import collections
import glob
import os
import sys

import bpy
import numpy as np
from mathutils import Matrix, Vector

NAME, SOURCE, BAKE_DIR = sys.argv[sys.argv.index("--") + 1 :][:3]
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BAKE_SIZE = 2048


def load():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    fbx = glob.glob(SOURCE + "/source/*.fbx")
    if fbx:
        bpy.ops.import_scene.fbx(filepath=fbx[0])
    else:
        bpy.ops.import_scene.gltf(filepath=glob.glob(SOURCE + "/*.gltf")[0])
    objects = [o for o in bpy.data.objects if o.type == "MESH"]
    for o in objects:
        o.data.transform(o.matrix_world)
        o.parent, o.matrix_world = None, Matrix()
    return objects


def select(objects):
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]


def coords(obj):
    out = np.empty(len(obj.data.vertices) * 3, "f")
    obj.data.vertices.foreach_get("co", out)
    return out.reshape(-1, 3)


def split_loose(objects):
    """Separa en piezas sueltas y devuelve (objeto, material, mínimo, máximo, centro)."""
    select(objects)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.separate(type="LOOSE")
    bpy.ops.object.mode_set(mode="OBJECT")
    parts = []
    for o in list(bpy.context.selected_objects):
        if not o.data.polygons:
            # Vértices sueltos que quedaron en el original.
            bpy.data.objects.remove(o)
            continue
        co = coords(o)
        lo, hi = co.min(0), co.max(0)
        material = o.data.materials[o.data.polygons[0].material_index].name.split(".")[0]
        parts.append((o, material, lo, hi, (lo + hi) / 2))
    return parts


def assemble(groups, pivots, parents, to_game, prefix=""):
    """Une las piezas de cada grupo, aplica la escala y pone el origen en su eje de giro."""
    result = {}
    for name, objects in groups.items():
        select(objects)
        if len(objects) > 1:
            bpy.ops.object.join()
        o = bpy.context.view_layer.objects.active
        o.name = o.data.name = name
        o.data.transform(to_game)
        bpy.ops.object.material_slot_remove_unused()
        result[name] = o
    for name, o in result.items():
        if name in pivots:
            pivot = to_game @ Vector(pivots[name])
        else:
            co = coords(o)
            centered = name.startswith(("Wheel", "Sprocket", "Idler", "Roller"))
            pivot = Vector((co.min(0) + co.max(0)) / 2) if centered else Vector((0, 0, 0))
        o.data.transform(Matrix.Translation(-pivot))
        o.location = pivot
    bpy.context.view_layer.update()
    for child, parent in parents.items():
        world = result[child].matrix_world.copy()
        result[child].parent = result[parent]
        result[child].matrix_parent_inverse = Matrix()
        result[child].matrix_local = result[parent].matrix_world.inverted() @ world
    return result


def panzer_ii():
    # Original: frente a −X, derecha a +Y.
    groups = {}
    center_y = 0.125
    for o, material, lo, hi, c in split_loose(load()):
        side = "R" if c[1] > center_y else "L"
        size = hi - lo
        if material == "Tracks":
            key = f"Track_{side}"
        elif material == "Wheels" and size[0] > 0.40 and size[2] > 0.40:
            key = f"Wheel_{side}@{c[0]:.1f}"
        elif material == "Sandbags" and c[0] < -0.9 and c[1] < 0.3 and c[1] > -0.2:
            # Bolsa que tapa el visor del conductor.
            bpy.data.objects.remove(o)
            continue
        elif material == "Turret_n_Tools" and lo[2] > 0.45 and hi[0] < -0.60 and size[2] < 0.12 and (
            size[0] > 0.2 or lo[2] < 0.58 and size[2] > 0.08 or size[2] < 0.01
        ):
            key = "Gun"
        elif material in ("Turret_n_Tools", "Misc") and lo[2] > 0.335 and -0.85 < c[0] < 0.42:
            # El deflector que rodea la torreta está fijo al casco.
            key = "Hull" if hi[2] < 0.40 and size[1] > 0.4 else "Turret"
        else:
            key = "Hull"
        groups.setdefault(key, []).append((o, c))

    # Las piezas chicas de cada rueda (bulones, tapas) acompañan a la rueda que las contiene.
    names = {}
    for side in "LR":
        keys = sorted((k for k in groups if k.startswith(f"Wheel_{side}")), key=lambda k: float(k.split("@")[1]))
        for i, k in enumerate(keys):
            names[k] = f"Sprocket_{side}" if i == 0 else f"Idler_{side}" if i == len(keys) - 1 else f"Wheel_{side}{i - 1}"
    final = {names.get(k, k): [o for o, _ in v] for k, v in groups.items()}
    hubs = {names[k]: (groups[k][0][1], coords(groups[k][0][0])) for k in names}
    kept = []
    for o in final["Hull"]:
        co = coords(o)
        home = None
        if o.data.materials[o.data.polygons[0].material_index].name.startswith("Wheels"):
            for name, (hub, hub_co) in hubs.items():
                radius = (hub_co[:, 0].max() - hub_co[:, 0].min()) / 2
                same_side = (co[:, 1].mean() > center_y) == name.split("_")[1].startswith("R")
                if same_side and np.hypot(co[:, 0] - hub[0], co[:, 2] - hub[2]).max() < radius * 0.98 and (
                    co[:, 1].min() > hub_co[:, 1].min() - 0.03 and co[:, 1].max() < hub_co[:, 1].max() + 0.03
                ):
                    home = name
        (final[home] if home else kept).append(o)
    final["Hull"] = kept

    all_co = np.concatenate([coords(o) for v in final.values() for o in v])
    ground = min(coords(o)[:, 2].min() for o in final["Track_L"])
    scale = 4.81 / (all_co[:, 0].max() - all_co[:, 0].min())
    tracks = np.concatenate([coords(o) for k in ("Track_L", "Track_R") for o in final[k]])
    width = 2.22 / (tracks[:, 1].max() - tracks[:, 1].min())
    middle = (tracks[:, 1].max() + tracks[:, 1].min()) / 2
    print("ESCALA", scale, width, "centro", middle)
    # (x, y, z) original → derecha = +Y, adelante = −X.
    to_game = Matrix(((0, width, 0, -middle * width), (-scale, 0, 0, 0), (0, 0, scale, -ground * scale), (0, 0, 0, 1)))
    pivots = {"Turret": (-0.10, 0.02, 0.34), "Gun": (-0.60, 0.02, 0.52)}
    return assemble(final, pivots, {"Gun": "Turret"}, to_game)


def tiger():
    """Tiger I tardío. Original: frente a −Y, derecha a −X, en tres objetos: rodaje, torreta y casco. Casi a escala real."""
    center_x, middle_y = 0.03, -0.12
    # Ejes de un lado: (y, z, radio). Motriz, ocho ruedas y tensora.
    hubs = [(-2.71, 0.78, 0.465)] + [(y, 0.47, 0.42) for y in (-2.01, -1.45, -0.91, -0.37, 0.15, 0.68, 1.24, 1.77)] + [(2.48, 0.51, 0.32)]
    names = ["Sprocket_{}"] + [f"Wheel_{{}}{i}" for i in range(8)] + ["Idler_{}"]
    parts = split_loose(load())
    # Cuerpo de cada eslabón: marca por dónde pasa la oruga.
    path = np.array([c[1:] for o, m, lo, hi, c in parts if m == "chassis" and len(o.data.vertices) == 20 and hi[0] - lo[0] > 0.7])
    groups = collections.defaultdict(list)
    for o, material, lo, hi, c in parts:
        side = "R" if c[0] < center_x else "L"
        out = abs(c[0] - center_x)
        if material == "turret":
            gun = c[1] < -1.30 and out < 0.80 and lo[2] > 1.90
            key = "Gun" if gun else "Turret"
        elif material == "body":
            key = "Hull"
        elif lo[2] > 1.90:
            key = "Turret"  # eslabones de repuesto en los costados
        elif out < 1.0:
            key = "Hull"  # y los del frente
        else:
            reach = [np.hypot(c[1] - y, c[2] - z) / r for y, z, r in hubs]
            # Las dos chapitas que guían a cada eslabón pasan entre los discos de las ruedas.
            guide = len(o.data.vertices) == 12 and hi[0] - lo[0] < 0.0075 and hi[1] - lo[1] > 0.09
            if guide or min(reach) > 0.9 and np.linalg.norm(path - c[1:], axis=1).min() < 0.12:
                key = f"Track_{side}"
            else:
                # Las ruedas están encimadas: un bulón es de la que tiene un disco a esa distancia del centro. Las impares van adentro.
                inner = 1.17 < out < 1.44
                near = [i for i, d in enumerate(reach) if d < 0.9 and (d < 0.3 or i in (0, 9) or (i % 2 == 1) == inner)]
                key = names[min(near or range(10), key=lambda i: reach[i])].format(side)
        groups[key].append(o)
    print("PIEZAS", {k: len(v) for k, v in sorted(groups.items())})

    # Con esta escala quedan el largo con el cañón (8,45 m), el ancho (3,70 m) y las ruedas (80 cm) reales, a 1 % cada uno.
    s = 0.955
    ground = np.concatenate([coords(o) for o in groups["Track_L"]])[:, 2].min()
    everything = np.concatenate([coords(o) for v in groups.values() for o in v if o.dimensions[2] < 1.6])
    print("ESCALA", s, "medidas", (everything.max(0) - everything.min(0)) * s)
    to_game = Matrix(((-s, 0, 0, center_x * s), (0, -s, 0, middle_y * s), (0, 0, s, -ground * s), (0, 0, 0, 1)))
    pivots = {"Turret": (0.025, -0.12, 1.85), "Gun": (0.035, -1.25, 2.265)}
    for side, x in (("L", 1.36), ("R", -1.30)):
        for name, (y, z, _) in zip(names, hubs):
            pivots[name.format(side)] = (x, y, z)
    return assemble(groups, pivots, {"Gun": "Turret"}, to_game)


def sherman():
    # Original: frente a −Y, derecha a −X.
    center_x = 0.225
    groups = {}
    wheels = []
    for o, material, lo, hi, c in split_loose(load()):
        side = "R" if c[0] < center_x else "L"
        size = hi - lo
        if material == "Tracks":
            key = f"Track_{side}"
        elif material == "Turret":
            gun = c[1] < 0.42 and (size[1] > 0.5 or size[0] > 0.3)
            key = "Gun" if gun else "Turret"
        elif material == "Wheels":
            wheels.append((o, lo, hi, c, side))
            continue
        else:
            key = "Hull"
            if len(o.data.vertices) > 2200 and size[1] > 2.0:
                fold_skirts(o, center_x)
        groups.setdefault(key, []).append(o)

    def is_wheel(y0, y1, z0, z1):
        return lambda lo, hi, c: lo[1] > y0 and hi[1] < y1 and lo[2] > z0 and hi[2] < z1

    tests = {"Sprocket": is_wheel(-0.60, -0.20, 0.20, 0.60), "Idler": is_wheel(1.85, 2.20, 0.25, 0.58)}
    for i, y in enumerate((-0.13, 0.305, 0.575, 1.01, 1.27, 1.70)):
        tests[f"Wheel{i}"] = is_wheel(y - 0.135, y + 0.135, 0.09, 0.36)
    for o, lo, hi, c, side in wheels:
        key = "Hull"
        for name, test in tests.items():
            round_part = abs((hi - lo)[1] - (hi - lo)[2]) < 0.03
            if test(lo, hi, c) and round_part:
                key = f"Wheel_{side}{name[5:]}" if name.startswith("Wheel") else f"{name}_{side}"
        groups.setdefault(key, []).append(o)

    hull = np.concatenate([coords(o) for o in groups["Hull"]])
    tracks = np.concatenate([coords(o) for k in ("Track_L", "Track_R") for o in groups[k]])
    s = 5.84 / (hull[:, 1].max() - hull[:, 1].min())
    middle_y = (hull[:, 1].max() + hull[:, 1].min()) / 2
    middle_x = (tracks[:, 0].max() + tracks[:, 0].min()) / 2
    print("ESCALA", s, "ancho orugas", (tracks[:, 0].max() - tracks[:, 0].min()) * s, "centro", middle_x)
    to_game = Matrix(((-s, 0, 0, middle_x * s), (0, -s, 0, middle_y * s), (0, 0, s, -tracks[:, 2].min() * s), (0, 0, 0, 1)))
    pivots = {"Turret": (0.225, 0.86, 1.02), "Gun": (0.225, 0.42, 1.17)}
    return assemble(groups, pivots, {"Gun": "Turret"}, to_game)


def fold_skirts(o, center_x, half_width=0.645):
    """Pliega los faldones de posguerra contra el casco: un M4A1 de 1943 no los llevaba."""
    co = coords(o)
    out = np.abs(co[:, 0] - center_x) - half_width
    move = (out > 0) & (co[:, 2] < 0.72)
    co[move, 0] = center_x + np.sign(co[move, 0] - center_x) * half_width
    o.data.vertices.foreach_set("co", co.ravel())
    o.data.update()
    select([o])
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.dissolve_degenerate(threshold=0.0005)
    bpy.ops.object.mode_set(mode="OBJECT")


def sherman_wreck():
    objects = load()
    co = np.concatenate([coords(o) for o in objects])
    # Misma escala que el Sherman sano; el suelo es el de la oruga, no el de los restos caídos.
    s = 5.84 / 2.80
    middle = Vector((2.197, 0.84, 0.0))
    ground = np.percentile(co[:, 2], 0.5)
    to_game = Matrix(((-s, 0, 0, middle.x * s), (0, -s, 0, middle.y * s), (0, 0, s, -ground * s), (0, 0, 0, 1)))
    return assemble({"Wreck": objects}, {}, {}, to_game)


def m1a2():
    """Abrams M1A2. Original: frente a −Y, derecha a −X; ya viene separado en piezas. La motriz va atrás y la tensora adelante."""
    groups = {}
    wheels = {"L": [], "R": []}
    for o in load():
        co = coords(o)
        lo, hi = co.min(0), co.max(0)
        c = (lo + hi) / 2
        side = "R" if c[0] < 0 else "L"
        size = hi - lo
        name = o.name.split(".")[0]
        if name == "КОРПУС":  # casco
            key = "Hull"
        elif name in ("БАШНЯ", "трос"):  # torreta y cable de remolque, que cuelga de ella
            key = "Turret"
        elif name == "СТВОЛ":  # cañón
            key = "Gun"
        elif name == "Куб":
            key = f"Sprocket_{side}"
        elif size[1] > 1.5:
            key = f"Track_{side}"
        else:
            wheels[side].append((c[1], o))
            continue
        groups.setdefault(key, []).append(o)
    for side, found in wheels.items():
        for i, (_, o) in enumerate(sorted(found, key=lambda wheel: wheel[0])):
            groups[f"Idler_{side}" if i == 0 else f"Wheel_{side}{i - 1}"] = [o]

    hull = coords(groups["Hull"][0])
    tracks = np.concatenate([coords(groups[k][0]) for k in ("Track_L", "Track_R")])
    # Con esta escala el largo (7,92 m) y el ancho (3,66 m) reales quedan a 1 % cada uno: el modelo es apenas más ancho.
    s = 3.07
    size = (hull.max(0) - hull.min(0)) * s
    middle_y = (hull[:, 1].max() + hull[:, 1].min()) / 2
    print("ESCALA", s, "casco", size, "ancho orugas", (tracks[:, 0].max() - tracks[:, 0].min()) * s)
    to_game = Matrix(((-s, 0, 0, 0), (0, -s, 0, middle_y * s), (0, 0, s, -tracks[:, 2].min() * s), (0, 0, 0, 1)))
    pivots = {"Turret": (0.0, 0.285, 0.53), "Gun": (-0.022, -0.20, 0.691)}
    return assemble(groups, pivots, {"Gun": "Turret"}, to_game)


def bake(objects):
    """Hornea por material: posición, normal y oclusión en espacio de tanque."""
    os.makedirs(BAKE_DIR, exist_ok=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for backend in ("METAL", "OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = backend
            prefs.get_devices()
            for d in prefs.devices:
                d.use = True
            scene.cycles.device = "GPU"
            break
        except TypeError:
            continue
    scene.render.bake.margin = 8
    materials = {m.name: m for o in objects for m in o.data.materials}
    for attribute in ("position", "normal", "ao"):
        scene.cycles.samples = 48 if attribute == "ao" else 1
        images = {}
        for name, m in materials.items():
            nodes = m.node_tree.nodes
            nodes.clear()
            output = nodes.new("ShaderNodeOutputMaterial")
            image = bpy.data.images.new(f"{name}_{attribute}", BAKE_SIZE, BAKE_SIZE, float_buffer=True, alpha=True)
            image.colorspace_settings.name = "Non-Color"
            image.generated_color = (0, 0, 0, 0)
            target = nodes.new("ShaderNodeTexImage")
            target.image = image
            nodes.active = target
            if attribute == "ao":
                shader = nodes.new("ShaderNodeBsdfDiffuse")
                m.node_tree.links.new(shader.outputs[0], output.inputs[0])
            else:
                shader = nodes.new("ShaderNodeEmission")
                geometry = nodes.new("ShaderNodeNewGeometry")
                m.node_tree.links.new(geometry.outputs[attribute.capitalize()], shader.inputs[0])
                m.node_tree.links.new(shader.outputs[0], output.inputs[0])
            images[name] = image
        select(objects)
        bpy.ops.object.bake(type="AO" if attribute == "ao" else "EMIT", use_clear=False)
        for name, image in images.items():
            pixels = np.empty(BAKE_SIZE * BAKE_SIZE * 4, "f")
            image.pixels.foreach_get(pixels)
            # Fila 0 arriba, como en los archivos de imagen.
            pixels = pixels.reshape(BAKE_SIZE, BAKE_SIZE, 4)[::-1]
            np.save(f"{BAKE_DIR}/{name.split('.')[0]}_{attribute}.npy", pixels.astype("f2"))


def split_track(track, variants=4):
    """Convierte una oruga rígida en eslabones sueltos, para que el juego los haga circular.

    Deja un objeto vacío con el nombre de la oruga y un hijo por eslabón, en su lugar y orden de reposo (el primero es
    el de abajo al medio y siguen hacia adelante). Todos comparten unas pocas mallas, así la GPU los dibuja juntos.
    """
    name = track.name
    pieces = [(o, coords(o)) for o, *_ in split_loose([track])]
    # Pieza que aparece una sola vez por eslabón: la más grande.
    count = collections.Counter(len(c) for _, c in pieces)
    size = max(n for n, times in count.items() if times > 40)
    anchors = []
    for center in (c.mean(0) for _, c in pieces if len(c) == size):
        # El Sherman y el Abrams originales traen un eslabón repetido encima de otro.
        if all(np.linalg.norm(center - other) > 0.06 for other in anchors):
            anchors.append(center)
    # Orden a lo largo del recorrido, por vecino más cercano, desde abajo y al medio.
    start = min(range(len(anchors)), key=lambda i: abs(anchors[i][1]) + 10 * anchors[i][2])
    path, pending = [anchors.pop(start)], anchors
    while pending:
        gaps = [np.linalg.norm(c - path[-1]) + (0.05 if len(path) == 1 and c[1] < path[0][1] else 0) for c in pending]
        path.append(pending.pop(int(np.argmin(gaps))))
    path = np.array(path)
    tangent = np.roll(path, -1, 0) - np.roll(path, 1, 0)
    tangent /= np.linalg.norm(tangent, axis=1)[:, None]
    pitch = np.linalg.norm(np.roll(path, -1, 0) - path, axis=1)
    print("ESLABONES", name, len(path), "paso", pitch.min().round(4), pitch.mean().round(4), pitch.max().round(4))
    links = [[] for _ in path]
    for o, c in pieces:
        middle = c.mean(0)
        i = int(np.argmin(np.linalg.norm((path - middle)[:, 1:], axis=1)))
        along = float((middle - path[i]) @ tangent[i])
        links[(i - 1) % len(path) if along < -0.25 * pitch.mean() else i].append(o)
    pieces_per_link = collections.Counter(len(l) for l in links).most_common(1)[0][0]
    models = [i for i, l in enumerate(links) if len(l) == pieces_per_link][:variants]
    print("  piezas por eslabón", collections.Counter(len(l) for l in links), "modelos", models)

    def frame(i):
        """Marco del eslabón: +Y hacia donde sigue el recorrido, +X a la derecha del tanque."""
        x, y = Vector((1, 0, 0)), Vector(tangent[i])
        matrix = Matrix((x, y, x.cross(y))).transposed().to_4x4()
        matrix.translation = Vector(path[i])
        return matrix

    meshes = []
    for i in models:
        select(links[i])
        if len(links[i]) > 1:
            bpy.ops.object.join()
        o = bpy.context.view_layer.objects.active
        o.data.transform(frame(i).inverted() @ o.matrix_world)
        o.data.name = f"Link_{name[-1]}_{i}"
        meshes.append(o.data)
    for o in [o for o, _ in pieces]:
        try:
            bpy.data.objects.remove(o)
        except ReferenceError:
            pass  # Ya se unió a otro.
    root = bpy.data.objects.new(name, None)
    bpy.context.collection.objects.link(root)
    for i in range(len(path)):
        link = bpy.data.objects.new(f"Link_{name[-1]}_{i:03}", meshes[i % len(meshes)])
        bpy.context.collection.objects.link(link)
        link.parent = root
        link.matrix_world = frame(i)


parts = {"panzer_ii": panzer_ii, "tiger": tiger, "sherman": sherman, "sherman_wreck": sherman_wreck, "m1a2": m1a2}[NAME]()
for name, o in sorted(parts.items()):
    o.data.calc_loop_triangles()
    print("PIEZA", name, len(o.data.loop_triangles), [round(v, 2) for v in o.matrix_world.translation], [round(v, 2) for v in o.dimensions])

if "--sin-hornear" not in sys.argv:
    bake(list(parts.values()))
for name in ("Track_L", "Track_R"):
    if name in parts:
        split_track(parts[name])

# Copia de la lista: renombrar reordena la colección mientras se recorre.
for m in list(bpy.data.materials):
    m.name = f"{NAME}_{m.name.split('.')[0].lower()}"
out = f"{REPO}/assets/models/{NAME}.glb"
os.makedirs(os.path.dirname(out), exist_ok=True)
bpy.ops.export_scene.gltf(
    filepath=out, export_format="GLB", export_tangents=True, export_materials="EXPORT", export_image_format="NONE", export_animations=False
)
print("LISTO", out, os.path.getsize(out) // 1024, "KiB")
