// Colors in OKLCH (Leo 2026-12-03, "do recs" on the OKLCH and P3 page): design/tokens.json writes every color as
// `oklch(L% C H)`; this turns one into the sRGB hex the web and the checks use, and into Display P3 numbers for the Mac
// app's windows, which are color-managed in Display P3 (kit/theme.rs). No dependencies: Björn Ottosson's OKLab
// matrices (as CSS Color 4 has them) and the sRGB and Display P3 primaries, both with the sRGB transfer curve.

const mul = (m, v) => m.map((r) => r[0] * v[0] + r[1] * v[1] + r[2] * v[2]);
// OKLab → LMS (cube) → linear sRGB and linear Display P3.
const LAB_LMS = [[1, 0.3963377774, 0.2158037573], [1, -0.1055613458, -0.0638541728], [1, -0.0894841775, -1.291485548]];
const LMS_SRGB = [[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.707614701]];
const SRGB_LMS = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
const LMS_LAB = [[0.2104542553, 0.793617785, -0.0040720468], [1.9779984951, -2.428592205, 0.4505937099], [0.0259040371, 0.7827717662, -0.808675766]];
// Linear sRGB → linear Display P3 (both D65).
const SRGB_P3 = [[0.8224621209, 0.1775378791, 0], [0.0331941989, 0.9668058011, 0], [0.0170826307, 0.0723974407, 0.9105199286]];
const encode = (c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);
const decode = (c) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));

/** `oklch(62.4% 0.206 255.5)` → [L 0..1, C, H degrees], or null when it isn't one. */
export function parse(s) {
  const m = typeof s === "string" && s.trim().match(/^oklch\(\s*([\d.]+)%\s+([\d.]+)\s+([\d.]+)\s*\)$/);
  return m ? [+m[1] / 100, +m[2], +m[3]] : null;
}
const isOk = (s) => parse(s) !== null;
const linSrgb = ([L, C, H]) => {
  const h = (H * Math.PI) / 180;
  const lms = mul(LAB_LMS, [L, C * Math.cos(h), C * Math.sin(h)]).map((v) => v ** 3);
  return mul(LMS_SRGB, lms);
};
// Half an 8-bit step of slack: a color on the gamut's edge, written to 0.0001, may land a hair past it.
const inGamut = (v) => v.every((c) => c >= -0.002 && c <= 1.002);
const clamp = (c) => Math.min(1, Math.max(0, c));

/** The sRGB hex of an oklch() string, or of a hex already; throws when the color is outside sRGB. */
export function hex(s) {
  if (/^#[0-9a-f]{6}$/i.test(s)) return s.toLowerCase();
  const p = parse(s);
  if (!p) throw new Error(`not a color: ${s}`);
  const rgb = linSrgb(p).map(encode);
  if (!inGamut(rgb)) throw new Error(`${s} is outside sRGB: write it as a token's "p3" (wide) value, with an sRGB "oklch" beside it`);
  return "#" + rgb.map((c) => Math.round(clamp(c) * 255).toString(16).padStart(2, "0")).join("");
}

/** Display P3 numbers (0..1, sRGB curve) of an oklch() string or a hex; throws when outside Display P3. */
export function p3(s) {
  const p = parse(s);
  const lin = p ? linSrgb(p) : [1, 3, 5].map((i) => decode(parseInt(s.slice(i, i + 2), 16) / 255));
  const out = mul(SRGB_P3, lin).map((c) => encode(Math.max(0, c)));
  if (!inGamut(out)) throw new Error(`${s} is outside Display P3`);
  return out.map(clamp);
}

/** A hex as the oklch() string that comes back to the same 8-bit color (L to 0.01 %, C to 0.0001, H to 0.1°). */
export function fromHex(h) {
  const lin = [1, 3, 5].map((i) => decode(parseInt(h.slice(i, i + 2), 16) / 255));
  const [L, a, b] = mul(LMS_LAB, mul(SRGB_LMS, lin).map(Math.cbrt));
  const C = Math.hypot(a, b), H = C < 1e-4 ? 0 : ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360;
  const s = `oklch(${(L * 100).toFixed(2)}% ${C < 1e-4 ? 0 : C.toFixed(4)} ${H.toFixed(1)})`;
  if (hex(s) !== h.toLowerCase()) throw new Error(`${h} doesn't come back from ${s}`);
  return s;
}

/** Whether an oklch() string is inside sRGB. */
export const inSrgb = (s) => inGamut(linSrgb(parse(s)).map(encode));

export { isOk };
