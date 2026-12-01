// The Mac app's GPU picture work (Core Image on Metal), shared by cut lists (CutRender.mm) and To Share
// (ShareVideo.mm): one context, sRGB, half-float working format.
#pragma once
#import <CoreImage/CoreImage.h>
#import <CoreVideo/CoreVideo.h>

namespace bridge {
CIContext* gpuContext();
// `frame` (y up) into `px` (BGRA or 4:2:0, W×H, IOSurface backed is fastest).
void gpuRender(CVPixelBufferRef px, CIImage* frame, double W, double H);
// TOGEDA_CUT_CPU=1: draw with Core Graphics on the CPU as before, to compare.
bool gpuOff();
}  // namespace bridge
