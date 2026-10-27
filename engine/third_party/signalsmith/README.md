# Signalsmith Stretch

Time-stretching for warped clips imported from DAWproject files
(`src/media/stretch.cpp`). By Geraint Luff / Signalsmith Audio:

- `signalsmith-stretch.h`: https://github.com/Signalsmith-Audio/signalsmith-stretch,
  tag 1.4.0 (2026-09-25). Licence: MIT, `LICENSE-stretch.txt`.
- `signalsmith-linear/`: https://github.com/Signalsmith-Audio/linear, tag 0.6.4
  (the version Stretch 1.4.0 pins). The four top-level headers and `platform/`.
  Licence: MIT, `LICENSE-linear.txt`.

Unmodified copies; update by replacing the files. We build with the plain C++
FFT (no Accelerate, IPP or PFFFT), so native and Wasm render the same audio.
