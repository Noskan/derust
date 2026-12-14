#if !defined(_WIN32) && defined(TM_BACKEND_WEBGPU)

#include "core/pch.h"
#include "ui/ImGuiOverlay.h"
#include "core/TMGlobal.h"
#include "platform/sdl_host.h"
#include "render/RenderDevice.h"
#include "scene/TMFieldScene.h"

#include <SDL2/SDL.h>
#include <imgui.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <vector>

namespace
{
bool g_imgui_inited = false;
IDirect3DDevice9* g_imgui_dev = nullptr;
IDirect3DTexture9* g_font_tex = nullptr;
uint64_t g_last_ticks = 0;

struct ImGuiRhwVert
{
	float x, y, z, rhw;
	D3DCOLOR col;
	float u, v;
};

ImGuiKey sdl_key_to_imgui(SDL_Keycode key)
{
	if (key >= SDLK_a && key <= SDLK_z) return static_cast<ImGuiKey>(ImGuiKey_A + (key - SDLK_a));
	if (key >= SDLK_0 && key <= SDLK_9) return static_cast<ImGuiKey>(ImGuiKey_0 + (key - SDLK_0));
	if (key >= SDLK_F1 && key <= SDLK_F12) return static_cast<ImGuiKey>(ImGuiKey_F1 + (key - SDLK_F1));
	switch (key)
	{
	case SDLK_TAB: return ImGuiKey_Tab;
	case SDLK_LEFT: return ImGuiKey_LeftArrow;
	case SDLK_RIGHT: return ImGuiKey_RightArrow;
	case SDLK_UP: return ImGuiKey_UpArrow;
	case SDLK_DOWN: return ImGuiKey_DownArrow;
	case SDLK_PAGEUP: return ImGuiKey_PageUp;
	case SDLK_PAGEDOWN: return ImGuiKey_PageDown;
	case SDLK_HOME: return ImGuiKey_Home;
	case SDLK_END: return ImGuiKey_End;
	case SDLK_INSERT: return ImGuiKey_Insert;
	case SDLK_DELETE: return ImGuiKey_Delete;
	case SDLK_BACKSPACE: return ImGuiKey_Backspace;
	case SDLK_SPACE: return ImGuiKey_Space;
	case SDLK_RETURN:
	case SDLK_KP_ENTER: return ImGuiKey_Enter;
	case SDLK_ESCAPE: return ImGuiKey_Escape;
	case SDLK_LCTRL:
	case SDLK_RCTRL: return ImGuiKey_LeftCtrl;
	case SDLK_LSHIFT:
	case SDLK_RSHIFT: return ImGuiKey_LeftShift;
	case SDLK_LALT:
	case SDLK_RALT: return ImGuiKey_LeftAlt;
	default: return ImGuiKey_None;
	}
}

void on_sdl_event(const SDL_Event* ev)
{
	if (!g_imgui_inited || !ev)
		return;
	ImGuiIO& io = ImGui::GetIO();
	switch (ev->type)
	{
	case SDL_MOUSEMOTION:
		io.AddMousePosEvent(static_cast<float>(ev->motion.x), static_cast<float>(ev->motion.y));
		break;
	case SDL_MOUSEBUTTONDOWN:
	case SDL_MOUSEBUTTONUP:
	{
		int btn = -1;
		if (ev->button.button == SDL_BUTTON_LEFT) btn = 0;
		else if (ev->button.button == SDL_BUTTON_RIGHT) btn = 1;
		else if (ev->button.button == SDL_BUTTON_MIDDLE) btn = 2;
		if (btn >= 0)
			io.AddMouseButtonEvent(btn, ev->type == SDL_MOUSEBUTTONDOWN);
	}
	break;
	case SDL_MOUSEWHEEL:
		io.AddMouseWheelEvent(static_cast<float>(ev->wheel.x), static_cast<float>(ev->wheel.y));
		break;
	case SDL_KEYDOWN:
	case SDL_KEYUP:
	{
		bool down = (ev->type == SDL_KEYDOWN);
		SDL_Keymod mod = SDL_GetModState();
		io.AddKeyEvent(ImGuiMod_Ctrl, (mod & KMOD_CTRL) != 0);
		io.AddKeyEvent(ImGuiMod_Shift, (mod & KMOD_SHIFT) != 0);
		io.AddKeyEvent(ImGuiMod_Alt, (mod & KMOD_ALT) != 0);
		ImGuiKey k = sdl_key_to_imgui(ev->key.keysym.sym);
		if (k != ImGuiKey_None)
			io.AddKeyEvent(k, down);
	}
	break;
	case SDL_TEXTINPUT:
		io.AddInputCharactersUTF8(ev->text.text);
		break;
	default:
		break;
	}
}

void build_font_atlas()
{
	if (!g_imgui_dev)
		return;
	if (g_font_tex)
	{
		g_font_tex->Release();
		g_font_tex = nullptr;
	}
	ImGuiIO& io = ImGui::GetIO();
	unsigned char* pixels = nullptr;
	int w = 0, h = 0;
	io.Fonts->GetTexDataAsRGBA32(&pixels, &w, &h);
	if (!pixels || w <= 0 || h <= 0)
		return;

	IDirect3DTexture9* tex = nullptr;
	if (FAILED(g_imgui_dev->CreateTexture(static_cast<UINT>(w), static_cast<UINT>(h), 1, 0,
	                                      D3DFMT_A8B8G8R8, D3DPOOL_MANAGED, &tex, nullptr)) || !tex)
		return;

	D3DLOCKED_RECT lr{};
	if (SUCCEEDED(tex->LockRect(0, &lr, nullptr, 0)) && lr.pBits)
	{
		for (int y = 0; y < h; ++y)
			std::memcpy(static_cast<uint8_t*>(lr.pBits) + static_cast<size_t>(y) * lr.Pitch,
			            pixels + static_cast<size_t>(y) * w * 4, static_cast<size_t>(w) * 4);
		tex->UnlockRect(0);
	}
	g_font_tex = tex;
	io.Fonts->SetTexID(reinterpret_cast<ImTextureID>(g_font_tex));
}

void configure_theme_and_fonts(ImGuiIO& io)
{
	float fontSize = 15.5f;
	if (g_pDevice)
	{
		if (g_pDevice->m_dwScreenWidth <= 800)
			fontSize = 14.0f;
		else if (g_pDevice->m_dwScreenWidth >= 1280)
			fontSize = 18.0f;
	}

	const char* vfs_fonts[] = { "Font/FreeSans.ttf", "Font/tahoma.ttf", "UI/FreeSans.ttf" };
	bool loaded = false;
	for (const char* vp : vfs_fonts)
	{
		std::string rp = tm_vfs::resolve_read(vp);
		if (FILE* f = std::fopen(rp.c_str(), "rb"))
		{
			std::fclose(f);
			if (io.Fonts->AddFontFromFileTTF(rp.c_str(), fontSize, nullptr, io.Fonts->GetGlyphRangesDefault()) != nullptr)
			{
				loaded = true;
				break;
			}
		}
	}
	const char* font_paths[] = {
	    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
	    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
	    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"};
	for (const char* p : font_paths)
	{
		if (loaded) break;
		if (FILE* f = std::fopen(p, "rb"))
		{
			std::fclose(f);
			if (io.Fonts->AddFontFromFileTTF(p, fontSize, nullptr, io.Fonts->GetGlyphRangesDefault()) != nullptr)
			{
				loaded = true;
				break;
			}
		}
	}
	if (!loaded)
		io.Fonts->AddFontDefault();

	ImGui::StyleColorsDark();
	ImGuiStyle& style = ImGui::GetStyle();
	style.WindowRounding = 8.0f;
	style.FrameRounding = 5.0f;
	style.TabRounding = 5.0f;
	style.WindowPadding = ImVec2(12.0f, 10.0f);
	ImVec4* c = style.Colors;
	c[ImGuiCol_WindowBg] = ImVec4(0.063f, 0.075f, 0.102f, 0.96f);
	c[ImGuiCol_Header] = ImVec4(0.227f, 0.180f, 0.094f, 0.85f);
	c[ImGuiCol_ButtonHovered] = ImVec4(0.220f, 0.255f, 0.345f, 1.00f);
	c[ImGuiCol_ButtonActive] = ImVec4(0.320f, 0.250f, 0.120f, 1.00f);
}

void render_draw_data(ImDrawData* dd)
{
	if (!dd || dd->CmdListsCount <= 0 || !g_imgui_dev)
		return;

	IDirect3DBaseTexture9* prev_tex0 = nullptr;
	IDirect3DVertexDeclaration9* prev_decl = nullptr;
	IDirect3DVertexShader9* prev_vs = nullptr;
	DWORD prev_fvf = 0;
	DWORD prev_blend = 0, prev_src = 0, prev_dst = 0, prev_zen = 0, prev_zw = 0, prev_scis = 0, prev_at = 0, prev_cull = 0;
	DWORD prev_fog = 0, prev_light = 0;
	DWORD prev_s0_cop = 0, prev_s0_ca1 = 0, prev_s0_ca2 = 0, prev_s0_aop = 0, prev_s0_aa1 = 0, prev_s0_aa2 = 0, prev_s0_tci = 0;
	DWORD prev_s1_cop = 0, prev_s1_aop = 0;
	g_imgui_dev->GetTexture(0, &prev_tex0);
	g_imgui_dev->GetVertexDeclaration(&prev_decl);
	g_imgui_dev->GetFVF(&prev_fvf);
	g_imgui_dev->GetVertexShader(&prev_vs);
	g_imgui_dev->GetRenderState(D3DRS_ALPHABLENDENABLE, &prev_blend);
	g_imgui_dev->GetRenderState(D3DRS_SRCBLEND, &prev_src);
	g_imgui_dev->GetRenderState(D3DRS_DESTBLEND, &prev_dst);
	g_imgui_dev->GetRenderState(D3DRS_ZENABLE, &prev_zen);
	g_imgui_dev->GetRenderState(D3DRS_ZWRITEENABLE, &prev_zw);
	g_imgui_dev->GetRenderState(D3DRS_SCISSORTESTENABLE, &prev_scis);
	g_imgui_dev->GetRenderState(D3DRS_ALPHATESTENABLE, &prev_at);
	g_imgui_dev->GetRenderState(D3DRS_CULLMODE, &prev_cull);
	g_imgui_dev->GetRenderState(D3DRS_FOGENABLE, &prev_fog);
	g_imgui_dev->GetRenderState(D3DRS_LIGHTING, &prev_light);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_COLOROP, &prev_s0_cop);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_COLORARG1, &prev_s0_ca1);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_COLORARG2, &prev_s0_ca2);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_ALPHAOP, &prev_s0_aop);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_ALPHAARG1, &prev_s0_aa1);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_ALPHAARG2, &prev_s0_aa2);
	g_imgui_dev->GetTextureStageState(0, D3DTSS_TEXCOORDINDEX, &prev_s0_tci);
	g_imgui_dev->GetTextureStageState(1, D3DTSS_COLOROP, &prev_s1_cop);
	g_imgui_dev->GetTextureStageState(1, D3DTSS_ALPHAOP, &prev_s1_aop);

	g_imgui_dev->SetVertexShader(nullptr);
	g_imgui_dev->SetRenderState(D3DRS_ALPHABLENDENABLE, TRUE);
	g_imgui_dev->SetRenderState(D3DRS_SRCBLEND, D3DBLEND_SRCALPHA);
	g_imgui_dev->SetRenderState(D3DRS_DESTBLEND, D3DBLEND_INVSRCALPHA);
	g_imgui_dev->SetRenderState(D3DRS_ZENABLE, D3DZB_FALSE);
	g_imgui_dev->SetRenderState(D3DRS_ZWRITEENABLE, FALSE);
	g_imgui_dev->SetRenderState(D3DRS_ALPHATESTENABLE, FALSE);
	g_imgui_dev->SetRenderState(D3DRS_CULLMODE, D3DCULL_NONE);
	g_imgui_dev->SetRenderState(D3DRS_FOGENABLE, FALSE);
	g_imgui_dev->SetRenderState(D3DRS_LIGHTING, FALSE);
	g_imgui_dev->SetRenderState(D3DRS_SCISSORTESTENABLE, TRUE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLOROP, D3DTOP_MODULATE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLORARG1, D3DTA_TEXTURE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLORARG2, D3DTA_DIFFUSE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAOP, D3DTOP_MODULATE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAARG1, D3DTA_TEXTURE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAARG2, D3DTA_DIFFUSE);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_TEXCOORDINDEX, 0);
	g_imgui_dev->SetTextureStageState(1, D3DTSS_COLOROP, D3DTOP_DISABLE);
	g_imgui_dev->SetTextureStageState(1, D3DTSS_ALPHAOP, D3DTOP_DISABLE);
	g_imgui_dev->SetFVF(D3DFVF_XYZRHW | D3DFVF_DIFFUSE | D3DFVF_TEX1);

	std::vector<ImGuiRhwVert> verts;
	for (int n = 0; n < dd->CmdListsCount; ++n)
	{
		const ImDrawList* cl = dd->CmdLists[n];
		verts.resize(static_cast<size_t>(cl->VtxBuffer.Size));
		for (int i = 0; i < cl->VtxBuffer.Size; ++i)
		{
			const ImDrawVert& sv = cl->VtxBuffer[i];
			// ImGui col is ABGR (IM_COL32(R,G,B,A)); convert to D3DCOLOR ARGB
			uint32_t abgr = sv.col;
			D3DCOLOR argb = (abgr & 0xFF00FF00u) | ((abgr & 0x00FF0000u) >> 16) | ((abgr & 0x000000FFu) << 16);
			verts[static_cast<size_t>(i)] = {sv.pos.x, sv.pos.y, 0.0f, 1.0f, argb, sv.uv.x, sv.uv.y};
		}

		for (int ci = 0; ci < cl->CmdBuffer.Size; ++ci)
		{
			const ImDrawCmd& cmd = cl->CmdBuffer[ci];
			if (cmd.UserCallback)
			{
				cmd.UserCallback(cl, &cmd);
				continue;
			}
			RECT rc = {
			    static_cast<LONG>(cmd.ClipRect.x - dd->DisplayPos.x),
			    static_cast<LONG>(cmd.ClipRect.y - dd->DisplayPos.y),
			    static_cast<LONG>(cmd.ClipRect.z - dd->DisplayPos.x),
			    static_cast<LONG>(cmd.ClipRect.w - dd->DisplayPos.y)};
			if (rc.right <= rc.left || rc.bottom <= rc.top)
				continue;
			g_imgui_dev->SetScissorRect(&rc);
			auto* tex = reinterpret_cast<IDirect3DTexture9*>(cmd.GetTexID());
			g_imgui_dev->SetTexture(0, tex ? tex : g_font_tex);
			g_imgui_dev->DrawIndexedPrimitiveUP(
			    D3DPT_TRIANGLELIST, 0, static_cast<UINT>(verts.size()), cmd.ElemCount / 3,
			    cl->IdxBuffer.Data + cmd.IdxOffset,
			    sizeof(ImDrawIdx) == 2 ? D3DFMT_INDEX16 : D3DFMT_INDEX32,
			    verts.data() + cmd.VtxOffset, sizeof(ImGuiRhwVert));
		}
	}

	g_imgui_dev->SetTexture(0, prev_tex0);
	if (prev_decl)
		g_imgui_dev->SetVertexDeclaration(prev_decl);
	else
		g_imgui_dev->SetFVF(prev_fvf);
	g_imgui_dev->SetVertexShader(prev_vs);
	if (prev_tex0) prev_tex0->Release();
	if (prev_decl) prev_decl->Release();
	if (prev_vs) prev_vs->Release();
	g_imgui_dev->SetRenderState(D3DRS_SCISSORTESTENABLE, prev_scis);
	g_imgui_dev->SetRenderState(D3DRS_ALPHABLENDENABLE, prev_blend);
	g_imgui_dev->SetRenderState(D3DRS_SRCBLEND, prev_src);
	g_imgui_dev->SetRenderState(D3DRS_DESTBLEND, prev_dst);
	g_imgui_dev->SetRenderState(D3DRS_ZENABLE, prev_zen);
	g_imgui_dev->SetRenderState(D3DRS_ZWRITEENABLE, prev_zw);
	g_imgui_dev->SetRenderState(D3DRS_ALPHATESTENABLE, prev_at);
	g_imgui_dev->SetRenderState(D3DRS_CULLMODE, prev_cull);
	g_imgui_dev->SetRenderState(D3DRS_FOGENABLE, prev_fog);
	g_imgui_dev->SetRenderState(D3DRS_LIGHTING, prev_light);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLOROP, prev_s0_cop);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLORARG1, prev_s0_ca1);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_COLORARG2, prev_s0_ca2);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAOP, prev_s0_aop);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAARG1, prev_s0_aa1);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_ALPHAARG2, prev_s0_aa2);
	g_imgui_dev->SetTextureStageState(0, D3DTSS_TEXCOORDINDEX, prev_s0_tci);
	g_imgui_dev->SetTextureStageState(1, D3DTSS_COLOROP, prev_s1_cop);
	g_imgui_dev->SetTextureStageState(1, D3DTSS_ALPHAOP, prev_s1_aop);
}
} // namespace

namespace ImGuiOverlay
{
void Initialize(HWND, IDirect3DDevice9* pDevice)
{
	if (!pDevice)
		return;
	if (g_imgui_inited)
		Shutdown();

	IMGUI_CHECKVERSION();
	ImGui::CreateContext();
	ImGuiIO& io = ImGui::GetIO();
	io.IniFilename = nullptr;
	io.ConfigFlags |= ImGuiConfigFlags_NoMouseCursorChange;
	configure_theme_and_fonts(io);

	g_imgui_dev = pDevice;
	build_font_atlas();
	tm_host::set_sdl_event_hook(on_sdl_event);
	g_last_ticks = SDL_GetPerformanceCounter();
	g_imgui_inited = true;
}

void Shutdown()
{
	if (!g_imgui_inited)
		return;
	tm_host::set_sdl_event_hook(nullptr);
	if (g_font_tex)
	{
		g_font_tex->Release();
		g_font_tex = nullptr;
	}
	ImGui::DestroyContext();
	g_imgui_dev = nullptr;
	g_imgui_inited = false;
}

void OnInvalidateDevice() {}
void OnRestoreDevice()
{
	if (g_imgui_inited)
		build_font_atlas();
}

void RenderFrame(unsigned int dwServerTime)
{
	if (!g_imgui_inited)
		return;
	ImGuiIO& io = ImGui::GetIO();
	io.DisplaySize = ImVec2(static_cast<float>(tm_host::window_width()), static_cast<float>(tm_host::window_height()));
	uint64_t now = SDL_GetPerformanceCounter();
	uint64_t freq = SDL_GetPerformanceFrequency();
	io.DeltaTime = (g_last_ticks && freq) ? std::max(1.0f / 1000.0f, static_cast<float>(now - g_last_ticks) / static_cast<float>(freq)) : (1.0f / 60.0f);
	g_last_ticks = now;

	ImGui::NewFrame();
	if (g_pCurrentScene != nullptr && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
	{
		auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
		pField->m_QolHub.RenderImGui(dwServerTime);
	}
	ImGui::EndFrame();
	ImGui::Render();
	render_draw_data(ImGui::GetDrawData());
}

LRESULT WndProc(HWND, UINT, WPARAM, LPARAM) { return 0; }
bool IsInitialized() { return g_imgui_inited; }
bool WantCaptureMouse() { return g_imgui_inited && ImGui::GetIO().WantCaptureMouse; }
bool WantTextInput() { return g_imgui_inited && ImGui::GetIO().WantTextInput; }
} // namespace ImGuiOverlay

#endif // !defined(_WIN32) && defined(TM_BACKEND_WEBGPU)
