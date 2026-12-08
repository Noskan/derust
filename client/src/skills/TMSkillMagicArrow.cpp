#include "core/pch.h"
#include "skills/TMSkillMagicArrow.h"
#include "scene/TMObject.h"
#include "effects/TMEffectBillBoard.h"
#include "skills/TMSkillExplosion2.h"
#include "skills/TMSkillFire.h"
#include "core/TMGlobal.h"
#include "entities/TMShade.h"
#include "effects/TMEffectMesh.h"
#include "effects/tmclient_vfx_ffi.h"

TMSkillMagicArrow::TMSkillMagicArrow(TMVector3 vecStart, TMVector3 vecTarget, int nType, TMObject* pOwner)
	: TMEffect()
{
	m_vecStartPos = TMVector3{};
	m_vecTargetPos = TMVector3{};

	m_vecStartPos = vecStart;
	m_vecPosition = vecStart;
	m_vecTargetPos = vecTarget;

	m_nType = nType;
	m_dwStartTime = g_pTimerManager->GetServerTime();
	m_fRotAngle = 0.0f;
	m_fProgress = 0.0f;

	const float startArr[3]{ vecStart.x, vecStart.y, vecStart.z };
	const float targetArr[3]{ vecTarget.x, vecTarget.y, vecTarget.z };
	TmVfxMagicArrowConfig cfg{};
	tmclient_vfx_init_magic_arrow(startArr, targetArr, m_nType, &cfg);

	m_fAngle = cfg.initial_angle;
	m_dwColor = cfg.color;
	m_dwColor2 = cfg.color2;
	m_dwLifeTime = cfg.life_time;

	if (cfg.spawn_lightmap_and_sound)
	{
		m_pLightMap = new TMShade(4, 7, 1.0f);

		if (m_pLightMap)
		{
			m_pLightMap->SetColor(m_dwColor2);
			m_pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
		}

		if (g_pSoundManager && g_pSoundManager->GetSoundData(cfg.sound_index))
			g_pSoundManager->GetSoundData(cfg.sound_index)->Play(0, 0);
	}

	m_pEffectMesh = new TMEffectMesh(cfg.mesh_index, m_dwColor, m_fAngle, 1);
	if (m_pEffectMesh)
	{
		m_pEffectMesh->m_fScaleH = cfg.scale;
		m_pEffectMesh->m_fScaleV = cfg.scale;

		if (cfg.default_alpha_no_scroll)
		{
			m_pEffectMesh->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
			m_pEffectMesh->m_cUScroll = 0;
		}
	}

	m_pOwner = pOwner;
}

TMSkillMagicArrow::~TMSkillMagicArrow()
{
	SAFE_DELETE(m_pLightMap);
	SAFE_DELETE(m_pEffectMesh);

	if (g_bHideEffect != 1)
	{
		if (!m_nType)
		{
			auto pEffect = new TMEffectBillBoard(71, 888u, 1.5f, 1.5f, 1.5f, 0.0f, 8, 111);

			if (pEffect)
			{
				pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				pEffect->m_nFade = 0;
				pEffect->m_vecPosition = m_vecTargetPos;
				pEffect->m_vecPosition.y = pEffect->m_vecPosition.y - 0.5f;

				g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
			}

			auto pLightMap = new TMShade(4, 7, 1.0f);
			if (pLightMap)
			{
				pLightMap->SetColor(m_dwColor2);
				pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
				pLightMap->SetPosition({ m_vecTargetPos.x, m_vecTargetPos.z });
				pLightMap->m_dwLifeTime = 1500;

				g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
			}
		}
		else if (m_nType == 1)
		{
			auto dwColor = 0x44444444;
			auto pExplosion = new TMSkillExplosion2(m_vecTargetPos, 0, 1.0f, 180, dwColor);

			if (pExplosion)
				g_pCurrentScene->m_pEffectContainer->AddChild(pExplosion);
		}
		else if (m_nType == 2)
		{
			auto pChild = new TMSkillExplosion2(m_vecTargetPos, 2, 1.0f, 180, 0x4488);

			if(pChild)
				g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
		}

		if (m_nType != 3 && m_nType != 4 && g_pSoundManager && g_pSoundManager->GetSoundData(154))
			g_pSoundManager->GetSoundData(154)->Play(0, 0);
	}
}

int TMSkillMagicArrow::Render()
{
	if (!m_pEffectMesh)
		return 0;

	if (m_fProgress < 0.05f)
		return 1;

	if (m_bVisible == 1)
	{
		m_pEffectMesh->Render();

		if (m_pLightMap)
			m_pLightMap->RenderUnder();
	}

	return 1;
}

int TMSkillMagicArrow::IsVisible()
{
	m_fRadius = 1.0f;

	return TMEffect::IsVisible();
}

int TMSkillMagicArrow::FrameMove(unsigned int dwServerTime)
{
	if (!m_pEffectMesh)
		return 0;

	if (!IsVisible())
		return 0;

	dwServerTime = g_pTimerManager->GetServerTime();

	TmVfxMagicArrowStepInput stepIn{};
	stepIn.server_time = dwServerTime;
	stepIn.start_time = m_dwStartTime;
	stepIn.life_time = m_dwLifeTime;
	stepIn.skill_type = m_nType;
	stepIn.has_owner = m_pOwner ? 1 : 0;
	stepIn.start_pos[0] = m_vecStartPos.x;
	stepIn.start_pos[1] = m_vecStartPos.y;
	stepIn.start_pos[2] = m_vecStartPos.z;
	stepIn.target_pos[0] = m_vecTargetPos.x;
	stepIn.target_pos[1] = m_vecTargetPos.y;
	stepIn.target_pos[2] = m_vecTargetPos.z;
	if (m_pOwner)
	{
		stepIn.owner_xy[0] = m_pOwner->m_vecPosition.x;
		stepIn.owner_xy[1] = m_pOwner->m_vecPosition.y;
		stepIn.owner_height = m_pOwner->m_fHeight;
	}

	TmVfxMagicArrowStepOutput stepOut{};
	tmclient_vfx_step_magic_arrow(&stepIn, &stepOut);

	m_pEffectMesh->m_nTextureIndex = stepOut.texture_index;
	m_fProgress = stepOut.progress;
	if (stepOut.detach_owner)
		m_pOwner = nullptr;

	m_vecTargetPos = TMVector3{ stepOut.target_pos[0], stepOut.target_pos[1], stepOut.target_pos[2] };
	m_fAngle = stepOut.angle;

	if (!stepOut.expired)
	{
		m_vecPosition = TMVector3{ stepOut.pos[0], stepOut.pos[1], stepOut.pos[2] };

		if (m_pLightMap)
			m_pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });

		static unsigned int dwOldTime_0 = 0;
		if (dwServerTime - dwOldTime_0 > 30u)
		{
			if (!m_nType)
			{
				for (int i = 0; i < 3; ++i)
				{
					int nRand = rand() % 5;
					float fRand = static_cast<float>(nRand);

					auto pBill = new TMEffectBillBoard(0, 1000u, fRand * 0.2f + 0.30f, fRand * 0.2f + 0.30f, fRand * 0.2f + 0.30f, 0.001f, 1, 80);
					if (pBill)
					{
						pBill->m_vecPosition = { fRand * 0.1f + m_vecPosition.x, m_vecPosition.y - 1.0f, fRand * 0.1f + m_vecPosition.z };
						pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
						pBill->m_bStickGround = 1;
						pBill->SetColor(m_dwColor2);

						g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
					}
				}
			}
			else if (m_nType != 3 && m_nType != 4)
			{
				TMScene* pScene = g_pCurrentScene;
				TMVector3 vec{ m_vecPosition.x, 0.0f, m_vecPosition.z };
				vec.y = (pScene->GroundGetMask(TMVector2 { vec.x, vec.z }) * 0.1f) + 0.4f;

				TMSkillFire* pFire = nullptr;

				if (m_nType == 2)
					pFire = new TMSkillFire(vec, 6, 0, 0x4488, 0x4488);
				else if (m_nType == 5)
					pFire = new TMSkillFire(vec, 6, 0, 0x112211u, 0x112211u);
				else
					pFire = new TMSkillFire(vec, 3, 0, 0x44444444u, 0x22331100u);

				if (pFire)
					g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
			}

			if (m_pEffectMesh)
			{
				m_pEffectMesh->m_fAngle = m_fAngle;
				m_pEffectMesh->m_vecPosition = m_vecPosition;
				m_pEffectMesh->FrameMove(dwServerTime);
			}

			dwOldTime_0 = dwServerTime;
		}

		if (stepOut.continuous_mesh_sync && m_pEffectMesh)
		{
			m_pEffectMesh->m_fAngle = stepOut.mesh_angle;
			m_pEffectMesh->m_vecPosition = m_vecPosition;
			m_pEffectMesh->FrameMove(dwServerTime);
		}
	}
	else
		g_pObjectManager->DeleteObject(this);

	return 1;
}
