// A cut list drawn by the Mac (agent video, Leo 2026-12-01 "do recs" 1-5 and the After Effects list 1-7;
// web/src/arrange/cutList.ts and cutPlayer.ts are the reference for what goes where). The command line resolves
// the list into a plan (shots placed in the picture with full paths, layers as written with shapes as polylines,
// the music's envelopes) and this draws it: the shots as one AVFoundation composition played from their files
// (crossfades as opacity ramps, fit or fill and a zoom as transforms), the layers with Core Graphics, Core Text and
// Core Image over each frame. Stills, a contact sheet, brightness for the checks, proxies, and the export, which
// renders a stretch only when its key isn't kept already.
#pragma once
#include <cmath>
#include <map>
#include <string>
#include <vector>

namespace bridge {

struct CutKey {
    double t = 0;
    double v[6] = {NAN, NAN, NAN, NAN, NAN, NAN};  // x, y, scale, rotation, opacity, trim
    std::string ease = "ease";                      // ease, linear, in, out, hold, bezier
    double bz[4] = {0, 0, 1, 1};
};
struct CutFx {
    std::string kind, file;
    double radius = NAN, amount = NAN, exposure = 0, contrast = 1, saturation = 1, temperature = 0;
};
struct CutFollow { int prop = 0; std::string by; double amount = 0; };
struct CutLine { std::vector<double> pts; bool closed = false; };
struct CutLayer {
    std::string kind = "text";  // text, box, shape, image, adjust
    double from = 0, to = 0, x = NAN, y = NAN, scale = 1, rotation = 0, opacity = 1, fade = 0;
    double size = 0.06, w = 0, h = 0, round = 0, width = 0.005, trim0 = 0, trim1 = 1, ax = NAN, ay = NAN;
    std::string text, color, boxColor, fill, stroke, align = "center", weight = "medium", blend = "normal", matte, src, path;
    std::string animBy, animIn, animOut;
    double stagger = NAN, animDur = NAN;
    bool masked = false, maskEllipse = false, maskInvert = false;
    double mx = 0, my = 0, mw = 0, mh = 0;
    std::vector<CutKey> keys;
    std::vector<CutFx> fx;
    std::vector<CutFollow> follow;
    std::vector<CutLine> lines;  // a shape's outline in parts of the frame, from its point
};
struct CutShot {
    std::string path;
    double start = 0, end = 0, srcIn = 0, speed = 1, xf = 0, zoom0 = 1, zoom1 = 1;
    bool fit = false;  // false: fill
};
struct CutEnv { double rate = 30; std::vector<double> v; };
struct CutPlan {
    int w = 1920, h = 1080;
    double fps = 25, dur = 0;
    std::vector<CutShot> shots;
    std::vector<CutLayer> layers;
    std::map<std::string, CutEnv> env;
    std::string font, fontRegular;  // Inter's files when given, else the system's font
};
struct CutSegment { double from = 0, to = 0; std::string key; };

// The plan's JSON (togeda.ts cutPlan); "" when read, else why not.
std::string readCutPlan(const std::string& json, CutPlan& out);
// Each time's frame as a JPEG at most `maxW` wide.
std::string cutStills(const CutPlan& p, const std::vector<std::pair<double, std::string>>& stills, int maxW);
// One JPEG: a frame at each time in a grid of `cols`, each with its label under it.
std::string cutSheet(const CutPlan& p, const std::vector<double>& at, const std::vector<std::string>& labels, int cols, const std::string& out);
// Each time's mean brightness (0 to 1) of the whole frame, and of the shots alone: black and flash frames.
std::string cutLuma(const CutPlan& p, const std::vector<double>& at, std::vector<double>& frame, std::vector<double>& shots);
// A small copy of a video to play and seek in: about `width` wide, every frame a keyframe, H.264, no sound.
std::string makeProxy(const std::string& src, const std::string& dst, int width);
// The picture into `out` (.mov): each segment from `cache` (<key>.mov) or rendered there, then joined without
// encoding again, with `audio` (a WAV) when given. h264 or prores. `rendered` counts the segments rendered now.
std::string cutRender(const CutPlan& p, const std::vector<CutSegment>& segs, const std::string& cache, const std::string& out,
                      const std::string& codec, const std::string& audio, int& rendered);

// The plan for a cut list's own text (the .cut JSON as the project keeps it), as cutList.ts cutPlan makes it: shots
// placed (crossfades, at), the picture's length, shapes as polylines, files found in `picture` (Proxies/<name>.mp4
// first when `proxies`), Inter from `fonts` when its files are there. "" and the plan's JSON in `out`, or why not.
std::string cutListPlan(const std::string& list, const std::string& picture, const std::string& fonts, bool proxies, std::string& out);

// Plays a cut list live for a native window (the GPUI editor's picture, no web view; Leo 2026-12-01, "do it now web
// leaves app soon"): the shots as one AVPlayer over the composition (the Mac decodes in hardware, proxies first),
// the layers drawn over each frame at the window's size. The caller's clock leads: frame(t, playing) is asked every
// display frame with the engine's position; while playing the player runs alongside and is moved when it drifts
// more than two frames, stopped it seeks to t exactly and the last frame stays until the new one is decoded.
class CutLive {
public:
    CutLive();
    ~CutLive();
    CutLive(const CutLive&) = delete;
    CutLive& operator=(const CutLive&) = delete;
    // The plan (as readCutPlan reads it; give proxies' paths for playing). A new plan keeps the place: only a change
    // to the shots builds the composition again, a layer's edit shows on the next frame. "" or why not.
    std::string setPlan(const std::string& json);
    // The same from the cut list's own text and the project's Picture folder (cutListPlan, proxies first).
    std::string setList(const std::string& list, const std::string& picture, const std::string& fonts);
    // A plain picture file (.mov, .mp4…) played the same way: one shot, its own size, rate and length, its proxy
    // (Proxies/<stem>.mp4 beside it) when there is one.
    std::string setVideo(const std::string& path);
    // The frame at `t` seconds of the picture, fitted in w×h (the plan's shape, at most 4K; 1080p with TOGEDA_CUT_CPU), as a CVPixelBufferRef (+1, BGRA or
    // with `ycc` 4:2:0 full range, IOSurface backed); nullptr before a plan. Read only: it can be the decoded frame
    // itself, or the frame given before when nothing changed since (the same t, shots' frame, plan and size).
    void* frame(double t, bool playing, int w, int h, bool ycc = false);
    // How many frames came out late (the shots more than 1.5 frames behind t) and how many were asked, since the plan.
    void lateness(int& late, int& asked) const;
    // The last frame drew the shots at `t` (within half a frame), or there are none to wait for.
    bool shownAt(double t) const;
    struct Impl;
private:
    Impl* d_;
};

}  // namespace bridge

// The same for the GPUI app through libtogeda_engine's C interface (exported as togeda_engine_*).
extern "C" {
void* togeda_engine_cut_open(void);
// 0 when the plan was taken, else 1 with why in err (up to len bytes).
int togeda_engine_cut_plan(void* cut, const char* json, char* err, unsigned long len);
// The cut list's own text (the project's .cut), its Picture folder and a folder with Inter-Medium.ttf (or null).
int togeda_engine_cut_list(void* cut, const char* list, const char* picture, const char* fonts, char* err, unsigned long len);
// A plain picture file instead of a cut list (CutLive::setVideo); 0 on success, else the error in err.
int togeda_engine_cut_video(void* cut, const char* path, char* err, unsigned long len);
// A CVPixelBufferRef (+1; CVPixelBufferRelease it) or null.
void* togeda_engine_cut_frame(void* cut, double t, int playing, int w, int h, int ycc);
// The same frame as RGBA bytes (row after row, no padding) into out, cap bytes at most: its size in *ow and *oh.
// 0 when a frame was written, 1 when there is none yet, 2 when out is too small (*ow and *oh say what it needs).
int togeda_engine_cut_rgba(void* cut, double t, int playing, int w, int h, unsigned char* out, unsigned long cap, int* ow, int* oh);
void togeda_engine_cut_close(void* cut);
// The live frames (togeda_engine_cut_frame and _rgba) in Display P3 instead of sRGB, for a window color-managed in
// Display P3 (the GPUI app's, kit/theme.rs p3_window). Exports, stills and sheets stay sRGB.
void togeda_engine_cut_display_p3(int on);
}
