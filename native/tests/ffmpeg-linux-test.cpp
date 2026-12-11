// Picture and video on Linux through the person's ffmpeg (services/FfmpegLinux.h): a 2-second test movie (red, then
// blue at 1 s) gives its cut at 1 s through the app's own cut finder; To Share makes an H.264 + AAC .mp4 of exactly the
// frames asked for, the burn-in too; the M4A copy is AAC; a cancel stops an export and leaves no file. Exit 77 (skipped)
// without ffmpeg.
#include <unistd.h>

#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>

#include "FfmpegLinux.h"
#include "PictureRead.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) failures++;
}
std::string run(const std::string& cmd) {
    std::string out;
    if (FILE* p = popen(cmd.c_str(), "r")) {
        char b[256];
        while (fgets(b, sizeof b, p)) out += b;
        pclose(p);
    }
    while (!out.empty() && (out.back() == '\n' || out.back() == '\r')) out.pop_back();
    return out;
}
bool exists(const std::string& f) { return access(f.c_str(), F_OK) == 0; }
}  // namespace

int main() {
    if (std::system("ffmpeg -version >/dev/null 2>&1") != 0) {
        std::puts("skipped: no ffmpeg");
        return 77;
    }
    char tmpl[] = "/tmp/togeda-fftest-XXXXXX";
    const std::string dir = mkdtemp(tmpl);
    const std::string movie = dir + "/cut.mov", wav = dir + "/mix.wav";
    std::system(("ffmpeg -loglevel error -f lavfi -i color=c=red:s=320x180:r=24:d=1 -f lavfi -i color=c=blue:s=320x180:r=24:d=1 "
                 "-filter_complex '[0][1]concat=n=2:v=1' -c:v mjpeg -q:v 2 -timecode 01:00:00:00 -y " + movie).c_str());
    std::system(("ffmpeg -loglevel error -f lavfi -i sine=frequency=440:sample_rate=48000:duration=2 -ac 2 -c:a pcm_f32le -y " + wav).c_str());
    check(exists(movie) && exists(wav), "test movie and mix made");

    // Cut marks and fingerprints.
    std::atomic<bool> cancel{false};
    PictureScan scan;
    const std::string err = scanPicture(ffPictureCells, movie, true, 0, 0, scan, [](double) {}, cancel);
    check(err.empty(), "picture read: " + err);
    check(scan.at.size() == 48, "48 frames read, got " + std::to_string(scan.at.size()));
    check(scan.cuts.size() == 1 && std::fabs(scan.cuts[0] - 1.0) < 0.05,
          "one cut at 1 s, got " + std::to_string(scan.cuts.size()) + (scan.cuts.empty() ? "" : " at " + std::to_string(scan.cuts[0])));
    check(!scan.at.empty() && std::fabs(scan.at[24] - 1.0) < 1e-6, "frame 24 plays at 1 s");
    // A stretch: [0.5, 1.5) is 24 frames from frame 12.
    PictureScan part;
    scanPicture(ffPictureCells, movie, false, 0.5, 1.5, part, [](double) {}, cancel);
    check(part.at.size() == 24 && std::fabs(part.at.front() - 0.5) < 1e-6, "a stretch from 0.5 s: " + std::to_string(part.at.size()) + " frames");

    // To Share: 30 frames from frame 6, burn-in at the bottom, the mix.
    ShareVideoJob j;
    j.picture = movie;
    j.wav = wav;
    j.out = dir + "/share.mp4";
    j.first = 6;
    j.count = 30;
    j.fps = 24;
    j.w = 640;
    j.h = 360;
    j.bitrate = 2000000;
    j.burn = true;
    j.tcStart = 24 * 3600 + 6;
    double last = 0;
    const std::string serr = ffShareVideo(j, [&](double p) { last = p; }, cancel);
    if (serr.find("no H.264 encoder") != std::string::npos) {
        std::printf("skip To Share: %s\n", serr.c_str());
    } else {
        check(serr.empty(), "To Share made: " + serr);
        check(last == 1.0, "progress ends at 1");
        const std::string streams = run("ffprobe -v error -show_entries stream=codec_name,width,height,nb_frames,sample_rate,channels -of csv=p=0 " + j.out);
        check(streams.find("h264,640,360,30") != std::string::npos, "H.264 640x360, 30 frames: " + streams);
        check(streams.find("aac,48000,2") != std::string::npos, "AAC 48 kHz stereo: " + streams);
        check(streams.find("unknown") == std::string::npos, "no timecode track, as the Mac's: " + streams);
        // Frame 0 of the file is frame 6 (red), frame 24 is frame 30 (blue): the burn-in box doesn't reach the top.
        const std::string top0 = run("ffmpeg -loglevel error -i " + j.out + " -vf 'select=eq(n\\,0),crop=8:8:0:0,scale=1:1' -frames:v 1 -f rawvideo -pix_fmt rgb24 - | od -An -tu1");
        const std::string top24 = run("ffmpeg -loglevel error -i " + j.out + " -vf 'select=eq(n\\,24),crop=8:8:0:0,scale=1:1' -frames:v 1 -f rawvideo -pix_fmt rgb24 - | od -An -tu1");
        int r0 = 0, g0 = 0, b0 = 0, r1 = 0, g1 = 0, b1 = 0;
        std::sscanf(top0.c_str(), "%d %d %d", &r0, &g0, &b0);
        std::sscanf(top24.c_str(), "%d %d %d", &r1, &g1, &b1);
        check(r0 > 200 && b0 < 60, "file frame 0 is the picture's red frame 6 (" + top0 + ")");
        check(b1 > 200 && r1 < 60, "file frame 24 is the picture's blue frame 30 (" + top24 + ")");
        // The burn-in: dark box with white digits at the bottom middle.
        const std::string mid = run("ffmpeg -loglevel error -i " + j.out + " -vf 'select=eq(n\\,0),crop=120:20:260:330,signalstats,metadata=print:key=lavfi.signalstats.YMAX:file=-' -f null - | tail -1");
        check(mid.find("YMAX=") != std::string::npos && std::atoi(mid.c_str() + mid.find('=') + 1) > 200, "white timecode digits at the bottom: " + mid);

        // Cancel: no file left.
        std::atomic<bool> stop{true};
        ShareVideoJob k = j;
        k.out = dir + "/cancel.mp4";
        check(ffShareVideo(k, [](double) {}, stop) == "cancelled" && !exists(k.out), "a cancel leaves no file");
        // Asking for more frames than the picture has says so.
        ShareVideoJob l = j;
        l.out = dir + "/long.mp4";
        l.first = 0;
        l.count = 100;
        l.burn = false;
        const std::string lerr = ffShareVideo(l, [](double) {}, cancel);
        check(lerr.find("ended after 48 of 100") != std::string::npos && !exists(l.out), "a short picture says where it ended: " + lerr);
    }

    // The M4A copy.
    const std::string m4a = dir + "/mix.m4a";
    const std::string merr = ffM4a(wav, m4a);
    check(merr.empty(), "M4A made: " + merr);
    check(run("ffprobe -v error -show_entries stream=codec_name -of csv=p=0 " + m4a) == "aac", "M4A is AAC");
    check(!ffM4a(dir + "/none.wav", dir + "/none.m4a").empty() && !exists(dir + "/none.m4a"), "a missing WAV fails, no file");

    // No ffmpeg: says how to get it.
    setenv("TOGEDA_FFPROBE", "/nonexistent/ffprobe", 1);
    PictureScan none;
    const std::string nerr = scanPicture(ffPictureCells, movie, true, 0, 0, none, [](double) {}, cancel);
    check(nerr.find("install") != std::string::npos, "without ffprobe it says to install FFmpeg: " + nerr);
    unsetenv("TOGEDA_FFPROBE");

    std::system(("rm -rf " + dir).c_str());
    std::printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
