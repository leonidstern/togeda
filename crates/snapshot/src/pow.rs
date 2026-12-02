//! 2^((p-69)/12) for MIDI pitches 0..127 as V8's Math.pow gives them (the system libm differs by an ulp for some).
pub const POW2: [f64; 128] = [
    f64::from_bits(0x3f9306fe0a31b715),
    f64::from_bits(0x3f9428a2f98d728a),
    f64::from_bits(0x3f955b8108f0ec5f),
    f64::from_bits(0x3f96a09e667f3bcc),
    f64::from_bits(0x3f97f910d768cfae),
    f64::from_bits(0x3f9965fea53d6e3e),
    f64::from_bits(0x3f9ae89f995ad3ae),
    f64::from_bits(0x3f9c823e074ec128),
    f64::from_bits(0x3f9e3437e7101345),
    f64::from_bits(0x3fa0000000000000),
    f64::from_bits(0x3fa0f38f92d97962),
    f64::from_bits(0x3fa1f59ac3c7d6c1),
    f64::from_bits(0x3fa306fe0a31b715),
    f64::from_bits(0x3fa428a2f98d728a),
    f64::from_bits(0x3fa55b8108f0ec5f),
    f64::from_bits(0x3fa6a09e667f3bcc),
    f64::from_bits(0x3fa7f910d768cfae),
    f64::from_bits(0x3fa965fea53d6e3e),
    f64::from_bits(0x3faae89f995ad3ae),
    f64::from_bits(0x3fac823e074ec128),
    f64::from_bits(0x3fae3437e7101345),
    f64::from_bits(0x3fb0000000000000),
    f64::from_bits(0x3fb0f38f92d97963),
    f64::from_bits(0x3fb1f59ac3c7d6bf),
    f64::from_bits(0x3fb306fe0a31b715),
    f64::from_bits(0x3fb428a2f98d728c),
    f64::from_bits(0x3fb55b8108f0ec5d),
    f64::from_bits(0x3fb6a09e667f3bcc),
    f64::from_bits(0x3fb7f910d768cfb0),
    f64::from_bits(0x3fb965fea53d6e3c),
    f64::from_bits(0x3fbae89f995ad3ae),
    f64::from_bits(0x3fbc823e074ec12a),
    f64::from_bits(0x3fbe3437e7101343),
    f64::from_bits(0x3fc0000000000000),
    f64::from_bits(0x3fc0f38f92d97963),
    f64::from_bits(0x3fc1f59ac3c7d6bf),
    f64::from_bits(0x3fc306fe0a31b715),
    f64::from_bits(0x3fc428a2f98d728c),
    f64::from_bits(0x3fc55b8108f0ec5d),
    f64::from_bits(0x3fc6a09e667f3bcc),
    f64::from_bits(0x3fc7f910d768cfb0),
    f64::from_bits(0x3fc965fea53d6e3c),
    f64::from_bits(0x3fcae89f995ad3ae),
    f64::from_bits(0x3fcc823e074ec12a),
    f64::from_bits(0x3fce3437e7101343),
    f64::from_bits(0x3fd0000000000000),
    f64::from_bits(0x3fd0f38f92d97963),
    f64::from_bits(0x3fd1f59ac3c7d6c0),
    f64::from_bits(0x3fd306fe0a31b715),
    f64::from_bits(0x3fd428a2f98d728b),
    f64::from_bits(0x3fd55b8108f0ec5e),
    f64::from_bits(0x3fd6a09e667f3bcc),
    f64::from_bits(0x3fd7f910d768cfb0),
    f64::from_bits(0x3fd965fea53d6e3d),
    f64::from_bits(0x3fdae89f995ad3ae),
    f64::from_bits(0x3fdc823e074ec129),
    f64::from_bits(0x3fde3437e7101344),
    f64::from_bits(0x3fe0000000000000),
    f64::from_bits(0x3fe0f38f92d97963),
    f64::from_bits(0x3fe1f59ac3c7d6c0),
    f64::from_bits(0x3fe306fe0a31b715),
    f64::from_bits(0x3fe428a2f98d728b),
    f64::from_bits(0x3fe55b8108f0ec5e),
    f64::from_bits(0x3fe6a09e667f3bcc),
    f64::from_bits(0x3fe7f910d768cfb0),
    f64::from_bits(0x3fe965fea53d6e3d),
    f64::from_bits(0x3feae89f995ad3ae),
    f64::from_bits(0x3fec823e074ec129),
    f64::from_bits(0x3fee3437e7101344),
    f64::from_bits(0x3ff0000000000000),
    f64::from_bits(0x3ff0f38f92d97963),
    f64::from_bits(0x3ff1f59ac3c7d6c0),
    f64::from_bits(0x3ff306fe0a31b715),
    f64::from_bits(0x3ff428a2f98d728b),
    f64::from_bits(0x3ff55b8108f0ec5e),
    f64::from_bits(0x3ff6a09e667f3bcd),
    f64::from_bits(0x3ff7f910d768cfb0),
    f64::from_bits(0x3ff965fea53d6e3c),
    f64::from_bits(0x3ffae89f995ad3ae),
    f64::from_bits(0x3ffc823e074ec12a),
    f64::from_bits(0x3ffe3437e7101344),
    f64::from_bits(0x4000000000000000),
    f64::from_bits(0x4000f38f92d97963),
    f64::from_bits(0x4001f59ac3c7d6c0),
    f64::from_bits(0x400306fe0a31b715),
    f64::from_bits(0x400428a2f98d728b),
    f64::from_bits(0x40055b8108f0ec5e),
    f64::from_bits(0x4006a09e667f3bcc),
    f64::from_bits(0x4007f910d768cfb0),
    f64::from_bits(0x400965fea53d6e3d),
    f64::from_bits(0x400ae89f995ad3ae),
    f64::from_bits(0x400c823e074ec129),
    f64::from_bits(0x400e3437e7101344),
    f64::from_bits(0x4010000000000000),
    f64::from_bits(0x4010f38f92d97963),
    f64::from_bits(0x4011f59ac3c7d6bf),
    f64::from_bits(0x401306fe0a31b715),
    f64::from_bits(0x401428a2f98d728c),
    f64::from_bits(0x40155b8108f0ec5d),
    f64::from_bits(0x4016a09e667f3bcc),
    f64::from_bits(0x4017f910d768cfb0),
    f64::from_bits(0x401965fea53d6e3c),
    f64::from_bits(0x401ae89f995ad3ae),
    f64::from_bits(0x401c823e074ec12a),
    f64::from_bits(0x401e3437e7101343),
    f64::from_bits(0x4020000000000000),
    f64::from_bits(0x4020f38f92d97963),
    f64::from_bits(0x4021f59ac3c7d6bf),
    f64::from_bits(0x402306fe0a31b715),
    f64::from_bits(0x402428a2f98d728c),
    f64::from_bits(0x40255b8108f0ec5d),
    f64::from_bits(0x4026a09e667f3bcc),
    f64::from_bits(0x4027f910d768cfb0),
    f64::from_bits(0x402965fea53d6e3c),
    f64::from_bits(0x402ae89f995ad3ae),
    f64::from_bits(0x402c823e074ec12a),
    f64::from_bits(0x402e3437e7101343),
    f64::from_bits(0x4030000000000000),
    f64::from_bits(0x4030f38f92d97962),
    f64::from_bits(0x4031f59ac3c7d6c1),
    f64::from_bits(0x403306fe0a31b715),
    f64::from_bits(0x403428a2f98d728a),
    f64::from_bits(0x40355b8108f0ec5f),
    f64::from_bits(0x4036a09e667f3bcc),
    f64::from_bits(0x4037f910d768cfae),
    f64::from_bits(0x403965fea53d6e3e),
    f64::from_bits(0x403ae89f995ad3ae),
    f64::from_bits(0x403c823e074ec128),
];

/// Math.pow(2, (p - 69) / 12) exactly as JS: the table for whole pitches in range, the libm otherwise.
pub fn pitch_pow(p: f64) -> f64 {
    if p.fract() == 0.0 && (0.0..128.0).contains(&p) { POW2[p as usize] } else { 2f64.powf((p - 69.0) / 12.0) }
}

// js_pow: a port of fdlibm's e_pow.c as V8 12.4 (Node 22) ships it in src/base/ieee754.cc, so `10 ** (db / 20)` and the
// like give the bits Node gives. Neither the system libm nor the `libm` crate agree with it on every input.
//
// Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
// Developed at SunSoft, a Sun Microsystems, Inc. business. Permission to use, copy, modify, and distribute this
// software is freely granted, provided that this notice is preserved.
// The original source code covered by the above license was modified significantly by Google Inc.
// Copyright 2016 the V8 project authors. All rights reserved. (BSD-3-Clause)
fn hi(d: f64) -> i32 { (d.to_bits() >> 32) as i32 }
fn lo(d: f64) -> u32 { d.to_bits() as u32 }
fn set_lo(d: f64, l: u32) -> f64 { f64::from_bits((d.to_bits() & 0xFFFF_FFFF_0000_0000) | l as u64) }
fn set_hi(d: f64, h: i32) -> f64 { f64::from_bits((d.to_bits() & 0xFFFF_FFFF) | ((h as u32 as u64) << 32)) }
fn from_words(h: i32, l: u32) -> f64 { f64::from_bits(((h as u32 as u64) << 32) | l as u64) }
fn scalbn(x: f64, n: i32) -> f64 { x * 2f64.powi(n.clamp(-1100, 1100) / 2) * 2f64.powi(n.clamp(-1100, 1100) - n.clamp(-1100, 1100) / 2) }

/// JavaScript's `x ** y` / `Math.pow(x, y)` as Node 22 computes it.
pub fn js_pow(x: f64, y: f64) -> f64 {
    const BP: [f64; 2] = [1.0, 1.5];
    const DP_H: [f64; 2] = [0.0, 5.84962487220764160156e-01];
    const DP_L: [f64; 2] = [0.0, 1.35003920212974897128e-08];
    let (zero, one, two, two53, huge, tiny) = (0.0f64, 1.0f64, 2.0f64, 9007199254740992.0f64, 1.0e300f64, 1.0e-300f64);
    let (l1, l2, l3, l4, l5, l6) = (5.99999999999994648725e-01, 4.28571428578550184252e-01, 3.33333329818377432918e-01,
        2.72728123808534006489e-01, 2.30660745775561754067e-01, 2.06975017800338417784e-01);
    let (p1, p2, p3, p4, p5) = (1.66666666666666019037e-01, -2.77777777770155933842e-03, 6.61375632143793436117e-05,
        -1.65339022054652515390e-06, 4.13813679705723846039e-08);
    let (lg2, lg2_h, lg2_l) = (6.93147180559945286227e-01, 6.93147182464599609375e-01, -1.90465429995776804525e-09);
    let ovt = 8.0085662595372944372e-0017;
    let (cp, cp_h, cp_l) = (9.61796693925975554329e-01, 9.61796700954437255859e-01, -7.02846165095275826516e-09);
    let (ivln2, ivln2_h, ivln2_l) = (1.44269504088896338700e+00, 1.44269502162933349609e+00, 1.92596299112661746887e-08);

    let (hx, lx, hy, ly) = (hi(x), lo(x), hi(y), lo(y));
    let mut ix = hx & 0x7fffffff;
    let iy = hy & 0x7fffffff;
    if (iy as u32 | ly) == 0 { return one; }
    if ix > 0x7ff00000 || (ix == 0x7ff00000 && lx != 0) || iy > 0x7ff00000 || (iy == 0x7ff00000 && ly != 0) { return x + y; }
    let mut yisint = 0;
    if hx < 0 {
        if iy >= 0x43400000 { yisint = 2; }
        else if iy >= 0x3ff00000 {
            let k = (iy >> 20) - 0x3ff;
            if k > 20 {
                let j = ly >> (52 - k);
                if (j << (52 - k)) == ly { yisint = 2 - (j & 1) as i32; }
            } else if ly == 0 {
                let j = iy >> (20 - k);
                if (j << (20 - k)) == iy { yisint = 2 - (j & 1); }
            }
        }
    }
    if ly == 0 {
        if iy == 0x7ff00000 {
            if ((ix - 0x3ff00000) as u32 | lx) == 0 { return y - y; }
            else if ix >= 0x3ff00000 { return if hy >= 0 { y } else { zero }; }
            else { return if hy < 0 { -y } else { zero }; }
        }
        if iy == 0x3ff00000 { return if hy < 0 { one / x } else { x }; }
        if hy == 0x40000000 { return x * x; }
        if hy == 0x3fe00000 && hx >= 0 { return x.sqrt(); }
    }
    let mut ax = x.abs();
    if lx == 0 && (ix == 0x7ff00000 || ix == 0 || ix == 0x3ff00000) {
        let mut z = ax;
        if hy < 0 { z = one / z; }
        if hx < 0 {
            if (((ix - 0x3ff00000) | yisint) as u32) == 0 { z = f64::NAN; }
            else if yisint == 1 { z = -z; }
        }
        return z;
    }
    let mut n: i32 = (hx >> 31) + 1;
    if (n | yisint) == 0 { return f64::NAN; }
    let mut s = one;
    if (n | (yisint - 1)) == 0 { s = -one; }
    let (t1, t2);
    if iy > 0x41e00000 {
        if iy > 0x43f00000 {
            if ix <= 0x3fefffff { return if hy < 0 { huge * huge } else { tiny * tiny }; }
            if ix >= 0x3ff00000 { return if hy > 0 { huge * huge } else { tiny * tiny }; }
        }
        if ix < 0x3fefffff { return if hy < 0 { s * huge * huge } else { s * tiny * tiny }; }
        if ix > 0x3ff00000 { return if hy > 0 { s * huge * huge } else { s * tiny * tiny }; }
        let t = ax - one;
        let w = (t * t) * (0.5 - t * (0.3333333333333333333333 - t * 0.25));
        let u = ivln2_h * t;
        let v = t * ivln2_l - w * ivln2;
        let a = u + v;
        t1 = set_lo(a, 0);
        t2 = v - (t1 - u);
    } else {
        n = 0;
        if ix < 0x00100000 { ax *= two53; n -= 53; ix = hi(ax); }
        n += (ix >> 20) - 0x3ff;
        let j = ix & 0x000fffff;
        ix = j | 0x3ff00000;
        let k: usize;
        if j <= 0x3988E { k = 0; }
        else if j < 0xBB67A { k = 1; }
        else { k = 0; n += 1; ix -= 0x00100000; }
        ax = set_hi(ax, ix);
        let mut u = ax - BP[k];
        let mut v = one / (ax + BP[k]);
        let ss = u * v;
        let s_h = set_lo(ss, 0);
        let t_h = set_hi(zero, ((ix >> 1) | 0x20000000) + 0x00080000 + ((k as i32) << 18));
        let t_l = ax - (t_h - BP[k]);
        let s_l = v * ((u - s_h * t_h) - s_h * t_l);
        let mut s2 = ss * ss;
        let mut r = s2 * s2 * (l1 + s2 * (l2 + s2 * (l3 + s2 * (l4 + s2 * (l5 + s2 * l6)))));
        r += s_l * (s_h + ss);
        s2 = s_h * s_h;
        let t_h = set_lo(3.0 + s2 + r, 0);
        let t_l = r - ((t_h - 3.0) - s2);
        u = s_h * t_h;
        v = s_l * t_h + t_l * ss;
        let p_h = set_lo(u + v, 0);
        let p_l = v - (p_h - u);
        let z_h = cp_h * p_h;
        let z_l = cp_l * p_h + p_l * cp + DP_L[k];
        let t = n as f64;
        t1 = set_lo(((z_h + z_l) + DP_H[k]) + t, 0);
        t2 = z_l - (((t1 - t) - DP_H[k]) - z_h);
    }
    let y1 = set_lo(y, 0);
    let p_l = (y - y1) * t1 + y * t2;
    let mut p_h = y1 * t1;
    let mut z = p_l + p_h;
    let (j, i) = (hi(z), lo(z));
    if j >= 0x40900000 {
        if ((j - 0x40900000) as u32 | i) != 0 { return s * huge * huge; }
        if p_l + ovt > z - p_h { return s * huge * huge; }
    } else if (j & 0x7fffffff) >= 0x4090cc00 {
        if ((j.wrapping_sub(0xc090cc00u32 as i32)) as u32 | i) != 0 { return s * tiny * tiny; }
        if p_l <= z - p_h { return s * tiny * tiny; }
    }
    let i = j & 0x7fffffff;
    let mut k = (i >> 20) - 0x3ff;
    n = 0;
    if i > 0x3fe00000 {
        n = j + (0x00100000 >> (k + 1));
        k = ((n & 0x7fffffff) >> 20) - 0x3ff;
        let t = set_hi(zero, n & !(0x000fffff >> k));
        n = ((n & 0x000fffff) | 0x00100000) >> (20 - k);
        if j < 0 { n = -n; }
        p_h -= t;
    }
    let mut t = set_lo(p_l + p_h, 0);
    let u = t * lg2_h;
    let v = (p_l - (t - p_h)) * lg2 + t * lg2_l;
    z = u + v;
    let w = v - (z - u);
    t = z * z;
    let t1 = z - t * (p1 + t * (p2 + t * (p3 + t * (p4 + t * p5))));
    let r = (z * t1) / ((t1 - two) - (w + z * w));
    z = one - (r - z);
    let j = hi(z).wrapping_add(((n as u32) << 20) as i32);
    if (j >> 20) <= 0 { z = scalbn(z, n); } else { z = set_hi(z, hi(z).wrapping_add(((n as u32) << 20) as i32)); }
    s * z
}

#[cfg(test)]
mod tests {
    use super::js_pow;
    /// `10 ** (db / 20)` as Node 22 printed it (bits), for dB values where the system libm is an ulp off.
    #[test]
    fn matches_node_on_db_gains() {
        let want: [(f64, u64); 20] = [
        (-0.1, 0x3fefa23a197d2819),
        (-1.0, 0x3fec8520affa0a4b),
        (-3.0, 0x3fe6a77deae8ab8a),
        (-6.0, 0x3fe009b9cf334252),
        (-9.3, 0x3fd5efe84c55b74e),
        (-12.0, 0x3fd0137987dd704c),
        (-18.7, 0x3fbdbbab6d3e2d6c),
        (-24.0, 0x3fb0270ac3f8a9fa),
        (-37.5, 0x3f8b4f7e2b2c2a95),
        (-48.2, 0x3f6fdede37d052d8),
        (-59.9, 0x3f5092df2b18321c),
        (3.0, 0x3ff699c0f7e86e10),
        (6.0, 0x3fffec982d5bb8af),
        (-100.4, 0x3ee40713d0e2f454),
        (-150.3, 0x3e6066a6cfbe12af),
        (0.1, 0x3ff02f6df015a0f1),
        (-0.7, 0x3fed85b4837b51f4),
        (-2.2, 0x3fe8d70431711adc),
        (-33.3, 0x3f96256fd531c6b4),
        (-77.7, 0x3f2114b3bd2afe06),
        ];
        for (db, bits) in want { assert_eq!(js_pow(10.0, db / 20.0).to_bits(), bits, "{db} dB"); }
    }
    #[test]
    fn basics() {
        assert_eq!(js_pow(10.0, 0.0), 1.0);
        assert_eq!(js_pow(2.0, 10.0), 1024.0);
        assert_eq!(js_pow(10.0, -0.5), 10f64.powf(-0.5));
    }
}
