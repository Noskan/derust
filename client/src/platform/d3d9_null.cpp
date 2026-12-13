#if !defined(_WIN32) && !defined(TM_BACKEND_WEBGPU)

#include "platform/compat_inc/d3dx9.h"

#include <atomic>
#include <cstring>
#include <vector>

// Marco 1 null-GPU implementation of the D3D9 subset so the full 104k-line C++
// client links, boots, loads tables/UI/meshes, opens SDL2, and connects live to TMSrv.
// Replaced by platform/d3d9_wgpu/ in Marco 2.

namespace
{
class NullSurface final : public IDirect3DSurface9
{
public:
	NullSurface(UINT w, UINT h, D3DFORMAT fmt)
	    : desc_{fmt, D3DRTYPE_SURFACE, 0, D3DPOOL_MANAGED, D3DMULTISAMPLE_NONE, 0, w ? w : 1, h ? h : 1},
	      buf_(static_cast<size_t>(desc_.Width) * desc_.Height * 4, 0),
	      refs_(1)
	{
	}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT GetDesc(D3DSURFACE_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }
	HRESULT LockRect(D3DLOCKED_RECT* pLockedRect, const RECT*, DWORD) override
	{
		if (pLockedRect)
		{
			pLockedRect->Pitch = static_cast<INT>(desc_.Width * 4);
			pLockedRect->pBits = buf_.data();
		}
		return S_OK;
	}
	HRESULT UnlockRect() override { return S_OK; }

private:
	D3DSURFACE_DESC desc_;
	std::vector<uint8_t> buf_;
	std::atomic<ULONG> refs_;
};

class NullTexture final : public IDirect3DTexture9
{
public:
	NullTexture(UINT w, UINT h, D3DFORMAT fmt)
	    : desc_{fmt, D3DRTYPE_TEXTURE, 0, D3DPOOL_MANAGED, D3DMULTISAMPLE_NONE, 0, w ? w : 64, h ? h : 64},
	      buf_(static_cast<size_t>(desc_.Width) * desc_.Height * 4, 0),
	      refs_(1)
	{
	}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	DWORD GetLevelCount() override { return 1; }
	HRESULT GetLevelDesc(UINT, D3DSURFACE_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }
	HRESULT GetSurfaceLevel(UINT, IDirect3DSurface9** pp) override
	{
		if (pp) *pp = new NullSurface(desc_.Width, desc_.Height, desc_.Format);
		return S_OK;
	}
	HRESULT LockRect(UINT, D3DLOCKED_RECT* pLockedRect, const RECT*, DWORD) override
	{
		if (pLockedRect)
		{
			UINT bpp = (desc_.Format == D3DFMT_A4R4G4B4 || desc_.Format == D3DFMT_R5G6B5 || desc_.Format == D3DFMT_A1R5G5B5) ? 2 : 4;
			pLockedRect->Pitch = static_cast<INT>(desc_.Width * bpp);
			pLockedRect->pBits = buf_.data();
		}
		return S_OK;
	}
	HRESULT UnlockRect(UINT) override { return S_OK; }

private:
	D3DSURFACE_DESC desc_;
	std::vector<uint8_t> buf_;
	std::atomic<ULONG> refs_;
};

class NullVertexBuffer final : public IDirect3DVertexBuffer9
{
public:
	NullVertexBuffer(UINT len, DWORD fvf) : desc_{D3DFMT_UNKNOWN, D3DRTYPE_VERTEXBUFFER, 0, D3DPOOL_MANAGED, len, fvf}, buf_(len ? len : 64, 0), refs_(1) {}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT Lock(UINT off, UINT, void** pp, DWORD) override { if (pp) *pp = buf_.data() + (off < buf_.size() ? off : 0); return S_OK; }
	HRESULT Unlock() override { return S_OK; }
	HRESULT GetDesc(D3DVERTEXBUFFER_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }

private:
	D3DVERTEXBUFFER_DESC desc_;
	std::vector<uint8_t> buf_;
	std::atomic<ULONG> refs_;
};

class NullIndexBuffer final : public IDirect3DIndexBuffer9
{
public:
	NullIndexBuffer(UINT len, D3DFORMAT fmt) : desc_{fmt, D3DRTYPE_INDEXBUFFER, 0, D3DPOOL_MANAGED, len}, buf_(len ? len : 64, 0), refs_(1) {}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT Lock(UINT off, UINT, void** pp, DWORD) override { if (pp) *pp = buf_.data() + (off < buf_.size() ? off : 0); return S_OK; }
	HRESULT Unlock() override { return S_OK; }
	HRESULT GetDesc(D3DINDEXBUFFER_DESC* pDesc) override { if (pDesc) *pDesc = desc_; return S_OK; }

private:
	D3DINDEXBUFFER_DESC desc_;
	std::vector<uint8_t> buf_;
	std::atomic<ULONG> refs_;
};

class NullVertexDecl final : public IDirect3DVertexDeclaration9
{
public:
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
private:
	std::atomic<ULONG> refs_{1};
};

class NullVertexShader final : public IDirect3DVertexShader9
{
public:
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
private:
	std::atomic<ULONG> refs_{1};
};

class NullPixelShader final : public IDirect3DPixelShader9
{
public:
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
private:
	std::atomic<ULONG> refs_{1};
};

class NullDevice final : public IDirect3DDevice9
{
public:
	NullDevice(UINT w, UINT h) : w_(w ? w : 800), h_(h ? h : 600), refs_(1)
	{
		D3DXMatrixIdentity(&world_);
		D3DXMatrixIdentity(&view_);
		D3DXMatrixIdentity(&proj_);
		vp_ = {0, 0, w_, h_, 0.0f, 1.0f};
	}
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
		}
		return S_OK;
	}
	HRESULT Present(const RECT*, const RECT*, HWND, const void*) override { return S_OK; }
	HRESULT GetBackBuffer(UINT, UINT, D3DBACKBUFFER_TYPE, IDirect3DSurface9** pp) override
	{
		if (pp) *pp = new NullSurface(w_, h_, D3DFMT_A8R8G8B8);
		return S_OK;
	}
	void SetGammaRamp(UINT, DWORD, const D3DGAMMARAMP*) override {}
	void GetGammaRamp(UINT, D3DGAMMARAMP* pRamp) override { if (pRamp) std::memset(pRamp, 0, sizeof(*pRamp)); }
	HRESULT CreateTexture(UINT w, UINT h, UINT, DWORD, D3DFORMAT fmt, D3DPOOL, IDirect3DTexture9** pp, HANDLE*) override
	{
		if (pp) *pp = new NullTexture(w, h, fmt);
		return S_OK;
	}
	HRESULT CreateVertexBuffer(UINT len, DWORD, DWORD fvf, D3DPOOL, IDirect3DVertexBuffer9** pp, HANDLE*) override
	{
		if (pp) *pp = new NullVertexBuffer(len, fvf);
		return S_OK;
	}
	HRESULT CreateIndexBuffer(UINT len, DWORD, D3DFORMAT fmt, D3DPOOL, IDirect3DIndexBuffer9** pp, HANDLE*) override
	{
		if (pp) *pp = new NullIndexBuffer(len, fmt);
		return S_OK;
	}
	HRESULT CreateDepthStencilSurface(UINT w, UINT h, D3DFORMAT fmt, D3DMULTISAMPLE_TYPE, DWORD, BOOL, IDirect3DSurface9** pp, HANDLE*) override
	{
		if (pp) *pp = new NullSurface(w, h, fmt);
		return S_OK;
	}
	HRESULT CreateRenderTarget(UINT w, UINT h, D3DFORMAT fmt, D3DMULTISAMPLE_TYPE, DWORD, BOOL, IDirect3DSurface9** pp, HANDLE*) override
	{
		if (pp) *pp = new NullSurface(w, h, fmt);
		return S_OK;
	}
	HRESULT ColorFill(IDirect3DSurface9*, const RECT*, D3DCOLOR) override { return S_OK; }
	HRESULT SetRenderTarget(DWORD, IDirect3DSurface9*) override { return S_OK; }
	HRESULT GetRenderTarget(DWORD, IDirect3DSurface9** pp) override { if (pp) *pp = new NullSurface(w_, h_, D3DFMT_A8R8G8B8); return S_OK; }
	HRESULT SetDepthStencilSurface(IDirect3DSurface9*) override { return S_OK; }
	HRESULT GetDepthStencilSurface(IDirect3DSurface9** pp) override { if (pp) *pp = new NullSurface(w_, h_, D3DFMT_D24S8); return S_OK; }
	HRESULT BeginScene() override { return S_OK; }
	HRESULT EndScene() override { return S_OK; }
	HRESULT Clear(DWORD, const void*, DWORD, D3DCOLOR, float, DWORD) override { return S_OK; }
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
	HRESULT SetViewport(const D3DVIEWPORT9* vp) override { if (vp) vp_ = *vp; return S_OK; }
	HRESULT GetViewport(D3DVIEWPORT9* vp) override { if (vp) *vp = vp_; return S_OK; }
	HRESULT SetMaterial(const D3DMATERIAL9* m) override { if (m) mat_ = *m; return S_OK; }
	HRESULT GetMaterial(D3DMATERIAL9* m) override { if (m) *m = mat_; return S_OK; }
	HRESULT SetLight(DWORD i, const D3DLIGHT9* l) override { if (i < 8 && l) lights_[i] = *l; return S_OK; }
	HRESULT GetLight(DWORD i, D3DLIGHT9* l) override { if (i < 8 && l) *l = lights_[i]; return S_OK; }
	HRESULT LightEnable(DWORD, BOOL) override { return S_OK; }
	HRESULT SetRenderState(D3DRENDERSTATETYPE s, DWORD v) override { if (s < 256) rs_[s] = v; return S_OK; }
	HRESULT GetRenderState(D3DRENDERSTATETYPE s, DWORD* v) override { if (v) *v = (s < 256) ? rs_[s] : 0; return S_OK; }
	HRESULT SetTexture(DWORD, IDirect3DBaseTexture9*) override { return S_OK; }
	HRESULT GetTexture(DWORD, IDirect3DBaseTexture9** pp) override { if (pp) *pp = nullptr; return S_OK; }
	HRESULT SetTextureStageState(DWORD, D3DTEXTURESTAGESTATETYPE, DWORD) override { return S_OK; }
	HRESULT GetTextureStageState(DWORD, D3DTEXTURESTAGESTATETYPE, DWORD* v) override { if (v) *v = 0; return S_OK; }
	HRESULT SetSamplerState(DWORD, D3DSAMPLERSTATETYPE, DWORD) override { return S_OK; }
	HRESULT GetSamplerState(DWORD, D3DSAMPLERSTATETYPE, DWORD* v) override { if (v) *v = 0; return S_OK; }
	HRESULT SetScissorRect(const RECT*) override { return S_OK; }
	HRESULT DrawPrimitive(D3DPRIMITIVETYPE, UINT, UINT) override { return S_OK; }
	HRESULT DrawIndexedPrimitive(D3DPRIMITIVETYPE, INT, UINT, UINT, UINT, UINT) override { return S_OK; }
	HRESULT DrawPrimitiveUP(D3DPRIMITIVETYPE, UINT, const void*, UINT) override { return S_OK; }
	HRESULT DrawIndexedPrimitiveUP(D3DPRIMITIVETYPE, UINT, UINT, UINT, const void*, D3DFORMAT, const void*, UINT) override { return S_OK; }
	HRESULT CreateVertexDeclaration(const D3DVERTEXELEMENT9*, IDirect3DVertexDeclaration9** pp) override { if (pp) *pp = new NullVertexDecl(); return S_OK; }
	HRESULT SetVertexDeclaration(IDirect3DVertexDeclaration9*) override { return S_OK; }
	HRESULT GetVertexDeclaration(IDirect3DVertexDeclaration9** pp) override { if (pp) *pp = nullptr; return S_OK; }
	HRESULT SetFVF(DWORD) override { return S_OK; }
	HRESULT GetFVF(DWORD* p) override { if (p) *p = 0; return S_OK; }
	HRESULT CreateVertexShader(const DWORD*, IDirect3DVertexShader9** pp) override { if (pp) *pp = new NullVertexShader(); return S_OK; }
	HRESULT SetVertexShader(IDirect3DVertexShader9*) override { return S_OK; }
	HRESULT GetVertexShader(IDirect3DVertexShader9** pp) override { if (pp) *pp = nullptr; return S_OK; }
	HRESULT SetVertexShaderConstantF(UINT, const float*, UINT) override { return S_OK; }
	HRESULT SetStreamSource(UINT, IDirect3DVertexBuffer9*, UINT, UINT) override { return S_OK; }
	HRESULT SetIndices(IDirect3DIndexBuffer9*) override { return S_OK; }
	HRESULT CreatePixelShader(const DWORD*, IDirect3DPixelShader9** pp) override { if (pp) *pp = new NullPixelShader(); return S_OK; }
	HRESULT SetPixelShader(IDirect3DPixelShader9*) override { return S_OK; }
	HRESULT SetPixelShaderConstantF(UINT, const float*, UINT) override { return S_OK; }
	HRESULT SetSoftwareVertexProcessing(BOOL) override { return S_OK; }
	HRESULT GetRenderTargetData(IDirect3DSurface9*, IDirect3DSurface9*) override { return S_OK; }
	HRESULT CreateOffscreenPlainSurface(UINT w, UINT h, D3DFORMAT fmt, D3DPOOL, IDirect3DSurface9** pp, HANDLE*) override { if (pp) *pp = new NullSurface(w, h, fmt); return S_OK; }
	HRESULT StretchRect(IDirect3DSurface9*, const RECT*, IDirect3DSurface9*, const RECT*, D3DTEXTUREFILTERTYPE) override { return S_OK; }

private:
	UINT w_, h_;
	D3DXMATRIX world_{}, view_{}, proj_{};
	D3DVIEWPORT9 vp_{};
	D3DMATERIAL9 mat_{};
	D3DLIGHT9 lights_[8]{};
	DWORD rs_[256]{};
	std::atomic<ULONG> refs_;
};

class NullD3D9 final : public IDirect3D9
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
			std::snprintf(pId->Driver, sizeof(pId->Driver), "derust-null");
			std::snprintf(pId->Description, sizeof(pId->Description), "Derust Null/WebGPU Adapter");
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
		NullDevice tmp(800, 600);
		return tmp.GetDeviceCaps(pCaps);
	}
	HRESULT CreateDevice(UINT, D3DDEVTYPE, HWND, DWORD, D3DPRESENT_PARAMETERS* pp, IDirect3DDevice9** out) override
	{
		UINT w = (pp && pp->BackBufferWidth) ? pp->BackBufferWidth : 800;
		UINT h = (pp && pp->BackBufferHeight) ? pp->BackBufferHeight : 600;
		if (out) *out = new NullDevice(w, h);
		return S_OK;
	}

private:
	std::atomic<ULONG> refs_{1};
};
} // namespace

IDirect3D9* Direct3DCreate9(UINT)
{
	return new NullD3D9();
}

HRESULT D3DXCreateTextureFromFileInMemoryEx(
	LPDIRECT3DDEVICE9 pDevice,
	LPCVOID,
	UINT,
	UINT Width,
	UINT Height,
	UINT MipLevels,
	DWORD Usage,
	D3DFORMAT Format,
	D3DPOOL Pool,
	DWORD,
	DWORD,
	D3DCOLOR,
	D3DXIMAGE_INFO* pSrcInfo,
	void*,
	LPDIRECT3DTEXTURE9* ppTexture)
{
	UINT w = (Width == D3DX_DEFAULT || Width == D3DX_DEFAULT_NONPOW2 || Width == 0) ? 256 : Width;
	UINT h = (Height == D3DX_DEFAULT || Height == D3DX_DEFAULT_NONPOW2 || Height == 0) ? 256 : Height;
	if (pSrcInfo)
	{
		std::memset(pSrcInfo, 0, sizeof(*pSrcInfo));
		pSrcInfo->Width = w;
		pSrcInfo->Height = h;
		pSrcInfo->MipLevels = 1;
		pSrcInfo->Format = (Format == D3DFMT_UNKNOWN) ? D3DFMT_A8R8G8B8 : Format;
		pSrcInfo->ResourceType = D3DRTYPE_TEXTURE;
	}
	return pDevice->CreateTexture(w, h, MipLevels, Usage, Format, Pool, ppTexture, nullptr);
}

HRESULT D3DXSaveSurfaceToFileA(LPCSTR, D3DXIMAGE_FILEFORMAT, LPDIRECT3DSURFACE9, const void*, const RECT*)
{
	return S_OK;
}

#endif // !defined(_WIN32) && !defined(TM_BACKEND_WEBGPU)
