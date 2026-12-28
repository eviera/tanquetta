"""Sintetiza el viento del desierto que se oye en la presentación: `assets/audio/wind_1.ogg`.

Uso: python tools/audio/build_wind.py

Es ruido filtrado, con ráfagas lentas que se repiten justo al final de la vuelta, así el empalme no se nota. Va aparte de
`build_audio.py` para no tener que regenerar los demás sonidos. Necesita numpy y soundfile.
"""

from pathlib import Path

import numpy as np
import soundfile as sf

RATE, LENGTH = 44_100, 24.0
OUT = Path(__file__).resolve().parents[2] / "assets/audio/wind_1.ogg"
rng = np.random.default_rng(1943)

count = int(RATE * LENGTH)
t = np.arange(count) / count
frequency = np.fft.rfftfreq(count, 1 / RATE)


def band(center, width):
    """Ruido alrededor de una frecuencia. Hecho por Fourier, empalma solo con su propio principio."""
    shape = np.exp(-((np.log2(np.maximum(frequency, 1) / center) / width) ** 2))
    x = np.fft.irfft(shape * np.exp(2j * np.pi * rng.random(len(frequency))), count)
    return x / x.std()


def gust(seed):
    """Vaivén lento entre 0 y 1, con vueltas enteras."""
    local = np.random.default_rng(seed)
    x = sum(np.sin(2 * np.pi * (k * t + local.random())) / k**0.6 for k in (1, 2, 3, 5))
    return (x - x.min()) / (x.max() - x.min())


# Un fondo grave parejo, el soplido que va y viene, y un poco de arena arrastrada en lo más fuerte de cada ráfaga.
soft, strong = gust(1), gust(2)
wind = 0.55 * band(110, 0.9) * (0.6 + 0.4 * soft)
wind += 0.60 * band(330, 0.55) * strong**1.5
wind += 0.16 * band(720, 0.45) * strong**2.5
wind += 0.035 * band(3200, 0.7) * strong**3
wind *= 0.13 / np.sqrt((wind**2).mean())
sf.write(OUT, np.tanh(wind).astype("float32"), RATE, format="OGG", subtype="VORBIS")
print(f"{OUT.name}: pico {np.abs(wind).max():.2f}, empalme {abs(wind[0] - wind[-1]):.4f}")
