#pragma once

#if !defined(_WIN32) || defined(TM_BACKEND_WEBGPU)

#include "d3d9.h"

#include <cmath>
#include <cstdint>
#include <cstring>

#ifndef D3DX_PI
#define D3DX_PI 3.14159265358979323846f
#endif
#ifndef D3DXToRadian
#define D3DXToRadian(degree) ((degree) * (D3DX_PI / 180.0f))
#endif
#ifndef D3DXToDegree
#define D3DXToDegree(radian) ((radian) * (180.0f / D3DX_PI))
#endif

#define D3DX_DEFAULT ((UINT)-1)
#define D3DX_DEFAULT_NONPOW2 ((UINT)-2)
#define D3DX_FROM_FILE ((UINT)-3)
#define D3DX_FILTER_NONE 0x00000001u
#define D3DX_FILTER_POINT 0x00000002u
#define D3DX_FILTER_LINEAR 0x00000003u
#define D3DX_FILTER_TRIANGLE 0x00000004u
#define D3DX_FILTER_BOX 0x00000005u
#define D3DX_FILTER_DITHER 0x00080000u

enum D3DXIMAGE_FILEFORMAT
{
	D3DXIFF_BMP = 0,
	D3DXIFF_JPG = 1,
	D3DXIFF_TGA = 2,
	D3DXIFF_PNG = 3,
	D3DXIFF_DDS = 4,
	D3DXIFF_PPM = 5,
	D3DXIFF_DIB = 6
};

struct D3DXIMAGE_INFO
{
	UINT Width;
	UINT Height;
	UINT Depth;
	UINT MipLevels;
	D3DFORMAT Format;
	D3DRESOURCETYPE ResourceType;
	D3DXIMAGE_FILEFORMAT ImageFileFormat;
};

struct D3DXVECTOR2
{
	float x, y;
	D3DXVECTOR2() = default;
	D3DXVECTOR2(float fx, float fy) : x(fx), y(fy) {}
	D3DXVECTOR2 operator+(const D3DXVECTOR2& v) const { return {x + v.x, y + v.y}; }
	D3DXVECTOR2 operator-(const D3DXVECTOR2& v) const { return {x - v.x, y - v.y}; }
	D3DXVECTOR2 operator*(float f) const { return {x * f, y * f}; }
	D3DXVECTOR2 operator/(float f) const { return {x / f, y / f}; }
	D3DXVECTOR2& operator+=(const D3DXVECTOR2& v) { x += v.x; y += v.y; return *this; }
	D3DXVECTOR2& operator-=(const D3DXVECTOR2& v) { x -= v.x; y -= v.y; return *this; }
	D3DXVECTOR2& operator*=(float f) { x *= f; y *= f; return *this; }
	operator float*() { return &x; }
	operator const float*() const { return &x; }
};

struct D3DXVECTOR3 : public D3DVECTOR
{
	D3DXVECTOR3() = default;
	D3DXVECTOR3(const D3DVECTOR& v) { x = v.x; y = v.y; z = v.z; }
	D3DXVECTOR3(float fx, float fy, float fz) { x = fx; y = fy; z = fz; }
	D3DXVECTOR3(const float* pf) { x = pf[0]; y = pf[1]; z = pf[2]; }
	D3DXVECTOR3 operator+() const { return *this; }
	D3DXVECTOR3 operator-() const { return {-x, -y, -z}; }
	D3DXVECTOR3 operator+(const D3DXVECTOR3& v) const { return {x + v.x, y + v.y, z + v.z}; }
	D3DXVECTOR3 operator-(const D3DXVECTOR3& v) const { return {x - v.x, y - v.y, z - v.z}; }
	D3DXVECTOR3 operator*(float f) const { return {x * f, y * f, z * f}; }
	D3DXVECTOR3 operator/(float f) const { return {x / f, y / f, z / f}; }
	friend D3DXVECTOR3 operator*(float f, const D3DXVECTOR3& v) { return {f * v.x, f * v.y, f * v.z}; }
	D3DXVECTOR3& operator+=(const D3DXVECTOR3& v) { x += v.x; y += v.y; z += v.z; return *this; }
	D3DXVECTOR3& operator-=(const D3DXVECTOR3& v) { x -= v.x; y -= v.y; z -= v.z; return *this; }
	D3DXVECTOR3& operator*=(float f) { x *= f; y *= f; z *= f; return *this; }
	D3DXVECTOR3& operator/=(float f) { x /= f; y /= f; z /= f; return *this; }
	bool operator==(const D3DXVECTOR3& v) const { return x == v.x && y == v.y && z == v.z; }
	bool operator!=(const D3DXVECTOR3& v) const { return !(*this == v); }
	operator float*() { return &x; }
	operator const float*() const { return &x; }
};

struct D3DXVECTOR4
{
	float x, y, z, w;
	D3DXVECTOR4() = default;
	D3DXVECTOR4(float fx, float fy, float fz, float fw) : x(fx), y(fy), z(fz), w(fw) {}
	D3DXVECTOR4(const D3DXVECTOR3& v, float fw) : x(v.x), y(v.y), z(v.z), w(fw) {}
	D3DXVECTOR4 operator+(const D3DXVECTOR4& v) const { return {x + v.x, y + v.y, z + v.z, w + v.w}; }
	D3DXVECTOR4 operator-(const D3DXVECTOR4& v) const { return {x - v.x, y - v.y, z - v.z, w - v.w}; }
	D3DXVECTOR4 operator*(float f) const { return {x * f, y * f, z * f, w * f}; }
	operator float*() { return &x; }
	operator const float*() const { return &x; }
};

struct D3DXQUATERNION
{
	float x, y, z, w;
	D3DXQUATERNION() = default;
	D3DXQUATERNION(float fx, float fy, float fz, float fw) : x(fx), y(fy), z(fz), w(fw) {}
	operator float*() { return &x; }
	operator const float*() const { return &x; }
};

struct D3DXPLANE
{
	float a, b, c, d;
	D3DXPLANE() = default;
	D3DXPLANE(float fa, float fb, float fc, float fd) : a(fa), b(fb), c(fc), d(fd) {}
};

struct D3DXCOLOR
{
	float r, g, b, a;
	D3DXCOLOR() = default;
	D3DXCOLOR(DWORD dw)
	{
		const float f = 1.0f / 255.0f;
		r = f * static_cast<float>((dw >> 16) & 0xFFu);
		g = f * static_cast<float>((dw >> 8) & 0xFFu);
		b = f * static_cast<float>(dw & 0xFFu);
		a = f * static_cast<float>((dw >> 24) & 0xFFu);
	}
	D3DXCOLOR(float fr, float fg, float fb, float fa) : r(fr), g(fg), b(fb), a(fa) {}
	D3DXCOLOR(const D3DCOLORVALUE& c) : r(c.r), g(c.g), b(c.b), a(c.a) {}
	operator DWORD() const
	{
		auto clamp255 = [](float v) -> DWORD {
			if (v <= 0.0f) return 0u;
			if (v >= 1.0f) return 255u;
			return static_cast<DWORD>(v * 255.0f + 0.5f);
		};
		return D3DCOLOR_ARGB(clamp255(a), clamp255(r), clamp255(g), clamp255(b));
	}
	operator D3DCOLORVALUE() const { return {r, g, b, a}; }
	operator D3DCOLORVALUE*() { return reinterpret_cast<D3DCOLORVALUE*>(this); }
	operator const D3DCOLORVALUE*() const { return reinterpret_cast<const D3DCOLORVALUE*>(this); }
	D3DXCOLOR& operator+=(const D3DXCOLOR& c) { r += c.r; g += c.g; b += c.b; a += c.a; return *this; }
	D3DXCOLOR& operator+=(const D3DCOLORVALUE& c) { r += c.r; g += c.g; b += c.b; a += c.a; return *this; }
	D3DXCOLOR operator+(const D3DXCOLOR& c) const { return {r + c.r, g + c.g, b + c.b, a + c.a}; }
	D3DXCOLOR operator-(const D3DXCOLOR& c) const { return {r - c.r, g - c.g, b - c.b, a - c.a}; }
	D3DXCOLOR operator*(float f) const { return {r * f, g * f, b * f, a * f}; }
};

struct D3DXATTRIBUTERANGE
{
	DWORD AttribId;
	DWORD FaceStart;
	DWORD FaceCount;
	DWORD VertexStart;
	DWORD VertexCount;
};
typedef D3DXATTRIBUTERANGE* LPD3DXATTRIBUTERANGE;

#define D3DXSPRITE_ALPHABLEND (1u << 4)

struct D3DXMATRIX : public D3DMATRIX
{
	D3DXMATRIX() = default;
	D3DXMATRIX(const D3DMATRIX& mat) { std::memcpy(m, mat.m, sizeof(m)); }
	D3DXMATRIX(float f11, float f12, float f13, float f14,
	           float f21, float f22, float f23, float f24,
	           float f31, float f32, float f33, float f34,
	           float f41, float f42, float f43, float f44)
	{
		_11 = f11; _12 = f12; _13 = f13; _14 = f14;
		_21 = f21; _22 = f22; _23 = f23; _24 = f24;
		_31 = f31; _32 = f32; _33 = f33; _34 = f34;
		_41 = f41; _42 = f42; _43 = f43; _44 = f44;
	}
	float& operator()(UINT row, UINT col) { return m[row][col]; }
	float operator()(UINT row, UINT col) const { return m[row][col]; }
	operator float*() { return &_11; }
	operator const float*() const { return &_11; }
	D3DXMATRIX operator*(const D3DXMATRIX& rhs) const;
	D3DXMATRIX& operator*=(const D3DXMATRIX& rhs);
};
typedef D3DXMATRIX D3DXMATRIXA16;
typedef D3DXMATRIX* LPD3DXMATRIX;
typedef D3DXVECTOR2* LPD3DXVECTOR2;
typedef D3DXVECTOR3* LPD3DXVECTOR3;
typedef D3DXVECTOR4* LPD3DXVECTOR4;
typedef D3DXQUATERNION* LPD3DXQUATERNION;
typedef D3DXPLANE* LPD3DXPLANE;
typedef D3DXCOLOR* LPD3DXCOLOR;

// Math functions (implemented in platform/d3dx_compat.cpp)
D3DXMATRIX* D3DXMatrixIdentity(D3DXMATRIX* pOut);
D3DXMATRIX* D3DXMatrixMultiply(D3DXMATRIX* pOut, const D3DXMATRIX* pM1, const D3DXMATRIX* pM2);
D3DXMATRIX* D3DXMatrixMultiplyTranspose(D3DXMATRIX* pOut, const D3DXMATRIX* pM1, const D3DXMATRIX* pM2);
D3DXMATRIX* D3DXMatrixTransformation2D(D3DXMATRIX* pOut, const D3DXVECTOR2* pScalingCenter, float ScalingRotation,
                                       const D3DXVECTOR2* pScaling, const D3DXVECTOR2* pRotationCenter,
                                       float Rotation, const D3DXVECTOR2* pTranslation);
D3DXCOLOR* D3DXColorModulate(D3DXCOLOR* pOut, const D3DXCOLOR* pC1, const D3DXCOLOR* pC2);
D3DXMATRIX* D3DXMatrixTranspose(D3DXMATRIX* pOut, const D3DXMATRIX* pM);
D3DXMATRIX* D3DXMatrixInverse(D3DXMATRIX* pOut, float* pDeterminant, const D3DXMATRIX* pM);
D3DXMATRIX* D3DXMatrixTranslation(D3DXMATRIX* pOut, float x, float y, float z);
D3DXMATRIX* D3DXMatrixScaling(D3DXMATRIX* pOut, float sx, float sy, float sz);
D3DXMATRIX* D3DXMatrixRotationX(D3DXMATRIX* pOut, float angle);
D3DXMATRIX* D3DXMatrixRotationY(D3DXMATRIX* pOut, float angle);
D3DXMATRIX* D3DXMatrixRotationZ(D3DXMATRIX* pOut, float angle);
D3DXMATRIX* D3DXMatrixRotationAxis(D3DXMATRIX* pOut, const D3DXVECTOR3* pV, float angle);
D3DXMATRIX* D3DXMatrixRotationYawPitchRoll(D3DXMATRIX* pOut, float yaw, float pitch, float roll);
D3DXMATRIX* D3DXMatrixRotationQuaternion(D3DXMATRIX* pOut, const D3DXQUATERNION* pQ);
D3DXMATRIX* D3DXMatrixLookAtLH(D3DXMATRIX* pOut, const D3DXVECTOR3* pEye, const D3DXVECTOR3* pAt, const D3DXVECTOR3* pUp);
D3DXMATRIX* D3DXMatrixPerspectiveFovLH(D3DXMATRIX* pOut, float fovy, float aspect, float zn, float zf);
D3DXMATRIX* D3DXMatrixOrthoLH(D3DXMATRIX* pOut, float w, float h, float zn, float zf);
D3DXMATRIX* D3DXMatrixOrthoOffCenterLH(D3DXMATRIX* pOut, float l, float r, float b, float t, float zn, float zf);
D3DXMATRIX* D3DXMatrixShadow(D3DXMATRIX* pOut, const D3DXVECTOR4* pLight, const D3DXPLANE* pPlane);

float D3DXVec2Length(const D3DXVECTOR2* pV);
D3DXVECTOR2* D3DXVec2Normalize(D3DXVECTOR2* pOut, const D3DXVECTOR2* pV);
float D3DXVec3Length(const D3DXVECTOR3* pV);
float D3DXVec3LengthSq(const D3DXVECTOR3* pV);
float D3DXVec3Dot(const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2);
D3DXVECTOR3* D3DXVec3Cross(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2);
D3DXVECTOR3* D3DXVec3Normalize(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV);
D3DXVECTOR3* D3DXVec3Lerp(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2, float s);
D3DXVECTOR4* D3DXVec3Transform(D3DXVECTOR4* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM);
D3DXVECTOR3* D3DXVec3TransformCoord(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM);
D3DXVECTOR3* D3DXVec3TransformNormal(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM);
D3DXVECTOR3* D3DXVec3Project(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DVIEWPORT9* pViewport, const D3DXMATRIX* pProjection, const D3DXMATRIX* pView, const D3DXMATRIX* pWorld);

D3DXQUATERNION* D3DXQuaternionIdentity(D3DXQUATERNION* pOut);
D3DXQUATERNION* D3DXQuaternionNormalize(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ);
D3DXQUATERNION* D3DXQuaternionMultiply(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ1, const D3DXQUATERNION* pQ2);
D3DXQUATERNION* D3DXQuaternionSlerp(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ1, const D3DXQUATERNION* pQ2, float t);
D3DXQUATERNION* D3DXQuaternionRotationMatrix(D3DXQUATERNION* pOut, const D3DXMATRIX* pM);
D3DXQUATERNION* D3DXQuaternionRotationYawPitchRoll(D3DXQUATERNION* pOut, float yaw, float pitch, float roll);
D3DXQUATERNION* D3DXQuaternionRotationAxis(D3DXQUATERNION* pOut, const D3DXVECTOR3* pV, float angle);

D3DXPLANE* D3DXPlaneFromPointNormal(D3DXPLANE* pOut, const D3DXVECTOR3* pPoint, const D3DXVECTOR3* pNormal);
D3DXPLANE* D3DXPlaneFromPoints(D3DXPLANE* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2, const D3DXVECTOR3* pV3);

BOOL D3DXIntersectTri(const D3DXVECTOR3* p0, const D3DXVECTOR3* p1, const D3DXVECTOR3* p2,
                      const D3DXVECTOR3* pRayPos, const D3DXVECTOR3* pRayDir,
                      float* pU, float* pV, float* pDist);

inline D3DXMATRIX D3DXMATRIX::operator*(const D3DXMATRIX& rhs) const
{
	D3DXMATRIX out;
	D3DXMatrixMultiply(&out, this, &rhs);
	return out;
}
inline D3DXMATRIX& D3DXMATRIX::operator*=(const D3DXMATRIX& rhs)
{
	D3DXMATRIX tmp;
	D3DXMatrixMultiply(&tmp, this, &rhs);
	*this = tmp;
	return *this;
}

// D3DX Buffer / Sprite / Font / Texture helpers
struct ID3DXBuffer : public IUnknown
{
	virtual LPVOID GetBufferPointer() = 0;
	virtual DWORD GetBufferSize() = 0;
};
typedef ID3DXBuffer* LPD3DXBUFFER;

struct ID3DXSprite : public IUnknown
{
	virtual HRESULT Begin(DWORD Flags = 0) { (void)Flags; return S_OK; }
	virtual HRESULT SetTransform(const D3DXMATRIX* pTransform) { (void)pTransform; return S_OK; }
	virtual HRESULT Draw(LPDIRECT3DTEXTURE9 pTexture, const RECT* pSrcRect, const D3DXVECTOR3* pCenter, const D3DXVECTOR3* pPosition, D3DCOLOR Color) = 0;
	virtual HRESULT Draw(LPDIRECT3DTEXTURE9 pSrcTexture, const RECT* pSrcRect, const D3DXVECTOR2* pScaling, const D3DXVECTOR2* pRotationCenter, float Rotation, const D3DXVECTOR2* pTranslation, D3DCOLOR Color) = 0;
	virtual HRESULT End() { return S_OK; }
	virtual HRESULT OnLostDevice() { return S_OK; }
	virtual HRESULT OnResetDevice() { return S_OK; }
};
typedef ID3DXSprite* LPD3DXSPRITE;

HRESULT D3DXCreateSprite(LPDIRECT3DDEVICE9 pDevice, LPD3DXSPRITE* ppSprite);

struct ID3DXFont : public IUnknown
{
	virtual HRESULT OnLostDevice() { return S_OK; }
	virtual HRESULT OnResetDevice() { return S_OK; }
	virtual INT DrawTextA(LPD3DXSPRITE, LPCSTR, INT, LPRECT, DWORD, D3DCOLOR) { return 0; }
};
typedef ID3DXFont* LPD3DXFONT;

HRESULT D3DXCreateBuffer(DWORD NumBytes, LPD3DXBUFFER* ppBuffer);
HRESULT D3DXCreateTexture(LPDIRECT3DDEVICE9 pDevice, UINT Width, UINT Height, UINT MipLevels,
                          DWORD Usage, D3DFORMAT Format, D3DPOOL Pool, LPDIRECT3DTEXTURE9* ppTexture);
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
	DWORD MipFilter,
	D3DCOLOR ColorKey,
	D3DXIMAGE_INFO* pSrcInfo,
	void* pPalette,
	LPDIRECT3DTEXTURE9* ppTexture);
HRESULT D3DXSaveSurfaceToFileA(LPCSTR pDestFile, D3DXIMAGE_FILEFORMAT DestFormat,
                               LPDIRECT3DSURFACE9 pSrcSurface, const void* pSrcPalette, const RECT* pSrcRect);
#define D3DXSaveSurfaceToFile D3DXSaveSurfaceToFileA

#endif // !defined(_WIN32) || defined(TM_BACKEND_WEBGPU)
