// Apple's audio for the Togeda app (Leo 2026-11-30, recs 9 and 16):
//   macDecodeAudio  any file Core Audio reads (M4A, AAC, ALAC, CAF, MP3, 3GP…) as interleaved floats, for
//                   formats the engine's own decoder (WAV, AIFF, FLAC, MP3) can't read (services/Bridge.h decodeAudio)
//   macVoice*       voice notes for comments recorded by the app, mono AAC (services/Bridge.h voiceStart)
#pragma once
#include <functional>
#include <string>
#include <utility>
#include <vector>

namespace bridge {
std::string macDecodeAudio(const std::string& path, std::vector<float>& interleaved, int& rate, int& channels);
void macVoiceStart(const std::string& m4a, double most, std::function<void(std::string)> done);
std::pair<float, double> macVoiceLevel();
double macVoiceStop();
}  // namespace bridge
