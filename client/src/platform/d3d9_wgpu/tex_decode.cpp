#if defined(TM_BACKEND_WEBGPU)

#include "platform/d3d9_wgpu/tex_decode.h"

#include <algorithm>
#include <cstdio>
#include <cstring>

namespace tm_tex
{
namespace
{
uint16_t rd16(const uint8_t* p)
{
	return static_cast<uint16_t>(p[0] | (static_cast<uint16_t>(p[1]) << 8));
}
uint32_t rd32(const uint8_t* p)
{
	return static_cast<uint32_t>(p[0]) | (static_cast<uint32_t>(p[1]) << 8) |
	       (static_cast<uint32_t>(p[2]) << 16) | (static_cast<uint32_t>(p[3]) << 24);
}

void unpack_rgb565(uint16_t c, uint8_t& r, uint8_t& g, uint8_t& b)
{
	uint8_t r5 = (c >> 11) & 0x1Fu;
	uint8_t g6 = (c >> 5) & 0x3Fu;
	uint8_t b5 = c & 0x1Fu;
	r = static_cast<uint8_t>((r5 << 3) | (r5 >> 2));
	g = static_cast<uint8_t>((g6 << 2) | (g6 >> 4));
	b = static_cast<uint8_t>((b5 << 3) | (b5 >> 2));
}

void unpack_a1r5g5b5(uint16_t c, uint8_t& r, uint8_t& g, uint8_t& b, uint8_t& a)
{
	a = (c & 0x8000u) ? 255u : 0u;
	uint8_t r5 = (c >> 10) & 0x1Fu;
	uint8_t g5 = (c >> 5) & 0x1Fu;
	uint8_t b5 = c & 0x1Fu;
	r = static_cast<uint8_t>((r5 << 3) | (r5 >> 2));
	g = static_cast<uint8_t>((g5 << 3) | (g5 >> 2));
	b = static_cast<uint8_t>((b5 << 3) | (b5 >> 2));
}

void unpack_a4r4g4b4(uint16_t c, uint8_t& r, uint8_t& g, uint8_t& b, uint8_t& a)
{
	a = static_cast<uint8_t>(((c >> 12) & 0xFu) * 17u);
	r = static_cast<uint8_t>(((c >> 8) & 0xFu) * 17u);
	g = static_cast<uint8_t>(((c >> 4) & 0xFu) * 17u);
	b = static_cast<uint8_t>((c & 0xFu) * 17u);
}

void apply_color_key(std::vector<uint8_t>& rgba, D3DCOLOR color_key)
{
	if ((color_key >> 24) == 0)
		return;
	const uint8_t kr = static_cast<uint8_t>((color_key >> 16) & 0xFFu);
	const uint8_t kg = static_cast<uint8_t>((color_key >> 8) & 0xFFu);
	const uint8_t kb = static_cast<uint8_t>(color_key & 0xFFu);
	for (size_t i = 0; i + 3 < rgba.size(); i += 4)
	{
		if (rgba[i] == kr && rgba[i + 1] == kg && rgba[i + 2] == kb)
		{
			rgba[i] = 0;
			rgba[i + 1] = 0;
			rgba[i + 2] = 0;
			rgba[i + 3] = 0;
		}
	}
}

void decode_bc1_block(const uint8_t* blk, uint8_t out_rgba[16][4], bool is_bc1_alpha)
{
	uint16_t c0 = rd16(blk);
	uint16_t c1 = rd16(blk + 2);
	uint8_t pal[4][4]{};
	unpack_rgb565(c0, pal[0][0], pal[0][1], pal[0][2]);
	pal[0][3] = 255;
	unpack_rgb565(c1, pal[1][0], pal[1][1], pal[1][2]);
	pal[1][3] = 255;

	if (!is_bc1_alpha || c0 > c1)
	{
		for (int c = 0; c < 3; ++c)
		{
			pal[2][c] = static_cast<uint8_t>((2 * pal[0][c] + pal[1][c] + 1) / 3);
			pal[3][c] = static_cast<uint8_t>((pal[0][c] + 2 * pal[1][c] + 1) / 3);
		}
		pal[2][3] = 255;
		pal[3][3] = 255;
	}
	else
	{
		for (int c = 0; c < 3; ++c)
		{
			pal[2][c] = static_cast<uint8_t>((pal[0][c] + pal[1][c]) / 2);
			pal[3][c] = 0;
		}
		pal[2][3] = 255;
		pal[3][3] = 0;
	}

	uint32_t bits = rd32(blk + 4);
	for (int i = 0; i < 16; ++i)
	{
		uint32_t idx = (bits >> (i * 2)) & 3u;
		std::memcpy(out_rgba[i], pal[idx], 4);
	}
}

void decode_bc2_block(const uint8_t* blk, uint8_t out_rgba[16][4])
{
	decode_bc1_block(blk + 8, out_rgba, false);
	for (int i = 0; i < 16; ++i)
	{
		uint8_t byte = blk[i / 2];
		uint8_t a4 = (i & 1) ? ((byte >> 4) & 0xFu) : (byte & 0xFu);
		out_rgba[i][3] = static_cast<uint8_t>(a4 * 17u);
	}
}

void decode_bc3_block(const uint8_t* blk, uint8_t out_rgba[16][4])
{
	decode_bc1_block(blk + 8, out_rgba, false);
	uint8_t a[8];
	a[0] = blk[0];
	a[1] = blk[1];
	if (a[0] > a[1])
	{
		for (int i = 1; i <= 6; ++i)
			a[i + 1] = static_cast<uint8_t>(((7 - i) * a[0] + i * a[1] + 3) / 7);
	}
	else
	{
		for (int i = 1; i <= 4; ++i)
			a[i + 1] = static_cast<uint8_t>(((5 - i) * a[0] + i * a[1] + 2) / 5);
		a[6] = 0;
		a[7] = 255;
	}
	uint64_t abits = 0;
	for (int i = 0; i < 6; ++i)
		abits |= static_cast<uint64_t>(blk[2 + i]) << (i * 8);
	for (int i = 0; i < 16; ++i)
		out_rgba[i][3] = a[(abits >> (i * 3)) & 7u];
}

bool decode_dds(const uint8_t* data, size_t size, DecodedImage& out)
{
	if (size < 128 || std::memcmp(data, "DDS ", 4) != 0)
		return false;
	const uint32_t h = rd32(data + 12);
	const uint32_t w = rd32(data + 16);
	if (w == 0 || h == 0 || w > 8192 || h > 8192)
		return false;

	const uint32_t pf_flags = rd32(data + 80);
	const uint32_t fourcc = rd32(data + 84);
	const uint32_t rgb_bits = rd32(data + 88);
	const uint32_t r_mask = rd32(data + 92);
	const uint32_t g_mask = rd32(data + 96);
	const uint32_t b_mask = rd32(data + 100);
	const uint32_t a_mask = rd32(data + 104);

	out.width = w;
	out.height = h;
	out.rgba.assign(static_cast<size_t>(w) * h * 4, 255);

	const uint8_t* src = data + 128;
	const size_t avail = size - 128;

	if (pf_flags & 0x4u) // DDPF_FOURCC
	{
		int mode = 0;
		if (fourcc == MAKEFOURCC('D', 'X', 'T', '1')) { mode = 1; out.orig_format = D3DFMT_DXT1; }
		else if (fourcc == MAKEFOURCC('D', 'X', 'T', '2') || fourcc == MAKEFOURCC('D', 'X', 'T', '3')) { mode = 2; out.orig_format = D3DFMT_DXT3; }
		else if (fourcc == MAKEFOURCC('D', 'X', 'T', '4') || fourcc == MAKEFOURCC('D', 'X', 'T', '5')) { mode = 3; out.orig_format = D3DFMT_DXT5; }
		else return false;

		const uint32_t bx = (w + 3) / 4;
		const uint32_t by = (h + 3) / 4;
		const size_t blk_sz = (mode == 1) ? 8 : 16;
		if (avail < static_cast<size_t>(bx) * by * blk_sz)
			return false;

		uint8_t blk_px[16][4];
		for (uint32_t y = 0; y < by; ++y)
		{
			for (uint32_t x = 0; x < bx; ++x)
			{
				const uint8_t* blk = src + (static_cast<size_t>(y) * bx + x) * blk_sz;
				if (mode == 1) decode_bc1_block(blk, blk_px, true);
				else if (mode == 2) decode_bc2_block(blk, blk_px);
				else decode_bc3_block(blk, blk_px);

				for (uint32_t py = 0; py < 4; ++py)
				{
					uint32_t dy = y * 4 + py;
					if (dy >= h) continue;
					for (uint32_t px = 0; px < 4; ++px)
					{
						uint32_t dx = x * 4 + px;
						if (dx >= w) continue;
						std::memcpy(&out.rgba[(static_cast<size_t>(dy) * w + dx) * 4], blk_px[py * 4 + px], 4);
					}
				}
			}
		}
		return true;
	}

	// Uncompressed DDS
	auto extract_channel = [](uint32_t px, uint32_t mask) -> uint8_t {
		if (mask == 0) return 0;
		int shift = 0;
		uint32_t m = mask;
		while ((m & 1u) == 0) { m >>= 1; ++shift; }
		uint32_t val = (px & mask) >> shift;
		if (m == 0xFFu) return static_cast<uint8_t>(val);
		if (m == 0) return 0;
		return static_cast<uint8_t>((val * 255u + m / 2u) / m);
	};

	const uint32_t bpp = rgb_bits / 8;
	if (bpp < 2 || bpp > 4 || avail < static_cast<size_t>(w) * h * bpp)
		return false;
	out.orig_format = (bpp == 4) ? D3DFMT_A8R8G8B8 : D3DFMT_A4R4G4B4;
	const bool has_alpha = (pf_flags & 0x1u) != 0 && a_mask != 0;
	for (size_t i = 0; i < static_cast<size_t>(w) * h; ++i)
	{
		uint32_t px = 0;
		std::memcpy(&px, src + i * bpp, bpp);
		out.rgba[i * 4 + 0] = extract_channel(px, r_mask);
		out.rgba[i * 4 + 1] = extract_channel(px, g_mask);
		out.rgba[i * 4 + 2] = extract_channel(px, b_mask);
		out.rgba[i * 4 + 3] = has_alpha ? extract_channel(px, a_mask) : 255u;
	}
	return true;
}

bool decode_tga(const uint8_t* data, size_t size, DecodedImage& out)
{
	if (size < 18)
		return false;
	const uint8_t id_len = data[0];
	const uint8_t color_map_type = data[1];
	const uint8_t image_type = data[2];
	const uint16_t cmap_len = rd16(data + 5);
	const uint8_t cmap_bits = data[7];
	const uint16_t w = rd16(data + 12);
	const uint16_t h = rd16(data + 14);
	const uint8_t bpp = data[16];
	const uint8_t desc = data[17];

	if (w == 0 || h == 0 || w > 8192 || h > 8192)
		return false;
	const bool is_rle = (image_type == 10 || image_type == 11);
	const bool is_raw = (image_type == 2 || image_type == 3);
	if (!is_rle && !is_raw)
		return false;
	if (bpp != 8 && bpp != 16 && bpp != 24 && bpp != 32)
		return false;

	const size_t cmap_bytes = color_map_type ? (static_cast<size_t>(cmap_len) * ((cmap_bits + 7) / 8)) : 0;
	size_t pos = 18 + id_len + cmap_bytes;
	if (pos >= size)
		return false;

	out.width = w;
	out.height = h;
	out.orig_format = (bpp == 32) ? D3DFMT_A8R8G8B8 : (bpp == 16 ? D3DFMT_A1R5G5B5 : D3DFMT_X8R8G8B8);
	out.rgba.assign(static_cast<size_t>(w) * h * 4, 255);

	const size_t total = static_cast<size_t>(w) * h;
	const size_t bytes_pp = bpp / 8;
	const bool top_origin = (desc & 0x20u) != 0;
	const bool right_origin = (desc & 0x10u) != 0;

	auto read_pixel = [&](uint8_t px[4]) -> bool {
		if (pos + bytes_pp > size)
			return false;
		if (bpp == 32)
		{
			px[0] = data[pos + 2];
			px[1] = data[pos + 1];
			px[2] = data[pos + 0];
			px[3] = data[pos + 3];
		}
		else if (bpp == 24)
		{
			px[0] = data[pos + 2];
			px[1] = data[pos + 1];
			px[2] = data[pos + 0];
			px[3] = 255;
		}
		else if (bpp == 16)
		{
			uint16_t v = rd16(data + pos);
			unpack_a1r5g5b5(v, px[0], px[1], px[2], px[3]);
			// Many WYD 16-bit TGAs have alpha bit 0 when opaque; match D3DX behavior if alpha_bits == 0
			if ((desc & 0x0Fu) == 0)
				px[3] = 255;
		}
		else
		{
			px[0] = px[1] = px[2] = data[pos];
			px[3] = 255;
		}
		pos += bytes_pp;
		return true;
	};

	auto store_pixel = [&](size_t idx, const uint8_t px[4]) {
		uint32_t sx = static_cast<uint32_t>(idx % w);
		uint32_t sy = static_cast<uint32_t>(idx / w);
		uint32_t dx = right_origin ? (w - 1 - sx) : sx;
		uint32_t dy = top_origin ? sy : (h - 1 - sy);
		std::memcpy(&out.rgba[(static_cast<size_t>(dy) * w + dx) * 4], px, 4);
	};

	size_t idx = 0;
	if (!is_rle)
	{
		uint8_t px[4];
		while (idx < total)
		{
			if (!read_pixel(px))
				break;
			store_pixel(idx++, px);
		}
	}
	else
	{
		uint8_t px[4];
		while (idx < total && pos < size)
		{
			uint8_t hdr = data[pos++];
			uint32_t count = (hdr & 0x7Fu) + 1;
			if (hdr & 0x80u)
			{
				if (!read_pixel(px))
					break;
				for (uint32_t k = 0; k < count && idx < total; ++k)
					store_pixel(idx++, px);
			}
			else
			{
				for (uint32_t k = 0; k < count && idx < total; ++k)
				{
					if (!read_pixel(px))
						break;
					store_pixel(idx++, px);
				}
			}
		}
	}
	return idx > 0;
}
} // namespace

bool decode_image_memory(const uint8_t* data, size_t size, D3DCOLOR color_key, DecodedImage& out)
{
	if (!data || size < 18)
		return false;
	bool ok = false;
	if (size >= 128 && std::memcmp(data, "DDS ", 4) == 0)
		ok = decode_dds(data, size, out);
	else
		ok = decode_tga(data, size, out);
	if (!ok)
		return false;
	apply_color_key(out.rgba, color_key);
	return true;
}

uint32_t format_bpp(D3DFORMAT fmt)
{
	switch (fmt)
	{
	case D3DFMT_A4R4G4B4:
	case D3DFMT_X4R4G4B4:
	case D3DFMT_A1R5G5B5:
	case D3DFMT_X1R5G5B5:
	case D3DFMT_R5G6B5:
		return 2;
	case D3DFMT_A8:
		return 1;
	default:
		return 4;
	}
}

void convert_d3d_surface_to_rgba(const uint8_t* src, uint32_t width, uint32_t height, uint32_t pitch,
                                 D3DFORMAT fmt, std::vector<uint8_t>& out_rgba)
{
	out_rgba.resize(static_cast<size_t>(width) * height * 4);
	for (uint32_t y = 0; y < height; ++y)
	{
		const uint8_t* row = src + static_cast<size_t>(y) * pitch;
		uint8_t* dst = out_rgba.data() + static_cast<size_t>(y) * width * 4;
		for (uint32_t x = 0; x < width; ++x)
		{
			if (fmt == D3DFMT_A4R4G4B4 || fmt == D3DFMT_X4R4G4B4)
			{
				uint16_t v = rd16(row + x * 2);
				unpack_a4r4g4b4(v, dst[x * 4 + 0], dst[x * 4 + 1], dst[x * 4 + 2], dst[x * 4 + 3]);
				if (fmt == D3DFMT_X4R4G4B4) dst[x * 4 + 3] = 255;
			}
			else if (fmt == D3DFMT_A1R5G5B5 || fmt == D3DFMT_X1R5G5B5)
			{
				uint16_t v = rd16(row + x * 2);
				unpack_a1r5g5b5(v, dst[x * 4 + 0], dst[x * 4 + 1], dst[x * 4 + 2], dst[x * 4 + 3]);
				if (fmt == D3DFMT_X1R5G5B5) dst[x * 4 + 3] = 255;
			}
			else if (fmt == D3DFMT_R5G6B5)
			{
				uint16_t v = rd16(row + x * 2);
				unpack_rgb565(v, dst[x * 4 + 0], dst[x * 4 + 1], dst[x * 4 + 2]);
				dst[x * 4 + 3] = 255;
			}
			else if (fmt == D3DFMT_A8B8G8R8 || fmt == D3DFMT_X8B8G8R8)
			{
				dst[x * 4 + 0] = row[x * 4 + 0];
				dst[x * 4 + 1] = row[x * 4 + 1];
				dst[x * 4 + 2] = row[x * 4 + 2];
				dst[x * 4 + 3] = (fmt == D3DFMT_X8B8G8R8) ? 255 : row[x * 4 + 3];
			}
			else if (fmt == D3DFMT_A8)
			{
				dst[x * 4 + 0] = 255;
				dst[x * 4 + 1] = 255;
				dst[x * 4 + 2] = 255;
				dst[x * 4 + 3] = row[x];
			}
			else // D3DFMT_A8R8G8B8 / X8R8G8B8 (BGRA bytes in LE)
			{
				dst[x * 4 + 0] = row[x * 4 + 2];
				dst[x * 4 + 1] = row[x * 4 + 1];
				dst[x * 4 + 2] = row[x * 4 + 0];
				dst[x * 4 + 3] = (fmt == D3DFMT_X8R8G8B8) ? 255 : row[x * 4 + 3];
			}
		}
	}
}

void convert_rgba_to_d3d_surface(const uint8_t* rgba, uint32_t width, uint32_t height,
                                 D3DFORMAT fmt, std::vector<uint8_t>& out_d3d)
{
	const uint32_t bpp = format_bpp(fmt);
	const size_t total = static_cast<size_t>(width) * height;
	out_d3d.resize(total * bpp);
	if (!rgba || total == 0)
		return;

	for (size_t i = 0; i < total; ++i)
	{
		const uint8_t r = rgba[i * 4 + 0];
		const uint8_t g = rgba[i * 4 + 1];
		const uint8_t b = rgba[i * 4 + 2];
		const uint8_t a = rgba[i * 4 + 3];

		if (fmt == D3DFMT_A4R4G4B4 || fmt == D3DFMT_X4R4G4B4)
		{
			const uint16_t a4 = (fmt == D3DFMT_X4R4G4B4) ? 0xFu : static_cast<uint16_t>(a >> 4);
			const uint16_t v = static_cast<uint16_t>((a4 << 12) | ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4));
			out_d3d[i * 2 + 0] = static_cast<uint8_t>(v & 0xFFu);
			out_d3d[i * 2 + 1] = static_cast<uint8_t>(v >> 8);
		}
		else if (fmt == D3DFMT_A1R5G5B5 || fmt == D3DFMT_X1R5G5B5)
		{
			const uint16_t a1 = (fmt == D3DFMT_X1R5G5B5 || a >= 128) ? 1u : 0u;
			const uint16_t v = static_cast<uint16_t>((a1 << 15) | ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3));
			out_d3d[i * 2 + 0] = static_cast<uint8_t>(v & 0xFFu);
			out_d3d[i * 2 + 1] = static_cast<uint8_t>(v >> 8);
		}
		else if (fmt == D3DFMT_R5G6B5)
		{
			const uint16_t v = static_cast<uint16_t>(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
			out_d3d[i * 2 + 0] = static_cast<uint8_t>(v & 0xFFu);
			out_d3d[i * 2 + 1] = static_cast<uint8_t>(v >> 8);
		}
		else if (fmt == D3DFMT_A8B8G8R8 || fmt == D3DFMT_X8B8G8R8)
		{
			out_d3d[i * 4 + 0] = r;
			out_d3d[i * 4 + 1] = g;
			out_d3d[i * 4 + 2] = b;
			out_d3d[i * 4 + 3] = (fmt == D3DFMT_X8B8G8R8) ? 255 : a;
		}
		else if (fmt == D3DFMT_A8)
		{
			out_d3d[i] = a;
		}
		else // D3DFMT_A8R8G8B8 / X8R8G8B8 (BGRA bytes in LE)
		{
			out_d3d[i * 4 + 0] = b;
			out_d3d[i * 4 + 1] = g;
			out_d3d[i * 4 + 2] = r;
			out_d3d[i * 4 + 3] = (fmt == D3DFMT_X8R8G8B8) ? 255 : a;
		}
	}
}

// Minimal zero-dependency uncompressed PNG writer (for --screenshot verification)
bool write_png_rgba(const char* path, uint32_t width, uint32_t height, const uint8_t* rgba)
{
	if (!path || !rgba || width == 0 || height == 0)
		return false;

	auto crc32 = [](const uint8_t* buf, size_t len) -> uint32_t {
		uint32_t c = 0xFFFFFFFFu;
		for (size_t i = 0; i < len; ++i)
		{
			c ^= buf[i];
			for (int k = 0; k < 8; ++k)
				c = (c & 1u) ? (0xEDB88320u ^ (c >> 1)) : (c >> 1);
		}
		return c ^ 0xFFFFFFFFu;
	};
	auto push_be32 = [](std::vector<uint8_t>& v, uint32_t x) {
		v.push_back(static_cast<uint8_t>((x >> 24) & 0xFFu));
		v.push_back(static_cast<uint8_t>((x >> 16) & 0xFFu));
		v.push_back(static_cast<uint8_t>((x >> 8) & 0xFFu));
		v.push_back(static_cast<uint8_t>(x & 0xFFu));
	};
	auto write_chunk = [&](std::vector<uint8_t>& out, const char tag[4], const std::vector<uint8_t>& body) {
		push_be32(out, static_cast<uint32_t>(body.size()));
		size_t tag_pos = out.size();
		out.insert(out.end(), tag, tag + 4);
		out.insert(out.end(), body.begin(), body.end());
		push_be32(out, crc32(out.data() + tag_pos, body.size() + 4));
	};

	std::vector<uint8_t> png = {0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A};
	std::vector<uint8_t> ihdr;
	push_be32(ihdr, width);
	push_be32(ihdr, height);
	ihdr.push_back(8); // bit depth
	ihdr.push_back(6); // RGBA
	ihdr.push_back(0);
	ihdr.push_back(0);
	ihdr.push_back(0);
	write_chunk(png, "IHDR", ihdr);

	// Raw scanlines (filter byte 0 + RGBA row) wrapped in stored zlib blocks
	std::vector<uint8_t> raw;
	raw.reserve(static_cast<size_t>(height) * (1 + width * 4));
	for (uint32_t y = 0; y < height; ++y)
	{
		raw.push_back(0);
		const uint8_t* row = rgba + static_cast<size_t>(y) * width * 4;
		raw.insert(raw.end(), row, row + width * 4);
	}

	uint32_t s1 = 1, s2 = 0;
	for (uint8_t b : raw)
	{
		s1 = (s1 + b) % 65521u;
		s2 = (s2 + s1) % 65521u;
	}
	uint32_t adler = (s2 << 16) | s1;

	std::vector<uint8_t> zbuf;
	zbuf.push_back(0x78);
	zbuf.push_back(0x01);
	size_t off = 0;
	while (off < raw.size())
	{
		uint16_t chunk = static_cast<uint16_t>(std::min<size_t>(65535, raw.size() - off));
		bool final_blk = (off + chunk >= raw.size());
		zbuf.push_back(final_blk ? 0x01 : 0x00);
		zbuf.push_back(static_cast<uint8_t>(chunk & 0xFFu));
		zbuf.push_back(static_cast<uint8_t>((chunk >> 8) & 0xFFu));
		uint16_t nlen = static_cast<uint16_t>(~chunk);
		zbuf.push_back(static_cast<uint8_t>(nlen & 0xFFu));
		zbuf.push_back(static_cast<uint8_t>((nlen >> 8) & 0xFFu));
		zbuf.insert(zbuf.end(), raw.begin() + static_cast<ptrdiff_t>(off), raw.begin() + static_cast<ptrdiff_t>(off + chunk));
		off += chunk;
	}
	push_be32(zbuf, adler);
	write_chunk(png, "IDAT", zbuf);
	write_chunk(png, "IEND", {});

	FILE* fp = std::fopen(path, "wb");
	if (!fp)
		return false;
	bool ok = std::fwrite(png.data(), 1, png.size(), fp) == png.size();
	std::fclose(fp);
	return ok;
}
} // namespace tm_tex

#endif // defined(TM_BACKEND_WEBGPU)
