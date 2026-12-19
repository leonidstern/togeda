#!/usr/bin/env python3
"""`togeda-render music` hears drums only where there are drums (Leo 2026-12-12: a dark pad with no drums was read
as hats, a kick and a snare, and an agent built a drum part from it).

Writes two 29 s WAVs at 74 BPM: a dark pad with a sub bass (chords a bar each, soft attacks, a faint noise floor)
and the same pad with a kick on 1 and 3 and closed hats on every 8th. The pad must read as no drums ("drums":
false, empty groove rows); the drums must keep their kick and hats. Prints PASS for ctest. NOISE sets the pad's noise floor (default 1e-3)."""
import json, math, os, random, struct, subprocess, sys, tempfile, wave

render = sys.argv[1]
SR, BPM, BARS = 48000, 74, 9
NOISE = float(os.environ.get("NOISE", "1e-3"))
beat = 60 / BPM
n = int(SR * beat * 4 * BARS) + SR
rnd = random.Random(1)
chords = [[49, 56, 61, 65], [49, 56, 61, 65], [44, 51, 56, 60], [49, 56, 61, 65], [42, 49, 54, 58],
          [49, 56, 61, 65], [44, 51, 56, 60], [49, 56, 61, 65], [46, 53, 58, 61]]
hz = lambda p: 440 * 2 ** ((p - 69) / 12)

def pad():
    out = [rnd.gauss(0, NOISE) for _ in range(n)]
    for b, c in enumerate(chords):
        s, e = int(b * 4 * beat * SR), min(n, int((b + 1) * 4 * beat * SR) + SR // 2)
        parts = [(hz(p + 12) * h, 0.08 / (h * h)) for p in c for h in (1, 2, 3)]  # the chords over 150 Hz
        for i in range(s, e):
            t = (i - s) / SR
            # the chords' level pulses on the 16ths (a gated pad: a beat to read), the sub holds
            pulse = 0.6 + 0.4 * math.exp(-((i / SR) % (beat / 4)) * 30)
            env = min(1.0, t / 0.8, (e - i) / (SR * 0.4))
            out[i] += env * (pulse * sum(a * math.sin(2 * math.pi * f * t) for f, a in parts) + 0.4 * math.sin(2 * math.pi * hz(c[0] - 12) * t))
    # a soft plucked tune over it, every note dying away (felt-piano-like), and the sub moving under the chords
    tune = [(8, 60, 2), (10.25, 60, .75), (11, 72, .75), (11.75, 65, 1.25), (13, 56, .75), (15, 58, .5), (16.25, 58, .75),
            (19.25, 58, .5), (25.5, 60, .75), (26.5, 60, .5), (27.75, 65, 1.5), (29.25, 56, .75), (30.75, 65, .75), (31.75, 58, .75)]
    bass = [(0, 37, 7.75), (7.75, 32, 4), (11.75, 37, 3.25), (15.25, 37, 8.5), (23.75, 32, 4.25), (28, 37, 8)]
    for at, p, ln, amp, dec in [(a, p, l, 0.25, 3.0) for a, p, l in tune] + [(a, p, l, 0.3, 0.4) for a, p, l in bass]:
        s = int(at * beat * SR)
        for k in range(min(n - s, int((ln * beat + 0.6) * SR))):
            t = k / SR
            env = min(1.0, t / 0.004) * math.exp(-t * dec) * min(1.0, (ln * beat + 0.6 - t) / 0.3)
            out[s + k] += amp * env * (math.sin(2 * math.pi * hz(p) * t) + 0.3 * math.sin(4 * math.pi * hz(p) * t))
    return out

def drums(x):
    for b in range(BARS):
        for st in range(16):
            at = int((b * 4 * beat + st * beat / 4) * SR)
            if st in (0, 8):  # kick on 1 and 3
                ph = 0.0
                for k in range(int(0.3 * SR)):
                    if at + k >= n: break
                    t = k / SR
                    ph += 2 * math.pi * (50 + 80 * math.exp(-t * 30)) / SR
                    x[at + k] += 0.8 * math.exp(-t * 8) * math.sin(ph)
            if st % 2 == 0:  # closed hats on the 8ths
                last = 0.0
                for k in range(int(0.05 * SR)):
                    if at + k >= n: break
                    v = rnd.gauss(0, 1)
                    x[at + k] += 0.15 * math.exp(-k / SR * 80) * (v - last)
                    last = v
    return x

def write(path, x):
    peak = max(abs(v) for v in x) or 1
    with wave.open(path, "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(SR)
        w.writeframes(b"".join(struct.pack("<h", int(v / peak * 0.7 * 32767)) for v in x))

def heard(path):
    r = subprocess.run([render, "music", path], capture_output=True, text=True, timeout=120)
    j = json.loads(r.stdout)
    g = j["groove"]
    out = {d: sum(row[d].count(ch) for row in g) for d, ch in (("kick", "K"), ("snare", "S"), ("hats", "H"))}
    out["drums"] = j.get("drums")  # an older togeda-render has no "drums"
    return out

with tempfile.TemporaryDirectory() as d:
    p = pad()
    write(os.path.join(d, "pad.wav"), p)
    write(os.path.join(d, "drums.wav"), drums(list(p)))
    a, b = heard(os.path.join(d, "pad.wav")), heard(os.path.join(d, "drums.wav"))
    print("pad", a, "drums", b)
    # The pad's pulse and plucks never jump like a drum hit (15 dB at once over 1.5 kHz, 18 dB under 150 Hz):
    # "drums": false and no hit in any row. The drums keep their kick and hats.
    ok = a["drums"] is False and a["kick"] + a["snare"] + a["hats"] == 0 and b["drums"] is True and b["kick"] >= BARS and b["hats"] >= 4 * BARS
    print("PASS" if ok else "FAIL")
    sys.exit(0 if ok else 1)
