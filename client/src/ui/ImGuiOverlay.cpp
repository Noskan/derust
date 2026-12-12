#include "core/pch.h"
#include "ui/ImGuiOverlay.h"

#if !defined(_WIN32) && !defined(TM_BACKEND_WEBGPU)
namespace ImGuiOverlay
{
	void Initialize(HWND, IDirect3DDevice9*) {}
	void Shutdown() {}
	void OnInvalidateDevice() {}
	void OnRestoreDevice() {}
	void RenderFrame(unsigned int) {}
	LRESULT WndProc(HWND, UINT, WPARAM, LPARAM) { return 0; }
	bool IsInitialized() { return false; }
	bool WantCaptureMouse() { return false; }
	bool WantTextInput() { return false; }
}
#elif defined(_WIN32)
#include "core/TMGlobal.h"
#include "render/RenderDevice.h"
#include "scene/TMFieldScene.h"

#include <imgui.h>
#include <imgui_impl_dx9.h>
#include <imgui_impl_win32.h>

#include <cstdio>

extern IMGUI_IMPL_API LRESULT ImGui_ImplWin32_WndProcHandler(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);

namespace
{
	bool g_bImGuiInitialized = false;
	HWND g_hImGuiWnd = nullptr;
	IDirect3DDevice9* g_pImGuiDevice = nullptr;

	bool FileExistsA(const char* path)
	{
		DWORD attr = GetFileAttributesA(path);
		return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0;
	}

	void ConfigureFonts(ImGuiIO& io)
	{
		float fontSize = 16.0f;
		if (g_pDevice)
		{
			if (g_pDevice->m_dwScreenWidth <= 800)
				fontSize = 14.5f;
			else if (g_pDevice->m_dwScreenWidth >= 1280)
				fontSize = 17.0f;
		}

		char winDir[MAX_PATH]{};
		if (GetWindowsDirectoryA(winDir, MAX_PATH) > 0)
		{
			const char* candidates[] = { "segoeui.ttf", "tahoma.ttf", "arial.ttf" };
			for (const char* face : candidates)
			{
				char fontPath[MAX_PATH]{};
				std::snprintf(fontPath, sizeof(fontPath), "%s\\Fonts\\%s", winDir, face);
				if (FileExistsA(fontPath))
				{
					ImFontConfig cfg{};
					cfg.OversampleH = 2;
					cfg.OversampleV = 2;
					if (io.Fonts->AddFontFromFileTTF(fontPath, fontSize, &cfg, io.Fonts->GetGlyphRangesDefault()) != nullptr)
						return;
				}
			}
		}

		io.Fonts->AddFontDefault();
	}

	void ConfigureTheme()
	{
		ImGui::StyleColorsDark();
		ImGuiStyle& style = ImGui::GetStyle();
		style.WindowRounding = 8.0f;
		style.ChildRounding = 6.0f;
		style.FrameRounding = 5.0f;
		style.PopupRounding = 6.0f;
		style.ScrollbarRounding = 6.0f;
		style.GrabRounding = 4.0f;
		style.TabRounding = 5.0f;
		style.WindowBorderSize = 1.0f;
		style.ChildBorderSize = 1.0f;
		style.FrameBorderSize = 1.0f;
		style.WindowPadding = ImVec2(12.0f, 10.0f);
		style.FramePadding = ImVec2(8.0f, 5.0f);
		style.ItemSpacing = ImVec2(8.0f, 6.0f);

		ImVec4* c = style.Colors;
		c[ImGuiCol_WindowBg] = ImVec4(0.063f, 0.075f, 0.102f, 0.96f);
		c[ImGuiCol_ChildBg] = ImVec4(0.086f, 0.102f, 0.137f, 0.92f);
		c[ImGuiCol_PopupBg] = ImVec4(0.075f, 0.090f, 0.122f, 0.98f);
		c[ImGuiCol_Border] = ImVec4(0.22f, 0.25f, 0.34f, 0.85f);
		c[ImGuiCol_FrameBg] = ImVec4(0.106f, 0.125f, 0.173f, 1.00f);
		c[ImGuiCol_FrameBgHovered] = ImVec4(0.155f, 0.184f, 0.250f, 1.00f);
		c[ImGuiCol_FrameBgActive] = ImVec4(0.227f, 0.180f, 0.094f, 1.00f);
		c[ImGuiCol_TitleBg] = ImVec4(0.078f, 0.094f, 0.129f, 1.00f);
		c[ImGuiCol_TitleBgActive] = ImVec4(0.110f, 0.129f, 0.180f, 1.00f);
		c[ImGuiCol_TitleBgCollapsed] = ImVec4(0.063f, 0.075f, 0.102f, 0.85f);
		c[ImGuiCol_CheckMark] = ImVec4(0.90f, 0.73f, 0.36f, 1.00f);
		c[ImGuiCol_SliderGrab] = ImVec4(0.81f, 0.63f, 0.28f, 1.00f);
		c[ImGuiCol_SliderGrabActive] = ImVec4(0.94f, 0.78f, 0.42f, 1.00f);
		c[ImGuiCol_Button] = ImVec4(0.125f, 0.149f, 0.204f, 1.00f);
		c[ImGuiCol_ButtonHovered] = ImVec4(0.220f, 0.255f, 0.345f, 1.00f);
		c[ImGuiCol_ButtonActive] = ImVec4(0.320f, 0.250f, 0.120f, 1.00f);
		c[ImGuiCol_Header] = ImVec4(0.227f, 0.180f, 0.094f, 0.85f);
		c[ImGuiCol_HeaderHovered] = ImVec4(0.310f, 0.245f, 0.125f, 0.90f);
		c[ImGuiCol_HeaderActive] = ImVec4(0.380f, 0.300f, 0.150f, 1.00f);
		c[ImGuiCol_Separator] = ImVec4(0.20f, 0.23f, 0.31f, 0.80f);
		c[ImGuiCol_Tab] = ImVec4(0.106f, 0.125f, 0.173f, 1.00f);
		c[ImGuiCol_TabHovered] = ImVec4(0.290f, 0.230f, 0.118f, 1.00f);
		c[ImGuiCol_TabSelected] = ImVec4(0.255f, 0.200f, 0.102f, 1.00f);
		c[ImGuiCol_PlotHistogram] = ImVec4(0.81f, 0.63f, 0.28f, 1.00f);
	}
}

namespace ImGuiOverlay
{
	void Initialize(HWND hWnd, IDirect3DDevice9* pDevice)
	{
		if (!hWnd || !pDevice)
			return;

		if (g_bImGuiInitialized)
		{
			if (g_hImGuiWnd == hWnd && g_pImGuiDevice == pDevice)
				return;
			Shutdown();
		}

		IMGUI_CHECKVERSION();
		ImGui::CreateContext();

		ImGuiIO& io = ImGui::GetIO();
		io.IniFilename = nullptr;
		// Preserva o cursor nativo do WYD (SCursor hardware ou software).
		io.ConfigFlags |= ImGuiConfigFlags_NoMouseCursorChange;

		ConfigureFonts(io);
		ConfigureTheme();

		if (!ImGui_ImplWin32_Init(hWnd))
		{
			ImGui::DestroyContext();
			return;
		}
		if (!ImGui_ImplDX9_Init(pDevice))
		{
			ImGui_ImplWin32_Shutdown();
			ImGui::DestroyContext();
			return;
		}

		g_hImGuiWnd = hWnd;
		g_pImGuiDevice = pDevice;
		g_bImGuiInitialized = true;
	}

	void Shutdown()
	{
		if (!g_bImGuiInitialized)
			return;

		ImGui_ImplDX9_Shutdown();
		ImGui_ImplWin32_Shutdown();
		ImGui::DestroyContext();

		g_bImGuiInitialized = false;
		g_hImGuiWnd = nullptr;
		g_pImGuiDevice = nullptr;
	}

	void OnInvalidateDevice()
	{
		if (g_bImGuiInitialized)
			ImGui_ImplDX9_InvalidateDeviceObjects();
	}

	void OnRestoreDevice()
	{
		if (g_bImGuiInitialized)
			ImGui_ImplDX9_CreateDeviceObjects();
	}

	void RenderFrame(unsigned int dwServerTime)
	{
		if (!g_bImGuiInitialized)
			return;

		ImGui_ImplDX9_NewFrame();
		ImGui_ImplWin32_NewFrame();
		ImGui::NewFrame();

		if (g_pCurrentScene != nullptr && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD)
		{
			auto* pField = static_cast<TMFieldScene*>(g_pCurrentScene);
			pField->m_QolHub.RenderImGui(dwServerTime);
		}

		ImGui::EndFrame();
		ImGui::Render();
		ImDrawData* drawData = ImGui::GetDrawData();
		if (drawData != nullptr && drawData->CmdListsCount > 0)
			ImGui_ImplDX9_RenderDrawData(drawData);
	}

	LRESULT WndProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam)
	{
		if (!g_bImGuiInitialized)
			return 0;
		return ImGui_ImplWin32_WndProcHandler(hWnd, msg, wParam, lParam);
	}

	bool IsInitialized()
	{
		return g_bImGuiInitialized;
	}

	bool WantCaptureMouse()
	{
		if (!g_bImGuiInitialized)
			return false;
		return ImGui::GetIO().WantCaptureMouse;
	}

	bool WantTextInput()
	{
		if (!g_bImGuiInitialized)
			return false;
		return ImGui::GetIO().WantTextInput;
	}
}
#endif
