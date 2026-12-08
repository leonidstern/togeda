// User devices (DeviceHost.h, issue #631 DEV-2, DEV-3, DEV-5).
#include "DeviceHost.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <sstream>
#include <vector>

#include "daw/rt.h"
#if defined(__x86_64__) || defined(_M_X64)
#include <xmmintrin.h>
#endif
#include "Protocol.h"

namespace bridge {

// Constants the audio thread reads, at namespace scope: a function marked DAW_NONBLOCKING may hold no static locals.
static constexpr std::array<double, 2> kNoBlock{0.0, 0.0};  // a modulator has no output block (maybe no blocks)
// The frequency shifter's two allpass chains 90 degrees apart (Olli Niemitalo's coefficients).
static constexpr double kShiftA[4] = {0.6923878, 0.9360654322959, 0.9882295226860, 0.9987488452737};
static constexpr double kShiftB[4] = {0.4021921162426, 0.8561710882420, 0.9722909545651, 0.9952884791278};

// A sample line's audio (base64), decoded here so togeda-render needs nothing more than this file.
static bool unbase64(const std::string& s, std::vector<uint8_t>& out) {
    out.clear();
    out.reserve(s.size() / 4 * 3);
    uint32_t acc = 0;
    int bits = 0;
    for (char ch : s) {
        int v;
        if (ch >= 'A' && ch <= 'Z') v = ch - 'A';
        else if (ch >= 'a' && ch <= 'z') v = ch - 'a' + 26;
        else if (ch >= '0' && ch <= '9') v = ch - '0' + 52;
        else if (ch == '+') v = 62;
        else if (ch == '/') v = 63;
        else if (ch == '=') break;
        else return false;
        acc = (acc << 6) | uint32_t(v);
        bits += 6;
        if (bits >= 8) { bits -= 8; out.push_back(uint8_t(acc >> bits)); acc &= (1u << bits) - 1; }
    }
    return true;
}

namespace {

constexpr int kMaxRepeats = 64, kRuleNotes = 256, kMaxStates = 16;  // a MIDI device's rule's repeats; notes of one played note in all
constexpr int kRuleHold = 1, kRuleRelease = 2;       // a rule's flags (NodeDesc::sub)
constexpr int kMaxParams = 32, kMaxChoices = 64, kMaxNodes = 64, kMaxSlots = 9, kMaxTokens = 256, kStack = 32, kMaxVoices = 16;
constexpr double kOutLimit = 4.0;  // +12 dBFS: a device never plays louder
// The most a device's buffers (delays, combs, allpasses, records, plucks, every voice) may take, counted at 48 kHz
// (crates/device MAX_MEMORY): taken when it loads, never while it plays. At 96 kHz they take twice this.
constexpr double kMaxMemory = 64e6, kMaxDelayMs = 20000, kMaxRecordSeconds = 120;
constexpr double kPi = 3.14159265358979323846;

enum Kind : uint8_t { kGain, kMix, kPan, kFilter, kDelay, kAllpass, kComb, kLfo, kEnv, kFollower, kSaturate, kCompress, kSh, kSlew, kNoise, kOsc, kRule, kArp,
                     kFm, kPluck, kImpulse, kResonator, kSample, kGrain, kWavetable,
                     kMorph, kUnison, kHarmonia, kRingmod, kFreqshift, kCrush, kStages, kChaos, kTable, kRecord, kHistory, kCounter, kSeq, kKinds };
struct KindInfo { const char* name; int inputs; };
constexpr KindInfo kKindInfo[kKinds] = {
    {"gain", 2}, {"mix", 2}, {"pan", 2}, {"filter", 4}, {"delay", 3}, {"allpass", 3}, {"comb", 4},
    {"lfo", 3}, {"env", 5}, {"follower", 3}, {"saturate", 2}, {"compress", 7}, {"sh", 2}, {"slew", 2}, {"noise", 0}, {"osc", 5}, {"rule", 5}, {"arp", 3},
    {"fm", 4}, {"pluck", 4}, {"impulse", 2}, {"resonator", 3}, {"sample", 4}, {"grain", 6}, {"wavetable", 3},
    {"morph", 4}, {"unison", 4}, {"harmonia", 5}, {"ringmod", 3}, {"freqshift", 3}, {"crush", 4}, {"stages", 9}, {"chaos", 2}, {"table", 2}, {"record", 4}, {"history", 1}, {"counter", 3}, {"seq", 6},
};
// Blocks that give out what they took before: the others may read them in a loop (feedback).
bool late(int k) { return k == kDelay || k == kHistory; }
bool hasShape(int k) { return k == kOsc || k == kUnison || k == kHarmonia; }
bool playsSample(int k) { return k == kSample || k == kGrain || k == kWavetable; }
constexpr int kGrains = 16, kTableCycle = 2048;

enum Op : uint8_t {
    oConst, oParam, oNode, oIn, oSide, oSr, oBeat, oInL, oInR, oChan, oBpm, oNote, oFreq, oVel, oGate, oPress, oSlide, oVoice, oVoices, oK, oRand, oStep, oState, oMade,  // push (oStep: a MIDI device's seq or arp step; oState its
    // state t.i; oMade the note a rule just made, in its sets)
    oCached,  // push: a part of the expr that reads only knobs, numbers, sr and bpm, worked out once a block (Program::pre)
    oNeg, oNot, oSin, oCos, oTan, oTanh, oExp, oLog, oLog2, oSqrt, oAbs, oFloor, oCeil, oFract,  // one in
    oDb, oToDb, oMtof, oFtom, oSign, oCc, oTab,  // oTab: a table's value at an index (t.i the table; MIDI devices)
    oAdd, oSub, oMul, oDiv, oMod, oPow, oLt, oGt, oLe, oGe, oEq, oNe, oAnd, oOr, oMin, oMax,      // two in
    oClamp, oSel,                                                                                // three in
};
struct Tok { Op op; uint16_t i = 0; double k = 0; };
using Expr = std::vector<Tok>;

struct NamedOp { const char* name; Op op; };
constexpr NamedOp kNamed[] = {
    {"neg", oNeg}, {"not", oNot}, {"sin", oSin}, {"cos", oCos}, {"tan", oTan}, {"tanh", oTanh}, {"exp", oExp},
    {"log", oLog}, {"log2", oLog2}, {"sqrt", oSqrt}, {"abs", oAbs}, {"floor", oFloor}, {"ceil", oCeil},
    {"fract", oFract}, {"db", oDb}, {"todb", oToDb}, {"mtof", oMtof}, {"ftom", oFtom}, {"sign", oSign}, {"cc", oCc},
    {"+", oAdd}, {"-", oSub}, {"*", oMul}, {"/", oDiv}, {"%", oMod}, {"^", oPow}, {"pow", oPow}, {"<", oLt},
    {">", oGt}, {"<=", oLe}, {">=", oGe}, {"==", oEq}, {"!=", oNe}, {"and", oAnd}, {"or", oOr}, {"min", oMin},
    {"max", oMax}, {"clamp", oClamp}, {"sel", oSel},
};
int arity(Op o) { return o <= oCached ? 0 : o <= oTab ? 1 : o <= oMax ? 2 : 3; }

struct ParamDesc {
    std::string id, label, unit;
    double min = 0, max = 1, def = 0;
    bool log = false;
    int steps = 0;
    bool button = false;  // a momentary button: 1 while held, read On or Off
    std::vector<std::string> choices;
    double plain(double n) const {
        n = std::clamp(n, 0.0, 1.0);
        double v = log ? min * std::pow(max / min, n) : min + n * (max - min);
        if (steps > 1) { const double s = (max - min) / (steps - 1); v = min + std::round((v - min) / s) * s; }
        return v;
    }
    double norm(double v) const {
        if (max <= min) return 0;
        v = std::clamp(v, min, max);
        return log ? std::log(v / min) / std::log(max / min) : (v - min) / (max - min);
    }
    std::string text(double v) const {
        if (!choices.empty()) {
            const size_t i = size_t(std::clamp(std::lround(v), 0L, long(choices.size()) - 1));
            return choices[i];
        }
        if (button) return v >= 0.5 ? "On" : "Off";
        char b[48];
        const double a = std::fabs(v);
        std::snprintf(b, sizeof b, a >= 100 || steps > 1 ? "%.0f" : a >= 10 ? "%.1f" : "%.2f", v);
        return unit.empty() ? std::string(b) : std::string(b) + " " + unit;
    }
};

// source: a grain's record block (it plays what that record takes, live); live: a record a grain reads, which then
// writes round and round instead of stopping when full. `mode`, per input: 0 evaluated for each channel, 1 once for
// both (it reads no channel's own values), 2 a number or a cached part (nothing to evaluate).
// `sets`: a rule's states, set after each note it makes from its inputs past the fifth, in order.
struct NodeDesc { Kind kind; std::string option; double optNum = 0; std::vector<Expr> in; int sample = -1, sub = 0, table = -1, source = -1; bool live = false; std::vector<uint8_t> mode; std::vector<uint8_t> sets; };
// A sample a device plays (DEV-14): mono or stereo at its own rate, as floats.
struct SampleData { std::string name; double rate = 48000; int channels = 1; std::vector<float> pcm; size_t frames() const { return pcm.size() / size_t(channels); } };

struct Program {
    std::string name, by, body, source;  // body: the text before `values`, as it came
    int version = 1;
    double tail = 0;
    std::vector<ParamDesc> params;
    std::vector<NodeDesc> nodes;
    int output = -1;  // -1: nothing (passes the input through)
    // An instrument's post stage: nodes from `post` on run once on the sum of the voices (`in`), after them; the
    // voices play `voiceOut`. -1: none, every node runs in each voice.
    int post = -1, voiceOut = -1;
    bool instrument = false;  // notes in: the graph runs once a voice (DEV-11)
    bool midi = false;        // notes in, notes out: `rule` and `arp` nodes (DEV-12)
    bool modulator = false;   // passes its sound through; only its `mod` outputs (DEV-13)
    std::vector<std::string> modNames;  // modulation outputs (DEV-13), -1..1 every kModStep frames
    std::vector<SampleData> samples;  // DEV-14
    std::vector<std::pair<std::string, std::vector<double>>> tables;  // DEV-17
    std::vector<std::pair<std::string, double>> states;  // a MIDI device's memory between notes, and where it starts
    std::vector<Expr> mods;
    // The parts of every expr that read only knobs, numbers, sr and bpm (`oCached` i is pre[i]): worked out once a
    // block, or each sample only while a knob glides, not each sample for each channel (Leo 2026-12-03).
    std::vector<Expr> pre;
    // What its card shows besides knobs (DEV-19): meters and scopes of an expr (lowest and highest each block).
    struct Show { std::string kind, name; double lo = 0, hi = 1; Expr e; int x = -1, y = -1; };
    std::vector<Show> shows;
    int voices = 1;
    std::vector<double> values;
};

std::string rest(std::istringstream& is) {
    std::string r;
    std::getline(is, r);
    if (!r.empty() && r[0] == ' ') r.erase(0, 1);
    return r;
}

bool num(const std::string& s, double& out) {
    if (s.empty()) return false;
    char* end = nullptr;
    out = std::strtod(s.c_str(), &end);
    return end && *end == 0 && std::isfinite(out);
}

// The bytes a program's buffers take at 48 kHz, every voice (Runtime's constructor allocates them; crates/device
// `memory_bytes` counts the same).
// An instrument's post stage (nodes from `post`) keeps its buffers once; a live grain reads its record's.
double memoryOf(const Program& p) {
    double voice = 0, once = 0;
    for (size_t i = 0; i < p.nodes.size(); ++i) {
        const auto& n = p.nodes[i];
        double b = 0;
        if (n.kind == kDelay || n.kind == kAllpass || n.kind == kComb) b = (std::ceil(n.optNum * 0.001 * 48000) + 4) * 2 * sizeof(float);
        else if (n.kind == kRecord) b = (std::ceil(n.optNum * 48000) + 2) * 2 * sizeof(float);
        else if (n.kind == kPluck) b = (48000 / 20 + 8) * sizeof(float);
        (p.post >= 0 && int(i) >= p.post ? once : voice) += b;
    }
    return voice * std::clamp(p.instrument ? p.voices : 1, 1, kMaxVoices) + once;
}

// Moves the parts of `e` that read only knobs, numbers, sr and bpm into `pre` (one each, shared by every expr that has
// the same part) and leaves an oCached in their place. A lone knob or number stays as it is: reading it is as cheap.
void hoist(Expr& e, std::vector<Expr>& pre) {
    const size_t n = e.size();
    std::vector<int> start(n);
    std::vector<uint8_t> inv(n);
    std::vector<int> stack;
    for (size_t i = 0; i < n; ++i) {
        const Op op = e[i].op;
        const int a = arity(op);
        bool ok = a == 0 ? (op == oConst || op == oParam || op == oSr || op == oBpm) : op != oCc;  // cc(n) changes mid-block
        int from = int(i);
        for (int j = 0; j < a; ++j) { const int c = stack[stack.size() - size_t(a) + size_t(j)]; ok = ok && inv[size_t(c)]; if (j == 0) from = start[size_t(c)]; }
        stack.resize(stack.size() - size_t(a));
        stack.push_back(int(i));
        start[i] = from, inv[i] = ok;
    }
    Expr out;
    const std::function<void(int)> emit = [&](int end) {
        const Tok& t = e[size_t(end)];
        if (inv[size_t(end)] && end > start[size_t(end)]) {
            const Expr part(e.begin() + start[size_t(end)], e.begin() + end + 1);
            size_t at = 0;
            const auto same = [&](const Expr& x) { return x.size() == part.size() && std::equal(x.begin(), x.end(), part.begin(), [](const Tok& a, const Tok& b) { return a.op == b.op && a.i == b.i && a.k == b.k; }); };
            while (at < pre.size() && !same(pre[at])) ++at;
            if (at == pre.size()) pre.push_back(part);
            out.push_back({oCached, uint16_t(at), 0});
            return;
        }
        const int a = arity(t.op);
        int ends[3] = {0, 0, 0};
        int k = end - 1;
        for (int j = a - 1; j >= 0; --j) { ends[j] = k; k = start[size_t(k)] - 1; }
        for (int j = 0; j < a; ++j) emit(ends[j]);
        out.push_back(t);
    };
    if (n) emit(int(n) - 1);
    e = std::move(out);
}

// A gain or mix block of knobs only ("ku = { kind = \"gain\", input = \"pi * sep / lambda\" }") gives the same value
// every sample: an expr reading it reads its maths instead (inlined), so that part is knob-only too and cached. The
// block itself still runs. Only while the result fits the VM (kMaxTokens, kStack); else the expr is left as it was.
void inlineSteady(Program& p) {
    const size_t nn = p.nodes.size();
    std::vector<char> steady(nn, 0);
    const auto leafOk = [&](const Tok& t) { return t.op == oConst || t.op == oParam || t.op == oSr || t.op == oBpm || (t.op == oNode && t.i < nn && steady[t.i]) || (arity(t.op) > 0 && t.op != oCc); };
    for (bool more = true; more;) {
        more = false;
        for (size_t n = 0; n < nn; ++n) {
            const auto& d = p.nodes[n];
            if (steady[n] || (d.kind != kGain && d.kind != kMix)) continue;
            bool ok = true;
            for (const auto& e : d.in) for (const auto& t : e) ok = ok && leafOk(t);
            if (ok) steady[n] = 1, more = true;
        }
    }
    // A steady node's value as an expr: gain is input × 10^(clamp(db, -200, 48) / 20), mix dry + wet.
    std::vector<Expr> as(nn);
    const std::function<void(const Expr&, Expr&)> expand = [&](const Expr& e, Expr& out) {
        for (const Tok& t : e) {
            if (t.op == oNode && t.i < nn && steady[t.i]) { const Expr& x = as[t.i]; out.insert(out.end(), x.begin(), x.end()); }
            else out.push_back(t);
        }
    };
    std::vector<char> done(nn, 0);
    for (bool more = true; more;) {  // in dependency order: a node's maths once every steady node it reads has its own
        more = false;
        for (size_t n = 0; n < nn; ++n) {
            if (!steady[n] || done[n]) continue;
            const auto& d = p.nodes[n];
            bool ready = true;
            for (const auto& e : d.in) for (const auto& t : e) if (t.op == oNode && t.i < nn && !done[t.i]) ready = false;
            if (!ready) continue;
            done[n] = 1, more = true;
            bool whole = true;  // a steady node it reads was too long to inline: neither is this one
            for (const auto& e : d.in) for (const auto& t : e) if (t.op == oNode && t.i < nn && as[t.i].empty()) whole = false;
            if (!whole) continue;
            Expr x;
            expand(d.in[0], x);
            if (d.kind == kGain) {
                Expr db;
                expand(d.in[1], db);
                x.push_back({oConst, 0, 10});
                x.insert(x.end(), db.begin(), db.end());
                for (const Tok& t : {Tok{oConst, 0, -200}, Tok{oConst, 0, 48}, Tok{oClamp}, Tok{oConst, 0, 20}, Tok{oDiv}, Tok{oPow}, Tok{oMul}}) x.push_back(t);
            } else {
                expand(d.in[1], x);
                x.push_back({oAdd});
            }
            if (x.size() <= size_t(kMaxTokens)) as[n] = std::move(x);
        }
    }
    const auto fits = [](const Expr& e) {
        if (e.size() > size_t(kMaxTokens)) return false;
        int depth = 0, most = 0;
        for (const Tok& t : e) { const int a = arity(t.op); depth += a == 0 ? 1 : 1 - a; most = std::max(most, depth); }
        return depth == 1 && most <= kStack;
    };
    const auto swap = [&](Expr& e) {
        bool reads = false;
        for (const Tok& t : e) reads = reads || (t.op == oNode && t.i < nn && steady[t.i] && !as[t.i].empty());
        if (!reads) return;
        Expr x;
        for (const Tok& t : e) {
            if (t.op == oNode && t.i < nn && steady[t.i] && !as[t.i].empty()) x.insert(x.end(), as[t.i].begin(), as[t.i].end());
            else x.push_back(t);
        }
        if (fits(x)) e = std::move(x);
    };
    for (auto& n : p.nodes) for (auto& e : n.in) swap(e);
    for (auto& e : p.mods) swap(e);
    for (auto& d : p.shows) if (!d.e.empty()) swap(d.e);
}

// How an input is worked out each sample (NodeDesc::mode).
uint8_t modeOf(const Expr& e) {
    if (e.size() == 1 && (e[0].op == oConst || e[0].op == oCached)) return 2;
    for (const Tok& t : e) if (t.op == oIn || t.op == oSide || t.op == oChan || t.op == oNode) return 0;
    return 1;
}

// Reads and checks a program (crates/device's `program`). False with `err` when it doesn't check out.
bool parse(const std::string& text, Program& p, std::string& err) {
    if (text.size() > 16 * 1024 * 1024) { err = "device too large"; return false; }
    std::istringstream lines(text);
    std::string line;
    if (!std::getline(lines, line) || line != "TDV1") { err = "not a Togeda device"; return false; }
    std::string body = "TDV1\n";
    const auto fail = [&](const std::string& why) { err = "device: " + why + " (" + line.substr(0, 60) + ")"; return false; };
    while (std::getline(lines, line)) {
        if (line == "source") {
            std::ostringstream src;
            src << lines.rdbuf();
            p.source = src.str();
            break;
        }
        std::istringstream is(line);
        std::string key;
        is >> key;
        if (key != "values") body += line + "\n";
        if (key == "name") p.name = rest(is);
        else if (key == "by") p.by = rest(is);
        else if (key == "version") { double v = 1; std::string s; is >> s; if (!num(s, v) || v < 1 || v > 1e9 || v != std::floor(v)) return fail("bad version"); p.version = int(v); }
        else if (key == "kind") {
            const std::string k = rest(is);
            if (k == "instrument") { p.instrument = true; if (p.voices < 2) p.voices = 8; }
            else if (k == "midi") p.midi = true;
            else if (k == "modulator") p.modulator = true;
            else return fail("unknown kind");
        }
        else if (key == "sample") {
            SampleData d;
            std::string rate, ch, data;
            is >> d.name >> rate >> ch >> data;
            double r = 0, c = 0;
            if (d.name.empty() || !num(rate, r) || r < 8000 || r > 384000 || !num(ch, c) || (c != 1 && c != 2) || p.samples.size() >= 16) return fail("bad sample");
            for (const auto& o : p.samples) if (o.name == d.name) return fail("two samples of one name");
            d.rate = r, d.channels = int(c);
            std::vector<uint8_t> bytes;
            if (!unbase64(data, bytes) || bytes.size() < 4) return fail("bad sample data");
            d.pcm.resize(bytes.size() / 2);
            for (size_t i = 0; i < d.pcm.size(); ++i) d.pcm[i] = float(int16_t(uint16_t(bytes[2 * i] | bytes[2 * i + 1] << 8))) / 32768.0f;
            d.pcm.resize(d.pcm.size() - d.pcm.size() % size_t(d.channels));
            if (d.pcm.empty()) return fail("an empty sample");
            p.samples.push_back(std::move(d));
        }
        else if (key == "show") {
            Program::Show d;
            is >> d.kind >> d.name;
            if (d.name.empty() || p.shows.size() >= 8) return fail("bad display");
            if (d.kind == "xy") {
                std::string x, y;
                is >> x >> y;
                double a = -1, b = -1;
                if (!num(x, a) || !num(y, b) || a < 0 || b < 0 || a >= 1024 || b >= 1024) return fail("bad display");
                d.x = int(a), d.y = int(b);
            } else if (d.kind == "meter" || d.kind == "scope") {
                std::string lo, hi, t;
                is >> lo >> hi;
                if (!num(lo, d.lo) || !num(hi, d.hi)) return fail("bad display");
                int depth = 0, most = 0;
                while (is >> t) {
                    Tok tok{oConst};
                    double v = 0;
                    if (t[0] == 'k' && num(t.substr(1), v)) tok = {oConst, 0, v};
                    else if ((t[0] == 'p' || t[0] == 'n') && t.size() > 1 && num(t.substr(1), v) && v >= 0 && v < 1024) tok = {t[0] == 'p' ? oParam : oNode, uint16_t(v), 0};
                    else if (t == "i") tok = {oIn};
                    else if (t == "s") tok = {oSide};
                    else if (t == "sr") tok = {oSr};
                    else if (t == "beat") tok = {oBeat};
                    else if (t == "il") tok = {oInL};
                    else if (t == "ir") tok = {oInR};
                    else if (t == "ch") tok = {oChan};
                    else if (t == "bpm") tok = {oBpm};
                    else if (t == "vn") tok = {oNote};
                    else if (t == "vf") tok = {oFreq};
                    else if (t == "vv") tok = {oVel};
                    else if (t == "vg") tok = {oGate};
                    else if (t == "vp") tok = {oPress};
                    else if (t == "vs") tok = {oSlide};
                    else {
                        bool found = false;
                        for (const auto& n : kNamed) if (t == n.name) { tok = {n.op}; found = true; break; }
                        if (!found) return fail("unknown part " + t);
                    }
                    const int a = arity(tok.op);
                    if (depth < a) return fail("expr reads more than it has");
                    depth += a == 0 ? 1 : 1 - a;
                    most = std::max(most, depth);
                    d.e.push_back(tok);
                }
                if (depth != 1 || most > kStack || d.e.size() > size_t(kMaxTokens)) return fail("bad expr");
            } else return fail("bad display");
            p.shows.push_back(std::move(d));
        }
        else if (key == "table") {
            std::pair<std::string, std::vector<double>> t;
            is >> t.first;
            std::string v;
            while (is >> v) { double x = 0; if (!num(v, x) || !std::isfinite(x)) return fail("bad table"); t.second.push_back(x); }
            if (t.first.empty() || t.second.empty() || t.second.size() > 256 || p.tables.size() >= 16) return fail("bad table");
            for (const auto& o : p.tables) if (o.first == t.first) return fail("two tables of one name");
            p.tables.push_back(std::move(t));
        }
        else if (key == "state") {
            std::pair<std::string, double> st;
            std::string v;
            is >> st.first >> v;
            if (st.first.empty() || !num(v, st.second) || !std::isfinite(st.second) || p.states.size() >= size_t(kMaxStates)) return fail("bad state");
            for (const auto& o : p.states) if (o.first == st.first) return fail("two states of one name");
            p.states.push_back(std::move(st));
        }
        else if (key == "voices") { std::string s; is >> s; double v = 0; if (!num(s, v) || v < 1 || v > kMaxVoices || v != std::floor(v)) return fail("bad voices"); p.voices = int(v); }
        else if (key == "tail") { std::string s; is >> s; double v = 0; if (num(s, v)) p.tail = std::clamp(v, 0.0, 10.0); }
        else if (key == "param") {
            ParamDesc d;
            std::string mn, mx, df, curve, st, unit;
            is >> d.id >> mn >> mx >> df >> curve >> st >> unit;
            d.label = rest(is);
            double steps = 0;
            if (!num(mn, d.min) || !num(mx, d.max) || !num(df, d.def) || !num(st, steps) || d.max <= d.min) return fail("bad param");
            d.log = curve == "log";
            if (d.log && d.min <= 0) return fail("log param below 0");
            d.steps = int(std::clamp(steps, 0.0, 1024.0));
            d.unit = unit == "-" ? "" : unit;
            if (d.label.empty()) d.label = d.id;
            if (p.params.size() >= size_t(kMaxParams)) return fail("too many params");
            p.params.push_back(std::move(d));
        } else if (key == "choice") {
            if (p.params.empty() || p.params.back().choices.size() >= size_t(kMaxChoices)) return fail("a choice without a param, or more than 64");
            p.params.back().choices.push_back(rest(is));
        } else if (key == "button") {
            if (p.params.empty() || p.params.back().steps != 2) return fail("a button without a two-step param");
            p.params.back().button = true;
        } else if (key == "node") {
            std::string k, opt;
            is >> k >> opt;
            NodeDesc n{kKinds, opt, 0, {}, -1, 0, -1, -1, false, {}};
            for (int i = 0; i < kKinds; ++i) if (k == kKindInfo[i].name) n.kind = Kind(i);
            if (n.kind == kKinds) return fail("unknown block");
            if (p.nodes.size() >= size_t(kMaxNodes)) return fail("too many blocks");
            double v = 0;
            if (num(opt, v)) n.optNum = v;
            if (n.kind == kDelay) n.optNum = std::clamp(n.optNum, 1.0, kMaxDelayMs);
            if (n.kind == kGrain && opt.size() > 1 && opt[0] == '@') {  // grains of a record block's buffer, live
                double v2 = -1;
                if (!num(opt.substr(1), v2) || v2 < 0 || v2 >= kMaxNodes || v2 != std::floor(v2)) return fail("bad grain source");
                n.source = int(v2);
            } else if (playsSample(n.kind)) {
                for (size_t j = 0; j < p.samples.size(); ++j) if (p.samples[j].name == opt) n.sample = int(j);
                if (n.sample < 0) return fail("no sample " + opt);
            }
            if (hasShape(n.kind)) { n.sub = 2; const char* c[] = {"sine", "tri", "saw", "square"}; for (int j = 0; j < 4; ++j) if (opt == c[j]) n.sub = j; }
            if (n.kind == kTable) {
                for (size_t j = 0; j < p.tables.size(); ++j) if (p.tables[j].first == opt) n.table = int(j);
                if (n.table < 0) return fail("no table " + opt);
            }
            if (n.kind == kRecord) n.optNum = std::clamp(n.optNum, 0.1, kMaxRecordSeconds);
            // A rule's option: its repeats, then `h` (its notes stop when the key is let go) and `r` (it plays on the
            // key's release), as in `16h`.
            if (n.kind == kRule) {
                char* end = nullptr;
                n.optNum = std::strtod(opt.c_str(), &end);
                if (!end || end == opt.c_str() || !std::isfinite(n.optNum)) return fail("bad rule");
                for (; *end && *end != '='; ++end) {
                    if (*end == 'h') n.sub |= kRuleHold;
                    else if (*end == 'r') n.sub |= kRuleRelease;
                    else return fail("bad rule");
                }
                // `=0,2`: its inputs past the fifth set states 0 and 2.
                if (*end == '=') {
                    for (++end;;) {
                        char* at = nullptr;
                        const long i = std::strtol(end, &at, 10);
                        if (at == end || i < 0 || i >= kMaxStates || n.sets.size() >= size_t(kMaxStates)) return fail("bad rule");
                        n.sets.push_back(uint8_t(i));
                        end = at;
                        if (*end == ',') { ++end; continue; }
                        if (*end) return fail("bad rule");
                        break;
                    }
                }
            }
            if (n.kind == kChaos) n.sub = opt == "logistic" ? 1 : 0;
            if (n.kind == kNoise) { const char* c[] = {"white", "pink", "brown", "blue", "violet"}; for (int j = 0; j < 5; ++j) if (opt == c[j]) n.sub = j; }
            if (n.kind == kAllpass || n.kind == kComb) n.optNum = std::clamp(n.optNum, 1.0, 1000.0);
            p.nodes.push_back(std::move(n));
        } else if (key == "in" || key == "mod") {
            std::string slot;
            is >> slot;
            if (key == "in") {
                if (p.nodes.empty()) return fail("input without a block");
                // Inputs come in slot order (the compiler writes them so); anything else is a broken program.
                double sv = -1;
                if (!num(slot, sv) || sv != double(p.nodes.back().in.size())) return fail("inputs out of order");
            } else {
                if (slot.empty() || slot.size() > 40 || p.mods.size() >= size_t(kMaxMods)) return fail("bad mod");
            }
            Expr e;
            std::string t;
            int depth = 0, most = 0;
            while (is >> t) {
                Tok tok{oConst};
                double v = 0;
                if (t[0] == 'k' && num(t.substr(1), v)) { tok = {oConst, 0, v}; }
                else if ((t[0] == 'p' || t[0] == 'n') && t.size() > 1 && num(t.substr(1), v) && v >= 0 && v < 1024) {
                    tok = {t[0] == 'p' ? oParam : oNode, uint16_t(v), 0};
                } else if (t == "i") tok = {oIn};
                else if (t == "s") tok = {oSide};
                else if (t == "sr") tok = {oSr};
                else if (t == "beat") tok = {oBeat};
                else if (t == "il") tok = {oInL};
                else if (t == "ir") tok = {oInR};
                else if (t == "ch") tok = {oChan};
                else if (t == "bpm") tok = {oBpm};
                else if (t == "vn") tok = {oNote};
                else if (t == "vf") tok = {oFreq};
                else if (t == "vv") tok = {oVel};
                else if (t == "vg") tok = {oGate};
                else if (t == "vp") tok = {oPress};
                else if (t == "vs") tok = {oSlide};
                else if (t == "vi") tok = {oVoice};
                else if (t == "vc") tok = {oVoices};
                else if (t == "vk") tok = {oK};
                else if (t == "vr") tok = {oRand};
                else if (t == "vt") tok = {oStep};
                else if (t == "vm") tok = {oMade};
                else if (t[0] == 'x' && t.size() > 1 && std::isdigit(uint8_t(t[1])) && num(t.substr(1), v) && v >= 0 && v < kMaxStates) tok = {oState, uint16_t(v), 0};
                else if (t[0] == 't' && t.size() > 1 && std::isdigit(uint8_t(t[1])) && num(t.substr(1), v) && v >= 0 && v < 16) tok = {oTab, uint16_t(v), 0};
                else {
                    bool found = false;
                    for (const auto& n : kNamed) if (t == n.name) { tok = {n.op}; found = true; break; }
                    if (!found) return fail("unknown part " + t);
                }
                const int a = arity(tok.op);
                if (depth < a) return fail("expr reads more than it has");
                depth += a == 0 ? 1 : 1 - a;
                most = std::max(most, depth);
                e.push_back(tok);
            }
            if (depth != 1 || most > kStack || e.size() > size_t(kMaxTokens)) return fail("bad expr");
            if (key == "mod") {
                p.modNames.push_back(slot);
                p.mods.push_back(std::move(e));
                continue;
            }
            if (p.nodes.back().in.size() >= size_t(kMaxSlots)) return fail("too many inputs");
            p.nodes.back().in.push_back(std::move(e));
        } else if (key == "post") {
            std::string s;
            is >> s;
            double v = -1;
            if (p.post >= 0 || !num(s, v) || v < 0 || v >= double(p.nodes.size()) || v != std::floor(v)) return fail("bad post");
            p.voiceOut = int(v);
            p.post = int(p.nodes.size());
        } else if (key == "output") {
            std::string s;
            is >> s;
            double v = -1;
            if (!num(s, v) || v < 0 || v >= 1024 || v != std::floor(v)) return fail("bad output");
            p.output = int(v);
        } else if (key == "values") {
            std::string s;
            while (is >> s) { double v = 0; p.values.push_back(num(s, v) ? std::clamp(v, 0.0, 1.0) : 0.0); }
        } else if (!key.empty()) {
            return fail("unknown line");  // a newer program: refuse rather than play it half
        }
    }
    // An osc from before sync and drift (3 inputs): both off.
    for (auto& n : p.nodes) if (n.kind == kOsc && n.in.size() == 3) { n.in.push_back({Tok{oConst, 0, 0}}); n.in.push_back({Tok{oConst, 0, 0}}); }
    // A rule from before `length` (4 inputs): 0, its notes end with the played one.
    for (auto& n : p.nodes) if (n.kind == kRule && n.in.size() == 4) n.in.push_back({Tok{oConst, 0, 0}});
    // Names in range, and every block has its inputs.
    for (const auto& n : p.nodes) {
        if (int(n.in.size()) != kKindInfo[n.kind].inputs + int(n.sets.size())) { line = kKindInfo[n.kind].name; return fail("wrong number of inputs"); }
        for (const auto s : n.sets) if (s >= p.states.size()) { line = kKindInfo[n.kind].name; return fail("a set of a state there isn't"); }
        for (size_t j = 0; j < n.in.size(); ++j)
            for (const auto& t : n.in[j]) {
                if ((t.op == oState && (t.i >= p.states.size() || !p.midi)) || (t.op == oMade && (n.kind != kRule || j < size_t(kKindInfo[kRule].inputs)))) { line = kKindInfo[n.kind].name; return fail("name out of range"); }
            }
        for (const auto& e : n.in)
            for (const auto& t : e)
                if ((t.op == oParam && t.i >= p.params.size()) || (t.op == oNode && t.i >= p.nodes.size()) || (t.op == oTab && (t.i >= p.tables.size() || !p.midi)) || (t.op == oStep && !p.midi)) { line = kKindInfo[n.kind].name; return fail("name out of range"); }
    }
    for (const auto& e : p.mods)
        for (const auto& t : e)
            if ((t.op == oParam && t.i >= p.params.size()) || (t.op == oNode && t.i >= p.nodes.size()) || t.op == oTab || t.op == oStep || t.op == oState || t.op == oMade || (t.op >= oNote && t.op <= oRand && !(p.modulator && t.op <= oSlide))) { line = "mod"; return fail("name out of range"); }
    for (const auto& d : p.shows) {
        if ((d.x >= 0 && size_t(d.x) >= p.params.size()) || (d.y >= 0 && size_t(d.y) >= p.params.size())) { line = "show"; return fail("name out of range"); }
        for (const auto& t : d.e)
            if ((t.op == oParam && t.i >= p.params.size()) || (t.op == oNode && t.i >= p.nodes.size()) || t.op == oStep || t.op == oState || t.op == oMade || (t.op >= oNote && t.op <= oRand && !(p.modulator && t.op <= oSlide))) { line = "show"; return fail("name out of range"); }
    }
    if (!p.shows.empty() && (p.instrument || p.midi)) { line = "show"; return fail("displays are an effect's or a modulator's"); }
    if (!p.mods.empty() && (p.instrument || p.midi)) { line = "mod"; return fail("mods are an effect's or a modulator's"); }
    if (p.modulator && (p.mods.empty() || p.output >= 0)) { line = "mod"; return fail("a modulator has mods and no output"); }
    for (const auto& n : p.nodes)
        if ((n.kind == kRule || n.kind == kArp || n.kind == kSeq) != p.midi) { line = kKindInfo[n.kind].name; return fail(p.midi ? "a MIDI device has only rules, an arp or a seq" : "rules are a MIDI device's"); }
    {
        int arps = 0, seqs = 0;
        for (const auto& n : p.nodes) arps += n.kind == kArp, seqs += n.kind == kSeq;
        if (arps + seqs > 1) { line = "seq"; return fail("one arp or one seq"); }
    }
    if (!p.states.empty() && !p.midi) { line = "state"; return fail("state is a MIDI device's"); }
    if (p.midi) {
        if (p.output >= 0) { line = "output"; return fail("a MIDI device has no output"); }
        if (p.nodes.empty() || p.nodes.size() > 17) { line = "rule"; return fail("a MIDI device needs 1 to 16 rules"); }
        // A rule repeats 1 to kMaxRepeats times, and one played note makes at most kRuleNotes in all (crates/device).
        int total = 0;
        for (const auto& n : p.nodes) if (n.kind == kRule) total += int(std::clamp(n.optNum, 1.0, double(kMaxRepeats)));
        if (total > kRuleNotes) { line = "rule"; return fail("the rules make too many notes of one"); }
    } else if (p.output >= int(p.nodes.size()) || (p.output < 0 && !p.nodes.empty() && !p.modulator)) { line = "output"; return fail("no output"); }
    if (p.post >= 0) {
        // The post stage: an instrument's, after at least one voice node, its output among the post nodes; a voice
        // node reads only voice nodes, a post node only post nodes (the voices' sum is its `in`) and no voice's names.
        line = "post";
        if (!p.instrument) return fail("a post stage is an instrument's");
        if (p.post >= int(p.nodes.size()) || p.output < p.post) return fail("the post stage has no output");
        for (size_t i = 0; i < p.nodes.size(); ++i) {
            const bool post = int(i) >= p.post;
            for (const auto& e : p.nodes[i].in)
                for (const auto& t : e) {
                    if (t.op == oNode && (int(t.i) >= p.post) != post) return fail("a block reads across the post stage");
                    if (post && t.op >= oNote && t.op <= oRand) return fail("the post stage reads a voice's name");
                }
        }
    }
    for (size_t i = 0; i < p.nodes.size(); ++i) {
        auto& n = p.nodes[i];
        if (n.source < 0) continue;
        line = "grain";
        const size_t r = size_t(n.source);
        if (r >= p.nodes.size() || p.nodes[r].kind != kRecord) return fail("a grain's source is a record block");
        if (p.post >= 0 && (int(r) >= p.post) != (int(i) >= p.post)) return fail("a block reads across the post stage");
        p.nodes[r].live = true;
    }
    if (!p.instrument) p.voices = 1;
    // Knob-only parts once a block (MIDI devices work their rules out per note: nothing to keep).
    if (!p.midi) {
        inlineSteady(p);
        for (auto& n : p.nodes) for (auto& e : n.in) hoist(e, p.pre);
        for (auto& e : p.mods) hoist(e, p.pre);
        for (auto& d : p.shows) if (!d.e.empty()) hoist(d.e, p.pre);
        if (p.pre.size() > 4096) { line = "expr"; return fail("too many parts"); }
    }
    for (auto& n : p.nodes) { n.mode.clear(); for (const auto& e : n.in) n.mode.push_back(p.midi ? 0 : modeOf(e)); }
    if (memoryOf(p) > kMaxMemory * 1.001) { line = "memory"; return fail("its buffers need more memory than a device may have (64 MB at 48 kHz)"); }
    p.body = body;
    return true;
}

// Denormals off while a device runs, whatever thread runs it (a chain's thread already has them off; a test, a
// headless print or a host that doesn't would otherwise run its filters, combs and reverbs' tails many times slower).
// The thread's own setting comes back after.
struct NoDenormals {
#if defined(__x86_64__) || defined(_M_X64)
    unsigned was = _mm_getcsr();
    NoDenormals() DAW_NONBLOCKING { _mm_setcsr(was | 0x8040); }  // FTZ and DAZ
    ~NoDenormals() DAW_NONBLOCKING { _mm_setcsr(was); }
#elif defined(__aarch64__)
    uint64_t was = 0;
    NoDenormals() DAW_NONBLOCKING {
        __asm__ __volatile__("mrs %0, fpcr" : "=r"(was));
        __asm__ __volatile__("msr fpcr, %0" : : "r"(was | (uint64_t(1) << 24)));  // FZ
    }
    ~NoDenormals() DAW_NONBLOCKING { __asm__ __volatile__("msr fpcr, %0" : : "r"(was)); }
#endif
    NoDenormals(const NoDenormals&) = delete;
    NoDenormals& operator=(const NoDenormals&) = delete;
};

// One sample of an expr for one channel. A stack the parser checked: never deeper than kStack.
struct Vals {
    const double* params;
    const std::array<double, 2>* nodes;
    double in[2], side[2], sr, beat;
    double note = 0, freq = 0, vel = 0, gate = 0;  // an instrument's voice
    double press = 0, slide = 0;                   // its MPE pressure and slide (CC 74), 0..1
    double voice = 0, voices = 0;                  // which voice this is, how many sound (DEV-18)
    const double* cc = nullptr;                    // the controllers heard last, 0..1 (DEV-18)
    double k = 0, rnd = 0;                         // a MIDI device's rule: which repeat, a random number
    double step = 0;                               // a MIDI device's seq step (or arp step) now
    const double* state = nullptr;                 // a MIDI device's states
    double made = 0;                               // the note a rule just made (its sets read it)
    const std::vector<std::pair<std::string, std::vector<double>>>* tabs = nullptr;  // a MIDI device's tables
    double bpm = 120;                              // the song's tempo here
    const double* cache = nullptr;                 // Program::pre's values this sample (oCached)
};
inline double evalExpr(const Expr& e, const Vals& v, int c) DAW_NONBLOCKING {
    double st[kStack];
    int sp = 0;
    for (const Tok& t : e) {
        switch (t.op) {
            case oConst: st[sp++] = t.k; break;
            case oParam: st[sp++] = v.params[t.i]; break;
            case oNode: st[sp++] = v.nodes[t.i][c]; break;
            case oIn: st[sp++] = v.in[c]; break;
            case oSide: st[sp++] = v.side[c]; break;
            case oSr: st[sp++] = v.sr; break;
            case oBeat: st[sp++] = v.beat; break;
            case oInL: st[sp++] = v.in[0]; break;   // the input's left and right, read from either channel
            case oInR: st[sp++] = v.in[1]; break;
            case oChan: st[sp++] = c; break;         // 0 while the left channel runs, 1 the right
            case oBpm: st[sp++] = v.bpm; break;
            case oNote: st[sp++] = v.note; break;
            case oFreq: st[sp++] = v.freq; break;
            case oVel: st[sp++] = v.vel; break;
            case oGate: st[sp++] = v.gate; break;
            case oPress: st[sp++] = v.press; break;
            case oSlide: st[sp++] = v.slide; break;
            case oVoice: st[sp++] = v.voice; break;
            case oVoices: st[sp++] = v.voices; break;
            case oK: st[sp++] = v.k; break;
            case oRand: st[sp++] = v.rnd; break;
            case oStep: st[sp++] = v.step; break;
            case oState: st[sp++] = v.state ? v.state[t.i] : 0; break;
            case oMade: st[sp++] = v.made; break;
            case oCached: st[sp++] = v.cache[t.i]; break;
            default: {
                const int a = arity(t.op);
                double* x = &st[sp - a];
                double r = 0;
                switch (t.op) {
                    case oNeg: r = -x[0]; break;
                    case oNot: r = x[0] == 0 ? 1 : 0; break;
                    case oSin: r = std::sin(x[0]); break;
                    case oCos: r = std::cos(x[0]); break;
                    case oTan: r = std::tan(x[0]); break;
                    case oTanh: r = std::tanh(x[0]); break;
                    case oExp: r = std::exp(std::min(x[0], 80.0)); break;
                    case oLog: r = x[0] > 0 ? std::log(x[0]) : 0; break;
                    case oLog2: r = x[0] > 0 ? std::log2(x[0]) : 0; break;
                    case oSqrt: r = x[0] > 0 ? std::sqrt(x[0]) : 0; break;
                    case oAbs: r = std::fabs(x[0]); break;
                    case oFloor: r = std::floor(x[0]); break;
                    case oCeil: r = std::ceil(x[0]); break;
                    case oFract: r = x[0] - std::floor(x[0]); break;
                    case oDb: r = std::pow(10.0, std::min(x[0], 200.0) / 20.0); break;
                    case oToDb: r = x[0] > 1e-10 ? 20 * std::log10(x[0]) : -200; break;
                    case oMtof: r = 440.0 * std::pow(2.0, std::clamp(x[0] - 69.0, -200.0, 200.0) / 12.0); break;
                    case oFtom: r = x[0] > 0 ? 69 + 12 * std::log2(x[0] / 440.0) : 0; break;
                    case oSign: r = x[0] > 0 ? 1 : x[0] < 0 ? -1 : 0; break;
                    case oTab: {  // a table's value; the index wraps both ways
                        if (!v.tabs || t.i >= v.tabs->size()) break;
                        const auto& tb = (*v.tabs)[t.i].second;
                        const double n = double(tb.size());
                        double i = std::fmod(std::isfinite(x[0]) ? std::floor(x[0]) : 0, n);
                        if (i < 0) i += n;
                        r = tb[std::min(tb.size() - 1, size_t(i))];
                        break;
                    }
                    case oCc: { const double n = std::isfinite(x[0]) ? std::floor(x[0]) : -1; r = v.cc && n >= 0 && n < 128 ? v.cc[size_t(n)] : 0; break; }
                    case oAdd: r = x[0] + x[1]; break;
                    case oSub: r = x[0] - x[1]; break;
                    case oMul: r = x[0] * x[1]; break;
                    case oDiv: r = x[1] == 0 ? 0 : x[0] / x[1]; break;
                    case oMod: r = x[1] == 0 ? 0 : std::fmod(x[0], x[1]); break;
                    case oPow: r = std::pow(x[0], x[1]); break;
                    case oLt: r = x[0] < x[1]; break;
                    case oGt: r = x[0] > x[1]; break;
                    case oLe: r = x[0] <= x[1]; break;
                    case oGe: r = x[0] >= x[1]; break;
                    case oEq: r = x[0] == x[1]; break;
                    case oNe: r = x[0] != x[1]; break;
                    case oAnd: r = x[0] != 0 && x[1] != 0; break;
                    case oOr: r = x[0] != 0 || x[1] != 0; break;
                    case oMin: r = std::min(x[0], x[1]); break;
                    case oMax: r = std::max(x[0], x[1]); break;
                    case oClamp: r = std::max(x[1], std::min(x[0], x[2])); break;
                    case oSel: r = x[0] != 0 ? x[1] : x[2]; break;
                    default: break;
                }
                sp -= a;
                st[sp++] = std::isfinite(r) ? r : 0;
            }
        }
    }
    return sp == 1 ? st[0] : 0;
}

inline double msCoef(double ms, double sr) { return ms <= 0 ? 0 : std::exp(-1.0 / (std::max(ms, 0.01) * 0.001 * sr)); }

// What a block keeps between samples. One struct for every kind: a block uses only its own fields.
struct NodeState {
    std::vector<float> buf[2];  // delay, allpass, comb
    int w = 0;
    int64_t filled = 0;         // samples written since it was cleared: older ones read as silence (no clearing pass)
    double last[2] = {0, 0};    // delay's time, comb's damping, filter's integrators…
    double ic1[2] = {0, 0}, ic2[2] = {0, 0};
    double fc = -1, fq = -1, fdb = -99, a1 = 0, a2 = 0, a3 = 0, m0 = 0, m1 = 0, m2 = 1;
    double phase = 0, held = 0, level = 0, gr = 0;
    int stage = 0;  // env: 0 off, 1 attack, 2 decay/sustain, 3 release
    double prevTrig = 0;
    uint32_t rnd = 0x9e3779b9u;
    double z[2][7] = {};  // noise colors' filters
    // A granular block's grains (allocated only for one): where it reads, its step, its age and length in samples, its pan.
    struct Grain { double pos = 0, step = 0, age = 0, len = 0, l = 0, r = 0; bool on = false; };
    std::vector<Grain> grains;
    std::vector<double> hb;  // freqshift: two allpass chains a side (Hilbert), allocated only for one
};

// An instrument's voice (DEV-11): the note it plays and whether a key or the sustain pedal holds it.
struct Voice {
    int note = -1;
    double vel = 0;
    bool on = false, key = false, pedal = false;
    uint64_t born = 0;
    int quiet = 0;        // samples in a row near silence since it was let go
    double sinceOff = 0;  // samples since it was let go
    int ch = 0;           // its MIDI channel (MPE: a channel a note)
    double press = 0;     // polyphonic aftertouch on it, 0..1
    double last[2] = {0, 0};  // what it played last: a stolen voice fades from there instead of clicking
};

class Runtime {
public:
    Runtime(std::shared_ptr<const Program> p, double rate) : prog(std::move(p)), sr_(rate) {
        const size_t np = prog->params.size(), nn = prog->nodes.size(), nv = size_t(std::clamp(prog->voices, 1, kMaxVoices));
        for (size_t i = 0; i < np; ++i) {
            const double n = i < prog->values.size() ? prog->values[i] : prog->params[i].norm(prog->params[i].def);
            vals[i].store(float(n));
            smooth_[i] = prog->params[i].plain(n);
        }
        st_.assign(nv, std::vector<NodeState>(nn));
        out_.assign(nv, std::vector<std::array<double, 2>>(nn, {0.0, 0.0}));
        vox_.assign(nv, Voice{});
        // Each voice keeps the voice nodes' buffers; the post stage's nodes keep theirs once (postSt_).
        const size_t voiceEnd = prog->post >= 0 ? size_t(prog->post) : nn;
        const auto init = [&](NodeState& s, size_t i, size_t v) {
            const auto& n = prog->nodes[i];
            if (n.kind == kDelay || n.kind == kAllpass || n.kind == kComb) {
                const size_t len = size_t(std::ceil(n.optNum * 0.001 * rate)) + 4;
                s.buf[0].assign(len, 0.0f);
                s.buf[1].assign(len, 0.0f);
            }
            if (n.kind == kRecord) { const size_t len = size_t(std::ceil(n.optNum * rate)) + 2; s.buf[0].assign(len, 0.0f); s.buf[1].assign(len, 0.0f); }
            if (n.kind == kPluck) s.buf[0].assign(size_t(rate / 20) + 8, 0.0f);  // down to 20 Hz
            if (n.kind == kGrain) s.grains.assign(kGrains, {});
            if (n.kind == kFreqshift) s.hb.assign(130, 0.0);
            s.rnd ^= uint32_t((i + 97 * v) * 2654435761u);
        };
        for (size_t v = 0; v < nv; ++v)
            for (size_t i = 0; i < voiceEnd; ++i) init(st_[v][i], i, v);
        postSt_.assign(nn, NodeState{});
        postOut_.assign(nn, {0.0, 0.0});
        for (size_t i = voiceEnd; i < nn; ++i) init(postSt_[i], i, nv);
        cache_.assign(prog->pre.size(), 0.0);
        startStates();
        smoothCoef_ = msCoef(20, rate);
        stealCoef_ = msCoef(3, rate);
    }
    std::shared_ptr<const Program> prog;
    std::array<std::atomic<float>, kMaxParams> vals{};  // normalised, set by the main thread
    // The card's Inside window (Leo 2026-12-08, recs 1-4 after Bitwig's The Grid), for the person only and never a
    // print's: hear the device as it is at one block (`listen`), pass one block's input through (`bypass`, its input
    // `through`, else silence), and with `tap` each block's peak and the picked block's inputs and output. Node
    // indices; -1 none. The plug-in sets it before each block (audio thread).
    struct Inside { int listen = -1, bypass = -1, through = -1, pick = -1; bool tap = false; } inside;

    void reset() {
        for (size_t v = 0; v < st_.size(); ++v) clearVoice(v);
        clearState(postSt_, postOut_);
        for (auto& x : vox_) x = Voice{};
        sustain_ = false;
        bend_ = 0;
        chBend_.fill(0), chPress_.fill(0), chSlide_.fill(0);
        cc_.fill(0), keys_.fill(false);
        down_ = 0, lastVel_ = 0;
        steal_[0] = steal_[1] = 0;
        // A MIDI device forgets what it owes: the chain's reset already silenced what it played into.
        nq_ = 0, owed_ = 0, nHeld_ = 0, arpStep_ = -1, arpAt_ = 0, nMade_ = 0, madeBase_ = 0;
        for (auto& pl : in_) pl.on = false, pl.n = 0;
        std::memset(sounding_, 0, sizeof sounding_);
        // A seq plays the step it lands on again, from no key played; same-pitch joins start over.
        seqStep_ = LONG_MIN, seqNote_ = 60, seqVel_ = 100;
        std::memset(startAt_, 0, sizeof startAt_);
        startStates();  // its memory between notes starts over
    }
    void startStates() DAW_NONBLOCKING { for (size_t i = 0; i < prog->states.size() && i < size_t(kMaxStates); ++i) state_[i] = prog->states[i].second; }

    // A new program takes the notes still held, so a new version while a chord is down keeps sounding.
    void adopt(const Runtime& o) DAW_NONBLOCKING {
        cc_ = o.cc_, keys_ = o.keys_, down_ = o.down_, lastNote_ = o.lastNote_, lastCh_ = o.lastCh_, lastVel_ = o.lastVel_;
        if (!prog->instrument) { sustain_ = o.sustain_, bend_ = o.bend_, chBend_ = o.chBend_, chPress_ = o.chPress_, chSlide_ = o.chSlide_; return; }
        sustain_ = o.sustain_;
        bend_ = o.bend_;
        chBend_ = o.chBend_, chPress_ = o.chPress_, chSlide_ = o.chSlide_;
        size_t j = 0;
        for (const Voice& w : o.vox_) {
            if (!w.on || !(w.key || w.pedal) || j >= vox_.size()) continue;
            vox_[j] = w;
            vox_[j].quiet = 0;
            vox_[j].sinceOff = 0;
            ++j;
        }
    }

    // Processes `frames` from in to out (the same buffers allowed), with the block's notes for an instrument.
    // Audio thread: no allocation, no locks.
    void process(const float* inL, const float* inR, float* outL, float* outR, int frames, const BlockTime& t, int& clipped,
                 const MidiEvent* ev = nullptr, int nev = 0, const float* sideL = nullptr, const float* sideR = nullptr) DAW_NONBLOCKING {
        const Program& p = *prog;
        const size_t np = p.params.size();
        double target[kMaxParams];
        for (size_t i = 0; i < np; ++i) target[i] = p.params[i].plain(vals[i].load(std::memory_order_relaxed));
        if (p.output < 0 && !p.modulator) {
            for (int s = 0; s < frames; ++s) { outL[s] = inL[s]; outR[s] = inR[s]; }
            if (p.midi) notes(frames, t, ev, nev, target);
            return;
        }
        const double q0 = quartersOf(t), qps = t.bpm / 60.0 / t.rate;
        Vals v{smooth_, nullptr, {0, 0}, {0, 0}, sr_, 0};
        v.bpm = t.bpm > 0 ? t.bpm : 120;
        v.cache = cache_.data();
        // A knob gliding to where it was turned (20 ms): its value, and the cached parts, move each sample until it is
        // there (within a billionth of its range); then they are worked out once a block.
        bool moving = false;
        for (size_t i = 0; i < np; ++i) {
            const auto& pd = p.params[i];
            if (pd.steps > 1 || std::fabs(smooth_[i] - target[i]) <= (pd.max - pd.min) * 1e-9) smooth_[i] = target[i];
            else moving = true;
        }
        if (!moving) cacheParts(v);
        int e = 0;
        for (int s = 0; s < frames; ++s) {
            if (moving) {
                moving = false;
                for (size_t i = 0; i < np; ++i) {
                    const auto& pd = p.params[i];
                    if (pd.steps > 1) { smooth_[i] = target[i]; continue; }
                    smooth_[i] = target[i] + (smooth_[i] - target[i]) * smoothCoef_;
                    if (std::fabs(smooth_[i] - target[i]) <= (pd.max - pd.min) * 1e-9) smooth_[i] = target[i];
                    else moving = true;
                }
                cacheParts(v);
            }
            for (; e < nev && ev[e].frame <= s; ++e) note(ev[e]);
            // NaN or infinity in (a broken plug-in before it): silence, so its filters and delays don't keep it for good.
            const auto fin = [](float x) { return std::isfinite(x) ? double(x) : 0.0; };
            v.in[0] = fin(inL[s]);
            v.in[1] = fin(inR[s]);
            // `sidechain`: the track picked on the card, before its plug-ins (silence when none is picked).
            v.side[0] = sideL ? fin(sideL[s]) : 0.0;
            v.side[1] = sideR ? fin(sideR[s]) : 0.0;
            v.beat = beat_ = q0 + s * qps;
            v.cc = cc_.data();
            double l = 0, r = 0;
            if (!p.instrument) {
                v.nodes = out_[0].data();
                if (p.modulator) {  // what's played on the track (DEV-18): the last note, and whether a key is down
                    v.note = lastNote_ + bend_ + chBend_[size_t(lastCh_)];
                    v.freq = 440.0 * std::pow(2.0, (v.note - 69.0) / 12.0);
                    v.vel = lastVel_;
                    v.gate = down_ > 0 || (sustain_ && lastVel_ > 0) ? 1 : 0;
                    v.press = chPress_[size_t(lastCh_)];
                    v.slide = chSlide_[size_t(lastCh_)];
                }
                const int heard = inside.listen >= 0 && size_t(inside.listen) < p.nodes.size() ? inside.listen : p.output;
                const auto& o = step(p, v, st_[0], out_[0], 0, p.nodes.size(), heard);  // a modulator has no output block: `o` isn't its
                if (p.modulator && heard < 0) {
                    l = v.in[0], r = v.in[1];
                } else {
                    // A state gone past numbers (a filter pushed too far): start its blocks again, not stay silent.
                    if (!std::isfinite(o[0]) || !std::isfinite(o[1])) clearVoice(0);
                    l = o[0], r = o[1];
                }
                // Displays: each block's lowest and highest (DEV-19).
                for (size_t d = 0; d < p.shows.size(); ++d) {
                    if (p.shows[d].e.empty()) continue;
                    const double x = evalExpr(p.shows[d].e, v, 0);
                    if (!std::isfinite(x)) continue;
                    shown_[d][0] = std::min(shown_[d][0], float(x));
                    shown_[d][1] = std::max(shown_[d][1], float(x));
                }
                // A step's modulation is read at its first sample, after the blocks (DEV-13).
                if (!p.mods.empty() && s % kModStep == 0) {
                    const int k = std::min(nStep_, kModSteps - 1);
                    for (size_t m = 0; m < p.mods.size(); ++m) {
                        const double x = evalExpr(p.mods[m], v, 0);
                        modVals_[m][k] = float(std::isfinite(x) ? std::clamp(x, -1.0, 1.0) : 0.0);
                    }
                    nStep_ = k + 1;
                }
            } else {
                ++clock_;
                const size_t voiceEnd = p.post >= 0 ? size_t(p.post) : p.nodes.size();
                // Listen Here on a voice block: the voices play it and the post stage is left out.
                const bool voiceHeard = inside.listen >= 0 && size_t(inside.listen) < voiceEnd;
                const int voiceOut = voiceHeard ? inside.listen : p.post >= 0 ? p.voiceOut : p.output;
                int on = 0;
                for (const Voice& x : vox_) on += x.on;
                v.voices = on;
                for (size_t k = 0; k < vox_.size(); ++k) {
                    Voice& x = vox_[k];
                    if (!x.on) continue;
                    v.voice = double(k);
                    v.nodes = out_[k].data();
                    v.note = x.note + bend_ + chBend_[size_t(x.ch)];
                    v.freq = 440.0 * std::pow(2.0, (v.note - 69.0) / 12.0);
                    v.vel = x.vel;
                    v.press = std::max(x.press, chPress_[size_t(x.ch)]);
                    v.slide = chSlide_[size_t(x.ch)];
                    v.gate = (x.key || x.pedal) ? 1 : 0;
                    const auto& o = step(p, v, st_[k], out_[k], 0, voiceEnd, voiceOut);
                    const bool broken = !std::isfinite(o[0]) || !std::isfinite(o[1]);
                    const double a = broken ? 0 : o[0], b = broken ? 0 : o[1];
                    if (broken) clearVoice(k);
                    x.last[0] = a, x.last[1] = b;
                    l += a;
                    r += b;
                    // Let go and quiet for 50 ms (or let go 30 s, a drone that never ends): the voice is free again.
                    if (v.gate == 0) {
                        x.sinceOff += 1;
                        x.quiet = std::fabs(a) + std::fabs(b) < 2e-5 ? x.quiet + 1 : 0;
                        if (x.quiet > int(sr_ * 0.05) || x.sinceOff > sr_ * 30) { x.on = false; clearVoice(k); }
                    }
                }
            }
            // A stolen voice's last value dies away over a few ms (no click where it was cut).
            if (p.instrument && (steal_[0] != 0 || steal_[1] != 0)) {
                l += steal_[0], r += steal_[1];
                steal_[0] *= stealCoef_, steal_[1] *= stealCoef_;
                if (std::fabs(steal_[0]) + std::fabs(steal_[1]) < 1e-7) steal_[0] = steal_[1] = 0;
            }
            // The post stage: once, on the voices' sum (its `in`), after them; it rings on when every voice is free.
            if (p.post >= 0 && !(inside.listen >= 0 && inside.listen < p.post)) {
                v.in[0] = std::isfinite(l) ? l : 0.0;
                v.in[1] = std::isfinite(r) ? r : 0.0;
                v.nodes = postOut_.data();
                const int heard = inside.listen >= p.post && size_t(inside.listen) < p.nodes.size() ? inside.listen : p.output;
                const auto& o = step(p, v, postSt_, postOut_, size_t(p.post), p.nodes.size(), heard);
                if (!std::isfinite(o[0]) || !std::isfinite(o[1])) { clearState(postSt_, postOut_); l = r = 0; }
                else l = o[0], r = o[1];
            }
            if (!std::isfinite(l)) l = 0;
            if (!std::isfinite(r)) r = 0;
            if (std::fabs(l) > kOutLimit || std::fabs(r) > kOutLimit) ++clipped;
            outL[s] = float(std::clamp(l, -kOutLimit, kOutLimit));
            outR[s] = float(std::clamp(r, -kOutLimit, kOutLimit));
        }
        for (; e < nev; ++e) note(ev[e]);  // past the block's end: take them now rather than lose a note off
        // Keep node outputs finite so one bad sample doesn't stay in the graph.
        for (auto& vo : out_) for (auto& o : vo) for (double& x : o) if (!std::isfinite(x)) x = 0;
        for (auto& o : postOut_) for (double& x : o) if (!std::isfinite(x)) x = 0;
    }

    int sounding() const {
        int n = 0;
        for (const Voice& x : vox_) n += x.on;
        return n;
    }

    // The modulation steps made since the last call (DEV-13): out[m * maxSteps + k] for output m, step k. Returns the
    // steps; at most maxSteps (a longer run keeps its last ones' place, the newest value in the last).
    // Each display's lowest and highest since the last call (NaN for none), two floats a display; an XY pad's are
    // its two knobs' values. Returns the floats written.
    int takeShown(float* out, int max) DAW_NONBLOCKING {
        const int n = std::min(int(prog->shows.size()), max / 2);
        for (int d = 0; d < n; ++d) {
            const auto& sh = prog->shows[size_t(d)];
            if (sh.x >= 0) { out[2 * d] = vals[size_t(sh.x)].load(std::memory_order_relaxed); out[2 * d + 1] = vals[size_t(sh.y)].load(std::memory_order_relaxed); continue; }
            const bool any = shown_[d][0] <= shown_[d][1];
            out[2 * d] = any ? shown_[d][0] : NAN;
            out[2 * d + 1] = any ? shown_[d][1] : NAN;
            shown_[d][0] = INFINITY, shown_[d][1] = -INFINITY;
        }
        return 2 * n;
    }
    // The Inside window's taps since the last call: [blocks n, each block's peak…, inputs k, each input's lowest and
    // highest…, the output's lowest and highest] (NaN for a pick that didn't run). Returns the floats written.
    int takeTaps(float* out, int max) DAW_NONBLOCKING {
        const int n = int(prog->nodes.size()), k = nPickIn_;
        if (max < n + 5 + 2 * k) return 0;
        int w = 0;
        out[w++] = float(n);
        for (int i = 0; i < n; ++i) { out[w++] = tapPeak_[i]; tapPeak_[i] = 0; }
        out[w++] = float(k);
        const bool ran = pickOut_[0] <= pickOut_[1];
        for (int j = 0; j < k; ++j) { out[w++] = ran ? pickIn_[j][0] : NAN; out[w++] = ran ? pickIn_[j][1] : NAN; pickIn_[j][0] = INFINITY, pickIn_[j][1] = -INFINITY; }
        out[w++] = ran ? pickOut_[0] : NAN, out[w++] = ran ? pickOut_[1] : NAN;
        pickOut_[0] = INFINITY, pickOut_[1] = -INFINITY;
        nPickIn_ = 0;
        // Then each block's values as they are now, for the numbers beside its math and its picture: [blocks m, then
        // per block: inputs k, its output, each input…] (NaN for a block that didn't run since the last call). As
        // many blocks as fit.
        const int mAt = w++;
        int m = 0;
        for (int i = 0; i < n; ++i) {
            const int ki = tapK_[i];
            if (w + 2 + ki > max) break;
            out[w++] = float(ki);
            out[w++] = tapRan_[i] ? tapVal_[i][0] : NAN;
            for (int j = 0; j < ki; ++j) out[w++] = tapRan_[i] ? tapVal_[i][1 + j] : NAN;
            tapRan_[i] = false;
            ++m;
        }
        out[mAt] = float(m);
        return w;
    }
    int takeMods(float* out, int nMods, int maxSteps) DAW_NONBLOCKING {
        const int n = std::min(nStep_, maxSteps), nm = std::min(nMods, int(prog->mods.size()));
        for (int m = 0; m < nm; ++m)
            for (int k = 0; k < n; ++k) out[m * maxSteps + k] = modVals_[m][k];
        nStep_ = 0;
        return n;
    }

    // A MIDI device's notes made since the last call, frames counted from then; at most `max`.
    int takeMade(MidiEvent* out, int max) DAW_NONBLOCKING {
        const int n = std::min(nMade_, max);
        for (int i = 0; i < n; ++i) out[i] = made_[i];
        nMade_ = 0;
        madeBase_ = 0;
        return n;
    }
    // A new version of a MIDI device takes over what the old one still owes: its scheduled notes, the notes it made
    // that are still on (their offs), and the notes held for its arp.
    void adoptNotes(Runtime& o) DAW_NONBLOCKING {
        if (!prog->midi || !o.prog->midi) return;
        for (int i = 0; i < o.nq_; ++i) if (nq_ < kQueue) q_[nq_++] = o.q_[i];
        owed_ = 0;
        for (int i = 0; i < 128; ++i) in_[i] = o.in_[i], owed_ += in_[i].on ? in_[i].n : 0;
        nHeld_ = o.nHeld_;
        seqStep_ = o.seqStep_, seqNote_ = o.seqNote_, seqVel_ = o.seqVel_;
        // A state of the same name keeps what it holds (a new version mid-phrase still knows the last note).
        for (size_t i = 0; i < prog->states.size(); ++i)
            for (size_t j = 0; j < o.prog->states.size(); ++j)
                if (prog->states[i].first == o.prog->states[j].first) state_[i] = o.state_[j];
        for (int i = 0; i < nHeld_; ++i) held_[i] = o.held_[i];
        now_ = o.now_;
        nMade_ = o.nMade_;
        madeBase_ = o.madeBase_;
        for (int i = 0; i < nMade_; ++i) made_[i] = o.made_[i];
        std::memcpy(sounding_, o.sounding_, sizeof sounding_);
        std::memcpy(startAt_, o.startAt_, sizeof startAt_);
    }

private:
    // ---- MIDI devices (DEV-12) ----
    // A key can owe all of its notes. The queue stays at 1024 (what one played note can take into it, and the cost
    // of putting a note in order, stay where they were with 16 repeats); a note that doesn't fit isn't sent.
    static constexpr int kQueue = 1024, kPerNote = kRuleNotes;
    static constexpr double kMerge = 0.02;  // s: a note on a sounding pitch this soon after it joins it
    // `key`: the played key + 1 whose release stops it (a hold rule's note), 0 none; `id` pairs a note's on and off.
    struct Sched { double at; uint8_t st, d1, d2, key = 0; uint32_t id = 0; };
    struct Played {
        bool on = false; uint8_t ch = 0, vel = 0; int n = 0; double start = 0;
        uint8_t pitch[kPerNote]; bool hold[kPerNote]; double delay[kPerNote];
    };
    struct Held { uint8_t pitch, vel, ch; };
    Sched q_[kQueue];
    int nq_ = 0;
    Played in_[128];
    Held held_[32];
    int nHeld_ = 0;
    double now_ = 0;       // samples since this device started
    long arpStep_ = -1;     // the last arp step played
    long seqStep_ = LONG_MIN;  // the last seq step played
    double state_[kMaxStates] = {};  // a MIDI device's states (Program::states), set by its rules' sets
    int seqNote_ = 60, seqVel_ = 100;  // the last key played, for a seq's steps
    int arpAt_ = 0;         // where the arp is in its order
    MidiEvent made_[kMaxEvents];
    int nMade_ = 0, madeBase_ = 0;
    int owed_ = 0;                    // offs the held keys will need (their notes' count)
    uint32_t nextId_ = 0;              // the last note pair's id
    uint16_t sounding_[16][128] = {};  // notes made and not yet ended, per channel and pitch (at most kQueue)
    double startAt_[16][128] = {};     // when each pitch last started (now_'s frames)

    // The offs owed to held keys keep their room: anything else goes in only past it, so a key's release always fits.
    void schedule(double at, uint8_t st, uint8_t d1, uint8_t d2, uint8_t key = 0, uint32_t id = 0) DAW_NONBLOCKING {
        if (nq_ >= kQueue || ((st & 0xF0) != 0x80 && nq_ + owed_ >= kQueue)) return;
        int i = nq_++;
        while (i > 0 && q_[i - 1].at > at) { q_[i] = q_[i - 1]; --i; }  // in time order; equal times keep theirs
        q_[i] = {at, st, d1, d2, key, id};
    }
    // A key let go at `at`: its hold rules' notes that would start after it don't, nor do their offs.
    void stopHeld(int pitch, double at) DAW_NONBLOCKING {
        const uint8_t key = uint8_t(pitch + 1);
        bool any = false;
        for (int i = 0; i < nq_; ++i) {
            Sched& q = q_[i];
            if (q.key != key || (q.st & 0xF0) != 0x90 || q.at <= at) continue;
            any = true;
            q.st = 0;  // gone
            if (q.id == 0) continue;
            for (int j = i + 1; j < nq_; ++j) if (q_[j].id == q.id && (q_[j].st & 0xF0) == 0x80) { q_[j].st = 0; break; }
        }
        if (!any) return;
        int w = 0;
        for (int i = 0; i < nq_; ++i) if (q_[i].st != 0) q_[w++] = q_[i];
        nq_ = w;
    }
    double beats(double b, double bpm) const { return std::clamp(b, 0.0, 64.0) * 60.0 / std::max(bpm, 1.0) * sr_; }
    double rnd01() DAW_NONBLOCKING { rnd_ ^= rnd_ << 13; rnd_ ^= rnd_ >> 17; rnd_ ^= rnd_ << 5; return double(rnd_) / 4294967296.0; }
    uint32_t rnd_ = 0x2545F491u;

    // A played (or arp) note through every rule: the notes it makes, at `at`. `len` > 0 schedules their offs too (an
    // arp step, a release); else they are remembered on the played note for its off. `released`: the key's release
    // (only `r` rules play, each note as long as the key was held unless it has its own length).
    void fire(const Program& p, Vals& v, int pitch, int vel, uint8_t ch, double at, double bpm, double len, bool released = false) DAW_NONBLOCKING {
        Played* pl = len > 0 ? nullptr : &in_[pitch];
        if (pl) { pl->on = true; pl->ch = ch; pl->vel = uint8_t(vel); pl->n = 0; pl->start = at; }
        for (const NodeDesc& r : p.nodes) {
            if (r.kind != kRule || ((r.sub & kRuleRelease) != 0) != released) continue;
            // A hold rule's notes from a played key stop with it (an arp step's or a release's are timed already).
            const uint8_t key = (r.sub & kRuleHold) && pl ? uint8_t(pitch + 1) : 0;
            const int reps = int(std::clamp(r.optNum, 1.0, double(kMaxRepeats)));
            for (int k = 0; k < reps; ++k) {
                v.note = pitch;
                v.vel = vel / 127.0;
                v.k = k;
                v.rnd = rnd01();
                if (evalExpr(r.in[3], v, 0) == 0) continue;
                const double pv = evalExpr(r.in[0], v, 0), vv = evalExpr(r.in[1], v, 0);
                const int np = int(std::lround(std::clamp(pv, 0.0, 127.0)));
                const int nv = int(std::lround(std::clamp(vv, 0.0, 1.0) * 127));
                if (nv < 1) continue;
                const double d = beats(evalExpr(r.in[2], v, 0), bpm);
                // Its own length in beats (0: as long as the played note, or the arp step).
                const double own = beats(evalExpr(r.in[4], v, 0), bpm);
                // Room for its note-off too, else the note isn't sent (an on with no off would hang): two entries
                // either way, the off queued now or owed to the key.
                const bool timed = own > 0 || len > 0;
                if (nq_ + owed_ + 2 > kQueue || (!timed && pl->n >= kPerNote)) continue;
                const uint32_t id = timed ? (++nextId_ == 0 ? ++nextId_ : nextId_) : 0;
                schedule(at + d, uint8_t(0x90 | ch), uint8_t(np), uint8_t(nv), key, id);
                if (own > 0) schedule(at + d + std::max(1.0, own), uint8_t(0x80 | ch), uint8_t(np), 0, key, id);
                else if (len > 0) schedule(at + d + len, uint8_t(0x80 | ch), uint8_t(np), 0, key, id);
                else { pl->pitch[pl->n] = uint8_t(np); pl->hold[pl->n] = key != 0; pl->delay[pl->n] = d; ++pl->n; ++owed_; }
                // Its sets, after the note it made: all worked out first, then stored (each reads the states as they were).
                if (!r.sets.empty()) {
                    v.made = np;
                    double nv2[kMaxStates];
                    const size_t ns = std::min(r.sets.size(), size_t(kMaxStates));
                    for (size_t j = 0; j < ns; ++j) nv2[j] = evalExpr(r.in[size_t(kKindInfo[kRule].inputs) + j], v, 0);
                    for (size_t j = 0; j < ns; ++j) if (std::isfinite(nv2[j])) state_[r.sets[j]] = nv2[j];
                }
            }
        }
    }
    // A key let go: its notes' offs, its hold rules' notes still to come stopped, and with `play` its `r` rules.
    void release(const Program& p, Vals& v, int pitch, double at, double bpm, bool play) DAW_NONBLOCKING {
        Played& pl = in_[pitch];
        if (!pl.on) return;
        owed_ -= pl.n;
        stopHeld(pitch, at);
        // A hold rule's note that hadn't started was taken out above: it gets no off.
        for (int i = 0; i < pl.n; ++i)
            if (!pl.hold[i] || pl.start + pl.delay[i] <= at) schedule(at + pl.delay[i], uint8_t(0x80 | pl.ch), pl.pitch[i], 0);
        pl.on = false;
        pl.n = 0;
        if (play) fire(p, v, pitch, pl.vel, pl.ch, at, bpm, std::max(1.0, at - pl.start), true);
    }

    void notes(int frames, const BlockTime& t, const MidiEvent* ev, int nev, const double* params) DAW_NONBLOCKING {
        const Program& p = *prog;
        const NodeDesc* arp = nullptr;
        const NodeDesc* seq = nullptr;
        for (const auto& n : p.nodes) { if (n.kind == kArp) arp = &n; if (n.kind == kSeq) seq = &n; }
        Vals v{params, nullptr, {0, 0}, {0, 0}, sr_, 0};
        v.bpm = t.bpm > 0 ? t.bpm : 120;
        v.tabs = &p.tables;
        v.state = state_;
        const double q0 = quartersOf(t), qps = t.bpm / 60.0 / t.rate;
        for (int e = 0; e < nev; ++e) {
            const MidiEvent& m = ev[e];
            const double at = now_ + std::clamp(m.frame, 0, frames - 1);
            const int type = m.status & 0xF0, pitch = m.data1 & 0x7F;
            v.beat = q0 + m.frame * qps;
            if (seq && (type == 0x90 || type == 0x80)) {
                // A seq plays on its own: a key only sets the note and velocity its steps read.
                if (type == 0x90 && m.data2 > 0) seqNote_ = pitch, seqVel_ = m.data2 & 0x7F;
            } else if (type == 0x90 && m.data2 > 0) {
                if (arp) {
                    if (nHeld_ < 32) held_[nHeld_++] = {uint8_t(pitch), uint8_t(m.data2 & 0x7F), uint8_t(m.status & 0x0F)};
                } else {
                    release(p, v, pitch, at, t.bpm, true);  // the same key again: let the last one go first
                    fire(p, v, pitch, m.data2 & 0x7F, uint8_t(m.status & 0x0F), at, t.bpm, 0);
                }
            } else if (type == 0x80 || type == 0x90) {
                if (arp) {
                    for (int i = 0; i < nHeld_; ++i)
                        if (held_[i].pitch == pitch) { for (int j = i; j + 1 < nHeld_; ++j) held_[j] = held_[j + 1]; --nHeld_; break; }
                } else {
                    release(p, v, pitch, at, t.bpm, true);
                }
            } else if (type == 0xB0 && (m.data1 == 120 || m.data1 == 123)) {
                // Everything off: what it owes goes out now, nothing waits.
                int w = 0;
                for (int i = 0; i < nq_; ++i) if ((q_[i].st & 0xF0) == 0x80) q_[w++] = q_[i];
                nq_ = w;
                for (int i = 0; i < 128; ++i) release(p, v, i, at, t.bpm, false);
                for (int i = 0; i < nq_; ++i) q_[i].at = at;
                nHeld_ = 0;
                schedule(at, m.status, m.data1, m.data2);
            } else {
                schedule(at, m.status, m.data1, m.data2);  // the pedal, bends, controllers: through as they are
            }
        }
        if (arp && nHeld_ > 0) {
            for (int s = 0; s < frames; ++s) {
                v.beat = q0 + s * qps;
                const double rate = std::clamp(evalExpr(arp->in[0], v, 0), 1.0 / 64, 16.0);
                const long step = long(std::floor(v.beat / rate + 1e-9));
                if (step == arpStep_) continue;
                arpStep_ = step;
                // The order: held notes sorted (or as played), over `octaves`.
                Held sorted[32];
                for (int i = 0; i < nHeld_; ++i) sorted[i] = held_[i];
                if (!daw::rtIs(arp->option, "played")) std::sort(sorted, sorted + nHeld_, [](const Held& a, const Held& b) { return a.pitch < b.pitch; });
                const int oct = int(std::clamp(std::lround(evalExpr(arp->in[1], v, 0)), 1L, 4L));
                const int len = nHeld_ * oct;
                int i;
                if (daw::rtIs(arp->option, "random")) i = int(rnd01() * len) % len;
                else if (daw::rtIs(arp->option, "down")) i = len - 1 - arpAt_ % len;
                else if (daw::rtIs(arp->option, "updown") && len > 1) { const int c = arpAt_ % (2 * len - 2); i = c < len ? c : 2 * len - 2 - c; }
                else i = arpAt_ % len;
                v.step = double(arpAt_);
                ++arpAt_;
                const Held& h = sorted[i % nHeld_];
                const int pitch = std::min(127, h.pitch + 12 * (i / nHeld_));
                const double gate = std::clamp(evalExpr(arp->in[2], v, 0), 0.05, 1.0);
                fire(p, v, pitch, h.vel, h.ch, now_ + s, t.bpm, std::max(1.0, beats(rate * gate, t.bpm)));
            }
        } else if (arp) {
            arpStep_ = -1;
            arpAt_ = 0;
        }
        // A seq's steps: one every `rate` beats of the song while it plays, each through the rules as an arp step is.
        if (seq && t.playing) {
            for (int s = 0; s < frames; ++s) {
                v.beat = q0 + s * qps;
                const double rate = std::clamp(evalExpr(seq->in[0], v, 0), 1.0 / 64, 16.0);
                const long step = long(std::floor(v.beat / rate + 1e-9));
                if (step == seqStep_) continue;
                seqStep_ = step;
                const long n = std::clamp(std::lround(evalExpr(seq->in[1], v, 0)), 1L, 256L);
                v.k = v.step = double(((step % n) + n) % n);  // `vk` too: a seq's step before `vt`
                v.note = seqNote_;
                v.vel = seqVel_ / 127.0;
                v.rnd = rnd01();
                if (evalExpr(seq->in[5], v, 0) == 0) continue;
                const int np = int(std::lround(std::clamp(evalExpr(seq->in[2], v, 0), 0.0, 127.0)));
                const int nv = int(std::lround(std::clamp(evalExpr(seq->in[3], v, 0), 0.0, 1.0) * 127));
                if (nv < 1) continue;
                const double lb = evalExpr(seq->in[4], v, 0);
                fire(p, v, np, nv, 0, now_ + s, t.bpm, std::max(1.0, beats(lb > 0 ? lb : rate * 0.5, t.bpm)));
            }
        } else if (seq) {
            seqStep_ = LONG_MIN;  // stopped: the first step plays again when the song does
        }
        // What is due in this block goes out, at its frame; the rest waits.
        int done = 0;
        // Notes on one pitch that overlap (an echo over its note, repeats): the second starts it again and only the
        // last note-off ends it, so no note is cut by another's end. One that comes within kMerge of the note it
        // overlaps (a chord's note and a key on the same pitch, a bounce landing on the last) joins it instead: one
        // note lasting to the later end, never a note cut to nothing.
        // A full block's worth made: the rest waits for the next block (nothing is dropped, the counts stay true).
        while (done < nq_ && q_[done].at < now_ + frames && nMade_ + 2 <= kMaxEvents) {
            const Sched& q = q_[done++];
            const int32_t f = int32_t(madeBase_ + std::max(0, int(q.at - now_)));
            const int type = q.st & 0xF0;
            uint16_t& n = sounding_[q.st & 0x0F][q.d1 & 0x7F];
            if (type == 0x90 && q.d2 > 0) {
                double& began = startAt_[q.st & 0x0F][q.d1 & 0x7F];
                if (n > 0 && q.at - began < kMerge * sr_) { ++n; continue; }
                if (n > 0 && nMade_ < kMaxEvents) made_[nMade_++] = {f, uint8_t(0x80 | (q.st & 0x0F)), q.d1, 0, 0};
                ++n;
                began = q.at;
            } else if (type == 0x80 || type == 0x90) {
                if (n > 1) { --n; continue; }
                n = 0;
            }
            if (nMade_ < kMaxEvents) made_[nMade_++] = {f, q.st, q.d1, q.d2, 0};
        }
        for (int i = done; i < nq_; ++i) q_[i - done] = q_[i];
        nq_ -= done;
        now_ += frames;
        madeBase_ += frames;
    }

    double sr_;
    std::vector<double> cache_;  // Program::pre's values (sized when it loads)
    double smooth_[kMaxParams] = {};
    double smoothCoef_ = 0;
    double steal_[2] = {0, 0}, stealCoef_ = 0;
    std::vector<std::vector<NodeState>> st_;                 // a voice's blocks (one voice for an effect)
    std::vector<std::vector<std::array<double, 2>>> out_;
    std::vector<NodeState> postSt_;                          // an instrument's post stage (its nodes only), once
    std::vector<std::array<double, 2>> postOut_;
    std::vector<NodeState>* cur_ = nullptr;                  // the nodes `step` runs now (a grain reads its record's)
    std::vector<Voice> vox_;
    float modVals_[kMaxMods][kModSteps] = {};
    float shown_[8][2] = {{INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY},
                          {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}};
    float tapPeak_[kMaxNodes] = {};
    float tapVal_[kMaxNodes][kMaxSlots + 1] = {};  // each block's output and inputs, last sample (Inside's numbers)
    uint8_t tapK_[kMaxNodes] = {};
    bool tapRan_[kMaxNodes] = {};
    float pickIn_[kMaxSlots][2] = {{INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY},
                                   {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}, {INFINITY, -INFINITY}};
    float pickOut_[2] = {INFINITY, -INFINITY};
    int nPickIn_ = 0;
    int nStep_ = 0;
    bool sustain_ = false;
    double bend_ = 0;  // semitones, ±2
    // MPE (DEV-16): channels 2-16 bend their own notes ±48 (MPE's default), and carry pressure and slide (CC 74).
    std::array<double, 16> chBend_{}, chPress_{}, chSlide_{};
    std::array<double, 128> cc_{};  // the controllers heard last (cc(n) in exprs)
    // A modulator's view of what's played (DEV-18).
    std::array<bool, 128> keys_{};
    int down_ = 0, lastNote_ = 60, lastCh_ = 0;
    double lastVel_ = 0;
    uint64_t clock_ = 0;

    // Program::pre's values for the knobs as they are now (the main thread allocated the room).
    void cacheParts(const Vals& v) DAW_NONBLOCKING {
        const auto& pre = prog->pre;
        for (size_t i = 0; i < pre.size(); ++i) cache_[i] = evalExpr(pre[i], v, 0);
    }

    // One sample of the graph for one voice: the blocks' outputs into `out`, the device's output returned.
    // `from`..`to` are the nodes it runs (an instrument's voice or its post stage), `output` the one it returns.
    const std::array<double, 2>& step(const Program& p, Vals& v, std::vector<NodeState>& st, std::vector<std::array<double, 2>>& out,
                                      size_t from, size_t to, int output) DAW_NONBLOCKING {
        const size_t nn = to;
        double inv[kMaxSlots][2];
        cur_ = &st;
        // A delay plays what it was given before: its output comes first, so blocks may feed back through it.
        for (size_t n = from; n < nn; ++n) {
            NodeState& ns = st[n];
            if (int(n) == inside.bypass) continue;  // bypassed: what read it hears last sample's input, not its delay
            if (p.nodes[n].kind == kDelay) for (int c = 0; c < 2; ++c) out[n][c] = read(ns, c, ns.last[c]);
            if (p.nodes[n].kind == kHistory) out[n] = {ns.last[0], ns.last[1]};
        }
        // Delays take their input last, once every block has this sample, whatever order they were written in.
        for (int pass = 0; pass < 2; ++pass) {
            for (size_t n = from; n < nn; ++n) {
                const NodeDesc& nd = p.nodes[n];
                if (late(nd.kind) != (pass == 1)) continue;
                const int k = int(nd.in.size());
                for (int j = 0; j < k; ++j) {
                    const Expr& x = nd.in[j];
                    switch (nd.mode[size_t(j)]) {
                        case 2: inv[j][0] = inv[j][1] = x[0].op == oConst ? x[0].k : v.cache[x[0].i]; break;
                        case 1: inv[j][0] = inv[j][1] = evalExpr(x, v, 0); break;
                        default: inv[j][0] = evalExpr(x, v, 0), inv[j][1] = evalExpr(x, v, 1);
                    }
                }
                run(nd, st[n], inv, out[n]);
                if (int(n) == inside.bypass) {
                    const int th = inside.through;
                    out[n] = th >= 0 && th < k ? std::array<double, 2>{inv[th][0], inv[th][1]} : std::array<double, 2>{0.0, 0.0};
                }
                if (inside.tap) {
                    tapPeak_[n] = std::max(tapPeak_[n], float(std::max(std::fabs(out[n][0]), std::fabs(out[n][1]))));
                    tapK_[n] = uint8_t(k), tapRan_[n] = true, tapVal_[n][0] = float(out[n][0]);
                    for (int j = 0; j < k; ++j) tapVal_[n][1 + j] = float(inv[j][0]);
                    if (int(n) == inside.pick) {
                        nPickIn_ = k;
                        for (int j = 0; j < k; ++j) { pickIn_[j][0] = std::min(pickIn_[j][0], float(inv[j][0])); pickIn_[j][1] = std::max(pickIn_[j][1], float(inv[j][0])); }
                        pickOut_[0] = std::min(pickOut_[0], float(out[n][0])), pickOut_[1] = std::max(pickOut_[1], float(out[n][0]));
                    }
                }
            }
        }
        return output >= 0 && size_t(output) < out.size() ? out[size_t(output)] : kNoBlock;
    }

    void clearVoice(size_t k) DAW_NONBLOCKING { clearState(st_[k], out_[k]); }
    void clearState(std::vector<NodeState>& st, std::vector<std::array<double, 2>>& out) DAW_NONBLOCKING {
        for (size_t i = 0; i < st.size(); ++i) {
            NodeState& s = st[i];
            // Delays, combs, allpasses and records may hold seconds: they forget what they took (filled, held) instead of
            // a pass over every sample on the audio thread (a live grain reads no further back than `held`). A pluck's
            // period is filled again when it is plucked.
            if (i < prog->nodes.size() && prog->nodes[i].kind == kPluck) for (auto& b : s.buf) std::fill(b.begin(), b.end(), 0.0f);
            s.filled = 0, s.w = 0;
            s.ic1[0] = s.ic1[1] = s.ic2[0] = s.ic2[1] = 0;
            s.level = s.gr = s.held = 0;
            s.stage = 0;
            s.last[0] = s.last[1] = 0;
            s.prevTrig = 0;
            s.phase = 0;
            std::memset(s.z, 0, sizeof s.z);
            for (auto& g : s.grains) g.on = false;
            std::fill(s.hb.begin(), s.hb.end(), 0.0);
            s.w = 0;
        }
        for (auto& o : out) o = {0, 0};
    }

    // A note message: on takes a free voice (else the one let go longest, else the oldest); off lets go, or leaves it
    // to the pedal; CC 64 is the pedal, 120 and 123 stop everything, pitch bend ±2 semitones.
    void note(const MidiEvent& m) DAW_NONBLOCKING {
        const int type = m.status & 0xF0;
        if (type == 0xB0) cc_[size_t(m.data1 & 0x7F)] = (m.data2 & 0x7F) / 127.0;
        if (!prog->instrument) { if (prog->modulator) heard(m); return; }
        if (type == 0x90 && m.data2 > 0) {
            size_t pick = vox_.size();
            for (size_t k = 0; k < vox_.size() && pick == vox_.size(); ++k) if (!vox_[k].on) pick = k;
            if (pick == vox_.size()) {
                double longest = -1;
                for (size_t k = 0; k < vox_.size(); ++k) if (!vox_[k].key && !vox_[k].pedal && vox_[k].sinceOff > longest) { longest = vox_[k].sinceOff; pick = k; }
            }
            if (pick == vox_.size()) {
                uint64_t oldest = UINT64_MAX;
                for (size_t k = 0; k < vox_.size(); ++k) if (vox_[k].born < oldest) { oldest = vox_[k].born; pick = k; }
            }
            // One voice with a key still down: legato, as a mono synth plays it. The voice keeps its state (an env
            // doesn't start again, a `slew` on `freq` glides) and takes the new note.
            if (vox_.size() == 1 && vox_[0].on && vox_[0].key) {
                Voice& x = vox_[0];
                x.note = int(m.data1 & 0x7F);
                x.vel = (m.data2 & 0x7F) / 127.0;
                x.ch = m.status & 0x0F;
                x.pedal = false;
                return;
            }
            if (vox_[pick].on) {
                steal_[0] += vox_[pick].last[0], steal_[1] += vox_[pick].last[1];
                clearVoice(pick);
            }
            vox_[pick] = Voice{int(m.data1 & 0x7F), (m.data2 & 0x7F) / 127.0, true, true, false, clock_, 0, 0, m.status & 0x0F, 0, {0, 0}};
        } else if (type == 0x80 || type == 0x90) {
            // One note-off lets go of one voice of that pitch and channel (the oldest): overlapping notes on a pitch
            // each end on their own off.
            Voice* first = nullptr;
            for (Voice& x : vox_)
                if (x.on && x.key && x.note == int(m.data1 & 0x7F) && x.ch == (m.status & 0x0F) && (!first || x.born < first->born))
                    first = &x;
            if (first) { first->key = false; first->pedal = sustain_; }
        } else if (type == 0xB0 && m.data1 == 64) {
            sustain_ = m.data2 >= 64;
            if (!sustain_) for (Voice& x : vox_) x.pedal = false;
        } else if (type == 0xB0 && (m.data1 == 120 || m.data1 == 123)) {
            for (size_t k = 0; k < vox_.size(); ++k) {
                vox_[k].key = vox_[k].pedal = false;
                if (m.data1 == 120 && vox_[k].on) { vox_[k].on = false; clearVoice(k); }
            }
            sustain_ = false;
        } else if (type == 0xE0) {
            const double b = (double((m.data2 & 0x7F) << 7 | (m.data1 & 0x7F)) - 8192.0) / 8192.0;
            if ((m.status & 0x0F) == 0) bend_ = b * 2.0;
            else chBend_[size_t(m.status & 0x0F)] = b * 48.0;
        } else if (type == 0xD0) {
            chPress_[size_t(m.status & 0x0F)] = (m.data1 & 0x7F) / 127.0;
        } else if (type == 0xA0) {
            for (Voice& x : vox_) if (x.on && x.note == int(m.data1 & 0x7F) && x.ch == (m.status & 0x0F)) x.press = (m.data2 & 0x7F) / 127.0;
        } else if (type == 0xB0 && m.data1 == 74) {
            chSlide_[size_t(m.status & 0x0F)] = (m.data2 & 0x7F) / 127.0;
        }
    }

    // A modulator hears the track's notes (DEV-18): keys down, the last note and its channel's bend, pressure, slide.
    void heard(const MidiEvent& m) DAW_NONBLOCKING {
        const int type = m.status & 0xF0, ch = m.status & 0x0F, n = m.data1 & 0x7F;
        if (type == 0x90 && m.data2 > 0) {
            if (!keys_[size_t(n)]) ++down_;
            keys_[size_t(n)] = true;
            lastNote_ = n, lastVel_ = (m.data2 & 0x7F) / 127.0, lastCh_ = ch;
        } else if (type == 0x80 || type == 0x90) {
            if (keys_[size_t(n)]) --down_;
            keys_[size_t(n)] = false;
        } else if (type == 0xB0 && m.data1 == 64) sustain_ = m.data2 >= 64;
        else if (type == 0xB0 && (m.data1 == 120 || m.data1 == 123)) { keys_.fill(false); down_ = 0; sustain_ = false; }
        else if (type == 0xB0 && m.data1 == 74) chSlide_[size_t(ch)] = (m.data2 & 0x7F) / 127.0;
        else if (type == 0xD0) chPress_[size_t(ch)] = (m.data1 & 0x7F) / 127.0;
        else if (type == 0xE0) {
            const double b = (double((m.data2 & 0x7F) << 7 | (m.data1 & 0x7F)) - 8192.0) / 8192.0;
            if (ch == 0) bend_ = b * 2.0; else chBend_[size_t(ch)] = b * 48.0;
        }
    }

    double read(const NodeState& ns, int c, double ms) const DAW_NONBLOCKING {
        const auto& b = ns.buf[c];
        const double len = double(b.size());
        const double want = ms * 0.001 * sr_;
        const double d = std::isfinite(want) ? std::clamp(want, 1.0, len - 2) : 1.0;  // NaN would make the index undefined
        double pos = ns.w - d;
        while (pos < 0) pos += len;
        const size_t i0 = size_t(pos) % b.size(), i1 = (i0 + 1) % b.size();
        const double f = pos - std::floor(pos);
        // Ages: i0 is ceil(d) samples back, i1 floor(d); what was written before the last clear is silence.
        const double a0 = double(ns.filled) >= std::ceil(d) ? b[i0] : 0.0, a1 = double(ns.filled) >= std::floor(d) ? b[i1] : 0.0;
        return a0 + (a1 - a0) * f;
    }
    static void write(NodeState& ns, int c, double x) DAW_NONBLOCKING {
        ns.buf[c][size_t(ns.w)] = std::isfinite(x) ? float(std::clamp(x, -kOutLimit * 4, kOutLimit * 4)) : 0.0f;
    }
    static void advance(NodeState& ns) DAW_NONBLOCKING {
        if (++ns.w >= int(ns.buf[0].size())) ns.w = 0;
        if (ns.filled < int64_t(ns.buf[0].size())) ++ns.filled;
    }
    // One cycle of a basic shape at phase ph (0..1): 0 sine, 1 tri, 2 saw, 3 square; saw and square PolyBLEP'd
    // (Välimäki and Huovilainen, 2007): no aliasing worth hearing up to a few kHz.
    static double wave(int shape, double ph, double dt, double pw) DAW_NONBLOCKING {
        const auto blep = [dt](double x) {
            if (dt <= 0) return 0.0;
            if (x < dt) { x /= dt; return x + x - x * x - 1; }
            if (x > 1 - dt) { x = (x - 1) / dt; return x * x + x + x + 1; }
            return 0.0;
        };
        if (shape == 0) return std::sin(2 * kPi * ph);
        if (shape == 1) return 1 - 4 * std::fabs(ph - 0.5);
        if (shape == 3) {
            pw = std::clamp(pw, 0.01, 0.99);
            double q = ph - pw;
            q -= std::floor(q);
            return (ph < pw ? 1.0 : -1.0) + blep(ph) - blep(q);
        }
        return 2 * ph - 1 - blep(ph);
    }
    // Analog drift: a slow random wander, -1..1, a new aim about every quarter second.
    double drift(NodeState& s) DAW_NONBLOCKING {
        s.ic2[1] += 1 / sr_;
        if (s.ic2[1] >= 0.25) { s.ic2[1] = 0; s.gr = rnd(s); }
        s.level += (s.gr - s.level) * (8 / sr_);
        return s.level;
    }
    // A sample's value at a fractional frame, both channels (a mono one in each), straight between frames.
    static void readSample(const SampleData& sd, double pos, bool wrap, std::array<double, 2>& out) DAW_NONBLOCKING {
        const size_t n = sd.frames();
        const size_t i0 = size_t(pos) % n;
        const size_t i1 = i0 + 1 < n ? i0 + 1 : (wrap ? 0 : i0);
        const double f = pos - std::floor(pos);
        for (int c = 0; c < 2; ++c) {
            const size_t ch = size_t(std::min(c, sd.channels - 1));
            const double a = sd.pcm[i0 * size_t(sd.channels) + ch], b = sd.pcm[i1 * size_t(sd.channels) + ch];
            out[size_t(c)] = a + (b - a) * f;
        }
    }
    // Grains of a record block's buffer (`grain` with a source): up to kGrains at once, each starting `pos` (0..1 of
    // the record's seconds; no further back than it holds yet) behind the write head and kept clear of it, so a granular delay or freeze runs on live input.
    // While the record records, the head moves on; once it stops, grains read behind where it stopped (a freeze).
    void liveGrains(NodeState& s, const NodeState& rs, const double (*in)[2], std::array<double, 2>& out) DAW_NONBLOCKING {
        const double held = rs.held, cap = double(rs.buf[0].size()) - 2;
        out[0] = out[1] = 0;
        if (held < 4 || cap < 4) return;
        const double size = std::clamp(in[1][0], 5.0, 2000.0), density = std::clamp(in[2][0], 0.0, 400.0);
        const double speed = std::clamp(in[3][0], -8.0, 8.0), spray = std::clamp(in[4][0], 0.0, 1.0), spread = std::clamp(in[5][0], 0.0, 1.0);
        const bool moving = rs.stage == 2;
        s.level += density / sr_;
        if (s.level >= 1) {
            s.level -= std::floor(s.level);
            for (auto& g : s.grains) {
                if (g.on) continue;
                const double len = std::min(size * 0.001 * sr_, held * 0.5);
                // How far behind the head it starts: never where the head will pass it (faster than 1) nor where the
                // head writes over it (slower), within what the buffer holds.
                const double lo = 2 + (moving ? std::max(0.0, (speed - 1) * len) : std::max(0.0, speed * len));
                const double hi = held - 2 - (moving ? std::max(0.0, (1 - speed) * len) : std::max(0.0, -speed * len));
                const double behind = std::clamp(std::clamp(in[0][0] + spray * rnd(s) * 0.5, 0.0, 1.0) * cap, lo, std::max(lo, hi));
                const double pan = std::clamp(spread * rnd(s), -1.0, 1.0);
                double at = double(rs.w) - behind;
                at -= std::floor(at / held) * held;
                g = {at, speed, 0, std::max(len, 2.0), std::cos((pan + 1) * 0.25 * kPi), std::sin((pan + 1) * 0.25 * kPi), true};
                break;
            }
        }
        const double norm = 1.0 / std::sqrt(std::max(1.0, density * size * 0.001));
        const size_t n = size_t(held);
        double l = 0, r = 0;
        for (auto& g : s.grains) {
            if (!g.on) continue;
            const double w = 0.5 - 0.5 * std::cos(2 * kPi * g.age / g.len);  // Hann
            double p = std::fmod(g.pos, held);
            if (p < 0) p += held;
            const size_t i0 = std::min(size_t(p), n - 1), i1 = i0 + 1 < n ? i0 + 1 : 0;
            const double f = p - std::floor(p);
            l += (rs.buf[0][i0] + (rs.buf[0][i1] - rs.buf[0][i0]) * f) * w * g.l * std::sqrt(2.0);
            r += (rs.buf[1][i0] + (rs.buf[1][i1] - rs.buf[1][i0]) * f) * w * g.r * std::sqrt(2.0);
            g.pos += g.step;
            if (++g.age >= g.len) g.on = false;
        }
        out[0] = l * norm;
        out[1] = r * norm;
    }
    static double rnd(NodeState& ns) DAW_NONBLOCKING {
        ns.rnd ^= ns.rnd << 13; ns.rnd ^= ns.rnd >> 17; ns.rnd ^= ns.rnd << 5;
        return double(ns.rnd) / 2147483648.0 - 1.0;
    }

    void filterCoefs(NodeState& s, const std::string& type, double fc, double q, double db) DAW_NONBLOCKING {
        fc = std::clamp(fc, 10.0, 0.49 * sr_);
        q = std::clamp(q, 0.1, 40.0);
        db = std::clamp(db, -48.0, 48.0);
        if (std::fabs(fc - s.fc) < 1e-6 && std::fabs(q - s.fq) < 1e-6 && std::fabs(db - s.fdb) < 1e-6) return;
        s.fc = fc; s.fq = q; s.fdb = db;
        const double A = std::pow(10.0, db / 40.0);
        double g = std::tan(kPi * fc / sr_), k = 1.0 / q;
        if (daw::rtIs(type, "lowshelf")) g /= std::sqrt(A);
        else if (daw::rtIs(type, "highshelf")) g *= std::sqrt(A);
        else if (daw::rtIs(type, "peak")) k = 1.0 / (q * A);
        s.a1 = 1.0 / (1.0 + g * (g + k));
        s.a2 = g * s.a1;
        s.a3 = g * s.a2;
        s.m0 = 0; s.m1 = 0; s.m2 = 1;  // lp
        if (daw::rtIs(type, "hp")) { s.m0 = 1; s.m1 = -k; s.m2 = -1; }
        else if (daw::rtIs(type, "bp")) { s.m0 = 0; s.m1 = 1; s.m2 = 0; }
        else if (daw::rtIs(type, "notch")) { s.m0 = 1; s.m1 = -k; s.m2 = 0; }
        else if (daw::rtIs(type, "peak")) { s.m0 = 1; s.m1 = k * (A * A - 1); s.m2 = 0; }
        else if (daw::rtIs(type, "lowshelf")) { s.m0 = 1; s.m1 = k * (A - 1); s.m2 = A * A - 1; }
        else if (daw::rtIs(type, "highshelf")) { s.m0 = A * A; s.m1 = k * (1 - A) * A; s.m2 = 1 - A * A; }
    }

    void run(const NodeDesc& nd, NodeState& s, const double (*in)[2], std::array<double, 2>& out) DAW_NONBLOCKING {
        switch (nd.kind) {
            case kGain:
                for (int c = 0; c < 2; ++c) out[c] = in[0][c] * std::pow(10.0, std::clamp(in[1][c], -200.0, 48.0) / 20.0);
                break;
            case kMix:
                for (int c = 0; c < 2; ++c) out[c] = in[0][c] + in[1][c];
                break;
            case kPan: {
                const double a = (std::clamp(in[1][0], -1.0, 1.0) + 1) * 0.25 * kPi;
                out[0] = in[0][0] * std::cos(a) * std::sqrt(2.0);
                out[1] = in[0][1] * std::sin(a) * std::sqrt(2.0);
                break;
            }
            case kFilter: {
                // Andrew Simper's state-variable filter (Cytomic, 2013), coefficients only when they change.
                filterCoefs(s, nd.option, in[1][0], in[2][0], in[3][0]);
                for (int c = 0; c < 2; ++c) {
                    const double v0 = in[0][c], v3 = v0 - s.ic2[c];
                    const double v1 = s.a1 * s.ic1[c] + s.a2 * v3, v2 = s.ic2[c] + s.a2 * s.ic1[c] + s.a3 * v3;
                    s.ic1[c] = 2 * v1 - s.ic1[c];
                    s.ic2[c] = 2 * v2 - s.ic2[c];
                    out[c] = s.m0 * v0 + s.m1 * v1 + s.m2 * v2;
                }
                break;
            }
            case kDelay:
                // Its output was read before the others ran (Runtime::process); now it takes its input.
                for (int c = 0; c < 2; ++c) {
                    write(s, c, in[0][c] + std::clamp(in[2][c], -0.999, 0.999) * out[c]);
                    s.last[c] = in[1][c];
                }
                advance(s);
                break;
            case kAllpass:
                for (int c = 0; c < 2; ++c) {
                    const double g = std::clamp(in[2][c], -0.99, 0.99), d = read(s, c, in[1][c]);
                    const double w = in[0][c] + g * d;
                    write(s, c, w);
                    out[c] = d - g * w;
                }
                advance(s);
                break;
            case kComb:
                for (int c = 0; c < 2; ++c) {
                    const double d = read(s, c, in[1][c]), damp = std::clamp(in[3][c], 0.0, 0.99);
                    s.last[c] = d * (1 - damp) + s.last[c] * damp;
                    write(s, c, in[0][c] + std::clamp(in[2][c], -0.999, 0.999) * s.last[c]);
                    out[c] = d;
                }
                advance(s);
                break;
            case kLfo: {
                double ph;
                if (in[1][0] > 0) {
                    ph = beat_ / in[1][0];  // one cycle every `beats` quarter notes, from the song's position
                } else {
                    s.phase += std::clamp(in[0][0], 0.0, sr_ * 0.5) / sr_;
                    s.phase -= std::floor(s.phase);
                    ph = s.phase;
                }
                ph += in[2][0];
                ph -= std::floor(ph);
                double y;
                if (daw::rtIs(nd.option, "tri")) y = 4 * std::fabs(ph - 0.5) - 1;
                else if (daw::rtIs(nd.option, "saw")) y = 2 * ph - 1;
                else if (daw::rtIs(nd.option, "square")) y = ph < 0.5 ? 1 : -1;
                else if (daw::rtIs(nd.option, "random")) { if (ph < s.prevTrig) s.held = rnd(s); y = s.held; }
                else y = std::sin(2 * kPi * ph);
                s.prevTrig = ph;
                out[0] = out[1] = y;
                break;
            }
            case kEnv: {
                const bool gate = in[0][0] > 0.5;
                const double a = std::max(in[1][0], 0.1), d = std::max(in[2][0], 0.1), sus = std::clamp(in[3][0], 0.0, 1.0), r = std::max(in[4][0], 0.1);
                if (gate && (s.stage == 0 || s.stage == 3)) s.stage = 1;
                if (!gate && s.stage != 0) s.stage = 3;
                if (s.stage == 1) { s.level += 1000.0 / (a * sr_); if (s.level >= 1) { s.level = 1; s.stage = 2; } }
                else if (s.stage == 2) { s.level = std::max(sus, s.level - 1000.0 / (d * sr_)); }
                else if (s.stage == 3) { s.level -= 1000.0 / (r * sr_); if (s.level <= 0) { s.level = 0; s.stage = 0; } }
                out[0] = out[1] = s.level;
                break;
            }
            case kFollower: {
                const double x = std::max(std::fabs(in[0][0]), std::fabs(in[0][1]));
                const double coef = msCoef(x > s.level ? in[1][0] : in[2][0], sr_);
                s.level = x + (s.level - x) * coef;
                out[0] = out[1] = std::min(s.level, 1.0);
                break;
            }
            case kSaturate: {
                const double g = std::pow(10.0, std::clamp(in[1][0], -24.0, 48.0) / 20.0);
                for (int c = 0; c < 2; ++c) {
                    const double x = in[0][c] * g;
                    if (daw::rtIs(nd.option, "hard")) out[c] = std::clamp(x, -1.0, 1.0);
                    else if (daw::rtIs(nd.option, "tube")) out[c] = x >= 0 ? std::tanh(x) : std::tanh(0.7 * x) / 0.7 * 0.9;
                    else out[c] = std::tanh(x);
                }
                break;
            }
            case kCompress: {
                const double key = std::max(std::fabs(in[1][0]), std::fabs(in[1][1]));
                const double db = key > 1e-6 ? 20 * std::log10(key) : -120;
                const double thr = in[2][0], ratio = std::max(in[3][0], 1.0);
                const double want = db > thr ? (db - thr) * (1 - 1 / ratio) : 0;
                s.gr = want + (s.gr - want) * msCoef(want > s.gr ? in[4][0] : in[5][0], sr_);
                const double g = std::pow(10.0, (std::clamp(in[6][0], -24.0, 48.0) - s.gr) / 20.0);
                for (int c = 0; c < 2; ++c) out[c] = in[0][c] * g;
                break;
            }
            case kSh:
                if (in[1][0] > 0.5 && s.prevTrig <= 0.5) { s.last[0] = in[0][0]; s.last[1] = in[0][1]; }
                s.prevTrig = in[1][0];
                out[0] = s.last[0];
                out[1] = s.last[1];
                break;
            case kSlew: {
                const double coef = msCoef(in[1][0], sr_);
                // Its first value is where its input starts (a new voice's pitch, a cutoff), not a glide up from 0.
                if (s.stage == 0) { s.last[0] = in[0][0], s.last[1] = in[0][1], s.stage = 1; }
                for (int c = 0; c < 2; ++c) {
                    const double y = in[0][c] + (s.last[c] - in[0][c]) * coef;
                    s.last[c] = std::isfinite(y) ? y : 0.0;  // slews control values too (a cutoff in Hz): no audio clamp
                    out[c] = s.last[c];
                }
                break;
            }
            case kNoise:
                for (int c = 0; c < 2; ++c) {
                    const double w = rnd(s);
                    double* b = s.z[c];
                    double y = w;
                    if (nd.sub == 1 || nd.sub == 3) {  // pink: Paul Kellet's filter (-3 dB an octave)
                        b[0] = 0.99886 * b[0] + w * 0.0555179; b[1] = 0.99332 * b[1] + w * 0.0750759;
                        b[2] = 0.96900 * b[2] + w * 0.1538520; b[3] = 0.86650 * b[3] + w * 0.3104856;
                        b[4] = 0.55000 * b[4] + w * 0.5329522; b[5] = -0.7616 * b[5] - w * 0.0168980;
                        y = (b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362) * 0.11;
                        b[6] = w * 0.115926;
                        if (nd.sub == 3) { const double d = (y - s.last[c]) * 1.5; s.last[c] = y; y = d; }  // blue: pink, differentiated
                    } else if (nd.sub == 2) {  // brown: leaky integral of white
                        s.last[c] = 0.996 * s.last[c] + 0.004 * w * 8.0;
                        y = std::clamp(s.last[c] * 2.5, -1.0, 1.0);
                    } else if (nd.sub == 4) {  // violet: white, differentiated
                        y = (w - s.last[c]) * 0.5;
                        s.last[c] = w;
                    }
                    out[c] = y;
                }
                break;
            case kFm: {
                const double f = std::clamp(in[0][0], 0.0, 0.45 * sr_), ratio = std::clamp(in[1][0], 0.0, 64.0);
                const double index = std::clamp(in[2][0], 0.0, 20.0), fb = std::clamp(in[3][0], 0.0, 1.0);
                const double m = std::sin(2 * kPi * s.held + fb * kPi * s.level);
                s.level = m;
                const double y = std::sin(2 * kPi * s.phase + index * m);
                s.phase += f / sr_;
                s.phase -= std::floor(s.phase);
                s.held += f * ratio / sr_;
                s.held -= std::floor(s.held);
                out[0] = out[1] = y;
                break;
            }
            case kPluck: {
                // Karplus-Strong (1983): a buffer of noise one period long, read back through a two-point average.
                auto& b = s.buf[0];
                const double n = double(b.size() - 4);
                const double len = std::clamp(sr_ / std::max(in[0][0], 20.0), 2.0, n);
                const double tone = std::clamp(in[3][0], 0.0, 1.0);
                if (in[1][0] > 0.5 && s.prevTrig <= 0.5) {  // pluck: fill a period with noise, darker when tone is low
                    double lp = 0;
                    for (size_t i = 0; i < b.size(); ++i) { lp += (rnd(s) - lp) * (0.1 + 0.9 * tone); b[i] = float(lp); }
                }
                s.prevTrig = in[1][0];
                const size_t sz = b.size();
                double rp = double(s.w) - len;
                while (rp < 0) rp += double(sz);
                const size_t i0 = size_t(rp) % sz, i1 = (i0 + 1) % sz;
                const double fr = rp - std::floor(rp);
                const double y = b[i0] + (b[i1] - b[i0]) * fr;
                const double g = std::pow(10.0, -3.0 / (std::max(in[2][0], 0.01) * sr_ / len));  // -60 dB after decay s
                const double avg = 0.5 + 0.5 * tone;  // 1: no damping of the highs
                const double fed = g * (avg * y + (1 - avg) * s.last[0]);
                s.last[0] = y;
                b[size_t(s.w)] = float(std::isfinite(fed) ? fed : 0.0);
                s.w = int((size_t(s.w) + 1) % sz);
                out[0] = out[1] = y;
                break;
            }
            case kImpulse: {
                double y = 0;
                if (in[0][0] > 0.5 && s.prevTrig <= 0.5) y = 1;
                s.prevTrig = in[0][0];
                const double rate = std::clamp(in[1][0], 0.0, sr_ * 0.5);
                if (rate > 0) { s.phase += rate / sr_; if (s.phase >= 1) { s.phase -= std::floor(s.phase); y = 1; } }
                out[0] = out[1] = y;
                break;
            }
            case kResonator: {
                // One two-pole mode: rings at freq, -60 dB after decay s; an impulse in gives a sine of about 1 out.
                const double f = std::clamp(in[1][0], 1.0, 0.45 * sr_), d = std::clamp(in[2][0], 0.001, 60.0);
                if (f != s.fc || d != s.fq) {
                    s.fc = f, s.fq = d;
                    const double r = std::pow(10.0, -3.0 / (d * sr_)), th = 2 * kPi * f / sr_;
                    s.a1 = 2 * r * std::cos(th), s.a2 = -r * r, s.a3 = std::sin(th);
                }
                for (int c = 0; c < 2; ++c) {
                    const double y = s.a3 * in[0][c] + s.a1 * s.ic1[c] + s.a2 * s.ic2[c];
                    s.ic2[c] = s.ic1[c];
                    s.ic1[c] = std::isfinite(y) ? y : 0.0;
                    out[c] = s.ic1[c];
                }
                break;
            }
            case kSample: {
                const SampleData& sd = prog->samples[size_t(nd.sample)];
                const double frames = double(sd.frames()), speed = std::clamp(in[1][0], -16.0, 16.0);
                const bool loop = in[3][0] > 0.5;
                if (in[0][0] > 0.5 && s.prevTrig <= 0.5) {
                    s.phase = std::clamp(in[2][0], 0.0, 1.0) * frames;
                    if (speed < 0 && in[2][0] <= 0) s.phase = frames - 1;
                    s.stage = 1;
                }
                s.prevTrig = in[0][0];
                out[0] = out[1] = 0;
                if (s.stage != 1) break;
                if (loop) { s.phase = std::fmod(s.phase, frames); if (s.phase < 0) s.phase += frames; }
                if (s.phase < 0 || s.phase >= frames) { s.stage = 0; break; }
                readSample(sd, s.phase, loop, out);
                s.phase += speed * sd.rate / sr_;
                break;
            }
            case kGrain: {
                if (nd.source >= 0) { liveGrains(s, (*cur_)[size_t(nd.source)], in, out); break; }
                const SampleData& sd = prog->samples[size_t(nd.sample)];
                const double frames = double(sd.frames());
                const double size = std::clamp(in[1][0], 5.0, 2000.0), density = std::clamp(in[2][0], 0.0, 400.0);
                const double speed = std::clamp(in[3][0], -8.0, 8.0), spray = std::clamp(in[4][0], 0.0, 1.0), spread = std::clamp(in[5][0], 0.0, 1.0);
                s.level += density / sr_;
                if (s.level >= 1) {
                    s.level -= std::floor(s.level);
                    for (auto& g : s.grains) {
                        if (g.on) continue;
                        const double at = std::clamp(in[0][0] + spray * rnd(s) * 0.5, 0.0, 1.0);
                        const double pan = std::clamp(spread * rnd(s), -1.0, 1.0);
                        g = {at * (frames - 1), speed * sd.rate / sr_, 0, size * 0.001 * sr_, std::cos((pan + 1) * 0.25 * kPi), std::sin((pan + 1) * 0.25 * kPi), true};
                        break;
                    }
                }
                // Grains overlap about density × size of them at once: scaled so their sum stays near a single grain's level.
                const double norm = 1.0 / std::sqrt(std::max(1.0, density * size * 0.001));
                double l = 0, r = 0;
                for (auto& g : s.grains) {
                    if (!g.on) continue;
                    const double w = 0.5 - 0.5 * std::cos(2 * kPi * g.age / g.len);  // Hann
                    std::array<double, 2> x{0, 0};
                    double p = std::fmod(g.pos, frames);
                    if (p < 0) p += frames;
                    readSample(sd, p, true, x);
                    l += x[0] * w * g.l * std::sqrt(2.0);
                    r += x[1] * w * g.r * std::sqrt(2.0);
                    g.pos += g.step;
                    if (++g.age >= g.len) g.on = false;
                }
                out[0] = l * norm;
                out[1] = r * norm;
                break;
            }
            case kWavetable: {
                const SampleData& sd = prog->samples[size_t(nd.sample)];
                const size_t total = sd.frames(), cyc = std::min<size_t>(kTableCycle, total), nc = std::max<size_t>(1, total / cyc);
                const double dt = std::clamp(in[0][0], 0.0, 0.45 * sr_) / sr_;
                double ph = s.phase + in[2][0];
                ph -= std::floor(ph);
                const double fpos = std::clamp(in[1][0], 0.0, 1.0) * double(nc - 1);
                const size_t c0 = size_t(fpos), c1 = std::min(c0 + 1, nc - 1);
                const double cf = fpos - double(c0), x = ph * double(cyc);
                const size_t i0 = size_t(x) % cyc, i1 = (i0 + 1) % cyc;
                const double xf = x - std::floor(x);
                const auto at = [&](size_t c, size_t i) {
                    const size_t k = (c * cyc + i) * size_t(sd.channels);
                    return sd.channels == 2 ? 0.5 * (double(sd.pcm[k]) + double(sd.pcm[k + 1])) : double(sd.pcm[k]);
                };
                const double a = at(c0, i0) + (at(c0, i1) - at(c0, i0)) * xf, b = at(c1, i0) + (at(c1, i1) - at(c1, i0)) * xf;
                s.phase += dt;
                s.phase -= std::floor(s.phase);
                out[0] = out[1] = a + (b - a) * cf;
                break;
            }
            case kOsc: {
                double f = std::clamp(in[0][0], 0.0, 0.45 * sr_);
                if (in[4][0] > 0) f *= std::exp2(std::clamp(in[4][0], 0.0, 1.0) * 15 * drift(s) / 1200);  // up to ±15 cents
                const double dt = f / sr_;
                const double sync = std::clamp(in[3][0], 0.0, 0.45 * sr_);
                if (sync > 0) {  // hard sync: the wave starts over at the leader's rate
                    s.held += sync / sr_;
                    if (s.held >= 1) { s.held -= std::floor(s.held); s.phase = s.held * f / sync; }
                }
                double ph = s.phase + in[2][0];  // a voice starts at phase 0: its first sample is the wave's start
                ph -= std::floor(ph);
                out[0] = out[1] = wave(nd.sub, ph, dt, in[1][0]);
                s.phase += dt;
                s.phase -= std::floor(s.phase);
                break;
            }
            case kMorph: {
                const double dt = std::clamp(in[0][0], 0.0, 0.45 * sr_) / sr_;
                double ph = s.phase + in[3][0];
                ph -= std::floor(ph);
                const double at = std::clamp(in[1][0], 0.0, 1.0) * 3;
                const int a = std::min(int(at), 2);
                const double f = at - a;
                out[0] = out[1] = wave(a, ph, dt, in[2][0]) * (1 - f) + wave(a + 1, ph, dt, in[2][0]) * f;
                s.phase += dt;
                s.phase -= std::floor(s.phase);
                break;
            }
            case kUnison: {
                double* ph = &s.z[0][0];  // a phase a voice, up to 8
                const int n = int(std::clamp(std::round(in[1][0]), 1.0, 8.0));
                if (s.stage == 0) { for (int j = 0; j < 8; ++j) ph[j] = std::fmod(j * 0.618034, 1.0); s.stage = 1; }  // free-running
                const double f = std::clamp(in[0][0], 0.0, 0.45 * sr_), det = std::clamp(in[2][0], 0.0, 1200.0), spread = std::clamp(in[3][0], 0.0, 1.0);
                double l = 0, r = 0;
                for (int j = 0; j < n; ++j) {
                    const double x = n > 1 ? double(j) / (n - 1) : 0.5;
                    const double dt = std::min(f * std::exp2((x - 0.5) * det / 1200), 0.45 * sr_) / sr_;
                    const double y = wave(nd.sub, ph[j], dt, 0.5);
                    const double pan = (x * 2 - 1) * spread;
                    l += y * std::cos((pan + 1) * 0.25 * kPi);
                    r += y * std::sin((pan + 1) * 0.25 * kPi);
                    ph[j] += dt;
                    ph[j] -= std::floor(ph[j]);
                }
                const double g = std::sqrt(2.0 / n);
                out[0] = l * g;
                out[1] = r * g;
                break;
            }
            case kHarmonia: {
                double* ph = &s.z[0][0];
                const double f = std::clamp(in[0][0], 0.0, 0.45 * sr_), mix = std::clamp(in[4][0], 0.0, 1.0);
                double y = 0;
                for (int j = 0; j < 4; ++j) {
                    const double st = j == 0 ? 0 : std::clamp(in[j][0], -48.0, 48.0);
                    const double dt = std::min(f * std::exp2(st / 12), 0.45 * sr_) / sr_;
                    y += wave(nd.sub, ph[j], dt, 0.5) * (j == 0 ? 1 : mix);
                    ph[j] += dt;
                    ph[j] -= std::floor(ph[j]);
                }
                out[0] = out[1] = y / std::sqrt(1 + 3 * mix * mix);
                break;
            }
            case kRingmod: {
                const double m = std::sin(2 * kPi * s.phase), mix = std::clamp(in[2][0], 0.0, 1.0);
                s.phase += std::clamp(in[1][0], 0.0, 0.45 * sr_) / sr_;
                s.phase -= std::floor(s.phase);
                for (int c = 0; c < 2; ++c) out[c] = in[0][c] * (1 - mix + mix * m);
                break;
            }
            case kFreqshift: {
                // Two allpass chains 90 degrees apart over the audio band (Olli Niemitalo's coefficients): the
                // sound and its quadrature, turned by a sine and cosine at the shift.
                const double shift = std::clamp(in[1][0], -0.45 * sr_, 0.45 * sr_), mix = std::clamp(in[2][0], 0.0, 1.0);
                const double cs = std::cos(2 * kPi * s.phase), sn = std::sin(2 * kPi * s.phase);
                s.phase += shift / sr_;
                s.phase -= std::floor(s.phase);
                for (int c = 0; c < 2; ++c) {
                    double* h = s.hb.data() + c * 65;
                    double pa = in[0][c], pb = in[0][c];
                    for (int path = 0; path < 2; ++path)
                        for (int k = 0; k < 4; ++k) {
                            double* z = h + path * 16 + k * 4;  // x1 x2 y1 y2
                            double& x = path == 0 ? pa : pb;
                            const double a = path == 0 ? kShiftA[k] * kShiftA[k] : kShiftB[k] * kShiftB[k];
                            const double y = a * (x + z[3]) - z[1];
                            z[1] = z[0], z[0] = x, z[3] = z[2], z[2] = std::isfinite(y) ? y : 0.0;
                            x = z[2];
                        }
                    const double bd = h[64];
                    h[64] = pb;
                    out[c] = in[0][c] * (1 - mix) + (pa * cs + bd * sn) * mix;
                }
                break;
            }
            case kCrush: {
                const double bits = std::clamp(in[1][0], 1.0, 16.0), q = std::exp2(bits - 1), mix = std::clamp(in[3][0], 0.0, 1.0);
                s.phase += std::clamp(in[2][0], 20.0, sr_) / sr_;
                if (s.phase >= 1 || s.stage == 0) {  // hold each sample until the next tick of `rate`
                    s.phase -= std::floor(s.phase);
                    s.stage = 1;
                    for (int c = 0; c < 2; ++c) s.last[c] = std::round(in[0][c] * q) / q;
                }
                for (int c = 0; c < 2; ++c) out[c] = in[0][c] * (1 - mix) + s.last[c] * mix;
                break;
            }
            case kStages: {
                // Three timed stages to three levels while held (the last holds, or the three loop), then release to 0.
                const bool on = in[0][0] > 0.5;
                if (on && s.prevTrig <= 0.5) s.stage = 1, s.held = s.level, s.phase = 0;
                if (!on && s.prevTrig > 0.5 && s.stage > 0) s.stage = 5, s.held = s.level, s.phase = 0;
                s.prevTrig = in[0][0];
                if (s.stage >= 1 && s.stage <= 3) {
                    const int k = s.stage - 1;
                    const double ms = std::clamp(in[1 + 2 * k][0], 0.0, 60000.0), to = in[2 + 2 * k][0];
                    s.phase += ms <= 0 ? 1.0 : 1000 / (ms * sr_);
                    s.level = s.held + (to - s.held) * std::min(s.phase, 1.0);
                    if (s.phase >= 1) {
                        s.phase = 0, s.held = s.level;
                        s.stage = s.stage < 3 ? s.stage + 1 : (in[8][0] > 0.5 ? 1 : 4);
                    }
                } else if (s.stage == 4) s.level = in[6][0];
                else if (s.stage == 5) {
                    const double ms = std::clamp(in[7][0], 0.0, 60000.0);
                    s.phase += ms <= 0 ? 1.0 : 1000 / (ms * sr_);
                    s.level = s.held * (1 - std::min(s.phase, 1.0));
                    if (s.phase >= 1) s.stage = 0, s.level = 0;
                }
                out[0] = out[1] = std::isfinite(s.level) ? s.level : 0.0;
                break;
            }
            case kHistory:
                // Its output was read before the others ran (step); now it keeps this sample's input for the next.
                for (int c = 0; c < 2; ++c) s.last[c] = std::isfinite(in[0][c]) ? std::clamp(in[0][c], -1e6, 1e6) : 0.0;
                break;
            case kCounter: {
                const double mx = std::max(1.0, std::floor(std::clamp(in[1][0], 1.0, 65536.0)));
                if (in[2][0] > 0.5 && s.held <= 0.5) s.stage = 0, s.level = 0;
                s.held = in[2][0];
                if (in[0][0] > 0.5 && s.prevTrig <= 0.5) {  // the first rise counts 0, then 1, 2…
                    s.level = s.stage == 0 ? 0 : std::fmod(s.level + 1, mx);
                    s.stage = 1;
                }
                s.prevTrig = in[0][0];
                if (s.level >= mx) s.level = 0;
                out[0] = out[1] = s.level;
                break;
            }
            case kTable: {
                const auto& t = prog->tables[size_t(nd.table)].second;
                const double n = double(t.size()), at = std::isfinite(in[0][0]) ? in[0][0] : 0;
                double i0 = std::fmod(std::floor(at), n);
                if (i0 < 0) i0 += n;
                const double v0 = t[size_t(i0)], v1 = t[size_t(i0 + 1 < n ? i0 + 1 : 0)];
                const double g = std::clamp(in[1][0], 0.0, 1.0), f = at - std::floor(at);
                // glide g: the last g of each step slides to the next value
                out[0] = out[1] = g <= 0 ? v0 : v0 + (v1 - v0) * std::clamp((f - (1 - g)) / g, 0.0, 1.0);
                break;
            }
            case kRecord: {
                // stage 0 nothing yet, 2 recording, 1 looping what it took; held: frames taken; w: the write head.
                const bool rec = in[1][0] > 0.5;
                const size_t cap = s.buf[0].size() - 2;
                if (rec && s.prevTrig <= 0.5) s.stage = 2, s.w = 0, s.held = 0;
                if (!rec && s.prevTrig > 0.5 && s.stage == 2) s.stage = s.held >= 2 ? 1 : 0, s.phase = 0;
                s.prevTrig = in[1][0];
                if (s.stage == 2) {
                    // One a grain reads (live) goes round: it keeps the last `seconds`, its write head at w.
                    if (nd.live && size_t(s.w) >= cap) s.w = 0;
                    if (size_t(s.w) < cap) {
                        for (int c = 0; c < 2; ++c) s.buf[c][size_t(s.w)] = std::isfinite(in[0][c]) ? float(std::clamp(in[0][c], -4.0, 4.0)) : 0.0f;
                        ++s.w;
                        s.held = std::min(s.held + 1, double(cap));
                    }
                    out[0] = in[0][0], out[1] = in[0][1];
                } else if (s.stage == 1) {
                    const double len = s.held;
                    // A full round buffer starts at its oldest frame, the write head.
                    const double from = nd.live && s.held >= double(cap) ? double(s.w % int(cap)) : 0.0;
                    double pos = std::fmod(s.phase + from + std::clamp(in[3][0], 0.0, 1.0) * len, len);
                    if (pos < 0) pos += len;
                    const size_t i0 = size_t(pos), i1 = i0 + 1 < size_t(len) ? i0 + 1 : 0;
                    const double f = pos - std::floor(pos);
                    for (int c = 0; c < 2; ++c) out[c] = s.buf[c][i0] + (s.buf[c][i1] - s.buf[c][i0]) * f;
                    s.phase = std::fmod(s.phase + std::clamp(in[2][0], -8.0, 8.0), len);
                } else out[0] = out[1] = 0;
                break;
            }
            case kChaos: {
                const double rate = std::clamp(in[0][0], 0.0, 1000.0), amt = std::clamp(in[1][0], 0.0, 1.0);
                if (s.stage == 0) { s.ic1[0] = 0.1 + 0.01 * rnd(s), s.ic1[1] = 0, s.ic2[0] = 20, s.level = 0.5 + 0.1 * rnd(s), s.stage = 1; }
                double y;
                if (nd.sub == 1) {  // logistic map, a new value `rate` times a second: steady at 0, periodic, then chaos
                    s.phase += rate / sr_;
                    if (s.phase >= 1) { s.phase -= std::floor(s.phase); const double rr = 3.4 + 0.6 * amt; s.level = std::clamp(rr * s.level * (1 - s.level), 1e-6, 1 - 1e-6); }
                    y = 2 * s.level - 1;
                } else {  // Lorenz: a smooth wander that never repeats; amount raises rho past where it settles
                    const double dt = std::min(rate / sr_, 0.01), rho = 20 + 20 * amt;
                    double &x = s.ic1[0], &yy = s.ic1[1], &z = s.ic2[0];
                    const double dx = 10 * (yy - x), dy = x * (rho - z) - yy, dz = x * yy - 8.0 / 3 * z;
                    x += dx * dt, yy += dy * dt, z += dz * dt;
                    if (!std::isfinite(x + yy + z)) x = 0.1, yy = 0, z = 20;
                    y = std::clamp(x / 20, -1.0, 1.0);
                }
                out[0] = out[1] = y;
                break;
            }
            default: break;
        }
    }

    double beat_ = 0;
};

// The plug-in: the playing runtime, and a new one handed over by the main thread (setState) and crossfaded in.
class DevicePlugin final : public Plugin {
public:
    DevicePlugin(double rate, int maxFrames) : rate_(rate), maxFrames_(maxFrames) {
        auto empty = std::make_shared<Program>();
        latest_ = new Runtime(empty, rate);
        cur_ = latest_;
        tmpL_.assign(size_t(maxFrames), 0.0f);
        tmpR_.assign(size_t(maxFrames), 0.0f);
        dryL_.assign(size_t(maxFrames), 0.0f);
        dryR_.assign(size_t(maxFrames), 0.0f);
    }
    ~DevicePlugin() override {
        delete pending_.exchange(nullptr);
        delete dead_.exchange(nullptr);
        delete old_;
        delete cur_;
    }
    bool load(const std::string& text, std::string& err) {
        auto p = std::make_shared<Program>();
        if (!parse(text, *p, err)) return false;
        // Values the program doesn't carry keep the ones of a param with the same name.
        if (p->values.size() < p->params.size()) {
            const Program& was = *latest_->prog;
            for (size_t i = p->values.size(); i < p->params.size(); ++i) {
                double v = p->params[i].norm(p->params[i].def);
                for (size_t j = 0; j < was.params.size(); ++j)
                    if (was.params[j].id == p->params[i].id && was.params[j].choices.size() == p->params[i].choices.size())
                        v = p->params[i].norm(was.params[j].plain(latest_->vals[j].load()));
                p->values.push_back(v);
            }
        }
        collect();
        auto* r = new Runtime(p, rate_);
        delete pending_.exchange(r);  // one never played: nobody else has it
        latest_ = r;
        instrument_.store(p->instrument);
        midi_.store(p->midi);
        mods_.store(int(p->mods.size()));
        hears_.store(p->modulator);
        return true;
    }

    int latency() override { return 0; }
    // An instrument device takes the block's notes; the chain hands them over right before process().
    bool instrument() const override { return instrument_.load(std::memory_order_relaxed); }
    void midi(const MidiEvent* events, int count) override {
        ev_ = events;
        nev_ = std::clamp(count, 0, kMaxEvents);
    }
    int sounding() const { return cur_->sounding(); }
    int voices() const { return std::clamp(latest_->prog->voices, 1, kMaxVoices); }
    bool midiEffect() const override { return midi_.load(std::memory_order_relaxed); }
    bool hearsNotes() const override { return hears_.load(std::memory_order_relaxed); }
    void sidechain(const float* left, const float* right) override { side_[0] = left, side_[1] = right; }
    int midiOut(MidiEvent* out, int max) DAW_NONBLOCKING override { return cur_->takeMade(out, max); }
    bool maySleep() const override { return !midi_.load(std::memory_order_relaxed) && mods_.load(std::memory_order_relaxed) == 0; }
    int mods() const override { return mods_.load(std::memory_order_relaxed); }
    int modIndex(const std::string& name) override {
        const auto& n = latest_->prog->modNames;
        for (size_t i = 0; i < n.size(); ++i) if (n[i] == name) return int(i);
        return -1;
    }
    int modOut(float* out, int nMods, int maxSteps) DAW_NONBLOCKING override { return cur_->takeMods(out, nMods, maxSteps); }
    int shown(float* out, int max) DAW_NONBLOCKING override { return cur_->takeShown(out, max); }
    int taps(float* out, int max) DAW_NONBLOCKING override { return inTap_.load(std::memory_order_relaxed) ? cur_->takeTaps(out, max) : 0; }
    void setInside(int listen, int bypass, int through, int pick, bool tap) override {
        inListen_.store(listen), inBypass_.store(bypass), inThrough_.store(through), inPick_.store(pick), inTap_.store(tap);
    }
    double tailSeconds() override { return latest_->prog->tail; }
    void reset() override {
        cur_->reset();
        if (old_ && retire(old_)) old_ = nullptr;
    }
    bool process(float* left, float* right, int frames, const BlockTime& t) DAW_NONBLOCKING override {
        const NoDenormals flush;
        frames = std::min(frames, maxFrames_);
        if (!old_) {
            if (Runtime* n = pending_.exchange(nullptr)) {
                // The first program after the empty one starts at once; later ones crossfade.
                n->adopt(*cur_);
                n->adoptNotes(*cur_);
                // A MIDI device has no sound to crossfade: the new one takes over at once, owing what the old one did.
                if ((cur_->prog->body.empty() || n->prog->midi) && retire(cur_)) cur_ = n;
                else { old_ = cur_; cur_ = n; fade_ = 0; }
            }
        }
        int clipped = 0;
        const int len = std::max(1, int(rate_ * 0.02));
        // The Inside window's settings go to whichever program plays (a fading one keeps none: it's on its way out).
        cur_->inside = {inListen_.load(std::memory_order_relaxed), inBypass_.load(std::memory_order_relaxed), inThrough_.load(std::memory_order_relaxed),
                        inPick_.load(std::memory_order_relaxed), inTap_.load(std::memory_order_relaxed)};
        if (old_) old_->inside = {};
        // Faded out but not handed off yet (the main thread hasn't freed the last one): it no longer plays.
        if (old_ && fade_ >= len && retire(old_)) old_ = nullptr;
        if (old_ && fade_ < len) {
            std::copy(left, left + frames, dryL_.begin());
            std::copy(right, right + frames, dryR_.begin());
            old_->process(dryL_.data(), dryR_.data(), tmpL_.data(), tmpR_.data(), frames, t, clipped, ev_, nev_, side_[0], side_[1]);
            cur_->process(dryL_.data(), dryR_.data(), left, right, frames, t, clipped, ev_, nev_, side_[0], side_[1]);
            for (int s = 0; s < frames; ++s) {
                const double x = std::min(1.0, double(fade_ + s) / len);
                const double a = std::cos(x * kPi * 0.5), b = std::sin(x * kPi * 0.5);  // equal power
                // The sum of two outputs at the limit can pass it: hold the mix to the limit too.
                const double l = tmpL_[size_t(s)] * a + left[s] * b, r = tmpR_[size_t(s)] * a + right[s] * b;
                if (std::fabs(l) > kOutLimit || std::fabs(r) > kOutLimit) ++clipped;
                left[s] = float(std::clamp(l, -kOutLimit, kOutLimit));
                right[s] = float(std::clamp(r, -kOutLimit, kOutLimit));
            }
            fade_ += frames;
            if (fade_ >= len && retire(old_)) old_ = nullptr;
        } else {
            cur_->process(left, right, left, right, frames, t, clipped, ev_, nev_, side_[0], side_[1]);
        }
        ev_ = nullptr;
        nev_ = 0;
        side_[0] = side_[1] = nullptr;
        if (clipped) clipped_.fetch_add(clipped, std::memory_order_relaxed);
        return true;
    }
    std::vector<ParamInfo> params() override {
        collect();
        std::vector<ParamInfo> out;
        const Program& p = *latest_->prog;
        for (size_t i = 0; i < p.params.size(); ++i) {
            ParamInfo pi;
            pi.index = int(i);
            pi.id = p.params[i].id;
            pi.name = p.params[i].label;
            pi.unit = p.params[i].unit;
            pi.value = latest_->vals[i].load();
            pi.text = p.params[i].text(p.params[i].plain(pi.value));
            pi.steps = p.params[i].steps > 1 ? p.params[i].steps : 0;
            pi.def = float(p.params[i].norm(p.params[i].def));
            out.push_back(std::move(pi));
        }
        return out;
    }
    void setParam(int index, float v) override {
        collect();  // main thread: frees a faded-out runtime so the next one can be handed off
        if (index < 0 || size_t(index) >= latest_->prog->params.size()) return;
        latest_->vals[size_t(index)].store(std::clamp(v, 0.0f, 1.0f));
        if (onParamChanged) onParamChanged(index);
    }
    void automate(int index, float v) DAW_NONBLOCKING override {
        // Chain thread: the playing runtime's value (a new one being handed over takes the main thread's).
        if (index >= 0 && size_t(index) < cur_->prog->params.size()) cur_->vals[size_t(index)].store(std::clamp(v, 0.0f, 1.0f));
    }
    bool paramValue(int index, float& v, std::string& text) override {
        if (index < 0 || size_t(index) >= latest_->prog->params.size()) return false;
        v = latest_->vals[size_t(index)].load();
        const auto& pd = latest_->prog->params[size_t(index)];
        text = pd.text(pd.plain(v));
        return true;
    }
    std::vector<uint8_t> state() override {
        const Program& p = *latest_->prog;
        if (p.body.empty()) return {};
        std::string s = p.body + "values";
        char b[32];
        for (size_t i = 0; i < p.params.size(); ++i) { std::snprintf(b, sizeof b, " %.6g", double(latest_->vals[i].load())); s += b; }
        s += "\nsource\n" + p.source;
        return {s.begin(), s.end()};
    }
    bool setState(const std::vector<uint8_t>& data) override {
        std::string err;
        if (!load(std::string(data.begin(), data.end()), err)) {
            std::snprintf(failure_, sizeof failure_, "%s", err.c_str());
            return false;
        }
        return true;
    }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}
    bool setUpAnyThread() const override { return false; }
    int clipped() const { return clipped_.load(); }

private:
    // A runtime the audio thread is done with goes to the main thread to delete (no freeing on the audio thread);
    // false when the last one isn't collected yet (it is kept and handed over on a later block).
    bool retire(Runtime* r) DAW_NONBLOCKING {
        Runtime* expected = nullptr;
        return dead_.compare_exchange_strong(expected, r);
    }
    void collect() { delete dead_.exchange(nullptr); }

    double rate_;
    int maxFrames_;
    Runtime* latest_ = nullptr;  // main thread: the newest (playing, or about to)
    Runtime* cur_ = nullptr;     // audio thread
    Runtime* old_ = nullptr;     // audio thread: fading out
    int fade_ = 0;
    std::atomic<Runtime*> pending_{nullptr};
    std::atomic<Runtime*> dead_{nullptr};
    std::atomic<int> clipped_{0};
    std::atomic<int> inListen_{-1}, inBypass_{-1}, inThrough_{-1}, inPick_{-1};  // the Inside window's (Runtime::Inside)
    std::atomic<bool> inTap_{false};
    std::atomic<bool> instrument_{false};  // read by the chain's thread too
    std::atomic<bool> midi_{false};
    std::atomic<int> mods_{0};
    std::atomic<bool> hears_{false};  // a modulator: the chain hands it the track's notes too
    const MidiEvent* ev_ = nullptr;  // this block's notes (the chain's, alive until process() returns)
    int nev_ = 0;
    const float* side_[2] = {nullptr, nullptr};  // this call's sidechain audio (the chain's, alive until process() returns)
    std::vector<float> tmpL_, tmpR_, dryL_, dryR_;
};

class DeviceHost final : public Host {
public:
    std::string format() const override { return "Togeda"; }
    // Devices come from projects and My Devices (the editor), not a scan: nothing to list.
    std::vector<PluginDesc> list(const std::atomic<bool>&) override { return {}; }
    void create(const std::string& id, double rate, int maxFrames, std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        if (id != "Togeda:Device") return done(nullptr, "no such device");
        done(std::make_unique<DevicePlugin>(rate, maxFrames), {});
    }
};

}  // namespace

std::unique_ptr<Host> makeDeviceHost() { return std::make_unique<DeviceHost>(); }

std::unique_ptr<Plugin> makeDevice(const std::string& program, double rate, int maxFrames, std::string& error) {
    auto p = std::make_unique<DevicePlugin>(rate, maxFrames);
    if (!p->load(program, error)) return nullptr;
    p->reset();
    return p;
}

void deviceVoices(Plugin& p, int& sounding, int& voices) {
    auto* d = dynamic_cast<DevicePlugin*>(&p);
    sounding = d ? d->sounding() : 0;
    voices = d ? d->voices() : 1;
}

}  // namespace bridge
