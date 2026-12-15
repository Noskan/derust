#if defined(TM_BACKEND_WEBGPU)

#include "platform/d3d9_wgpu/d3d9_wgpu.h"
#include "platform/d3d9_wgpu/tex_decode.h"
#include "platform/compat_inc/d3dx9.h"
#include "platform/sdl_host.h"

#include <SDL2/SDL.h>
#if !defined(__EMSCRIPTEN__)
#include <SDL2/SDL_syswm.h>
#endif
#include <webgpu/webgpu.h>
#if !defined(__EMSCRIPTEN__)
#include <webgpu/wgpu.h>
#endif

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <string>
#include <unordered_map>
#include <vector>

namespace
{
std::string g_screenshot_path;
int g_screenshot_frame = -1;
int g_presented_frames = 0;

#if defined(__EMSCRIPTEN__)
WGPUInstance g_em_instance = nullptr;
WGPUSurface g_em_surface = nullptr;
WGPUAdapter g_em_adapter = nullptr;
WGPUDevice g_em_device = nullptr;
void (*g_em_on_ready)(bool) = nullptr;
#endif

inline WGPUStringView wgpu_str(const char* s)
{
	WGPUStringView v{};
	v.data = s;
	v.length = s ? std::strlen(s) : 0;
	return v;
}

inline uint32_t d3d_argb_to_rgba(D3DCOLOR c)
{
	uint8_t a = static_cast<uint8_t>((c >> 24) & 0xFFu);
	uint8_t r = static_cast<uint8_t>((c >> 16) & 0xFFu);
	uint8_t g = static_cast<uint8_t>((c >> 8) & 0xFFu);
	uint8_t b = static_cast<uint8_t>(c & 0xFFu);
	return static_cast<uint32_t>(r) | (static_cast<uint32_t>(g) << 8) |
	       (static_cast<uint32_t>(b) << 16) | (static_cast<uint32_t>(a) << 24);
}

// Unified 48-byte vertex format for all Fixed-Function 2D (XYZRHW) and 3D (XYZ) draws
struct WgpuVert
{
	float pos[4];
	float normal[3];
	uint32_t color; // RGBA8 unorm
	float uv0[2];
	float uv1[2];
};
static_assert(sizeof(WgpuVert) == 48, "WgpuVert must be 48 bytes");

// Exact 256-byte uniform snapshot (matches WebGPU minUniformBufferOffsetAlignment)
struct alignas(256) DrawUniforms
{
	float world[16];      // 0..63
	float wvp[16];        // 64..127
	float screen_fog[4];  // 128..143: (inv_w, inv_h, fog_start, fog_end)
	float fog_color[4];   // 144..159: (r, g, b, fog_enabled)
	float mat_diffuse[4]; // 160..175
	float mat_ambient[4]; // 176..191: (ambient*global_ambient + emissive)
	float light0_dir[4];  // 192..207: (dx, dy, dz, lighting_enabled)
	float light0_diff[4]; // 208..223: (r, g, b, light0_enabled)
	float tfactor[4];     // 224..239: D3DRS_TEXTUREFACTOR
	uint32_t stage0[4];   // 240..255: (color_op, color_arg1, color_arg2, alpha_op)
	uint32_t stage0_a[4]; // 256..271: (alpha_arg1, alpha_arg2, alpha_test_func, alpha_ref_u8)
	uint32_t stage1[4];   // 272..287: (color_op, color_arg1, color_arg2, alpha_op)
	uint32_t stage1_a[4]; // 288..303: (alpha_arg1, alpha_arg2, flags, tex_bound_mask)
	float light1_dir[4];  // 304..319: (dx, dy, dz, light1_enabled)
	float light1_diff[4]; // 320..335
	uint32_t pad[44];     // pad to 512 bytes (multiple of 256)
};
static_assert(sizeof(DrawUniforms) == 512, "DrawUniforms must be 512 bytes (multiple of 256)");

const char* kFfpWgsl = R"WGSL(
struct DrawUniforms {
    world: mat4x4<f32>,
    wvp: mat4x4<f32>,
    screen_fog: vec4<f32>,
    fog_color: vec4<f32>,
    mat_diffuse: vec4<f32>,
    mat_ambient: vec4<f32>,
    light0_dir: vec4<f32>,
    light0_diff: vec4<f32>,
    tfactor: vec4<f32>,
    stage0: vec4<u32>,
    stage0_a: vec4<u32>,
    stage1: vec4<u32>,
    stage1_a: vec4<u32>,
    light1_dir: vec4<f32>,
    light1_diff: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: DrawUniforms;
@group(1) @binding(0) var tex0: texture_2d<f32>;
@group(1) @binding(1) var samp0: sampler;
@group(1) @binding(2) var tex1: texture_2d<f32>;
@group(1) @binding(3) var samp1: sampler;

struct VsIn {
    @location(0) pos: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) diffuse: vec4<f32>,
    @location(1) uv0: vec2<f32>,
    @location(2) uv1: vec2<f32>,
    @location(3) fog_factor: f32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let flags = u.stage1_a.z;
    let is_rhw = (flags & 1u) != 0u;
    let has_vcolor = (flags & 2u) != 0u;

    if (is_rhw) {
        let ndc_x = in.pos.x * 2.0 * u.screen_fog.x - 1.0;
        let ndc_y = 1.0 - in.pos.y * 2.0 * u.screen_fog.y;
        let ndc_z = clamp(in.pos.z, 0.0, 1.0);
        out.clip_pos = vec4<f32>(ndc_x, ndc_y, ndc_z, 1.0);
        out.diffuse = in.color;
        out.fog_factor = 1.0;
    } else {
        let clip = u.wvp * vec4<f32>(in.pos.xyz, 1.0);
        out.clip_pos = clip;

        if (u.light0_dir.w > 0.5) {
            let n_world = normalize((u.world * vec4<f32>(in.normal, 0.0)).xyz + vec3<f32>(0.0, 0.00001, 0.0));
            let base_diff = select(u.mat_diffuse, in.color, has_vcolor);
            var lit_rgb = u.mat_ambient.rgb * select(vec3<f32>(1.0), in.color.rgb, has_vcolor);
            if (u.light0_diff.w > 0.5) {
                let ndl0 = max(dot(n_world, -normalize(u.light0_dir.xyz)), 0.0);
                lit_rgb += u.light0_diff.rgb * base_diff.rgb * ndl0;
            }
            if (u.light1_dir.w > 0.5) {
                let ndl1 = max(dot(n_world, -normalize(u.light1_dir.xyz)), 0.0);
                lit_rgb += u.light1_diff.rgb * base_diff.rgb * ndl1;
            }
            out.diffuse = vec4<f32>(clamp(lit_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), base_diff.a);
        } else {
            out.diffuse = select(vec4<f32>(1.0), in.color, has_vcolor);
        }

        if (u.fog_color.w > 0.5) {
            let dist = clip.w;
            let denom = max(u.screen_fog.w - u.screen_fog.z, 0.001);
            out.fog_factor = clamp((u.screen_fog.w - dist) / denom, 0.0, 1.0);
        } else {
            out.fog_factor = 1.0;
        }
    }

    out.uv0 = in.uv0;
    out.uv1 = in.uv1;
    return out;
}

fn select_arg(arg: u32, cur: vec4<f32>, diff: vec4<f32>, tex: vec4<f32>, tfac: vec4<f32>) -> vec4<f32> {
    let base_id = arg & 0xFu;
    var v = cur;
    if (base_id == 0u) { v = diff; }
    else if (base_id == 1u) { v = cur; }
    else if (base_id == 2u) { v = tex; }
    else if (base_id == 3u) { v = tfac; }
    if ((arg & 0x10u) != 0u) {
        v = vec4<f32>(1.0) - v;
    }
    if ((arg & 0x20u) != 0u) {
        v = vec4<f32>(v.a, v.a, v.a, v.a);
    }
    return v;
}

fn eval_color_op(op: u32, a1: vec4<f32>, a2: vec4<f32>, tex: vec4<f32>, diff: vec4<f32>, cur: vec4<f32>, tfac: vec4<f32>) -> vec3<f32> {
    if (op == 2u) { return a1.rgb; }                         // SELECTARG1
    if (op == 3u) { return a2.rgb; }                         // SELECTARG2
    if (op == 4u) { return a1.rgb * a2.rgb; }                // MODULATE
    if (op == 5u) { return min(a1.rgb * a2.rgb * 2.0, vec3<f32>(1.0)); } // MODULATE2X
    if (op == 6u) { return min(a1.rgb * a2.rgb * 4.0, vec3<f32>(1.0)); } // MODULATE4X
    if (op == 7u) { return min(a1.rgb + a2.rgb, vec3<f32>(1.0)); }       // ADD
    if (op == 8u) { return clamp(a1.rgb + a2.rgb - vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0)); } // ADDSIGNED
    if (op == 10u) { return max(a1.rgb - a2.rgb, vec3<f32>(0.0)); }      // SUBTRACT
    if (op == 11u) { return clamp(a1.rgb + a2.rgb - a1.rgb * a2.rgb, vec3<f32>(0.0), vec3<f32>(1.0)); } // ADDSMOOTH
    if (op == 12u) { return mix(a2.rgb, a1.rgb, diff.a); }               // BLENDDIFFUSEALPHA
    if (op == 13u) { return mix(a2.rgb, a1.rgb, tex.a); }                // BLENDTEXTUREALPHA
    if (op == 14u) { return mix(a2.rgb, a1.rgb, tfac.a); }               // BLENDFACTORALPHA
    if (op == 16u) { return mix(a2.rgb, a1.rgb, cur.a); }                // BLENDCURRENTALPHA
    if (op == 18u) { return clamp(a1.rgb + a1.a * a2.rgb, vec3<f32>(0.0), vec3<f32>(1.0)); } // MODULATEALPHA_ADDCOLOR
    return a1.rgb * a2.rgb;
}

fn eval_alpha_op(op: u32, a1: vec4<f32>, a2: vec4<f32>) -> f32 {
    if (op == 2u) { return a1.a; }
    if (op == 3u) { return a2.a; }
    if (op == 4u) { return a1.a * a2.a; }
    if (op == 5u) { return min(a1.a * a2.a * 2.0, 1.0); }
    if (op == 7u) { return min(a1.a + a2.a, 1.0); }
    if (op == 10u) { return max(a1.a - a2.a, 0.0); }
    return a1.a * a2.a;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let flags = u.stage1_a.z;
    let uv0_eff = select(in.uv0, in.uv1, (flags & 4u) != 0u);
    let uv1_eff = select(in.uv0, in.uv1, (flags & 8u) != 0u);
    let t0_raw = textureSample(tex0, samp0, uv0_eff);
    let t1_raw = textureSample(tex1, samp1, uv1_eff);
    let has_t0 = (u.stage1_a.w & 1u) != 0u;
    let has_t1 = (u.stage1_a.w & 2u) != 0u;
    let t0 = select(vec4<f32>(1.0), t0_raw, has_t0);
    let t1 = select(vec4<f32>(1.0), t1_raw, has_t1);

    var cur = in.diffuse;

    // D3D9 FFP rule: if stage N has SetTexture(N, NULL) and references D3DTA_TEXTURE,
    // stage N (and subsequent stages) are disabled and `cur` (diffuse) passes through intact.
    // This governs RenderRectNoTex (overhead HP bars, chat background) and RenderRectProgress2.
    let s0_c_uses_tex = ((u.stage0.y & 0xFu) == 2u) || ((u.stage0.x != 2u) && ((u.stage0.z & 0xFu) == 2u));
    let s0_active = (u.stage0.x != 1u) && (has_t0 || !s0_c_uses_tex);

    // Stage 0
    if (s0_active) {
        let c1 = select_arg(u.stage0.y, cur, in.diffuse, t0, u.tfactor);
        let c2 = select_arg(u.stage0.z, cur, in.diffuse, t0, u.tfactor);
        let rgb = eval_color_op(u.stage0.x, c1, c2, t0, in.diffuse, cur, u.tfactor);
        var a = cur.a;
        let s0_a_uses_tex = ((u.stage0_a.x & 0xFu) == 2u) || ((u.stage0.w != 2u) && ((u.stage0_a.y & 0xFu) == 2u));
        if (u.stage0.w != 1u && (has_t0 || !s0_a_uses_tex)) {
            let a1 = select_arg(u.stage0_a.x, cur, in.diffuse, t0, u.tfactor);
            let a2 = select_arg(u.stage0_a.y, cur, in.diffuse, t0, u.tfactor);
            a = eval_alpha_op(u.stage0.w, a1, a2);
        }
        cur = vec4<f32>(rgb, a);
    }

    // Stage 1
    let s1_c_uses_tex = ((u.stage1.y & 0xFu) == 2u) || ((u.stage1.x != 2u) && ((u.stage1.z & 0xFu) == 2u));
    if (s0_active && u.stage1.x != 1u && (has_t1 || !s1_c_uses_tex)) {
        let c1 = select_arg(u.stage1.y, cur, in.diffuse, t1, u.tfactor);
        let c2 = select_arg(u.stage1.z, cur, in.diffuse, t1, u.tfactor);
        let rgb = eval_color_op(u.stage1.x, c1, c2, t1, in.diffuse, cur, u.tfactor);
        var a = cur.a;
        let s1_a_uses_tex = ((u.stage1_a.x & 0xFu) == 2u) || ((u.stage1.w != 2u) && ((u.stage1_a.y & 0xFu) == 2u));
        if (u.stage1.w != 1u && (has_t1 || !s1_a_uses_tex)) {
            let a1 = select_arg(u.stage1_a.x, cur, in.diffuse, t1, u.tfactor);
            let a2 = select_arg(u.stage1_a.y, cur, in.diffuse, t1, u.tfactor);
            a = eval_alpha_op(u.stage1.w, a1, a2);
        }
        cur = vec4<f32>(rgb, a);
    }

    // Alpha test
    let afunc = u.stage0_a.z;
    if (afunc != 0u) {
        let a_u8 = cur.a * 255.0;
        let aref = f32(u.stage0_a.w);
        var pass_at = true;
        if (afunc == 1u) { pass_at = false; }               // NEVER
        else if (afunc == 2u) { pass_at = a_u8 < aref; }    // LESS
        else if (afunc == 3u) { pass_at = abs(a_u8 - aref) < 0.5; } // EQUAL
        else if (afunc == 4u) { pass_at = a_u8 <= aref; }   // LESSEQUAL
        else if (afunc == 5u) { pass_at = a_u8 > aref; }    // GREATER
        else if (afunc == 6u) { pass_at = abs(a_u8 - aref) >= 0.5; } // NOTEQUAL
        else if (afunc == 7u) { pass_at = a_u8 >= aref; }   // GREATEREQUAL
        if (!pass_at) {
            discard;
        }
    }

    // Fog
    if (u.fog_color.w > 0.5 && (u.stage1_a.z & 1u) == 0u) {
        cur = vec4<f32>(mix(u.fog_color.rgb, cur.rgb, in.fog_factor), cur.a);
    }

    return cur;
}
)WGSL";

class WgpuDevice;

class WgpuSurfaceObj final : public IDirect3DSurface9
{
public:
	WgpuSurfaceObj(UINT w, UINT h, D3DFORMAT fmt)
	    : desc_{fmt, D3DRTYPE_SURFACE, 0, D3DPOOL_MANAGED, D3DMULTISAMPLE_NONE, 0, w ? w : 1, h ? h : 1},
	      buf_(static_cast<size_t>(desc_.Width) * desc_.Height * tm_tex::format_bpp(fmt), 0),
	      refs_(1)
	{
	}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT GetDesc(D3DSURFACE_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }
	HRESULT LockRect(D3DLOCKED_RECT* lr, const RECT*, DWORD) override
	{
		if (lr)
		{
			lr->Pitch = static_cast<INT>(desc_.Width * tm_tex::format_bpp(desc_.Format));
			lr->pBits = buf_.data();
		}
		return S_OK;
	}
	HRESULT UnlockRect() override { return S_OK; }

private:
	D3DSURFACE_DESC desc_;
	std::vector<uint8_t> buf_;
	std::atomic<ULONG> refs_;
};

class WgpuTexture final : public IDirect3DTexture9
{
public:
	WgpuTexture(WGPUDevice dev, WGPUQueue queue, UINT w, UINT h, D3DFORMAT fmt)
	    : dev_(dev), queue_(queue),
	      desc_{fmt, D3DRTYPE_TEXTURE, 0, D3DPOOL_MANAGED, D3DMULTISAMPLE_NONE, 0, w ? w : 1, h ? h : 1},
	      bpp_(tm_tex::format_bpp(fmt)),
	      cpu_buf_(static_cast<size_t>(desc_.Width) * desc_.Height * bpp_, 0),
	      refs_(1)
	{
		create_gpu_texture();
	}

	~WgpuTexture() override
	{
		if (view_) wgpuTextureViewRelease(view_);
		if (tex_) wgpuTextureRelease(tex_);
	}

	void upload_rgba(const uint8_t* rgba, uint32_t w, uint32_t h)
	{
		if (!tex_ || !queue_ || !rgba || w != desc_.Width || h != desc_.Height)
			return;
		WGPUTexelCopyTextureInfo dst = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
		dst.texture = tex_;
		dst.mipLevel = 0;
		WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
		layout.offset = 0;
		layout.bytesPerRow = w * 4;
		layout.rowsPerImage = h;
		WGPUExtent3D extent{w, h, 1};
		wgpuQueueWriteTexture(queue_, &dst, rgba, static_cast<size_t>(w) * h * 4, &layout, &extent);
		++version_;
	}

	void set_rgba_and_upload(const uint8_t* rgba, uint32_t w, uint32_t h)
	{
		if (!rgba || w != desc_.Width || h != desc_.Height)
			return;
		tm_tex::convert_rgba_to_d3d_surface(rgba, w, h, desc_.Format, cpu_buf_);
		upload_rgba(rgba, w, h);
	}

	WGPUTextureView view() const { return view_; }
	uint64_t id() const { return id_; }
	uint32_t version() const { return version_; }

	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	DWORD GetLevelCount() override { return 1; }
	HRESULT GetLevelDesc(UINT, D3DSURFACE_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }
	HRESULT GetSurfaceLevel(UINT, IDirect3DSurface9** pp) override;
	HRESULT LockRect(UINT, D3DLOCKED_RECT* lr, const RECT*, DWORD flags) override
	{
		locked_readonly_ = (flags & D3DLOCK_READONLY) != 0;
		if (lr)
		{
			lr->Pitch = static_cast<INT>(desc_.Width * bpp_);
			lr->pBits = cpu_buf_.data();
		}
		return S_OK;
	}
	HRESULT UnlockRect(UINT) override
	{
		if (!locked_readonly_)
		{
			std::vector<uint8_t> rgba;
			tm_tex::convert_d3d_surface_to_rgba(cpu_buf_.data(), desc_.Width, desc_.Height, desc_.Width * bpp_, desc_.Format, rgba);
			upload_rgba(rgba.data(), desc_.Width, desc_.Height);
		}
		locked_readonly_ = false;
		return S_OK;
	}

private:
	void create_gpu_texture()
	{
		static std::atomic<uint64_t> s_next_id{1};
		id_ = s_next_id++;
		WGPUTextureDescriptor td = WGPU_TEXTURE_DESCRIPTOR_INIT;
		td.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
		td.dimension = WGPUTextureDimension_2D;
		td.size = {desc_.Width, desc_.Height, 1};
		td.format = WGPUTextureFormat_RGBA8Unorm;
		td.mipLevelCount = 1;
		td.sampleCount = 1;
		tex_ = wgpuDeviceCreateTexture(dev_, &td);
		if (tex_)
			view_ = wgpuTextureCreateView(tex_, nullptr);
	}

	WGPUDevice dev_ = nullptr;
	WGPUQueue queue_ = nullptr;
	WGPUTexture tex_ = nullptr;
	WGPUTextureView view_ = nullptr;
	D3DSURFACE_DESC desc_{};
	uint32_t bpp_ = 4;
	std::vector<uint8_t> cpu_buf_;
	uint64_t id_ = 0;
	uint32_t version_ = 0;
	bool locked_readonly_ = false;
	std::atomic<ULONG> refs_;
};

// Surface view backed directly by a WgpuTexture's level 0 CPU mirror, so LockRect/UnlockRect
// (used e.g. by TextureManager::GenerateTexture to composite the 3x3 minimap tiles) reads real
// source pixels and uploads modified destination pixels back to WebGPU.
class WgpuTextureSurface final : public IDirect3DSurface9
{
public:
	explicit WgpuTextureSurface(WgpuTexture* owner) : owner_(owner), refs_(1)
	{
		if (owner_)
			owner_->AddRef();
	}
	~WgpuTextureSurface() override
	{
		if (owner_)
			owner_->Release();
	}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT GetDesc(D3DSURFACE_DESC* pDesc) override
	{
		return owner_ ? owner_->GetLevelDesc(0, pDesc) : E_FAIL;
	}
	HRESULT LockRect(D3DLOCKED_RECT* lr, const RECT* rect, DWORD flags) override
	{
		return owner_ ? owner_->LockRect(0, lr, rect, flags) : E_FAIL;
	}
	HRESULT UnlockRect() override
	{
		return owner_ ? owner_->UnlockRect(0) : E_FAIL;
	}

private:
	WgpuTexture* owner_;
	std::atomic<ULONG> refs_;
};

inline HRESULT WgpuTexture::GetSurfaceLevel(UINT, IDirect3DSurface9** pp)
{
	if (!pp)
		return E_INVALIDARG;
	*pp = new WgpuTextureSurface(this);
	return S_OK;
}

class WgpuVertexBuffer final : public IDirect3DVertexBuffer9
{
public:
	WgpuVertexBuffer(UINT len, DWORD fvf)
	    : desc_{D3DFMT_UNKNOWN, D3DRTYPE_VERTEXBUFFER, 0, D3DPOOL_MANAGED, len, fvf},
	      data_(len ? len : 64, 0),
	      refs_(1)
	{
	}
	const uint8_t* bytes() const { return data_.data(); }
	size_t byte_size() const { return data_.size(); }
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT Lock(UINT off, UINT, void** pp, DWORD) override
	{
		if (pp) *pp = data_.data() + (off < data_.size() ? off : 0);
		return S_OK;
	}
	HRESULT Unlock() override { return S_OK; }
	HRESULT GetDesc(D3DVERTEXBUFFER_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }

private:
	D3DVERTEXBUFFER_DESC desc_;
	std::vector<uint8_t> data_;
	std::atomic<ULONG> refs_;
};

class WgpuIndexBuffer final : public IDirect3DIndexBuffer9
{
public:
	WgpuIndexBuffer(UINT len, D3DFORMAT fmt)
	    : desc_{fmt, D3DRTYPE_INDEXBUFFER, 0, D3DPOOL_MANAGED, len},
	      data_(len ? len : 64, 0),
	      refs_(1)
	{
	}
	const uint8_t* bytes() const { return data_.data(); }
	size_t byte_size() const { return data_.size(); }
	D3DFORMAT format() const { return desc_.Format; }
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT Lock(UINT off, UINT, void** pp, DWORD) override
	{
		if (pp) *pp = data_.data() + (off < data_.size() ? off : 0);
		return S_OK;
	}
	HRESULT Unlock() override { return S_OK; }
	HRESULT GetDesc(D3DINDEXBUFFER_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }

private:
	D3DINDEXBUFFER_DESC desc_;
	std::vector<uint8_t> data_;
	std::atomic<ULONG> refs_;
};

class WgpuVertexDecl final : public IDirect3DVertexDeclaration9
{
public:
	explicit WgpuVertexDecl(const D3DVERTEXELEMENT9* elems) : refs_(1)
	{
		if (elems)
		{
			for (int i = 0; i < 32 && elems[i].Stream != 0xFF; ++i)
				elements_.push_back(elems[i]);
		}
	}
	const std::vector<D3DVERTEXELEMENT9>& elements() const { return elements_; }
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }

private:
	std::vector<D3DVERTEXELEMENT9> elements_;
	std::atomic<ULONG> refs_;
};

class WgpuVertexShader final : public IDirect3DVertexShader9
{
public:
	explicit WgpuVertexShader(int id) : id_(id), refs_(1) {}
	int id() const { return id_; }
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }

private:
	int id_;
	std::atomic<ULONG> refs_;
};

class WgpuPixelShader final : public IDirect3DPixelShader9
{
public:
	explicit WgpuPixelShader(int id) : id_(id), refs_(1) {}
	int id() const { return id_; }
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }

private:
	int id_;
	std::atomic<ULONG> refs_;
};

WGPUBlendFactor map_blend_factor(DWORD d3d)
{
	switch (d3d)
	{
	case D3DBLEND_ZERO: return WGPUBlendFactor_Zero;
	case D3DBLEND_ONE: return WGPUBlendFactor_One;
	case D3DBLEND_SRCCOLOR: return WGPUBlendFactor_Src;
	case D3DBLEND_INVSRCCOLOR: return WGPUBlendFactor_OneMinusSrc;
	case D3DBLEND_SRCALPHA: return WGPUBlendFactor_SrcAlpha;
	case D3DBLEND_INVSRCALPHA: return WGPUBlendFactor_OneMinusSrcAlpha;
	case D3DBLEND_DESTALPHA: return WGPUBlendFactor_DstAlpha;
	case D3DBLEND_INVDESTALPHA: return WGPUBlendFactor_OneMinusDstAlpha;
	case D3DBLEND_DESTCOLOR: return WGPUBlendFactor_Dst;
	case D3DBLEND_INVDESTCOLOR: return WGPUBlendFactor_OneMinusDst;
	case D3DBLEND_SRCALPHASAT: return WGPUBlendFactor_SrcAlphaSaturated;
	default: return WGPUBlendFactor_One;
	}
}

WGPUBlendOperation map_blend_op(DWORD d3d)
{
	switch (d3d)
	{
	case D3DBLENDOP_SUBTRACT: return WGPUBlendOperation_Subtract;
	case D3DBLENDOP_REVSUBTRACT: return WGPUBlendOperation_ReverseSubtract;
	case D3DBLENDOP_MIN: return WGPUBlendOperation_Min;
	case D3DBLENDOP_MAX: return WGPUBlendOperation_Max;
	default: return WGPUBlendOperation_Add;
	}
}

WGPUCompareFunction map_compare(DWORD d3d)
{
	switch (d3d)
	{
	case D3DCMP_NEVER: return WGPUCompareFunction_Never;
	case D3DCMP_LESS: return WGPUCompareFunction_Less;
	case D3DCMP_EQUAL: return WGPUCompareFunction_Equal;
	case D3DCMP_LESSEQUAL: return WGPUCompareFunction_LessEqual;
	case D3DCMP_GREATER: return WGPUCompareFunction_Greater;
	case D3DCMP_NOTEQUAL: return WGPUCompareFunction_NotEqual;
	case D3DCMP_GREATEREQUAL: return WGPUCompareFunction_GreaterEqual;
	case D3DCMP_ALWAYS: return WGPUCompareFunction_Always;
	default: return WGPUCompareFunction_LessEqual;
	}
}

WGPUAddressMode map_address(DWORD d3d)
{
	switch (d3d)
	{
	case D3DTADDRESS_MIRROR: return WGPUAddressMode_MirrorRepeat;
	case D3DTADDRESS_CLAMP:
	case D3DTADDRESS_BORDER: return WGPUAddressMode_ClampToEdge;
	default: return WGPUAddressMode_Repeat;
	}
}

struct PipelineKey
{
	uint64_t bits = 0;
	bool operator==(const PipelineKey& o) const { return bits == o.bits; }
};
struct PipelineKeyHash
{
	size_t operator()(const PipelineKey& k) const { return std::hash<uint64_t>{}(k.bits); }
};

struct DrawCmd
{
	PipelineKey pipe_key;
	uint32_t first_vertex;
	uint32_t vertex_count;
	uint32_t ubo_offset;
	WgpuTexture* tex0;
	WgpuTexture* tex1;
	uint8_t samp0_key;
	uint8_t samp1_key;
	D3DVIEWPORT9 viewport;
	bool scissor_enable;
	RECT scissor;
};

class WgpuDevice final : public IDirect3DDevice9
{
public:
	WgpuDevice(UINT w, UINT h, HWND hwnd) : w_(w ? w : 800), h_(h ? h : 600), hwnd_(hwnd), refs_(1)
	{
		init_default_state();
		init_webgpu();
	}

	~WgpuDevice() override
	{
		cleanup_webgpu();
	}

	WGPUDevice wgpu_device() const { return device_; }
	WGPUQueue wgpu_queue() const { return queue_; }

	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT TestCooperativeLevel() override { return D3D_OK; }
	UINT GetAvailableTextureMem() override { return 512u * 1024u * 1024u; }

	HRESULT GetDeviceCaps(D3DCAPS9* pCaps) override
	{
		if (!pCaps) return E_INVALIDARG;
		std::memset(pCaps, 0, sizeof(D3DCAPS9));
		pCaps->DeviceType = D3DDEVTYPE_HAL;
		pCaps->DevCaps = D3DDEVCAPS_HWTRANSFORMANDLIGHT;
		pCaps->MaxTextureWidth = 4096;
		pCaps->MaxTextureHeight = 4096;
		pCaps->MaxSimultaneousTextures = 8;
		pCaps->MaxTextureBlendStages = 8;
		pCaps->MaxActiveLights = 8;
		pCaps->VertexShaderVersion = D3DVS_VERSION(2, 0);
		pCaps->PixelShaderVersion = D3DPS_VERSION(2, 0);
		return S_OK;
	}

	HRESULT Reset(D3DPRESENT_PARAMETERS* pp) override
	{
		if (pp && pp->BackBufferWidth && pp->BackBufferHeight)
		{
			w_ = pp->BackBufferWidth;
			h_ = pp->BackBufferHeight;
			configure_surface();
			recreate_depth_and_offscreen();
		}
		return S_OK;
	}

	HRESULT BeginScene() override
	{
		in_scene_ = true;
		return S_OK;
	}

	HRESULT EndScene() override
	{
		in_scene_ = false;
		return S_OK;
	}

	HRESULT Clear(DWORD, const void*, DWORD Flags, D3DCOLOR Color, float Z, DWORD) override
	{
		if (Flags & D3DCLEAR_TARGET)
		{
			has_clear_color_ = true;
			clear_color_ = Color;
		}
		if (Flags & D3DCLEAR_ZBUFFER)
		{
			has_clear_depth_ = true;
			clear_depth_ = Z;
		}
		return S_OK;
	}

	HRESULT Present(const RECT*, const RECT*, HWND, const void*) override
	{
		if (!device_ || !queue_)
		{
			reset_frame_queues();
			return S_OK;
		}

		// Sync SDL window size if resized
		int cur_w = tm_host::window_width();
		int cur_h = tm_host::window_height();
		if (cur_w > 0 && cur_h > 0 && (static_cast<UINT>(cur_w) != w_ || static_cast<UINT>(cur_h) != h_))
		{
			w_ = static_cast<UINT>(cur_w);
			h_ = static_cast<UINT>(cur_h);
			configure_surface();
			recreate_depth_and_offscreen();
		}

		WGPUTextureView target_view = nullptr;
		WGPUSurfaceTexture surf_tex = WGPU_SURFACE_TEXTURE_INIT;
		bool using_surface = false;

		if (surface_)
		{
			wgpuSurfaceGetCurrentTexture(surface_, &surf_tex);
			if (surf_tex.status == WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal ||
			    surf_tex.status == WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal)
			{
				target_view = wgpuTextureCreateView(surf_tex.texture, nullptr);
				using_surface = true;
			}
			else if (surf_tex.status == WGPUSurfaceGetCurrentTextureStatus_Outdated ||
			         surf_tex.status == WGPUSurfaceGetCurrentTextureStatus_Lost)
			{
				configure_surface();
				reset_frame_queues();
				return S_OK;
			}
		}
		else if (offscreen_view_)
		{
			target_view = offscreen_view_;
		}

		if (!target_view)
		{
			reset_frame_queues();
			return S_OK;
		}

		// Upload per-frame VBO + UBO once before the render pass
		if (!frame_verts_.empty())
		{
			size_t vb_bytes = frame_verts_.size() * sizeof(WgpuVert);
			ensure_buffer(frame_vbo_, frame_vbo_cap_, vb_bytes, WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst);
			wgpuQueueWriteBuffer(queue_, frame_vbo_, 0, frame_verts_.data(), vb_bytes);
		}
		if (!frame_ubos_.empty())
		{
			size_t ub_bytes = frame_ubos_.size() * sizeof(DrawUniforms);
			ensure_buffer(frame_ubo_, frame_ubo_cap_, ub_bytes, WGPUBufferUsage_Uniform | WGPUBufferUsage_CopyDst);
			wgpuQueueWriteBuffer(queue_, frame_ubo_, 0, frame_ubos_.data(), ub_bytes);
			recreate_ubo_bind_group_if_needed();
		}

		WGPUCommandEncoder enc = wgpuDeviceCreateCommandEncoder(device_, nullptr);

		WGPURenderPassColorAttachment color_att = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
		color_att.view = target_view;
		color_att.loadOp = has_clear_color_ ? WGPULoadOp_Clear : WGPULoadOp_Load;
		color_att.storeOp = WGPUStoreOp_Store;
		color_att.clearValue = {
		    static_cast<double>((clear_color_ >> 16) & 0xFFu) / 255.0,
		    static_cast<double>((clear_color_ >> 8) & 0xFFu) / 255.0,
		    static_cast<double>(clear_color_ & 0xFFu) / 255.0,
		    1.0};

		WGPURenderPassDepthStencilAttachment depth_att = WGPU_RENDER_PASS_DEPTH_STENCIL_ATTACHMENT_INIT;
		depth_att.view = depth_view_;
		depth_att.depthLoadOp = has_clear_depth_ ? WGPULoadOp_Clear : WGPULoadOp_Load;
		depth_att.depthStoreOp = WGPUStoreOp_Store;
		depth_att.depthClearValue = clear_depth_;

		WGPURenderPassDescriptor rp_desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
		rp_desc.colorAttachmentCount = 1;
		rp_desc.colorAttachments = &color_att;
		rp_desc.depthStencilAttachment = depth_view_ ? &depth_att : nullptr;

		WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(enc, &rp_desc);
		if (frame_vbo_ && ubo_bind_group_ && !frame_cmds_.empty())
		{
			wgpuRenderPassEncoderSetVertexBuffer(pass, 0, frame_vbo_, 0, frame_verts_.size() * sizeof(WgpuVert));
			WGPURenderPipeline last_pipe = nullptr;

			for (const DrawCmd& cmd : frame_cmds_)
			{
				WGPURenderPipeline pipe = get_or_create_pipeline(cmd.pipe_key);
				if (!pipe)
					continue;
				if (pipe != last_pipe)
				{
					wgpuRenderPassEncoderSetPipeline(pass, pipe);
					last_pipe = pipe;
				}
				float vx = std::min<float>(static_cast<float>(cmd.viewport.X), static_cast<float>(w_));
				float vy = std::min<float>(static_cast<float>(cmd.viewport.Y), static_cast<float>(h_));
				float vw = std::max<float>(1.0f, std::min<float>(static_cast<float>(cmd.viewport.Width), static_cast<float>(w_) - vx));
				float vh = std::max<float>(1.0f, std::min<float>(static_cast<float>(cmd.viewport.Height), static_cast<float>(h_) - vy));
				wgpuRenderPassEncoderSetViewport(pass, vx, vy, vw, vh,
				                                 std::clamp(cmd.viewport.MinZ, 0.0f, 1.0f),
				                                 std::clamp(cmd.viewport.MaxZ, 0.0f, 1.0f));

				uint32_t sx = 0, sy = 0, sw = w_, sh = h_;
				if (cmd.scissor_enable)
				{
					int l = std::clamp<int>(cmd.scissor.left, 0, static_cast<int>(w_));
					int t = std::clamp<int>(cmd.scissor.top, 0, static_cast<int>(h_));
					int r = std::clamp<int>(cmd.scissor.right, l, static_cast<int>(w_));
					int b = std::clamp<int>(cmd.scissor.bottom, t, static_cast<int>(h_));
					sx = static_cast<uint32_t>(l);
					sy = static_cast<uint32_t>(t);
					sw = static_cast<uint32_t>(r - l);
					sh = static_cast<uint32_t>(b - t);
					if (sw == 0 || sh == 0)
						continue;
				}
				wgpuRenderPassEncoderSetScissorRect(pass, sx, sy, sw, sh);

				uint32_t dyn_off = cmd.ubo_offset;
				wgpuRenderPassEncoderSetBindGroup(pass, 0, ubo_bind_group_, 1, &dyn_off);

				WGPUBindGroup tex_bg = create_tex_bind_group(cmd.tex0, cmd.tex1, cmd.samp0_key, cmd.samp1_key);
				if (tex_bg)
				{
					wgpuRenderPassEncoderSetBindGroup(pass, 1, tex_bg, 0, nullptr);
					wgpuRenderPassEncoderDraw(pass, cmd.vertex_count, 1, cmd.first_vertex, 0);
					transient_bgs_.push_back(tex_bg);
				}
			}
		}
		wgpuRenderPassEncoderEnd(pass);
		wgpuRenderPassEncoderRelease(pass);

		// Optional PNG screenshot readback
		bool do_shot = (!g_screenshot_path.empty() && g_presented_frames == g_screenshot_frame);
		WGPUTexture shot_src = using_surface ? surf_tex.texture : offscreen_tex_;
		WGPUBuffer readback_buf = nullptr;
		uint32_t aligned_bpr = ((w_ * 4 + 255) / 256) * 256;
		if (do_shot && shot_src && !using_surface)
		{
			WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
			bd.size = static_cast<uint64_t>(aligned_bpr) * h_;
			bd.usage = WGPUBufferUsage_CopyDst | WGPUBufferUsage_MapRead;
			readback_buf = wgpuDeviceCreateBuffer(device_, &bd);
			WGPUTexelCopyTextureInfo src_t = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
			src_t.texture = shot_src;
			WGPUTexelCopyBufferInfo dst_b = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
			dst_b.buffer = readback_buf;
			dst_b.layout.bytesPerRow = aligned_bpr;
			dst_b.layout.rowsPerImage = h_;
			WGPUExtent3D ext{w_, h_, 1};
			wgpuCommandEncoderCopyTextureToBuffer(enc, &src_t, &dst_b, &ext);
		}

		WGPUCommandBuffer cb = wgpuCommandEncoderFinish(enc, nullptr);
		wgpuCommandEncoderRelease(enc);
		wgpuQueueSubmit(queue_, 1, &cb);
		wgpuCommandBufferRelease(cb);

		if (using_surface)
		{
#if !defined(__EMSCRIPTEN__)
			wgpuSurfacePresent(surface_);
#endif
			wgpuTextureViewRelease(target_view);
			wgpuTextureRelease(surf_tex.texture);
		}

#if !defined(__EMSCRIPTEN__)
		if (readback_buf)
		{
			struct MapState { bool done = false; WGPUMapAsyncStatus status = WGPUMapAsyncStatus_Error; } ms;
			WGPUBufferMapCallbackInfo cb_info = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
			cb_info.mode = WGPUCallbackMode_AllowProcessEvents;
			cb_info.userdata1 = &ms;
			cb_info.callback = [](WGPUMapAsyncStatus status, WGPUStringView, void* u1, void*) {
				auto* st = static_cast<MapState*>(u1);
				st->status = status;
				st->done = true;
			};
			wgpuBufferMapAsync(readback_buf, WGPUMapMode_Read, 0, static_cast<size_t>(aligned_bpr) * h_, cb_info);
			while (!ms.done)
				wgpuDevicePoll(device_, 1, nullptr);
			if (ms.status == WGPUMapAsyncStatus_Success)
			{
				const auto* mapped = static_cast<const uint8_t*>(
				    wgpuBufferGetConstMappedRange(readback_buf, 0, static_cast<size_t>(aligned_bpr) * h_));
				if (mapped)
				{
					std::vector<uint8_t> tight(static_cast<size_t>(w_) * h_ * 4);
					for (uint32_t y = 0; y < h_; ++y)
						std::memcpy(tight.data() + static_cast<size_t>(y) * w_ * 4,
						            mapped + static_cast<size_t>(y) * aligned_bpr, w_ * 4);
					if (tm_tex::write_png_rgba(g_screenshot_path.c_str(), w_, h_, tight.data()))
						std::fprintf(stderr, "[tm_wgpu] saved screenshot %s (%ux%u, %zu cmds, %zu verts)\n",
						             g_screenshot_path.c_str(), w_, h_, frame_cmds_.size(), frame_verts_.size());
				}
				wgpuBufferUnmap(readback_buf);
			}
			wgpuBufferRelease(readback_buf);
		}
#endif

		for (WGPUBindGroup bg : transient_bgs_)
			wgpuBindGroupRelease(bg);
		transient_bgs_.clear();

		++g_presented_frames;
		reset_frame_queues();
		return S_OK;
	}

	HRESULT GetBackBuffer(UINT, UINT, D3DBACKBUFFER_TYPE, IDirect3DSurface9** pp) override
	{
		if (pp) *pp = new WgpuSurfaceObj(w_, h_, D3DFMT_A8R8G8B8);
		return S_OK;
	}
	void SetGammaRamp(UINT, DWORD, const D3DGAMMARAMP*) override {}
	void GetGammaRamp(UINT, D3DGAMMARAMP* pRamp) override { if (pRamp) std::memset(pRamp, 0, sizeof(*pRamp)); }

	HRESULT CreateTexture(UINT w, UINT h, UINT, DWORD, D3DFORMAT fmt, D3DPOOL, IDirect3DTexture9** pp, HANDLE*) override
	{
		if (!pp || !device_) return E_INVALIDARG;
		*pp = new WgpuTexture(device_, queue_, w, h, fmt);
		return S_OK;
	}
	HRESULT CreateVertexBuffer(UINT len, DWORD, DWORD fvf, D3DPOOL, IDirect3DVertexBuffer9** pp, HANDLE*) override
	{
		if (!pp) return E_INVALIDARG;
		*pp = new WgpuVertexBuffer(len, fvf);
		return S_OK;
	}
	HRESULT CreateIndexBuffer(UINT len, DWORD, D3DFORMAT fmt, D3DPOOL, IDirect3DIndexBuffer9** pp, HANDLE*) override
	{
		if (!pp) return E_INVALIDARG;
		*pp = new WgpuIndexBuffer(len, fmt);
		return S_OK;
	}
	HRESULT CreateDepthStencilSurface(UINT w, UINT h, D3DFORMAT fmt, D3DMULTISAMPLE_TYPE, DWORD, BOOL, IDirect3DSurface9** pp, HANDLE*) override
	{
		if (pp) *pp = new WgpuSurfaceObj(w, h, fmt);
		return S_OK;
	}
	HRESULT CreateRenderTarget(UINT w, UINT h, D3DFORMAT fmt, D3DMULTISAMPLE_TYPE, DWORD, BOOL, IDirect3DSurface9** pp, HANDLE*) override
	{
		if (pp) *pp = new WgpuSurfaceObj(w, h, fmt);
		return S_OK;
	}
	HRESULT ColorFill(IDirect3DSurface9*, const RECT*, D3DCOLOR) override { return S_OK; }
	HRESULT SetRenderTarget(DWORD, IDirect3DSurface9* rt) override
	{
		// Skip offscreen shadow/blur sub-RT draws in Marco 2 so they don't overwrite the main backbuffer
		offscreen_rt_active_ = (rt != nullptr && rt != main_rt_marker_);
		return S_OK;
	}
	HRESULT GetRenderTarget(DWORD, IDirect3DSurface9** pp) override
	{
		if (pp)
		{
			if (!main_rt_marker_)
				main_rt_marker_ = new WgpuSurfaceObj(w_, h_, D3DFMT_A8R8G8B8);
			main_rt_marker_->AddRef();
			*pp = main_rt_marker_;
		}
		return S_OK;
	}
	HRESULT SetDepthStencilSurface(IDirect3DSurface9*) override { return S_OK; }
	HRESULT GetDepthStencilSurface(IDirect3DSurface9** pp) override { if (pp) *pp = new WgpuSurfaceObj(w_, h_, D3DFMT_D24S8); return S_OK; }

	HRESULT SetTransform(D3DTRANSFORMSTATETYPE st, const D3DMATRIX* m) override
	{
		if (!m) return S_OK;
		if (st == D3DTS_WORLD) world_ = *m;
		else if (st == D3DTS_VIEW) view_ = *m;
		else if (st == D3DTS_PROJECTION) proj_ = *m;
		return S_OK;
	}
	HRESULT GetTransform(D3DTRANSFORMSTATETYPE st, D3DMATRIX* m) override
	{
		if (!m) return S_OK;
		if (st == D3DTS_WORLD) *m = world_;
		else if (st == D3DTS_VIEW) *m = view_;
		else if (st == D3DTS_PROJECTION) *m = proj_;
		else D3DXMatrixIdentity(static_cast<D3DXMATRIX*>(m));
		return S_OK;
	}
	HRESULT SetViewport(const D3DVIEWPORT9* vp) override { if (vp) viewport_ = *vp; return S_OK; }
	HRESULT GetViewport(D3DVIEWPORT9* vp) override { if (vp) *vp = viewport_; return S_OK; }
	HRESULT SetMaterial(const D3DMATERIAL9* m) override { if (m) material_ = *m; return S_OK; }
	HRESULT GetMaterial(D3DMATERIAL9* m) override { if (m) *m = material_; return S_OK; }
	HRESULT SetLight(DWORD i, const D3DLIGHT9* l) override { if (i < 8 && l) lights_[i] = *l; return S_OK; }
	HRESULT GetLight(DWORD i, D3DLIGHT9* l) override { if (i < 8 && l) *l = lights_[i]; return S_OK; }
	HRESULT LightEnable(DWORD i, BOOL en) override { if (i < 8) light_enabled_[i] = (en != 0); return S_OK; }
	HRESULT SetRenderState(D3DRENDERSTATETYPE s, DWORD v) override
	{
		if (static_cast<uint32_t>(s) < 256) rs_[static_cast<uint32_t>(s)] = v;
		return S_OK;
	}
	HRESULT GetRenderState(D3DRENDERSTATETYPE s, DWORD* v) override
	{
		if (v) *v = (static_cast<uint32_t>(s) < 256) ? rs_[static_cast<uint32_t>(s)] : 0;
		return S_OK;
	}
	HRESULT SetTexture(DWORD Stage, IDirect3DBaseTexture9* pTex) override
	{
		if (Stage < 8)
			bound_tex_[Stage] = static_cast<WgpuTexture*>(pTex);
		return S_OK;
	}
	HRESULT GetTexture(DWORD Stage, IDirect3DBaseTexture9** ppTex) override
	{
		if (!ppTex) return E_INVALIDARG;
		WgpuTexture* t = (Stage < 8) ? bound_tex_[Stage] : nullptr;
		if (t) t->AddRef();
		*ppTex = t;
		return S_OK;
	}
	HRESULT SetTextureStageState(DWORD Stage, D3DTEXTURESTAGESTATETYPE Type, DWORD Value) override
	{
		if (Stage < 8 && static_cast<uint32_t>(Type) < 36)
			tss_[Stage][static_cast<uint32_t>(Type)] = Value;
		return S_OK;
	}
	HRESULT GetTextureStageState(DWORD Stage, D3DTEXTURESTAGESTATETYPE Type, DWORD* v) override
	{
		if (v) *v = (Stage < 8 && static_cast<uint32_t>(Type) < 36) ? tss_[Stage][static_cast<uint32_t>(Type)] : 0;
		return S_OK;
	}
	HRESULT SetSamplerState(DWORD Sampler, D3DSAMPLERSTATETYPE Type, DWORD Value) override
	{
		if (Sampler < 8 && static_cast<uint32_t>(Type) < 16)
			samp_[Sampler][static_cast<uint32_t>(Type)] = Value;
		return S_OK;
	}
	HRESULT GetSamplerState(DWORD Sampler, D3DSAMPLERSTATETYPE Type, DWORD* v) override
	{
		if (v) *v = (Sampler < 8 && static_cast<uint32_t>(Type) < 16) ? samp_[Sampler][static_cast<uint32_t>(Type)] : 0;
		return S_OK;
	}
	HRESULT SetScissorRect(const RECT* pRect) override
	{
		if (pRect) scissor_rect_ = *pRect;
		return S_OK;
	}

	HRESULT CreateVertexDeclaration(const D3DVERTEXELEMENT9* elems, IDirect3DVertexDeclaration9** pp) override
	{
		if (pp) *pp = new WgpuVertexDecl(elems);
		return S_OK;
	}
	HRESULT SetVertexDeclaration(IDirect3DVertexDeclaration9* decl) override
	{
		bound_decl_ = static_cast<WgpuVertexDecl*>(decl);
		if (decl) bound_fvf_ = 0;
		return S_OK;
	}
	HRESULT GetVertexDeclaration(IDirect3DVertexDeclaration9** ppDecl) override
	{
		if (!ppDecl) return E_INVALIDARG;
		if (bound_decl_) bound_decl_->AddRef();
		*ppDecl = bound_decl_;
		return S_OK;
	}
	HRESULT SetFVF(DWORD fvf) override
	{
		bound_fvf_ = fvf;
		bound_decl_ = nullptr;
		return S_OK;
	}
	HRESULT GetFVF(DWORD* pFVF) override
	{
		if (!pFVF) return E_INVALIDARG;
		*pFVF = bound_fvf_;
		return S_OK;
	}
	HRESULT CreateVertexShader(const DWORD*, IDirect3DVertexShader9** pp) override
	{
		if (pp) *pp = new WgpuVertexShader(++next_vs_id_);
		return S_OK;
	}
	HRESULT SetVertexShader(IDirect3DVertexShader9* vs) override
	{
		bound_vs_ = static_cast<WgpuVertexShader*>(vs);
		return S_OK;
	}
	HRESULT GetVertexShader(IDirect3DVertexShader9** ppVs) override
	{
		if (!ppVs) return E_INVALIDARG;
		if (bound_vs_) bound_vs_->AddRef();
		*ppVs = bound_vs_;
		return S_OK;
	}
	HRESULT SetVertexShaderConstantF(UINT StartRegister, const float* pData, UINT Vector4fCount) override
	{
		if (!pData) return S_OK;
		for (UINT i = 0; i < Vector4fCount && (StartRegister + i) < 256; ++i)
			std::memcpy(vs_consts_[StartRegister + i], pData + i * 4, 16);
		return S_OK;
	}
	HRESULT SetStreamSource(UINT Stream, IDirect3DVertexBuffer9* vb, UINT Offset, UINT Stride) override
	{
		if (Stream == 0)
		{
			bound_vb_ = static_cast<WgpuVertexBuffer*>(vb);
			bound_vb_offset_ = Offset;
			bound_vb_stride_ = Stride;
		}
		return S_OK;
	}
	HRESULT SetIndices(IDirect3DIndexBuffer9* ib) override
	{
		bound_ib_ = static_cast<WgpuIndexBuffer*>(ib);
		return S_OK;
	}
	HRESULT CreatePixelShader(const DWORD*, IDirect3DPixelShader9** pp) override
	{
		if (pp) *pp = new WgpuPixelShader(++next_ps_id_);
		return S_OK;
	}
	HRESULT SetPixelShader(IDirect3DPixelShader9* ps) override
	{
		bound_ps_ = static_cast<WgpuPixelShader*>(ps);
		return S_OK;
	}
	HRESULT SetPixelShaderConstantF(UINT StartRegister, const float* pData, UINT Vector4fCount) override
	{
		if (!pData) return S_OK;
		for (UINT i = 0; i < Vector4fCount && (StartRegister + i) < 64; ++i)
			std::memcpy(ps_consts_[StartRegister + i], pData + i * 4, 16);
		return S_OK;
	}
	HRESULT SetSoftwareVertexProcessing(BOOL) override { return S_OK; }
	HRESULT GetRenderTargetData(IDirect3DSurface9*, IDirect3DSurface9*) override { return S_OK; }
	HRESULT CreateOffscreenPlainSurface(UINT w, UINT h, D3DFORMAT fmt, D3DPOOL, IDirect3DSurface9** pp, HANDLE*) override
	{
		if (pp) *pp = new WgpuSurfaceObj(w, h, fmt);
		return S_OK;
	}
	HRESULT StretchRect(IDirect3DSurface9*, const RECT*, IDirect3DSurface9*, const RECT*, D3DTEXTUREFILTERTYPE) override { return S_OK; }

	HRESULT DrawPrimitiveUP(D3DPRIMITIVETYPE pt, UINT primCount, const void* data, UINT stride) override
	{
		if (!data || primCount == 0 || stride == 0 || offscreen_rt_active_)
			return S_OK;
		submit_vertices(pt, primCount, static_cast<const uint8_t*>(data), stride, nullptr, false, 0);
		return S_OK;
	}

	HRESULT DrawIndexedPrimitiveUP(D3DPRIMITIVETYPE pt, UINT, UINT, UINT primCount, const void* idxData,
	                               D3DFORMAT idxFmt, const void* vData, UINT stride) override
	{
		if (!vData || !idxData || primCount == 0 || stride == 0 || offscreen_rt_active_)
			return S_OK;
		submit_vertices(pt, primCount, static_cast<const uint8_t*>(vData), stride, idxData,
		                idxFmt == D3DFMT_INDEX32, 0);
		return S_OK;
	}

	HRESULT DrawPrimitive(D3DPRIMITIVETYPE pt, UINT StartVertex, UINT primCount) override
	{
		if (!bound_vb_ || primCount == 0 || bound_vb_stride_ == 0 || offscreen_rt_active_)
			return S_OK;
		size_t off = static_cast<size_t>(bound_vb_offset_) + static_cast<size_t>(StartVertex) * bound_vb_stride_;
		if (off >= bound_vb_->byte_size())
			return S_OK;
		submit_vertices(pt, primCount, bound_vb_->bytes() + off, bound_vb_stride_, nullptr, false, 0);
		return S_OK;
	}

	HRESULT DrawIndexedPrimitive(D3DPRIMITIVETYPE pt, INT BaseVertexIndex, UINT, UINT, UINT startIndex, UINT primCount) override
	{
		if (!bound_vb_ || !bound_ib_ || primCount == 0 || bound_vb_stride_ == 0 || offscreen_rt_active_)
			return S_OK;
		const bool is32 = (bound_ib_->format() == D3DFMT_INDEX32);
		const size_t idx_elem = is32 ? 4 : 2;
		const size_t idx_off = static_cast<size_t>(startIndex) * idx_elem;
		if (idx_off >= bound_ib_->byte_size() || bound_vb_offset_ >= bound_vb_->byte_size())
			return S_OK;
		if (bound_vs_ != nullptr)
		{
			submit_skinned_indexed(pt, primCount, bound_vb_->bytes() + bound_vb_offset_, bound_vb_stride_,
			                       bound_ib_->bytes() + idx_off, is32, BaseVertexIndex);
			return S_OK;
		}
		submit_vertices(pt, primCount, bound_vb_->bytes() + bound_vb_offset_, bound_vb_stride_,
		                bound_ib_->bytes() + idx_off, is32, BaseVertexIndex);
		return S_OK;
	}

private:
	void init_default_state()
	{
		D3DXMatrixIdentity(&world_);
		D3DXMatrixIdentity(&view_);
		D3DXMatrixIdentity(&proj_);
		viewport_ = {0, 0, w_, h_, 0.0f, 1.0f};
		scissor_rect_ = {0, 0, static_cast<LONG>(w_), static_cast<LONG>(h_)};
		std::memset(rs_, 0, sizeof(rs_));
		rs_[D3DRS_ZENABLE] = D3DZB_TRUE;
		rs_[D3DRS_ZWRITEENABLE] = TRUE;
		rs_[D3DRS_ZFUNC] = D3DCMP_LESSEQUAL;
		rs_[D3DRS_CULLMODE] = D3DCULL_CCW;
		rs_[D3DRS_SRCBLEND] = D3DBLEND_ONE;
		rs_[D3DRS_DESTBLEND] = D3DBLEND_ZERO;
		rs_[D3DRS_BLENDOP] = D3DBLENDOP_ADD;
		rs_[D3DRS_ALPHAFUNC] = D3DCMP_ALWAYS;
		rs_[D3DRS_LIGHTING] = TRUE;
		rs_[D3DRS_TEXTUREFACTOR] = 0xFFFFFFFFu;
		rs_[D3DRS_FOGSTART] = 0;
		rs_[D3DRS_FOGEND] = 0x3F800000u; // 1.0f

		for (int s = 0; s < 8; ++s)
		{
			tss_[s][D3DTSS_COLOROP] = (s == 0) ? D3DTOP_MODULATE : D3DTOP_DISABLE;
			tss_[s][D3DTSS_COLORARG1] = D3DTA_TEXTURE;
			tss_[s][D3DTSS_COLORARG2] = D3DTA_CURRENT;
			tss_[s][D3DTSS_ALPHAOP] = (s == 0) ? D3DTOP_SELECTARG1 : D3DTOP_DISABLE;
			tss_[s][D3DTSS_ALPHAARG1] = D3DTA_TEXTURE;
			tss_[s][D3DTSS_ALPHAARG2] = D3DTA_CURRENT;
			samp_[s][D3DSAMP_ADDRESSU] = D3DTADDRESS_WRAP;
			samp_[s][D3DSAMP_ADDRESSV] = D3DTADDRESS_WRAP;
			samp_[s][D3DSAMP_MAGFILTER] = D3DTEXF_LINEAR;
			samp_[s][D3DSAMP_MINFILTER] = D3DTEXF_LINEAR;
		}
		material_.Diffuse = {1, 1, 1, 1};
		material_.Ambient = {1, 1, 1, 1};
	}

	void init_webgpu()
	{
#if defined(__EMSCRIPTEN__)
		instance_ = g_em_instance;
		surface_ = g_em_surface;
		adapter_ = g_em_adapter;
		device_ = g_em_device;
		if (!device_ || !surface_)
		{
			std::fprintf(stderr, "[tm_wgpu] browser WebGPU not pre-initialized\n");
			return;
		}
		queue_ = wgpuDeviceGetQueue(device_);
#else
		WGPUInstanceDescriptor inst_desc = WGPU_INSTANCE_DESCRIPTOR_INIT;
		instance_ = wgpuCreateInstance(&inst_desc);
		if (!instance_)
		{
			std::fprintf(stderr, "[tm_wgpu] wgpuCreateInstance failed\n");
			return;
		}

		// Create surface from SDL2 window unless headless
		if (!tm_host::is_headless_smoke() && tm_host::sdl_window())
		{
			SDL_SysWMinfo wmi{};
			SDL_VERSION(&wmi.version);
			if (SDL_GetWindowWMInfo(tm_host::sdl_window(), &wmi))
			{
				WGPUSurfaceDescriptor sdesc = WGPU_SURFACE_DESCRIPTOR_INIT;
#if defined(SDL_VIDEO_DRIVER_WAYLAND)
				if (wmi.subsystem == SDL_SYSWM_WAYLAND)
				{
					WGPUSurfaceSourceWaylandSurface wl = WGPU_SURFACE_SOURCE_WAYLAND_SURFACE_INIT;
					wl.display = wmi.info.wl.display;
					wl.surface = wmi.info.wl.surface;
					sdesc.nextInChain = &wl.chain;
					surface_ = wgpuInstanceCreateSurface(instance_, &sdesc);
				}
#endif
#if defined(SDL_VIDEO_DRIVER_X11)
				if (!surface_ && wmi.subsystem == SDL_SYSWM_X11)
				{
					WGPUSurfaceSourceXlibWindow x11 = WGPU_SURFACE_SOURCE_XLIB_WINDOW_INIT;
					x11.display = wmi.info.x11.display;
					x11.window = static_cast<uint64_t>(wmi.info.x11.window);
					sdesc.nextInChain = &x11.chain;
					surface_ = wgpuInstanceCreateSurface(instance_, &sdesc);
				}
#endif
			}
		}

		// Request Adapter
		struct AdapterReq { WGPUAdapter adapter = nullptr; bool done = false; } areq;
		WGPURequestAdapterOptions aopts = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
		aopts.compatibleSurface = surface_;
		aopts.powerPreference = WGPUPowerPreference_HighPerformance;
		WGPURequestAdapterCallbackInfo acb = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
		acb.mode = WGPUCallbackMode_AllowProcessEvents;
		acb.userdata1 = &areq;
		acb.callback = [](WGPURequestAdapterStatus st, WGPUAdapter ad, WGPUStringView msg, void* u1, void*) {
			auto* r = static_cast<AdapterReq*>(u1);
			if (st == WGPURequestAdapterStatus_Success)
				r->adapter = ad;
			else if (msg.data)
				std::fprintf(stderr, "[tm_wgpu] adapter error: %.*s\n", static_cast<int>(msg.length), msg.data);
			r->done = true;
		};
		wgpuInstanceRequestAdapter(instance_, &aopts, acb);
		while (!areq.done)
			wgpuInstanceProcessEvents(instance_);
		adapter_ = areq.adapter;
		if (!adapter_)
		{
			std::fprintf(stderr, "[tm_wgpu] no WebGPU adapter available\n");
			return;
		}

		// Request Device
		struct DeviceReq { WGPUDevice dev = nullptr; bool done = false; } dreq;
		WGPUDeviceDescriptor ddesc = WGPU_DEVICE_DESCRIPTOR_INIT;
		ddesc.label = wgpu_str("tm_wgpu_device");
		ddesc.uncapturedErrorCallbackInfo.callback = [](WGPUDevice const*, WGPUErrorType type, WGPUStringView msg, void*, void*) {
			std::fprintf(stderr, "[tm_wgpu] GPU error (%d): %.*s\n", static_cast<int>(type), static_cast<int>(msg.length), msg.data ? msg.data : "");
		};
		WGPURequestDeviceCallbackInfo dcb = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
		dcb.mode = WGPUCallbackMode_AllowProcessEvents;
		dcb.userdata1 = &dreq;
		dcb.callback = [](WGPURequestDeviceStatus st, WGPUDevice d, WGPUStringView msg, void* u1, void*) {
			auto* r = static_cast<DeviceReq*>(u1);
			if (st == WGPURequestDeviceStatus_Success)
				r->dev = d;
			else if (msg.data)
				std::fprintf(stderr, "[tm_wgpu] device error: %.*s\n", static_cast<int>(msg.length), msg.data);
			r->done = true;
		};
		wgpuAdapterRequestDevice(adapter_, &ddesc, dcb);
		while (!dreq.done)
			wgpuInstanceProcessEvents(instance_);
		device_ = dreq.dev;
		if (!device_)
			return;

		queue_ = wgpuDeviceGetQueue(device_);
#endif

		// Surface format (strictly linear Unorm — NOT sRGB — to match D3D9 gamma-space blending)
		surface_format_ = WGPUTextureFormat_RGBA8Unorm;
		if (surface_)
		{
			WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
			if (wgpuSurfaceGetCapabilities(surface_, adapter_, &caps) == WGPUStatus_Success)
			{
				bool picked = false;
				for (size_t i = 0; i < caps.formatCount; ++i)
				{
					if (caps.formats[i] == WGPUTextureFormat_BGRA8Unorm || caps.formats[i] == WGPUTextureFormat_RGBA8Unorm)
					{
						surface_format_ = caps.formats[i];
						picked = true;
						break;
					}
				}
				if (!picked && caps.formatCount > 0)
					surface_format_ = caps.formats[0];
				wgpuSurfaceCapabilitiesFreeMembers(caps);
			}
			configure_surface();
		}
		recreate_depth_and_offscreen();
		create_core_gpu_objects();
		std::fprintf(stderr, "[tm_wgpu] initialized (%ux%u, surface=%s, fmt=%d)\n",
		             w_, h_, surface_ ? "window" : "offscreen", static_cast<int>(surface_format_));
	}

	void configure_surface()
	{
		if (!surface_ || !device_ || w_ == 0 || h_ == 0)
			return;
		WGPUSurfaceConfiguration cfg = WGPU_SURFACE_CONFIGURATION_INIT;
		cfg.device = device_;
		cfg.format = surface_format_;
		cfg.usage = WGPUTextureUsage_RenderAttachment;
		cfg.width = w_;
		cfg.height = h_;
#if defined(__EMSCRIPTEN__)
		cfg.alphaMode = WGPUCompositeAlphaMode_Opaque;
#else
		cfg.alphaMode = WGPUCompositeAlphaMode_Auto;
#endif
		cfg.presentMode = WGPUPresentMode_Fifo;
		wgpuSurfaceConfigure(surface_, &cfg);
	}

	void recreate_depth_and_offscreen()
	{
		if (!device_ || w_ == 0 || h_ == 0)
			return;
		if (depth_view_) { wgpuTextureViewRelease(depth_view_); depth_view_ = nullptr; }
		if (depth_tex_) { wgpuTextureRelease(depth_tex_); depth_tex_ = nullptr; }
		WGPUTextureDescriptor dtd = WGPU_TEXTURE_DESCRIPTOR_INIT;
		dtd.usage = WGPUTextureUsage_RenderAttachment;
		dtd.dimension = WGPUTextureDimension_2D;
		dtd.size = {w_, h_, 1};
		dtd.format = WGPUTextureFormat_Depth24Plus;
		dtd.mipLevelCount = 1;
		dtd.sampleCount = 1;
		depth_tex_ = wgpuDeviceCreateTexture(device_, &dtd);
		if (depth_tex_)
			depth_view_ = wgpuTextureCreateView(depth_tex_, nullptr);

		if (!surface_)
		{
			if (offscreen_view_) { wgpuTextureViewRelease(offscreen_view_); offscreen_view_ = nullptr; }
			if (offscreen_tex_) { wgpuTextureRelease(offscreen_tex_); offscreen_tex_ = nullptr; }
			WGPUTextureDescriptor otd = WGPU_TEXTURE_DESCRIPTOR_INIT;
			otd.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc;
			otd.dimension = WGPUTextureDimension_2D;
			otd.size = {w_, h_, 1};
			otd.format = surface_format_;
			otd.mipLevelCount = 1;
			otd.sampleCount = 1;
			offscreen_tex_ = wgpuDeviceCreateTexture(device_, &otd);
			if (offscreen_tex_)
				offscreen_view_ = wgpuTextureCreateView(offscreen_tex_, nullptr);
		}
	}

	void create_core_gpu_objects()
	{
		// White 1x1 fallback texture
		white_tex_ = new WgpuTexture(device_, queue_, 1, 1, D3DFMT_A8R8G8B8);
		uint8_t white_px[4] = {255, 255, 255, 255};
		white_tex_->upload_rgba(white_px, 1, 1);

		// Compile FFP WGSL module
		WGPUShaderSourceWGSL wgsl = WGPU_SHADER_SOURCE_WGSL_INIT;
		wgsl.code = wgpu_str(kFfpWgsl);
		WGPUShaderModuleDescriptor smd = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
		smd.nextInChain = &wgsl.chain;
		smd.label = wgpu_str("ffp_wgsl");
		ffp_shader_ = wgpuDeviceCreateShaderModule(device_, &smd);

		// Group 0: dynamic UBO
		WGPUBindGroupLayoutEntry b0 = WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT;
		b0.binding = 0;
		b0.visibility = WGPUShaderStage_Vertex | WGPUShaderStage_Fragment;
		b0.buffer.type = WGPUBufferBindingType_Uniform;
		b0.buffer.hasDynamicOffset = 1;
		b0.buffer.minBindingSize = sizeof(DrawUniforms);
		WGPUBindGroupLayoutDescriptor bgld0 = WGPU_BIND_GROUP_LAYOUT_DESCRIPTOR_INIT;
		bgld0.entryCount = 1;
		bgld0.entries = &b0;
		ubo_bgl_ = wgpuDeviceCreateBindGroupLayout(device_, &bgld0);

		// Group 1: tex0, samp0, tex1, samp1
		WGPUBindGroupLayoutEntry b1[4] = {
		    WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT,
		    WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT};
		b1[0].binding = 0; b1[0].visibility = WGPUShaderStage_Fragment; b1[0].texture.sampleType = WGPUTextureSampleType_Float; b1[0].texture.viewDimension = WGPUTextureViewDimension_2D;
		b1[1].binding = 1; b1[1].visibility = WGPUShaderStage_Fragment; b1[1].sampler.type = WGPUSamplerBindingType_Filtering;
		b1[2].binding = 2; b1[2].visibility = WGPUShaderStage_Fragment; b1[2].texture.sampleType = WGPUTextureSampleType_Float; b1[2].texture.viewDimension = WGPUTextureViewDimension_2D;
		b1[3].binding = 3; b1[3].visibility = WGPUShaderStage_Fragment; b1[3].sampler.type = WGPUSamplerBindingType_Filtering;
		WGPUBindGroupLayoutDescriptor bgld1 = WGPU_BIND_GROUP_LAYOUT_DESCRIPTOR_INIT;
		bgld1.entryCount = 4;
		bgld1.entries = b1;
		tex_bgl_ = wgpuDeviceCreateBindGroupLayout(device_, &bgld1);

		WGPUBindGroupLayout layouts[2] = {ubo_bgl_, tex_bgl_};
		WGPUPipelineLayoutDescriptor pld = WGPU_PIPELINE_LAYOUT_DESCRIPTOR_INIT;
		pld.bindGroupLayoutCount = 2;
		pld.bindGroupLayouts = layouts;
		pipe_layout_ = wgpuDeviceCreatePipelineLayout(device_, &pld);

		// Pre-create common samplers (bit0=clampU, bit1=clampV, bit2=point)
		for (uint8_t k = 0; k < 8; ++k)
		{
			WGPUSamplerDescriptor sd = WGPU_SAMPLER_DESCRIPTOR_INIT;
			sd.addressModeU = (k & 1) ? WGPUAddressMode_ClampToEdge : WGPUAddressMode_Repeat;
			sd.addressModeV = (k & 2) ? WGPUAddressMode_ClampToEdge : WGPUAddressMode_Repeat;
			sd.addressModeW = WGPUAddressMode_Repeat;
			sd.magFilter = (k & 4) ? WGPUFilterMode_Nearest : WGPUFilterMode_Linear;
			sd.minFilter = (k & 4) ? WGPUFilterMode_Nearest : WGPUFilterMode_Linear;
			sd.mipmapFilter = WGPUMipmapFilterMode_Nearest;
			sd.maxAnisotropy = 1;
			samplers_[k] = wgpuDeviceCreateSampler(device_, &sd);
		}
	}

	uint8_t sampler_key(DWORD stage) const
	{
		uint8_t k = 0;
		if (map_address(samp_[stage][D3DSAMP_ADDRESSU]) == WGPUAddressMode_ClampToEdge) k |= 1;
		if (map_address(samp_[stage][D3DSAMP_ADDRESSV]) == WGPUAddressMode_ClampToEdge) k |= 2;
		if (samp_[stage][D3DSAMP_MAGFILTER] == D3DTEXF_POINT && samp_[stage][D3DSAMP_MINFILTER] == D3DTEXF_POINT) k |= 4;
		return k;
	}

	WGPUBindGroup create_tex_bind_group(WgpuTexture* t0, WgpuTexture* t1, uint8_t s0, uint8_t s1)
	{
		WGPUTextureView v0 = (t0 && t0->view()) ? t0->view() : white_tex_->view();
		WGPUTextureView v1 = (t1 && t1->view()) ? t1->view() : white_tex_->view();
		WGPUBindGroupEntry e[4] = {
		    WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT,
		    WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT};
		e[0].binding = 0; e[0].textureView = v0;
		e[1].binding = 1; e[1].sampler = samplers_[s0 & 7];
		e[2].binding = 2; e[2].textureView = v1;
		e[3].binding = 3; e[3].sampler = samplers_[s1 & 7];
		WGPUBindGroupDescriptor bgd = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
		bgd.layout = tex_bgl_;
		bgd.entryCount = 4;
		bgd.entries = e;
		return wgpuDeviceCreateBindGroup(device_, &bgd);
	}

	void ensure_buffer(WGPUBuffer& buf, size_t& cap, size_t needed, WGPUBufferUsage usage)
	{
		if (buf && cap >= needed)
			return;
		if (buf)
		{
			wgpuBufferRelease(buf);
			buf = nullptr;
		}
		cap = std::max<size_t>(needed, std::max<size_t>(cap * 2, 65536));
		WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
		bd.size = cap;
		bd.usage = usage;
		buf = wgpuDeviceCreateBuffer(device_, &bd);
		if (usage & WGPUBufferUsage_Uniform)
		{
			if (ubo_bind_group_) { wgpuBindGroupRelease(ubo_bind_group_); ubo_bind_group_ = nullptr; }
		}
	}

	void recreate_ubo_bind_group_if_needed()
	{
		if (ubo_bind_group_ || !frame_ubo_ || !ubo_bgl_)
			return;
		WGPUBindGroupEntry e = WGPU_BIND_GROUP_ENTRY_INIT;
		e.binding = 0;
		e.buffer = frame_ubo_;
		e.offset = 0;
		e.size = sizeof(DrawUniforms);
		WGPUBindGroupDescriptor bgd = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
		bgd.layout = ubo_bgl_;
		bgd.entryCount = 1;
		bgd.entries = &e;
		ubo_bind_group_ = wgpuDeviceCreateBindGroup(device_, &bgd);
	}

	PipelineKey current_pipeline_key(bool is_rhw, bool is_line) const
	{
		uint64_t k = 0;
		uint64_t blend_en = rs_[D3DRS_ALPHABLENDENABLE] ? 1u : 0u;
		uint64_t src_b = rs_[D3DRS_SRCBLEND] & 0xFu;
		uint64_t dst_b = rs_[D3DRS_DESTBLEND] & 0xFu;
		uint64_t bop = rs_[D3DRS_BLENDOP] & 0x7u;
		uint64_t z_en = (!is_rhw && rs_[D3DRS_ZENABLE] != D3DZB_FALSE) ? 1u : 0u;
		uint64_t z_wr = (z_en && rs_[D3DRS_ZWRITEENABLE] != 0) ? 1u : 0u;
		uint64_t z_fn = z_en ? (rs_[D3DRS_ZFUNC] & 0xFu) : D3DCMP_ALWAYS;
		uint64_t cull = is_rhw ? D3DCULL_NONE : (rs_[D3DRS_CULLMODE] & 0x3u);
		k |= blend_en;
		k |= (src_b << 1);
		k |= (dst_b << 5);
		k |= (bop << 9);
		k |= (z_en << 12);
		k |= (z_wr << 13);
		k |= (z_fn << 14);
		k |= (cull << 18);
		k |= ((is_line ? 1ull : 0ull) << 20);
		return {k};
	}

	WGPURenderPipeline get_or_create_pipeline(PipelineKey key)
	{
		auto it = pipelines_.find(key);
		if (it != pipelines_.end())
			return it->second;

		const bool blend_en = (key.bits & 1u) != 0;
		const DWORD src_b = static_cast<DWORD>((key.bits >> 1) & 0xFu);
		const DWORD dst_b = static_cast<DWORD>((key.bits >> 5) & 0xFu);
		const DWORD bop = static_cast<DWORD>((key.bits >> 9) & 0x7u);
		const bool z_en = ((key.bits >> 12) & 1u) != 0;
		const bool z_wr = ((key.bits >> 13) & 1u) != 0;
		const DWORD z_fn = static_cast<DWORD>((key.bits >> 14) & 0xFu);
		const DWORD cull = static_cast<DWORD>((key.bits >> 18) & 0x3u);
		const bool is_line = ((key.bits >> 20) & 1u) != 0;

		WGPUVertexAttribute attrs[5]{};
		attrs[0] = {nullptr, WGPUVertexFormat_Float32x4, offsetof(WgpuVert, pos), 0};
		attrs[1] = {nullptr, WGPUVertexFormat_Float32x3, offsetof(WgpuVert, normal), 1};
		attrs[2] = {nullptr, WGPUVertexFormat_Unorm8x4, offsetof(WgpuVert, color), 2};
		attrs[3] = {nullptr, WGPUVertexFormat_Float32x2, offsetof(WgpuVert, uv0), 3};
		attrs[4] = {nullptr, WGPUVertexFormat_Float32x2, offsetof(WgpuVert, uv1), 4};

		WGPUVertexBufferLayout vbl = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
		vbl.arrayStride = sizeof(WgpuVert);
		vbl.stepMode = WGPUVertexStepMode_Vertex;
		vbl.attributeCount = 5;
		vbl.attributes = attrs;

		WGPUBlendState blend = WGPU_BLEND_STATE_INIT;
		blend.color.operation = map_blend_op(bop);
		blend.color.srcFactor = map_blend_factor(src_b);
		blend.color.dstFactor = map_blend_factor(dst_b);
		blend.alpha.operation = WGPUBlendOperation_Add;
		blend.alpha.srcFactor = WGPUBlendFactor_One;
		blend.alpha.dstFactor = WGPUBlendFactor_OneMinusSrcAlpha;

		WGPUColorTargetState color_target = WGPU_COLOR_TARGET_STATE_INIT;
		color_target.format = surface_format_;
		color_target.blend = blend_en ? &blend : nullptr;
		color_target.writeMask = WGPUColorWriteMask_All;

		WGPUFragmentState frag = WGPU_FRAGMENT_STATE_INIT;
		frag.module = ffp_shader_;
		frag.entryPoint = wgpu_str("fs_main");
		frag.targetCount = 1;
		frag.targets = &color_target;

		WGPUDepthStencilState ds = WGPU_DEPTH_STENCIL_STATE_INIT;
		ds.format = WGPUTextureFormat_Depth24Plus;
		ds.depthWriteEnabled = z_wr ? WGPUOptionalBool_True : WGPUOptionalBool_False;
		ds.depthCompare = z_en ? map_compare(z_fn) : WGPUCompareFunction_Always;

		WGPURenderPipelineDescriptor rpd = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
		rpd.layout = pipe_layout_;
		rpd.vertex.module = ffp_shader_;
		rpd.vertex.entryPoint = wgpu_str("vs_main");
		rpd.vertex.bufferCount = 1;
		rpd.vertex.buffers = &vbl;
		rpd.fragment = &frag;
		rpd.primitive.topology = is_line ? WGPUPrimitiveTopology_LineList : WGPUPrimitiveTopology_TriangleList;
		rpd.primitive.frontFace = WGPUFrontFace_CW;
		rpd.primitive.cullMode = (cull == D3DCULL_CCW) ? WGPUCullMode_Back :
		                         (cull == D3DCULL_CW ? WGPUCullMode_Front : WGPUCullMode_None);
		rpd.depthStencil = depth_view_ ? &ds : nullptr;
		rpd.multisample.count = 1;
		rpd.multisample.mask = 0xFFFFFFFFu;

		WGPURenderPipeline pipe = wgpuDeviceCreateRenderPipeline(device_, &rpd);
		pipelines_[key] = pipe;
		return pipe;
	}

	WgpuVert decode_fvf_vertex(const uint8_t* ptr, DWORD fvf) const
	{
		WgpuVert v{};
		v.pos[3] = 1.0f;
		v.normal[1] = 1.0f;
		v.color = 0xFFFFFFFFu;

		size_t off = 0;
		DWORD pos_mask = fvf & D3DFVF_POSITION_MASK;
		if (pos_mask == D3DFVF_XYZRHW)
		{
			std::memcpy(v.pos, ptr + off, 16);
			off += 16;
		}
		else if (pos_mask == D3DFVF_XYZ)
		{
			std::memcpy(v.pos, ptr + off, 12);
			off += 12;
		}
		else if (pos_mask >= D3DFVF_XYZB1 && pos_mask <= D3DFVF_XYZB5)
		{
			std::memcpy(v.pos, ptr + off, 12);
			int betas = ((pos_mask - D3DFVF_XYZB1) / 2) + 1;
			off += 12 + static_cast<size_t>(betas) * 4;
		}
		if (fvf & D3DFVF_NORMAL)
		{
			std::memcpy(v.normal, ptr + off, 12);
			off += 12;
		}
		if (fvf & D3DFVF_PSIZE)
			off += 4;
		if (fvf & D3DFVF_DIFFUSE)
		{
			D3DCOLOR c = 0xFFFFFFFFu;
			std::memcpy(&c, ptr + off, 4);
			v.color = d3d_argb_to_rgba(c);
			off += 4;
		}
		if (fvf & D3DFVF_SPECULAR)
			off += 4;
		uint32_t tex_count = (fvf & D3DFVF_TEXCOUNT_MASK) >> D3DFVF_TEXCOUNT_SHIFT;
		if (tex_count >= 1)
		{
			std::memcpy(v.uv0, ptr + off, 8);
			off += 8;
		}
		if (tex_count >= 2)
		{
			std::memcpy(v.uv1, ptr + off, 8);
			off += 8;
		}
		return v;
	}

	DrawUniforms build_uniforms(bool is_rhw, bool has_vcolor) const
	{
		DrawUniforms u{};
		D3DXMATRIX wv, wvp;
		D3DXMatrixMultiply(&wv, &world_, &view_);
		D3DXMatrixMultiply(&wvp, &wv, &proj_);
		std::memcpy(u.world, &world_._11, 64);
		std::memcpy(u.wvp, &wvp._11, 64);

		float fog_s = 0.0f, fog_e = 1.0f;
		std::memcpy(&fog_s, &rs_[D3DRS_FOGSTART], 4);
		std::memcpy(&fog_e, &rs_[D3DRS_FOGEND], 4);
		u.screen_fog[0] = 1.0f / static_cast<float>(std::max<UINT>(1, viewport_.Width ? viewport_.Width : w_));
		u.screen_fog[1] = 1.0f / static_cast<float>(std::max<UINT>(1, viewport_.Height ? viewport_.Height : h_));
		u.screen_fog[2] = fog_s;
		u.screen_fog[3] = fog_e;

		D3DXCOLOR fc(rs_[D3DRS_FOGCOLOR]);
		u.fog_color[0] = fc.r; u.fog_color[1] = fc.g; u.fog_color[2] = fc.b;
		u.fog_color[3] = rs_[D3DRS_FOGENABLE] ? 1.0f : 0.0f;

		u.mat_diffuse[0] = material_.Diffuse.r;
		u.mat_diffuse[1] = material_.Diffuse.g;
		u.mat_diffuse[2] = material_.Diffuse.b;
		u.mat_diffuse[3] = material_.Diffuse.a;

		D3DXCOLOR g_amb(rs_[D3DRS_AMBIENT]);
		u.mat_ambient[0] = material_.Ambient.r * g_amb.r + material_.Emissive.r + (light_enabled_[0] ? lights_[0].Ambient.r * material_.Ambient.r : 0.0f);
		u.mat_ambient[1] = material_.Ambient.g * g_amb.g + material_.Emissive.g + (light_enabled_[0] ? lights_[0].Ambient.g * material_.Ambient.g : 0.0f);
		u.mat_ambient[2] = material_.Ambient.b * g_amb.b + material_.Emissive.b + (light_enabled_[0] ? lights_[0].Ambient.b * material_.Ambient.b : 0.0f);
		u.mat_ambient[3] = material_.Diffuse.a;

		u.light0_dir[0] = lights_[0].Direction.x;
		u.light0_dir[1] = lights_[0].Direction.y;
		u.light0_dir[2] = lights_[0].Direction.z;
		u.light0_dir[3] = rs_[D3DRS_LIGHTING] ? 1.0f : 0.0f;

		u.light0_diff[0] = lights_[0].Diffuse.r;
		u.light0_diff[1] = lights_[0].Diffuse.g;
		u.light0_diff[2] = lights_[0].Diffuse.b;
		u.light0_diff[3] = light_enabled_[0] ? 1.0f : 0.0f;

		u.light1_dir[0] = lights_[1].Direction.x;
		u.light1_dir[1] = lights_[1].Direction.y;
		u.light1_dir[2] = lights_[1].Direction.z;
		u.light1_dir[3] = light_enabled_[1] ? 1.0f : 0.0f;

		u.light1_diff[0] = lights_[1].Diffuse.r;
		u.light1_diff[1] = lights_[1].Diffuse.g;
		u.light1_diff[2] = lights_[1].Diffuse.b;
		u.light1_diff[3] = light_enabled_[1] ? 1.0f : 0.0f;

		D3DXCOLOR tf(rs_[D3DRS_TEXTUREFACTOR]);
		u.tfactor[0] = tf.r; u.tfactor[1] = tf.g; u.tfactor[2] = tf.b; u.tfactor[3] = tf.a;

		u.stage0[0] = tss_[0][D3DTSS_COLOROP];
		u.stage0[1] = tss_[0][D3DTSS_COLORARG1];
		u.stage0[2] = tss_[0][D3DTSS_COLORARG2];
		u.stage0[3] = tss_[0][D3DTSS_ALPHAOP];
		u.stage0_a[0] = tss_[0][D3DTSS_ALPHAARG1];
		u.stage0_a[1] = tss_[0][D3DTSS_ALPHAARG2];
		u.stage0_a[2] = rs_[D3DRS_ALPHATESTENABLE] ? rs_[D3DRS_ALPHAFUNC] : 0u;
		u.stage0_a[3] = rs_[D3DRS_ALPHAREF] & 0xFFu;

		u.stage1[0] = tss_[1][D3DTSS_COLOROP];
		u.stage1[1] = tss_[1][D3DTSS_COLORARG1];
		u.stage1[2] = tss_[1][D3DTSS_COLORARG2];
		u.stage1[3] = tss_[1][D3DTSS_ALPHAOP];
		u.stage1_a[0] = tss_[1][D3DTSS_ALPHAARG1];
		u.stage1_a[1] = tss_[1][D3DTSS_ALPHAARG2];
		const uint32_t tci0 = tss_[0][D3DTSS_TEXCOORDINDEX] & 0xFFFFu;
		const uint32_t tci1 = tss_[1][D3DTSS_TEXCOORDINDEX] & 0xFFFFu;
		u.stage1_a[2] = (is_rhw ? 1u : 0u) | (has_vcolor ? 2u : 0u) |
		                ((tci0 != 0) ? 4u : 0u) | ((tci1 != 0) ? 8u : 0u);
		u.stage1_a[3] = (bound_tex_[0] ? 1u : 0u) | (bound_tex_[1] ? 2u : 0u);
		return u;
	}

	// Exact evaluator for WYD skinmesh1..8.bin D3D9 vertex shaders (disassembled 1:1)
	void submit_skinned_indexed(D3DPRIMITIVETYPE pt, UINT primCount, const uint8_t* vbase, UINT stride,
	                            const void* idxData, bool idx32, INT baseVertex)
	{
		if (pt != D3DPT_TRIANGLELIST || !bound_decl_ || !bound_vs_)
			return;

		// Parse element offsets from active VertexDecl1..4
		int off_pos = -1, off_wt = -1, off_idx = -1, off_norm = -1, off_uv = -1;
		int wt_count = 0;
		for (const auto& el : bound_decl_->elements())
		{
			if (el.Usage == D3DDECLUSAGE_POSITION) off_pos = el.Offset;
			else if (el.Usage == D3DDECLUSAGE_BLENDWEIGHT)
			{
				off_wt = el.Offset;
				wt_count = (el.Type == D3DDECLTYPE_FLOAT1) ? 1 :
				           (el.Type == D3DDECLTYPE_FLOAT2 ? 2 : (el.Type == D3DDECLTYPE_FLOAT3 ? 3 : 4));
			}
			else if (el.Usage == D3DDECLUSAGE_BLENDINDICES) off_idx = el.Offset;
			else if (el.Usage == D3DDECLUSAGE_NORMAL) off_norm = el.Offset;
			else if (el.Usage == D3DDECLUSAGE_TEXCOORD && el.UsageIndex == 0) off_uv = el.Offset;
		}
		if (off_pos < 0 || off_idx < 0)
			return;

		const int num_bones = std::clamp(wt_count + 1, 1, 4);
		const int vs_id = bound_vs_->id(); // 1..4 = lit skinmesh1..4; 5..8 = fullbright skinmesh5..8
		const bool is_fullbright = (vs_id >= 5 && vs_id <= 8);
		const bool use_view_inv = (vs_id >= 2 && vs_id <= 8);

		auto eval_vert = [&](uint32_t raw_i) -> WgpuVert {
			uint32_t vi = idx32 ? static_cast<const uint32_t*>(idxData)[raw_i]
			                    : static_cast<const uint16_t*>(idxData)[raw_i];
			int64_t final_vi = static_cast<int64_t>(vi) + static_cast<int64_t>(baseVertex);
			if (final_vi < 0) final_vi = 0;
			const uint8_t* vp = vbase + static_cast<size_t>(final_vi) * stride;

			float p[3]{};
			std::memcpy(p, vp + off_pos, 12);
			float n[3] = {0.0f, 1.0f, 0.0f};
			if (off_norm >= 0) std::memcpy(n, vp + off_norm, 12);
			float uv[2]{};
			if (off_uv >= 0) std::memcpy(uv, vp + off_uv, 8);

			uint8_t bidx[4]{};
			std::memcpy(bidx, vp + off_idx, 4); // v2.zyxw * 765.01 => natural byte order [0,1,2,3]

			float w[4] = {1.0f, 0.0f, 0.0f, 0.0f};
			if (num_bones > 1 && off_wt >= 0)
			{
				float sum = 0.0f;
				for (int k = 0; k < num_bones - 1; ++k)
				{
					std::memcpy(&w[k], vp + off_wt + k * 4, 4);
					sum += w[k];
				}
				w[num_bones - 1] = 1.0f - sum;
			}

			float r4x = 0.0f, r4y = 0.0f, r4z = 0.0f;
			float r5x = 0.0f, r5y = 0.0f, r5z = 0.0f;
			for (int k = 0; k < num_bones; ++k)
			{
				const float wk = w[k];
				const uint32_t reg = 9u + 3u * static_cast<uint32_t>(bidx[k]);
				if (reg + 2 >= 256) continue;
				const float* r0 = vs_consts_[reg + 0];
				const float* r1 = vs_consts_[reg + 1];
				const float* r2 = vs_consts_[reg + 2];
				r4x += wk * (p[0] * r0[0] + p[1] * r0[1] + p[2] * r0[2] + r0[3]);
				r4y += wk * (p[0] * r1[0] + p[1] * r1[1] + p[2] * r1[2] + r1[3]);
				r4z += wk * (p[0] * r2[0] + p[1] * r2[1] + p[2] * r2[2] + r2[3]);
				r5x += wk * (n[0] * r0[0] + n[1] * r0[1] + n[2] * r0[2]);
				r5y += wk * (n[0] * r1[0] + n[1] * r1[1] + n[2] * r1[2]);
				r5z += wk * (n[0] * r2[0] + n[1] * r2[1] + n[2] * r2[2]);
			}

			float nlen = std::sqrt(r5x * r5x + r5y * r5y + r5z * r5z);
			if (nlen > 1e-6f) { r5x /= nlen; r5y /= nlen; r5z /= nlen; }

			float lx = r5x, ly = r5y, lz = r5z;
			if (use_view_inv)
			{
				lx = r5x * vs_consts_[92][0] + r5y * vs_consts_[92][1] + r5z * vs_consts_[92][2];
				ly = r5x * vs_consts_[93][0] + r5y * vs_consts_[93][1] + r5z * vs_consts_[93][2];
				lz = r5x * vs_consts_[94][0] + r5y * vs_consts_[94][1] + r5z * vs_consts_[94][2];
				float ll = std::sqrt(lx * lx + ly * ly + lz * lz);
				if (ll > 1e-6f) { lx /= ll; ly /= ll; lz /= ll; }
			}

			float ndl = std::max(0.0f, lx * vs_consts_[1][0] + ly * vs_consts_[1][1] + lz * vs_consts_[1][2]);
			float c_r, c_g, c_b, c_a;
			if (is_fullbright)
			{
				c_r = std::min(1.0f, vs_consts_[7][0] + vs_consts_[8][0]);
				c_g = std::min(1.0f, vs_consts_[7][1] + vs_consts_[8][1]);
				c_b = std::min(1.0f, vs_consts_[7][2] + vs_consts_[8][2]);
				c_a = std::min(1.0f, vs_consts_[7][3] + vs_consts_[8][3]);
			}
			else
			{
				c_r = std::min(1.0f, ndl * vs_consts_[8][0] + vs_consts_[7][0]);
				c_g = std::min(1.0f, ndl * vs_consts_[8][1] + vs_consts_[7][1]);
				c_b = std::min(1.0f, ndl * vs_consts_[8][2] + vs_consts_[7][2]);
				c_a = std::min(1.0f, ndl * vs_consts_[8][3] + vs_consts_[7][3]);
			}

			auto u8c = [](float x) -> uint32_t {
				return static_cast<uint32_t>(std::clamp(x, 0.0f, 1.0f) * 255.0f + 0.5f);
			};

			WgpuVert out{};
			out.pos[0] = r4x;
			out.pos[1] = r4y;
			out.pos[2] = r4z;
			out.pos[3] = 1.0f;
			out.normal[0] = r5x;
			out.normal[1] = r5y;
			out.normal[2] = r5z;
			out.color = u8c(c_r) | (u8c(c_g) << 8) | (u8c(c_b) << 16) | (u8c(c_a) << 24);
			out.uv0[0] = uv[0];
			out.uv0[1] = uv[1];
			// Scrolling metallic refine/shine UV1 (exact match to skinmesh*.bin oT1)
			const float scroll = (vs_id == 1) ? vs_consts_[0][1] : vs_consts_[0][2];
			out.uv1[0] = r5x + scroll;
			out.uv1[1] = r4y + scroll;
			return out;
		};

		const uint32_t first_v = static_cast<uint32_t>(frame_verts_.size());
		frame_verts_.reserve(frame_verts_.size() + primCount * 3);
		for (UINT i = 0; i < primCount * 3; ++i)
			frame_verts_.push_back(eval_vert(i));

		const uint32_t vcount = static_cast<uint32_t>(frame_verts_.size()) - first_v;
		if (vcount == 0)
			return;

		// Vertices are already in view-space (c[9..] = Bone*View) with lighting baked into out.color.
		// Project using c[2..5]^T == m_matProj and disable FFP lighting so out.color passes straight through.
		DrawUniforms u = build_uniforms(false, true);
		D3DXMATRIX ident;
		D3DXMatrixIdentity(&ident);
		std::memcpy(u.world, &ident._11, 64);
		D3DXMATRIX proj_from_c2{};
		for (int r = 0; r < 4; ++r)
			for (int c = 0; c < 4; ++c)
				proj_from_c2.m[c][r] = vs_consts_[2 + r][c]; // un-transpose c[2..5]
		std::memcpy(u.wvp, &proj_from_c2._11, 64);
		u.light0_dir[3] = 0.0f; // lighting already evaluated in vertex shader

		// Use shader fog constants c[6] = (1, fEnd, 1/fDist, 0) if fog enabled
		if (rs_[D3DRS_FOGENABLE] && vs_consts_[6][2] > 1e-6f)
		{
			float fEnd = vs_consts_[6][1];
			float fDist = 1.0f / vs_consts_[6][2];
			u.screen_fog[2] = fEnd - fDist;
			u.screen_fog[3] = fEnd;
		}

		uint32_t ubo_off = static_cast<uint32_t>(frame_ubos_.size() * sizeof(DrawUniforms));
		frame_ubos_.push_back(u);

		DrawCmd cmd{};
		cmd.pipe_key = current_pipeline_key(false, false);
		cmd.first_vertex = first_v;
		cmd.vertex_count = vcount;
		cmd.ubo_offset = ubo_off;
		cmd.tex0 = bound_tex_[0];
		cmd.tex1 = bound_tex_[1];
		cmd.samp0_key = sampler_key(0);
		cmd.samp1_key = sampler_key(1);
		cmd.viewport = viewport_;
		cmd.scissor_enable = rs_[D3DRS_SCISSORTESTENABLE] != 0;
		cmd.scissor = scissor_rect_;
		frame_cmds_.push_back(cmd);
	}

	void submit_vertices(D3DPRIMITIVETYPE pt, UINT primCount, const uint8_t* vbase, UINT stride,
	                     const void* idxData, bool idx32, INT baseVertex)
	{
		DWORD fvf = bound_fvf_;
		if (fvf == 0)
			return;
		const bool is_rhw = ((fvf & D3DFVF_POSITION_MASK) == D3DFVF_XYZRHW);
		const bool has_vcolor = (fvf & D3DFVF_DIFFUSE) != 0;
		const bool is_line = (pt == D3DPT_LINELIST || pt == D3DPT_LINESTRIP);

		auto fetch = [&](uint32_t i) -> WgpuVert {
			uint32_t vi = i;
			if (idxData)
			{
				if (idx32)
					vi = static_cast<const uint32_t*>(idxData)[i];
				else
					vi = static_cast<const uint16_t*>(idxData)[i];
			}
			int64_t final_vi = static_cast<int64_t>(vi) + static_cast<int64_t>(baseVertex);
			if (final_vi < 0) final_vi = 0;
			return decode_fvf_vertex(vbase + static_cast<size_t>(final_vi) * stride, fvf);
		};

		const uint32_t first_v = static_cast<uint32_t>(frame_verts_.size());
		if (pt == D3DPT_TRIANGLELIST)
		{
			frame_verts_.reserve(frame_verts_.size() + primCount * 3);
			for (UINT i = 0; i < primCount * 3; ++i)
				frame_verts_.push_back(fetch(i));
		}
		else if (pt == D3DPT_TRIANGLESTRIP)
		{
			frame_verts_.reserve(frame_verts_.size() + primCount * 3);
			for (UINT p = 0; p < primCount; ++p)
			{
				if ((p & 1u) == 0)
				{
					frame_verts_.push_back(fetch(p));
					frame_verts_.push_back(fetch(p + 1));
					frame_verts_.push_back(fetch(p + 2));
				}
				else
				{
					frame_verts_.push_back(fetch(p));
					frame_verts_.push_back(fetch(p + 2));
					frame_verts_.push_back(fetch(p + 1));
				}
			}
		}
		else if (pt == D3DPT_TRIANGLEFAN)
		{
			frame_verts_.reserve(frame_verts_.size() + primCount * 3);
			WgpuVert v0 = fetch(0);
			for (UINT p = 0; p < primCount; ++p)
			{
				frame_verts_.push_back(v0);
				frame_verts_.push_back(fetch(p + 1));
				frame_verts_.push_back(fetch(p + 2));
			}
		}
		else if (pt == D3DPT_LINELIST)
		{
			for (UINT i = 0; i < primCount * 2; ++i)
				frame_verts_.push_back(fetch(i));
		}
		else if (pt == D3DPT_LINESTRIP)
		{
			for (UINT p = 0; p < primCount; ++p)
			{
				frame_verts_.push_back(fetch(p));
				frame_verts_.push_back(fetch(p + 1));
			}
		}
		else
		{
			return;
		}

		const uint32_t vcount = static_cast<uint32_t>(frame_verts_.size()) - first_v;
		if (vcount == 0)
			return;

		uint32_t ubo_off = static_cast<uint32_t>(frame_ubos_.size() * sizeof(DrawUniforms));
		frame_ubos_.push_back(build_uniforms(is_rhw, has_vcolor));

		DrawCmd cmd{};
		cmd.pipe_key = current_pipeline_key(is_rhw, is_line);
		cmd.first_vertex = first_v;
		cmd.vertex_count = vcount;
		cmd.ubo_offset = ubo_off;
		cmd.tex0 = bound_tex_[0];
		cmd.tex1 = bound_tex_[1];
		cmd.samp0_key = sampler_key(0);
		cmd.samp1_key = sampler_key(1);
		cmd.viewport = viewport_;
		cmd.scissor_enable = rs_[D3DRS_SCISSORTESTENABLE] != 0;
		cmd.scissor = scissor_rect_;
		frame_cmds_.push_back(cmd);
	}

	void reset_frame_queues()
	{
		frame_verts_.clear();
		frame_ubos_.clear();
		frame_cmds_.clear();
		has_clear_color_ = false;
		has_clear_depth_ = false;
	}

	void cleanup_webgpu()
	{
		for (auto& kv : pipelines_)
			if (kv.second) wgpuRenderPipelineRelease(kv.second);
		pipelines_.clear();
		for (WGPUSampler s : samplers_)
			if (s) wgpuSamplerRelease(s);
		if (ubo_bind_group_) wgpuBindGroupRelease(ubo_bind_group_);
		if (frame_vbo_) wgpuBufferRelease(frame_vbo_);
		if (frame_ubo_) wgpuBufferRelease(frame_ubo_);
		if (pipe_layout_) wgpuPipelineLayoutRelease(pipe_layout_);
		if (ubo_bgl_) wgpuBindGroupLayoutRelease(ubo_bgl_);
		if (tex_bgl_) wgpuBindGroupLayoutRelease(tex_bgl_);
		if (ffp_shader_) wgpuShaderModuleRelease(ffp_shader_);
		if (white_tex_) white_tex_->Release();
		if (main_rt_marker_) main_rt_marker_->Release();
		if (depth_view_) wgpuTextureViewRelease(depth_view_);
		if (depth_tex_) wgpuTextureRelease(depth_tex_);
		if (offscreen_view_) wgpuTextureViewRelease(offscreen_view_);
		if (offscreen_tex_) wgpuTextureRelease(offscreen_tex_);
		if (queue_) wgpuQueueRelease(queue_);
#if !defined(__EMSCRIPTEN__)
		if (device_) wgpuDeviceRelease(device_);
		if (adapter_) wgpuAdapterRelease(adapter_);
		if (surface_) wgpuSurfaceRelease(surface_);
		if (instance_) wgpuInstanceRelease(instance_);
#endif
	}

	UINT w_, h_;
	HWND hwnd_;
	std::atomic<ULONG> refs_;

	WGPUInstance instance_ = nullptr;
	WGPUSurface surface_ = nullptr;
	WGPUAdapter adapter_ = nullptr;
	WGPUDevice device_ = nullptr;
	WGPUQueue queue_ = nullptr;
	WGPUTextureFormat surface_format_ = WGPUTextureFormat_RGBA8Unorm;
	WGPUTexture depth_tex_ = nullptr;
	WGPUTextureView depth_view_ = nullptr;
	WGPUTexture offscreen_tex_ = nullptr;
	WGPUTextureView offscreen_view_ = nullptr;
	WGPUShaderModule ffp_shader_ = nullptr;
	WGPUBindGroupLayout ubo_bgl_ = nullptr;
	WGPUBindGroupLayout tex_bgl_ = nullptr;
	WGPUPipelineLayout pipe_layout_ = nullptr;
	WGPUSampler samplers_[8]{};
	WgpuTexture* white_tex_ = nullptr;
	WgpuSurfaceObj* main_rt_marker_ = nullptr;
	bool offscreen_rt_active_ = false;

	WGPUBuffer frame_vbo_ = nullptr;
	size_t frame_vbo_cap_ = 0;
	WGPUBuffer frame_ubo_ = nullptr;
	size_t frame_ubo_cap_ = 0;
	WGPUBindGroup ubo_bind_group_ = nullptr;

	std::unordered_map<PipelineKey, WGPURenderPipeline, PipelineKeyHash> pipelines_;
	std::vector<WgpuVert> frame_verts_;
	std::vector<DrawUniforms> frame_ubos_;
	std::vector<DrawCmd> frame_cmds_;
	std::vector<WGPUBindGroup> transient_bgs_;

	bool in_scene_ = false;
	bool has_clear_color_ = false;
	bool has_clear_depth_ = false;
	D3DCOLOR clear_color_ = 0xFF000000u;
	float clear_depth_ = 1.0f;

	D3DXMATRIX world_{}, view_{}, proj_{};
	D3DVIEWPORT9 viewport_{};
	RECT scissor_rect_{};
	D3DMATERIAL9 material_{};
	D3DLIGHT9 lights_[8]{};
	bool light_enabled_[8]{};
	DWORD rs_[256]{};
	DWORD tss_[8][36]{};
	DWORD samp_[8][16]{};
	WgpuTexture* bound_tex_[8]{};
	DWORD bound_fvf_ = 0;
	WgpuVertexDecl* bound_decl_ = nullptr;
	WgpuVertexShader* bound_vs_ = nullptr;
	WgpuPixelShader* bound_ps_ = nullptr;
	WgpuVertexBuffer* bound_vb_ = nullptr;
	UINT bound_vb_offset_ = 0;
	UINT bound_vb_stride_ = 0;
	WgpuIndexBuffer* bound_ib_ = nullptr;
	float vs_consts_[256][4]{};
	float ps_consts_[64][4]{};
	int next_vs_id_ = 0;
	int next_ps_id_ = 0;
};

class WgpuD3D9 final : public IDirect3D9
{
public:
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	UINT GetAdapterCount() override { return 1; }
	HRESULT GetAdapterIdentifier(UINT, DWORD, D3DADAPTER_IDENTIFIER9* pId) override
	{
		if (pId)
		{
			std::memset(pId, 0, sizeof(*pId));
			std::snprintf(pId->Driver, sizeof(pId->Driver), "derust-webgpu");
			std::snprintf(pId->Description, sizeof(pId->Description), "Derust WebGPU Adapter");
		}
		return S_OK;
	}
	UINT GetAdapterModeCount(UINT, D3DFORMAT) override { return 1; }
	HRESULT EnumAdapterModes(UINT, D3DFORMAT fmt, UINT, D3DDISPLAYMODE* pMode) override
	{
		if (pMode) { pMode->Width = 800; pMode->Height = 600; pMode->RefreshRate = 60; pMode->Format = fmt; }
		return S_OK;
	}
	HRESULT GetAdapterDisplayMode(UINT, D3DDISPLAYMODE* pMode) override
	{
		if (pMode) { pMode->Width = 1920; pMode->Height = 1080; pMode->RefreshRate = 60; pMode->Format = D3DFMT_X8R8G8B8; }
		return S_OK;
	}
	HRESULT CheckDeviceType(UINT, D3DDEVTYPE, D3DFORMAT, D3DFORMAT, BOOL) override { return S_OK; }
	HRESULT CheckDeviceFormat(UINT, D3DDEVTYPE, D3DFORMAT, DWORD, D3DRESOURCETYPE, D3DFORMAT) override { return S_OK; }
	HRESULT CheckDeviceMultiSampleType(UINT, D3DDEVTYPE, D3DFORMAT, BOOL, D3DMULTISAMPLE_TYPE, DWORD*) override { return S_OK; }
	HRESULT CheckDepthStencilMatch(UINT, D3DDEVTYPE, D3DFORMAT, D3DFORMAT, D3DFORMAT) override { return S_OK; }
	HRESULT GetDeviceCaps(UINT, D3DDEVTYPE, D3DCAPS9* pCaps) override
	{
		if (!pCaps) return E_INVALIDARG;
		std::memset(pCaps, 0, sizeof(D3DCAPS9));
		pCaps->DeviceType = D3DDEVTYPE_HAL;
		pCaps->DevCaps = D3DDEVCAPS_HWTRANSFORMANDLIGHT;
		pCaps->MaxTextureWidth = 4096;
		pCaps->MaxTextureHeight = 4096;
		pCaps->MaxSimultaneousTextures = 8;
		pCaps->MaxTextureBlendStages = 8;
		pCaps->MaxActiveLights = 8;
		pCaps->VertexShaderVersion = D3DVS_VERSION(2, 0);
		pCaps->PixelShaderVersion = D3DPS_VERSION(2, 0);
		return S_OK;
	}
	HRESULT CreateDevice(UINT, D3DDEVTYPE, HWND hwnd, DWORD, D3DPRESENT_PARAMETERS* pp, IDirect3DDevice9** out) override
	{
		UINT w = (pp && pp->BackBufferWidth) ? pp->BackBufferWidth : 800;
		UINT h = (pp && pp->BackBufferHeight) ? pp->BackBufferHeight : 600;
		if (out) *out = new WgpuDevice(w, h, hwnd);
		return S_OK;
	}

private:
	std::atomic<ULONG> refs_{1};
};
} // namespace

namespace tm_wgpu
{
void request_screenshot(const char* path, int at_frame)
{
	g_screenshot_path = path ? path : "";
	g_screenshot_frame = at_frame;
}

#if defined(__EMSCRIPTEN__)
void async_init_browser(void (*on_ready)(bool ok))
{
	if (g_em_device && g_em_surface)
	{
		if (on_ready) on_ready(true);
		return;
	}
	g_em_on_ready = on_ready;
	WGPUInstanceDescriptor inst_desc = WGPU_INSTANCE_DESCRIPTOR_INIT;
	g_em_instance = wgpuCreateInstance(&inst_desc);
	if (!g_em_instance)
	{
		std::fprintf(stderr, "[tm_wgpu] browser wgpuCreateInstance failed\n");
		if (on_ready) on_ready(false);
		return;
	}

	WGPUEmscriptenSurfaceSourceCanvasHTMLSelector canvas = WGPU_EMSCRIPTEN_SURFACE_SOURCE_CANVAS_HTML_SELECTOR_INIT;
	canvas.selector = wgpu_str("#canvas");
	WGPUSurfaceDescriptor sdesc = WGPU_SURFACE_DESCRIPTOR_INIT;
	sdesc.nextInChain = &canvas.chain;
	g_em_surface = wgpuInstanceCreateSurface(g_em_instance, &sdesc);

	WGPURequestAdapterOptions aopts = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
	aopts.compatibleSurface = g_em_surface;
	aopts.powerPreference = WGPUPowerPreference_HighPerformance;
	WGPURequestAdapterCallbackInfo acb = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
	acb.mode = WGPUCallbackMode_AllowSpontaneous;
	acb.callback = [](WGPURequestAdapterStatus st, WGPUAdapter ad, WGPUStringView msg, void*, void*) {
		if (st != WGPURequestAdapterStatus_Success || !ad)
		{
			std::fprintf(stderr, "[tm_wgpu] browser adapter failed: %.*s\n",
			             static_cast<int>(msg.length), msg.data ? msg.data : "");
			if (g_em_on_ready) g_em_on_ready(false);
			return;
		}
		g_em_adapter = ad;
		WGPUDeviceDescriptor ddesc = WGPU_DEVICE_DESCRIPTOR_INIT;
		ddesc.label = wgpu_str("tm_wgpu_browser");
		ddesc.uncapturedErrorCallbackInfo.callback = [](WGPUDevice const*, WGPUErrorType type, WGPUStringView emsg, void*, void*) {
			std::fprintf(stderr, "[tm_wgpu] browser GPU error (%d): %.*s\n",
			             static_cast<int>(type), static_cast<int>(emsg.length), emsg.data ? emsg.data : "");
		};
		WGPURequestDeviceCallbackInfo dcb = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
		dcb.mode = WGPUCallbackMode_AllowSpontaneous;
		dcb.callback = [](WGPURequestDeviceStatus dst, WGPUDevice dev, WGPUStringView dmsg, void*, void*) {
			if (dst != WGPURequestDeviceStatus_Success || !dev)
			{
				std::fprintf(stderr, "[tm_wgpu] browser device failed: %.*s\n",
				             static_cast<int>(dmsg.length), dmsg.data ? dmsg.data : "");
				if (g_em_on_ready) g_em_on_ready(false);
				return;
			}
			g_em_device = dev;
			std::fprintf(stderr, "[tm_wgpu] browser WebGPU adapter+device ready\n");
			if (g_em_on_ready) g_em_on_ready(true);
		};
		wgpuAdapterRequestDevice(g_em_adapter, &ddesc, dcb);
	};
	wgpuInstanceRequestAdapter(g_em_instance, &aopts, acb);
}
#endif
} // namespace tm_wgpu

IDirect3D9* Direct3DCreate9(UINT)
{
	return new WgpuD3D9();
}

namespace
{
UINT next_pow2_u32(UINT v)
{
	if (v <= 1u)
		return 1u;
	UINT p = 1u;
	while (p < v && p < 4096u)
		p <<= 1u;
	return p;
}
} // namespace

HRESULT D3DXCreateTextureFromFileInMemoryEx(
	LPDIRECT3DDEVICE9 pDevice,
	LPCVOID pSrcData,
	UINT SrcDataSize,
	UINT Width,
	UINT Height,
	UINT MipLevels,
	DWORD Usage,
	D3DFORMAT Format,
	D3DPOOL Pool,
	DWORD Filter,
	DWORD,
	D3DCOLOR ColorKey,
	D3DXIMAGE_INFO* pSrcInfo,
	void*,
	LPDIRECT3DTEXTURE9* ppTexture)
{
	if (!pDevice || !ppTexture)
		return E_INVALIDARG;
	*ppTexture = nullptr;

	tm_tex::DecodedImage img;
	const bool decoded = (pSrcData && SrcDataSize >= 18) &&
	                     tm_tex::decode_image_memory(static_cast<const uint8_t*>(pSrcData), SrcDataSize, ColorKey, img);

	UINT final_w = decoded ? img.width : 1;
	UINT final_h = decoded ? img.height : 1;
	if (Width == D3DX_DEFAULT || Width == 0)
		final_w = next_pow2_u32(final_w);
	else if (Width != D3DX_DEFAULT_NONPOW2 && Width != D3DX_FROM_FILE)
		final_w = Width;

	if (Height == D3DX_DEFAULT || Height == 0)
		final_h = next_pow2_u32(final_h);
	else if (Height != D3DX_DEFAULT_NONPOW2 && Height != D3DX_FROM_FILE)
		final_h = Height;

	D3DFORMAT final_fmt = (Format == D3DFMT_UNKNOWN || Format == D3DFMT_DXT1 || Format == D3DFMT_DXT3 || Format == D3DFMT_DXT5)
	                          ? D3DFMT_A8R8G8B8
	                          : Format;

	if (pSrcInfo)
	{
		std::memset(pSrcInfo, 0, sizeof(*pSrcInfo));
		pSrcInfo->Width = decoded ? img.width : final_w;
		pSrcInfo->Height = decoded ? img.height : final_h;
		pSrcInfo->MipLevels = 1;
		pSrcInfo->Format = decoded ? img.orig_format : final_fmt;
		pSrcInfo->ResourceType = D3DRTYPE_TEXTURE;
	}

	IDirect3DTexture9* base_tex = nullptr;
	HRESULT hr = pDevice->CreateTexture(final_w, final_h, MipLevels, Usage, final_fmt, Pool, &base_tex, nullptr);
	if (FAILED(hr) || !base_tex)
		return hr;

	auto* wtex = static_cast<WgpuTexture*>(base_tex);
	if (decoded)
	{
		if (final_w == img.width && final_h == img.height)
		{
			wtex->set_rgba_and_upload(img.rgba.data(), final_w, final_h);
		}
		else if ((Filter & 0xFFFFu) == D3DX_FILTER_NONE)
		{
			// Exact D3DX9 semantics: D3DX_DEFAULT rounds NPOT up to power-of-two and
			// D3DX_FILTER_NONE copies the source unstretched at (0,0) with transparent-zero padding.
			std::vector<uint8_t> padded(static_cast<size_t>(final_w) * final_h * 4, 0);
			const uint32_t copy_w = std::min<uint32_t>(final_w, img.width);
			const uint32_t copy_h = std::min<uint32_t>(final_h, img.height);
			for (uint32_t y = 0; y < copy_h; ++y)
			{
				std::memcpy(&padded[static_cast<size_t>(y) * final_w * 4],
				            &img.rgba[static_cast<size_t>(y) * img.width * 4],
				            static_cast<size_t>(copy_w) * 4);
			}
			wtex->set_rgba_and_upload(padded.data(), final_w, final_h);
		}
		else
		{
			// Nearest/box resize when caller requested filtering across different dimensions
			std::vector<uint8_t> resized(static_cast<size_t>(final_w) * final_h * 4, 0);
			for (uint32_t y = 0; y < final_h; ++y)
			{
				uint32_t sy = (y * img.height) / final_h;
				for (uint32_t x = 0; x < final_w; ++x)
				{
					uint32_t sx = (x * img.width) / final_w;
					std::memcpy(&resized[(static_cast<size_t>(y) * final_w + x) * 4],
					            &img.rgba[(static_cast<size_t>(sy) * img.width + sx) * 4], 4);
				}
			}
			wtex->set_rgba_and_upload(resized.data(), final_w, final_h);
		}
	}

	*ppTexture = base_tex;
	return S_OK;
}

HRESULT D3DXSaveSurfaceToFileA(LPCSTR, D3DXIMAGE_FILEFORMAT, LPDIRECT3DSURFACE9, const void*, const RECT*)
{
	return S_OK;
}

#endif // defined(TM_BACKEND_WEBGPU)
