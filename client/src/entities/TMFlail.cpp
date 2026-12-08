#include "core/pch.h"
#include "entities/TMFlail.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "effects/TMEffectBillBoard.h"

TMFlail::TMFlail()
    : TMObject()
{
}

TMFlail::~TMFlail()
{
}

int TMFlail::FrameMove(unsigned int dwServerTime)
{
    return tmclient_entities_step_flail_noop(dwServerTime);
}

int TMFlail::Render()
{
    return 1;
}
