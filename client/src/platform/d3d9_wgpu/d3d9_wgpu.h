#pragma once

#include <cstdint>

namespace tm_wgpu
{
// Request an offscreen PNG screenshot on a specific frame number (used by --screenshot CLI flag).
void request_screenshot(const char* path, int at_frame);
} // namespace tm_wgpu
