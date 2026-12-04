// The engine snapshot as bytes (ENG-123): the whole song as the player hears
// it, written by the page in one pass (web/src/arrange/snapshot.ts) and read
// here into a Snapshot with one call, instead of a call per track, clip and
// lane. The same bytes can feed another engine (Togeda Bridge) or a renderer.
//
// Layout, little endian: magic "ESN1", u16 version (1), u16 flags (0), then
// records until the end. A record is u8 op, u32 n (the bytes that follow),
// then its fields. A reader skips ops it doesn't know and fields past the
// ones it reads, so later versions can add both. Frames are f64 (the page's
// numbers), cast to whole frames as they are read.
//
//   1 begin   u32 tracks, u32 clips (a hint)          first, once
//   2 track   u32 i, f32 gain, f32 pan, u8 mute, u8 solo, i32 link
//   3 vca     u32 i, f32 gain                          the VCA track i follows
//   4 return  u32 i, u32 ret                           track i is return ret (0-3)
//   5 send    u32 i, u32 ret, f32 gain, u8 pre
//   6 out     u32 i, i32 to                            Audio To: a track index, -1 Main
//   7 auto    i32 i, u8 kind, u32 n, n x (f64 frame, f32 v)
//                                                      kind 0 volume, 1 pan, 2 VCA volume;
//                                                      i -1: Main's volume
//   8 master  f32 gain                                 Main's volume (linear)
//   9 mlink   i32 link                                 Main's plug-ins (bridge link), -1 none
//  10 env     u32 n, n x (f64 frame, f32 dB)           a clip gain line; numbered in order from 0
//  11 clip    i32 track, f64 start, f64 length, i32 source, f64 offset, i32 channel,
//             f32 gain, i32 fadeIn, i32 fadeOut, f32 inShape, f32 outShape, f64 order,
//             i32 env, u8 xfade (bit 1 in, bit 2 out), i32 stream, f64 streamAt
//             shape: 2 equal power, otherwise a linear fade's bend -1..1
//  12 note    i32 track, f64 start, f64 length, f64 inc, f32 gain
//             a MIDI note as the test tone: inc is cycles per frame, gain linear
//             later: u8 pitch, u8 velocity, u8 out (its track's instrument plays it)
//  13 ctrl    i32 track, f64 frame, u8 status, u8 data1, u8 data2
//             a controller change for the track's instrument (CC, channel pressure, pitch bend)
//  14 side    u32 i, i32 from                          track i's plug-ins hear track `from` (its audio before
//                                                      its plug-ins) as their sidechain (user devices)
//  15 cue     u32 i, u8 only                           track i's cue (pre-listen) is on: its audio before its
//                                                      fader goes to the cue bus; only 1: heard on the cue alone
//  16 cuebus  f32 gain                                 the cue bus's volume (linear); written only with cue records
//
// Sources, seq and streams are the shell's to set.
#pragma once

#include <cstddef>
#include <cstdint>

#include "daw/player.h"

namespace daw {

inline constexpr uint16_t kSnapshotVersion = 1;

// Fills `out` (which should be fresh) from the bytes. False when they aren't
// a snapshot or a record is cut short; `out` is then incomplete.
bool readSnapshot(const uint8_t* data, std::size_t size, Snapshot& out);

}  // namespace daw
