#pragma once

#include <cstdint>

struct SDL_Window;
union SDL_Event;

namespace tm_host
{
bool create_window(const char* title, int width, int height, bool fullscreen);
void destroy_window();
SDL_Window* sdl_window();
int window_width();
int window_height();

// Consume accumulated mouse delta/wheel + live buttons (replaces DirectInput8 mouse)
void read_mouse_sample(int32_t& out_dx, int32_t& out_dy, int32_t& out_wheel, uint8_t out_buttons[3]);

// Pump SDL2 events -> NewApp::MsgProc and poll active sockets
void pump_events();
bool should_quit();
void request_quit();
int smoke_max_frames();
bool is_headless_smoke();

// Optional callback for ImGui SDL2 event forwarding
using SdlEventHook = void (*)(const SDL_Event* ev);
void set_sdl_event_hook(SdlEventHook hook);
} // namespace tm_host
