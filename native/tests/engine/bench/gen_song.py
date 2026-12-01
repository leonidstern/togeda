#!/usr/bin/env python3
# gen_song.py <out.wav> <seconds>: a 48 kHz stereo 16-bit song-like WAV (kick on beats at 120 BPM, snare, hats, a bass
# line and a pad that change every 2 bars), the same file every time.
import sys, wave
import numpy as np
out, secs = sys.argv[1], float(sys.argv[2])
sr = 48000
n = int(secs * sr)
t = np.arange(n) / sr
rng = np.random.default_rng(7)
beat = 0.5
l = np.zeros(n); r = np.zeros(n)
def hit(at, sig):
    i = int(at * sr); m = min(len(sig), n - i)
    if m > 0: return i, m
    return None, 0
kt = np.arange(int(0.25 * sr)) / sr
kick = np.sin(2 * np.pi * (50 * kt + 60 * (1 - np.exp(-kt * 30)) / 30)) * np.exp(-kt * 14)
st = np.arange(int(0.18 * sr)) / sr
snare = (rng.standard_normal(len(st)) * 0.6 + np.sin(2 * np.pi * 190 * st) * 0.5) * np.exp(-st * 22)
ht = np.arange(int(0.05 * sr)) / sr
hat = rng.standard_normal(len(ht)) * np.exp(-ht * 90)
notes = [55.0, 65.41, 73.42, 49.0]
b = 0
while b * beat < secs:
    at = b * beat
    i, m = hit(at, kick)
    if m: l[i:i+m] += 0.8 * kick[:m]; r[i:i+m] += 0.8 * kick[:m]
    if b % 2 == 1:
        i, m = hit(at, snare)
        if m: l[i:i+m] += 0.5 * snare[:m]; r[i:i+m] += 0.45 * snare[:m]
    for k in range(2):
        i, m = hit(at + k * beat / 2, hat)
        if m: l[i:i+m] += 0.2 * hat[:m]; r[i:i+m] += 0.25 * hat[:m]
    b += 1
f = np.array(notes)[(np.floor(t / (beat * 8)).astype(int)) % 4]
ph = 2 * np.pi * np.cumsum(f) / sr
bass = 0.3 * np.sign(np.sin(ph)) * (0.5 + 0.5 * np.cos(2 * np.pi * t / beat))
pad = 0.1 * (np.sin(ph * 4) + np.sin(ph * 5.04) + np.sin(ph * 6))
l += bass + pad; r += bass + 0.9 * pad
x = np.stack([l, r], 1)
x = np.clip(x / np.abs(x).max() * 0.9, -1, 1)
w = wave.open(out, 'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(sr)
w.writeframes((x * 32767).astype('<i2').tobytes()); w.close()
