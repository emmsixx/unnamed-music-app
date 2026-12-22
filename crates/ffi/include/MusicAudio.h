#pragma once
#include <stdint.h>

// Unique handle from MusicSession.takeOutput(). Use one active render graph.
// Each call requires two disjoint, exclusive buffers of at least frames
// floats. A conflicting callback returns silence without advancing playback.
uint32_t music_audio_render(uint64_t handle, float *left, float *right, uint32_t frames);
// Call once, after the device can no longer invoke the render callback.
void music_audio_release(uint64_t handle);
