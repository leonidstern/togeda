// A cut list drawn by the Mac (CutRender.h). What goes where follows web/src/arrange/cutList.ts and the window's
// player (cutPlayer.ts): shots fill or fit the frame, scaled by their zoom from start to end, a crossfade is a
// linear opacity ramp of the later shot over the one before, the later shot on top; layers are drawn over the
// shots in order. A layer with effects, a mask or a matte is drawn alone first (its picture's alpha multiplied by
// the mask and matte), then blurred and graded with Core Image and composited with its opacity and blend mode;
// glow, temperature and vignette are drawn as the window draws them, so the two look alike.
#import <AVFoundation/AVFoundation.h>
#import <CoreImage/CoreImage.h>
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#import <VideoToolbox/VideoToolbox.h>

#include "CutRender.h"
#include "Gpu.h"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <atomic>
#include <functional>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <cstdio>
#include <fstream>
#include <mutex>
#include <set>
#include <sstream>

namespace bridge {

namespace {

using json = nlohmann::json;
enum { X, Y, SCALE, ROT, OPACITY, TRIM };

NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()]; }
CMTime T(double s) { return CMTimeMakeWithSeconds(s, 600000); }
double num(const json& j, const char* k, double d) { return j.contains(k) && j[k].is_number() ? j[k].get<double>() : d; }
std::string str(const json& j, const char* k, const std::string& d = "") { return j.contains(k) && j[k].is_string() ? j[k].get<std::string>() : d; }
double smooth(double x) { return x * x * (3 - 2 * x); }
double clamp01(double x) { return std::clamp(x, 0.0, 1.0); }
const CGBitmapInfo kBGRA = CGBitmapInfo(kCGImageAlphaPremultipliedFirst) | kCGBitmapByteOrder32Little;
// How long to wait before asking the encoder again whether it takes more (ShareVideo.mm kEncoderWait).
const NSTimeInterval kEncoderWait = 0.0005;

// A frame's length: exact for 23.976, 29.97 and 59.94.
CMTime frameLength(double fps) {
    const double ntsc = fps * 1.001;
    if (std::fabs(ntsc - std::round(ntsc)) < 0.01 && std::fabs(fps - std::round(fps)) > 0.01) return CMTimeMake(1001, int32_t(std::lround(ntsc) * 1000));
    return CMTimeMake(100, int32_t(std::lround(fps * 100)));
}

// #rgb, #rgba, #rrggbb, #rrggbbaa.
void rgba(const std::string& c, double out[4], double r, double g, double b, double a) {
    out[0] = r, out[1] = g, out[2] = b, out[3] = a;
    if (c.size() < 4 || c[0] != '#') return;
    std::string h = c.substr(1);
    if (h.size() <= 4) {
        std::string w;
        for (char x : h) w += std::string(2, x);
        h = w;
    }
    if (h.size() != 6 && h.size() != 8) return;
    for (int i = 0; i < int(h.size() / 2); ++i) out[i] = double(std::stoi(h.substr(size_t(i) * 2, 2), nullptr, 16)) / 255.0;
    if (h.size() == 6) out[3] = 1;
}
void fillColor(CGContextRef g, const std::string& c, double r, double gg, double b, double a) {
    double v[4];
    rgba(c, v, r, gg, b, a);
    CGContextSetRGBFillColor(g, v[0], v[1], v[2], v[3]);
}

// cutList.ts eased and bezier.
double bezier(const double* b, double x) {
    const auto at = [](double p, double q, double s) { return 3 * p * s * (1 - s) * (1 - s) + 3 * q * s * s * (1 - s) + s * s * s; };
    double lo = 0, hi = 1;
    for (int i = 0; i < 40; ++i) {
        const double m = (lo + hi) / 2;
        (at(b[0], b[2], m) < x ? lo : hi) = m;
    }
    return at(b[1], b[3], (lo + hi) / 2);
}
double eased(const CutKey& k, double s) {
    if (k.ease == "linear") return s;
    if (k.ease == "hold") return s >= 1 ? 1 : 0;
    if (k.ease == "in") return s * s * s;
    if (k.ease == "out") return 1 - std::pow(1 - s, 3);
    if (k.ease == "bezier") return bezier(k.bz, s);
    return smooth(s);
}
double envAt(const CutPlan& p, const std::string& name, double t) {
    const auto it = p.env.find(name);
    if (it == p.env.end() || it->second.v.empty()) return 0;
    const CutEnv& e = it->second;
    const double q = t * e.rate;
    const long i = long(std::floor(q));
    if (i < 0 || i >= long(e.v.size())) return 0;
    const double a = e.v[size_t(i)], b = e.v[std::min(e.v.size() - 1, size_t(i) + 1)];
    return a + (b - a) * (q - double(i));
}

struct Now { double v[6]; double opacity; double trim0; };
// cutList.ts layerAt.
Now layerAt(const CutPlan& p, const CutLayer& l, double t) {
    const bool text = l.kind == "text", box = l.kind == "box" || l.kind == "adjust";
    Now n{};
    n.v[X] = std::isnan(l.x) ? (box ? 0 : 0.5) : l.x;
    n.v[Y] = std::isnan(l.y) ? (box ? 0 : text ? 0.85 : 0.5) : l.y;
    n.v[SCALE] = l.scale, n.v[ROT] = l.rotation, n.v[OPACITY] = l.opacity, n.v[TRIM] = l.kind == "shape" ? l.trim1 : 1;
    const double u = t - l.from;
    for (int f = 0; f < 6; ++f) {
        std::vector<const CutKey*> ks;
        for (const CutKey& k : l.keys)
            if (!std::isnan(k.v[f])) ks.push_back(&k);
        if (ks.empty()) continue;
        if (u <= ks[0]->t) { n.v[f] = ks[0]->v[f]; continue; }
        bool set = false;
        for (size_t j = 1; j < ks.size() && !set; ++j)
            if (u <= ks[j]->t) {
                const double s = ks[j]->t > ks[j - 1]->t ? (u - ks[j - 1]->t) / (ks[j]->t - ks[j - 1]->t) : 1;
                n.v[f] = ks[j - 1]->v[f] + (ks[j]->v[f] - ks[j - 1]->v[f]) * eased(*ks[j], s);
                set = true;
            }
        if (!set) n.v[f] = ks.back()->v[f];
    }
    for (const CutFollow& f : l.follow) n.v[f.prop] += f.amount * envAt(p, f.by, t);
    n.opacity = clamp01(n.v[OPACITY]) * (l.fade > 0 ? smooth(clamp01(std::min(t - l.from, l.to - t) / l.fade)) : 1);
    n.v[SCALE] = std::max(0.0, n.v[SCALE]);
    n.trim0 = clamp01(l.trim0), n.v[TRIM] = clamp01(n.v[TRIM]);
    return n;
}

// cutList.ts textPieces and pieceLook.
struct Piece { std::u16string text; int line; size_t start; double inAmt = 1, outAmt = 0; };
std::vector<std::u16string> splitLines(NSString* s) {
    std::vector<std::u16string> out;
    for (NSString* line in [s componentsSeparatedByString:@"\n"]) {
        std::u16string u(line.length, u'\0');
        [line getCharacters:(unichar*)u.data() range:NSMakeRange(0, line.length)];
        out.push_back(u);
    }
    return out;
}
bool blank(const std::u16string& s) {
    for (char16_t c : s)
        if (c != u' ' && c != u'\t') return false;
    return true;
}
std::vector<Piece> pieces(const CutLayer& l, const std::vector<std::u16string>& lines, double u) {
    std::vector<Piece> out;
    for (size_t li = 0; li < lines.size(); ++li) {
        const std::u16string& s = lines[li];
        if (l.animBy.empty() || l.animBy == "line") { out.push_back({s, int(li), 0}); continue; }
        size_t i = 0;
        while (i < s.size()) {
            size_t j = i + 1;
            if (l.animBy == "word") {
                const bool sp = s[i] == u' ' || s[i] == u'\t';
                while (j < s.size() && ((s[j] == u' ' || s[j] == u'\t') == sp)) ++j;
            } else if (s[i] >= 0xD800 && s[i] < 0xDC00 && j < s.size()) ++j;  // a letter outside the BMP stays whole
            out.push_back({s.substr(i, j - i), int(li), i});
            i = j;
        }
    }
    if (l.animBy.empty()) return out;
    const double stagger = !std::isnan(l.stagger) ? l.stagger : l.animBy == "letter" ? 0.03 : l.animBy == "word" ? 0.1 : 0.25;
    const double dur = !std::isnan(l.animDur) ? l.animDur : l.animIn == "type" ? 0 : 0.4, od = !std::isnan(l.animDur) ? l.animDur : 0.4;
    const double len = l.to - l.from;
    int count = 0, k = 0;
    for (const Piece& p : out) count += !blank(p.text);
    for (Piece& p : out) {
        if (blank(p.text)) continue;
        if (!l.animIn.empty()) {
            const double t0 = k * stagger;
            p.inAmt = dur > 0 ? clamp01((u - t0) / dur) : u >= t0 ? 1 : 0;
        }
        if (!l.animOut.empty()) {
            const double t0 = len - od - (count - 1 - k) * stagger;
            p.outAmt = od > 0 ? clamp01((u - t0) / od) : u >= len ? 1 : 0;
        }
        ++k;
    }
    return out;
}
struct Look { double opacity = 1, dx = 0, dy = 0, scale = 1; };
Look pieceLook(const CutLayer& l, double inAmt, double outAmt) {
    Look k;
    const double i = smooth(inAmt), o = smooth(outAmt);
    if (!l.animIn.empty()) {
        k.opacity *= l.animIn == "type" ? (inAmt >= 1 ? 1 : 0) : i;
        if (l.animIn == "slide") k.dx -= (1 - i) * 0.6;
        if (l.animIn == "rise") k.dy += (1 - i) * 0.5;
        if (l.animIn == "scale") k.scale *= 0.6 + 0.4 * i;
    }
    if (!l.animOut.empty()) {
        k.opacity *= 1 - o;
        if (l.animOut == "slide") k.dx += o * 0.6;
        if (l.animOut == "rise") k.dy -= o * 0.5;
        if (l.animOut == "scale") k.scale *= 1 - 0.4 * o;
    }
    return k;
}

// cutList.ts trimLines: the part [a, b] of the outline's length.
std::vector<std::vector<double>> trimLines(const std::vector<CutLine>& lines, double W, double H, double a, double b) {
    std::vector<std::vector<double>> segs;
    std::vector<double> lens;
    double total = 0;
    for (const CutLine& q : lines) {
        std::vector<double> pts;
        for (size_t k = 0; k < q.pts.size(); ++k) pts.push_back(q.pts[k] * (k % 2 ? H : W));
        if (q.closed && pts.size() >= 2) pts.push_back(pts[0]), pts.push_back(pts[1]);
        double s = 0;
        for (size_t k = 2; k + 1 < pts.size(); k += 2) s += std::hypot(pts[k] - pts[k - 2], pts[k + 1] - pts[k - 1]);
        segs.push_back(pts), lens.push_back(s), total += s;
    }
    std::vector<std::vector<double>> out;
    if (total <= 0 || b <= a) return out;
    const double from = a * total, to = b * total;
    double at = 0;
    for (const auto& p : segs) {
        std::vector<double>* cur = nullptr;
        for (size_t k = 2; k + 1 < p.size(); k += 2) {
            const double x0 = p[k - 2], y0 = p[k - 1], x1 = p[k], y1 = p[k + 1], len = std::hypot(x1 - x0, y1 - y0);
            const double s0 = std::max(from, at), s1 = std::min(to, at + len);
            if (s1 > s0 && len > 0) {
                const double u0 = (s0 - at) / len, u1 = (s1 - at) / len;
                if (!cur) out.push_back({x0 + (x1 - x0) * u0, y0 + (y1 - y0) * u0}), cur = &out.back();
                cur->push_back(x0 + (x1 - x0) * u1), cur->push_back(y0 + (y1 - y0) * u1);
            } else cur = nullptr;
            at += len;
        }
    }
    return out;
}

// Inter when its files were given (registered once), else the system's font.
CTFontRef fontOf(const CutPlan& p, bool regular, double px) {
    static std::set<std::string> registered;
    for (const std::string& file : {p.font, p.fontRegular})
        if (!file.empty() && !registered.count(file)) {
            registered.insert(file);
            CTFontManagerRegisterFontsForURL((__bridge CFURLRef)[NSURL fileURLWithPath:ns(file)], kCTFontManagerScopeProcess, nullptr);
        }
    if (!p.font.empty()) {
        CTFontRef f = CTFontCreateWithName(regular && !p.fontRegular.empty() ? CFSTR("Inter-Regular") : CFSTR("Inter-Medium"), px, nullptr);
        CFStringRef name = CTFontCopyFamilyName(f);
        const bool inter = name && CFStringHasPrefix(name, CFSTR("Inter"));
        if (name) CFRelease(name);
        if (inter) return f;
        CFRelease(f);
    }
    return CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, px, nullptr);
}
CTLineRef lineOf(const std::u16string& s, CTFontRef font, CGColorRef color) {
    NSString* t = [NSString stringWithCharacters:(const unichar*)s.data() length:s.size()];
    NSAttributedString* a = [[NSAttributedString alloc] initWithString:t attributes:@{
        (id)kCTFontAttributeName : (__bridge id)font, (id)kCTForegroundColorAttributeName : (__bridge id)color}];
    return CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)a);
}
double widthOf(const std::u16string& s, CTFontRef font, CGColorRef color, double* ascent = nullptr, double* descent = nullptr) {
    CTLineRef line = lineOf(s, font, color);
    CGFloat as = 0, ds = 0;
    const double w = CTLineGetTypographicBounds(line, &as, &ds, nullptr);
    CFRelease(line);
    if (ascent) *ascent = as;
    if (descent) *descent = ds;
    return w;
}

// cutPlayer.ts drawText, around (0, 0) in a context whose y runs down.
void drawText(CGContextRef g, const CutPlan& p, const CutLayer& l, double H, double u) {
    const double px = l.size * H, lh = px * 1.2;
    CTFontRef font = fontOf(p, l.weight == "regular", px);
    double fg[4];
    rgba(l.color, fg, 1, 1, 1, 1);
    CGColorRef color = CGColorCreateSRGB(fg[0], fg[1], fg[2], fg[3]);
    const std::vector<std::u16string> lines = splitLines(ns(l.text));
    std::vector<double> widths;
    double maxW = 0, ascent = 0, descent = 0;
    for (const auto& s : lines) {
        double as = 0, ds = 0;
        widths.push_back(widthOf(s, font, color, &as, &ds));
        maxW = std::max(maxW, widths.back()), ascent = std::max(ascent, as), descent = std::max(descent, ds);
    }
    const double top = -(double(lines.size()) - 1) * lh / 2;
    const auto left = [&](size_t i) { return l.align == "left" ? 0.0 : l.align == "right" ? -widths[i] : -widths[i] / 2; };
    if (!l.boxColor.empty()) {
        const double pad = px / 3, bx = l.align == "left" ? 0 : l.align == "right" ? -maxW : -maxW / 2;
        fillColor(g, l.boxColor, 0, 0, 0, 0.6);
        CGContextFillRect(g, CGRectMake(bx - pad, top - px / 2 - pad, maxW + 2 * pad, (double(lines.size()) - 1) * lh + px + 2 * pad));
    }
    CGContextSetTextMatrix(g, CGAffineTransformMakeScale(1, -1));
    const double base = 1;
    for (const Piece& pc : pieces(l, lines, u)) {
        const Look k = pieceLook(l, pc.inAmt, pc.outAmt);
        if (k.opacity <= 0) continue;
        const double before = widthOf(lines[size_t(pc.line)].substr(0, pc.start), font, color), w = widthOf(pc.text, font, color);
        const double cx = left(size_t(pc.line)) + before + w / 2 + k.dx * px, cy = top + pc.line * lh + k.dy * px;
        CGContextSaveGState(g);
        CGContextSetAlpha(g, base * k.opacity);
        CGContextTranslateCTM(g, cx, cy);
        CGContextScaleCTM(g, k.scale, k.scale);
        CTLineRef line = lineOf(pc.text, font, color);
        // The middle of the line on its point: the baseline half the glyphs' height below it.
        CGContextSetTextPosition(g, -w / 2, (ascent - descent) / 2);
        CTLineDraw(line, g);
        CFRelease(line);
        CGContextRestoreGState(g);
    }
    CGColorRelease(color);
    CFRelease(font);
}

// Images by file, read once.
CGImageRef imageOf(const std::string& path) {
    static std::map<std::string, CGImageRef> kept;
    auto it = kept.find(path);
    if (it != kept.end()) return it->second;
    CGImageRef img = nullptr;
    CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:ns(path)], nullptr);
    if (src) img = CGImageSourceCreateImageAtIndex(src, 0, nullptr), CFRelease(src);
    kept[path] = img;
    return img;
}

// A layer's own drawing at its place, rotation and scale, in a context whose y runs down (cutPlayer.ts content).
void content(CGContextRef g, const CutPlan& p, const CutLayer& l, const Now& n, double t, double W, double H) {
    CGContextSaveGState(g);
    CGContextTranslateCTM(g, n.v[X] * W, n.v[Y] * H);
    CGContextRotateCTM(g, n.v[ROT] * M_PI / 180);
    CGContextScaleCTM(g, n.v[SCALE], n.v[SCALE]);
    if (l.kind == "box") {
        const double w = l.w * W, h = l.h * H, ax = std::isnan(l.ax) ? 0 : l.ax, ay = std::isnan(l.ay) ? 0 : l.ay;
        const double r = std::min({l.round * H, w / 2, h / 2});
        fillColor(g, l.color, 0, 0, 0, 1);
        CGPathRef path = CGPathCreateWithRoundedRect(CGRectMake(-ax * w, -ay * h, w, h), r, r, nullptr);
        CGContextAddPath(g, path);
        CGContextFillPath(g);
        CGPathRelease(path);
    } else if (l.kind == "text") drawText(g, p, l, H, t - l.from);
    else if (l.kind == "shape") {
        if (!l.fill.empty()) {
            fillColor(g, l.fill, 1, 1, 1, 1);
            for (const CutLine& q : l.lines) {
                if (q.pts.size() < 4) continue;
                CGContextMoveToPoint(g, q.pts[0] * W, q.pts[1] * H);
                for (size_t k = 2; k + 1 < q.pts.size(); k += 2) CGContextAddLineToPoint(g, q.pts[k] * W, q.pts[k + 1] * H);
                CGContextClosePath(g);
            }
            CGContextEOFillPath(g);
        }
        if (!l.stroke.empty()) {
            double c[4];
            rgba(l.stroke, c, 1, 1, 1, 1);
            CGContextSetRGBStrokeColor(g, c[0], c[1], c[2], c[3]);
            CGContextSetLineWidth(g, l.width * H);
            CGContextSetLineJoin(g, kCGLineJoinRound);
            CGContextSetLineCap(g, kCGLineCapRound);
            for (const auto& q : trimLines(l.lines, W, H, n.trim0, n.v[TRIM])) {
                CGContextMoveToPoint(g, q[0], q[1]);
                for (size_t k = 2; k + 1 < q.size(); k += 2) CGContextAddLineToPoint(g, q[k], q[k + 1]);
            }
            CGContextStrokePath(g);
        }
    } else if (l.kind == "image") {
        if (CGImageRef img = imageOf(l.path)) {
            const double w = l.w * W, h = w * double(CGImageGetHeight(img)) / std::max<size_t>(1, CGImageGetWidth(img));
            const double ax = std::isnan(l.ax) ? 0.5 : l.ax, ay = std::isnan(l.ay) ? 0.5 : l.ay;
            // Images draw from their bottom: turned back up in this y-down context.
            CGContextSaveGState(g);
            CGContextTranslateCTM(g, -ax * w, -ay * h + h);
            CGContextScaleCTM(g, 1, -1);
            CGContextDrawImage(g, CGRectMake(0, 0, w, h), img);
            CGContextRestoreGState(g);
        }
    }
    CGContextRestoreGState(g);
}

CGContextRef canvas(size_t w, size_t h, bool black) {
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef g = CGBitmapContextCreate(nullptr, w, h, 8, 0, cs, kBGRA);
    CGColorSpaceRelease(cs);
    if (black) CGContextSetRGBFillColor(g, 0, 0, 0, 1), CGContextFillRect(g, CGRectMake(0, 0, w, h));
    CGContextSetInterpolationQuality(g, kCGInterpolationHigh);
    return g;
}
// y down, as the window draws.
void flip(CGContextRef g, double H) {
    CGContextTranslateCTM(g, 0, H);
    CGContextScaleCTM(g, 1, -1);
}

// Multiplies `g`'s pixels by the mask's coverage (or with invert, by what it leaves out).
void maskTo(CGContextRef g, const CutLayer& l, double W, double H) {
    CGContextRef m = canvas(size_t(W), size_t(H), false);
    flip(m, H);
    CGContextSetRGBFillColor(m, 1, 1, 1, 1);
    const CGRect r = CGRectMake(l.mx * W, l.my * H, l.mw * W, l.mh * H);
    if (l.maskEllipse) CGContextFillEllipseInRect(m, r);
    else CGContextFillRect(m, r);
    uint8_t* d = static_cast<uint8_t*>(CGBitmapContextGetData(g));
    const uint8_t* a = static_cast<const uint8_t*>(CGBitmapContextGetData(m));
    const size_t rb = CGBitmapContextGetBytesPerRow(g), ra = CGBitmapContextGetBytesPerRow(m);
    for (size_t y = 0; y < size_t(H); ++y)
        for (size_t x = 0; x < size_t(W); ++x) {
            const unsigned k = l.maskInvert ? 255 - a[y * ra + x * 4 + 3] : a[y * ra + x * 4 + 3];
            uint8_t* q = d + y * rb + x * 4;
            for (int c = 0; c < 4; ++c) q[c] = uint8_t((q[c] * k + 127) / 255);
        }
    CGContextRelease(m);
}
// Multiplies `g`'s pixels by the matte's alpha (inverted: by what it doesn't cover).
void matteTo(CGContextRef g, CGContextRef matte, bool inverted, double W, double H) {
    uint8_t* d = static_cast<uint8_t*>(CGBitmapContextGetData(g));
    const uint8_t* a = static_cast<const uint8_t*>(CGBitmapContextGetData(matte));
    const size_t rb = CGBitmapContextGetBytesPerRow(g), ra = CGBitmapContextGetBytesPerRow(matte);
    for (size_t y = 0; y < size_t(H); ++y)
        for (size_t x = 0; x < size_t(W); ++x) {
            const unsigned k = inverted ? 255 - a[y * ra + x * 4 + 3] : a[y * ra + x * 4 + 3];
            uint8_t* q = d + y * rb + x * 4;
            for (int c = 0; c < 4; ++c) q[c] = uint8_t((q[c] * k + 127) / 255);
        }
}

// A .cube LUT as Core Image's color cube (kept by file).
CIFilter* lutOf(const std::string& path) {
    static std::map<std::string, CIFilter*> kept;
    auto it = kept.find(path);
    if (it != kept.end()) return it->second;
    std::ifstream in(path);
    std::string line;
    int size = 0;
    std::vector<float> rgb;
    while (std::getline(in, line)) {
        if (line.rfind("LUT_3D_SIZE", 0) == 0) size = std::atoi(line.c_str() + 11);
        float r, g, b;
        if (size && std::sscanf(line.c_str(), "%f %f %f", &r, &g, &b) == 3) rgb.push_back(r), rgb.push_back(g), rgb.push_back(b);
    }
    CIFilter* f = nil;
    if (size >= 2 && size <= 128 && rgb.size() == size_t(size) * size * size * 3) {
        std::vector<float> cube;
        cube.reserve(rgb.size() / 3 * 4);
        for (size_t i = 0; i < rgb.size(); i += 3) cube.insert(cube.end(), {rgb[i], rgb[i + 1], rgb[i + 2], 1.f});
        f = [CIFilter filterWithName:@"CIColorCubeWithColorSpace"];
        [f setValue:@(size) forKey:@"inputCubeDimension"];
        [f setValue:[NSData dataWithBytes:cube.data() length:cube.size() * sizeof(float)] forKey:@"inputCubeData"];
        [f setValue:CFBridgingRelease(CGColorSpaceCreateWithName(kCGColorSpaceSRGB)) forKey:@"inputColorSpace"];
    }
    kept[path] = f;
    return f;
}

CIContext* ci() {
    static CIContext* c = [CIContext contextWithOptions:@{kCIContextWorkingColorSpace : CFBridgingRelease(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))}];
    return c;
}
// The picture through the layer's blur, grade and LUT (Core Image), the same size; nil when none applies.
CGImageRef filtered(CGImageRef img, const std::vector<CutFx>& fx, double H) {
    CIImage* im = [CIImage imageWithCGImage:img];
    const CGRect extent = im.extent;
    bool any = false;
    for (const CutFx& f : fx) {
        if (f.kind == "blur" && f.radius > 0) {
            im = [[im imageByClampingToExtent] imageByApplyingGaussianBlurWithSigma:f.radius * H];
            im = [im imageByCroppingToRect:extent];
            any = true;
        } else if (f.kind == "grade") {
            if (f.exposure != 0) im = [im imageByApplyingFilter:@"CIExposureAdjust" withInputParameters:@{kCIInputEVKey : @(f.exposure)}];
            if (f.contrast != 1 || f.saturation != 1)
                im = [im imageByApplyingFilter:@"CIColorControls" withInputParameters:@{kCIInputContrastKey : @(f.contrast), kCIInputSaturationKey : @(f.saturation)}];
            any = any || f.exposure != 0 || f.contrast != 1 || f.saturation != 1;
        } else if (f.kind == "lut") {
            if (CIFilter* lut = lutOf(f.file)) {
                [lut setValue:im forKey:kCIInputImageKey];
                im = lut.outputImage ?: im;
                any = true;
            }
        }
    }
    return any ? [ci() createCGImage:im fromRect:extent] : nullptr;
}

// Temperature, vignette and glow over `g`'s picture (`src`: what glows), as cutPlayer.ts finish draws them.
void finish(CGContextRef g, const std::vector<CutFx>& fx, CGImageRef src, double W, double H, double alpha) {
    for (const CutFx& f : fx) {
        if (f.kind == "grade" && f.temperature != 0) {
            CGContextSaveGState(g);
            CGContextSetBlendMode(g, kCGBlendModeSoftLight);
            CGContextSetAlpha(g, std::fabs(f.temperature) * 0.5 * alpha);
            if (f.temperature > 0) CGContextSetRGBFillColor(g, 1, 0x8a / 255.0, 0, 1);
            else CGContextSetRGBFillColor(g, 0, 0x70 / 255.0, 1, 1);
            CGContextFillRect(g, CGRectMake(0, 0, W, H));
            CGContextRestoreGState(g);
        } else if (f.kind == "vignette") {
            const double r = std::hypot(W, H) / 2, a = std::min(1.0, std::isnan(f.amount) ? 0.6 : f.amount) * alpha;
            CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            const CGFloat comps[] = {0, 0, 0, 0, 0, 0, 0, CGFloat(a)}, locs[] = {0, 1};
            CGGradientRef gr = CGGradientCreateWithColorComponents(cs, comps, locs, 2);
            CGContextDrawRadialGradient(g, gr, CGPointMake(W / 2, H / 2), r * 0.45, CGPointMake(W / 2, H / 2), r, kCGGradientDrawsAfterEndLocation);
            CGGradientRelease(gr);
            CGColorSpaceRelease(cs);
        } else if (f.kind == "glow" && src) {
            CutFx blur;
            blur.kind = "blur", blur.radius = std::isnan(f.radius) ? 0.02 : f.radius;
            CGImageRef b = filtered(src, {blur}, H);
            if (b) {
                CGContextSaveGState(g);
                CGContextSetBlendMode(g, kCGBlendModePlusLighter);
                CGContextSetAlpha(g, std::min(1.0, std::isnan(f.amount) ? 0.8 : f.amount) * alpha);
                CGContextDrawImage(g, CGRectMake(0, 0, W, H), b);
                CGContextRestoreGState(g);
                CGImageRelease(b);
            }
        }
    }
}

CGBlendMode blendOf(const std::string& b) {
    if (b == "multiply") return kCGBlendModeMultiply;
    if (b == "screen") return kCGBlendModeScreen;
    if (b == "overlay") return kCGBlendModeOverlay;
    if (b == "add") return kCGBlendModePlusLighter;
    return kCGBlendModeNormal;
}

// The layers at `t` over `g` (W×H, Core Graphics' y up), as cutPlayer.ts draw and layer composite them.
void drawLayers(CGContextRef g, const CutPlan& p, double t, double W, double H) {
    for (size_t i = 0; i < p.layers.size(); ++i) {
        const CutLayer& l = p.layers[i];
        if (t < l.from || t >= l.to) continue;
        if (i + 1 < p.layers.size() && !p.layers[i + 1].matte.empty()) continue;  // a matte: drawn with the layer it mattes
        const Now n = layerAt(p, l, t);
        if (n.opacity <= 0) continue;
        const CutLayer* m = !l.matte.empty() && i > 0 ? &p.layers[i - 1] : nullptr;
        const bool mOn = m && t >= m->from && t < m->to;
        if (l.matte == "alpha" && !mOn) continue;
        const CGBlendMode blend = blendOf(l.blend);
        const CGRect all = CGRectMake(0, 0, W, H);
        if (l.kind == "adjust") {
            CGImageRef under = CGBitmapContextCreateImage(g);
            CGImageRef f = filtered(under, l.fx, H);
            CGContextRef k = canvas(size_t(W), size_t(H), false);
            CGContextDrawImage(k, all, f ? f : under);
            finish(k, l.fx, under, W, H, 1);
            if (l.masked) maskTo(k, l, W, H);
            CGImageRef out = CGBitmapContextCreateImage(k);
            CGContextSaveGState(g);
            CGContextSetAlpha(g, n.opacity);
            CGContextSetBlendMode(g, blend);
            CGContextDrawImage(g, all, out);
            CGContextRestoreGState(g);
            CGImageRelease(out);
            CGContextRelease(k);
            if (f) CGImageRelease(f);
            CGImageRelease(under);
            continue;
        }
        if (l.fx.empty() && !l.masked && l.matte.empty()) {
            CGContextSaveGState(g);
            flip(g, H);
            CGContextSetAlpha(g, n.opacity);
            CGContextSetBlendMode(g, blend);
            CGContextBeginTransparencyLayer(g, nullptr);  // the layer's parts at its opacity together, as one
            content(g, p, l, n, t, W, H);
            CGContextEndTransparencyLayer(g);
            CGContextRestoreGState(g);
            continue;
        }
        CGContextRef k = canvas(size_t(W), size_t(H), false);
        CGContextSaveGState(k);
        flip(k, H);
        content(k, p, l, n, t, W, H);
        CGContextRestoreGState(k);
        if (l.masked) maskTo(k, l, W, H);
        if (!l.matte.empty()) {
            CGContextRef mk = canvas(size_t(W), size_t(H), false);
            if (mOn) {
                const Now mn = layerAt(p, *m, t);
                CGContextSaveGState(mk);
                flip(mk, H);
                CGContextSetAlpha(mk, mn.opacity);
                CGContextBeginTransparencyLayer(mk, nullptr);
                content(mk, p, *m, mn, t, W, H);
                CGContextEndTransparencyLayer(mk);
                CGContextRestoreGState(mk);
            }
            matteTo(k, mk, l.matte == "inverted", W, H);
            CGContextRelease(mk);
        }
        CGImageRef alone = CGBitmapContextCreateImage(k);
        CGImageRef f = filtered(alone, l.fx, H);
        CGContextSaveGState(g);
        CGContextSetAlpha(g, n.opacity);
        CGContextSetBlendMode(g, blend);
        CGContextDrawImage(g, all, f ? f : alone);
        CGContextRestoreGState(g);
        // Glow only for a layer drawn alone (its own picture glows).
        std::vector<CutFx> glow;
        for (const CutFx& x : l.fx)
            if (x.kind == "glow") glow.push_back(x);
        finish(g, glow, alone, W, H, n.opacity);
        if (f) CGImageRelease(f);
        CGImageRelease(alone);
        CGContextRelease(k);
    }
}

// The shots as one composition, drawn at W×H.
struct Built {
    AVMutableComposition* comp = nil;
    AVMutableVideoComposition* vc = nil;
    bool any = false;  // a shot in it (else every frame is black)
    // The one image generator for stills from it (shotsAt), made at the first: a generator per still set its
    // decoders up again each time.
    AVAssetImageGenerator* gen = nil;
    double genW = 0;
};

std::string build(const CutPlan& p, double W, double H, Built& b) {
    b.comp = [AVMutableComposition composition];
    std::vector<AVMutableCompositionTrack*> tracks;
    std::vector<double> ends;
    struct On { const CutShot* s; AVMutableCompositionTrack* track; CGAffineTransform pref; CGSize size; };
    std::vector<On> on;
    std::map<std::string, AVURLAsset*> assets;
    for (size_t i = 0; i < p.shots.size(); ++i) {
        const CutShot& s = p.shots[i];
        AVURLAsset* __strong& a = assets[s.path];
        if (!a) a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(s.path)] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetTrack* vt = [a tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!vt) return "shot " + std::to_string(i + 1) + ": the Mac can't read a picture in " + std::string(ns(s.path).lastPathComponent.UTF8String);
        size_t k = 0;
        while (k < tracks.size() && ends[k] > s.start + 1e-6) ++k;
        if (k == tracks.size()) {
            tracks.push_back([b.comp addMutableTrackWithMediaType:AVMediaTypeVideo preferredTrackID:kCMPersistentTrackID_Invalid]);
            ends.push_back(0);
        }
        AVMutableCompositionTrack* t = tracks[k];
        if (s.start > ends[k] + 1e-6) [t insertEmptyTimeRange:CMTimeRangeMake(T(ends[k]), T(s.start - ends[k]))];
        const double len = s.end - s.start, srcLen = len * s.speed;
        NSError* e = nil;
        if (![t insertTimeRange:CMTimeRangeMake(T(s.srcIn), T(srcLen)) ofTrack:vt atTime:T(s.start) error:&e])
            return "shot " + std::to_string(i + 1) + ": " + std::string(e.localizedDescription.UTF8String ?: "can't be placed");
        if (std::fabs(s.speed - 1) > 1e-6) [t scaleTimeRange:CMTimeRangeMake(T(s.start), T(srcLen)) toDuration:T(len)];
        ends[k] = s.end;
        const CGSize o = CGSizeApplyAffineTransform(vt.naturalSize, vt.preferredTransform);
        on.push_back({&s, t, vt.preferredTransform, CGSizeMake(std::fabs(o.width), std::fabs(o.height))});
        b.any = true;
    }
    if (!b.any) return "";
    // Every track as long as the picture, so the frames past the last shot are black with the layers over them.
    for (size_t k = 0; k < tracks.size(); ++k)
        if (ends[k] < p.dur - 1e-6) [tracks[k] insertEmptyTimeRange:CMTimeRangeMake(T(ends[k]), T(p.dur - ends[k]))];

    std::set<double> cuts = {0, p.dur};
    for (const On& o : on) cuts.insert({std::min(o.s->start, p.dur), std::min(o.s->end, p.dur), std::min(o.s->start + o.s->xf, p.dur)});
    std::vector<double> at(cuts.begin(), cuts.end());
    NSMutableArray* instructions = [NSMutableArray array];
    const auto transformAt = [&](const On& o, double t) {
        const double u = clamp01((t - o.s->start) / std::max(1e-9, o.s->end - o.s->start));
        const double z = o.s->zoom0 + (o.s->zoom1 - o.s->zoom0) * u;
        const double k = (o.s->fit ? std::min(W / o.size.width, H / o.size.height) : std::max(W / o.size.width, H / o.size.height)) * z;
        const double bx = (W - o.size.width * k) / 2, by = (H - o.size.height * k) / 2;
        return CGAffineTransformConcat(CGAffineTransformConcat(o.pref, CGAffineTransformMakeScale(k, k)), CGAffineTransformMakeTranslation(bx, by));
    };
    for (size_t j = 0; j + 1 < at.size(); ++j) {
        const double a = at[j], z = at[j + 1];
        if (z - a < 1e-6) continue;
        AVMutableVideoCompositionInstruction* in = [AVMutableVideoCompositionInstruction videoCompositionInstruction];
        in.timeRange = CMTimeRangeFromTimeToTime(T(a), T(z));
        in.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        NSMutableArray* layers = [NSMutableArray array];
        // The later shot on top (first in the list).
        for (auto it = on.rbegin(); it != on.rend(); ++it) {
            const On& o = *it;
            if (o.s->start > a + 1e-6 || o.s->end < z - 1e-6) continue;
            AVMutableVideoCompositionLayerInstruction* li = [AVMutableVideoCompositionLayerInstruction videoCompositionLayerInstructionWithAssetTrack:o.track];
            const CMTimeRange r = in.timeRange;
            if (std::fabs(o.s->zoom1 - o.s->zoom0) > 1e-6) [li setTransformRampFromStartTransform:transformAt(o, a) toEndTransform:transformAt(o, z) timeRange:r];
            else [li setTransform:transformAt(o, a) atTime:r.start];
            if (o.s->xf > 0 && z <= o.s->start + o.s->xf + 1e-6)
                [li setOpacityRampFromStartOpacity:float((a - o.s->start) / o.s->xf) toEndOpacity:float((z - o.s->start) / o.s->xf) timeRange:r];
            [layers addObject:li];
        }
        in.layerInstructions = layers;
        [instructions addObject:in];
    }
    b.vc = [AVMutableVideoComposition videoComposition];
    b.vc.renderSize = CGSizeMake(W, H);
    b.vc.frameDuration = frameLength(p.fps);
    b.vc.instructions = instructions;
    return "";
}

// The shots' frame at `t` (nil: black), at most `maxW` wide.
CGImageRef shotsAt(Built& b, double t, double maxW) {
    if (!b.any) return nullptr;
    if (!b.gen || b.genW != maxW) {
        b.gen = [AVAssetImageGenerator assetImageGeneratorWithAsset:b.comp];
        b.gen.videoComposition = b.vc;
        b.gen.maximumSize = CGSizeMake(maxW, maxW);
        b.gen.requestedTimeToleranceBefore = kCMTimeZero;
        b.gen.requestedTimeToleranceAfter = kCMTimeZero;
        b.genW = maxW;
    }
    NSError* e = nil;
    return [b.gen copyCGImageAtTime:T(t) actualTime:nil error:&e];
}

bool saveJpeg(CGImageRef img, const std::string& path) {
    [NSFileManager.defaultManager createDirectoryAtPath:ns(path).stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
    CGImageDestinationRef dst = CGImageDestinationCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:ns(path)], (__bridge CFStringRef)UTTypeJPEG.identifier, 1, nil);
    bool ok = false;
    if (dst && img) {
        CGImageDestinationAddImage(dst, img, (__bridge CFDictionaryRef) @{(id)kCGImageDestinationLossyCompressionQuality : @0.85});
        ok = CGImageDestinationFinalize(dst);
    }
    if (dst) CFRelease(dst);
    return ok;
}
bool saveJpeg(CGContextRef g, const std::string& path) {
    CGImageRef img = CGBitmapContextCreateImage(g);
    const bool ok = saveJpeg(img, path);
    if (img) CGImageRelease(img);
    return ok;
}

// The whole frame at `t` (shots and layers) into a new W×H context.
CGContextRef frameAt(Built& b, const CutPlan& p, double t, double W, double H) {
    CGContextRef g = canvas(size_t(W), size_t(H), true);
    if (CGImageRef img = shotsAt(b, t, std::max(W, H))) CGContextDrawImage(g, CGRectMake(0, 0, W, H), img), CGImageRelease(img);
    drawLayers(g, p, t, W, H);
    return g;
}

double meanLuma(CGContextRef g) {
    const size_t w = CGBitmapContextGetWidth(g), h = CGBitmapContextGetHeight(g), row = CGBitmapContextGetBytesPerRow(g);
    const uint8_t* px = static_cast<const uint8_t*>(CGBitmapContextGetData(g));
    double sum = 0;
    for (size_t y = 0; y < h; ++y)
        for (size_t x = 0; x < w; ++x) {
            const uint8_t* q = px + y * row + x * 4;  // BGRA
            sum += 0.114 * q[0] + 0.587 * q[1] + 0.299 * q[2];
        }
    return sum / (255.0 * double(std::max<size_t>(1, w * h)));
}

// ---- The layers on the GPU (Core Image on Metal), for the live player and the export (Leo 2026-12-01, "1": GPU
// drawing). Each layer's own drawing is rasterized once by Core Graphics where it sits untransformed (`content` with no
// place, turn or scale), kept until it changes (text pieces in or out, a shape's trim, the size), and every frame the
// GPU only places, turns, scales, fades and blends those pictures; blur, grade, LUT, temperature, vignette, glow,
// masks and mattes are Core Image filters. Same order and blend modes as drawLayers (the CPU path, kept for stills).

CIContext* gpu() {
    static CIContext* c = [] {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        NSDictionary* o = @{kCIContextWorkingColorSpace : CFBridgingRelease(CGColorSpaceCreateWithName(kCGColorSpaceSRGB)),
                            kCIContextWorkingFormat : @(kCIFormatRGBAh), kCIContextCacheIntermediates : @NO,
                            kCIContextName : @"TogedaPicture"};  // its name in Core Image's debug output (CI_PRINT_TREE)
        return dev ? [CIContext contextWithMTLDevice:dev options:o] : [CIContext contextWithOptions:o];
    }();
    return c;
}

// A layer's own drawing, rasterized where it sits around (0, 0) at `rs` times its size.
struct Raster {
    std::string key;
    CIImage* img = nil;
    double bx = 0, by = 0, rs = 1;  // its top left in the layer's own y-down space, its scale
    int rh = 0;                       // its height in pixels
};

// Where a layer's own drawing reaches around its point (y down), with room for antialiasing and text animation.
CGRect contentBounds(const CutPlan& p, const CutLayer& l, double W, double H) {
    if (l.kind == "box") {
        const double w = l.w * W, h = l.h * H, ax = std::isnan(l.ax) ? 0 : l.ax, ay = std::isnan(l.ay) ? 0 : l.ay;
        return CGRectInset(CGRectMake(-ax * w, -ay * h, w, h), -2, -2);
    }
    if (l.kind == "image") {
        CGImageRef img = imageOf(l.path);
        if (!img) return CGRectNull;
        const double w = l.w * W, h = w * double(CGImageGetHeight(img)) / std::max<size_t>(1, CGImageGetWidth(img));
        const double ax = std::isnan(l.ax) ? 0.5 : l.ax, ay = std::isnan(l.ay) ? 0.5 : l.ay;
        return CGRectInset(CGRectMake(-ax * w, -ay * h, w, h), -2, -2);
    }
    if (l.kind == "shape") {
        double x0 = INFINITY, y0 = INFINITY, x1 = -INFINITY, y1 = -INFINITY;
        for (const CutLine& q : l.lines)
            for (size_t k = 0; k + 1 < q.pts.size(); k += 2)
                x0 = std::min(x0, q.pts[k] * W), x1 = std::max(x1, q.pts[k] * W), y0 = std::min(y0, q.pts[k + 1] * H), y1 = std::max(y1, q.pts[k + 1] * H);
        if (!std::isfinite(x0)) return CGRectNull;
        const double m = l.width * H + 2;
        return CGRectMake(x0 - m, y0 - m, x1 - x0 + 2 * m, y1 - y0 + 2 * m);
    }
    if (l.kind == "text") {
        const double px = l.size * H, lh = px * 1.2;
        CTFontRef font = fontOf(p, l.weight == "regular", px);
        CGColorRef color = CGColorCreateSRGB(1, 1, 1, 1);
        const std::vector<std::u16string> lines = splitLines(ns(l.text));
        double x0 = 0, x1 = 0, maxW = 0;
        for (const auto& s : lines) {
            const double w = widthOf(s, font, color), left = l.align == "left" ? 0.0 : l.align == "right" ? -w : -w / 2;
            x0 = std::min(x0, left), x1 = std::max(x1, left + w), maxW = std::max(maxW, w);
        }
        CGColorRelease(color);
        CFRelease(font);
        const double top = -(double(lines.size()) - 1) * lh / 2, pad = l.boxColor.empty() ? 0 : px / 3, mx = px * 1.2 + pad + 2, my = px * 1.1 + pad + 2;
        return CGRectMake(x0 - mx, top - my, x1 - x0 + 2 * mx, (double(lines.size()) - 1) * lh + 2 * my);
    }
    return CGRectNull;
}

// What makes a layer's own drawing look different at `t` besides its place, turn, scale and opacity.
std::string contentKey(const CutLayer& l, const Now& n, double t, double W, double H, double rs) {
    std::ostringstream k;
    k.precision(4);
    k << W << 'x' << H << '@' << rs;
    if (l.kind == "shape") k << '|' << n.trim0 << '|' << n.v[TRIM];
    if (l.kind == "text" && !l.animBy.empty())
        for (const Piece& pc : pieces(l, splitLines(ns(l.text)), t - l.from)) k << '|' << pc.inAmt << ',' << pc.outAmt;
    return k.str();
}

struct GpuLayers {
    std::map<size_t, Raster> kept;
    std::map<std::string, CIImage*> masks;

    // Layer i's own drawing at `t`, placed, turned and scaled in the frame (CI's y up), not faded.
    CIImage* placed(const CutPlan& p, size_t i, const Now& n, double t, double W, double H) {
        const CutLayer& l = p.layers[i];
        const double s = n.v[SCALE];
        if (s <= 0) return nil;
        const double rs = s > 1 ? std::min(4.0, std::pow(2.0, std::ceil(std::log2(s)))) : 1;
        Raster& r = kept[i];
        const std::string key = contentKey(l, n, t, W, H, rs);
        if (r.key != key || !r.img) {
            r = Raster{};
            r.key = key;
            const CGRect b = contentBounds(p, l, W, H);
            if (CGRectIsNull(b) || b.size.width < 1 || b.size.height < 1) return nil;
            const int rw = int(std::ceil(b.size.width * rs)), rh = int(std::ceil(b.size.height * rs));
            if (rw > 16384 || rh > 16384) return nil;
            CGContextRef g = canvas(size_t(rw), size_t(rh), false);
            flip(g, rh);
            CGContextScaleCTM(g, rs, rs);
            CGContextTranslateCTM(g, -b.origin.x, -b.origin.y);
            Now at = n;
            at.v[X] = 0, at.v[Y] = 0, at.v[ROT] = 0, at.v[SCALE] = 1;
            content(g, p, l, at, t, W, H);
            CGImageRef img = CGBitmapContextCreateImage(g);
            CGContextRelease(g);
            if (!img) return nil;
            r.img = [CIImage imageWithCGImage:img];
            CGImageRelease(img);
            r.bx = b.origin.x, r.by = b.origin.y, r.rs = rs, r.rh = rh;
        }
        // Raster pixels (y up) → the layer's own space (y down) → scale, turn, place → the frame (y up).
        CGAffineTransform m = CGAffineTransformMakeScale(1 / r.rs, -1 / r.rs);
        m = CGAffineTransformConcat(m, CGAffineTransformMakeTranslation(r.bx, r.by + r.rh / r.rs));
        m = CGAffineTransformConcat(m, CGAffineTransformMakeScale(s, s));
        m = CGAffineTransformConcat(m, CGAffineTransformMakeRotation(n.v[ROT] * M_PI / 180));
        m = CGAffineTransformConcat(m, CGAffineTransformMakeTranslation(n.v[X] * W, n.v[Y] * H));
        m = CGAffineTransformConcat(m, CGAffineTransformMakeScale(1, -1));
        m = CGAffineTransformConcat(m, CGAffineTransformMakeTranslation(0, H));
        return [r.img imageByApplyingTransform:m highQualityDownsample:YES];
    }

    // The layer's mask (white where it shows) as a frame-sized image, kept.
    CIImage* maskOf(const CutLayer& l, double W, double H) {
        std::ostringstream k;
        k << W << 'x' << H << '|' << l.maskEllipse << l.maskInvert << '|' << l.mx << ',' << l.my << ',' << l.mw << ',' << l.mh;
        CIImage* __strong& m = masks[k.str()];
        if (m) return m;
        CGContextRef g = canvas(size_t(W), size_t(H), false);
        flip(g, H);
        CGContextSetRGBFillColor(g, 1, 1, 1, 1);
        const CGRect r = CGRectMake(l.mx * W, l.my * H, l.mw * W, l.mh * H);
        if (l.maskEllipse) CGContextFillEllipseInRect(g, r);
        else CGContextFillRect(g, r);
        CGImageRef img = CGBitmapContextCreateImage(g);
        CGContextRelease(g);
        m = img ? [CIImage imageWithCGImage:img] : [CIImage emptyImage];
        if (img) CGImageRelease(img);
        return m;
    }
    void clear() { kept.clear(), masks.clear(); }
};

CIImage* clearFrame(double W, double H) { return [[CIImage imageWithColor:[CIColor clearColor]] imageByCroppingToRect:CGRectMake(0, 0, W, H)]; }
CIImage* fade(CIImage* im, double a) {
    if (a >= 1) return im;
    return [im imageByApplyingFilter:@"CIColorMatrix" withInputParameters:@{
        @"inputRVector" : [CIVector vectorWithX:a Y:0 Z:0 W:0], @"inputGVector" : [CIVector vectorWithX:0 Y:a Z:0 W:0],
        @"inputBVector" : [CIVector vectorWithX:0 Y:0 Z:a W:0], @"inputAVector" : [CIVector vectorWithX:0 Y:0 Z:0 W:a]}];
}
// `top` over `under` in the layer's blend mode.
CIImage* over(CIImage* top, CIImage* under, const std::string& blend) {
    NSString* f = blend == "multiply" ? @"CIMultiplyBlendMode" : blend == "screen" ? @"CIScreenBlendMode" : blend == "overlay" ? @"CIOverlayBlendMode"
                : blend == "add" ? @"CIAdditionCompositing" : @"CISourceOverCompositing";
    return [top imageByApplyingFilter:f withInputParameters:@{kCIInputBackgroundImageKey : under}];
}
// Keeps `im` where `mask`'s alpha is (or, inverted, where it isn't).
CIImage* keepWhere(CIImage* im, CIImage* mask, bool inverted, double W, double H) {
    CIImage* none = clearFrame(W, H);
    return [(inverted ? none : im) imageByApplyingFilter:@"CIBlendWithAlphaMask"
                                    withInputParameters:@{kCIInputBackgroundImageKey : inverted ? im : none, kCIInputMaskImageKey : mask}];
}
// Blur, grade and LUT in the layer's order (filtered()); `whole`: a full frame (the adjust layer's), clamped at its edge.
CIImage* gpuFx(CIImage* im, const std::vector<CutFx>& fx, double W, double H, bool whole) {
    const CGRect frame = CGRectMake(0, 0, W, H);
    for (const CutFx& f : fx) {
        if (f.kind == "blur" && f.radius > 0) {
            im = [(whole ? [im imageByClampingToExtent] : im) imageByApplyingGaussianBlurWithSigma:f.radius * H];
            im = [im imageByCroppingToRect:frame];
        } else if (f.kind == "grade") {
            if (f.exposure != 0) im = [im imageByApplyingFilter:@"CIExposureAdjust" withInputParameters:@{kCIInputEVKey : @(f.exposure)}];
            if (f.contrast != 1 || f.saturation != 1)
                im = [im imageByApplyingFilter:@"CIColorControls" withInputParameters:@{kCIInputContrastKey : @(f.contrast), kCIInputSaturationKey : @(f.saturation)}];
        } else if (f.kind == "lut") {
            if (CIFilter* lut = lutOf(f.file)) {
                CIFilter* one = [lut copy];
                [one setValue:im forKey:kCIInputImageKey];
                im = one.outputImage ?: im;
            }
        }
    }
    return im;
}
// Temperature, vignette and glow over `im` (`src`: what glows), as finish() draws them.
CIImage* gpuFinish(CIImage* im, const std::vector<CutFx>& fx, CIImage* src, double W, double H, double alpha) {
    const CGRect frame = CGRectMake(0, 0, W, H);
    for (const CutFx& f : fx) {
        if (f.kind == "grade" && f.temperature != 0) {
            // As Core Graphics draws it: soft light of the color S over the picture B, (1−2S)·B² + 2S·B, mixed in at a,
            // per channel B·(1 − a + 2aS) + a(1 − 2S)·B², one polynomial (CISoftLightBlendMode came out dark).
            const double a = std::min(1.0, std::fabs(f.temperature) * 0.5 * alpha);
            const double S[3] = {f.temperature > 0 ? 1.0 : 0.0, f.temperature > 0 ? 0x8a / 255.0 : 0x70 / 255.0, f.temperature > 0 ? 0.0 : 1.0};
            auto co = [&](int c) { return [CIVector vectorWithX:0 Y:1 - a + 2 * a * S[c] Z:a * (1 - 2 * S[c]) W:0]; };
            im = [im imageByApplyingFilter:@"CIColorPolynomial" withInputParameters:@{
                @"inputRedCoefficients" : co(0), @"inputGreenCoefficients" : co(1), @"inputBlueCoefficients" : co(2),
                @"inputAlphaCoefficients" : [CIVector vectorWithX:0 Y:1 Z:0 W:0]}];
        } else if (f.kind == "vignette") {
            const double r = std::hypot(W, H) / 2, a = std::min(1.0, std::isnan(f.amount) ? 0.6 : f.amount) * alpha;
            CIImage* v = [[CIFilter filterWithName:@"CIRadialGradient" withInputParameters:@{
                @"inputCenter" : [CIVector vectorWithX:W / 2 Y:H / 2], @"inputRadius0" : @(r * 0.45), @"inputRadius1" : @(r),
                @"inputColor0" : [CIColor colorWithRed:0 green:0 blue:0 alpha:0], @"inputColor1" : [CIColor colorWithRed:0 green:0 blue:0 alpha:a]}].outputImage
                imageByCroppingToRect:frame];
            im = [v imageByApplyingFilter:@"CISourceOverCompositing" withInputParameters:@{kCIInputBackgroundImageKey : im}];
        } else if (f.kind == "glow" && src) {
            CIImage* b = [[src imageByApplyingGaussianBlurWithSigma:(std::isnan(f.radius) ? 0.02 : f.radius) * H] imageByCroppingToRect:frame];
            b = fade(b, std::min(1.0, std::isnan(f.amount) ? 0.8 : f.amount) * alpha);
            im = [b imageByApplyingFilter:@"CIAdditionCompositing" withInputParameters:@{kCIInputBackgroundImageKey : im}];
        }
    }
    return im;
}

// The shots' frame (nil: black) with the layers at `t` over it, as drawLayers composites them, W×H, y up.
CIImage* gpuFrame(CIImage* shots, const CutPlan& p, double t, double W, double H, GpuLayers& kept) {
    const CGRect frame = CGRectMake(0, 0, W, H);
    CIImage* g = [[CIImage imageWithColor:[CIColor blackColor]] imageByCroppingToRect:frame];
    if (shots) {
        const CGRect e = shots.extent;
        if (std::fabs(e.size.width - W) > 0.5 || std::fabs(e.size.height - H) > 0.5)
            shots = [shots imageByApplyingTransform:CGAffineTransformMakeScale(W / e.size.width, H / e.size.height) highQualityDownsample:YES];
        g = [shots imageByApplyingFilter:@"CISourceOverCompositing" withInputParameters:@{kCIInputBackgroundImageKey : g}];
    }
    for (size_t i = 0; i < p.layers.size(); ++i) {
        const CutLayer& l = p.layers[i];
        if (t < l.from || t >= l.to) continue;
        if (i + 1 < p.layers.size() && !p.layers[i + 1].matte.empty()) continue;  // a matte: used by the layer it mattes
        const Now n = layerAt(p, l, t);
        if (n.opacity <= 0) continue;
        const CutLayer* m = !l.matte.empty() && i > 0 ? &p.layers[i - 1] : nullptr;
        const bool mOn = m && t >= m->from && t < m->to;
        if (l.matte == "alpha" && !mOn) continue;
        if (l.kind == "adjust") {
            CIImage* under = [g imageByCroppingToRect:frame];
            CIImage* k = gpuFinish(gpuFx(under, l.fx, W, H, true), l.fx, under, W, H, 1);
            if (l.masked) k = keepWhere(k, kept.maskOf(l, W, H), l.maskInvert, W, H);
            g = [over(fade(k, n.opacity), g, l.blend) imageByCroppingToRect:frame];
            continue;
        }
        CIImage* own = kept.placed(p, i, n, t, W, H);
        if (!own) continue;
        own = [[own imageByApplyingFilter:@"CISourceOverCompositing" withInputParameters:@{kCIInputBackgroundImageKey : clearFrame(W, H)}]
            imageByCroppingToRect:frame];
        if (l.masked) own = keepWhere(own, kept.maskOf(l, W, H), l.maskInvert, W, H);
        if (!l.matte.empty()) {
            CIImage* mk = clearFrame(W, H);
            if (mOn) {
                const Now mn = layerAt(p, *m, t);
                if (CIImage* mi = kept.placed(p, i - 1, mn, t, W, H)) mk = fade(mi, mn.opacity);
            }
            own = keepWhere(own, mk, l.matte == "inverted", W, H);
        }
        CIImage* look = gpuFx(own, l.fx, W, H, false);
        g = [over(fade(look, n.opacity), g, l.blend) imageByCroppingToRect:frame];
        std::vector<CutFx> glow;
        for (const CutFx& x : l.fx)
            if (x.kind == "glow") glow.push_back(x);
        if (!glow.empty()) g = [gpuFinish(g, glow, own, W, H, n.opacity) imageByCroppingToRect:frame];
    }
    return g;
}

// The frame into `px` (BGRA or 4:2:0, W×H) on the GPU.
// `p3`: in Display P3 (a live frame for a P3 window, cutP3), else sRGB (exports, stills, sheets).
void gpuInto(CVPixelBufferRef px, CIImage* frame, double W, double H, bool p3 = false) {
    static CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    static CGColorSpaceRef displayP3 = CGColorSpaceCreateWithName(kCGColorSpaceDisplayP3);
    [gpu() render:frame toCVPixelBuffer:px bounds:CGRectMake(0, 0, W, H) colorSpace:p3 ? displayP3 : srgb];
}
// Live frames in Display P3 (togeda_engine_cut_display_p3): the GPUI app's windows are color-managed in Display P3.
std::atomic<bool> cutP3{false};
// The shots' frames at `ts` (W×H, nil: black), read in time order. Close together (a sheet, a strip, a run of
// stills) one reader decodes straight through, each time taking the newest frame by its half-frame mark as the
// export does; far apart one image generator seeks to each (a new generator per frame set up the decoders again).
// `fn(i, image)` gets them one at a time in time order (only one decoded frame held: the decoder's pool stays small).
void shotsFrames(const Built& b, const CutPlan& p, const std::vector<double>& ts, double W, double H,
                 const std::function<void(size_t, CIImage*)>& fn) {
    std::vector<size_t> order(ts.size());
    for (size_t i = 0; i < order.size(); ++i) order[i] = i;
    std::sort(order.begin(), order.end(), [&](size_t a, size_t c) { return ts[a] < ts[c]; });
    if (!b.any || ts.empty()) {
        for (size_t i : order) fn(i, nil);
        return;
    }
    const double fd = 1.0 / std::max(1.0, p.fps), lo = ts[order.front()], hi = ts[order.back()];
    const bool dense = ts.size() >= 3 && (hi - lo) / double(ts.size() - 1) <= 1.0;
    if (dense) {
        NSError* e = nil;
        AVAssetReader* r = [AVAssetReader assetReaderWithAsset:b.comp error:&e];
        AVAssetReaderVideoCompositionOutput* ro = [AVAssetReaderVideoCompositionOutput
            assetReaderVideoCompositionOutputWithVideoTracks:[b.comp tracksWithMediaType:AVMediaTypeVideo]
                                               videoSettings:@{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                                               (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
                                                               (id)kCVPixelBufferMetalCompatibilityKey : @YES}];
        ro.videoComposition = b.vc;
        ro.alwaysCopiesSampleData = NO;
        const double from = std::max(0.0, lo - 2 * fd);
        r.timeRange = CMTimeRangeMake(T(from), T(hi - from + 2 * fd));
        if (r && [r canAddOutput:ro]) {
            [r addOutput:ro];
            if ([r startReading]) {
                // The reader's frames are video (Rec. 709 unless they say otherwise): read as such, so a still looks
                // as the image generator's (and a player's) do. Taken as sRGB they came out about 7% darker.
                static CGColorSpaceRef rec709 = CGColorSpaceCreateWithName(kCGColorSpaceITUR_709);
                CIImage* have = nil;
                CMSampleBufferRef next = [ro copyNextSampleBuffer];
                for (size_t i : order) {
                    while (next && CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(next)) <= ts[i] + fd / 2) {
                        if (CVPixelBufferRef px = CMSampleBufferGetImageBuffer(next)) {
                            CGColorSpaceRef tagged = CVImageBufferGetColorSpace(px);
                            have = [CIImage imageWithCVPixelBuffer:px options:@{kCIImageColorSpace : (__bridge id)(tagged ? tagged : rec709)}];
                        }
                        CFRelease(next);
                        next = [ro copyNextSampleBuffer];
                    }
                    fn(i, have);
                }
                have = nil;
                if (next) CFRelease(next);
                [r cancelReading];
                return;
            }
        }
    }
    AVAssetImageGenerator* g = [AVAssetImageGenerator assetImageGeneratorWithAsset:b.comp];
    g.videoComposition = b.vc;
    g.maximumSize = CGSizeMake(std::max(W, H), std::max(W, H));
    g.requestedTimeToleranceBefore = kCMTimeZero;
    g.requestedTimeToleranceAfter = kCMTimeZero;
    for (size_t i : order) {
        @autoreleasepool {
            NSError* e = nil;
            CGImageRef img = [g copyCGImageAtTime:T(ts[i]) actualTime:nil error:&e];
            fn(i, img ? [CIImage imageWithCGImage:img] : nil);
            if (img) CGImageRelease(img);
        }
    }
}

// Each whole frame (shots and layers) at `ts`, W×H, composited on the GPU, as CGImages (+1 each; nullptr: failed).
std::vector<CGImageRef> gpuFrames(const Built& b, const CutPlan& p, const std::vector<double>& ts, double W, double H) {
    static CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    GpuLayers kept;
    std::vector<CGImageRef> out(ts.size(), nullptr);
    shotsFrames(b, p, ts, W, H, [&](size_t i, CIImage* shots) {
        @autoreleasepool {
            CIImage* f = gpuFrame(shots, p, ts[i], W, H, kept);
            out[i] = [gpu() createCGImage:f fromRect:CGRectMake(0, 0, W, H) format:kCIFormatBGRA8 colorSpace:srgb];
        }
    });
    return out;
}

// A BGRA frame of the shots as an image (sRGB).
CIImage* shotsImage(CVPixelBufferRef px) {
    static CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    return px ? [CIImage imageWithCVPixelBuffer:px options:@{kCIImageColorSpace : (__bridge id)srgb}] : nil;
}
// TOGEDA_CUT_CPU=1: Core Graphics on the CPU, as before the GPU path (to compare).
bool onCpu() {
    static const bool cpu = [] { const char* v = std::getenv("TOGEDA_CUT_CPU"); return v && *v && *v != '0'; }();
    return cpu;
}

}  // namespace

// services/Gpu.h: the same context and render for the app's other picture work (To Share).
CIContext* gpuContext() { return gpu(); }
void gpuRender(CVPixelBufferRef px, CIImage* frame, double W, double H) { gpuInto(px, frame, W, H); }
bool gpuOff() { return onCpu(); }

std::string readCutPlan(const std::string& text, CutPlan& p) {
    const json j = json::parse(text, nullptr, false);
    if (j.is_discarded() || !j.is_object()) return "the plan isn't JSON";
    p.w = int(num(j, "w", 1920)), p.h = int(num(j, "h", 1080)), p.fps = num(j, "fps", 25), p.dur = num(j, "dur", 0);
    p.font = str(j, "font"), p.fontRegular = str(j, "fontRegular");
    if (p.w < 16 || p.h < 16 || p.fps <= 0 || p.dur <= 0) return "the plan has no size, rate or length";
    if (j.contains("shots") && j["shots"].is_array())
        for (const json& s : j["shots"]) {
            CutShot c;
            c.path = str(s, "path"), c.start = num(s, "start", 0), c.end = num(s, "end", 0), c.srcIn = num(s, "srcIn", 0);
            c.speed = num(s, "speed", 1), c.xf = num(s, "xf", 0), c.fit = str(s, "fit") == "fit";
            if (s.contains("zoom") && s["zoom"].is_array() && s["zoom"].size() == 2) c.zoom0 = s["zoom"][0].get<double>(), c.zoom1 = s["zoom"][1].get<double>();
            if (c.path.empty() || c.end <= c.start) return "a shot in the plan has no file or length";
            p.shots.push_back(c);
        }
    static const char* props[] = {"x", "y", "scale", "rotation", "opacity", "trim"};
    if (j.contains("layers") && j["layers"].is_array())
        for (const json& l : j["layers"]) {
            CutLayer c;
            c.kind = str(l, "kind", "text");
            c.from = num(l, "from", 0), c.to = num(l, "to", 0), c.x = num(l, "x", NAN), c.y = num(l, "y", NAN);
            c.scale = num(l, "scale", 1), c.rotation = num(l, "rotation", 0), c.opacity = num(l, "opacity", 1), c.fade = num(l, "fade", 0);
            c.size = num(l, "size", 0.06), c.w = num(l, "w", 0), c.h = num(l, "h", 0), c.round = num(l, "round", 0), c.width = num(l, "width", 0.005);
            c.text = str(l, "text"), c.color = str(l, "color"), c.boxColor = str(l, "box"), c.fill = str(l, "fill"), c.stroke = str(l, "stroke");
            c.align = str(l, "align", "center"), c.weight = str(l, "weight", "medium"), c.blend = str(l, "blend", "normal"), c.matte = str(l, "matte");
            c.src = str(l, "src"), c.path = str(l, "path");
            if (l.contains("trim") && l["trim"].is_array() && l["trim"].size() == 2) c.trim0 = l["trim"][0].get<double>(), c.trim1 = l["trim"][1].get<double>();
            if (l.contains("anchor") && l["anchor"].is_array() && l["anchor"].size() == 2) c.ax = l["anchor"][0].get<double>(), c.ay = l["anchor"][1].get<double>();
            if (l.contains("anim") && l["anim"].is_object()) {
                const json& a = l["anim"];
                c.animBy = str(a, "by"), c.animIn = str(a, "in"), c.animOut = str(a, "out"), c.stagger = num(a, "stagger", NAN), c.animDur = num(a, "dur", NAN);
            }
            if (l.contains("mask") && l["mask"].is_object()) {
                const json& m = l["mask"];
                c.masked = true, c.maskEllipse = str(m, "shape") == "ellipse", c.maskInvert = m.contains("invert") && m["invert"] == true;
                c.mx = num(m, "x", 0), c.my = num(m, "y", 0), c.mw = num(m, "w", 0), c.mh = num(m, "h", 0);
            }
            if (l.contains("keys") && l["keys"].is_array())
                for (const json& k : l["keys"]) {
                    CutKey key;
                    key.t = num(k, "t", 0);
                    for (int f = 0; f < 6; ++f) key.v[f] = num(k, props[f], NAN);
                    if (k.contains("ease") && k["ease"].is_string()) key.ease = k["ease"].get<std::string>();
                    if (k.contains("ease") && k["ease"].is_array() && k["ease"].size() == 4) {
                        key.ease = "bezier";
                        for (int q = 0; q < 4; ++q) key.bz[q] = k["ease"][size_t(q)].get<double>();
                    }
                    c.keys.push_back(key);
                }
            if (l.contains("fx") && l["fx"].is_array())
                for (const json& f : l["fx"]) {
                    CutFx x;
                    x.kind = str(f, "kind"), x.file = str(f, "path"), x.radius = num(f, "radius", NAN), x.amount = num(f, "amount", NAN);
                    x.exposure = num(f, "exposure", 0), x.contrast = num(f, "contrast", 1), x.saturation = num(f, "saturation", 1), x.temperature = num(f, "temperature", 0);
                    c.fx.push_back(x);
                }
            if (l.contains("follow") && l["follow"].is_array())
                for (const json& f : l["follow"]) {
                    const std::string prop = str(f, "prop");
                    int k = 0;
                    while (k < 6 && prop != props[k]) ++k;
                    if (k < 6) c.follow.push_back({k, str(f, "by"), num(f, "amount", 0)});
                }
            if (l.contains("lines") && l["lines"].is_array())
                for (const json& q : l["lines"]) {
                    CutLine line;
                    line.closed = q.contains("closed") && q["closed"] == true;
                    if (q.contains("pts") && q["pts"].is_array())
                        for (const json& v : q["pts"]) line.pts.push_back(v.is_number() ? v.get<double>() : 0);
                    c.lines.push_back(line);
                }
            p.layers.push_back(c);
        }
    if (j.contains("env") && j["env"].is_object())
        for (auto it = j["env"].begin(); it != j["env"].end(); ++it) {
            CutEnv e;
            e.rate = num(it.value(), "rate", 30);
            if (it.value().contains("v") && it.value()["v"].is_array())
                for (const json& v : it.value()["v"]) e.v.push_back(v.is_number() ? v.get<double>() : 0);
            p.env[it.key()] = e;
        }
    return "";
}

std::string cutStills(const CutPlan& p, const std::vector<std::pair<double, std::string>>& stills, int maxW) {
    @autoreleasepool {
        const double k = std::min(1.0, double(maxW) / p.w), W = std::round(p.w * k), H = std::round(p.h * k);
        Built b;
        std::string err = build(p, W, H, b);
        if (!err.empty()) return err;
        if (!onCpu()) {
            std::vector<double> ts;
            for (const auto& st : stills) ts.push_back(st.first);
            std::vector<CGImageRef> imgs = gpuFrames(b, p, ts, W, H);
            std::string failed;
            for (size_t i = 0; i < imgs.size(); ++i) {
                if (failed.empty() && !(imgs[i] && saveJpeg(imgs[i], stills[i].second))) failed = "can't write " + stills[i].second;
                if (imgs[i]) CGImageRelease(imgs[i]);
            }
            return failed;
        }
        for (const auto& [t, path] : stills) {
            CGContextRef g = frameAt(b, p, t, W, H);
            const bool ok = saveJpeg(g, path);
            CGContextRelease(g);
            if (!ok) return "can't write " + path;
        }
        return "";
    }
}

std::string cutSheet(const CutPlan& p, const std::vector<double>& at, const std::vector<std::string>& labels, int cols, const std::string& out) {
    @autoreleasepool {
        if (at.empty()) return "nothing to show";
        cols = std::max(1, std::min(cols, int(at.size())));
        const double tw = 480, th = std::round(tw * p.h / p.w), lab = 30, gap = 6;
        const int rows = int((at.size() + size_t(cols) - 1) / size_t(cols));
        const double W = cols * tw + (cols + 1) * gap, H = rows * (th + lab) + (rows + 1) * gap;
        Built b;
        std::string err = build(p, tw, th, b);
        if (!err.empty()) return err;
        CGContextRef g = canvas(size_t(W), size_t(H), false);
        CGContextSetRGBFillColor(g, 0.11, 0.11, 0.12, 1);
        CGContextFillRect(g, CGRectMake(0, 0, W, H));
        CTFontRef font = fontOf(p, false, 16);
        std::vector<CGImageRef> gpuImgs;
        if (!onCpu()) gpuImgs = gpuFrames(b, p, at, tw, th);
        for (size_t i = 0; i < at.size(); ++i) {
            const int c = int(i) % cols, r = int(i) / cols;
            const double x = gap + c * (tw + gap), yTop = gap + r * (th + lab + gap);
            CGImageRef img = nullptr;
            if (i < gpuImgs.size()) {
                img = gpuImgs[i];
            } else {
                CGContextRef f = frameAt(b, p, at[i], tw, th);
                img = CGBitmapContextCreateImage(f);
                CGContextRelease(f);
            }
            // Core Graphics counts from the bottom.
            if (img) CGContextDrawImage(g, CGRectMake(x, H - yTop - th, tw, th), img), CGImageRelease(img);
            if (i < labels.size()) {
                const std::vector<std::u16string> one = splitLines(ns(labels[i]));
                CTLineRef line = lineOf(one.empty() ? std::u16string() : one[0],
                                        font, CGColorGetConstantColor(kCGColorWhite));
                CGContextSetTextMatrix(g, CGAffineTransformIdentity);
                CGContextSetTextPosition(g, x + 4, H - yTop - th - lab + 9);
                CTLineDraw(line, g);
                CFRelease(line);
            }
        }
        CFRelease(font);
        const bool ok = saveJpeg(g, out);
        CGContextRelease(g);
        return ok ? "" : "can't write " + out;
    }
}

std::string cutLuma(const CutPlan& p, const std::vector<double>& at, std::vector<double>& frame, std::vector<double>& shots) {
    @autoreleasepool {
        const double W = 96, H = std::max(2.0, std::round(96.0 * p.h / p.w));
        Built b;
        std::string err = build(p, W, H, b);
        if (!err.empty()) return err;
        for (double t : at) {
            @autoreleasepool {
            CGContextRef g = canvas(size_t(W), size_t(H), true);
            if (CGImageRef img = shotsAt(b, t, W)) CGContextDrawImage(g, CGRectMake(0, 0, W, H), img), CGImageRelease(img);
            shots.push_back(meanLuma(g));
            drawLayers(g, p, t, W, H);
            frame.push_back(meanLuma(g));
            CGContextRelease(g);
            }
        }
        return "";
    }
}

std::string makeProxy(const std::string& src, const std::string& dst, int width) {
    @autoreleasepool {
        AVURLAsset* a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(src)] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetTrack* vt = [a tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!vt) return "no picture the Mac can read";
        const CGSize n = vt.naturalSize;
        // The width of the picture as it shows (turned or not), the file's own sides scaled the same.
        const CGSize o = CGSizeApplyAffineTransform(n, vt.preferredTransform);
        const double k = std::min(1.0, double(width) / std::max(1.0, double(std::fabs(o.width))));
        const int w = std::max(2, int(std::lround(n.width * k / 2) * 2)), h = std::max(2, int(std::lround(n.height * k / 2) * 2));
        NSError* e = nil;
        AVAssetReader* r = [AVAssetReader assetReaderWithAsset:a error:&e];
        AVAssetReaderTrackOutput* out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:vt outputSettings:@{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)}];
        out.alwaysCopiesSampleData = NO;
        if (!r || ![r canAddOutput:out]) return "can't read it";
        [r addOutput:out];
        NSString* part = [ns(dst) stringByAppendingString:@".part.mp4"];
        [NSFileManager.defaultManager createDirectoryAtPath:part.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
        [NSFileManager.defaultManager removeItemAtPath:part error:nil];
        AVAssetWriter* wr = [AVAssetWriter assetWriterWithURL:[NSURL fileURLWithPath:part] fileType:AVFileTypeMPEG4 error:&e];
        const double fps = vt.nominalFrameRate > 0 ? vt.nominalFrameRate : 30;
        AVAssetWriterInput* in = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:@{
            AVVideoCodecKey : AVVideoCodecTypeH264, AVVideoWidthKey : @(w), AVVideoHeightKey : @(h),
            AVVideoScalingModeKey : AVVideoScalingModeResizeAspect,
            AVVideoCompressionPropertiesKey : @{
                // Every frame a keyframe: any frame shows at once when the window or a still asks for it.
                AVVideoMaxKeyFrameIntervalKey : @1, AVVideoAllowFrameReorderingKey : @NO,
                AVVideoAverageBitRateKey : @(std::max(2'000'000.0, double(w) * h * fps * 0.25)),
                AVVideoProfileLevelKey : AVVideoProfileLevelH264HighAutoLevel},
        }];
        in.transform = vt.preferredTransform;
        in.expectsMediaDataInRealTime = NO;
        if (!wr || ![wr canAddInput:in]) return "the Mac can't make an H.264 copy of it";
        [wr addInput:in];
        if (![r startReading] || ![wr startWriting]) return "can't start the copy";
        [wr startSessionAtSourceTime:kCMTimeZero];
        bool ok = true;
        for (;;) {
            @autoreleasepool {
                while (!in.readyForMoreMediaData) [NSThread sleepForTimeInterval:kEncoderWait];
                CMSampleBufferRef sb = [out copyNextSampleBuffer];
                if (!sb) break;
                ok = [in appendSampleBuffer:sb];
                CFRelease(sb);
                if (!ok) break;
            }
        }
        [in markAsFinished];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [wr finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        if (!ok || r.status == AVAssetReaderStatusFailed || wr.status != AVAssetWriterStatusCompleted) {
            [NSFileManager.defaultManager removeItemAtPath:part error:nil];
            return "the copy failed";
        }
        [NSFileManager.defaultManager removeItemAtPath:ns(dst) error:nil];
        return [NSFileManager.defaultManager moveItemAtPath:part toPath:ns(dst) error:nil] ? "" : "can't write " + dst;
    }
}

std::string cutRender(const CutPlan& p, const std::vector<CutSegment>& segs, const std::string& cache, const std::string& out,
                      const std::string& codec, const std::string& audio, int& rendered) {
    @autoreleasepool {
        rendered = 0;
        const double W = p.w, H = p.h, fd = 1.0 / p.fps;
        Built b;
        std::string err = build(p, W, H, b);
        if (!err.empty()) return err;
        [NSFileManager.defaultManager createDirectoryAtPath:ns(cache) withIntermediateDirectories:YES attributes:nil error:nil];
        const bool prores = codec == "prores";
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        std::vector<NSString*> files;
        for (const CutSegment& sg : segs) {
            NSString* file = [ns(cache) stringByAppendingPathComponent:[ns(sg.key + (prores ? "-prores" : "")) stringByAppendingString:@".mov"]];
            const int64_t first = std::llround(sg.from * p.fps), count = std::llround(sg.to * p.fps) - first;
            if (count <= 0) continue;
            files.push_back(file);
            if ([NSFileManager.defaultManager fileExistsAtPath:file]) continue;  // kept from an export before: the same frames
            std::fprintf(stderr, "rendering %.3f-%.3f s (%lld frames)\n", sg.from, sg.to, (long long)count);
            NSError* e = nil;
            AVAssetReader* r = nil;
            AVAssetReaderVideoCompositionOutput* ro = nil;
            if (b.any) {
                r = [AVAssetReader assetReaderWithAsset:b.comp error:&e];
                ro = [AVAssetReaderVideoCompositionOutput assetReaderVideoCompositionOutputWithVideoTracks:[b.comp tracksWithMediaType:AVMediaTypeVideo]
                                                                                             videoSettings:@{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA),
                                                                                                             // On an IOSurface the GPU can use as a texture: Core Image reads the frame where it
                                                                                                             // is instead of uploading a copy of it each frame.
                                                                                                             (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
                                                                                                             (id)kCVPixelBufferMetalCompatibilityKey : @YES}];
                ro.videoComposition = b.vc;
                ro.alwaysCopiesSampleData = NO;
                r.timeRange = CMTimeRangeMake(T(double(first) * fd), T(double(count) * fd));
                [r addOutput:ro];
                if (![r startReading]) return "can't read the shots";
            }
            NSString* part = [file stringByAppendingString:@".part.mov"];
            [NSFileManager.defaultManager removeItemAtPath:part error:nil];
            AVAssetWriter* wr = [AVAssetWriter assetWriterWithURL:[NSURL fileURLWithPath:part] fileType:AVFileTypeQuickTimeMovie error:&e];
            NSDictionary* settings = prores
                ? @{AVVideoCodecKey : AVVideoCodecTypeAppleProRes422, AVVideoWidthKey : @(p.w), AVVideoHeightKey : @(p.h)}
                : @{AVVideoCodecKey : AVVideoCodecTypeH264, AVVideoWidthKey : @(p.w), AVVideoHeightKey : @(p.h),
                    AVVideoCompressionPropertiesKey : @{AVVideoAverageBitRateKey : @(std::max(4'000'000.0, W * H * p.fps * 0.2)),
                                                        AVVideoProfileLevelKey : AVVideoProfileLevelH264HighAutoLevel,
                                                        AVVideoMaxKeyFrameIntervalKey : @(std::max(1L, std::lround(p.fps * 2)))}};
            AVAssetWriterInput* in = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:settings];
            in.expectsMediaDataInRealTime = NO;
            AVAssetWriterInputPixelBufferAdaptor* ad = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:in
                sourcePixelBufferAttributes:@{(id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA), (id)kCVPixelBufferWidthKey : @(p.w),
                                              (id)kCVPixelBufferHeightKey : @(p.h), (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
                                              (id)kCVPixelBufferMetalCompatibilityKey : @YES}];
            if (!wr || ![wr canAddInput:in]) return prores ? "the Mac can't make ProRes at this size" : "the Mac can't make H.264 at this size";
            [wr addInput:in];
            if (![wr startWriting]) return "can't write " + std::string(part.UTF8String);
            [wr startSessionAtSourceTime:kCMTimeZero];
            // Each frame of the stretch: the newest shots' frame at or before its time (black before the first),
            // the layers over it.
            CVPixelBufferRef have = nullptr;
            CMSampleBufferRef next = ro ? [ro copyNextSampleBuffer] : nullptr;
            GpuLayers kept;  // the layers' drawings, rasterized once for the stretch
            std::string failed;
            for (int64_t n = 0; n < count && failed.empty(); ++n) {
                @autoreleasepool {
                    const double t = double(first + n) * fd;
                    while (next && CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(next)) <= t + fd / 2) {
                        if (have) CVPixelBufferRelease(have);
                        have = CVPixelBufferRetain(CMSampleBufferGetImageBuffer(next));
                        CFRelease(next);
                        next = [ro copyNextSampleBuffer];
                    }
                    while (!in.readyForMoreMediaData) [NSThread sleepForTimeInterval:kEncoderWait];
                    CVPixelBufferRef px = nullptr;
                    if (CVPixelBufferPoolCreatePixelBuffer(nullptr, ad.pixelBufferPool, &px) != kCVReturnSuccess || !px) {
                        failed = "the Mac ran out of video memory";
                        break;
                    }
                    if (!onCpu()) {
                        gpuInto(px, gpuFrame(shotsImage(have), p, t, W, H, kept), W, H);
                    } else {
                    CVPixelBufferLockBaseAddress(px, 0);
                    CGContextRef g = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(px), size_t(W), size_t(H), 8, CVPixelBufferGetBytesPerRow(px), space, kBGRA);
                    CGContextSetRGBFillColor(g, 0, 0, 0, 1);
                    CGContextFillRect(g, CGRectMake(0, 0, W, H));
                    if (have) {
                        CVPixelBufferLockBaseAddress(have, kCVPixelBufferLock_ReadOnly);
                        CGContextRef s = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(have), CVPixelBufferGetWidth(have), CVPixelBufferGetHeight(have), 8,
                                                               CVPixelBufferGetBytesPerRow(have), space, kBGRA);
                        CGImageRef img = s ? CGBitmapContextCreateImage(s) : nullptr;
                        if (img) CGContextDrawImage(g, CGRectMake(0, 0, W, H), img), CGImageRelease(img);
                        if (s) CGContextRelease(s);
                        CVPixelBufferUnlockBaseAddress(have, kCVPixelBufferLock_ReadOnly);
                    }
                    drawLayers(g, p, t, W, H);
                    CGContextRelease(g);
                    CVPixelBufferUnlockBaseAddress(px, 0);
                    }
                    if (![ad appendPixelBuffer:px withPresentationTime:CMTimeMultiply(frameLength(p.fps), int32_t(n))]) failed = "the encoder stopped";
                    CVPixelBufferRelease(px);
                }
            }
            if (have) CVPixelBufferRelease(have);
            if (next) CFRelease(next);
            [r cancelReading];
            [in markAsFinished];
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            [wr finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
            dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
            if (!failed.empty() || wr.status != AVAssetWriterStatusCompleted) {
                [NSFileManager.defaultManager removeItemAtPath:part error:nil];
                CGColorSpaceRelease(space);
                return failed.empty() ? "the render failed" : failed;
            }
            [NSFileManager.defaultManager moveItemAtPath:part toPath:file error:nil];
            ++rendered;
        }
        CGColorSpaceRelease(space);

        // Joined as they are (no encoding), with the sound.
        AVMutableComposition* all = [AVMutableComposition composition];
        AVMutableCompositionTrack* vt = [all addMutableTrackWithMediaType:AVMediaTypeVideo preferredTrackID:kCMPersistentTrackID_Invalid];
        CMTime at = kCMTimeZero;
        for (NSString* f : files) {
            AVURLAsset* a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:f] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
            AVAssetTrack* t = [a tracksWithMediaType:AVMediaTypeVideo].firstObject;
            if (!t) return "a kept stretch can't be read: " + std::string(f.lastPathComponent.UTF8String);
            NSError* e = nil;
            if (![vt insertTimeRange:t.timeRange ofTrack:t atTime:at error:&e]) return "can't join the stretches";
            at = CMTimeAdd(at, t.timeRange.duration);
        }
        if (!audio.empty()) {
            AVURLAsset* a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:ns(audio)] options:nil];
            AVAssetTrack* t = [a tracksWithMediaType:AVMediaTypeAudio].firstObject;
            if (!t) return "the sound can't be read";
            AVMutableCompositionTrack* atk = [all addMutableTrackWithMediaType:AVMediaTypeAudio preferredTrackID:kCMPersistentTrackID_Invalid];
            NSError* e = nil;
            [atk insertTimeRange:CMTimeRangeMake(kCMTimeZero, CMTimeMinimum(a.duration, at)) ofTrack:t atTime:kCMTimeZero error:&e];
        }
        NSString* part = [ns(out) stringByAppendingString:@".part.mov"];
        [NSFileManager.defaultManager removeItemAtPath:part error:nil];
        [NSFileManager.defaultManager createDirectoryAtPath:part.stringByDeletingLastPathComponent withIntermediateDirectories:YES attributes:nil error:nil];
        AVAssetExportSession* ex = [AVAssetExportSession exportSessionWithAsset:all presetName:AVAssetExportPresetPassthrough];
        ex.outputURL = [NSURL fileURLWithPath:part];
        ex.outputFileType = AVFileTypeQuickTimeMovie;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [ex exportAsynchronouslyWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        if (ex.status != AVAssetExportSessionStatusCompleted) {
            [NSFileManager.defaultManager removeItemAtPath:part error:nil];
            return "can't write the movie: " + std::string(ex.error.localizedDescription.UTF8String ?: "");
        }
        [NSFileManager.defaultManager removeItemAtPath:ns(out) error:nil];
        return [NSFileManager.defaultManager moveItemAtPath:part toPath:ns(out) error:nil] ? "" : "can't write " + out;
    }
}

// ---- A cut list's own text into a plan (cutList.ts placeShots, cutLength, shapeLines, pathPoints, cutPlan).

namespace {
double r6(double v) { return std::round(v * 1e6) / 1e6; }
bool fileThere(const std::string& f) {
    BOOL dir = NO;
    return [NSFileManager.defaultManager fileExistsAtPath:ns(f) isDirectory:&dir] && !dir;
}
// An SVG path's M L H V C Q Z (absolute or relative) as polylines, curves in 16 steps; empty when it can't be read.
std::vector<CutLine> pathLines(const std::string& d) {
    std::vector<std::string> toks;
    for (size_t i = 0; i < d.size();) {
        const char c = d[i];
        if (std::strchr("MLHVCQZmlhvcqz", c)) { toks.push_back(std::string(1, c)), ++i; continue; }
        if (c == '-' || c == '.' || std::isdigit((unsigned char)c)) {
            size_t j = i + (c == '-' ? 1 : 0);
            bool dot = false;
            while (j < d.size() && (std::isdigit((unsigned char)d[j]) || (d[j] == '.' && !dot))) dot |= d[j] == '.', ++j;
            if (j < d.size() && (d[j] == 'e' || d[j] == 'E')) {
                size_t k = j + 1;
                if (k < d.size() && (d[k] == '-' || d[k] == '+')) ++k;
                if (k < d.size() && std::isdigit((unsigned char)d[k])) { j = k; while (j < d.size() && std::isdigit((unsigned char)d[j])) ++j; }
            }
            toks.push_back(d.substr(i, j - i)), i = j;
            continue;
        }
        ++i;
    }
    std::vector<CutLine> lines;
    size_t i = 0;
    std::string cmd;
    double x = 0, y = 0, sx = 0, sy = 0;
    int cur = -1;
    const auto isCmd = [](const std::string& t) { return t.size() == 1 && std::isalpha((unsigned char)t[0]); };
    const auto numAt = [&](double& v) {
        if (i >= toks.size() || isCmd(toks[i])) return false;
        v = std::atof(toks[i++].c_str());
        return std::isfinite(v);
    };
    while (i < toks.size()) {
        if (isCmd(toks[i])) cmd = toks[i++];
        else if (cmd.empty()) return {};
        const bool rel = std::islower((unsigned char)cmd[0]);
        const char C = char(std::toupper((unsigned char)cmd[0]));
        const double ox = rel ? x : 0, oy = rel ? y : 0;
        double a = 0, b = 0;
        if (C == 'Z') {
            if (cur >= 0) lines[size_t(cur)].closed = true, x = sx, y = sy, cur = -1;
            cmd.clear();
            continue;
        }
        if (C == 'M') {
            if (!numAt(a) || !numAt(b)) return {};
            x = ox + a, y = oy + b, sx = x, sy = y;
            lines.push_back({{x, y}, false}), cur = int(lines.size()) - 1;
            cmd = rel ? "l" : "L";
            continue;
        }
        if (cur < 0) lines.push_back({{x, y}, false}), cur = int(lines.size()) - 1;
        std::vector<double>& pts = lines[size_t(cur)].pts;
        if (C == 'L') { if (!numAt(a) || !numAt(b)) return {}; x = ox + a, y = oy + b, pts.insert(pts.end(), {x, y}); }
        else if (C == 'H') { if (!numAt(a)) return {}; x = ox + a, pts.insert(pts.end(), {x, y}); }
        else if (C == 'V') { if (!numAt(b)) return {}; y = oy + b, pts.insert(pts.end(), {x, y}); }
        else if (C == 'C' || C == 'Q') {
            double ps[4] = {0, 0, 0, 0}, ex = 0, ey = 0;
            const int n = C == 'C' ? 4 : 2;
            for (int k = 0; k < n; ++k) { if (!numAt(ps[k])) return {}; ps[k] += k % 2 ? oy : ox; }
            if (!numAt(ex) || !numAt(ey)) return {};
            ex += ox, ey += oy;
            for (int st = 1; st <= 16; ++st) {
                const double u = st / 16.0, v = 1 - u;
                if (C == 'C') pts.insert(pts.end(), {v * v * v * x + 3 * v * v * u * ps[0] + 3 * v * u * u * ps[2] + u * u * u * ex,
                                                     v * v * v * y + 3 * v * v * u * ps[1] + 3 * v * u * u * ps[3] + u * u * u * ey});
                else pts.insert(pts.end(), {v * v * x + 2 * v * u * ps[0] + u * u * ex, v * v * y + 2 * v * u * ps[1] + u * u * ey});
            }
            x = ex, y = ey;
        } else return {};
        if (lines.size() > 500) return {};
    }
    return lines;
}
}  // namespace

std::string cutListPlan(const std::string& list, const std::string& picture, const std::string& fonts, bool proxies, std::string& out) {
    const json c = json::parse(list, nullptr, false);
    if (c.is_discarded() || !c.is_object()) return "the cut list isn't JSON";
    const double W = num(c, "w", 1920), H = num(c, "h", 1080);
    const auto plain = [](const std::string& n) { return !n.empty() && n.find('/') == std::string::npos && n.find('\\') == std::string::npos && n != "." && n != ".."; };
    const auto shotFile = [&](const std::string& n) {
        if (!plain(n)) return std::string();
        if (proxies) {
            const size_t dot = n.rfind('.');
            const std::string px = picture + "/Proxies/" + (dot == std::string::npos ? n : n.substr(0, dot)) + ".mp4";
            if (fileThere(px)) return px;
        }
        return picture + "/" + n;
    };
    // placeShots
    struct Placed { int i; const json* s; double start, end, srcIn, speed, xf; };
    std::vector<Placed> placed;
    double end = 0;
    const json shots = c.contains("shots") && c["shots"].is_array() ? c["shots"] : json::array();
    for (size_t i = 0; i < shots.size(); ++i) {
        const json& s = shots[i];
        if (!s.is_object()) return "shot " + std::to_string(i + 1) + " isn't an object";
        const double speed = num(s, "speed", 1), in = num(s, "in", 0), outT = num(s, "out", 0), len = (outT - in) / speed;
        const Placed* prev = placed.empty() ? nullptr : &placed.back();
        const double xf = i == 0 || !prev ? 0 : std::min({num(s, "xf", 0), len / 2, (prev->end - prev->start) / 2});
        const bool at = s.contains("at") && s["at"].is_number();
        const double start = r6(at ? s["at"].get<double>() : std::max(0.0, end - xf));
        placed.push_back({int(i), &s, start, r6(start + len), in, speed, at && start >= end ? 0 : xf});
        end = std::max(end, placed.back().end);
    }
    std::stable_sort(placed.begin(), placed.end(), [](const Placed& a, const Placed& b) { return a.start < b.start || (a.start == b.start && a.i < b.i); });
    double dur = 0;
    for (const Placed& p : placed) dur = std::max(dur, p.end);
    const json layers = c.contains("layers") && c["layers"].is_array() ? c["layers"] : json::array();
    for (const json& l : layers) dur = std::max(dur, num(l, "to", 0));
    json plan = {{"w", W}, {"h", H}, {"fps", num(c, "fps", 25)}, {"dur", r6(dur)}};
    // Inter as the web shipped it (.ttf), or as the native app bundles it (Medium as .otf).
    const auto font = [&](const char* name) {
        for (const char* ext : {".ttf", ".otf"})
            if (!fonts.empty() && fileThere(fonts + "/" + name + ext)) return fonts + "/" + name + ext;
        return std::string();
    };
    if (const std::string medium = font("Inter-Medium"); !medium.empty()) {
        plan["font"] = medium;
        if (const std::string regular = font("Inter-Regular"); !regular.empty()) plan["fontRegular"] = regular;
    }
    json ps = json::array();
    for (const Placed& p : placed) {
        const json& s = *p.s;
        json o = {{"path", shotFile(str(s, "src"))}, {"start", p.start}, {"end", p.end}, {"srcIn", p.srcIn}, {"speed", p.speed}, {"xf", p.xf},
                  {"fit", str(s, "fit", "fill")}};
        o["zoom"] = s.contains("zoom") && s["zoom"].is_array() && s["zoom"].size() == 2 ? s["zoom"] : json::array({1, 1});
        if (o["path"].get<std::string>().empty()) return "shot " + std::to_string(p.i + 1) + "'s src isn't a file name in Picture";
        ps.push_back(o);
    }
    plan["shots"] = ps;
    json ls = json::array();
    for (const json& l0 : layers) {
        json l = l0;
        const std::string kind = str(l, "kind", "text");
        if (kind == "image") l["path"] = picture + "/" + str(l, "src");
        if (kind == "shape") {
            const std::string shape = str(l, "shape");
            const double w = num(l, "w", 0), h = num(l, "h", 0);
            std::vector<CutLine> lines;
            if (shape == "line") lines.push_back({{0, 0, w, h}, false});
            else if (shape == "ellipse") {
                CutLine e{{}, true};
                for (int st = 0; st < 96; ++st) {
                    const double a = st / 96.0 * 2 * M_PI - M_PI / 2;
                    e.pts.insert(e.pts.end(), {std::cos(a) * w / 2, std::sin(a) * h / 2});
                }
                lines.push_back(e);
            } else if (shape == "rect") lines.push_back({{-w / 2, -h / 2, w / 2, -h / 2, w / 2, h / 2, -w / 2, h / 2}, true});
            else lines = pathLines(str(l, "d"));
            json lj = json::array();
            for (const CutLine& q : lines) lj.push_back({{"pts", q.pts}, {"closed", q.closed}});
            l["lines"] = lj;  // in parts of the frame (shapeLines(l, 1, 1))
        }
        if (l.contains("fx") && l["fx"].is_array())
            for (json& f : l["fx"])
                if (f.is_object() && f.contains("file") && f["file"].is_string()) f["path"] = picture + "/" + f["file"].get<std::string>();
        ls.push_back(l);
    }
    plan["layers"] = ls;
    plan["env"] = c.contains("env") && c["env"].is_object() ? c["env"] : json::object();
    out = plan.dump();
    return "";
}

// ---- Live: a cut list played in a native window (CutRender.h CutLive).

struct CutLive::Impl {
    std::mutex m;
    CutPlan plan;
    bool hasPlan = false;
    std::string shotsKey;  // the shots as text: the composition is built again only when they change
    int W = 0, H = 0;      // the size frames are given at
    int bW = 0, bH = 0;    // the size the composition is drawn at (0: to build); behind W×H while the size is changing
    double sizedAt = 0;    // when W×H last changed (host seconds)
    Built built;
    AVPlayer* player = nil;
    AVPlayerItem* item = nil;
    AVPlayerItemVideoOutput* out = nil;
    CVPixelBufferRef shots = nullptr;  // the newest frame of the shots
    double shotsAt = -1, seekTo = -1;  // its time; the place a seek is going to
    double seekedAt = -1e9;            // when the last seek to catch up began (host seconds)
    CVPixelBufferPoolRef pool = nullptr;
    int poolW = 0, poolH = 0;
    bool poolYcc = false;
    VTPixelTransferSessionRef xfer = nullptr;
    CVPixelBufferPoolRef bgraPool = nullptr;  // for a ycc frame: drawn in BGRA first
    int late = 0, asked = 0;
    GpuLayers kept;  // the layers' drawings on the GPU, rasterized once
    // The frame given last, with its time and which shots' frame it drew: asked again for the same (stopped, or a
    // display faster than the clock moves) it is given again, nothing is composited.
    CVPixelBufferRef last = nullptr;
    double lastT = 0;
    bool lastOn = false;  // a layer was showing at lastT
    uint64_t shotsGen = 0, lastGen = 0;  // counts the shots' frames taken or dropped

    // Whether any layer shows at `t`: only the in and out times, as drawLayers and gpuFrame test them. Every kind of
    // change over time (keys, follows, grade, blur, vignette, adjust layers) lives inside a layer, so with none
    // showing the output is the shots' frame alone, whatever `t` is.
    bool anyLayerAt(double t) const {
        for (const CutLayer& l : plan.layers)
            if (!(t < l.from || t >= l.to)) return true;
        return false;
    }

    void dropShots() {
        if (shots) CVPixelBufferRelease(shots);
        shots = nullptr;
        shotsAt = -1;
        ++shotsGen;
    }
    void dropLast() {
        if (last) CVPixelBufferRelease(last);
        last = nullptr;
    }
    // `px` (+1, the caller's) is also kept as the frame given last.
    CVPixelBufferRef given(CVPixelBufferRef px, double t) {
        dropLast();
        if (px) last = CVPixelBufferRetain(px), lastT = t, lastGen = shotsGen, lastOn = anyLayerAt(t);
        return px;
    }
    void dropPools() {
        if (pool) CVPixelBufferPoolRelease(pool);
        if (bgraPool) CVPixelBufferPoolRelease(bgraPool);
        pool = bgraPool = nullptr;
        poolW = poolH = 0;
        dropLast();  // another size or format: drawn again
    }
    ~Impl() {
        [player pause];
        dropShots();
        dropPools();
        if (xfer) VTPixelTransferSessionInvalidate(xfer), CFRelease(xfer);
    }

    static CVPixelBufferPoolRef makePool(int w, int h, OSType format) {
        NSDictionary* attrs = @{(id)kCVPixelBufferPixelFormatTypeKey : @(format), (id)kCVPixelBufferWidthKey : @(w),
                                (id)kCVPixelBufferHeightKey : @(h), (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
                                (id)kCVPixelBufferMetalCompatibilityKey : @YES, (id)kCVPixelBufferCGBitmapContextCompatibilityKey : @YES};
        CVPixelBufferPoolRef p = nullptr;
        CVPixelBufferPoolCreate(nullptr, nullptr, (__bridge CFDictionaryRef)attrs, &p);
        return p;
    }

    // The composition at W×H in a player whose frames come out as BGRA pixel buffers.
    std::string rebuild() {
        dropShots();
        [player pause];
        player = nil, item = nil, out = nil;
        built = Built{};
        if (const std::string err = build(plan, bW, bH, built); !err.empty()) return err;
        if (!built.any) return "";
        item = [AVPlayerItem playerItemWithAsset:built.comp];
        item.videoComposition = built.vc;
        out = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:@{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA), (id)kCVPixelBufferIOSurfacePropertiesKey : @{},
            (id)kCVPixelBufferMetalCompatibilityKey : @YES}];
        [item addOutput:out];
        player = [AVPlayer playerWithPlayerItem:item];
        player.muted = YES;  // the engine plays the sound
        player.automaticallyWaitsToMinimizeStalling = NO;
        player.actionAtItemEnd = AVPlayerActionAtItemEndPause;
        seekTo = -1;
        return "";
    }

    void seek(double t, double tol) {
        seekTo = t;
        const CMTime z = T(tol);
        [player seekToTime:T(t) toleranceBefore:z toleranceAfter:z];
    }

    // Keeps the player with the caller's clock and takes its newest frame for `t`.
    void follow(double t, bool playing) {
        if (!player) return;
        const double fd = 1.0 / std::max(1.0, plan.fps), at = CMTimeGetSeconds(player.currentTime);
        if (playing) {
            if (player.rate == 0) {
                seek(t, 0);
                player.rate = 1;
            } else if (std::fabs(at - t) > 2 * fd && CACurrentMediaTime() - seekedAt > 0.25) {
                // Drifted (a jump, a loop, a slow start): ahead a little, as the seek takes a moment while the clock
                // runs on, and not again for a quarter second so a slow seek isn't started over and over.
                seekedAt = CACurrentMediaTime();
                seek(t + 0.05, fd);
            }
        } else {
            if (player.rate != 0) player.rate = 0;
            if (std::fabs(seekTo - t) > fd / 2 && std::fabs(shotsAt - t) > fd / 2) seek(t, 0);
        }
        const CMTime it = T(t);
        if ([out hasNewPixelBufferForItemTime:it]) {
            CMTime shown = kCMTimeInvalid;
            if (CVPixelBufferRef px = [out copyPixelBufferForItemTime:it itemTimeForDisplay:&shown]) {
                dropShots();
                shots = px;
                shotsAt = CMTIME_IS_VALID(shown) ? CMTimeGetSeconds(shown) : t;
            }
        }
        ++asked;
        if (playing && (shotsAt < 0 || t - shotsAt > 1.5 * fd)) ++late;
    }

    // The shots and the layers at `t`, composited on the GPU into a new buffer from the pool (BGRA or 4:2:0).
    CVPixelBufferRef drawGpu(double t, CVPixelBufferPoolRef from) {
        CVPixelBufferRef px = nullptr;
        if (!from || CVPixelBufferPoolCreatePixelBuffer(nullptr, from, &px) != kCVReturnSuccess || !px) return nullptr;
        @autoreleasepool {
            gpuInto(px, gpuFrame(shotsImage(shots), plan, t, W, H, kept), W, H, cutP3.load(std::memory_order_relaxed));
        }
        return px;
    }

    // The shots and the layers at `t` into a new BGRA buffer from the pool, on the CPU (TOGEDA_CUT_CPU).
    CVPixelBufferRef draw(double t, CVPixelBufferPoolRef from) {
        CVPixelBufferRef px = nullptr;
        if (!from || CVPixelBufferPoolCreatePixelBuffer(nullptr, from, &px) != kCVReturnSuccess || !px) return nullptr;
        CVPixelBufferLockBaseAddress(px, 0);
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef g = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(px), size_t(W), size_t(H), 8, CVPixelBufferGetBytesPerRow(px), space, kBGRA);
        if (g) {
            const bool same = shots && int(CVPixelBufferGetWidth(shots)) == W && int(CVPixelBufferGetHeight(shots)) == H &&
                              CVPixelBufferGetPixelFormatType(shots) == kCVPixelFormatType_32BGRA;
            if (same) {
                // The shots' frame is already W×H BGRA: copied row by row (a CGImage draw of it cost ~10 ms at 1080p).
                CVPixelBufferLockBaseAddress(shots, kCVPixelBufferLock_ReadOnly);
                const uint8_t* from = static_cast<const uint8_t*>(CVPixelBufferGetBaseAddress(shots));
                uint8_t* to = static_cast<uint8_t*>(CVPixelBufferGetBaseAddress(px));
                const size_t a = CVPixelBufferGetBytesPerRow(shots), b = CVPixelBufferGetBytesPerRow(px), row = size_t(W) * 4;
                if (a == b) std::memcpy(to, from, a * size_t(H));
                else for (int y = 0; y < H; ++y) std::memcpy(to + size_t(y) * b, from + size_t(y) * a, row);
                CVPixelBufferUnlockBaseAddress(shots, kCVPixelBufferLock_ReadOnly);
            } else {
                CGContextSetRGBFillColor(g, 0, 0, 0, 1);
                CGContextFillRect(g, CGRectMake(0, 0, W, H));
            }
            if (shots && !same) {
                CVPixelBufferLockBaseAddress(shots, kCVPixelBufferLock_ReadOnly);
                CGContextRef s = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(shots), CVPixelBufferGetWidth(shots), CVPixelBufferGetHeight(shots), 8,
                                                       CVPixelBufferGetBytesPerRow(shots), space, kBGRA);
                CGImageRef img = s ? CGBitmapContextCreateImage(s) : nullptr;
                if (img) CGContextDrawImage(g, CGRectMake(0, 0, W, H), img), CGImageRelease(img);
                if (s) CGContextRelease(s);
                CVPixelBufferUnlockBaseAddress(shots, kCVPixelBufferLock_ReadOnly);
            }
            @autoreleasepool {
                drawLayers(g, plan, t, W, H);
            }
            CGContextRelease(g);
        }
        CGColorSpaceRelease(space);
        CVPixelBufferUnlockBaseAddress(px, 0);
        return px;
    }
};

namespace {
std::string shotsText(const CutPlan& p) {
    std::ostringstream o;
    o.precision(9);
    for (const CutShot& s : p.shots)
        o << s.path << '|' << s.start << '|' << s.end << '|' << s.srcIn << '|' << s.speed << '|' << s.xf << '|' << s.zoom0 << '|' << s.zoom1 << '|' << s.fit << ';';
    o << p.dur << '|' << p.fps;
    return o.str();
}
}  // namespace

CutLive::CutLive() : d_(new Impl) {}
CutLive::~CutLive() { delete d_; }

std::string CutLive::setPlan(const std::string& json) {
    CutPlan p;
    if (const std::string err = readCutPlan(json, p); !err.empty()) return err;
    std::lock_guard<std::mutex> lock(d_->m);
    const std::string key = shotsText(p);
    const bool same = d_->hasPlan && key == d_->shotsKey && p.w == d_->plan.w && p.h == d_->plan.h;
    d_->plan = std::move(p);
    d_->hasPlan = true;
    d_->kept.clear();  // kept by layer index: a new plan draws them again
    d_->dropLast();
    d_->late = d_->asked = 0;
    if (same) return "";
    d_->shotsKey = key;
    d_->bW = 0;  // built at the next frame's size
    return "";
}

std::string CutLive::setList(const std::string& list, const std::string& picture, const std::string& fonts) {
    std::string plan;
    if (const std::string err = cutListPlan(list, picture, fonts, true, plan); !err.empty()) return err;
    return setPlan(plan);
}

std::string CutLive::setVideo(const std::string& path) {
    @autoreleasepool {
        // Its proxy (Picture/Proxies/<stem>.mp4, as cut lists play) when there is one.
        NSString* file = ns(path);
        NSString* proxy = [[file.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"Proxies"]
            stringByAppendingPathComponent:[file.lastPathComponent.stringByDeletingPathExtension stringByAppendingPathExtension:@"mp4"]];
        AVURLAsset* a = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:file] options:@{AVURLAssetPreferPreciseDurationAndTimingKey : @YES}];
        AVAssetTrack* v = [a tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!v) return "the picture has no video the Mac can read";
        const CGSize turned = CGRectApplyAffineTransform(CGRectMake(0, 0, v.naturalSize.width, v.naturalSize.height), v.preferredTransform).size;
        const int w = std::max(2, int(std::lround(std::fabs(turned.width)))), h = std::max(2, int(std::lround(std::fabs(turned.height))));
        const double dur = CMTimeGetSeconds(a.duration), fps = v.nominalFrameRate > 0 ? v.nominalFrameRate : 25;
        if (!(dur > 0)) return "the picture has no length";
        // One shot: the whole file at its own size, rate and length, no layers.
        json shot = json::object();
        shot["path"] = fileThere(proxy.UTF8String) ? std::string(proxy.UTF8String) : path;
        shot["start"] = 0, shot["end"] = dur, shot["srcIn"] = 0, shot["speed"] = 1, shot["fit"] = "fit";
        json j = json::object();
        j["w"] = w, j["h"] = h, j["fps"] = fps, j["dur"] = dur;
        j["shots"] = json::array({shot});
        j["layers"] = json::array();
        return setPlan(j.dump());
    }
}

void* CutLive::frame(double t, bool playing, int w, int h, bool ycc) {
    std::lock_guard<std::mutex> lock(d_->m);
    Impl& d = *d_;
    if (!d.hasPlan || w < 2 || h < 2) return nullptr;
    // The plan's shape fitted in w×h, even sides (4:2:0 needs them). At most 4K on the GPU; on the CPU at most
    // 1080p (bigger windows scale it up), as Core Graphics' grade and vignette at 4K took 60 ms.
    const bool cpu = onCpu();
    const double cw = cpu ? 1920 : 3840, ch = cpu ? 1080 : 2160;
    const double k = std::min({double(w) / d.plan.w, double(h) / d.plan.h, cw / d.plan.w, ch / d.plan.h});
    const int W = std::max(2, int(std::lround(d.plan.w * k / 2)) * 2), H = std::max(2, int(std::lround(d.plan.h * k / 2)) * 2);
    const double now = CACurrentMediaTime();
    if (W != d.W || H != d.H) {
        d.W = W, d.H = H;
        d.dropPools();
        d.kept.clear();
        d.sizedAt = now;
    }
    // The shots' composition and player at this size: at once for new shots, but after a change of size only when
    // it has held a quarter second. A window being dragged asks for a new size every frame, and a new composition,
    // player and decoders for each took far longer than a frame; meanwhile the shots' frames at the size before
    // are scaled as they are drawn.
    if (d.bW == 0 || ((d.bW != W || d.bH != H) && now - d.sizedAt >= 0.25)) {
        d.bW = W, d.bH = H;
        if (!d.rebuild().empty()) d.player = nil, d.out = nil;  // drawn without shots: the layers still show
    }
    if (d.poolW != W || d.poolH != H || d.poolYcc != ycc) {
        d.dropPools();
        d.poolW = W, d.poolH = H, d.poolYcc = ycc;
        if (cpu) d.bgraPool = Impl::makePool(W, H, kCVPixelFormatType_32BGRA);
        if (ycc || !cpu) d.pool = Impl::makePool(W, H, ycc ? kCVPixelFormatType_420YpCbCr8BiPlanarFullRange : kCVPixelFormatType_32BGRA);
    }
    @autoreleasepool {
        d.follow(t, playing);
    }
    // A plain picture with nothing on it, already the size asked for: the decoded frame itself, no copy. (Not for a
    // cut list between its titles: a decoded frame and a composited one may differ a shade in color, which would
    // show as a step where a title starts.)
    // In Display P3 (cutP3) the decoded frame is sRGB, so it goes through the GPU's conversion below instead.
    if (!ycc && !cutP3.load(std::memory_order_relaxed) && d.shots && d.plan.layers.empty() && int(CVPixelBufferGetWidth(d.shots)) == W && int(CVPixelBufferGetHeight(d.shots)) == H &&
        CVPixelBufferGetPixelFormatType(d.shots) == kCVPixelFormatType_32BGRA)
        return CVPixelBufferRetain(d.shots);
    // The same time and the same shots' frame as the frame given last (the plan, the size and the format too, or it
    // was dropped): that frame again. A frame is only its plan at `t` over the shots' frame. With no layer showing
    // then or now the time doesn't matter either: playing, `t` moves on every call but the shots' frame only at the
    // picture's rate, and the composited frame (not the decoded one: its color differs a shade) is given again.
    if (d.last && d.shotsGen == d.lastGen && (t == d.lastT || (!d.lastOn && !d.anyLayerAt(t)))) return CVPixelBufferRetain(d.last);
    if (!cpu) return d.given(d.drawGpu(t, d.pool), t);
    CVPixelBufferRef bgra = d.draw(t, d.bgraPool);
    if (!ycc || !bgra) return d.given(bgra, t);
    if (!d.xfer && VTPixelTransferSessionCreate(nullptr, &d.xfer) != noErr) d.xfer = nullptr;
    CVPixelBufferRef yuv = nullptr;
    if (d.xfer && d.pool && CVPixelBufferPoolCreatePixelBuffer(nullptr, d.pool, &yuv) == kCVReturnSuccess && yuv &&
        VTPixelTransferSessionTransferImage(d.xfer, bgra, yuv) == noErr) {
        CVPixelBufferRelease(bgra);
        return d.given(yuv, t);
    }
    if (yuv) CVPixelBufferRelease(yuv);
    return d.given(bgra, t);  // the converter failed: BGRA it is
}

bool CutLive::shownAt(double t) const {
    std::lock_guard<std::mutex> lock(d_->m);
    if (!d_->player) return true;
    return d_->shotsAt >= 0 && std::fabs(d_->shotsAt - t) <= 0.5 / std::max(1.0, d_->plan.fps);
}

void CutLive::lateness(int& late, int& asked) const {
    std::lock_guard<std::mutex> lock(d_->m);
    late = d_->late, asked = d_->asked;
}

}  // namespace bridge

extern "C" {
void* togeda_engine_cut_open(void) { return new bridge::CutLive(); }
int togeda_engine_cut_plan(void* cut, const char* json, char* err, unsigned long len) {
    if (!cut || !json) return 1;
    const std::string e = static_cast<bridge::CutLive*>(cut)->setPlan(json);
    if (e.empty()) return 0;
    if (err && len) std::snprintf(err, len, "%s", e.c_str());
    return 1;
}
int togeda_engine_cut_list(void* cut, const char* list, const char* picture, const char* fonts, char* err, unsigned long len) {
    if (!cut || !list || !picture) return 1;
    const std::string e = static_cast<bridge::CutLive*>(cut)->setList(list, picture, fonts ? fonts : "");
    if (e.empty()) return 0;
    if (err && len) std::snprintf(err, len, "%s", e.c_str());
    return 1;
}
int togeda_engine_cut_video(void* cut, const char* path, char* err, unsigned long len) {
    if (!cut || !path) return 1;
    const std::string e = static_cast<bridge::CutLive*>(cut)->setVideo(path);
    if (e.empty()) return 0;
    if (err && len) std::snprintf(err, len, "%s", e.c_str());
    return 1;
}
void* togeda_engine_cut_frame(void* cut, double t, int playing, int w, int h, int ycc) {
    return cut ? static_cast<bridge::CutLive*>(cut)->frame(t, playing != 0, w, h, ycc != 0) : nullptr;
}
int togeda_engine_cut_rgba(void* cut, double t, int playing, int w, int h, unsigned char* out, unsigned long cap, int* ow, int* oh) {
    if (!cut || !out || !ow || !oh) return 1;
    auto pb = static_cast<CVPixelBufferRef>(static_cast<bridge::CutLive*>(cut)->frame(t, playing != 0, w, h, false));
    if (!pb) return 1;
    const int fw = int(CVPixelBufferGetWidth(pb)), fh = int(CVPixelBufferGetHeight(pb));
    *ow = fw, *oh = fh;
    int rc = 0;
    if (CVPixelBufferGetPixelFormatType(pb) != kCVPixelFormatType_32BGRA) rc = 1;
    else if (uint64_t(fw) * uint64_t(fh) * 4 > cap) rc = 2;
    else if (CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) rc = 1;
    else {
        const auto* base = static_cast<const uint8_t*>(CVPixelBufferGetBaseAddress(pb));
        const size_t row = CVPixelBufferGetBytesPerRow(pb);
        for (int y = 0; y < fh; ++y) {
            const uint8_t* s = base + size_t(y) * row;
            uint8_t* d = out + size_t(y) * size_t(fw) * 4;
            for (int x = 0; x < fw; ++x, s += 4, d += 4) d[0] = s[2], d[1] = s[1], d[2] = s[0], d[3] = s[3];
        }
        CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
    }
    CVPixelBufferRelease(pb);
    return rc;
}
void togeda_engine_cut_close(void* cut) { delete static_cast<bridge::CutLive*>(cut); }
void togeda_engine_cut_display_p3(int on) { bridge::cutP3.store(on != 0, std::memory_order_relaxed); }
}
