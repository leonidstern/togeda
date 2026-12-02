// Parity only (NODE_OPTIONS=--require): `new Date()` with no argument is TOGEDA_PARITY_NOW (epoch seconds), so a WAV's
// bext time stamp is the same in the Node and the Rust CLI; Date.now() stays real.
const T = Number(process.env.TOGEDA_PARITY_NOW);
if (T) {
  const D = Date;
  globalThis.Date = class extends D { constructor(...a) { if (a.length) super(...a); else super(T * 1000); } };
}
