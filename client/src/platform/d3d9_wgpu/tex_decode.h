#pragma once

#include "platform/compat_inc/d3d9.h"

#include <cstddef>
#include <cstdint>
#include <vector>

namespace tm_tex
{
struct DecodedImage
{
	uint32_t width = 0;
	uint32_t height = 0;
	D3DFORMAT orig_format = D3DFMT_A8R8G8B8;
	std::vector<uint8_t> rgba; // width * height * 4 (R, G, B, A)
};

// Decode TGA or DDS (uncompressed or BC1/BC2/BC3) from memory and apply optional D3DX ColorKey.
bool decode_image_memory(const uint8_t* data, size_t size, D3DCOLOR color_key, DecodedImage& out);

// Convert a locked CPU D3D9 surface buffer (A4R4G4B4, A8R8G8B8, X8R8G8B8, R5G6B5, A1R5G5B5) into RGBA8.
void convert_d3d_surface_to_rgba(const uint8_t* src, uint32_t width, uint32_t height, uint32_t pitch,
                                 D3DFORMAT fmt, std::vector<uint8_t>& out_rgba);

// Inverse conversion: pack RGBA8 pixels into a lockable CPU D3D9 surface buffer so GetSurfaceLevel/LockRect reads loaded textures.
void convert_rgba_to_d3d_surface(const uint8_t* rgba, uint32_t width, uint32_t height,
                                 D3DFORMAT fmt, std::vector<uint8_t>& out_d3d);

// Bytes per pixel for lockable uncompressed D3DFORMATs.
uint32_t format_bpp(D3DFORMAT fmt);

// Write RGBA8 pixels to a valid PNG file (minimal stored-zlib PNG, zero external dependencies).
bool write_png_rgba(const char* path, uint32_t width, uint32_t height, const uint8_t* rgba);
} // namespace tm_tex
