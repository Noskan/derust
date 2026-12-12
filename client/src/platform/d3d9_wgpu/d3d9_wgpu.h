#pragma once

#include <cstdint>

namespace tm_wgpu
{
// Request an offscreen PNG screenshot on a specific frame number (used by --screenshot CLI flag).
void request_screenshot(const char* path, int at_frame);

#if defined(__EMSCRIPTEN__)
// Asynchronously initializes WebGPU Instance + Canvas Surface + Adapter + Device in the browser
// before entering wWinMain, avoiding any synchronous blocking on the browser main thread.
void async_init_browser(void (*on_ready)(bool ok));
#endif
} // namespace tm_wgpu
