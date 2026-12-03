#!/usr/bin/env python3
"""A sidechain longer than the device test's input plays out in full before the tail starts.

Writes a 12 s mono WAV and runs `togeda-render device <program> --hears-side --side <wav>`; prints the report,
which ctest reads (its length: 12 s of sidechain, then the 4 s tail)."""
import math, os, struct, subprocess, sys, tempfile, wave

render, program = sys.argv[1], sys.argv[2]
with tempfile.TemporaryDirectory() as d:
    side = os.path.join(d, "long.wav")
    with wave.open(side, "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(48000)
        w.writeframes(b"".join(struct.pack("<h", int(8000 * math.sin(2 * math.pi * 220 * i / 48000))) for i in range(48000 * 12)))
    r = subprocess.run([render, "device", program, "--hears-side", "--side", side], capture_output=True, text=True, timeout=50)
    print(r.stdout, r.stderr)
    sys.exit(r.returncode)
