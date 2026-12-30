"""Dibuja las municiones de cada tanque para los recuadros de la pantalla.

    blender -b --factory-startup --python tools/blender/build_ammo_icons.py

Genera `assets/textures/hud/*.png` con fondo transparente. Las medidas de vainas y proyectiles están en milímetros:
20 × 138 mm B y 7,92 × 57 mm. Los colores: negro la perforante, negro con punta blanca la de tungsteno y amarillo la
explosiva (https://forum.warthunder.com/t/german-ww2-spaag-flaks-20-50mm-and-their-ammunition/833); punta negra para la SmK con
trazadora (https://en.wikipedia.org/wiki/K_bullet). Las del Sherman: 75 × 350 mm R y 7,62 × 63 mm; negras las perforantes y verde
oliva con ojiva de espoleta la explosiva, que eran los colores del ejército de Estados Unidos en 1943. La M61 lleva capuchón y ojiva
postiza; la M72 es maciza. Las del Tiger: 88 × 571 mm R, con los mismos colores que las otras alemanas. Las del Abrams: 120 × 570 mm, con vaina que se quema y culote de acero; la flecha asoma de su casquillo y la
M830A1 termina en una punta fina. La forma exacta de los proyectiles es ESTIMADA.

Con nombres después de `--` dibuja solo esos: ... -- m829a1 m830a1 m240
"""

import math
import os
import sys

import bpy
import numpy as np

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "assets", "textures", "hud")
SIZE = (480, 180)

BRASS = ((0.72, 0.43, 0.13), 1.0, 0.27)
COPPER = ((0.62, 0.23, 0.10), 1.0, 0.32)
STEEL = ((0.42, 0.42, 0.43), 1.0, 0.35)
BLACK = ((0.018, 0.018, 0.02), 0.0, 0.38)
YELLOW = ((0.80, 0.47, 0.03), 0.0, 0.42)
PALE = ((0.70, 0.70, 0.66), 0.0, 0.45)
NICKEL = ((0.60, 0.50, 0.40), 1.0, 0.30)
LINK = ((0.09, 0.09, 0.10), 1.0, 0.42)
OLIVE = ((0.105, 0.125, 0.045), 0.0, 0.45)
CLOTH = ((0.50, 0.44, 0.31), 0.0, 0.85)


def material(look):
    color, metallic, roughness = look
    name = f"{color}{metallic}"
    if name in bpy.data.materials:
        return bpy.data.materials[name]
    result = bpy.data.materials.new(name)
    result.use_nodes = True
    shader = result.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Metallic"].default_value = metallic
    shader.inputs["Roughness"].default_value = roughness
    return result


def lathe(profile, look, x=0.0, z=0.0, steps=96):
    """Sólido de revolución acostado sobre el eje X. `profile`: (posición, radio)."""
    vertices, faces = [], []
    for position, radius in profile:
        for i in range(steps):
            angle = math.tau * i / steps
            vertices.append((x + position, radius * math.cos(angle), z + radius * math.sin(angle)))
    for row in range(len(profile) - 1):
        for i in range(steps):
            j = (i + 1) % steps
            faces.append((row * steps + i, row * steps + j, (row + 1) * steps + j, (row + 1) * steps + i))
    faces.append(tuple(range(steps)))
    faces.append(tuple(range((len(profile) - 1) * steps, len(profile) * steps)))
    mesh = bpy.data.meshes.new("pieza")
    mesh.from_pydata(vertices, [], faces)
    mesh.materials.append(material(look))
    mesh.polygons.foreach_set("use_smooth", [len(face.vertices) == 4 for face in mesh.polygons])
    mesh.update()
    item = bpy.data.objects.new("pieza", mesh)
    bpy.context.collection.objects.link(item)
    item.modifiers.new("aristas", "EDGE_SPLIT").split_angle = math.radians(28)
    return item


def ogive(start, end, radius, tip, steps=14):
    """Perfil de ojiva entre dos posiciones, que termina con radio `tip`."""
    return [
        (start + (end - start) * i / steps, tip + (radius - tip) * math.sqrt(max(0.0, 1.0 - (i / steps) ** 1.9)))
        for i in range(steps + 1)
    ]


def cannon_case():
    lathe([(0, 13.2), (0.8, 14.4), (3.6, 14.4), (4.4, 12.6), (6.2, 12.6), (7.4, 14.5), (8, 16), (11.5, 16), (12.4, 14.6),
           (108, 13.3), (119, 10.9), (138, 10.7), (138, 9.9)], BRASS)


def solid_round():
    cannon_case()
    lathe([(137, 9.95), (143, 9.95)], BLACK)
    lathe([(143, 10.4), (147.5, 10.4)], COPPER)
    lathe([(147.5, 9.95), (170, 9.95)] + ogive(170, 205, 9.95, 1.2), BLACK)


def tungsten_round():
    cannon_case()
    lathe([(137, 9.95), (143, 9.95)], BLACK)
    lathe([(143, 10.4), (147.5, 10.4)], COPPER)
    # Cuerpo con cintura, más liviano que la perforante común.
    lathe([(147.5, 9.95), (154, 9.95), (157, 8.2), (165, 8.2), (168, 9.95), (173, 9.95)], BLACK)
    nose = ogive(173, 203, 9.95, 0.6)
    lathe(nose[:9], BLACK)
    lathe(nose[8:], PALE)


def explosive_round():
    cannon_case()
    lathe([(137, 9.95), (143, 9.95)], YELLOW)
    lathe([(143, 10.4), (147.5, 10.4)], COPPER)
    lathe([(147.5, 9.95), (176, 9.95), (184, 8.6)], YELLOW)
    # Espoleta de impacto.
    lathe([(184, 8.6), (186, 8.9), (189, 8.9), (190, 8.0), (201, 4.6), (203, 4.2), (203, 3.0)], STEEL)


def belt():
    pitch = 14.6
    for i in range(14):
        z = (6.5 - i) * pitch
        x = 1.0 * math.sin(i * 0.7)
        lathe([(0, 5.2), (0.6, 5.97), (1.6, 5.97), (2.2, 5.0), (3.4, 5.0), (4.2, 5.95), (46, 5.48), (49.5, 4.55), (57, 4.5),
               (57, 4.1)], BRASS, x, z)
        nose = ogive(60, 80.5, 4.1, 0.5)
        lathe([(56.5, 4.1)] + nose[:9], NICKEL, x, z)
        # Una de cada dos, con trazadora: punta negra.
        lathe(nose[8:], BLACK if i % 2 == 0 else NICKEL, x, z)
        lathe([(13, 6.0), (13, 6.75), (39, 6.55), (39, 5.8)], LINK, x, z)
        if i < 13:
            for at in (17, 26, 35):
                bpy.ops.mesh.primitive_torus_add(major_radius=2.6, minor_radius=0.55, location=(x + at, -5.4, z - pitch / 2),
                                                 rotation=(0, math.pi / 2, 0))
                bpy.context.object.data.materials.append(material(LINK))


def gun_case():
    """Vaina de 75 × 350 mm R."""
    lathe([(0, 41), (1, 43.4), (4.2, 43.4), (5, 40.4), (8, 40.4), (290, 38.6), (318, 37.9), (350, 37.8), (350, 36.4)], BRASS)


def gun_round(nose, paint):
    gun_case()
    lathe([(349, 37.0), (352, 37.0)], paint)
    lathe([(352, 38.6), (366, 38.6)], COPPER)
    lathe([(366, 37.2), (430, 37.2)], paint)
    nose()


def capped_round():
    def nose():
        # Capuchón apenas más ancho y, encima, la ojiva de chapa que corta el aire.
        lathe([(430, 37.2), (452, 37.2), (453, 37.4), (470, 36.2)], BLACK)
        lathe([(470, 36.2)] + ogive(472, 585, 35.4, 2.5), BLACK)

    gun_round(nose, BLACK)


def shot_round():
    gun_round(lambda: lathe([(430, 37.2)] + ogive(440, 540, 37.2, 1.5), BLACK), BLACK)


def shell_round():
    def nose():
        lathe([(430, 37.2), (500, 37.2)] + ogive(502, 622, 37.2, 21.0)[:-3], OLIVE)
        lathe([(596, 24.5), (600, 25.5), (606, 25.0), (640, 14.5), (652, 11.0), (654, 9.0)], STEEL)

    gun_round(nose, OLIVE)


def eighty_eight(nose, paint):
    """Vaina de 88 × 571 mm R, con cuello, y la parte del proyectil que es igual en las tres."""
    lathe([(0, 53), (1, 55.9), (5, 55.9), (6, 51.6), (10, 51.6), (462, 47.0), (505, 45.6), (571, 45.2), (571, 44.0)], BRASS)
    lathe([(570, 43.6), (574, 43.6)], paint)
    for at in (574, 594):
        lathe([(at, 45.3), (at + 14, 45.3)], COPPER)
    lathe([(588, 43.7), (594, 43.7)], paint)
    lathe([(608, 43.7), (690, 43.7)], paint)
    nose()


def capped_88():
    def nose():
        lathe([(690, 43.7), (716, 43.7), (717, 44.0), (738, 42.2)], BLACK)
        lathe([(738, 42.2)] + ogive(740, 890, 41.2, 2.5), BLACK)

    eighty_eight(nose, BLACK)


def tungsten_88():
    def nose():
        point = ogive(700, 868, 43.7, 1.5)
        lathe([(690, 43.7)] + point[:10], BLACK)
        lathe(point[9:], PALE)

    eighty_eight(nose, BLACK)


def shell_88():
    def nose():
        lathe([(690, 43.7), (772, 43.7)] + ogive(774, 925, 43.7, 20.0)[:-3], YELLOW)
        lathe([(896, 28.0), (900, 28.6), (906, 28.0), (940, 15.0), (948, 12.0), (950, 9.0)], STEEL)

    eighty_eight(nose, YELLOW)


def cloth_belt():
    """Cinta de tela de la Browning, con cartuchos de 7,62 × 63 mm."""
    pitch = 15.2
    for i in range(14):
        z = (6.5 - i) * pitch
        x = 1.0 * math.sin(i * 0.7)
        lathe([(0, 5.2), (0.6, 6.0), (1.3, 6.0), (2.0, 5.2), (3.4, 5.2), (4.2, 5.97), (49.5, 5.6), (54, 4.35), (63.3, 4.3),
               (63.3, 3.95)], BRASS, x, z)
        nose = ogive(66, 84.8, 3.92, 0.5)
        lathe([(62.8, 3.92)] + nose[:9], COPPER, x, z)
        # Punta negra: perforante.
        lathe(nose[8:], BLACK, x, z)
        lathe([(15, 6.1), (15, 6.9), (45, 6.8), (45, 5.9)], CLOTH, x, z)
        if i < 13:
            bpy.ops.mesh.primitive_cube_add(size=1, location=(x + 30, 0.5, z - pitch / 2), scale=(30, 2.4, pitch * 0.55))
            bpy.context.object.data.materials.append(material(CLOTH))


PROPELLANT = ((0.42, 0.33, 0.18), 0.0, 0.75)
SABOT = ((0.62, 0.62, 0.64), 1.0, 0.35)


def combustible_case():
    """Vaina de 120 × 570 mm: solo queda el culote de acero, el resto se quema con la pólvora."""
    lathe([(0, 78), (3, 81.5), (9, 81.5), (11, 77), (90, 77)], STEEL)
    lathe([(90, 76), (470, 74), (520, 66), (570, 60.5)], PROPELLANT)


def dart_round():
    combustible_case()
    # El casquillo, con su cintura, y la flecha que sale por el medio.
    lathe([(566, 59.8), (600, 59.8)], BLACK)
    lathe([(600, 59.8), (606, 44), (640, 24), (690, 20), (735, 30), (760, 56), (782, 59.8), (792, 59.8), (794, 46), (788, 22)], SABOT)
    lathe([(785, 11), (905, 11)] + ogive(905, 975, 11, 0.8), BLACK)


def spiked_round():
    combustible_case()
    lathe([(566, 59.8), (640, 59.8)], BLACK)
    lathe([(640, 59.8), (650, 40), (742, 40), (760, 34)], BLACK)
    lathe([(752, 40.2), (764, 40.2)], YELLOW)
    lathe([(764, 38), (812, 17), (905, 15), (912, 19), (930, 19), (936, 12), (945, 10)], BLACK)


def linked_belt():
    """Cinta de eslabones de la M240: cuatro comunes de punta de cobre y una trazadora de punta naranja."""
    orange = ((0.85, 0.22, 0.02), 0.0, 0.42)
    pitch = 14.4
    for i in range(15):
        z = (7 - i) * pitch
        x = 1.0 * math.sin(i * 0.7)
        lathe([(0, 5.2), (0.6, 6.0), (1.3, 6.0), (2.0, 5.2), (3.4, 5.2), (4.2, 5.97), (39.6, 5.75), (43.6, 4.38), (51.2, 4.36),
               (51.2, 3.95)], BRASS, x, z)
        nose = ogive(54, 71, 3.92, 0.5)
        lathe([(50.8, 3.92)] + nose[:9], COPPER, x, z)
        lathe(nose[8:], orange if i % 5 == 2 else COPPER, x, z)
        for from_, to in ((8, 17), (26, 36)):
            lathe([(from_, 6.05), (from_, 6.75), (to, 6.65), (to, 6.0)], LINK, x, z)


def light(location, size, power):
    data = bpy.data.lights.new("luz", "AREA")
    data.size, data.energy = size, power
    lamp = bpy.data.objects.new("luz", data)
    lamp.location = location
    bpy.context.collection.objects.link(lamp)
    target = bpy.data.objects.new("centro", None)
    bpy.context.collection.objects.link(target)
    track = lamp.constraints.new("TRACK_TO")
    track.target, track.track_axis, track.up_axis = target, "TRACK_NEGATIVE_Z", "UP_Y"


def render(name, build, center, width, tilt):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    build()
    pivot = bpy.data.objects.new("pivote", None)
    bpy.context.collection.objects.link(pivot)
    for item in list(bpy.context.collection.objects):
        if item is not pivot:
            item.location.x -= center
            item.parent = pivot
    pivot.rotation_euler = (0, math.radians(-tilt), 0)
    light((-60, -220, 260), 160, 1.9e6)
    light((160, -260, -60), 220, 0.5e6)
    light((0, 160, 200), 120, 1.0e6)

    scene = bpy.context.scene
    scene.world = bpy.data.worlds.new("mundo")
    scene.world.use_nodes = True
    scene.world.node_tree.nodes["Background"].inputs[0].default_value = (0.55, 0.60, 0.68, 1)
    scene.world.node_tree.nodes["Background"].inputs[1].default_value = 0.5
    camera = bpy.data.objects.new("camara", bpy.data.cameras.new("camara"))
    camera.data.type, camera.data.ortho_scale = "ORTHO", width
    camera.data.clip_end = 2000
    camera.location, camera.rotation_euler = (0, -500, 0), (math.pi / 2, 0, 0)
    bpy.context.collection.objects.link(camera)
    scene.camera = camera
    scene.render.engine = "CYCLES"
    scene.cycles.device, scene.cycles.samples = "CPU", 96
    scene.cycles.use_denoising = False
    scene.render.film_transparent = True
    scene.render.resolution_x, scene.render.resolution_y = SIZE
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "Standard"
    scene.render.filepath = os.path.join(OUT, name)
    bpy.ops.render.render(write_still=True)

    # Versión gris y apagada, para cuando se está recargando.
    image = bpy.data.images.load(scene.render.filepath)
    pixels = np.empty(len(image.pixels), dtype=np.float32)
    image.pixels.foreach_get(pixels)
    pixels = pixels.reshape(-1, 4)
    pixels[:, :3] = (pixels[:, :3] @ np.array([0.30, 0.59, 0.11], dtype=np.float32))[:, None] * 0.55
    image.pixels.foreach_set(pixels.ravel())
    image.filepath_raw = scene.render.filepath.replace(".png", "_off.png")
    image.save()


ASKED = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
draw = render


def render(name, *how):
    if not ASKED or name.removesuffix(".png") in ASKED:
        draw(name, *how)


render("pzgr_39.png", solid_round, 102.5, 222, 8)
render("pzgr_40.png", tungsten_round, 102.5, 222, 8)
render("sprgr_39.png", explosive_round, 102.5, 222, 8)
render("mg_34.png", belt, 40.2, 236, 90)


def scaled(build, factor):
    """Las de 75 mm son mucho más grandes: se achican para que la luz y la cámara sirvan igual."""
    def small():
        build()
        for item in bpy.context.collection.objects:
            item.scale = (factor,) * 3
    return small


# Las tres a la misma escala, así se ve cuál es más larga.
render("m61.png", scaled(capped_round, 0.33), 0.33 * 327, 222, 8)
render("m72.png", scaled(shot_round, 0.33), 0.33 * 327, 222, 8)
render("m48.png", scaled(shell_round, 0.33), 0.33 * 327, 222, 8)
render("m1919a4.png", cloth_belt, 42.4, 236, 90)
render("88_pzgr_39.png", scaled(capped_88, 0.222), 0.222 * 475, 222, 8)
render("88_pzgr_40.png", scaled(tungsten_88, 0.222), 0.222 * 475, 222, 8)
render("88_sprgr.png", scaled(shell_88, 0.222), 0.222 * 475, 222, 8)
render("m829a1.png", scaled(dart_round, 0.215), 0.215 * 487, 222, 8)
render("m830a1.png", scaled(spiked_round, 0.215), 0.215 * 487, 222, 8)
render("m240.png", linked_belt, 35.5, 236, 90)
