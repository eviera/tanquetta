"""Arma los sonidos del juego a partir de grabaciones CC0.

Uso: python tools/audio/build_audio.py DESCARGAS [PASOS]

DESCARGAS tiene:
  arms/Prepared SFX Library/   The Free Firearm Sound Library
  bangs/                       25 CC0 bang / firework SFX
  fs/NÚMERO.mp3                sonidos de Freesound, por número

Los autores y enlaces están en assets/CREDITS.md. Necesita numpy, scipy y soundfile. Al regenerar suena siempre igual, aunque cada
archivo cambie un número de serie interno: subir solo los que cambiaron de verdad.
"""

import sys
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy.signal import butter, resample_poly, sosfiltfilt

RATE = 44_100
SOURCE = Path(sys.argv[1])
OUT = Path(__file__).resolve().parents[2] / "assets/audio"
ARMS = "arms/Prepared SFX Library"
rng = np.random.default_rng(1943)


def load(name, start=0.0, seconds=None):
    """Un tramo de una grabación, en mono y a la frecuencia del juego."""
    x, rate = sf.read(SOURCE / name, always_2d=True)
    x = x.mean(1)[int(start * rate) :]
    if seconds:
        x = x[: int(seconds * rate)]
    common = np.gcd(rate, RATE)
    return resample_poly(x, RATE // common, rate // common)


def pitch(x, factor):
    """Más agudo y corto si `factor` > 1, como una cinta acelerada."""
    return np.interp(np.arange(0, len(x) - 1, factor), np.arange(len(x)), x)


def band(x, low=None, high=None):
    if low:
        x = sosfiltfilt(butter(2, low, "highpass", fs=RATE, output="sos"), x)
    if high:
        x = sosfiltfilt(butter(2, high, "lowpass", fs=RATE, output="sos"), x)
    return x


def seconds(x):
    return np.arange(len(x)) / RATE


def fade(x, tau, attack=0.0008):
    """Ataque corto y caída exponencial."""
    t = seconds(x)
    return x * np.exp(-t / tau) * np.minimum(1, t / attack)


def unit(x):
    return x / (np.abs(x).max() + 1e-9)


def mix(*layers):
    """Suma capas (señal, volumen, demora en segundos)."""
    layers = [(x, volume, int(delay * RATE)) for x, volume, delay in layers]
    out = np.zeros(max(len(x) + delay for x, _, delay in layers))
    for x, volume, delay in layers:
        out[delay : delay + len(x)] += unit(x) * volume
    return out


def noise(length):
    return rng.standard_normal(int(length * RATE))


def onset(x, share=0.2):
    """Recorta el silencio de adelante."""
    return x[max(0, np.flatnonzero(np.abs(x) > share * np.abs(x).max())[0] - 20) :]


def modes(frequencies, length, ring, seed):
    """Metal que vibra: varias notas que no armonizan; las agudas se apagan antes."""
    local = np.random.default_rng(seed)
    t = np.arange(int(length * RATE)) / RATE
    out = np.zeros(len(t))
    for i, f in enumerate(frequencies):
        f *= local.uniform(0.97, 1.03)
        tau = ring * (frequencies[0] / f) ** 0.6 * local.uniform(0.7, 1.3)
        out += np.sin(2 * np.pi * f * t + local.uniform(0, 6.28)) * np.exp(-t / tau) * local.uniform(0.5, 1) / (1 + i * 0.25)
    return out


def thump(start, end, length, tau):
    """Golpe grave que baja de tono."""
    t = np.arange(int(length * RATE)) / RATE
    f = end + (start - end) * np.exp(-t / (tau * 0.35))
    return np.sin(2 * np.pi * np.cumsum(f) / RATE) * np.exp(-t / tau)


def drive(x, amount):
    """Satura un poco: los picos se aplastan y suena más fuerte."""
    return np.tanh(unit(x) * amount) / np.tanh(amount)


def save(name, x, peak=0.95):
    x = unit(x) * peak
    tail = min(len(x) // 4, int(0.05 * RATE))
    x[-tail:] *= np.linspace(1, 0, tail)
    sf.write(OUT / f"{name}.ogg", x.astype("float32"), RATE, format="OGG", subtype="VORBIS")


def save_loop(name, x, level=0.16, cross=0.6):
    """Une el final con el principio sin que se note, y empareja el volumen."""
    n = int(cross * RATE)
    # Quita los vaivenes lentos de volumen, que al repetirse se vuelven un compás.
    power = band(x**2, high=1.2)
    x = x / np.sqrt(np.maximum(power, np.median(power) * 0.2))
    t = np.linspace(0, np.pi / 2, n)
    body = x[:-n].copy()
    body[:n] = body[:n] * np.sin(t) + x[-n:] * np.cos(t)
    body *= level / np.sqrt((body**2).mean())
    body = np.tanh(body / 0.9) * 0.9
    sf.write(OUT / f"{name}.ogg", body.astype("float32"), RATE, format="OGG", subtype="VORBIS")


def cannon():
    """2 cm KwK 30: el cuerpo es un cañón antitanque de 37 mm, más agudo y corto, con el chasquido de un fusil."""
    for i, start in enumerate([3.55, 16.33, 29.12]):
        body = pitch(onset(load("fs/438508.mp3", start, 2.4)), 1.55)
        crack = onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", [1.0, 4.98, 9.12][i], 0.8))
        burst = onset(load("fs/854186.mp3", 0.27, 0.27))
        for name, tone, bite, boom in [("pzgr39", 1.0, 0.75, 0.8), ("pzgr40", 1.17, 1.05, 0.65), ("sprgr39", 0.9, 0.55, 0.95)]:
            layers = mix(
                (fade(pitch(body, tone), 0.24), 0.8, 0),
                (fade(pitch(crack, 0.72 * tone), 0.06), bite, 0),
                (fade(pitch(burst, 0.85 * tone), 0.10), 0.5, 0),
                (thump(150 * tone, 52, 0.5, 0.10), boom, 0),
            )
            save(f"{name}_{i + 1}", drive(band(layers, 35), 1.9))


def machine_gun():
    """MG 34: un fusil de calibre casi igual (7,62 × 54), recortado para que se distingan 15 tiros por segundo."""
    for i, start in enumerate([1.0, 4.98, 9.12, 14.1]):
        near = onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", start, 0.9))
        away = onset(load(f"{ARMS}/Mosin Nagant/M_26P.wav", [1.1, 6.06, 10.7, 1.1][i], 0.9))
        layers = mix(
            (fade(near, 0.05), 1.0, 0),
            (fade(band(away, 180), 0.12), 0.35, 0.002),
            (fade(modes([1900, 3100, 4700], 0.08, 0.012, i), 0.02), 0.12, 0.012),
        )
        save(f"mg34_{i + 1}", drive(band(layers, 90), 1.6))


def tank_gun():
    """75 mm M3: el mismo cañón de 37 mm, ahora más grave, con mucho más golpe abajo y un retumbo que dura."""
    rumble = load("fs/675613.mp3", 3.32, 4.4)
    for i, start in enumerate([3.55, 16.33, 29.12]):
        body = pitch(onset(load("fs/438508.mp3", start, 2.4)), 0.80)
        slam = onset(load("bangs/" + ["cannon_02", "cannon_04", "cannon_01"][i] + ".ogg"))
        burst = onset(load("fs/854186.mp3", 0.27, 0.27))
        for name, tone, bite, boom in [("gun75", 1.0, 0.55, 1.0), ("gun75he", 0.92, 0.40, 1.1)]:
            layers = mix(
                (fade(pitch(body, tone), 0.50), 0.95, 0),
                (fade(pitch(slam, 0.62 * tone), 0.30), 0.6, 0),
                (fade(pitch(burst, 0.60 * tone), 0.12), bite, 0),
                (thump(110 * tone, 34, 1.0, 0.24), boom, 0),
                (fade(pitch(onset(rumble), 0.8 * tone), 0.75), 0.32, 0.03),
            )
            save(f"{name}_{i + 1}", drive(band(layers, 28), 2.2))


def browning():
    """M1919A4: un fusil de calibre casi igual, más grave que la MG 34. Tira a la mitad de cadencia, así que cada tiro respira más."""
    for i, start in enumerate([1.0, 4.98, 9.12, 14.1]):
        near = pitch(onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", start, 0.9)), 0.84)
        away = onset(load(f"{ARMS}/Mosin Nagant/M_26P.wav", [1.1, 6.06, 10.7, 1.1][i], 0.9))
        layers = mix(
            (fade(near, 0.075), 1.0, 0),
            (fade(band(away, 140), 0.16), 0.40, 0.002),
            (thump(170, 80, 0.2, 0.035), 0.35, 0),
            (fade(modes([1300, 2100, 3300], 0.08, 0.012, 30 + i), 0.02), 0.10, 0.016),
        )
        save(f"m1919_{i + 1}", drive(band(layers, 75), 1.7))


def breech():
    """El cierre del 75: se abre solo con el retroceso y la vaina cae; después entra el proyectil y el bloque se cierra."""
    local = np.random.default_rng(75)
    hiss = lambda length, low, high: band(local.standard_normal(int(length * RATE)), low, high) * np.hanning(int(length * RATE))
    knock = lambda seed, f, ring: mix(
        (fade(modes([f, f * 1.6, f * 2.7, f * 4.2], 0.4, ring, seed), ring * 1.6), 0.7, 0),
        (fade(band(local.standard_normal(int(0.08 * RATE)), 200, 2600), 0.014), 0.9, 0),
    )
    drop = pitch(band(load("fs/210102.mp3", 2.32, 0.9), 350), 0.42)
    opening = mix((knock(1, 260, 0.05), 1.0, 0), (hiss(0.12, 600, 3000), 0.12, 0.05), (fade(drop, 0.5), 0.5, 0.42))
    save("breech_open_1", opening)
    close = mix((hiss(0.34, 500, 2600), 0.20, 0), (knock(2, 210, 0.04), 0.6, 0.30), (knock(3, 300, 0.05), 1.0, 0.48))
    save("breech_close_1", close)


def handling():
    casings = load("fs/210102.mp3")
    for i, start in enumerate([2.32, 4.10, 5.45, 9.95]):
        drop = band(casings[int(start * RATE) : int((start + 0.9) * RATE)], 700)
        # Una vaina de 2 cm es bastante más grande que la grabada.
        save(f"case_{i + 1}", fade(pitch(drop, 0.62), 0.5))
    tap = lambda seed, f: fade(modes([f, f * 1.62, f * 2.7, f * 4.1, f * 6.3], 0.35, 0.045, seed), 0.07) + 0.0
    scrape = lambda length: band(noise(length), 900, 4200) * np.hanning(int(length * RATE))
    knock = lambda seed: mix((tap(seed, 420), 0.8, 0), (fade(band(noise(0.06), 300, 3500), 0.012), 0.7, 0))
    save("magazine_out_1", mix((knock(1), 0.6, 0), (scrape(0.22), 0.16, 0.07), (knock(2), 0.35, 0.30)))
    save("magazine_in_1", mix((scrape(0.16), 0.13, 0), (knock(3), 0.8, 0.15), (knock(4), 0.5, 0.42), (knock(5), 1.0, 0.52)))


def impacts():
    plate = [310, 540, 870, 1330, 1980, 2890, 4100]
    for i in range(4):
        # Golpe seco: 150 gramos no hacen campanear a 30 toneladas. Es ruido grave que se apaga enseguida, con apenas metal.
        hit = pitch(onset(load("bangs/" + ["cannon_04", "bang_06", "cannon_01", "bang_02"][i] + ".ogg")), [0.62, 0.55, 0.6, 0.66][i])
        tone = [1, 0.9, 1.08, 1.17][i]
        layers = mix(
            (fade(band(noise(0.4), 190 * tone, 950 * tone), 0.040), 1.0, 0),
            (fade(band(hit, 150, 2200), 0.05), 0.7, 0),
            (fade(band(noise(0.1), 700, 3200), 0.011), 0.9, 0),
            (modes([f * 0.75 * tone for f in plate[:4]], 0.2, 0.022, 20 + i), 0.16, 0),
            (thump(170 * tone, 75, 0.3, 0.045), 0.38, 0),
        )
        save(f"clang_{i + 1}", drive(layers, 1.6))
        rap = mix(
            (fade(band(noise(0.1), 350, 1900), 0.011), 1.0, 0),
            (fade(band(noise(0.05), 1500, 4500), 0.003), 0.35, 0),
            (modes([f * 1.6 * tone for f in plate[:3]], 0.1, 0.012, 40 + i), 0.15, 0),
        )
        save(f"tick_{i + 1}", rap)
        sand = mix(
            (fade(band(noise(0.5), 120, 1400), 0.05), 0.9, 0),
            (thump(120, 55, 0.3, 0.05), 0.8, 0),
            # Los granos que vuelven a caer.
            (band(noise(0.7), 1800, 7000) * np.exp(-((np.arange(int(0.7 * RATE)) / RATE - 0.2) / 0.16) ** 2), 0.10, 0),
        )
        save(f"sand_{i + 1}", sand)
        chip = mix(
            (fade(band(noise(0.3), 900, 9000), 0.018), 1.0, 0),
            (thump(210, 90, 0.2, 0.03), 0.6, 0),
            *[(fade(band(noise(0.05), 2000), 0.004), rng.uniform(0.08, 0.3), rng.uniform(0.05, 0.4)) for _ in range(9)],
        )
        save(f"rock_{i + 1}", chip)
    for i in range(3):
        # Perforación: golpe seco, casi sin campaneo, y el retumbar adentro de la caja.
        box = fade(band(noise(0.8), 70, 260), 0.13)
        hit = onset(load("bangs/" + ["cannon_02", "bang_07", "bang_03"][i] + ".ogg"))
        layers = mix(
            (fade(pitch(hit, 0.8), 0.11), 1.0, 0),
            (box, 0.7, 0.006),
            (fade(band(noise(0.2), 500, 3000), 0.012), 0.6, 0),
            (modes([f * 0.7 for f in plate[:4]], 0.2, 0.025, 70 + i), 0.15, 0),
        )
        save(f"pierce_{i + 1}", drive(layers, 1.8))
        small = onset(load("bangs/" + ["bang_01", "bang_09", "bang_08"][i] + ".ogg"))
        save(f"burst_{i + 1}", drive(mix((fade(small, 0.16), 1.0, 0), (thump(170, 60, 0.4, 0.07), 0.7, 0)), 1.7))
        save(f"pop_{i + 1}", fade(pitch(small, 1.25), 0.07))
    far = onset(load("bangs/bang_09.ogg"))
    save("burst_far", band(mix((far, 1.0, 0), (thump(120, 50, 0.5, 0.12), 0.8, 0)), 40, 900))
    # Los silbidos vienen después del balazo: se saltea el golpe del principio.
    for i, start in enumerate([10.67, 12.64, 14.96, 30.34]):
        whine = band(load("fs/675954.mp3", start + 0.12, 1.5), 700)
        whine *= np.minimum(1, seconds(whine) / 0.03)
        save(f"ricochet_{i + 1}", fade(whine, 0.6, 0.02))


def track_break():
    for i in range(2):
        layers = [(modes([190, 330, 560, 930], 0.4, 0.04, 80 + i), 0.5, 0), (fade(band(noise(0.4), 120, 1800), 0.05), 1.0, 0)]
        t = 0.12
        for k in range(8):
            # Los eslabones caen uno atrás del otro.
            f = rng.uniform(480, 900)
            clack = unit(modes([f, f * 1.7, f * 2.9], 0.15, 0.018, 100 * i + k)) + unit(fade(band(noise(0.15), 400, 3000), 0.012))
            layers.append((clack, rng.uniform(0.2, 0.45), t))
            t += rng.uniform(0.04, 0.13)
        save(f"track_break_{i + 1}", drive(mix(*layers), 1.4))


def explosions():
    near = load("fs/587180.mp3")
    cannon = onset(load("bangs/cannon_02.ogg"))
    rumble = load("fs/675613.mp3", 3.32, 4.4)
    for i, tone in enumerate([1.0, 0.86]):
        layers = mix(
            (fade(pitch(near, 0.7 * tone), 0.55), 1.0, 0),
            (pitch(cannon, 0.5 * tone), 0.8, 0),
            (thump(95, 30, 1.6, 0.42), 1.0, 0),
            (fade(pitch(onset(rumble), 0.75 * tone), 1.3), 0.6, 0.05),
            # Chapas que caen después.
            *[
                (modes([f, f * 1.6, f * 2.8], 0.3, 0.035, int(f)), rng.uniform(0.04, 0.12), rng.uniform(1.1, 3.2))
                for f in rng.uniform(260, 700, 9)
            ],
        )
        save(f"explosion_{i + 1}", drive(band(layers, 25), 2.2))
    far = mix((fade(pitch(onset(rumble), 0.7), 1.8), 1.0, 0), (thump(75, 28, 2.0, 0.6), 0.9, 0), (pitch(near, 0.55), 0.5, 0))
    save("explosion_far", drive(band(far, 25, 420), 1.6))


def idle(run, slow, beats, seed):
    """Ralentí: la misma grabación más lenta, con las explosiones de cada cilindro marcadas y desparejas."""
    local = np.random.default_rng(seed)
    x = band(pitch(run, slow), 30, 1500)
    t = seconds(x)
    strength = local.uniform(0.55, 1.0, 9)
    count = np.floor(t * beats).astype(int)
    phase = (t * beats) % 1
    # Cada golpe sube y baja sin saltos: uno brusco se oye como un chasquido.
    pulse = (1 - np.exp(-phase * 14)) * np.exp(-phase * 4) * (1 - phase**6) * 1.6 * strength[count % len(strength)]
    puff = band(np.random.default_rng(seed + 1).standard_normal(len(x)), 50, 420) * pulse
    return band(unit(x) * (0.5 + 0.8 * pulse) + 0.8 * unit(puff), high=1800)


def engines():
    # Panzer: un T-26 real andando. La nota del motor está en 78 Hz: un seis cilindros da esa a unas 1560 vueltas.
    t26 = load("fs/329800.mp3", 2.6, 6.8)
    save_loop("panzer_run_1", band(t26, 35, 2600))
    save_loop("panzer_idle_1", idle(t26, 0.5, 30.0, 5))
    save_loop("panzer_tracks_1", band(load("fs/121531.mp3", 3.6, 5.6), 420))
    # Sherman: un M4 real que pasa. La nota está en 131 Hz: en un radial de nueve cilindros, unas 1750 vueltas.
    m4 = load("fs/438120.mp3", 36.0, 9.0)
    save_loop("sherman_run_1", band(m4, 35, 1500))
    save_loop("sherman_idle_1", idle(m4, 0.43, 45.0, 9))
    save_loop("sherman_tracks_1", band(load("fs/438120.mp3", 47.0, 9.0), 600))


def abrams():
    """La turbina: un M1A1 real que arranca y queda en ralentí. El motor acelerado es esa misma grabación, más aguda y con más aire."""
    turbine = load("fs/542582.mp3", 17.3, 5.6)
    save_loop("abrams_idle_1", band(turbine, 60, 6000))
    whine = pitch(load("fs/542582.mp3", 14.6, 8.4), 1.32)
    air = band(np.random.default_rng(1500).standard_normal(len(whine)), 180, 2400)
    growl = band(np.random.default_rng(1501).standard_normal(len(whine)), 35, 140)
    save_loop("abrams_run_1", band(unit(whine) + 0.45 * unit(air) + 0.5 * unit(growl), 35, 5200))
    # Orugas con tacos de goma: menos chirrido y más zumbido que las de acero.
    steel = load("fs/121531.mp3", 3.6, 5.6)
    hum = band(np.random.default_rng(1502).standard_normal(len(steel)), 60, 420)
    save_loop("abrams_tracks_1", 0.55 * unit(band(pitch(steel, 0.8), 200, 2200))[: int(5.2 * RATE)] + unit(hum)[: int(5.2 * RATE)])


def smoothbore():
    """120 mm M256: lo mismo que el 75, todavía más grave y largo, con el latigazo seco de un proyectil a 1.500 m/s."""
    rumble = load("fs/675613.mp3", 3.32, 4.4)
    for i, start in enumerate([3.55, 16.33, 29.12]):
        body = pitch(onset(load("fs/438508.mp3", start, 2.4)), 0.62)
        slam = onset(load("bangs/" + ["cannon_01", "cannon_02", "cannon_04"][i] + ".ogg"))
        crack = onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", [1.0, 4.98, 9.12][i], 0.8))
        for name, tone, bite in [("gun120", 1.0, 0.75), ("gun120heat", 0.93, 0.45)]:
            layers = mix(
                (fade(pitch(body, tone), 0.60), 0.95, 0),
                (fade(pitch(slam, 0.50 * tone), 0.38), 0.75, 0),
                (fade(pitch(crack, 0.55 * tone), 0.09), bite, 0),
                (thump(92 * tone, 27, 1.4, 0.34), 1.15, 0),
                (fade(pitch(onset(rumble), 0.68 * tone), 1.1), 0.45, 0.04),
            )
            save(f"{name}_{i + 1}", drive(band(layers, 24), 2.5))


def m240():
    """M240: como la Browning, algo más seca, porque tira más rápido."""
    for i, start in enumerate([1.0, 4.98, 9.12, 14.1]):
        near = pitch(onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", start, 0.9)), 0.92)
        away = onset(load(f"{ARMS}/Mosin Nagant/M_26P.wav", [1.1, 6.06, 10.7, 1.1][i], 0.9))
        layers = mix(
            (fade(near, 0.058), 1.0, 0),
            (fade(band(away, 160), 0.13), 0.36, 0.002),
            (thump(185, 85, 0.2, 0.03), 0.38, 0),
            (fade(modes([1500, 2500, 3800], 0.08, 0.010, 60 + i), 0.02), 0.10, 0.013),
        )
        save(f"m240_{i + 1}", drive(band(layers, 80), 1.7))


def eighty_eight():
    """88 mm KwK 36: entre el 75 y el 120, con un latigazo marcado, porque el proyectil sale a más del doble de la velocidad del sonido."""
    rumble = load("fs/675613.mp3", 3.32, 4.4)
    for i, start in enumerate([3.55, 16.33, 29.12]):
        body = pitch(onset(load("fs/438508.mp3", start, 2.4)), 0.72)
        slam = onset(load("bangs/" + ["cannon_02", "cannon_04", "cannon_01"][i] + ".ogg"))
        crack = onset(load(f"{ARMS}/Mosin Nagant/M_21P.wav", [1.0, 4.98, 9.12][i], 0.8))
        for name, tone, bite in [("gun88", 1.0, 0.72), ("gun88he", 0.93, 0.50)]:
            layers = mix(
                (fade(pitch(body, tone), 0.50), 1.0, 0),
                (fade(pitch(slam, 0.60 * tone), 0.30), 0.65, 0),
                (fade(pitch(crack, 0.62 * tone), 0.08), bite, 0),
                (thump(100 * tone, 31, 1.2, 0.28), 1.05, 0),
                (fade(pitch(onset(rumble), 0.76 * tone), 0.95), 0.38, 0.04),
            )
            save(f"{name}_{i + 1}", drive(band(layers, 26), 2.4))


def tiger():
    """No apareció una grabación libre de un Maybach de doce cilindros: es el M4 real más grave, con el T-26 por debajo.

    La nota queda en unos 111 Hz, que en un doce cilindros son 1.100 vueltas; suena a motor grande y lento.
    """
    m4, t26 = load("fs/438120.mp3", 36.0, 7.6), load("fs/329800.mp3", 2.6, 6.8)
    low, rough = pitch(m4, 0.85), pitch(t26, 0.76)
    size = min(len(low), len(rough))
    run = unit(low[:size]) + 0.55 * unit(band(rough[:size], 30, 900))
    save_loop("tiger_run_1", band(run, 30, 1400))
    save_loop("tiger_idle_1", idle(run, 0.52, 58.0, 21))
    # Las orugas más anchas y pesadas de los cuatro: las de acero del Panzer, más graves, y el golpe de cada eslabón.
    save_loop("tiger_tracks_1", band(pitch(load("fs/121531.mp3", 3.6, 5.6), 0.80), 260))


def fires():
    flames = load("fs/674901.mp3", 6.0, 14.0)
    save_loop("fire_1", band(flames, 40, 3000))
    roar = noise(6.0)
    hiss = band(roar, 700, 5000)
    save_loop("jet_1", unit(band(roar, 60, 600)) + 0.4 * unit(hiss) + 0.4 * unit(pitch(flames, 1.5)[: len(roar)]), 0.22)


OUT.mkdir(parents=True, exist_ok=True)
steps = (cannon, machine_gun, handling, impacts, track_break, explosions, engines, fires, tank_gun, browning, breech, abrams, smoothbore, m240, eighty_eight, tiger)
# Con nombres después de la carpeta, hace solo esos.
for step in [step for step in steps if not sys.argv[2:] or step.__name__ in sys.argv[2:]]:
    step()
    print(step.__name__)
