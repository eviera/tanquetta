"""Graba al comandante: las voces que cantan los tanques enemigos, por partes que el juego arma en el momento.

    python tools/audio/build_commander.py TRABAJO [VOZ...]

Las voces no son de nadie: las inventa Qwen3-TTS (licencia Apache 2.0) a partir de una descripción. Corre en una Mac con Apple Silicon
y necesita `pip install mlx-audio faster-whisper scipy soundfile`. La primera vez baja unos 8 GB de modelos.

1. VoiceDesign inventa cada personaje y graba una muestra larga, que queda en TRABAJO.
2. Base imita esa muestra para decir las demás frases, siempre con la misma voz.
3. A cada frase se le pone el sonido del intercomunicador y se corta en sus partes: qué tanque, a qué hora y a qué distancia.
4. Un reconocedor de voz controla que cada parte diga lo que tiene que decir. Si no, se graba de nuevo con otra semilla.

Genera `assets/audio/commander_VOZ.ogg` y `.ron`: qué dice cada parte y en qué segundos está. Una parte puede tener varias tomas.
"""

import difflib
import re
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy import signal
from scipy.io import wavfile

OUT = Path(__file__).resolve().parents[2] / "assets" / "audio"
RATE = 24_000
TRIES = 8

GERMAN_SAMPLE = (
    "SHERMAN! Elf Uhr! Neunhundert Meter! ... Drei Panzer! Zwei Uhr! Sechshundert Meter! ... Wir werden beschossen! VIER UHR!"
)
ENGLISH_SAMPLE = (
    "TIGER! Eleven o'clock! Nine hundred yards! ... Three tanks! Two o'clock! Six hundred yards! ... "
    "We're taking fire! FOUR O'CLOCK!"
)
# Las cuatro que eligió Emi, con la semilla que dio cada una.
VOICES = {
    "german_1": (
        "German", GERMAN_SAMPLE, 1,
        "A stern Prussian officer, male, fifty years old, barking commands like a drill sergeant. Powerful chest voice, furious, "
        "shouting very loudly, hard consonants, short sharp bursts.",
    ),
    "german_2": (
        "German", GERMAN_SAMPLE, 2,
        "A battle-hardened German tank commander in his forties, deep raspy gravelly voice, shouting orders at the top of his lungs "
        "over a roaring engine in the middle of combat. Extremely loud, urgent, adrenaline-fueled yelling, clipped military delivery.",
    ),
    "english_1": (
        "English", ENGLISH_SAMPLE, 2,
        "A battle-hardened American tank sergeant from Texas in his forties, 1940s, deep raspy gravelly voice, shouting at the top of "
        "his lungs over a roaring engine in the middle of combat. Extremely loud, urgent, adrenaline-fueled yelling.",
    ),
    "english_2": (
        "English", ENGLISH_SAMPLE, 2,
        "A tough American drill sergeant, male, barking orders in battle. Powerful chest voice, furious, shouting very loudly, short "
        "sharp bursts.",
    ),
}

# Distancias que se dicen a ojo, y las del láser del Abrams.
ROUGH = [50, 100, 150, 200, 250, 300, *range(400, 1001, 100), 1200, 1400, 1600, 1800, 2000, 2500]
LASER = [*range(50, 1001, 50), *range(1100, 2501, 100)]

GERMAN = "null ein zwei drei vier fünf sechs sieben acht neun zehn elf zwölf".split()
ENGLISH = "zero one two three four five six seven eight nine ten eleven twelve".split()
TEENS = dict(zip(range(13, 20), "thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split()))


def german_number(n):
    thousands, hundreds, rest = n // 1000, n % 1000 // 100, n % 100
    text = ("tausend" if thousands == 1 else GERMAN[thousands] + "tausend") if thousands else ""
    if hundreds:
        text += ("" if hundreds == 1 and not text else GERMAN[hundreds]) + "hundert"
    return text + ("fünfzig" if rest else "")


def english_number(n):
    if n % 1000 == 0:
        return f"{ENGLISH[n // 1000]} thousand"
    hundreds = n // 100
    if hundreds > 20:
        words = f"twenty-{ENGLISH[hundreds - 20]}"
    else:
        words = TEENS.get(hundreds) or ENGLISH[hundreds]
    parts = [f"{words} hundred"] if hundreds else []
    return " ".join(parts + (["fifty"] if n % 100 else []))


def shout(text):
    return text[0].upper() + text[1:] + "!"


def vocabulary(language):
    """Lo que hay que saber decir: qué tanque, a qué hora y a qué distancia, y cómo está el propio."""
    if language == "German":
        names = {"PanzerII": "Panzer Zwei", "Tiger": "Tiger", "Sherman": "Sherman", "Abrams": "Abrams"}
        counts = {2: "zwei", 3: "drei", 4: "mehrere"}
        who = {f"{key}_1": name for key, name in names.items()}
        who |= {f"{key}_{n}": f"{count} {name}" for n, count in counts.items() for key, name in names.items()}
        who |= {f"tanks_{n}": f"{count} Panzer" for n, count in counts.items()}
        hours = {f"hour_{h}": f"{GERMAN[h]} Uhr" for h in range(1, 13)}
        far = {f"meters_{n}": f"{german_number(n)} Meter" for n in ROUGH}
        reports = {
            "lost_track": "Kette gerissen",
            "lost_engine": "Motor ausgefallen",
            "lost_transmission": "Getriebe ausgefallen",
            "lost_gun": "Kanone ausgefallen",
            "lost_turret": "Turm klemmt",
            "lost_sight": "Zielfernrohr kaputt",
            "hurt_driver": "Fahrer verwundet",
            "hurt_gunner": "Richtschütze verwundet",
            "hurt_loader": "Ladeschütze verwundet",
            "burning": "wir brennen",
            "fixed": "wieder einsatzbereit",
        }
        return who, hours, far, {"fire": "wir werden beschossen"}, {"nothing": "nichts zu sehen"}, reports
    names = {"PanzerII": "Panzer Two", "Tiger": "Tiger", "Sherman": "Sherman", "Abrams": "Abrams"}
    counts = {2: "two", 3: "three", 4: "several"}
    who = {f"{key}_1": name for key, name in names.items()}
    who |= {f"{key}_{n}": f"{count} {name}{'' if key == 'Abrams' else 's'}" for n, count in counts.items() for key, name in names.items()}
    who |= {f"tanks_{n}": f"{count} tanks" for n, count in counts.items()}
    hours = {f"hour_{h}": f"{ENGLISH[h]} o'clock" for h in range(1, 13)}
    # El Sherman habla en yardas, como su mira. El Abrams, en metros.
    far = {f"yards_{n}": f"{english_number(n)} yards" for n in ROUGH} | {f"meters_{n}": f"{english_number(n)} meters" for n in LASER}
    reports = {
        "lost_track": "we lost a track",
        "lost_engine": "engine's dead",
        "lost_transmission": "transmission's gone",
        "lost_gun": "main gun's out",
        "lost_turret": "turret's jammed",
        "lost_sight": "gunsight's smashed",
        "hurt_driver": "driver's hit",
        "hurt_gunner": "gunner's hit",
        "hurt_loader": "loader's hit",
        "burning": "we're on fire",
        "fixed": "back in action",
    }
    return who, hours, far, {"fire": "we're taking fire"}, {"nothing": "nothing in sight"}, reports


def script(language):
    """Las frases que se graban enteras, para que cada parte salga con la entonación que le toca."""
    who, hours, far, fire, nothing, reports = (list(group.items()) for group in vocabulary(language))
    lines = []
    for i in range(max(len(who), len(far))):
        lines.append([who[i % len(who)], hours[i * 5 % 12], far[i % len(far)]])
    lines += [[fire[0], hours[3]], [fire[0], hours[8]], [nothing[0]], [nothing[0]]]
    # Lo nuevo va al final: las tomas que ya salieron bien se guardan por número de frase.
    return lines + [[report] for report in reports]


def band(x, low, high):
    return signal.sosfilt(signal.butter(2, [low, high], "band", fs=RATE, output="sos"), x)


def intercom(x, rng):
    """Micrófono de garganta y auriculares. Empareja el volumen solo en parte: los gritos siguen siendo gritos."""
    x = x / np.abs(x).max()
    level = np.sqrt(signal.sosfiltfilt(signal.butter(2, 6, fs=RATE, output="sos"), x * x).clip(1e-7))
    x = band(x / (level + 0.05) ** 0.45, 260, 4600)
    return np.tanh(1.7 * x / np.abs(x).max()) + band(rng.normal(size=len(x)), 500, 4000) * 0.012


def loudness(x):
    """En decibeles respecto del pico, de a 10 ms."""
    size = RATE // 100
    frames = x[: len(x) // size * size].reshape(-1, size)
    return 20 * np.log10(np.sqrt((frames**2).mean(1)) / np.abs(x).max() + 1e-6)


def split(x, count):
    """Corta en `count` partes por los silencios más largos. Devuelve sus límites en segundos, sin los silencios."""
    loud = np.where(loudness(x) > -30)[0]
    pieces = [[loud[0], loud[0]]]
    for frame in loud[1:]:
        if frame - pieces[-1][1] > 4:
            pieces.append([frame, frame])
        pieces[-1][1] = frame
    while len(pieces) > count:
        # Une las dos que están más juntas.
        i = min(range(len(pieces) - 1), key=lambda i: pieces[i + 1][0] - pieces[i][1])
        pieces[i : i + 2] = [[pieces[i][0], pieces[i + 1][1]]]
    if len(pieces) < count:
        return None
    return [(max(a / 100 - 0.03, 0.0), min(b / 100 + 0.09, len(x) / RATE)) for a, b in pieces]


def figures(text, language):
    """Los números de un texto, escritos con cifras o con letras."""
    text = re.sub(r"\s*[,.]", "", text.lower()).replace(" and ", " ")
    known = {}
    for n in {*ROUGH, *LASER}:
        known[german_number(n) if language == "German" else english_number(n)] = n
    for n in range(1, 13):
        known[(GERMAN if language == "German" else ENGLISH)[n]] = n
    known |= {"ein": 1, "eins": 1} if language == "German" else {"a hundred": 100, "a thousand": 1000, "to": 2, "for": 4}
    text = text.replace("-", " ") if language == "English" else text
    for words in sorted(known, key=len, reverse=True):
        text = re.sub(rf"\b{re.escape(words.replace('-', ' '))}\b", str(known[words]), text)
    text = re.sub(r"\b(\d+) hundred (\d+)\b", lambda m: str(int(m[1]) * 100 + int(m[2])), text)
    text = re.sub(r"\b(\d+) hundred\b", lambda m: str(int(m[1]) * 100), text)
    return [int(n) for n in re.findall(r"\d+", text)]


def says(heard, key, text, language):
    """Si lo que se oyó es esa parte."""
    if key.startswith(("hour", "meters", "yards")):
        return int(key.split("_")[1]) in figures(heard, language)
    flat = lambda t: re.sub(r"[^a-zäöüß ]", "", t.lower())
    name, count = text, None
    if key[-1] in "23" and key != "nothing":
        count, name = int(key[-1]), text.split(" ", 1)[1]
    if count and count not in figures(heard, language):
        return False
    if count:
        heard = heard.split(" ", 1)[-1]
    # A los nombres propios el reconocedor los escribe de cualquier manera.
    digits = re.sub(r"\b(2|ii)\b", "zwei" if language == "German" else "two", heard.lower())
    return difflib.SequenceMatcher(None, flat(digits).replace(" ", ""), flat(name).replace(" ", "")).ratio() > 0.5


def main():
    import mlx.core as mx
    from faster_whisper import WhisperModel
    from mlx_audio.tts.utils import load_model

    work, wanted = Path(sys.argv[1]), sys.argv[2:] or list(VOICES)
    work.mkdir(parents=True, exist_ok=True)

    def sound(results):
        return np.concatenate([np.array(result.audio, dtype="f4").ravel() for result in results])

    missing = [name for name in wanted if not (work / f"{name}.wav").exists()]
    if missing:
        design = load_model("mlx-community/Qwen3-TTS-12Hz-1.7B-VoiceDesign-bf16")
        for name in missing:
            language, sample, seed, portrait = VOICES[name]
            mx.random.seed(seed)
            x = sound(design.generate_voice_design(text=sample, language=language, instruct=portrait, temperature=0.95, max_tokens=300))
            wavfile.write(work / f"{name}.wav", RATE, (x / np.abs(x).max() * 31000).astype("i2"))
        del design

    base = load_model("mlx-community/Qwen3-TTS-12Hz-1.7B-Base-bf16")
    ears = WhisperModel("small", compute_type="int8")
    for name in wanted:
        language, sample, *_ = VOICES[name]
        lines = script(language)
        texts, takes, tape, at, failed = {}, {}, [], 0.0, []
        # Lo que ya salió bien no se graba otra vez: para rehacer una frase, borrar su archivo.
        done = work / name
        done.mkdir(exist_ok=True)
        for i, line in enumerate(lines):
            kept = done / f"{i:02}.npz"
            pieces = None
            for attempt in range(0 if kept.exists() else TRIES):
                mx.random.seed(1000 * attempt + i)
                text = " ".join(shout(words) for _, words in line)
                results = base.generate(
                    text=text, ref_audio=str(work / f"{name}.wav"), ref_text=sample, lang_code=language, max_tokens=130
                )
                x = sound(results)
                cuts = split(x, len(line))
                if cuts is None or cuts[-1][1] - cuts[0][0] > 6.0:
                    continue
                clear = signal.resample_poly(x, 2, 3).astype("f4")
                heard, _ = ears.transcribe(clear, language="de" if language == "German" else "en", word_timestamps=True)
                words = [word for part in heard for word in part.words]
                # Cada palabra va a la parte con la que más se superpone.
                owner = lambda word: max(range(len(cuts)), key=lambda c: min(word.end, cuts[c][1]) - max(word.start, cuts[c][0]))
                pieces = [" ".join(w.word.strip() for w in words if owner(w) == c) for c in range(len(cuts))]
                if all(says(piece, *part, language) for piece, part in zip(pieces, line)):
                    np.savez(kept, sound=x, cuts=cuts)
                    print(name, i + 1, "de", len(lines), text, "" if attempt == 0 else f"(toma {attempt + 1})", flush=True)
                    break
            if not kept.exists():
                failed.append((text, pieces))
                continue
            x, cuts = (np.load(kept)[field] for field in ("sound", "cuts"))
            y = intercom(x, np.random.default_rng(i))
            for (key, words), (start, end) in zip(line, cuts):
                piece = y[int(start * RATE) : int(end * RATE)].copy()
                edge = np.linspace(0, 1, RATE // 125)
                piece[: len(edge)] *= edge
                piece[-len(edge) :] *= edge[::-1]
                # Todas las partes, igual de fuertes.
                piece *= 0.20 / np.sqrt((piece**2).mean())
                texts[key] = shout(words)
                takes.setdefault(key, []).append((round(at, 3), round(len(piece) / RATE, 3)))
                tape += [piece, np.zeros(RATE // 20)]
                at += len(piece) / RATE + 0.05
        for text, pieces in failed:
            print("NO SALIÓ", name, text, pieces, flush=True)
        needed = {key for group in vocabulary(language) for key in group}
        print(name, "faltan:", sorted(needed - texts.keys()) or "ninguna", f"{at:.0f} s", flush=True)
        # De a tramos: con más de un minuto de una vez, el codificador se cae.
        whole = np.clip(np.concatenate(tape), -0.98, 0.98).astype("f4")
        with sf.SoundFile(OUT / f"commander_{name}.ogg", "w", RATE, 1, format="OGG", subtype="VORBIS") as ogg:
            for start in range(0, len(whole), RATE):
                ogg.write(whole[start : start + RATE])
        rows = [f'    "{key}": ("{texts[key]}", [{", ".join(map(str, takes[key]))}]),' for key in sorted(texts)]
        head = "// Generado por tools/audio/build_commander.py: lo que dice cada parte y sus tomas (segundo en el que empieza y duración).\n"
        (OUT / f"commander_{name}.ron").write_text(head + "{\n" + "\n".join(rows) + "\n}\n")


if __name__ == "__main__":
    main()
