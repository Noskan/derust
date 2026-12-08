#include "core/pch.h"
#include "entities/TMBike.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "core/TMUtil.h"
#include "scene/TMObject.h"

TMBike::TMBike()
    : TMObject()
{
}

TMBike::~TMBike()
{
}

void TMBike::InitPosition(float fX, float fY, float fZ)
{
    m_vecStartPosition.x = fX;
    m_vecStartPosition.y = fZ;
    TMObject::InitPosition(fX, fY, fZ);
}

int TMBike::FrameMove(unsigned int dwServerTime)
{
    if (m_dwKey != static_cast<unsigned int>(-1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
    {
        return 0;
    }

    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    if (m_bVisible == 1)
    {
        float outXY[2]{ m_vecPosition.x, m_vecPosition.y };
        const int bPlaySound = tmclient_entities_step_bike_rail(
            dwServerTime,
            m_fAngle,
            m_vecStartPosition.x,
            m_vecStartPosition.y,
            m_vecPosition.x,
            m_vecPosition.y,
            outXY);
        m_vecPosition.x = outXY[0];
        m_vecPosition.y = outXY[1];

        if (bPlaySound && g_pObjectManager && g_pObjectManager->m_pCamera && g_pObjectManager->m_pCamera->m_pFocusedObject)
        {
            float fDis = g_pObjectManager->m_pCamera->m_pFocusedObject->m_vecPosition.DistanceFrom(m_vecPosition);
            if (fDis < 4.0f)
                GetSoundAndPlay(9, 0, 0);
        }
    }

    return 1;
}
