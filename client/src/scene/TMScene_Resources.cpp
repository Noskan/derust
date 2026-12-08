#include "core/pch.h"
#include "ui/SControlContainer.h"
#include "ui/SControl.h"
#include "ui/SGrid.h"
#include "ui/UIBinary.h"
#include "world/TMGround.h"
#include "world/TMSky.h"
#include "world/TMSun.h"
#include "render/TMLight.h"
#include "render/tmclient_assets_ffi.h"
#include "entities/TMHuman.h"
#include "scene/TMObject.h"
#include "render/TMCamera.h"
#include "scene/TMObjectContainer.h"
#include "entities/TMItem.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "scene/TMScene.h"
#include "scene/TMFieldScene.h"
#include "effects/TMEffectFirework.h"
#include "world/TMSnow.h"
#include "world/TMRain.h"
#include <vector>

namespace
{
bool ReadWholeResourceFile(const char* szPath, std::vector<uint8_t>& outBytes)
{
	if (!szPath)
		return false;

	FILE* fp = nullptr;
	fopen_s(&fp, szPath, "rb");
	if (!fp)
		return false;

	fseek(fp, 0, SEEK_END);
	const long sz = ftell(fp);
	fseek(fp, 0, SEEK_SET);
	if (sz < 0)
	{
		fclose(fp);
		return false;
	}

	outBytes.resize(static_cast<size_t>(sz));
	if (sz > 0 && fread(outBytes.data(), 1, outBytes.size(), fp) != outBytes.size())
	{
		fclose(fp);
		outBytes.clear();
		return false;
	}

	fclose(fp);
	return true;
}

const char* SafeLookupUIString(int32_t idx)
{
	constexpr int32_t kMaxUiStrings = static_cast<int32_t>(sizeof(g_UIString) / sizeof(g_UIString[0]));
	if (idx < 0 || idx >= kMaxUiStrings)
		return "";
	return g_UIString[idx];
}

void AttachControlToScene(SControlContainer* pContainer, SControl* pCtrl, int32_t parentId)
{
	if (!pContainer || !pCtrl)
		return;

	if (parentId != 0)
	{
		auto* pParent = pContainer->FindControl(parentId);
		if (pParent)
			pParent->AddChild(static_cast<TreeNode*>(pCtrl));
	}
	else
	{
		pContainer->AddItem(pCtrl);
	}
}
} // namespace

int TMScene::ReadRCBin(char* szBinFileName)
{
	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szBinFileName, raw))
		return 0;

	const int32_t count = tmclient_assets_parse_rc_bin(raw.data(), raw.size());
	if (count < 0)
	{
		LOG_WRITELOG("Can't Read Resource Data in [%s]\r\n", szBinFileName);
		return 0;
	}

	IEventListener* pListener = m_pControlContainer
		? static_cast<IEventListener*>(m_pControlContainer)
		: nullptr;

	for (int32_t i = 0; i < count; ++i)
	{
		TmRcControlRecord rec{};
		if (!tmclient_assets_get_rc_record(static_cast<size_t>(i), &rec))
			return 0;

		const float sx = static_cast<float>(rec.start_x);
		const float sy = static_cast<float>(rec.start_y);
		const float w = static_cast<float>(rec.width);
		const float h = static_cast<float>(rec.height);

		switch (static_cast<CONTROL_TYPE>(rec.control_type))
		{
		case CONTROL_TYPE::CTRL_TYPE_PANEL:
		{
			auto* pPanel = new SPanel(
				rec.texture_set_or_obj_index,
				sx, sy, w, h,
				rec.color,
				static_cast<RENDERCTRLTYPE>(rec.param_a));
			pPanel->SetControlID(rec.id);
			pPanel->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pPanel, rec.parent_id);
			pPanel->m_bPickable = rec.param_b;
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_GRID:
		{
			auto* pGrid = new SGridControl(
				rec.texture_set_or_obj_index,
				rec.param_b,
				rec.param_c,
				sx, sy, w, h,
				static_cast<TMEITEMTYPE>(rec.param_a));
			pGrid->SetControlID(rec.id);
			pGrid->SetCenterPos(rec.id, sx, sy, w, h);
			pGrid->SetEventListener(pListener);
			AttachControlToScene(m_pControlContainer, pGrid, rec.parent_id);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_3DOBJ:
		{
			auto* p3DObj = new S3DObj(rec.texture_set_or_obj_index, sx, sy, w, h);
			p3DObj->SetControlID(rec.id);
			p3DObj->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, p3DObj, rec.parent_id);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_BUTTON:
		{
			char strbuf[128]{};
			snprintf(strbuf, sizeof(strbuf), "%s", SafeLookupUIString(rec.param_c));
			auto* pButton = new SButton(
				rec.texture_set_or_obj_index,
				sx, sy, w, h,
				rec.color,
				rec.param_b,
				strbuf);
			pButton->SetControlID(rec.id);
			pButton->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pButton, rec.parent_id);
			pButton->SetEventListener(pListener);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_TEXT:
		{
			char strbuf[128]{};
			snprintf(strbuf, sizeof(strbuf), "%s", SafeLookupUIString(rec.param_c));
			auto* pText = new SText(
				rec.texture_set_or_obj_index,
				strbuf,
				rec.color,
				sx, sy, w, h,
				rec.param_a,
				rec.param_b,
				rec.param_d,
				rec.param_e);
			pText->SetControlID(rec.id);
			pText->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pText, rec.parent_id);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_EDITABLETEXT:
		{
			auto* pEdit = new SEditableText(
				rec.texture_set_or_obj_index,
				rec.edit_initial_str,
				rec.edit_max_len,
				rec.edit_password,
				rec.color,
				sx, sy, w, h,
				rec.param_a,
				rec.param_b,
				rec.param_d,
				rec.param_e);
			pEdit->SetControlID(rec.id);
			pEdit->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pEdit, rec.parent_id);
			pEdit->SetEventListener(pListener);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_PROGRESSBAR:
		{
			auto* pProgress = new SProgressBar(
				rec.texture_set_or_obj_index,
				rec.param_c,
				rec.param_d,
				sx, sy, w, h,
				rec.param_b,
				rec.color,
				rec.param_a);
			pProgress->SetControlID(rec.id);
			pProgress->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pProgress, rec.parent_id);
			pProgress->SetEventListener(pListener);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_CHECKBOX:
		{
			auto* pCheckBox = new SCheckBox(
				rec.texture_set_or_obj_index,
				sx, sy, w, h,
				rec.color);
			pCheckBox->SetControlID(rec.id);
			pCheckBox->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pCheckBox, rec.parent_id);
			pCheckBox->SetEventListener(pListener);
			break;
		}
		case CONTROL_TYPE::CTRL_TYPE_LISTBOX:
		{
			auto* pListBox = new SListBox(
				rec.texture_set_or_obj_index,
				rec.param_b,
				rec.param_c,
				sx, sy, w, h,
				rec.color,
				static_cast<RENDERCTRLTYPE>(rec.param_a),
				rec.param_d,
				rec.param_e,
				0);
			pListBox->SetControlID(rec.id);
			pListBox->SetCenterPos(rec.id, sx, sy, w, h);
			AttachControlToScene(m_pControlContainer, pListBox, rec.parent_id);
			pListBox->SetEventListener(pListener);
			break;
		}
		default:
			LOG_WRITELOG("Not Support Control Type [%d]\r\n", rec.control_type);
			return 0;
		}
	}

	return 1;
}

static int PopulateListBoxFromMsgCache(SListBox* pListBox, int32_t lineCount)
{
	if (!pListBox || lineCount < 0)
		return 0;

	char szText[256]{};
	for (int32_t i = 0; i < lineCount; ++i)
	{
		uint32_t dwCol = 0xFFFFFFFFu;
		if (!tmclient_assets_get_msg_line(static_cast<size_t>(i), &dwCol, szText, sizeof(szText)))
			break;

		pListBox->AddItem(new SListBoxItem(
			szText,
			dwCol,
			0.0f,
			0.0f,
			pListBox->m_nWidth,
			16.0f,
			0,
			0x77777777u,
			1u,
			0));
	}

	if (pListBox->m_pScrollBar)
		pListBox->m_pScrollBar->SetCurrentPos(0);

	return 1;
}

int TMScene::LoadMsgText(SListBox* pListBox, const char* szFileName)
{
	if (!pListBox)
		return 0;

	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szFileName, raw))
		return 0;

	const int32_t n = tmclient_assets_parse_msg_lines(raw.data(), raw.size(), 1, 0, 0, 0);
	return PopulateListBoxFromMsgCache(pListBox, n);
}

int TMScene::LoadMsgText2(SListBox* pListBox, const char* szFileName, int nStartLine, int nEndLine)
{
	if (!pListBox)
		return 0;

	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szFileName, raw))
		return 0;

	pListBox->Empty();
	const int32_t n = tmclient_assets_parse_msg_lines(raw.data(), raw.size(), 2, nStartLine, nEndLine, 0);
	return PopulateListBoxFromMsgCache(pListBox, n);
}

int TMScene::LoadMsgText3(SListBox* pListBox, const char* szFileName, int nLv, int ntrans)
{
	if (!pListBox)
		return 0;

	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szFileName, raw))
		return 0;

	pListBox->Empty();
	const int32_t isSubCelestial =
		(g_pCurrentScene != nullptr && m_pMyHuman != nullptr && m_pMyHuman->Is2stClass() == 2) ? 1 : 0;
	const int32_t n = tmclient_assets_parse_msg_lines(raw.data(), raw.size(), 3, nLv, ntrans, isSubCelestial);
	return PopulateListBoxFromMsgCache(pListBox, n);
}

unsigned int TMScene::LoadMsgText4(char* pStr, int dwStrSize, const char* szFileName, int nLv, int ntrans)
{
	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szFileName, raw))
		return 0;

	const size_t cap = (pStr != nullptr && dwStrSize > 0) ? static_cast<size_t>(dwStrSize) : 0u;
	return tmclient_assets_find_msg_for_level(raw.data(), raw.size(), nLv, ntrans, pStr, cap);
}

int TMScene::LoadMsgLevel(char* LevelQuest, const char* szFileName, char cType)
{
	if (!LevelQuest)
		return 0;

	std::vector<uint8_t> raw;
	if (!ReadWholeResourceFile(szFileName, raw))
		return 0;

	constexpr size_t kLevelQuestCap = 500u;
	tmclient_assets_parse_msg_level_flags(
		raw.data(),
		raw.size(),
		static_cast<uint8_t>(cType),
		reinterpret_cast<uint8_t*>(LevelQuest),
		kLevelQuestCap);
	return 1;
}
