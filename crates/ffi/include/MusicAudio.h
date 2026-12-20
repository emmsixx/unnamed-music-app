#pragma once
#include <stdint.h>

// Unique handle from MusicSession.takeOutput(). Call from a single render
// thread. Both buffers must hold at least frames float samples.
uint32_t music_audio_render(uint64_t handle, float *left, float *right, uint32_t frames);
// Call once, after the device can no longer invoke the render callback.
void music_audio_release(uint64_t handle);
