#include "core/pch.h"
#include "scene/TMFieldScene.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "audio/dsutil.h"
#include "audio/DirShow.h"
#include "ui/SControlContainer.h"
#include "ui/SGrid.h"
#include "ui/tmclient_ui_ffi.h"
#include "gameplay/Mission.h"
#include "gameplay/MrItemMix.h"
#include "world/TMGround.h"
#include "entities/TMHuman.h"
#include "scene/TMObjectContainer.h"
#include "render/TMCamera.h"
#include "world/TMSun.h"
#include "world/TMSky.h"
#include "world/TMSnow.h"
#include "world/TMRain.h"
#include "render/TMSkinMesh.h"
#include "effects/TMEffectMesh.h"
#include "effects/TMEffectBillBoard2.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMUtil.h"
#include "world/TMHouse.h"
#include "effects/TMEffectBillBoard4.h"
#include "skills/TMSkillMagicArrow.h"
#include "effects/TMEffectStart.h"
#include "skills/TMSkillJudgement.h"
#include "skills/TMSkillTownPortal.h"
#include "effects/TMEffectLevelUp.h"
#include "effects/TMEffectSkinMesh.h"
#include "common/ItemEffect.h"
#include "effects/TMEffectSWSwing.h"
#include "effects/TMEffectSpark.h"
#include "skills/TMSkillHolyTouch.h"
#include "effects/TMEffectParticle.h"
#include "skills/TMSkillMeteorStorm.h"
#include "skills/TMSkillThunderBolt.h"
#include "skills/TMSkillSlowSlash.h"
#include "skills/TMSkillMagicShield.h"
#include "skills/TMSkillFreezeBlade.h"
#include "entities/TMArrow.h"
#include "entities/TMShade.h"
#include "skills/TMSkillPoison.h"
#include "render/TMFont3.h"
#include "skills/TMSkillHeavenDust.h"
#include "skills/TMSkillFlash.h"
#include "entities/TMItem.h"
#include "entities/TMCannon.h"
#include "effects/TMEffectCharge.h"
#include "skills/TMSkillExplosion2.h"
#include "effects/TMEffectDust.h"
#include "world/TMGate.h"
#include <WinInet.h>

/// @file TMFieldScene_Controls.cpp
/// @brief Handlers dos controles de UI do campo extraídos de `TMFieldScene::OnControlEvent`.
///
/// Fase 3: cada bloco `if (idwControlID == ...) { ...; return X; }` virou um método
/// `OnControl_*`, chamado como `return OnControl_*(...)`. Os corpos foram movidos sem
/// alteração; as locais de OnControlEvent que eles liam (`dwServerTime`, `pMobData`,
/// `cktrans`, constantes após o início da função) são passadas por valor com o mesmo nome.

/// Seleção de item na loja do Hell Gate (`TMB_HELLSTORE_SELECT_1..4`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_HellStoreSelect(unsigned int idwControlID, unsigned int idwEvent)
{
	switch (idwControlID)
	{
	case TMB_HELLSTORE_SELECT_1:
		if (m_pHellStoreDesc)
			TMScene::LoadMsgText2(m_pHellStoreDesc, (char*)"UI\\hellStoredesc.txt", 21, 40);
		break;
	case TMB_HELLSTORE_SELECT_2:
		if (m_pHellStoreDesc)
			TMScene::LoadMsgText2(m_pHellStoreDesc, (char*)"UI\\hellStoredesc.txt", 41, 60);
		break;
	case TMB_HELLSTORE_SELECT_3:
		if (m_pHellStoreDesc)
			TMScene::LoadMsgText2(m_pHellStoreDesc, (char*)"UI\\hellStoredesc.txt", 61, 80);
		break;
	case TMB_HELLSTORE_SELECT_4:
		if (m_pHellStoreDesc)
			TMScene::LoadMsgText2(m_pHellStoreDesc, (char*)"UI\\hellStoredesc.txt", 81, 100);
		break;
	}

	m_nHellStoreValue = idwControlID;
	auto pHellgateStore = m_pHellgateStore;
	SButton* pHellSelect = nullptr;
	for (int i = 0; i < 4; ++i)
	{
		pHellSelect = (SButton*)m_pControlContainer->FindControl(i + TMB_HELLSTORE_SELECT_1);
		if (pHellSelect)
		{
			if (i + 6193 == idwControlID)
				pHellSelect->SetSelected(pHellgateStore->m_bVisible);
			else
				pHellSelect->SetSelected(0);
		}
	}
	return 1;
}

/// Setas de aposta do Gamble (`TMB_GAMBLE_LEFTX2..TMB_GAMBLE_RIGHT`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_GambleArrows(unsigned int idwControlID, unsigned int idwEvent)
{
	switch (idwControlID)
	{
	case TMB_GAMBLE_LEFTX2:
		m_nBet -= 10000;
		if (m_nBet < 1000)
			m_nBet = 1000;
		break;
	case TMB_GAMBLE_LEFT:
		m_nBet -= 1000;
		if (m_nBet < 1000)
			m_nBet = 1000;
		break;
	case TMB_GAMBLE_RIGHTX2:
		if (g_pObjectManager->m_stMobData.Coin - m_nBet < 10000)
			return 1;
		m_nBet += 10000;
		if (m_nBet > 100000)
			m_nBet = 100000;
		break;
	case TMB_GAMBLE_RIGHT:
		if (g_pObjectManager->m_stMobData.Coin - m_nBet < 1000)
			return 1;
		m_nBet += 1000;
		if (m_nBet > 100000)
			m_nBet = 100000;
		break;
	}

	auto pText = static_cast<SText*>(m_pControlContainer->FindControl(TMT_GAMBLE_BETCOUNT));
	
	char szText[128]{};
	sprintf(szText, "%6d", m_nBet);
	pText->SetText(szText, 0);

	sprintf(szText, "%10d", g_pObjectManager->m_stMobData.Coin - m_nBet);

	m_pMoney3->m_cComma = 1;
	m_pMoney3->SetText(szText, 0);
	return 1;
}

/// Início da aposta do Gamble (`TMB_GAMBLE_START`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_GambleStart(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	if (m_pReelPanel2->m_dwStopTime || m_pReelPanel2->m_bRoling == 1)
		return 1;
	if (m_pReelPanel->m_dwStopTime || m_pReelPanel->m_bRoling == 1)
		return 1;

	auto pGridInv = m_pGridInv;
	auto vec = pGridInv->CanAddItemInEmpty(1, 1);
	if (vec.x < 0 || vec.y < 0)
	{
		auto pChatList = m_pChatList;

		auto ipNewItem = new SListBoxItem(g_pMessageStringTable[1],
			0xFFFFAAAA,
			0.0,
			0.0,
			300.0f,
			16.0f,
			0,
			0x77777777,
			1u,
			0);

		if (ipNewItem)
			pChatList->AddItem(ipNewItem);

		GetSoundAndPlay(33, 0, 0);
		return 1;
	}

	if (pMobData->Coin - m_nBet >= 0)
	{
		MSG_STANDARDPARM2 stParm2{};
		stParm2.Header.ID = g_pObjectManager->m_dwCharID;
		stParm2.Header.Type = MSG_DoJackpotBet_Opcode;
		stParm2.Parm1 = 1;
		stParm2.Parm2 = m_nBet;
		SendOneMessage((char*)&stParm2, sizeof(stParm2));

		m_pReelPanel->m_dwBatCoin = m_nBet;
		m_pReelPanel2->m_dwBatCoin = m_nBet;

		m_pReelPanel->SetRoll(1, 0, 0, 0, 3000);
		m_pReelPanel2->SetRoll(1, 0, 0, 0, 3000);
		pMobData->Coin -= m_nBet;

		GetSoundAndPlay(338, 0, 0);

		UpdateScoreUI(0);
		return 1;
	}
	return 1;
}

/// Envio da linha de chat (`E_CHAT`): comandos `/`, sussurro, party, guilda, reino e chat normal.
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ChatInput(unsigned int idwControlID, unsigned int idwEvent, unsigned int dwServerTime, STRUCT_MOB* pMobData)
{
	auto pEditChat = m_pEditChat;
	if (!strlen(pEditChat->GetText()))
	{
		if (!g_nKeyType)
		{
			m_pEditChatPanel->SetVisible(0);
			m_pChatPanel->SetVisible(1);
			m_pControlContainer->SetFocusedControl(0);
		}
		return 1;
	}

	unsigned int dwLastChatTime = m_dwLastChatTime[3];
	m_dwLastChatTime[3] = m_dwLastChatTime[2];
	m_dwLastChatTime[2] = m_dwLastChatTime[1];
	m_dwLastChatTime[1] = m_dwLastChatTime[0];
	m_dwLastChatTime[0] = dwServerTime;

	char istrText[128]{};

	if (dwServerTime - dwLastChatTime < 4000)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[33], 2000);
		m_pMessagePanel->SetVisible(1, 1);
		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		return 1;
	}

	if (m_szLastChatList[0][0])
	{
		if (strcmp(m_szLastChatList[0], pEditChat->GetText()))
		{
			for (int j = 4; j > 0; --j)
				memcpy(m_szLastChatList[j], m_szLastChatList[j - 1], 128);

			sprintf(m_szLastChatList[0], "%s", pEditChat->GetText());
		}
	}
	else
	{
		for (int k = 0; k < 5; ++k)
		{
			sprintf(m_szLastChatList[k], "%s", pEditChat->GetText());
		}
	}

	m_sChatIndex = 0;

	if (!strcmp(pEditChat->GetText(), g_pMessageStringTable[191]))
	{
		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "/help"))
	{
		OnKeyHelp(104, 0);
		pEditChat->SetText((char*)"");
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "effects"))
	{
		if (g_bHideEffect)
		{
			g_bHideEffect = 0;
			g_bHideSkillBuffEffect = 0;
			g_bHideSkillBuffEffect2 = 0;
		}
		else
		{
			g_bHideEffect = 1;
			g_bHideSkillBuffEffect = 1;
			g_bHideSkillBuffEffect2 = 1;
		}

		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "fps"))
	{
		g_pDevice->m_bDrawFPS = g_pDevice->m_bDrawFPS == 0;
		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		UpdateScoreUI(0);
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "effect"))
	{
		g_pDevice->m_bShowEffects = g_pDevice->m_bShowEffects == 0;
		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "effectold"))
	{
		g_bHideSkillBuffEffect = !g_bHideSkillBuffEffect;
		pEditChat->SetText((char*)"");
		m_pControlContainer->SetFocusedControl(0);
		return 1;
	}
	else if (!strcmp(pEditChat->GetText(), "exp"))
	{
		m_bShowExp = m_bShowExp == 0;
		char str[128]{};
		if (m_bShowExp)
			sprintf(str, "Show Exp : OFF");
		else
			sprintf(str, "Show Exp : ON");

		SysMsgChat(str);
		return 1;
	}

	unsigned int idwFontColor = 0xFFFFAAAA;

	char Chat[128]{};
	sprintf(Chat, "%s", pEditChat->GetText());
	if (!BASE_CheckChatValid(Chat))
		pEditChat->SetText(g_pMessageStringTable[1521]);

	auto pPartyList = m_pPartyList;
	auto pChatList = m_pChatList;
	int idx = 0;
	switch (Chat[0])
	{
	case '-':
	{
		idwFontColor = 0xFFAAFFFF;
		idx = 1;
		int nStartIndex = 1;
		if (Chat[1] == '-')
		{
			idwFontColor = 0xFF00FFFF;
			nStartIndex = 2;
			idx = 2;
		}

		InsertInChatList(pChatList, pMobData, pEditChat, idwFontColor, 3, nStartIndex);
	}
	break;
	case '=':
	{
		if (pPartyList->m_nNumItem <= 0)
		{
			pEditChat->SetText((char*)"");
			return 0;
		}
		idx = 2;
		idwFontColor = 0xFFFF99FF;

		InsertInChatList(pChatList, pMobData, pEditChat, idwFontColor, 1, 1);
	}
	break;
	case '@':
	{
		idwFontColor = 0xFFAAFFFF;

		int nStartIndex = 1;
		if (Chat[1] == '@')
		{
			idwFontColor = 0xF0F60AFF;
			idx = 3;
			nStartIndex = 2;
		}
		else
		{
			idwFontColor = 0xFF00AAFF;
			idx = 2;
			nStartIndex = 1;
		}

		InsertInChatList(pChatList, pMobData, pEditChat, idwFontColor, 3, nStartIndex);

	}
	break;
	case '/':
	{
		idx = 3;
		char str1[128]{};
		sscanf(Chat, "/%s", str1);

		if (!strcmp(str1, "relo") || !strcmp(str1, g_pMessageStringTable[234]) || !strcmp(str1, "Relocate") || !strcmp(str1, "relocate"))
		{
			if (!m_pAutoTrade->IsVisible())
			{
				sscanf(Chat, "/%s %s", str1, m_szSummoner2);

				m_cLastRelo = 2;
				m_dwLastRelo = g_pTimerManager->GetServerTime();

				pEditChat->SetText((char*)"");

				m_pControlContainer->SetFocusedControl(0);
				m_pEditChatPanel->SetVisible(0);
				m_pChatPanel->SetVisible(0);
			}
			return 1;
		}

		idwFontColor = 0xFFFFFF00;

		MSG_MessageWhisper stMsgWhisper{};
		stMsgWhisper.Header.ID = g_pObjectManager->m_dwCharID;
		stMsgWhisper.Header.Type = MSG_MessageWhisper_Opcode;

		const size_t nCmdLen = strlen(str1);
		if (strlen(str1) >= 16)
		{
			str1[15] = 0;
			str1[14] = 0;
		}
		snprintf(stMsgWhisper.MobName, sizeof(stMsgWhisper.MobName), "%s", str1);
		snprintf(m_cWhisperName, sizeof(m_cWhisperName), "%s", str1);

		if (m_szWhisperList[0][0])
		{
			if (strcmp(m_szWhisperList[0], str1))
			{
				for (int l = 4; l > 0; --l)
					memcpy(m_szWhisperList[l], m_szWhisperList[l - 1], 16);

				sprintf(m_szWhisperList[0], "%s", str1);
			}
		}
		else
		{
			for (int m = 0; m < 5; ++m)
				sprintf(m_szWhisperList[m], "%s", str1);
		}

		m_sWhisperIndex = 0;
		const char* pChatText = pEditChat->GetText();
		const char* pScan = (pChatText && pChatText[0] == '/') ? (pChatText + 1) : "";
		while (*pScan == ' ')
			++pScan;
		while (*pScan != '\0' && *pScan != ' ')
			++pScan;
		while (*pScan == ' ')
			++pScan;
		if (*pScan != '\0')
		{
			snprintf(stMsgWhisper.String, sizeof(stMsgWhisper.String), "%s", pScan);
		}

		BASE_TransCurse(stMsgWhisper.String);

		if (!strcmp(str1, "summonguild"))
		{
			if (m_pMyHuman->m_fProgressRate < 0.89999998f && m_pMyHuman->m_fProgressRate > 0.0f)
				return 1;

			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, "king") || !strcmp(str1, "kingdom") || !strcmp(str1, "King") || !strcmp(str1, "Kingdom"))
		{
			if (m_pMyHuman->m_fProgressRate < 0.89999998f && m_pMyHuman->m_fProgressRate > 0.0f)
				return 1;

			m_stLastWhisper = stMsgWhisper;
			m_cLastWhisper = 1;
			m_dwLastWhisper = g_pTimerManager->GetServerTime();
		}
		else if (!strcmp(str1, g_pMessageStringTable[389]))
		{
			snprintf(stMsgWhisper.MobName, sizeof(stMsgWhisper.MobName), "%s", "spk");
			snprintf(m_cWhisperName, sizeof(m_cWhisperName), "%s", g_pMessageStringTable[389]);
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, g_pMessageStringTable[386]))
		{
			if (m_pMyHuman->m_sGuildLevel)
			{
				m_pMessagePanel->SetMessage(g_pMessageStringTable[370], 2000);
				m_pMessagePanel->SetVisible(1, 1);
				return 1;
			}
			if (!CheckGuildName(stMsgWhisper.String, 0))
			{
				m_pMessagePanel->SetMessage(g_pMessageStringTable[370], 2000);
				m_pMessagePanel->SetVisible(1, 1);
				return 1;
			}
			sprintf(stMsgWhisper.MobName, "%s", "create");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, g_pMessageStringTable[387]))
		{
			if (m_pMyHuman->m_sGuildLevel != 9 && (m_pMyHuman->m_sGuildLevel < 3 || m_pMyHuman->m_sGuildLevel > 8))
			{
				m_pMessagePanel->SetMessage(g_pMessageStringTable[373], 2000);
				m_pMessagePanel->SetVisible(1, 1);
				return 1;
			}
			sprintf(stMsgWhisper.MobName, "%s", "handover");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, g_pMessageStringTable[391]))
		{
			sprintf(stMsgWhisper.MobName, "%s", "getout");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, g_pMessageStringTable[390]))
		{
			sprintf(stMsgWhisper.MobName, "%s", "war");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, "srv"))
		{
			pEditChat->SetText((char*)"");
			return 1;
		}
		else if (!strcmp(str1, g_pMessageStringTable[496]))
		{
			sprintf(stMsgWhisper.MobName, "%s", "item_lock");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, g_pMessageStringTable[497]))
		{
			sprintf(stMsgWhisper.MobName, "%s", "item_unlock");
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else if (!strcmp(str1, "tab"))
		{
			if (m_pMyHuman->m_fProgressRate < 0.89999998f && m_pMyHuman->m_fProgressRate > 0.0f)
				return 1;

			if (!strcmp(m_pMyHuman->m_szNickName, stMsgWhisper.String))
				return 1;

			sprintf(g_TempNick, "%s", stMsgWhisper.String);

			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));
		}
		else
			SendOneMessage((char*)&stMsgWhisper, sizeof(stMsgWhisper));

		pEditChat->SetText((char*)"");

		char szFormatted[160]{};
		if (!strcmp(str1, "r") || !(strcmp(str1, "re")))
		{
			snprintf(szFormatted, sizeof(szFormatted), "[%s] [%s]> %s", g_pObjectManager->m_stMobData.MobName, g_pMessageStringTable[61], stMsgWhisper.String);
		}
		else
		{
			snprintf(szFormatted, sizeof(szFormatted), "[%s] : %s> %s", g_pObjectManager->m_stMobData.MobName, str1, stMsgWhisper.String);
		}

		if (pChatList)
			pChatList->AddWrappedText(szFormatted, idwFontColor, 280.0f);
	}
	break;
	default:
	{
		idx = 0;
		MSG_MessageChat stMsgChat{};
		stMsgChat.Header.ID = g_pObjectManager->m_dwCharID;
		stMsgChat.Header.Type = MSG_MessageChat_Opcode;

		snprintf(stMsgChat.String, sizeof(stMsgChat.String), "%s", pEditChat->GetText());

		BASE_TransCurse(stMsgChat.String);

		pEditChat->SetText((char*)"");

		SendOneMessage((char*)&stMsgChat, sizeof(stMsgChat));

		const char* szDisplay = (stMsgChat.String[0] == '*') ? &stMsgChat.String[1] : stMsgChat.String;
		char szFormatted[160]{};
		snprintf(szFormatted, sizeof(szFormatted), "[%s]> %s", pMobData->MobName, szDisplay);
		if (pChatList)
			pChatList->AddWrappedText(szFormatted, idwFontColor, 280.0f);

		snprintf(istrText, sizeof(istrText), "%s", szDisplay);
		if (stMsgChat.String[0] == '*')
			m_pMyHuman->m_dwChatDelayTime = 10000;
		else
			m_pMyHuman->m_dwChatDelayTime = 3000;
	}
	break;
	}

	m_dwChatTime = g_pTimerManager->GetServerTime();
	if (strncmp(Chat, "+set ", 5) && !idx)
		m_pMyHuman->SetChatMessage(istrText);
	return 0;
}

/// Botão de gold do inventário (`B_MONEY`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_Money(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pMyHuman->m_cDie == 1)
		return 1;

	auto pText = static_cast<SText*>(m_pControlContainer->FindControl(T_INPUT_GOLD));
	auto pEdit = m_pControlContainer->FindControl(E_INPUT_GOLD);

	if (m_pCargoPanel1->IsVisible() == 1)
	{
		m_nCoinMsgType = 0;
		pText->SetText(g_pMessageStringTable[136], 0);
		m_pControlContainer->SetFocusedControl(pEdit);
		m_pInputGoldPanel->SetVisible(1);
	}
	if (m_pCargoPanel->IsVisible() == 1)
	{
		m_nCoinMsgType = 0;
		pText->SetText(g_pMessageStringTable[136], 0);
		m_pControlContainer->SetFocusedControl(pEdit);
		m_pInputGoldPanel->SetVisible(1);
	}
	else if (m_pTradePanel->IsVisible() == 1)
	{
		if (g_pObjectManager->m_stTrade.TradeMoney > 0)
			return 1;

		m_nCoinMsgType = 1;
		pText->SetText(g_pMessageStringTable[137], 0);
		m_pControlContainer->SetFocusedControl(pEdit);
		m_pInputGoldPanel->SetVisible(1);
	}
	else
	{
		m_pInputGoldPanel->SetVisible(0);
	}

	m_pChatSelectPanel->SetVisible(0);
	return 0;
}

/// Confirmação da caixa de entrada de texto/valor (`B_IG_OK`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_InputOk(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	auto pInputText = static_cast<SEditableText*>(m_pControlContainer->FindControl(E_INPUT_GOLD));
	if (!pInputText)
		return 1;

	char* inputText = pInputText->GetText();
	const int inputTextLen = static_cast<int>(strlen(inputText));
	for (int n = 0; n < inputTextLen; ++n)
	{
		if (inputText[n] == '%')
			inputText[n] = '!';
	}

	int32_t nVal = 0;
	int32_t coinStatus = 0;
	tmclient_ui_validate_coin_input(
		reinterpret_cast<const uint8_t*>(inputText),
		m_nCoinMsgType,
		g_pObjectManager->m_stMobData.Coin,
		g_pObjectManager->m_nCargoCoin,
		&nVal,
		&coinStatus);

	if (coinStatus == 1 || coinStatus == 2)
	{
		if (coinStatus == 1)
		{
			char szFill[32]{};
			snprintf(szFill, sizeof(szFill), "%d", nVal);
			pInputText->SetText(szFill);
		}
		return 1;
	}
	if (coinStatus == -1)
	{
		m_pControlContainer->SetFocusedControl(pInputText);
		return 1;
	}
	if (coinStatus == -2)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[34], 1000);
		m_pMessagePanel->SetVisible(1, 1);
		m_pControlContainer->SetFocusedControl(pInputText);
		m_pChatSelectPanel->SetVisible(0);
		return 1;
	}
	if (coinStatus == -3)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[409], 1000);
		m_pMessagePanel->SetVisible(1, 1);
		m_pControlContainer->SetFocusedControl(pInputText);
		return 1;
	}
	if (coinStatus == -4)
	{
		char istrMessage[128]{};
		snprintf(istrMessage, sizeof(istrMessage), g_pMessageStringTable[143], 2000000000);
		m_pMessagePanel->SetMessage(istrMessage, 1000);
		m_pMessagePanel->SetVisible(1, 1);
		m_pControlContainer->SetFocusedControl(pInputText);
		return 1;
	}

	switch (m_nCoinMsgType)
	{
	case 2:
	{
		MSG_STANDARDPARM stWithdraw{};
		stWithdraw.Header.Type = MSG_Withdraw_Opcode;
		stWithdraw.Header.ID = m_pMyHuman->m_dwID;
		stWithdraw.Parm = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stWithdraw), sizeof(stWithdraw));
	}
	break;
	case 0:
	{
		MSG_STANDARDPARM stDeposit{};
		stDeposit.Header.Type = MSG_Deposit_Opcode;
		stDeposit.Header.ID = m_pMyHuman->m_dwID;
		stDeposit.Parm = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stDeposit), sizeof(stDeposit));
	}
	break;
	case 1:
	{
		auto pMyCheckButton = static_cast<SButton*>(m_pControlContainer->FindControl(617u));
		auto pOpCheckButton = static_cast<SButton*>(m_pControlContainer->FindControl(601u));
		if (pMyCheckButton)
			pMyCheckButton->m_bSelected = 0;
		if (pOpCheckButton)
			pOpCheckButton->m_bSelected = 0;

		m_dwLastCheckTime = g_pApp->m_pTimerManager->GetServerTime();
		g_pObjectManager->m_stTrade.MyCheck = pMyCheckButton ? static_cast<char>(pMyCheckButton->m_bSelected) : 0;
		g_pObjectManager->m_stTrade.TradeMoney = nVal;
		g_pObjectManager->m_stTrade.Header.Type = MSG_Trade_Opcode;
		SendOneMessage(reinterpret_cast<char*>(&g_pObjectManager->m_stTrade), sizeof(g_pObjectManager->m_stTrade));

		if (auto pMyGold = static_cast<SText*>(m_pControlContainer->FindControl(619u)))
		{
			char szText[32]{};
			snprintf(szText, sizeof(szText), "%10d", nVal);
			pMyGold->SetText(szText, 0);
		}
	}
	break;
	case 3:
	{
		auto pATradeTitle = static_cast<SText*>(m_pControlContainer->FindControl(TMT_ATRADE_TITLE));
		auto pATradeName = static_cast<SText*>(m_pControlContainer->FindControl(TMT_ATRADE_ID));
		if (pATradeTitle)
			pATradeTitle->SetText(pInputText->GetText(), 0);
		if (pATradeName)
			pATradeName->SetText(m_pMyHuman->m_szName, 1);

		m_stAutoTrade.TargetID = m_pMyHuman->m_dwID;
		snprintf(m_stAutoTrade.Desc, sizeof(m_stAutoTrade.Desc), "%s", pInputText->GetText());
		if (m_pInputBG2)
			m_pInputBG2->SetVisible(0);
		pInputText->m_nMaxStringLen = 10;

		for (int i = 0; i < 10; ++i)
		{
			SGridControlItem* pAutoTradeItem = m_pGridAutoTrade[i] ? m_pGridAutoTrade[i]->PickupAtItem(0, 0) : nullptr;
			auto pCargoItem = m_pCargoGrid ? m_pCargoGrid->GetAtItem(m_stAutoTrade.CarryPos[i] % 5, m_stAutoTrade.CarryPos[i] / 5) : nullptr;
			if (pCargoItem)
				pCargoItem->m_GCObj.dwColor = 0xFFFFFFFFu;
			if (g_pCursor && g_pCursor->m_pAttachedItem == pAutoTradeItem)
				g_pCursor->m_pAttachedItem = nullptr;
			SAFE_DELETE(pAutoTradeItem);
		}
		SetVisibleAutoTrade(1, 1);
	}
	break;
	case 11:
	{
		snprintf(m_stPass, sizeof(m_stPass), "%s", pInputText->GetText());
		if (m_pitemPassGrid)
			m_pitemPassGrid->SellItem2();
		memset(m_stPass, 0, sizeof(m_stPass));
	}
	break;
	case 4:
	{
		if (m_nLastAutoTradePos >= 0 && m_nLastAutoTradePos < 120)
		{
			SGridControl* pCargoGrid = m_pCargoGridList[m_nLastAutoTradePos / 40];
			SGridControlItem* pCargoItem = pCargoGrid
				? pCargoGrid->GetAtItem(m_nLastAutoTradePos % 40 % 5, m_nLastAutoTradePos % 40 / 5)
				: nullptr;
			bool bPlaced = false;
			for (int j = 0; j < 10; ++j)
			{
				SGridControl* pParent = m_pGridAutoTrade[j];
				if (!pParent)
					continue;
				SGridControlItem* pAutoTradeItem = pParent->GetAtItem(0, 0);
				if (!pAutoTradeItem)
				{
					if (!pCargoItem || !pCargoItem->m_pItem)
						return 1;

					auto* pItem = new STRUCT_ITEM{};
					memcpy(pItem, pCargoItem->m_pItem, sizeof(STRUCT_ITEM));
					pParent->AddItem(new SGridControlItem(pParent, pItem, 0.0f, 0.0f), 0, 0);
					pCargoItem->m_GCObj.dwColor = 0xFFFF0000u;

					m_stAutoTrade.CarryPos[j] = static_cast<char>(m_nLastAutoTradePos);
					m_stAutoTrade.TradeMoney[j] = nVal;
					memcpy(&m_stAutoTrade.Item[j], pItem, sizeof(STRUCT_ITEM));
					pParent->m_nTradeMoney = nVal;
					bPlaced = true;
					break;
				}
			}
			if (!bPlaced)
			{
				m_pMessagePanel->SetMessage(g_pMessageStringTable[1], 2000);
				m_pMessagePanel->SetVisible(1, 1);
				if (pCargoItem)
					pCargoItem->m_GCObj.dwColor = 0xFFFFFFFFu;
			}
			m_nLastAutoTradePos = -1;
		}
	}
	break;
	case 6:
		SendCapsuleItem();
		break;
	case 7:
	{
		MSG_STANDARDPARM stPacket{};
		stPacket.Header.Type = 977;
		stPacket.Header.ID = m_pMyHuman->m_dwID;
		stPacket.Parm = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stPacket), sizeof(stPacket));
	}
	break;
	case 8:
	{
		if (!m_pPGTOver)
			return 1;

		char str2[128]{};
		snprintf(str2, sizeof(str2), "%s %s", m_pPGTOver->m_szName, inputText);

		MSG_MessageWhisper stMessageWhisper{};
		stMessageWhisper.Header.ID = g_pObjectManager->m_dwCharID;
		stMessageWhisper.Header.Type = MSG_MessageWhisper_Opcode;
		snprintf(stMessageWhisper.MobName, sizeof(stMessageWhisper.MobName), "%s", "subcreate");
		snprintf(stMessageWhisper.String, sizeof(stMessageWhisper.String), "%s", str2);

		if (strlen(str2) >= 16)
		{
			str2[15] = 0;
			str2[14] = 0;
		}

		if (!CheckGuildName(stMessageWhisper.String, 1))
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[370], 2000);
			m_pMessagePanel->SetVisible(1, 1);
			return 1;
		}
		if (m_szWhisperList[0][0])
		{
			if (strcmp(m_szWhisperList[0], str2) != 0)
			{
				for (int i = 4; i > 0; --i)
					memcpy(m_szWhisperList[i], m_szWhisperList[i - 1], 16);
				snprintf(m_szWhisperList[0], sizeof(m_szWhisperList[0]), "%s", str2);
			}
		}
		else
		{
			for (int i = 0; i < 5; ++i)
				snprintf(m_szWhisperList[i], sizeof(m_szWhisperList[i]), "%s", str2);
		}
		m_sWhisperIndex = 0;

		BASE_TransCurse(stMessageWhisper.String);
		pInputText->SetText(const_cast<char*>(""));
		SendOneMessage(reinterpret_cast<char*>(&stMessageWhisper), sizeof(stMessageWhisper));
	}
	break;
	case 9:
	{
		MSG_STANDARDPARM stPacket{};
		stPacket.Header.Type = MSG_UseDeclarationOfWar_Opcode;
		stPacket.Header.ID = m_pMyHuman->m_dwID;
		stPacket.Parm = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stPacket), sizeof(stPacket));
	}
	break;
	case 10:
	{
		MSG_STANDARDPARM stPacket{};
		stPacket.Header.Type = 0xED8;
		stPacket.Header.ID = m_pMyHuman->m_dwID;
		stPacket.Parm = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stPacket), sizeof(stPacket));
	}
	break;
	case 12:
	{
		auto* pSell = SGridControl::m_pSellItem;
		if (!pSell || !pSell->m_pItem || !pSell->m_pGridControl || !m_pGridInv)
			return 1;

		const int nItemAmount = BASE_GetItemAmount(pSell->m_pItem);
		if (nVal >= nItemAmount)
		{
			m_pControlContainer->SetFocusedControl(nullptr);
			m_pInputGoldPanel->SetVisible(0);
			pInputText->SetText(const_cast<char*>(""));
			return 0;
		}
		if (m_pGridInv->CheckType(pSell->m_pGridControl->m_eItemType, pSell->m_pGridControl->m_eGridType) != 1)
			return 1;

		int pos = pSell->m_nCellIndexX + 5 * pSell->m_nCellIndexY;
		int page = 15 * (static_cast<int>(pSell->m_pGridControl->m_dwControlID) - 67072);
		if (page < 0 || page > 45)
			page = 0;
		pos += page;

		MSG_STANDARDPARM3 stPacket{};
		stPacket.Header.Type = MSG_SplitItem_Opcode;
		stPacket.Header.ID = m_pMyHuman->m_dwID;
		stPacket.Parm1 = pos;
		stPacket.Parm2 = pSell->m_pItem->sIndex;
		stPacket.Parm3 = nVal;
		SendOneMessage(reinterpret_cast<char*>(&stPacket), sizeof(stPacket));
	}
	break;
	}

	m_pControlContainer->SetFocusedControl(0);
	m_pInputGoldPanel->SetVisible(0);
	pInputText->SetText(const_cast<char*>(""));
	if (g_nKeyType == 1)
		m_pControlContainer->SetFocusedControl(m_pEditChat);

	return 1;
}

/// Seleção do canal de chat (`B_CHAT_SELECT_NOMAL..B_CHAT_SELECT_SHOUT`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ChatSelect(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwEvent;
	auto* pBtn = static_cast<SButton*>(m_pControlContainer->FindControl(idwControlID));
	const char* btnLabel = pBtn ? pBtn->m_GCPanel.strString : "";

	tmclient_ui_eval_chat_select(
		idwControlID,
		reinterpret_cast<const uint8_t*>(m_cWhisperName),
		reinterpret_cast<const uint8_t*>(g_pMessageStringTable[389]),
		reinterpret_cast<const uint8_t*>(btnLabel),
		reinterpret_cast<uint8_t*>(m_cChatType),
		reinterpret_cast<uint8_t*>(m_cChatSelect));

	if (auto* pChatSelectBtn = static_cast<SButton*>(m_pControlContainer->FindControl(B_CHAT_SELECT)))
		pChatSelectBtn->SetText(const_cast<char*>(btnLabel));

	if (m_pChatListPanel)
		m_pChatListPanel->SetVisible(0);
	if (m_pEditChat)
		m_pEditChat->SetText(m_cChatType);

	return 0;
}

void TMFieldScene::ApplyCCMutation(int op, int arg, bool bCapturePos, bool bNotifyChat)
{
	TmCcSyncC cc{};
	cc.game_auto = g_GameAuto;
	cc.position_mode = m_AutoPostionUse;
	cc.anchor_x = m_AutoStartPointX;
	cc.anchor_y = m_AutoStartPointY;
	cc.hp_threshold = g_GameAuto_hpValue;
	cc.mount_threshold = g_GameAuto_mountValue;
	cc.potion_mode = m_AutoHpMp;
	cc.skill_belt_page = m_bSkillBeltSwitch;

	const int hasPos = (bCapturePos && m_pMyHuman != nullptr) ? 1 : 0;
	const int posX = m_pMyHuman ? static_cast<int>(m_pMyHuman->m_vecPosition.x) : m_AutoStartPointX;
	const int posY = m_pMyHuman ? static_cast<int>(m_pMyHuman->m_vecPosition.y) : m_AutoStartPointY;

	const uint8_t* msgA = nullptr;
	const uint8_t* msgB = nullptr;
	if (op == 5 || op == 6)
	{
		msgA = reinterpret_cast<const uint8_t*>(g_pMessageStringTable[479]);
		msgB = reinterpret_cast<const uint8_t*>(g_pMessageStringTable[480]);
	}
	else if (op == 7 || op == 8)
	{
		msgA = reinterpret_cast<const uint8_t*>(g_pMessageStringTable[477]);
		msgB = reinterpret_cast<const uint8_t*>(g_pMessageStringTable[478]);
	}

	if (!tmclient_ui_cc_mutate(op, arg, hasPos, posX, posY, bNotifyChat ? 1 : 0, msgA, msgB, &cc))
		return;

	g_GameAuto = cc.game_auto;
	m_AutoPostionUse = cc.position_mode;
	m_AutoStartPointX = cc.anchor_x;
	m_AutoStartPointY = cc.anchor_y;
	g_GameAuto_hpValue = cc.hp_threshold;
	g_GameAuto_mountValue = cc.mount_threshold;
	m_AutoHpMp = cc.potion_mode;
	m_bSkillBeltSwitch = cc.skill_belt_page;

	if (cc.reset_auto_target)
		m_pAutoTarget = nullptr;
	if (cc.reset_attack_delay && m_pMyHuman)
		m_pMyHuman->_dwAttackDelay = 0;

	if (op == 1 || op == 2)
	{
		if (m_pSGameAutoBtn)
			m_pSGameAutoBtn->SetVisible(cc.sub_buttons_visible ? 1 : 0);
		if (m_pSetType)
			m_pSetType->SetVisible(cc.sub_buttons_visible ? 1 : 0);
	}

	if (m_pMGameAutoBtn)
	{
		m_pMGameAutoBtn->SetTextureSetIndex(cc.main_btn_tex);
		if (m_pMGameAutoBtn->m_pAltText && cc.main_btn_ui_str_idx >= 0 && cc.main_btn_ui_str_idx < 1000)
			m_pMGameAutoBtn->m_pAltText->SetText(g_UIString[cc.main_btn_ui_str_idx], 0);
	}
	if (m_pSGameAutoBtn)
		m_pSGameAutoBtn->SetTextureSetIndex(cc.potion_btn_tex);

	if (m_pSetType)
	{
		m_pSetType->SetTextureSetIndex(cc.pos_btn_tex);
		char* szTooltip = reinterpret_cast<char*>(cc.tooltip);
		if (szTooltip[0] != '\0')
		{
			if (!m_pSetType->m_pAltText)
			{
				m_pSetType->m_pAltText = new SText(
					-1,
					szTooltip,
					0xFFFFFFFF,
					m_pSetType->m_nWidth - 10.0f,
					0.0f,
					static_cast<float>(strlen(szTooltip)) * 8.0f,
					static_cast<float>(RenderDevice::m_nFontSize),
					0,
					0xFF333333,
					1u,
					0);
				m_pSetType->m_pAltText->SetVisible(0);
				m_pSetType->m_pAltText->SetAlwaysOnTop(1);
			}
			else
			{
				m_pSetType->m_pAltText->m_nWidth = static_cast<float>(strlen(szTooltip)) * 8.0f;
				m_pSetType->m_pAltText->SetText(szTooltip, 0);
			}
		}
	}

	if ((op == 5 || op == 6) && m_pCCModeHpSte)
		m_pCCModeHpSte->SetText(reinterpret_cast<char*>(cc.percent_label), 0);
	if ((op == 7 || op == 8) && m_pCCModeMountSte)
		m_pCCModeMountSte->SetText(reinterpret_cast<char*>(cc.percent_label), 0);

	if (cc.has_chat_notice && m_pChatList && cc.chat_notice[0] != 0)
	{
		if (auto* pChatItem = new SListBoxItem(
			reinterpret_cast<const char*>(cc.chat_notice),
			0xFFFFAAAA, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777u, 1u, 0))
		{
			m_pChatList->AddItem(pChatItem);
		}
	}
}

void TMFieldScene::SyncCCPositionModeUI(bool bCaptureAnchor, bool bNotifyChat)
{
	ApplyCCMutation(4, m_AutoPostionUse, bCaptureAnchor, bNotifyChat);
}

void TMFieldScene::SetSkillBeltPage(int page)
{
	if (page == 0)
		OnControl_ShortSkillToggle1(0, 0);
	else
		OnControl_ShortSkillToggle2(0, 0);
}

int TMFieldScene::OnControl_CCModeDialog(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(3, 0, true, true);
	return 0;
}

/// Botão 1 do painel de quest (`B_QUEST_BUTTON`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestButton1(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pQuestList[0])
	{
		m_pQuestList[0]->SetVisible(1);
		m_pQuestList[0]->m_bSelectEnable = 1;
	}
	if (m_pQuestContentList[0])
		m_pQuestContentList[0]->SetVisible(1);
	if (m_pQuestList[1])
	{
		m_pQuestList[1]->SetVisible(0);
		m_pQuestList[1]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[1])
		m_pQuestContentList[1]->SetVisible(0);
	if (m_pQuestList[2])
	{
		m_pQuestList[2]->SetVisible(0);
		m_pQuestList[2]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[2])
		m_pQuestContentList[2]->SetVisible(0);
	if (m_pQuestList[3])
	{
		m_pQuestList[3]->SetVisible(0);
		m_pQuestList[3]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[3])
		m_pQuestContentList[3]->SetVisible(0);

	m_pQuestMemo->SetVisible(0);

	return 1;
}

/// Botão 2 do painel de quest (`B_QUEST_BUTTON2`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestButton2(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pQuestList[0])
	{
		m_pQuestList[0]->SetVisible(0);
		m_pQuestList[0]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[0])
		m_pQuestContentList[0]->SetVisible(0);
	if (m_pQuestList[1])
	{
		m_pQuestList[1]->SetVisible(1);
		m_pQuestList[1]->m_bSelectEnable = 1;
	}
	if (m_pQuestContentList[1])
		m_pQuestContentList[1]->SetVisible(1);
	if (m_pQuestList[2])
	{
		m_pQuestList[2]->SetVisible(0);
		m_pQuestList[2]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[2])
		m_pQuestContentList[2]->SetVisible(0);
	if (m_pQuestList[3])
	{
		m_pQuestList[3]->SetVisible(0);
		m_pQuestList[3]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[3])
		m_pQuestContentList[3]->SetVisible(0);

	m_pQuestMemo->SetVisible(0);
	return 1;
}

/// Botão 3 do painel de quest (`B_QUEST_BUTTON3`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestButton3(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pQuestList[0])
	{
		m_pQuestList[0]->SetVisible(0);
		m_pQuestList[0]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[0])
		m_pQuestContentList[0]->SetVisible(0);
	if (m_pQuestList[1])
	{
		m_pQuestList[1]->SetVisible(0);
		m_pQuestList[1]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[1])
		m_pQuestContentList[1]->SetVisible(0);
	if (m_pQuestList[2])
	{
		m_pQuestList[2]->SetVisible(1);
		m_pQuestList[2]->m_bSelectEnable = 1;
	}
	if (m_pQuestContentList[2])
		m_pQuestContentList[2]->SetVisible(1);
	if (m_pQuestList[3])
	{
		m_pQuestList[3]->SetVisible(0);
		m_pQuestList[3]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[3])
		m_pQuestContentList[3]->SetVisible(0);

	m_pQuestMemo->SetVisible(0);
	return 1;
}

/// Botão 4 do painel de quest (`B_QUEST_BUTTON4`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestButton4(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pQuestList[0])
	{
		m_pQuestList[0]->SetVisible(0);
		m_pQuestList[0]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[0])
		m_pQuestContentList[0]->SetVisible(0);
	if (m_pQuestList[1])
	{
		m_pQuestList[1]->SetVisible(0);
		m_pQuestList[1]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[1])
		m_pQuestContentList[1]->SetVisible(0);
	if (m_pQuestList[2])
	{
		m_pQuestList[2]->SetVisible(0);
		m_pQuestList[2]->m_bSelectEnable = 0;
	}
	if (m_pQuestContentList[2])
		m_pQuestContentList[2]->SetVisible(0);
	if (m_pQuestList[3])
	{
		m_pQuestList[3]->SetVisible(1);
		m_pQuestList[3]->m_bSelectEnable = 1;
	}
	if (m_pQuestContentList[3])
		m_pQuestContentList[3]->SetVisible(1);
	m_pQuestMemo->SetVisible(0);
	return 1;
}

/// Memo de quest (`B_QUEST_MEMO`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestMemo(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	if (m_pQuestPanel)
	{
		m_pQuestPanel->SetVisible(1);
		m_pQuestMemo->SetVisible(0);

		TMScene::LoadMsgText3(
			m_pQuestList[0],
			(char*)"UI\\QuestSubjects.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[1],
			(char*)"UI\\QuestSubjects2.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[2],
			(char*)"UI\\QuestSubjects3.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[3],
			(char*)"UI\\QuestSubjects4.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);

		const int lvlIdx = pMobData->CurrentScore.Level;
		const char qVal = (lvlIdx >= 0 && lvlIdx < 500) ? m_pLevelQuest[lvlIdx] : 0;
		switch (qVal)
		{
		case 97:
			OnControlEvent(1054259, 0);
			break;
		case 98:
			OnControlEvent(1054262, 0);
			break;
		case 99:
			OnControlEvent(1054265, 0);
			break;
		case 101:
			OnControlEvent(1054268, 0);
			break;
		}
	}
	return 1;
}

int TMFieldScene::OnControl_CCAttack(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(1, 1, true, false);
	return 1;
}

int TMFieldScene::OnControl_CCMove(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(3, 0, true, true);
	return 1;
}

/// Abertura do log de quests (`B_QUESTLOG`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_QuestLog(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	int nIsVisible = m_pQuestPanel->IsVisible();
	m_pQuestPanel->SetVisible(nIsVisible == 0);
	m_pQuestBtn->SetSelected(nIsVisible == 0);

	if (!nIsVisible)
	{
		TMScene::LoadMsgText3(
			m_pQuestList[0],
			(char*)"UI\\QuestSubjects.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[1],
			(char*)"UI\\QuestSubjects2.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[2],
			(char*)"UI\\QuestSubjects3.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
		TMScene::LoadMsgText3(
			m_pQuestList[3],
			(char*)"UI\\QuestSubjects4.txt",
			pMobData->CurrentScore.Level + 1,
			pMobData->Equip[0].sIndex % 10);
	}

	// Open the mortal quests list as default
	OnControlEvent(B_QUEST_BUTTON, 0);
	GetSoundAndPlay(51, 0, 0);
	return 0;
}

/// Início do voo pelo painel de portais (controle 12546).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_AirMoveStart(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_bAirmove_ShowUI == 1)
	{
		auto pItem = m_pPotalList->GetSelectedIndex();
		
		if (pItem + 1 != 0 && !m_bAirMove)
			AirMove_Start(pItem);

		AirMove_ShowUI(0);
		return 1;
	}

	if (!m_stPotalItem.ItemID)
	{
		m_stPotalItem.ItemID = m_pPotalList->GetSelectedIndex() + 1;
	}
	if (m_stPotalItem.Header.ID)
	{
		int nSourPage = m_stPotalItem.SourPos / 15;
		int nSourRes = m_stPotalItem.SourPos % 15 % 5;
		int nSourDiv = m_stPotalItem.SourPos % 15 / 5;
		auto pGridInvList = m_pGridInvList[nSourPage];
		auto pItem = pGridInvList->GetItem(nSourRes, nSourDiv);

		if (pItem)
		{
			int amount = BASE_GetItemAmount(pItem->m_pItem);
			if (amount > 1)
			{
				BASE_SetItemAmount(pItem->m_pItem, amount - 1);
				sprintf(pItem->m_GCText.strString, "%2d", amount - 1);
				pItem->m_GCText.pFont->SetText(pItem->m_GCText.strString, pItem->m_GCText.dwColor, 0);
			}
			else
			{
				auto pPickItem = pGridInvList->PickupItem(nSourRes, nSourDiv);

				if (g_pCursor->m_pAttachedItem && g_pCursor->m_pAttachedItem == pPickItem)
					g_pCursor->m_pAttachedItem = nullptr;
				
				SAFE_DELETE(pPickItem);
			}

			if (amount <= 1)
			{
				if (!m_stPotalItem.SourType)
				{
					memset(&g_pObjectManager->m_stMobData.Equip[m_stPotalItem.SourPos], 0, sizeof(STRUCT_ITEM));
				}
				else if (m_stPotalItem.SourType == 1)
				{
					memset(&g_pObjectManager->m_stMobData.Carry[m_stPotalItem.SourPos], 0, sizeof(STRUCT_ITEM));
				}
				else if (m_stPotalItem.SourType == 2)
				{
					memset(&g_pObjectManager->m_stItemCargo[m_stPotalItem.SourPos], 0, sizeof(STRUCT_ITEM));
				}
			}

			m_dwGetItemTime = g_pTimerManager->GetServerTime();
			m_dwLastTeleport = m_dwGetItemTime;
			m_cLastTeleport = 1;
			
			auto vec = m_pMyHuman->m_vecPosition;

			memset(&m_stUseItem, 0, sizeof(m_stUseItem));
			m_stUseItem.Header.ID = g_pObjectManager->m_dwCharID;
			m_stUseItem.Header.Type = m_stPotalItem.Header.Type;
			m_stUseItem.SourType = m_stPotalItem.SourType;
			m_stUseItem.SourPos = m_stPotalItem.SourPos;
			m_stUseItem.ItemID = m_stPotalItem.ItemID;
			m_stUseItem.GridX = (int)vec.x;
			m_stUseItem.GridY = (int)vec.y;

			memset((char*)&m_stPotalItem, 0, 0x24u);

			MSG_STANDARDPARM stParm{};
			stParm.Header.ID = m_pMyHuman->m_dwID;
			stParm.Header.Type = MSG_SysQuit_Opcode;
			stParm.Parm = 1;
			SendOneMessage((char*)&stParm, sizeof(stParm));
		}
	}

	SetVisiblePotal(0, 0);
	return 1;
}

/// Menu de contexto do jogador alvo (`m_pPGTOver`/`m_dwOpID`), controle 641.
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu641(unsigned int idwControlID, unsigned int idwEvent)
{
	auto pHuman = (TMHuman*)g_pObjectManager->GetHumanByID(m_dwOpID);
	if (!pHuman)
	{
		m_pPGTOver = 0;
		return 1;
	}
	else if (pHuman->m_bParty)
	{
		m_pPGTOver = 0;
		return 1;
	}
	else if (m_pMyHuman->m_cDie == 1)
	{
		m_pPGTOver = 0;
		return 1;
	}

	if (!m_pPartyList->m_pItemList[0] || static_cast<SListBoxPartyItem*>(m_pPartyList->m_pItemList[0])->m_nState != 1)
	{
		MSG_REQParty stReqParty{};
		stReqParty.Header.Type = MSG_REQParty_Opcode;
		stReqParty.Header.ID = m_pMyHuman->m_dwID;
		stReqParty.Leader.Class = m_pMyHuman->m_nSkinMeshType - 1;
		stReqParty.Leader.PartyIndex = 0;
		stReqParty.Leader.Level = m_pMyHuman->m_stScore.Level;
		stReqParty.Leader.Hp = m_pMyHuman->m_stScore.Hp;
		stReqParty.Leader.MaxHp = m_pMyHuman->m_stScore.MaxHp;
		stReqParty.Leader.ID = m_pMyHuman->m_dwID;
		sprintf(stReqParty.Leader.Name, "%s", m_pMyHuman->m_szName);
		stReqParty.TargetID = m_dwOpID;
		SendOneMessage((char*)&stReqParty, sizeof(stReqParty));
		m_dwOpID = 0;
		m_pPGTPanel->SetVisible(0);
		m_pPGTOver = 0;
		return 0;
	}

	m_pMessagePanel->SetMessage(g_pMessageStringTable[156], 2000);
	m_pPGTOver = 0;
	return 1;
}

/// Menu de contexto do jogador alvo, controle 643 (exige distância).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu643(unsigned int idwControlID, unsigned int idwEvent)
{
	if (!m_pPGTOver	|| 
		(float)BASE_GetDistance(
			(int)m_pMyHuman->m_vecPosition.x,
			(int)m_pMyHuman->m_vecPosition.y,
			(int)m_pPGTOver->m_vecPosition.x,
			(int)m_pPGTOver->m_vecPosition.y) > ((float)(g_pObjectManager->m_pCamera->m_fMaxCamLen - 11.0) + 6.0))
	{
		return 1;
	}

	m_pPGTOver = 0;
	if (m_pMyHuman->m_cDie == 1)
		return 1;

	RECT rc; 
	
	rc.left = 2601;
	rc.top = 1702;
	rc.right = 2652;
	rc.bottom = 1750;

	POINT pt;
	pt.x = (int)m_pMyHuman->m_vecPosition.x;
	pt.y = (int)m_pMyHuman->m_vecPosition.y;
	if (PtInRect(&rc, pt) == 1)
		return 1;

	auto pTradePanel = m_pTradePanel;
	if (!g_pObjectManager->m_stTrade.OpponentID || !pTradePanel || pTradePanel->IsVisible() != 1)
	{
		g_pObjectManager->m_stTrade.Header.Type = MSG_Trade_Opcode;
		g_pObjectManager->m_stTrade.Header.ID = m_pMyHuman->m_dwID;
		g_pObjectManager->m_stTrade.OpponentID = m_dwOpID;
		SendOneMessage((char*)&g_pObjectManager->m_stTrade, 156);

		m_dwOpID = 0;
		m_pPGTPanel->SetVisible(0);
		return 0;
	}

	m_pMessagePanel->SetMessage(g_pMessageStringTable[35], 2000);
	m_pMessagePanel->SetVisible(1, 1);
	return 1;
}

/// Menu de contexto do jogador alvo, controle 912 (guilda).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu912(unsigned int idwControlID, unsigned int idwEvent)
{
	if (!m_pPGTOver)
		return 0;

	if (!g_pCurrentScene)
		return 0;
	if (m_pPGTOver->m_usGuild)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[364], 2000);
		m_pMessagePanel->SetVisible(1, 1);
		return 0;
	}

	if (g_pObjectManager->m_stMobData.Coin >= 1000000)
	{
		MSG_STANDARDPARM2 stParm2{};
		stParm2.Header.Type = MSG_InviteGuild_Opcode;
		stParm2.Header.ID = m_pMyHuman->m_dwID;
		stParm2.Parm1 = m_pPGTOver->m_dwID;
		
		SendOneMessage((char*)&stParm2, sizeof(stParm2));
		m_pPGTPanel->SetVisible(0);
		m_pPGTOver = 0;
		return 0;
	}

	m_pMessagePanel->SetMessage(g_pMessageStringTable[155], 2000);
	m_pMessagePanel->SetVisible(1, 1);
	return 0;
}

/// Menu de contexto do jogador alvo, controles 913..915 (guilda).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu913(unsigned int idwControlID, unsigned int idwEvent)
{
	if (!g_pCurrentScene)
		return 0;

	if (m_pPGTOver != nullptr)
	{
		if (!m_pPGTOver->m_usGuild)
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[367], 2000);
			m_pMessagePanel->SetVisible(1, 1);
			return 0;
		}
		if (m_pPGTOver->m_usGuild != m_pMyHuman->m_usGuild)
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[365], 2000);
			m_pMessagePanel->SetVisible(1, 1);
			return 0;
		}
		if (m_pPGTOver->m_sGuildLevel >= 3 && m_pPGTOver->m_sGuildLevel <= 8)
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[366], 2000);
			m_pMessagePanel->SetVisible(1, 1);
			return 0;
		}
		if (g_pObjectManager->m_stMobData.Coin < 50000000)
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[155], 2000);
			m_pMessagePanel->SetVisible(1, 1);
			return 0;
		}
	}

	VisibleInputGuildName();
	m_pPGTPanel->SetVisible(0);
	return 0;
}

/// Menu de contexto do jogador alvo, controles 639/621/622/623 (pacote 0x39F).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu639(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pPGTOver)
	{
		MSG_STANDARDPARM2 stParm2{};
		stParm2.Header.Type = MSG_ReqRanking_Opcode;
		stParm2.Header.ID = m_pMyHuman->m_dwID;;
		stParm2.Parm1 = m_pPGTOver->m_dwID;

		switch (idwControlID)
		{
		case 0x27Fu:
			stParm2.Parm2 = 0;
			break;
		case 0x26Du:
			stParm2.Parm2 = 1;
			break;
		case 0x26Eu:
			stParm2.Parm2 = 2;
			break;
		case 0x26Fu:
			stParm2.Parm2 = 3;
			break;
		}

		SendOneMessage((char*)&stParm2, sizeof(stParm2));

		m_pPGTOver = 0;
		if (m_pPGTPanel)
			m_pPGTPanel->SetVisible(0);
	}
	return 0;
}

/// Distribuição de ponto especial 1 (controle 65754, `SpecialBonus`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_AddSpecial1(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	if (pMobData->SpecialBonus <= 0)
		return 0;

	uint8_t pkt20[20]{};
	const int res = tmclient_ui_eval_add_special(
		0,
		0,
		pMobData->SpecialBonus,
		pMobData->CurrentScore.Special[0],
		pMobData->Class,
		pMobData->CurrentScore.Level,
		m_pMyHuman->Is2stClass(),
		pMobData->LearnedSkill,
		static_cast<uint16_t>(m_pMyHuman->m_dwID),
		pkt20);
	if (res == 1)
	{
		SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	}
	else if (res == 2)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[39], 2000);
		m_pMessagePanel->SetVisible(1, 1);
	}
	return 1;
}

int TMFieldScene::OnControl_AddSpecial2(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	if (pMobData->SpecialBonus <= 0)
		return 0;

	uint8_t pkt20[20]{};
	const int res = tmclient_ui_eval_add_special(
		1,
		0,
		pMobData->SpecialBonus,
		pMobData->CurrentScore.Special[1],
		pMobData->Class,
		pMobData->CurrentScore.Level,
		m_pMyHuman->Is2stClass(),
		pMobData->LearnedSkill,
		static_cast<uint16_t>(m_pMyHuman->m_dwID),
		pkt20);
	if (res == 1)
	{
		SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	}
	else if (res == 2)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[39], 2000);
		m_pMessagePanel->SetVisible(1, 1);
	}
	return 1;
}

int TMFieldScene::OnControl_AddSpecial3(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	if (pMobData->SpecialBonus <= 0)
		return 0;

	uint8_t pkt20[20]{};
	const int res = tmclient_ui_eval_add_special(
		2,
		0,
		pMobData->SpecialBonus,
		pMobData->CurrentScore.Special[2],
		pMobData->Class,
		pMobData->CurrentScore.Level,
		m_pMyHuman->Is2stClass(),
		pMobData->LearnedSkill,
		static_cast<uint16_t>(m_pMyHuman->m_dwID),
		pkt20);
	if (res == 1)
	{
		SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	}
	else if (res == 2)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[39], 2000);
		m_pMessagePanel->SetVisible(1, 1);
	}
	return 1;
}

int TMFieldScene::OnControl_AddSpecial4(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	if (pMobData->SpecialBonus <= 0)
		return 0;

	uint8_t pkt20[20]{};
	const int res = tmclient_ui_eval_add_special(
		3,
		0,
		pMobData->SpecialBonus,
		pMobData->CurrentScore.Special[3],
		pMobData->Class,
		pMobData->CurrentScore.Level,
		m_pMyHuman->Is2stClass(),
		pMobData->LearnedSkill,
		static_cast<uint16_t>(m_pMyHuman->m_dwID),
		pkt20);
	if (res == 1)
	{
		SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	}
	else if (res == 2)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[39], 2000);
		m_pMessagePanel->SetVisible(1, 1);
	}
	return 1;
}

/// Clique na lista de party (controle 475138; `idwEvent` = índice do item).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PartyListClick(unsigned int idwControlID, unsigned int idwEvent, unsigned int dwServerTime, int cktrans)
{
	auto pPartyList = m_pPartyList;
	auto pPartyItem = (SListBoxPartyItem*)pPartyList->GetItem(idwEvent);

	if (pPartyItem && pPartyItem->m_nState == 1 && !pPartyList->m_bRButton)
	{
		MSG_CNFParty2 stCNFParty2{};
		stCNFParty2.Header.ID = m_pMyHuman->m_dwID;
		stCNFParty2.Header.Type = MSG_CNFParty2_Opcode;
		stCNFParty2.LeaderID = pPartyItem->m_dwCharID;
		
		snprintf(stCNFParty2.LeaderName, sizeof(stCNFParty2.LeaderName), "%s", pPartyItem->GetText());

		auto pHuman = (TMHuman*)g_pObjectManager->GetHumanByID(pPartyItem->m_dwCharID);
		if (pHuman)
			pHuman->m_bParty = 1;

		SendOneMessage((char*)&stCNFParty2, sizeof(stCNFParty2));
	}
	else if (pPartyItem	&& g_pEventTranslator->m_bCtrl == 1	&& pPartyItem->m_bSelectEnable == 1	&& !pPartyList->m_bRButton)
	{
		int charId = pPartyItem->m_dwCharID;

		if (charId >= 0 && charId < 1000)
		{
			char szText[128]{};
			snprintf(szText, sizeof(szText), "%s", pPartyItem->GetText());
			m_pMessageBox->SetMessage(szText, 50001u, 0);
			m_pMessageBox->m_dwArg = pPartyItem->m_dwCharID;
			m_pMessageBox->SetVisible(1);
		}
	}
	else if (pPartyItem && pPartyList->m_bRButton == 1)
	{
		const int selSlot = static_cast<int>(g_pObjectManager->m_cSelectShortSkill);
		if (selSlot < 0 || selSlot >= 20)
			return 1;
		const int skillId = static_cast<int>(g_pObjectManager->m_cShortSkill[selSlot]);
		if (skillId < 0 || skillId >= 248)
			return 1;
		int delay = g_pSpell[skillId].Delay;
		if (m_nMySanc >= 9 && delay >= 2)
			--delay;
		if (m_pMyHuman->m_DilpunchJewel == 1)
			--delay;
		if (delay < 1)
			delay = 1;
		if (dwServerTime < m_dwSkillLastTime[skillId] + 1000 * delay)
			return 1;

		int Special = m_pMyHuman->m_stScore.Level;
		int classId = skillId - 24 * g_pObjectManager->m_stMobData.Class;
		if (skillId < 96)
		{
			const int spIdx = (classId >= 0) ? (classId / 8 + 1) : -1;
			Special = (spIdx >= 0 && spIdx < 4) ? g_pObjectManager->m_stMobData.CurrentScore.Special[spIdx] : 0;
		}

		if (BASE_GetManaSpent(skillId, g_pObjectManager->m_stMobData.SaveMana, Special) > g_pObjectManager->m_stMobData.CurrentScore.Mp)
		{
			auto ipNewItem = new SListBoxItem(g_pMessageStringTable[30],
				0xFFFFAAAA,
				0.0,
				0.0,
				300.0f,
				16.0f,
				0,
				0x77777777,
				1,
				0);

			auto pChatList = m_pChatList;

			if (pChatList && ipNewItem)
				pChatList->AddItem(ipNewItem);

			GetSoundAndPlay(33, 0, 0);

			return 1;
		}

		if (dwServerTime > m_dwOldAttackTime + 1000	&& skillId == 42 && pPartyItem->m_dwCharID == m_pMyHuman->m_dwID)
		{
			m_pMessagePanel->SetMessage(g_pMessageStringTable[40], 1000);
			m_pMessagePanel->SetVisible(1, 1);
			return 1;
		}

		if (dwServerTime > m_dwOldAttackTime + 1000
			&& (skillId == 25
				|| skillId == 27
				|| skillId == 42
				|| skillId == 43
				|| skillId == 44
				|| skillId == 45
				|| skillId == 13))
		{
			if (skillId != 42)
			{
				auto pHuman = (TMHuman*)g_pObjectManager->GetHumanByID(pPartyItem->m_dwCharID);

				if (!pHuman)
					return 1;
				if (!pHuman->m_bParty)
					return 1;

				int x1 = (int)m_pMyHuman->m_vecPosition.x;
				int y1 = (int)m_pMyHuman->m_vecPosition.y;
				if (m_stMoveStop.NextX)
				{
					x1 = m_stMoveStop.NextX;
					y1 = m_stMoveStop.NextY;
				}

				int x2 = (int)pHuman->m_vecPosition.x;
				int y2 = (int)pHuman->m_vecPosition.y;

				int distance = BASE_GetDistance(x1, y1, x2, y2);
				int range = cktrans + g_pSpell[skillId].Range;

				int ty = y2;
				int tx = x2;

				BASE_GetHitPosition(x1, y1, &tx, &ty, (char*)m_HeightMapData, 8);
				if (distance > range || tx != x2 || ty != y2)
					return 1;

				int my_att = g_pAttribute[y1 / 4][x1 / 4];
				int other_att = g_pAttribute[y2 / 4][x2 / 4];
				if (!(my_att & 0x40))
				{
					if (other_att & 0x40)
						return 1;
				}
			}

			MSG_Attack stAttack{};
			stAttack.Header.Type = MSG_Attack_Multi_Opcode;
			stAttack.Header.ID = m_pMyHuman->m_dwID;
			stAttack.AttackerID = m_pMyHuman->m_dwID;
			stAttack.PosX = (int)m_pMyHuman->m_vecPosition.x;
			stAttack.PosY = (int)m_pMyHuman->m_vecPosition.y;
			stAttack.CurrentMp = -1;
			stAttack.SkillIndex = skillId;
			stAttack.SkillParm = 0;
			stAttack.Motion = -1;
			stAttack.Dam[0].TargetID = pPartyItem->m_dwCharID;
			stAttack.Dam[0].Damage = -1;
			stAttack.TargetX = (int)m_pMyHuman->m_vecPosition.x;
			stAttack.TargetY = (int)m_pMyHuman->m_vecPosition.y;
			if (m_stMoveStop.NextX)
			{
				stAttack.PosX = m_stMoveStop.NextX;
				stAttack.TargetX = stAttack.PosX;
				stAttack.PosY = m_stMoveStop.NextY;
				stAttack.TargetY = stAttack.PosY;
			}
			SendOneMessage((char*)&stAttack, sizeof(stAttack));

			MSG_Attack localAttack{};
			memcpy(&localAttack, (char*)&stAttack, sizeof(localAttack));

			localAttack.Header.ID = m_dwID;
			localAttack.FlagLocal = 1;
			if (cktrans)
				localAttack.DoubleCritical |= 8u;

			OnPacketEvent(MSG_Attack_Multi_Opcode, (char*)&localAttack);
			m_dwOldAttackTime = dwServerTime;
			m_dwSkillLastTime[skillId] = dwServerTime;
		}
	}
	return 1;
}

/// Validação/abertura da venda automática (controle 667).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_AutoTrade667(unsigned int idwControlID, unsigned int idwEvent)
{
	int validItem = 1;
	for (int i = 0; i < 10; ++i)
	{
		if (m_stAutoTrade.Item[i].sIndex > 0)
			validItem = 0;
	}
	if (validItem == 1)
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[145], 2000);
		m_pMessagePanel->SetVisible(1, 1);
		return 1;
	}

	auto pButtonRun = (SButton*)m_pControlContainer->FindControl(667u);
	m_stAutoTrade.Header.Type = MSG_AutoTrade_Opcode;
	m_stAutoTrade.TargetID = m_pMyHuman->m_dwID;
	SendOneMessage((char*)&m_stAutoTrade, sizeof(m_stAutoTrade));

	auto pButtonCancel = (SButton*)m_pControlContainer->FindControl(668u);
	if (pButtonRun)
		pButtonRun->SetVisible(0);
	if (pButtonCancel)
		pButtonCancel->SetVisible(1);

	auto pAutoTrade =  m_pAutoTrade;
	if (pAutoTrade && pAutoTrade->IsVisible() == 1)
	{
		m_pCargoPanel->SetVisible(0);
		m_pCargoPanel1->SetVisible(0);

		pAutoTrade->SetRealPos((float)g_pDevice->m_dwScreenWidth - pAutoTrade->m_nWidth, 0.0f);
	}

	return 1;
}

/// Botão de gold do baú (`B_CARGO_MONEY`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_CargoMoney(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pMyHuman->m_cDie == 1)
		return 1;

	if (!m_pAutoTrade || m_pAutoTrade->IsVisible() != 1)
	{
		auto pText = static_cast<SText*>(m_pControlContainer->FindControl(T_INPUT_GOLD));

		if (m_pCargoPanel->IsVisible() == 1)
		{
			m_nCoinMsgType = 2;
			pText->SetText(g_pMessageStringTable[138], 0);
			m_pControlContainer->SetFocusedControl(m_pControlContainer->FindControl(E_INPUT_GOLD));
			m_pInputGoldPanel->SetVisible(1);
			m_pChatSelectPanel->SetVisible(0);
		}
	}
	return 1;
}

/// Fechar inventário (`B_INV_CLOSE`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_InvClose(unsigned int idwControlID, unsigned int idwEvent)
{
	SetVisibleInventory();

	auto pEquipBtn = static_cast<SButton*>(m_pControlContainer->FindControl(B_EQUIP));

	pEquipBtn->SetSelected(m_pInvenPanel->m_bVisible);

	if (g_nKeyType == 1)
		m_pControlContainer->SetFocusedControl(m_pEditChat);

	return 0;
}

/// Fechar janela do personagem (`B_CHAR_CLOSE`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_CharClose(unsigned int idwControlID, unsigned int idwEvent)
{
	SetVisibleCharInfo();

	auto pCharBtn = static_cast<SButton*>(m_pControlContainer->FindControl(B_CHAR));

	pCharBtn->SetSelected(m_pCPanel->m_bVisible);

	if (g_nKeyType == 1)
		m_pControlContainer->SetFocusedControl(m_pEditChat);

	return 0;
}

/// Abrir/fechar janela do personagem (`B_CHAR`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_CharPanel(unsigned int idwControlID, unsigned int idwEvent)
{
	auto pATradePanel = static_cast<SPanel*>(m_pControlContainer->FindControl(TMP_ATRADE_PANEL));

	if (pATradePanel && pATradePanel->IsVisible())
		return 1;

	if (m_pShopPanel->IsVisible() == 1)
		return 1;

	if (m_pTradePanel->IsVisible() != 1)
	{
		auto pCharBtn = static_cast<SButton*>(m_pControlContainer->FindControl(B_CHAR));

		pCharBtn->SetSelected(pCharBtn->m_bSelected == 0);

		SetVisibleCharInfo();

		return 0;
	}

	return 1;
}

/// Sistema do modo CC (`B_CCMODE_SYSTEM`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_CCModeSystem(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pccmode->IsVisible())
	{
		m_pccmode->SetVisible(0);
	}
	else
	{
		m_pccmode->SetVisible(1);

		char szText[128]{};

		sprintf_s(szText, g_pMessageStringTable[476], g_GameAuto_hpValue, g_GameAuto_mountValue);

		auto pChatItem = new SListBoxItem(szText, 0xFFFFAAAA, 0.0f, 0.0f, 300.0f, 16.0f, 0, 0x77777777u, 1u, 0);

		if (pChatItem)
			m_pChatList->AddItem(pChatItem);
	}

	return 0;
}

int TMFieldScene::OnControl_CCModeMount(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(7, 0, false, true);
	return 0;
}

int TMFieldScene::OnControl_CCModeHP(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(5, 0, false, true);
	return 0;
}

int TMFieldScene::OnControl_CCModeMode(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(1, 0, true, false);
	return 0;
}

int TMFieldScene::GetChatBackdropStep() const
{
	if (!m_pChatBack)
		return 0;
	return tmclient_ui_chat_backdrop_step_from_color(m_pChatBack->m_GCPanel.dwColor);
}

void TMFieldScene::SetChatBackdropStep(int step)
{
	if (m_pChatBack)
		m_pChatBack->m_GCPanel.dwColor = tmclient_ui_chat_backdrop_color(step);
}

int TMFieldScene::OnControl_ChatListLight(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	static int s_nextStep = 0;
	if (m_pChatBack)
		m_pChatBack->m_GCPanel.dwColor = tmclient_ui_chat_backdrop_color(s_nextStep);
	s_nextStep = (s_nextStep + 1) % 5;
	return 0;
}

int TMFieldScene::OnControl_InvPage1(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(0, 0, g_pObjectManager->m_stMobData.Carry[60].sIndex, g_pObjectManager->m_stMobData.Carry[61].sIndex, tex4);
	for (int i = 0; i < 4; ++i)
	{
		m_bJPNBag[i] = (i == 0);
		m_pGridInvList[i]->SetVisible(i == 0 ? 1 : 0);
	}
	m_pGridInv = m_pGridInvList[0];
	m_pInvPageBtn1->SetTextureSetIndex(tex4[0]);
	m_pInvPageBtn2->SetTextureSetIndex(tex4[1]);
	m_pInvPageBtn3->SetTextureSetIndex(tex4[2]);
	m_pInvPageBtn4->SetTextureSetIndex(tex4[3]);
	return 0;
}

int TMFieldScene::OnControl_InvPage2(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(0, 1, g_pObjectManager->m_stMobData.Carry[60].sIndex, g_pObjectManager->m_stMobData.Carry[61].sIndex, tex4);
	for (int i = 0; i < 4; ++i)
	{
		m_bJPNBag[i] = (i == 1);
		m_pGridInvList[i]->SetVisible(i == 1 ? 1 : 0);
	}
	m_pGridInv = m_pGridInvList[1];
	m_pInvPageBtn1->SetTextureSetIndex(tex4[0]);
	m_pInvPageBtn2->SetTextureSetIndex(tex4[1]);
	m_pInvPageBtn3->SetTextureSetIndex(tex4[2]);
	m_pInvPageBtn4->SetTextureSetIndex(tex4[3]);
	return 0;
}

int TMFieldScene::OnControl_InvPage3(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(0, 2, g_pObjectManager->m_stMobData.Carry[60].sIndex, g_pObjectManager->m_stMobData.Carry[61].sIndex, tex4);
	for (int i = 0; i < 4; ++i)
	{
		m_bJPNBag[i] = (i == 2);
		m_pGridInvList[i]->SetVisible(i == 2 ? 1 : 0);
	}
	m_pGridInv = m_pGridInvList[2];
	m_pInvPageBtn1->SetTextureSetIndex(tex4[0]);
	m_pInvPageBtn2->SetTextureSetIndex(tex4[1]);
	m_pInvPageBtn3->SetTextureSetIndex(tex4[2]);
	m_pInvPageBtn4->SetTextureSetIndex(tex4[3]);
	return 0;
}

int TMFieldScene::OnControl_InvPage4(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(0, 3, g_pObjectManager->m_stMobData.Carry[60].sIndex, g_pObjectManager->m_stMobData.Carry[61].sIndex, tex4);
	for (int i = 0; i < 4; ++i)
	{
		m_bJPNBag[i] = (i == 3);
		m_pGridInvList[i]->SetVisible(i == 3 ? 1 : 0);
	}
	m_pGridInv = m_pGridInvList[3];
	m_pInvPageBtn1->SetTextureSetIndex(tex4[0]);
	m_pInvPageBtn2->SetTextureSetIndex(tex4[1]);
	m_pInvPageBtn3->SetTextureSetIndex(tex4[2]);
	m_pInvPageBtn4->SetTextureSetIndex(tex4[3]);
	return 0;
}

int TMFieldScene::OnControl_CargoPage1(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(1, 0, 0, 0, tex4);
	for (int i = 0; i < 3; ++i)
		m_pCargoGridList[i]->SetVisible(i == 0 ? 1 : 0);
	m_pCargoGrid = m_pCargoGridList[0];
	m_pStorePageBtn1->SetTextureSetIndex(tex4[0]);
	m_pStorePageBtn2->SetTextureSetIndex(tex4[1]);
	m_pStorePageBtn3->SetTextureSetIndex(tex4[2]);
	return 0;
}

int TMFieldScene::OnControl_CargoPage2(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(1, 1, 0, 0, tex4);
	for (int i = 0; i < 3; ++i)
		m_pCargoGridList[i]->SetVisible(i == 1 ? 1 : 0);
	m_pCargoGrid = m_pCargoGridList[1];
	m_pStorePageBtn1->SetTextureSetIndex(tex4[0]);
	m_pStorePageBtn2->SetTextureSetIndex(tex4[1]);
	m_pStorePageBtn3->SetTextureSetIndex(tex4[2]);
	return 0;
}

int TMFieldScene::OnControl_CargoPage3(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	int32_t tex4[4]{};
	tmclient_ui_eval_page_buttons(1, 2, 0, 0, tex4);
	for (int i = 0; i < 3; ++i)
		m_pCargoGridList[i]->SetVisible(i == 2 ? 1 : 0);
	m_pCargoGrid = m_pCargoGridList[2];
	m_pStorePageBtn1->SetTextureSetIndex(tex4[0]);
	m_pStorePageBtn2->SetTextureSetIndex(tex4[1]);
	m_pStorePageBtn3->SetTextureSetIndex(tex4[2]);
	return 0;
}

int TMFieldScene::OnControl_GuildOnOff(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	uint8_t pkt140[140]{};
	int8_t flag = static_cast<int8_t>(m_cGuildOnOff);
	if (tmclient_ui_encode_rps_or_guild(
		3,
		static_cast<uint16_t>(g_pObjectManager->m_dwCharID),
		m_pBtnGuildOnOff ? 1 : 0,
		(m_pBtnGuildOnOff && m_pBtnGuildOnOff->m_bSelected == 1) ? 1 : 0,
		&flag,
		pkt140) == 140)
	{
		m_cGuildOnOff = static_cast<char>(flag);
		SendOneMessage(reinterpret_cast<char*>(pkt140), sizeof(pkt140));
	}
	return 1;
}

/// Sair do jogo pelo menu do sistema (`B_SYS_QUIT`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_SysQuit(unsigned int idwControlID, unsigned int idwEvent)
{
	SetRunMode();
	if (g_dwStartQuitGameTime)
		return 1;

	g_dwStartQuitGameTime = g_pTimerManager->GetServerTime();

	MSG_STANDARDPARM stParm{};
	stParm.Header.ID = m_pMyHuman->m_dwID;
	stParm.Header.Type = MSG_SysQuit_Opcode;
	g_pSocketManager->SendOneMessage((char*)&stParm, sizeof(stParm));
	return 0;
}

/// Botão 1 da ajuda (`TMB_HELP_BUTTON1`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_HelpButton1(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pHelpInterface)
		m_pHelpInterface->SetVisible(1);
	if (m_pHelpList[1])
		m_pHelpList[1]->SetVisible(0);
	if (m_pHelpList[2])
		m_pHelpList[2]->SetVisible(0);
	if (m_pHelpList[3])
		m_pHelpList[3]->SetVisible(0);
	return 1;
}

/// Botão 2 da ajuda (`TMB_HELP_BUTTON2`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_HelpButton2(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pHelpInterface)
		m_pHelpInterface->SetVisible(0);
	if (m_pHelpList[1])
		m_pHelpList[1]->SetVisible(1);
	if (m_pHelpList[2])
		m_pHelpList[2]->SetVisible(0);
	if (m_pHelpList[3])
		m_pHelpList[3]->SetVisible(0);
	return 1;
}

/// Botão 3 da ajuda (`TMB_HELP_BUTTON3`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_HelpButton3(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pHelpInterface)
		m_pHelpInterface->SetVisible(0);
	if (m_pHelpList[1])
		m_pHelpList[1]->SetVisible(0);
	if (m_pHelpList[2])
		m_pHelpList[2]->SetVisible(1);
	if (m_pHelpList[3])
		m_pHelpList[3]->SetVisible(0);
	return 1;
}

/// Botão 4 da ajuda (`TMB_HELP_BUTTON4`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_HelpButton4(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pHelpInterface)
		m_pHelpInterface->SetVisible(0);
	if (m_pHelpList[1])
		m_pHelpList[1]->SetVisible(0);
	if (m_pHelpList[2])
		m_pHelpList[2]->SetVisible(0);
	if (m_pHelpList[3])
		m_pHelpList[3]->SetVisible(1);
	if (m_pHelpMemo)
		m_pHelpMemo->SetVisible(0);
	if (g_pObjectManager)
		g_pObjectManager->m_bHasUnreadMemo = 0;
	return 1;
}

int TMFieldScene::OnControl_CCPotion(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	ApplyCCMutation(9, 0, false, false);
	return 1;
}

/// Alterna barra de atalhos de skill 1 (`B_SHORTSKILL_TGL1`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ShortSkillToggle1(unsigned int idwControlID, unsigned int idwEvent)
{
	m_pGridSkillBelt2->SetVisible(1);
	m_pGridSkillBelt3->SetVisible(0);

	m_pShortSkillTglBtn1->SetSelected(1);
	m_pShortSkillTglBtn2->SetSelected(0);

	GetSoundAndPlay(53, 0, 0);
	
	m_pControlContainer->SetFocusedControl(0);
	m_pShortSkill_Txt->SetText((char*)"1", 0);
	OnKeyShortSkill(49, 0);
	m_bSkillBeltSwitch = 0;

	return 0;
}

/// Alterna barra de atalhos de skill 2 (`B_SHORTSKILL_TGL2`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ShortSkillToggle2(unsigned int idwControlID, unsigned int idwEvent)
{
	m_pGridSkillBelt2->SetVisible(0);
	m_pGridSkillBelt3->SetVisible(1);

	m_pShortSkillTglBtn1->SetSelected(0);
	m_pShortSkillTglBtn2->SetSelected(1);

	GetSoundAndPlay(53, 0, 0);

	m_pControlContainer->SetFocusedControl(0);
	m_pShortSkill_Txt->SetText((char*)"2", 0);
	OnKeyShortSkill(49, 0);
	m_bSkillBeltSwitch = 1;

	return 0;
}

/// Alterna o filtro de chat geral (controle 65677).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ChatGeneralToggle(unsigned int idwControlID, unsigned int idwEvent)
{
	m_pChatGeneral->m_bSelected = m_pChatGeneral->m_bSelected == 0;
	m_pChatGeneral_C->m_bSelected = m_pChatGeneral->m_bSelected == 0;
	m_pChatGeneral->Update();
	m_pChatGeneral_C->Update();

	char szText[128]{};
	if (m_pChatGeneral->m_bSelected)
		sprintf(szText, "%s%s", g_pMessageStringTable[452], g_pMessageStringTable[446]);
	else
		sprintf(szText, "%s%s", g_pMessageStringTable[452], g_pMessageStringTable[447]);

	auto ipNewItem = new SListBoxItem(szText, 0xFFCCAAFF, 0.0, 0.0, 280.0f, 16.0f, 0, 0x77777777u, 1u, 0);

	auto pChatList = (SListBox*)m_pControlContainer->FindControl(65667);;
	if (ipNewItem && pChatList)
		pChatList->AddItem(ipNewItem);

	return 0;
}

/// Seleção de servidor na lista para troca de canal (controle 12289).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ServerListSelect(unsigned int idwControlID, unsigned int idwEvent, unsigned int dwServerTime)
{
	SListBoxServerItem* pItem = (SListBoxServerItem*)m_pServerList->GetItem(idwEvent);
	if (pItem->m_nCurrent < 500)
	{
		m_nServerMove = idwEvent + 1;
		m_dwLastTeleport = dwServerTime;
		m_cLastTeleport = 1;
	}
	else
	{
		m_pMessagePanel->SetMessage(g_pMessageStringTable[25], 4000);
		m_pMessagePanel->SetVisible(1, 1);
	}
	return 1;
}

int TMFieldScene::OnControl_PlayerMenu642(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	uint8_t vis16[16]{};
	tmclient_ui_eval_player_submenu(
		0,
		m_pMyHuman != nullptr ? 1 : 0,
		m_pMyHuman ? m_pMyHuman->m_usGuild : 0,
		m_pMyHuman ? m_pMyHuman->m_sGuildLevel : 0,
		m_pPGTOver != nullptr ? 1 : 0,
		m_pPGTOver ? m_pPGTOver->m_usGuild : 0,
		m_pPGTOver ? m_pPGTOver->m_sGuildLevel : 0,
		vis16);

	m_pBtnPGTGuild->SetVisible(vis16[0]);
	m_pBtnPGTParty->SetVisible(vis16[1]);
	m_pBtnPGTTrade->SetVisible(vis16[2]);
	m_pBtnPGTChallenge->SetVisible(vis16[3]);
	m_pBtnPGT1_V_1->SetVisible(vis16[4]);
	m_pBtnPGT5_V_5->SetVisible(vis16[5]);
	m_pBtnPGT10_V_10->SetVisible(vis16[6]);
	m_pBtnPGTAll_V_All->SetVisible(vis16[7]);
	m_pBtnPGTGuildDrop->SetVisible(vis16[8]);
	m_pBtnPGTGuildWar->SetVisible(vis16[9]);
	m_pBtnPGTGuildAlly->SetVisible(vis16[10]);
	if (vis16[11])
		m_pBtnPGTGuildInvite->SetVisible(1);
	m_pBtnPGTGICommon->SetVisible(vis16[12]);
	m_pBtnPGTGIChief1->SetVisible(vis16[13]);
	m_pBtnPGTGIChief2->SetVisible(vis16[14]);
	m_pBtnPGTGIChief3->SetVisible(vis16[15]);
	return 0;
}

int TMFieldScene::OnControl_PlayerMenu863(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	m_pBtnPGTGuildDrop->SetVisible(0);
	m_pBtnPGTGuildWar->SetVisible(0);
	m_pBtnPGTGuildAlly->SetVisible(0);
	m_pBtnPGTGuildInvite->SetVisible(0);

	uint8_t vis16[16]{};
	if (!tmclient_ui_eval_player_submenu(
		1,
		m_pMyHuman != nullptr ? 1 : 0,
		m_pMyHuman ? m_pMyHuman->m_usGuild : 0,
		m_pMyHuman ? m_pMyHuman->m_sGuildLevel : 0,
		m_pPGTOver != nullptr ? 1 : 0,
		m_pPGTOver ? m_pPGTOver->m_usGuild : 0,
		m_pPGTOver ? m_pPGTOver->m_sGuildLevel : 0,
		vis16))
	{
		return 0;
	}
	m_pBtnPGTGICommon->SetVisible(vis16[12]);
	if (vis16[13])
	{
		m_pBtnPGTGIChief1->SetVisible(1);
		m_pBtnPGTGIChief2->SetVisible(1);
		m_pBtnPGTGIChief3->SetVisible(1);
	}
	return 0;
}

/// Menu de contexto do jogador alvo, controle 816 (mensagem 36).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu816(unsigned int idwControlID, unsigned int idwEvent)
{
	m_pPGTOver = 0;
	if (m_pMessageBox->IsVisible())
	{
		m_pPGTPanel->SetVisible(0);
		return 0;
	}
	m_pMessageBox->SetMessage(g_pMessageStringTable[36], 816u, 0);
	m_pMessageBox->m_dwArg = m_dwOpID;
	m_pMessageBox->SetVisible(1);
	return 1;
}

/// Menu de contexto do jogador alvo, controle 817 (mensagem 158).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu817(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pMessageBox->IsVisible())
	{
		m_pPGTPanel->SetVisible(0);
		return 0;
	}
	if (m_pPGTOver)
	{
		m_pMessageBox->SetMessage(g_pMessageStringTable[158], 817u, 0);
		m_pMessageBox->m_dwArg = m_pPGTOver->m_usGuild;
		m_pMessageBox->SetVisible(1);
		m_pPGTOver = 0;
	}
	return 1;
}

/// Menu de contexto do jogador alvo, controle 818.
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu818(unsigned int idwControlID, unsigned int idwEvent)
{
	m_pPGTOver = 0;

	if (m_pMessageBox->IsVisible())
	{
		m_pPGTPanel->SetVisible(0);
		return 0;
	}

	m_pMessageBox->SetMessage(g_pMessageStringTable[159], 818u, 0);
	m_pMessageBox->m_dwArg = m_dwOpID;
	m_pMessageBox->SetVisible(1);

	return 1;
}

/// Menu de contexto do jogador alvo, controle 862 (mensagem 221).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu862(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pMessageBox->IsVisible())
	{
		m_pPGTPanel->SetVisible(0);
		return 0;
	}
	if (m_pPGTOver)
	{
		m_pMessageBox->SetMessage(g_pMessageStringTable[221], 862, 0);
		m_pMessageBox->m_dwArg = m_pPGTOver->m_usGuild;
		m_pMessageBox->SetVisible(1);
		m_pPGTOver = 0;
	}
	return 1;
}

/// Menu de contexto do jogador alvo, controle 620.
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_PlayerMenu620(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_pPGTPanel)
	{
		m_pBtnPGTParty->SetVisible(0);
		m_pBtnPGTGuild->SetVisible(0);
		m_pBtnPGTTrade->SetVisible(0);
		m_pBtnPGTChallenge->SetVisible(0);
		m_pBtnPGT1_V_1->SetVisible(1);
		m_pBtnPGT5_V_5->SetVisible(1);
		m_pBtnPGT10_V_10->SetVisible(1);
		m_pBtnPGTAll_V_All->SetVisible(1);
		m_pPGTPanel->SetVisible(1);
		m_pBtnPGTGICommon->SetVisible(0);
		m_pBtnPGTGIChief1->SetVisible(0);
		m_pBtnPGTGIChief2->SetVisible(0);
		m_pBtnPGTGIChief3->SetVisible(0);
	}
	return 0;
}

int TMFieldScene::OnControl_RpsRock(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	uint8_t pkt160[160]{};
	if (tmclient_ui_encode_rps_or_guild(0, static_cast<uint16_t>(g_pObjectManager->m_dwCharID), 0, 0, nullptr, pkt160) == 160)
		SendOneMessage(reinterpret_cast<char*>(pkt160), sizeof(pkt160));
	m_pRPSGamePanel->SetVisible(0);
	return 0;
}

int TMFieldScene::OnControl_RpsPaper(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	uint8_t pkt160[160]{};
	if (tmclient_ui_encode_rps_or_guild(1, static_cast<uint16_t>(g_pObjectManager->m_dwCharID), 0, 0, nullptr, pkt160) == 160)
		SendOneMessage(reinterpret_cast<char*>(pkt160), sizeof(pkt160));
	m_pRPSGamePanel->SetVisible(0);
	return 0;
}

int TMFieldScene::OnControl_RpsScissors(unsigned int idwControlID, unsigned int idwEvent)
{
	(void)idwControlID;
	(void)idwEvent;
	uint8_t pkt160[160]{};
	if (tmclient_ui_encode_rps_or_guild(2, static_cast<uint16_t>(g_pObjectManager->m_dwCharID), 0, 0, nullptr, pkt160) == 160)
		SendOneMessage(reinterpret_cast<char*>(pkt160), sizeof(pkt160));
	m_pRPSGamePanel->SetVisible(0);
	return 0;
}

int TMFieldScene::OnControl_AddScore1(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	uint8_t pkt20[20]{};
	if (!tmclient_ui_eval_add_score(0, 0, pMobData->ScoreBonus, g_pEventTranslator->m_bCtrl, static_cast<uint16_t>(m_pMyHuman->m_dwID), pkt20))
		return 0;
	SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	return 1;
}

int TMFieldScene::OnControl_AddScore2(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	uint8_t pkt20[20]{};
	if (!tmclient_ui_eval_add_score(1, 0, pMobData->ScoreBonus, g_pEventTranslator->m_bCtrl, static_cast<uint16_t>(m_pMyHuman->m_dwID), pkt20))
		return 0;
	SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	return 1;
}

int TMFieldScene::OnControl_AddScore3(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	uint8_t pkt20[20]{};
	if (!tmclient_ui_eval_add_score(2, 0, pMobData->ScoreBonus, g_pEventTranslator->m_bCtrl, static_cast<uint16_t>(m_pMyHuman->m_dwID), pkt20))
		return 0;
	SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	return 1;
}

int TMFieldScene::OnControl_AddScore4(unsigned int idwControlID, unsigned int idwEvent, STRUCT_MOB* pMobData)
{
	(void)idwControlID;
	(void)idwEvent;
	if (m_pMyHuman->m_cDie == 1)
		return 1;
	uint8_t pkt20[20]{};
	if (!tmclient_ui_eval_add_score(3, 0, pMobData->ScoreBonus, g_pEventTranslator->m_bCtrl, static_cast<uint16_t>(m_pMyHuman->m_dwID), pkt20))
		return 0;
	SendOneMessage(reinterpret_cast<char*>(pkt20), sizeof(pkt20));
	return 1;
}

/// Abre a lista de chat e pede o pacote 0x37E (controle 475139).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_ChatListOpen(unsigned int idwControlID, unsigned int idwEvent)
{
	if (!m_pChatListPanel->IsVisible())
	{
		MSG_STANDARDPARM stParm{};
		stParm.Header.Type = MSG_RemoveParty_Opcode;
		stParm.Header.ID = m_pMyHuman->m_dwID;
		stParm.Parm = 0;

		SendOneMessage((char*)&stParm, sizeof(stParm));

		m_pPartyPanel->SetVisible(0);
	}
	return 1;
}

/// Confirmação da troca (controle 617, `MyCheck`).
/// @return Valor devolvido por OnControlEvent para este controle.
int TMFieldScene::OnControl_TradeCheck(unsigned int idwControlID, unsigned int idwEvent)
{
	if (m_dwLastCheckTime + 2000 <= g_pApp->m_pTimerManager->GetServerTime())
	{
		auto pButton = (SButton*)m_pControlContainer->FindControl(617u);
		pButton->m_bSelected = pButton->m_bSelected == 0;
		g_pObjectManager->m_stTrade.MyCheck = pButton->m_bSelected;

		MSG_Trade stTrade{};

		memcpy(&stTrade, &g_pObjectManager->m_stTrade, sizeof(stTrade));
		stTrade.Header.Type = MSG_Trade_Opcode;
		SendOneMessage((char*)&stTrade, sizeof(stTrade));

		m_dwLastCheckTime = g_pApp->m_pTimerManager->GetServerTime();
		return 0;
	}

	m_pMessagePanel->SetMessage(g_pMessageStringTable[41], 2000);
	m_pMessagePanel->SetVisible(1, 1);
	m_dwLastCheckTime = g_pApp->m_pTimerManager->GetServerTime();
	return 1;
}
