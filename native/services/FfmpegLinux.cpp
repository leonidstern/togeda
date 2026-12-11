// FfmpegLinux.h: each job is one ffmpeg run. Frames come out as raw pixels on a pipe (pictureCells), or ffmpeg does the
// whole encode itself (To Share, M4A) and reports how far it got on `-progress pipe:1`. Its own messages go to a file
// in /tmp, read only for the reason when it fails.
#include "FfmpegLinux.h"

#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <vector>

extern char** environ;

namespace bridge {

namespace {

std::string program(const char* env, const char* name) {
    const char* v = std::getenv(env);
    return v && *v ? v : name;
}

// One child with its stdout on a pipe and its stderr in a file.
struct Run {
    pid_t pid = 0;
    int out = -1;
    std::string errFile;
    bool started = false, missing = false;

    explicit Run(std::vector<std::string> args) {
        char tmpl[] = "/tmp/togeda-ffmpeg-XXXXXX";
        const int ef = mkstemp(tmpl);
        if (ef >= 0) {
            errFile = tmpl;
            close(ef);
        }
        int fds[2];
        if (pipe2(fds, O_CLOEXEC) != 0) return;
        posix_spawn_file_actions_t fa;
        posix_spawn_file_actions_init(&fa);
        posix_spawn_file_actions_adddup2(&fa, fds[1], 1);
        posix_spawn_file_actions_addopen(&fa, 0, "/dev/null", O_RDONLY, 0);
        if (!errFile.empty()) posix_spawn_file_actions_addopen(&fa, 2, errFile.c_str(), O_WRONLY | O_TRUNC, 0600);
        std::vector<char*> argv;
        for (auto& a : args) argv.push_back(a.data());
        argv.push_back(nullptr);
        const int rc = posix_spawnp(&pid, argv[0], &fa, nullptr, argv.data(), environ);
        posix_spawn_file_actions_destroy(&fa);
        close(fds[1]);
        if (rc != 0) {
            close(fds[0]);
            missing = rc == ENOENT;
            return;
        }
        out = fds[0];
        started = true;
    }
    ~Run() {
        stop();
        if (!errFile.empty()) std::remove(errFile.c_str());
    }
    // Reads exactly n bytes; false at the end.
    bool readAll(uint8_t* buf, size_t n) {
        size_t got = 0;
        while (got < n) {
            const ssize_t r = ::read(out, buf + got, n - got);
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) return false;
            got += size_t(r);
        }
        return true;
    }
    // One line of stdout, without the newline; false at the end.
    bool line(std::string& s) {
        s.clear();
        char c;
        for (;;) {
            const ssize_t r = ::read(out, &c, 1);
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) return !s.empty();
            if (c == '\n') return true;
            s += c;
        }
    }
    // Waits for it: true when it said 0.
    bool wait() {
        if (out >= 0) {
            close(out);
            out = -1;
        }
        if (!started) return false;
        int status = 0;
        while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
        }
        started = false;
        return WIFEXITED(status) && WEXITSTATUS(status) == 0;
    }
    void stop() {
        if (started) kill(pid, SIGKILL);
        wait();
    }
    // What ffmpeg said last, or `what`.
    std::string why(const std::string& what) const {
        if (missing) return "Togeda makes video with FFmpeg on Linux: install it (for example `sudo apt install ffmpeg`)";
        std::ifstream f(errFile);
        std::string l, last;
        while (std::getline(f, l))
            if (l.find_first_not_of(" \t\r") != std::string::npos) last = l;
        return last.empty() ? what : what + ": " + last;
    }
};

std::vector<std::string> ffmpeg(std::initializer_list<std::string> more) {
    std::vector<std::string> a = {program("TOGEDA_FFMPEG", "ffmpeg"), "-hide_banner", "-nostdin", "-loglevel", "error"};
    a.insert(a.end(), more);
    return a;
}

std::string num(double v) {
    char b[48];
    std::snprintf(b, sizeof b, "%.6f", v);
    return b;
}

// A rate as ffmpeg's exact fraction where it is one of the NTSC ones (23.976 is 24000/1001).
std::string rateText(double fps) {
    const double n = std::round(fps * 1.001);
    if (std::fabs(fps - n * 1000.0 / 1001.0) < 1e-3 && std::fabs(fps - std::round(fps)) > 1e-3)
        return std::to_string(int64_t(n * 1000)) + "/1001";
    return num(fps);
}

// The video track's frame rate and length from ffprobe; false when it can't read it.
bool probe(const std::string& movie, double& fps, double& dur, std::string& why) {
    Run r({program("TOGEDA_FFPROBE", "ffprobe"), "-v", "error", "-select_streams", "v:0", "-show_entries",
           "stream=avg_frame_rate,r_frame_rate,duration:format=duration", "-of", "default=nw=1", movie});
    if (!r.started) {
        why = r.missing ? "Togeda reads pictures with FFmpeg on Linux: install it (for example `sudo apt install ffmpeg`)" : "can't run ffprobe";
        return false;
    }
    std::string l;
    double avg = 0, real = 0, sdur = 0, fdur = 0;
    const auto ratio = [](const std::string& s) {
        double n = 0, d = 1;
        if (std::sscanf(s.c_str(), "%lf/%lf", &n, &d) < 1 || d <= 0) return 0.0;
        return n / d;
    };
    bool video = false;
    while (r.line(l)) {
        const auto eq = l.find('=');
        if (eq == std::string::npos) continue;
        const std::string k = l.substr(0, eq), v = l.substr(eq + 1);
        if (k == "avg_frame_rate") avg = ratio(v), video = true;
        else if (k == "r_frame_rate") real = ratio(v), video = true;
        else if (k == "duration" && v != "N/A") (sdur == 0 && video ? sdur : fdur) = std::atof(v.c_str());
    }
    if (!r.wait() || !video) {
        why = r.why("the picture has no video FFmpeg can read");
        return false;
    }
    fps = avg > 0 && avg < 1000 ? avg : real > 0 && real < 1000 ? real : 25;
    dur = sdur > 0 ? sdur : fdur;
    return true;
}

// Whether this ffmpeg has an encoder or filter by name (`-encoders` / `-filters`).
bool has(const char* list, const std::string& name) {
    Run r(ffmpeg({std::string("-") + list}));
    std::string l;
    bool found = false;
    while (r.line(l)) {
        std::istringstream words(l);
        std::string flags, n;
        words >> flags >> n;
        if (n == name) found = true;
    }
    r.wait();
    return found;
}

// The GPU decoder to ask ffmpeg for, found once (crates/video's ffmpeg.rs `hwaccel` does the same): Vulkan Video, else
// VAAPI, else "" (the CPU). TOGEDA_HWACCEL names one, "none" for the CPU. A file the GPU can't decode still decodes:
// ffmpeg falls back to the CPU by itself.
const std::string& hwaccel() {
    static const std::string found = [] {
        const char* e = std::getenv("TOGEDA_HWACCEL");
        if (e) return std::string(std::strcmp(e, "none") == 0 ? "" : e);
        for (const char* k : {"vulkan", "vaapi"}) {
            Run r(ffmpeg({"-init_hw_device", k, "-f", "lavfi", "-i", "nullsrc=s=16x16:d=0.04", "-frames:v", "1", "-f", "null", "-"}));
            if (r.wait()) return std::string(k);
        }
        return std::string();
    }();
    return found;
}
// `-hwaccel <kind>` before an input that is decoded, when there is a GPU decoder.
void gpu(std::vector<std::string>& args) {
    if (!hwaccel().empty()) args.insert(args.end(), {"-hwaccel", hwaccel()});
}

// Runs an encode, reporting `frame=` / `out_time_us=` against the expected length; "" or why not.
std::string encode(Run& r, double seconds, const std::function<void(double)>& progress, const std::atomic<bool>& cancel,
                   int64_t* frames, const std::string& what) {
    if (!r.started) return r.why(what);
    std::string l;
    double told = 0;
    while (r.line(l)) {
        if (cancel.load()) {
            r.stop();
            return "cancelled";
        }
        if (frames && l.rfind("frame=", 0) == 0) *frames = std::atoll(l.c_str() + 6);
        if (l.rfind("out_time_us=", 0) == 0 && seconds > 0) {
            const double p = std::clamp(std::atof(l.c_str() + 12) / 1e6 / seconds, 0.0, 0.99);
            if (p - told > 0.01) progress(told = p);
        }
    }
    if (cancel.load()) return "cancelled";
    return r.wait() ? "" : r.why(what);
}

}  // namespace

std::string ffPictureCells(const std::string& movie, double from, double to, const std::function<void(double t, const uint8_t* rgb)>& frame,
                           const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    double fps = 25, dur = 0;
    std::string why;
    if (!probe(movie, fps, dur, why)) return why;
    const double end = to > 0 ? (dur > 0 ? std::min(to, dur) : to) : dur;
    // Frame i plays at i / fps; the first is the one playing at `from`, started a quarter frame before it.
    const int64_t first = std::max<int64_t>(0, int64_t(std::ceil(from * fps - 1e-6)));
    constexpr int W = kCellsW * 8, H = kCellsH * 8;
    std::vector<std::string> args = ffmpeg({});
    gpu(args);
    args.insert(args.end(), {"-ss", num(std::max(0.0, (double(first) - 0.25) / fps)), "-i", movie});
    if (to > 0) args.insert(args.end(), {"-t", num(std::max(0.0, to - double(first) / fps))});
    args.insert(args.end(), {"-map", "0:v:0", "-an", "-sn", "-fps_mode", "passthrough", "-vf",
                             "scale=" + std::to_string(W) + ":" + std::to_string(H) + ":flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"});
    Run r(args);
    if (!r.started) return r.why("can't read the picture");
    std::vector<uint8_t> px(size_t(W) * H * 3);
    uint8_t rgb[kCellsW * kCellsH * 3];
    int64_t n = 0;
    while (!cancel.load() && r.readAll(px.data(), px.size())) {
        const double t = double(first + n++) / fps;
        if (to > 0 && t >= to) break;
        // Each cell the mean of its 8×8 pixels, as ReadPicture.mm's even spread over a frame of this size.
        for (int y = 0; y < kCellsH; ++y)
            for (int x = 0; x < kCellsW; ++x) {
                unsigned s[3] = {};
                for (int sy = 0; sy < 8; ++sy) {
                    const uint8_t* p = px.data() + (size_t(y * 8 + sy) * W + size_t(x) * 8) * 3;
                    for (int sx = 0; sx < 8; ++sx, p += 3) s[0] += p[0], s[1] += p[1], s[2] += p[2];
                }
                uint8_t* c = rgb + (y * kCellsW + x) * 3;
                for (int k = 0; k < 3; ++k) c[k] = uint8_t((s[k] + 32) / 64);
            }
        frame(t, rgb);
        if (end > from) progress(std::clamp((t - from) / (end - from), 0.0, 0.99));
    }
    if (cancel.load()) {
        r.stop();
        return "cancelled";
    }
    if (!r.wait() && n == 0) return r.why("FFmpeg can't decode this picture");
    return "";
}

std::string ffShareVideo(const ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    std::remove(j.out.c_str());
    double fps = j.fps, dur = 0;
    std::string why;
    if (!probe(j.picture, fps, dur, why)) return why;
    // libx264 where the person's ffmpeg has it, else OpenH264 (Togeda ships neither).
    std::vector<std::string> enc;
    const int gop = int(std::max(1L, std::lround(j.fps * j.keySecs)));
    if (has("encoders", "libx264")) enc = {"-c:v", "libx264", "-preset", "medium", "-profile:v", "high"};
    else if (has("encoders", "libopenh264")) enc = {"-c:v", "libopenh264"};
    else return "this FFmpeg has no H.264 encoder (libx264 or OpenH264)";
    enc.insert(enc.end(), {"-b:v", std::to_string(j.bitrate), "-maxrate", std::to_string(j.bitrate * 3 / 2), "-bufsize",
                           std::to_string(j.bitrate * 2), "-g", std::to_string(gop), "-pix_fmt", "yuv420p"});

    // Frame N of the file is frame first + N of the picture at exact frame times: the fps filter repeats a frame the
    // file skips and drops extras; the picture is stretched to the file's exact sides, as the Mac's writer does.
    const std::string rate = rateText(j.fps);
    std::string vf = "fps=" + rate + ",scale=" + std::to_string(j.w) + ":" + std::to_string(j.h) + ":flags=bicubic,setsar=1";
    if (j.burn) {
        // The burn-in: white on a dark box, about 28 px of type at 1080 lines (medium), at the bottom (or top).
        if (!has("filters", "drawtext")) return "this FFmpeg can't draw the timecode (it was built without drawtext)";
        const double share[] = {0.019, 0.026, 0.036};
        const int px = int(std::max(12.0, std::round(double(j.h) * share[std::clamp(j.size, 0, 2)])));
        const int pad = int(std::round(px * 0.35)), margin = int(std::round(px * 0.8));
        std::string tc = timecode(j.tcStart, j.fps, j.df);
        std::string esc;  // ':' is the filter's separator
        for (char c : tc) esc += c == ':' ? std::string("\\:") : std::string(1, c);
        const std::string y = j.top ? std::to_string(margin + pad) : "h-th-" + std::to_string(margin + pad);
        vf += ",drawtext=font=monospace:timecode='" + esc + "':rate=" + rate + ":fontsize=" + std::to_string(px) +
              ":fontcolor=white:box=1:boxcolor=black@0.75:boxborderw=" + std::to_string(pad) +
              ":x=(w-tw)/2:y=" + y;
    }
    std::vector<std::string> args = ffmpeg({});
    gpu(args);
    args.insert(args.end(), {"-ss", num(double(j.first) / j.fps), "-i", j.picture});
    const bool withAudio = !j.wav.empty();
    if (withAudio) args.insert(args.end(), {"-i", j.wav});
    args.insert(args.end(), {"-map", "0:v:0"});
    if (withAudio) args.insert(args.end(), {"-map", "1:a:0", "-c:a", "aac", "-b:a", "256k", "-ar", "48000", "-ac", "2"});
    else args.push_back("-an");
    args.insert(args.end(), {"-vf", vf, "-fps_mode", "cfr", "-r", rate});
    args.insert(args.end(), enc.begin(), enc.end());
    if (j.count > 0) args.insert(args.end(), {"-frames:v", std::to_string(j.count)});
    args.insert(args.end(), {"-write_tmcd", "0", "-movflags", "+faststart", "-progress", "pipe:1", "-nostats", "-f", "mp4", "-y", j.out});
    const double expected = j.count > 0 ? double(j.count) / j.fps : std::max(dur - double(j.first) / j.fps, 1.0 / j.fps);
    Run r(args);
    int64_t made = 0;
    std::string err = encode(r, expected, progress, cancel, &made, "the video couldn't be made");
    if (err.empty() && j.count > 0 && made < j.count)
        err = "the picture ended after " + std::to_string(made) + " of " + std::to_string(j.count) + " frames";
    if (!err.empty()) {
        std::remove(j.out.c_str());
        return err;
    }
    progress(1.0);
    return "";
}

std::string ffM4a(const std::string& wav, const std::string& m4a) {
    std::remove(m4a.c_str());
    Run r(ffmpeg({"-i", wav, "-vn", "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart", "-f", "ipod", "-y", m4a}));
    std::atomic<bool> never{false};
    const std::string err = encode(r, 0, [](double) {}, never, nullptr, "the M4A couldn't be made");
    if (!err.empty()) std::remove(m4a.c_str());
    return err;
}

}  // namespace bridge
