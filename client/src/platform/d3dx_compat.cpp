#include "platform/compat_inc/d3dx9.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstring>
#include <vector>

// ---------------------------------------------------------------------------
// D3DX9 Left-Handed Row-Vector Mathematics (1:1 with Microsoft D3DX9)
// ---------------------------------------------------------------------------

D3DXMATRIX* D3DXMatrixIdentity(D3DXMATRIX* pOut)
{
	std::memset(pOut->m, 0, sizeof(pOut->m));
	pOut->_11 = pOut->_22 = pOut->_33 = pOut->_44 = 1.0f;
	return pOut;
}

D3DXMATRIX* D3DXMatrixMultiply(D3DXMATRIX* pOut, const D3DXMATRIX* pM1, const D3DXMATRIX* pM2)
{
	D3DXMATRIX res{};
	for (int i = 0; i < 4; ++i)
	{
		for (int j = 0; j < 4; ++j)
		{
			res.m[i][j] = pM1->m[i][0] * pM2->m[0][j] +
			              pM1->m[i][1] * pM2->m[1][j] +
			              pM1->m[i][2] * pM2->m[2][j] +
			              pM1->m[i][3] * pM2->m[3][j];
		}
	}
	*pOut = res;
	return pOut;
}

D3DXMATRIX* D3DXMatrixMultiplyTranspose(D3DXMATRIX* pOut, const D3DXMATRIX* pM1, const D3DXMATRIX* pM2)
{
	D3DXMATRIX tmp;
	D3DXMatrixMultiply(&tmp, pM1, pM2);
	return D3DXMatrixTranspose(pOut, &tmp);
}

D3DXMATRIX* D3DXMatrixTransformation2D(D3DXMATRIX* pOut, const D3DXVECTOR2* pScalingCenter, float,
                                       const D3DXVECTOR2* pScaling, const D3DXVECTOR2* pRotationCenter,
                                       float Rotation, const D3DXVECTOR2* pTranslation)
{
	D3DXMatrixIdentity(pOut);
	D3DXMATRIX m;
	if (pScaling)
	{
		float cx = pScalingCenter ? pScalingCenter->x : 0.0f;
		float cy = pScalingCenter ? pScalingCenter->y : 0.0f;
		if (cx != 0.0f || cy != 0.0f) { D3DXMatrixTranslation(&m, -cx, -cy, 0.0f); *pOut *= m; }
		D3DXMatrixScaling(&m, pScaling->x, pScaling->y, 1.0f);
		*pOut *= m;
		if (cx != 0.0f || cy != 0.0f) { D3DXMatrixTranslation(&m, cx, cy, 0.0f); *pOut *= m; }
	}
	if (Rotation != 0.0f)
	{
		float rx = pRotationCenter ? pRotationCenter->x : 0.0f;
		float ry = pRotationCenter ? pRotationCenter->y : 0.0f;
		if (rx != 0.0f || ry != 0.0f) { D3DXMatrixTranslation(&m, -rx, -ry, 0.0f); *pOut *= m; }
		D3DXMatrixRotationZ(&m, Rotation);
		*pOut *= m;
		if (rx != 0.0f || ry != 0.0f) { D3DXMatrixTranslation(&m, rx, ry, 0.0f); *pOut *= m; }
	}
	if (pTranslation)
	{
		D3DXMatrixTranslation(&m, pTranslation->x, pTranslation->y, 0.0f);
		*pOut *= m;
	}
	return pOut;
}

D3DXCOLOR* D3DXColorModulate(D3DXCOLOR* pOut, const D3DXCOLOR* pC1, const D3DXCOLOR* pC2)
{
	pOut->r = pC1->r * pC2->r;
	pOut->g = pC1->g * pC2->g;
	pOut->b = pC1->b * pC2->b;
	pOut->a = pC1->a * pC2->a;
	return pOut;
}

D3DXMATRIX* D3DXMatrixTranspose(D3DXMATRIX* pOut, const D3DXMATRIX* pM)
{
	D3DXMATRIX res{};
	for (int i = 0; i < 4; ++i)
		for (int j = 0; j < 4; ++j)
			res.m[i][j] = pM->m[j][i];
	*pOut = res;
	return pOut;
}

D3DXMATRIX* D3DXMatrixInverse(D3DXMATRIX* pOut, float* pDeterminant, const D3DXMATRIX* pM)
{
	const float* m = &pM->_11;
	float inv[16];

	inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] +
	         m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
	inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] -
	         m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
	inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] +
	         m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
	inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] -
	          m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];

	inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] -
	         m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
	inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] +
	         m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
	inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] -
	         m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
	inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] +
	          m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];

	inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] +
	         m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
	inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] -
	         m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
	inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] +
	          m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
	inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] -
	          m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];

	inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] -
	         m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
	inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] +
	         m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
	inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] -
	          m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
	inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] +
	          m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];

	float det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
	if (pDeterminant)
		*pDeterminant = det;
	if (std::fabs(det) < 1e-20f)
		return nullptr;

	float invDet = 1.0f / det;
	float* out = &pOut->_11;
	for (int i = 0; i < 16; ++i)
		out[i] = inv[i] * invDet;
	return pOut;
}

D3DXMATRIX* D3DXMatrixTranslation(D3DXMATRIX* pOut, float x, float y, float z)
{
	D3DXMatrixIdentity(pOut);
	pOut->_41 = x;
	pOut->_42 = y;
	pOut->_43 = z;
	return pOut;
}

D3DXMATRIX* D3DXMatrixScaling(D3DXMATRIX* pOut, float sx, float sy, float sz)
{
	D3DXMatrixIdentity(pOut);
	pOut->_11 = sx;
	pOut->_22 = sy;
	pOut->_33 = sz;
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationX(D3DXMATRIX* pOut, float angle)
{
	D3DXMatrixIdentity(pOut);
	float c = std::cos(angle);
	float s = std::sin(angle);
	pOut->_22 = c;
	pOut->_23 = s;
	pOut->_32 = -s;
	pOut->_33 = c;
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationY(D3DXMATRIX* pOut, float angle)
{
	D3DXMatrixIdentity(pOut);
	float c = std::cos(angle);
	float s = std::sin(angle);
	pOut->_11 = c;
	pOut->_13 = -s;
	pOut->_31 = s;
	pOut->_33 = c;
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationZ(D3DXMATRIX* pOut, float angle)
{
	D3DXMatrixIdentity(pOut);
	float c = std::cos(angle);
	float s = std::sin(angle);
	pOut->_11 = c;
	pOut->_12 = s;
	pOut->_21 = -s;
	pOut->_22 = c;
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationAxis(D3DXMATRIX* pOut, const D3DXVECTOR3* pV, float angle)
{
	D3DXVECTOR3 v;
	D3DXVec3Normalize(&v, pV);
	float c = std::cos(angle);
	float s = std::sin(angle);
	float t = 1.0f - c;
	D3DXMatrixIdentity(pOut);
	pOut->_11 = t * v.x * v.x + c;
	pOut->_12 = t * v.x * v.y + s * v.z;
	pOut->_13 = t * v.x * v.z - s * v.y;
	pOut->_21 = t * v.x * v.y - s * v.z;
	pOut->_22 = t * v.y * v.y + c;
	pOut->_23 = t * v.y * v.z + s * v.x;
	pOut->_31 = t * v.x * v.z + s * v.y;
	pOut->_32 = t * v.y * v.z - s * v.x;
	pOut->_33 = t * v.z * v.z + c;
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationYawPitchRoll(D3DXMATRIX* pOut, float yaw, float pitch, float roll)
{
	// D3DX9 exact order: Rz(roll) * Rx(pitch) * Ry(yaw)
	D3DXMATRIX rz, rx, ry, tmp;
	D3DXMatrixRotationZ(&rz, roll);
	D3DXMatrixRotationX(&rx, pitch);
	D3DXMatrixRotationY(&ry, yaw);
	D3DXMatrixMultiply(&tmp, &rz, &rx);
	D3DXMatrixMultiply(pOut, &tmp, &ry);
	return pOut;
}

D3DXMATRIX* D3DXMatrixRotationQuaternion(D3DXMATRIX* pOut, const D3DXQUATERNION* pQ)
{
	const float x = pQ->x, y = pQ->y, z = pQ->z, w = pQ->w;
	D3DXMatrixIdentity(pOut);
	pOut->_11 = 1.0f - 2.0f * (y * y + z * z);
	pOut->_12 = 2.0f * (x * y + z * w);
	pOut->_13 = 2.0f * (x * z - y * w);
	pOut->_21 = 2.0f * (x * y - z * w);
	pOut->_22 = 1.0f - 2.0f * (x * x + z * z);
	pOut->_23 = 2.0f * (y * z + x * w);
	pOut->_31 = 2.0f * (x * z + y * w);
	pOut->_32 = 2.0f * (y * z - x * w);
	pOut->_33 = 1.0f - 2.0f * (x * x + y * y);
	return pOut;
}

D3DXMATRIX* D3DXMatrixLookAtLH(D3DXMATRIX* pOut, const D3DXVECTOR3* pEye, const D3DXVECTOR3* pAt, const D3DXVECTOR3* pUp)
{
	D3DXVECTOR3 zaxis = *pAt - *pEye;
	D3DXVec3Normalize(&zaxis, &zaxis);
	D3DXVECTOR3 xaxis;
	D3DXVec3Cross(&xaxis, pUp, &zaxis);
	D3DXVec3Normalize(&xaxis, &xaxis);
	D3DXVECTOR3 yaxis;
	D3DXVec3Cross(&yaxis, &zaxis, &xaxis);

	pOut->_11 = xaxis.x; pOut->_12 = yaxis.x; pOut->_13 = zaxis.x; pOut->_14 = 0.0f;
	pOut->_21 = xaxis.y; pOut->_22 = yaxis.y; pOut->_23 = zaxis.y; pOut->_24 = 0.0f;
	pOut->_31 = xaxis.z; pOut->_32 = yaxis.z; pOut->_33 = zaxis.z; pOut->_34 = 0.0f;
	pOut->_41 = -D3DXVec3Dot(&xaxis, pEye);
	pOut->_42 = -D3DXVec3Dot(&yaxis, pEye);
	pOut->_43 = -D3DXVec3Dot(&zaxis, pEye);
	pOut->_44 = 1.0f;
	return pOut;
}

D3DXMATRIX* D3DXMatrixPerspectiveFovLH(D3DXMATRIX* pOut, float fovy, float aspect, float zn, float zf)
{
	std::memset(pOut->m, 0, sizeof(pOut->m));
	float yScale = 1.0f / std::tan(fovy * 0.5f);
	float xScale = yScale / aspect;
	pOut->_11 = xScale;
	pOut->_22 = yScale;
	pOut->_33 = zf / (zf - zn);
	pOut->_34 = 1.0f;
	pOut->_43 = (-zn * zf) / (zf - zn);
	return pOut;
}

D3DXMATRIX* D3DXMatrixOrthoLH(D3DXMATRIX* pOut, float w, float h, float zn, float zf)
{
	std::memset(pOut->m, 0, sizeof(pOut->m));
	pOut->_11 = 2.0f / w;
	pOut->_22 = 2.0f / h;
	pOut->_33 = 1.0f / (zf - zn);
	pOut->_43 = -zn / (zf - zn);
	pOut->_44 = 1.0f;
	return pOut;
}

D3DXMATRIX* D3DXMatrixOrthoOffCenterLH(D3DXMATRIX* pOut, float l, float r, float b, float t, float zn, float zf)
{
	std::memset(pOut->m, 0, sizeof(pOut->m));
	pOut->_11 = 2.0f / (r - l);
	pOut->_22 = 2.0f / (t - b);
	pOut->_33 = 1.0f / (zf - zn);
	pOut->_41 = (l + r) / (l - r);
	pOut->_42 = (t + b) / (b - t);
	pOut->_43 = zn / (zn - zf);
	pOut->_44 = 1.0f;
	return pOut;
}

D3DXMATRIX* D3DXMatrixShadow(D3DXMATRIX* pOut, const D3DXVECTOR4* pLight, const D3DXPLANE* pPlane)
{
	float len = std::sqrt(pPlane->a * pPlane->a + pPlane->b * pPlane->b + pPlane->c * pPlane->c);
	D3DXPLANE p = (len > 1e-8f) ? D3DXPLANE(pPlane->a / len, pPlane->b / len, pPlane->c / len, pPlane->d / len) : *pPlane;
	float dot = p.a * pLight->x + p.b * pLight->y + p.c * pLight->z + p.d * pLight->w;
	pOut->_11 = dot - pLight->x * p.a; pOut->_12 = -pLight->y * p.a; pOut->_13 = -pLight->z * p.a; pOut->_14 = -pLight->w * p.a;
	pOut->_21 = -pLight->x * p.b; pOut->_22 = dot - pLight->y * p.b; pOut->_23 = -pLight->z * p.b; pOut->_24 = -pLight->w * p.b;
	pOut->_31 = -pLight->x * p.c; pOut->_32 = -pLight->y * p.c; pOut->_33 = dot - pLight->z * p.c; pOut->_34 = -pLight->w * p.c;
	pOut->_41 = -pLight->x * p.d; pOut->_42 = -pLight->y * p.d; pOut->_43 = -pLight->z * p.d; pOut->_44 = dot - pLight->w * p.d;
	return pOut;
}

float D3DXVec2Length(const D3DXVECTOR2* pV)
{
	return std::sqrt(pV->x * pV->x + pV->y * pV->y);
}

D3DXVECTOR2* D3DXVec2Normalize(D3DXVECTOR2* pOut, const D3DXVECTOR2* pV)
{
	float l = D3DXVec2Length(pV);
	if (l > 1e-8f) { pOut->x = pV->x / l; pOut->y = pV->y / l; }
	else { pOut->x = 0.0f; pOut->y = 0.0f; }
	return pOut;
}

float D3DXVec3Length(const D3DXVECTOR3* pV)
{
	return std::sqrt(pV->x * pV->x + pV->y * pV->y + pV->z * pV->z);
}

float D3DXVec3LengthSq(const D3DXVECTOR3* pV)
{
	return pV->x * pV->x + pV->y * pV->y + pV->z * pV->z;
}

float D3DXVec3Dot(const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2)
{
	return pV1->x * pV2->x + pV1->y * pV2->y + pV1->z * pV2->z;
}

D3DXVECTOR3* D3DXVec3Cross(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2)
{
	D3DXVECTOR3 res(
		pV1->y * pV2->z - pV1->z * pV2->y,
		pV1->z * pV2->x - pV1->x * pV2->z,
		pV1->x * pV2->y - pV1->y * pV2->x);
	*pOut = res;
	return pOut;
}

D3DXVECTOR3* D3DXVec3Normalize(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV)
{
	float l = D3DXVec3Length(pV);
	if (l > 1e-8f) { pOut->x = pV->x / l; pOut->y = pV->y / l; pOut->z = pV->z / l; }
	else { pOut->x = 0.0f; pOut->y = 0.0f; pOut->z = 0.0f; }
	return pOut;
}

D3DXVECTOR3* D3DXVec3Lerp(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2, float s)
{
	pOut->x = pV1->x + s * (pV2->x - pV1->x);
	pOut->y = pV1->y + s * (pV2->y - pV1->y);
	pOut->z = pV1->z + s * (pV2->z - pV1->z);
	return pOut;
}

D3DXVECTOR4* D3DXVec3Transform(D3DXVECTOR4* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM)
{
	D3DXVECTOR4 res(
		pV->x * pM->_11 + pV->y * pM->_21 + pV->z * pM->_31 + pM->_41,
		pV->x * pM->_12 + pV->y * pM->_22 + pV->z * pM->_32 + pM->_42,
		pV->x * pM->_13 + pV->y * pM->_23 + pV->z * pM->_33 + pM->_43,
		pV->x * pM->_14 + pV->y * pM->_24 + pV->z * pM->_34 + pM->_44);
	*pOut = res;
	return pOut;
}

D3DXVECTOR3* D3DXVec3TransformCoord(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM)
{
	float x = pV->x * pM->_11 + pV->y * pM->_21 + pV->z * pM->_31 + pM->_41;
	float y = pV->x * pM->_12 + pV->y * pM->_22 + pV->z * pM->_32 + pM->_42;
	float z = pV->x * pM->_13 + pV->y * pM->_23 + pV->z * pM->_33 + pM->_43;
	float w = pV->x * pM->_14 + pV->y * pM->_24 + pV->z * pM->_34 + pM->_44;
	if (std::fabs(w) > 1e-8f) { x /= w; y /= w; z /= w; }
	pOut->x = x; pOut->y = y; pOut->z = z;
	return pOut;
}

D3DXVECTOR3* D3DXVec3TransformNormal(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DXMATRIX* pM)
{
	float x = pV->x * pM->_11 + pV->y * pM->_21 + pV->z * pM->_31;
	float y = pV->x * pM->_12 + pV->y * pM->_22 + pV->z * pM->_32;
	float z = pV->x * pM->_13 + pV->y * pM->_23 + pV->z * pM->_33;
	pOut->x = x; pOut->y = y; pOut->z = z;
	return pOut;
}

D3DXVECTOR3* D3DXVec3Project(D3DXVECTOR3* pOut, const D3DXVECTOR3* pV, const D3DVIEWPORT9* pViewport,
                             const D3DXMATRIX* pProjection, const D3DXMATRIX* pView, const D3DXMATRIX* pWorld)
{
	D3DXMATRIX wv, wvp;
	D3DXMatrixMultiply(&wv, pWorld, pView);
	D3DXMatrixMultiply(&wvp, &wv, pProjection);
	D3DXVECTOR3 ndc;
	D3DXVec3TransformCoord(&ndc, pV, &wvp);
	pOut->x = static_cast<float>(pViewport->X) + (1.0f + ndc.x) * static_cast<float>(pViewport->Width) * 0.5f;
	pOut->y = static_cast<float>(pViewport->Y) + (1.0f - ndc.y) * static_cast<float>(pViewport->Height) * 0.5f;
	pOut->z = pViewport->MinZ + ndc.z * (pViewport->MaxZ - pViewport->MinZ);
	return pOut;
}

D3DXQUATERNION* D3DXQuaternionIdentity(D3DXQUATERNION* pOut)
{
	pOut->x = pOut->y = pOut->z = 0.0f;
	pOut->w = 1.0f;
	return pOut;
}

D3DXQUATERNION* D3DXQuaternionNormalize(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ)
{
	float l = std::sqrt(pQ->x * pQ->x + pQ->y * pQ->y + pQ->z * pQ->z + pQ->w * pQ->w);
	if (l > 1e-8f) { pOut->x = pQ->x / l; pOut->y = pQ->y / l; pOut->z = pQ->z / l; pOut->w = pQ->w / l; }
	else { D3DXQuaternionIdentity(pOut); }
	return pOut;
}

D3DXQUATERNION* D3DXQuaternionMultiply(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ1, const D3DXQUATERNION* pQ2)
{
	// D3DX9 quaternion multiplication order (matches row-vector matrix composition M1 * M2)
	D3DXQUATERNION r;
	r.x = pQ2->w * pQ1->x + pQ2->x * pQ1->w + pQ2->y * pQ1->z - pQ2->z * pQ1->y;
	r.y = pQ2->w * pQ1->y - pQ2->x * pQ1->z + pQ2->y * pQ1->w + pQ2->z * pQ1->x;
	r.z = pQ2->w * pQ1->z + pQ2->x * pQ1->y - pQ2->y * pQ1->x + pQ2->z * pQ1->w;
	r.w = pQ2->w * pQ1->w - pQ2->x * pQ1->x - pQ2->y * pQ1->y - pQ2->z * pQ1->z;
	*pOut = r;
	return pOut;
}

D3DXQUATERNION* D3DXQuaternionSlerp(D3DXQUATERNION* pOut, const D3DXQUATERNION* pQ1, const D3DXQUATERNION* pQ2, float t)
{
	float dot = pQ1->x * pQ2->x + pQ1->y * pQ2->y + pQ1->z * pQ2->z + pQ1->w * pQ2->w;
	D3DXQUATERNION q2 = *pQ2;
	if (dot < 0.0f)
	{
		dot = -dot;
		q2.x = -q2.x; q2.y = -q2.y; q2.z = -q2.z; q2.w = -q2.w;
	}
	float s1, s2;
	if (dot > 0.9995f)
	{
		s1 = 1.0f - t;
		s2 = t;
	}
	else
	{
		float theta = std::acos(std::min(1.0f, std::max(-1.0f, dot)));
		float sinTheta = std::sin(theta);
		s1 = std::sin((1.0f - t) * theta) / sinTheta;
		s2 = std::sin(t * theta) / sinTheta;
	}
	pOut->x = s1 * pQ1->x + s2 * q2.x;
	pOut->y = s1 * pQ1->y + s2 * q2.y;
	pOut->z = s1 * pQ1->z + s2 * q2.z;
	pOut->w = s1 * pQ1->w + s2 * q2.w;
	return D3DXQuaternionNormalize(pOut, pOut);
}

D3DXQUATERNION* D3DXQuaternionRotationMatrix(D3DXQUATERNION* pOut, const D3DXMATRIX* pM)
{
	float trace = pM->_11 + pM->_22 + pM->_33;
	if (trace > 0.0f)
	{
		float s = std::sqrt(trace + 1.0f) * 2.0f;
		pOut->w = 0.25f * s;
		pOut->x = (pM->_23 - pM->_32) / s;
		pOut->y = (pM->_31 - pM->_13) / s;
		pOut->z = (pM->_12 - pM->_21) / s;
	}
	else if (pM->_11 > pM->_22 && pM->_11 > pM->_33)
	{
		float s = std::sqrt(1.0f + pM->_11 - pM->_22 - pM->_33) * 2.0f;
		pOut->w = (pM->_23 - pM->_32) / s;
		pOut->x = 0.25f * s;
		pOut->y = (pM->_12 + pM->_21) / s;
		pOut->z = (pM->_31 + pM->_13) / s;
	}
	else if (pM->_22 > pM->_33)
	{
		float s = std::sqrt(1.0f + pM->_22 - pM->_11 - pM->_33) * 2.0f;
		pOut->w = (pM->_31 - pM->_13) / s;
		pOut->x = (pM->_12 + pM->_21) / s;
		pOut->y = 0.25f * s;
		pOut->z = (pM->_23 + pM->_32) / s;
	}
	else
	{
		float s = std::sqrt(1.0f + pM->_33 - pM->_11 - pM->_22) * 2.0f;
		pOut->w = (pM->_12 - pM->_21) / s;
		pOut->x = (pM->_31 + pM->_13) / s;
		pOut->y = (pM->_23 + pM->_32) / s;
		pOut->z = 0.25f * s;
	}
	return pOut;
}

D3DXQUATERNION* D3DXQuaternionRotationYawPitchRoll(D3DXQUATERNION* pOut, float yaw, float pitch, float roll)
{
	D3DXMATRIX mat;
	D3DXMatrixRotationYawPitchRoll(&mat, yaw, pitch, roll);
	return D3DXQuaternionRotationMatrix(pOut, &mat);
}

D3DXQUATERNION* D3DXQuaternionRotationAxis(D3DXQUATERNION* pOut, const D3DXVECTOR3* pV, float angle)
{
	D3DXVECTOR3 v;
	D3DXVec3Normalize(&v, pV);
	float half = angle * 0.5f;
	float s = std::sin(half);
	pOut->x = v.x * s;
	pOut->y = v.y * s;
	pOut->z = v.z * s;
	pOut->w = std::cos(half);
	return pOut;
}

D3DXPLANE* D3DXPlaneFromPointNormal(D3DXPLANE* pOut, const D3DXVECTOR3* pPoint, const D3DXVECTOR3* pNormal)
{
	pOut->a = pNormal->x;
	pOut->b = pNormal->y;
	pOut->c = pNormal->z;
	pOut->d = -D3DXVec3Dot(pPoint, pNormal);
	return pOut;
}

D3DXPLANE* D3DXPlaneFromPoints(D3DXPLANE* pOut, const D3DXVECTOR3* pV1, const D3DXVECTOR3* pV2, const D3DXVECTOR3* pV3)
{
	D3DXVECTOR3 e1 = *pV2 - *pV1;
	D3DXVECTOR3 e2 = *pV3 - *pV1;
	D3DXVECTOR3 n;
	D3DXVec3Cross(&n, &e1, &e2);
	D3DXVec3Normalize(&n, &n);
	return D3DXPlaneFromPointNormal(pOut, pV1, &n);
}

BOOL D3DXIntersectTri(const D3DXVECTOR3* p0, const D3DXVECTOR3* p1, const D3DXVECTOR3* p2,
                      const D3DXVECTOR3* pRayPos, const D3DXVECTOR3* pRayDir,
                      float* pU, float* pV, float* pDist)
{
	// Moller-Trumbore ray-triangle intersection (matches D3DXIntersectTri)
	D3DXVECTOR3 edge1 = *p1 - *p0;
	D3DXVECTOR3 edge2 = *p2 - *p0;
	D3DXVECTOR3 pvec;
	D3DXVec3Cross(&pvec, pRayDir, &edge2);
	float det = D3DXVec3Dot(&edge1, &pvec);

	D3DXVECTOR3 tvec;
	if (det > 0.0f)
	{
		tvec = *pRayPos - *p0;
	}
	else
	{
		tvec = *p0 - *pRayPos;
		det = -det;
	}
	if (det < 1e-8f)
		return FALSE;

	float u = D3DXVec3Dot(&tvec, &pvec);
	if (u < 0.0f || u > det)
		return FALSE;

	D3DXVECTOR3 qvec;
	D3DXVec3Cross(&qvec, &tvec, &edge1);
	float v = D3DXVec3Dot(pRayDir, &qvec);
	if (v < 0.0f || u + v > det)
		return FALSE;

	float t = D3DXVec3Dot(&edge2, &qvec);
	float invDet = 1.0f / det;
	t *= invDet;
	u *= invDet;
	v *= invDet;

	if (pU) *pU = u;
	if (pV) *pV = v;
	if (pDist) *pDist = t;
	return TRUE;
}

// ---------------------------------------------------------------------------
// ID3DXBuffer simple implementation
// ---------------------------------------------------------------------------
namespace
{
class SimpleD3DXBuffer final : public ID3DXBuffer
{
public:
	explicit SimpleD3DXBuffer(DWORD size) : data_(size, 0), refs_(1) {}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override
	{
		ULONG r = --refs_;
		if (r == 0)
			delete this;
		return r;
	}
	LPVOID GetBufferPointer() override { return data_.empty() ? nullptr : data_.data(); }
	DWORD GetBufferSize() override { return static_cast<DWORD>(data_.size()); }

private:
	std::vector<uint8_t> data_;
	std::atomic<ULONG> refs_;
};
} // namespace

HRESULT D3DXCreateBuffer(DWORD NumBytes, LPD3DXBUFFER* ppBuffer)
{
	if (!ppBuffer)
		return E_INVALIDARG;
	*ppBuffer = new SimpleD3DXBuffer(NumBytes);
	return S_OK;
}

HRESULT D3DXCreateTexture(LPDIRECT3DDEVICE9 pDevice, UINT Width, UINT Height, UINT MipLevels,
                          DWORD Usage, D3DFORMAT Format, D3DPOOL Pool, LPDIRECT3DTEXTURE9* ppTexture)
{
	if (!pDevice || !ppTexture)
		return E_INVALIDARG;
	return pDevice->CreateTexture(Width, Height, MipLevels, Usage, Format, Pool, ppTexture, nullptr);
}

namespace
{
struct SpriteVertex
{
	float x, y, z, rhw;
	D3DCOLOR color;
	float u, v;
};

class SimpleD3DXSprite final : public ID3DXSprite
{
public:
	explicit SimpleD3DXSprite(LPDIRECT3DDEVICE9 dev) : dev_(dev), refs_(1)
	{
		D3DXMatrixIdentity(&transform_);
	}
	ULONG AddRef() override { return ++refs_; }
	ULONG Release() override { ULONG r = --refs_; if (r == 0) delete this; return r; }
	HRESULT Begin(DWORD) override
	{
		D3DXMatrixIdentity(&transform_);
		return S_OK;
	}
	HRESULT SetTransform(const D3DXMATRIX* pTransform) override
	{
		if (pTransform) transform_ = *pTransform;
		return S_OK;
	}
	HRESULT Draw(LPDIRECT3DTEXTURE9 pTexture, const RECT* pSrcRect, const D3DXVECTOR3* pCenter,
	             const D3DXVECTOR3* pPosition, D3DCOLOR Color) override
	{
		if (!dev_ || !pTexture)
			return E_INVALIDARG;
		D3DSURFACE_DESC desc{};
		pTexture->GetLevelDesc(0, &desc);
		float tw = desc.Width ? static_cast<float>(desc.Width) : 1.0f;
		float th = desc.Height ? static_cast<float>(desc.Height) : 1.0f;
		float sx0 = pSrcRect ? static_cast<float>(pSrcRect->left) : 0.0f;
		float sy0 = pSrcRect ? static_cast<float>(pSrcRect->top) : 0.0f;
		float sx1 = pSrcRect ? static_cast<float>(pSrcRect->right) : tw;
		float sy1 = pSrcRect ? static_cast<float>(pSrcRect->bottom) : th;
		float w = sx1 - sx0;
		float h = sy1 - sy0;
		float cx = pCenter ? pCenter->x : 0.0f;
		float cy = pCenter ? pCenter->y : 0.0f;
		float px = pPosition ? pPosition->x : 0.0f;
		float py = pPosition ? pPosition->y : 0.0f;

		D3DXVECTOR3 corners[4] = {
		    {px - cx, py - cy, 0.0f},
		    {px - cx + w, py - cy, 0.0f},
		    {px - cx, py - cy + h, 0.0f},
		    {px - cx + w, py - cy + h, 0.0f}};
		float u0 = sx0 / tw, v0 = sy0 / th, u1 = sx1 / tw, v1 = sy1 / th;
		float uv[4][2] = {{u0, v0}, {u1, v0}, {u0, v1}, {u1, v1}};

		SpriteVertex verts[4];
		for (int i = 0; i < 4; ++i)
		{
			D3DXVECTOR3 tp;
			D3DXVec3TransformCoord(&tp, &corners[i], &transform_);
			verts[i] = {tp.x, tp.y, 0.0f, 1.0f, Color, uv[i][0], uv[i][1]};
		}

		dev_->SetTexture(0, pTexture);
		dev_->SetFVF(D3DFVF_XYZRHW | D3DFVF_DIFFUSE | D3DFVF_TEX1);
		return dev_->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, verts, sizeof(SpriteVertex));
	}
	HRESULT Draw(LPDIRECT3DTEXTURE9 pSrcTexture, const RECT* pSrcRect, const D3DXVECTOR2* pScaling,
	             const D3DXVECTOR2* pRotationCenter, float Rotation, const D3DXVECTOR2* pTranslation,
	             D3DCOLOR Color) override
	{
		D3DXMatrixTransformation2D(&transform_, nullptr, 0.0f, pScaling, pRotationCenter, Rotation, pTranslation);
		return Draw(pSrcTexture, pSrcRect, nullptr, nullptr, Color);
	}
	HRESULT End() override { return S_OK; }

private:
	LPDIRECT3DDEVICE9 dev_;
	D3DXMATRIX transform_;
	std::atomic<ULONG> refs_;
};
} // namespace

HRESULT D3DXCreateSprite(LPDIRECT3DDEVICE9 pDevice, LPD3DXSPRITE* ppSprite)
{
	if (!pDevice || !ppSprite)
		return E_INVALIDARG;
	*ppSprite = new SimpleD3DXSprite(pDevice);
	return S_OK;
}
