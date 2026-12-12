#if !defined(_WIN32)

#include "platform/compat_inc/win32_compat.h"
#include "platform/vfs.h"

#include <ft2build.h>
#include FT_FREETYPE_H

#include <algorithm>
#include <cmath>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

namespace
{
// Minimal CP1252 -> Unicode mapping for 0x80..0x9F (all other bytes match Latin-1 1:1)
uint32_t cp1252_to_codepoint(uint8_t b)
{
	static constexpr uint16_t kTable[32] = {
	    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021,
	    0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D, 0x017D, 0x008F,
	    0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
	    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178};
	if (b >= 0x80 && b <= 0x9F)
		return kTable[b - 0x80];
	return b;
}

enum class GdiObjKind
{
	Bitmap,
	Font
};

struct GdiObject
{
	GdiObjKind kind;
	virtual ~GdiObject() = default;
	explicit GdiObject(GdiObjKind k) : kind(k) {}
};

struct GdiBitmap : GdiObject
{
	int width = 0;
	int height = 0;
	std::vector<uint32_t> pixels;
	GdiBitmap() : GdiObject(GdiObjKind::Bitmap) {}
};

struct GdiFont : GdiObject
{
	int pixel_height = 12;
	int weight = 400;
	std::string face_name;
	GdiFont() : GdiObject(GdiObjKind::Font) {}
};

struct GdiDC
{
	GdiBitmap* bitmap = nullptr;
	GdiFont* font = nullptr;
	int bk_mode = OPAQUE;
	COLORREF text_color = RGB(255, 255, 255);
	COLORREF bk_color = RGB(0, 0, 0);
};

FT_Library g_ft_lib = nullptr;
FT_Face g_ft_face = nullptr;
FT_Face g_ft_face_bold = nullptr;
std::vector<uint8_t> g_font_bytes;
std::vector<uint8_t> g_font_bytes_bold;

bool try_load_face_from_path(const std::string& path, std::vector<uint8_t>& storage, FT_Face& out_face)
{
	FILE* fp = std::fopen(path.c_str(), "rb");
	if (!fp)
		return false;
	std::fseek(fp, 0, SEEK_END);
	long sz = std::ftell(fp);
	if (sz <= 0)
	{
		std::fclose(fp);
		return false;
	}
	std::fseek(fp, 0, SEEK_SET);
	storage.resize(static_cast<size_t>(sz));
	size_t n = std::fread(storage.data(), 1, static_cast<size_t>(sz), fp);
	std::fclose(fp);
	storage.resize(n);
	if (FT_New_Memory_Face(g_ft_lib, storage.data(), static_cast<FT_Long>(storage.size()), 0, &out_face) == 0)
		return true;
	storage.clear();
	out_face = nullptr;
	return false;
}

void ensure_freetype()
{
	if (g_ft_lib != nullptr)
		return;
	if (FT_Init_FreeType(&g_ft_lib) != 0)
		return;

	const char* regular_candidates[] = {
	    "Font/FreeSans.ttf",
	    "Font/tahoma.ttf",
	    "Font/arial.ttf",
	    "UI/FreeSans.ttf",
	    "UI/font.ttf",
	    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
	    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
	    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
	    "/usr/share/fonts/truetype/hack/Hack-Regular.ttf"};
	for (const char* cand : regular_candidates)
	{
		std::string p = (cand[0] == '/') ? std::string(cand) : tm_vfs::resolve_read(cand);
		if (try_load_face_from_path(p, g_font_bytes, g_ft_face))
			break;
	}

	const char* bold_candidates[] = {
	    "Font/tahomabd.ttf",
	    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
	    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
	    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
	    "/usr/share/fonts/truetype/hack/Hack-Bold.ttf"};
	for (const char* cand : bold_candidates)
	{
		std::string p = (cand[0] == '/') ? std::string(cand) : tm_vfs::resolve_read(cand);
		if (try_load_face_from_path(p, g_font_bytes_bold, g_ft_face_bold))
			break;
	}
}

FT_Face select_face(const GdiFont* font)
{
	ensure_freetype();
	FT_Face face = (font && font->weight >= 600 && g_ft_face_bold) ? g_ft_face_bold : g_ft_face;
	if (!face)
		return nullptr;
	int px = font ? std::max(8, std::abs(font->pixel_height)) : 12;
	FT_Set_Pixel_Sizes(face, 0, static_cast<FT_UInt>(px));
	return face;
}
} // namespace

HDC CreateCompatibleDC(HDC)
{
	return static_cast<HDC>(new GdiDC());
}

BOOL DeleteDC(HDC hdc)
{
	delete static_cast<GdiDC*>(hdc);
	return TRUE;
}

HBITMAP CreateDIBSection(HDC, const BITMAPINFO* pbmi, UINT, void** ppvBits, HANDLE, DWORD)
{
	if (!pbmi)
		return nullptr;
	auto* bmp = new GdiBitmap();
	bmp->width = std::max(1, static_cast<int>(pbmi->bmiHeader.biWidth));
	bmp->height = std::max(1, std::abs(static_cast<int>(pbmi->bmiHeader.biHeight)));
	bmp->pixels.assign(static_cast<size_t>(bmp->width) * static_cast<size_t>(bmp->height), 0u);
	if (ppvBits)
		*ppvBits = bmp->pixels.data();
	return static_cast<HBITMAP>(bmp);
}

HFONT CreateFontA(int cHeight, int, int, int, int cWeight, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, DWORD, LPCSTR pszFaceName)
{
	auto* f = new GdiFont();
	f->pixel_height = (cHeight == 0) ? 12 : std::abs(cHeight);
	f->weight = cWeight;
	if (pszFaceName)
		f->face_name = pszFaceName;
	return static_cast<HFONT>(f);
}

HGDIOBJ SelectObject(HDC hdc, HGDIOBJ h)
{
	auto* dc = static_cast<GdiDC*>(hdc);
	auto* obj = static_cast<GdiObject*>(h);
	if (!dc || !obj)
		return nullptr;
	if (obj->kind == GdiObjKind::Bitmap)
	{
		HGDIOBJ prev = dc->bitmap;
		dc->bitmap = static_cast<GdiBitmap*>(obj);
		return prev;
	}
	if (obj->kind == GdiObjKind::Font)
	{
		HGDIOBJ prev = dc->font;
		dc->font = static_cast<GdiFont*>(obj);
		return prev;
	}
	return nullptr;
}

BOOL DeleteObject(HGDIOBJ ho)
{
	if (!ho)
		return FALSE;
	delete static_cast<GdiObject*>(ho);
	return TRUE;
}

int SetBkMode(HDC hdc, int mode)
{
	auto* dc = static_cast<GdiDC*>(hdc);
	if (!dc)
		return OPAQUE;
	int prev = dc->bk_mode;
	dc->bk_mode = mode;
	return prev;
}

COLORREF SetTextColor(HDC hdc, COLORREF color)
{
	auto* dc = static_cast<GdiDC*>(hdc);
	if (!dc)
		return 0;
	COLORREF prev = dc->text_color;
	dc->text_color = color;
	return prev;
}

COLORREF SetBkColor(HDC hdc, COLORREF color)
{
	auto* dc = static_cast<GdiDC*>(hdc);
	if (!dc)
		return 0;
	COLORREF prev = dc->bk_color;
	dc->bk_color = color;
	return prev;
}

BOOL SetMapMode(HDC, int) { return TRUE; }
BOOL SetTextAlign(HDC, UINT) { return TRUE; }
BOOL StretchBlt(HDC, int, int, int, int, HDC, int, int, int, int, DWORD) { return TRUE; }

int FillRect(HDC hDC, const RECT* lprc, HBRUSH)
{
	auto* dc = static_cast<GdiDC*>(hDC);
	if (!dc || !dc->bitmap || !lprc)
		return 0;
	int x0 = std::max(0, static_cast<int>(lprc->left));
	int y0 = std::max(0, static_cast<int>(lprc->top));
	int x1 = std::min(dc->bitmap->width, static_cast<int>(lprc->right));
	int y1 = std::min(dc->bitmap->height, static_cast<int>(lprc->bottom));
	for (int y = y0; y < y1; ++y)
	{
		uint32_t* row = dc->bitmap->pixels.data() + static_cast<size_t>(y) * dc->bitmap->width;
		for (int x = x0; x < x1; ++x)
			row[x] = 0u;
	}
	return 1;
}

BOOL GetTextExtentPoint32A(HDC hdc, LPCSTR lpString, int c, LPSIZE psizl)
{
	if (!psizl)
		return FALSE;
	psizl->cx = 0;
	psizl->cy = 12;
	if (!lpString || c <= 0)
		return TRUE;

	auto* dc = static_cast<GdiDC*>(hdc);
	FT_Face face = select_face(dc ? dc->font : nullptr);
	int px_h = (dc && dc->font) ? dc->font->pixel_height : 12;
	psizl->cy = px_h;

	if (!face)
	{
		psizl->cx = c * std::max(5, px_h / 2);
		return TRUE;
	}

	int pen_x = 0;
	for (int i = 0; i < c; ++i)
	{
		uint32_t cp = cp1252_to_codepoint(static_cast<uint8_t>(lpString[i]));
		if (FT_Load_Char(face, cp, FT_LOAD_DEFAULT) == 0)
			pen_x += static_cast<int>((face->glyph->advance.x + 32) >> 6);
		else
			pen_x += std::max(5, px_h / 2);
	}
	psizl->cx = pen_x;
	return TRUE;
}

BOOL TextOutA(HDC hdc, int x, int y, LPCSTR lpString, int c)
{
	auto* dc = static_cast<GdiDC*>(hdc);
	if (!dc || !dc->bitmap || !lpString || c <= 0)
		return FALSE;

	FT_Face face = select_face(dc->font);
	int px_h = dc->font ? dc->font->pixel_height : 12;
	const int w = dc->bitmap->width;
	const int h = dc->bitmap->height;

	// If opaque mode (2), clear strip for the string width first (matches TMFont2 space-clearing)
	if (dc->bk_mode == OPAQUE)
	{
		SIZE sz{};
		GetTextExtentPoint32A(hdc, lpString, c, &sz);
		int x0 = std::max(0, x);
		int y0 = std::max(0, y);
		int x1 = std::min(w, x + static_cast<int>(sz.cx));
		int y1 = std::min(h, y + px_h + 1);
		for (int py = y0; py < y1; ++py)
		{
			uint32_t* row = dc->bitmap->pixels.data() + static_cast<size_t>(py) * w;
			for (int px = x0; px < x1; ++px)
				row[px] = 0u;
		}
	}

	if (!face)
		return TRUE;

	int ascender = static_cast<int>((face->size->metrics.ascender + 32) >> 6);
	if (ascender <= 0 || ascender > px_h)
		ascender = px_h - 2;

	int pen_x = x;
	for (int i = 0; i < c; ++i)
	{
		uint32_t cp = cp1252_to_codepoint(static_cast<uint8_t>(lpString[i]));
		if (FT_Load_Char(face, cp, FT_LOAD_RENDER | FT_LOAD_TARGET_LIGHT) != 0)
		{
			pen_x += std::max(5, px_h / 2);
			continue;
		}
		FT_GlyphSlot slot = face->glyph;
		const FT_Bitmap& bm = slot->bitmap;
		int gx = pen_x + slot->bitmap_left;
		int gy = y + ascender - slot->bitmap_top;

		for (unsigned int row = 0; row < bm.rows; ++row)
		{
			int dy = gy + static_cast<int>(row);
			if (dy < 0 || dy >= h)
				continue;
			uint32_t* dst_row = dc->bitmap->pixels.data() + static_cast<size_t>(dy) * w;
			const uint8_t* src_row = bm.buffer + static_cast<size_t>(row) * std::abs(bm.pitch);
			for (unsigned int col = 0; col < bm.width; ++col)
			{
				int dx = gx + static_cast<int>(col);
				if (dx < 0 || dx >= w)
					continue;
				uint8_t cov = src_row[col];
				if (cov == 0)
					continue;
				// Mild stem boost so 12px glyphs remain crisp after A4R4G4B4 quantization in TMFont2
				uint32_t boosted = static_cast<uint32_t>(
				    std::min(255.0f, std::pow(static_cast<float>(cov) / 255.0f, 0.72f) * 255.0f + 0.5f));
				uint32_t existing = dst_row[dx] & 0xFFu;
				uint32_t merged = std::max(existing, boosted);
				dst_row[dx] = (merged << 24) | (merged << 16) | (merged << 8) | merged;
			}
		}

		pen_x += static_cast<int>((slot->advance.x + 32) >> 6);
	}
	return TRUE;
}

#endif // !defined(_WIN32)
