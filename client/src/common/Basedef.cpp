#include "core/pch.h"
#include "common/Basedef.h"
#include "common/tmclient_common_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "common/ItemEffect.h"
#include <WinInet.h>
#include <cctype>
#include <cstdlib>
#include <vector>

char g_pAffectTable[MAX_EFFECT_STRING_TABLE][24];
char g_pAffectSubTable[MAX_SUB_EFFECT_STRING_TABLE][24];
int g_pHitRate[1024];

HWND hWndMain;
char EncodeByte[4];
int g_nChannelWidth;
int g_nServerGroupNum;
char g_pServerList[MAX_SERVERGROUP][MAX_SERVERNUMBER][64];
int g_nSelServerWeather;
char g_pMessageStringTable[MAX_STRING][MAX_STRING_LENGTH];
STRUCT_ITEMLIST g_pItemList[MAX_ITEMLIST];
STRUCT_SPELL g_pSpell[MAX_SPELL_LIST];
STRUCT_INITITEM g_pInitItem[100];
int g_itemicon[6500];

STRUCT_GUILDZONE g_pGuildZone[MAX_GUILDZONE] =
{
    {0, 0, 2088, 2148, 2086, 2093, 2052, 2052, 2171, 2163, 197, 213, 238, 230, 205, 220, 228, 220, 5, 0}, // Armia
    {0, 0, 2531, 1700, 2494, 1707, 2432, 1672, 2675, 1767, 197, 149, 238, 166, 205, 157, 228, 157, 5, 0}, // Azran
    {0, 0, 2460, 1976, 2453, 2000, 2448, 1966, 2476, 2024, 141, 213, 182, 230, 146, 220, 173, 220, 5, 0}, // Erion
    {0, 0, 3614, 3124, 3652, 3122, 3605, 3090, 3690, 3260, 141, 149, 182, 166, 146, 157, 173, 157, 5, 0}, // Nippleheim
    {0, 0, 1066, 1760, 1050, 1706, 1036, 1700, 1072, 1760, 4000, 4000, 4010, 4010, 4005, 4005, 4005, 4005, 5, 0} // Noatum
};

namespace {
std::vector<uint8_t> ReadAllFileBytes(FILE* fp)
{
    std::vector<uint8_t> out;
    if (!fp)
        return out;
    uint8_t chunk[4096];
    for (;;)
    {
        const size_t n = fread(chunk, 1u, sizeof(chunk), fp);
        if (n > 0)
            out.insert(out.end(), chunk, chunk + n);
        if (n < sizeof(chunk))
            break;
    }
    return out;
}
} // namespace

float BASE_ScreenResize(float size)
{
    const uint32_t w = g_pDevice ? g_pDevice->m_dwScreenWidth : 800u;
    return tmclient_screen_resize(w, size);
}

void BASE_InitModuleDir()
{
    char String[256]{};
    GetModuleFileName(nullptr, String, sizeof(String));

    for (int i = static_cast<int>(strlen(String)) - 1; i > 0; --i)
    {
        if (String[i] == '\\')
        {
            String[i] = 0;
            break;
        }
    }

    SetCurrentDirectory(String);
}

void BASE_InitializeHitRate()
{
    tmclient_init_hit_rate(g_pHitRate);
}

int BASE_ReadMixList(const char* path, STRUCT_RESULT_ITEMLIST* result, STRUCT_NEED_ITEMLIST* need)
{
    memset(result, 0, sizeof(STRUCT_RESULT_ITEMLIST) * MAX_MIX_RESULT);
    memset(need, 0, sizeof(STRUCT_NEED_ITEMLIST) * MAX_MIX_NEED);

    FILE* fp = nullptr;
    fopen_s(&fp, path, "rb");
    if (!fp)
        return 0;

    const size_t nResult = fread(result, sizeof(STRUCT_RESULT_ITEMLIST), MAX_MIX_RESULT, fp);
    const size_t nNeed = fread(need, sizeof(STRUCT_NEED_ITEMLIST), MAX_MIX_NEED, fp);
    const bool bExtra = fgetc(fp) != EOF;
    fclose(fp);

    const size_t totalBytes = nResult * sizeof(STRUCT_RESULT_ITEMLIST) + nNeed * sizeof(STRUCT_NEED_ITEMLIST);
    if (!tmclient_is_valid_mixlist_size(totalBytes) || bExtra)
    {
        memset(result, 0, sizeof(STRUCT_RESULT_ITEMLIST) * MAX_MIX_RESULT);
        memset(need, 0, sizeof(STRUCT_NEED_ITEMLIST) * MAX_MIX_NEED);
        return 0;
    }
    return 1;
}

int BASE_ReadItemList()
{
    FILE* fp = nullptr;
    fopen_s(&fp, ".\\ItemList.bin", "rb");
    if (!fp)
    {
        MessageBoxA(0, "Can't read ItemList.bin", "ERROR", 0);
        return 0;
    }

    constexpr int size = static_cast<int>(sizeof(g_pItemList));
    int tsum{};
    if (fread(g_pItemList, size, 1u, fp) != 1u)
    {
        fclose(fp);
        return 0;
    }
    (void)fread(&tsum, 4u, 1u, fp);
    fclose(fp);

    tmclient_xor_5a(reinterpret_cast<uint8_t*>(g_pItemList), size);

    int Handle = _open(".\\ExtraItem.bin", _O_RDONLY | _O_BINARY, 0);
    if (Handle != -1)
    {
        long nFileSize = _filelength(Handle);
        if (nFileSize <= 0 || nFileSize % static_cast<long>(sizeof(STRUCT_ITEMLIST) + 2) != 0)
        {
            if (nFileSize < 0 || nFileSize % static_cast<long>(sizeof(STRUCT_ITEMLIST) + 2) != 0)
            {
                LOG_WRITELOG("ExtraItem.bin: %ld bytes nao e multiplo de %d; arquivo ignorado\n",
                    nFileSize, static_cast<int>(sizeof(STRUCT_ITEMLIST) + 2));
            }
            _close(Handle);
            return 1;
        }

        std::vector<uint8_t> extraBuf(static_cast<size_t>(nFileSize));
        int got = _read(Handle, extraBuf.data(), static_cast<unsigned int>(extraBuf.size()));
        _close(Handle);
        if (got > 0)
        {
            tmclient_apply_extra_items(
                reinterpret_cast<uint8_t*>(g_pItemList),
                extraBuf.data(),
                static_cast<size_t>(got));
        }
    }
    return 1;
}

int BASE_ReadSkillBin()
{
    constexpr int size = static_cast<int>(sizeof(STRUCT_SPELL) * MAX_SPELL_LIST);
    int tsum = 0;

    FILE* fp = nullptr;
    fopen_s(&fp, SkillData_Path, "rb");
    if (fp != nullptr)
    {
        (void)fread(g_pSpell, size, 1, fp);
        (void)fread(&tsum, sizeof(tsum), 1, fp);
        fclose(fp);
    }
    else
    {
        MessageBox(0, "Can't read SkillData.bin", "ERROR", MB_OK);
        return FALSE;
    }

    (void)BASE_GetSum2(reinterpret_cast<char*>(g_pSpell), size);
    tmclient_xor_5a(reinterpret_cast<uint8_t*>(g_pSpell), size);
    return TRUE;
}

int BASE_ReadInitItem()
{
    return 1;
}

void BASE_InitialItemRePrice()
{
    tmclient_initial_item_reprice_raw(reinterpret_cast<uint8_t*>(g_pItemList));
}

int BASE_GetSum(char* p, int size)
{
    return tmclient_get_sum(reinterpret_cast<const uint8_t*>(p), size);
}

int BASE_GetSum2(char* p, int size)
{
    return tmclient_get_sum2(reinterpret_cast<const uint8_t*>(p), size);
}

int BASE_ReadMessageBin()
{
    FILE* pFile = nullptr;
    fopen_s(&pFile, Strdef_Path, "rb");
    if (!pFile)
    {
        memset(g_pMessageStringTable, 0, sizeof(g_pMessageStringTable));
        return 0;
    }
    const auto raw = ReadAllFileBytes(pFile);
    fclose(pFile);
    return tmclient_decode_message_bin_raw(
        raw.data(),
        raw.size(),
        reinterpret_cast<uint8_t*>(g_pMessageStringTable));
}

void BASE_InitEffectString()
{
    FILE* fpEffectString = nullptr;
    fopen_s(&fpEffectString, EffectString_Path, "rt");
    if (fpEffectString)
    {
        const auto raw = ReadAllFileBytes(fpEffectString);
        fclose(fpEffectString);
        tmclient_read_effect_string_stream(raw.data(), raw.size(), g_pAffectTable, true, MAX_EFFECT_STRING_TABLE);
    }

    FILE* fpEffectSubString = nullptr;
    fopen_s(&fpEffectSubString, EffectSubString_Path, "rt");
    if (fpEffectSubString)
    {
        const auto raw = ReadAllFileBytes(fpEffectSubString);
        fclose(fpEffectSubString);
        tmclient_read_effect_string_stream(raw.data(), raw.size(), g_pAffectSubTable, false, MAX_SUB_EFFECT_STRING_TABLE);
    }
}

int BASE_InitializeBaseDef()
{
    int ret = BASE_InitializeServerList() & 1;
    ret = BASE_ReadSkillBin() & ret;
    ret = BASE_ReadItemList() & ret;
    ret = BASE_ReadInitItem() & ret;
    ret = BASE_InitializeAttribute() & ret;

    BASE_InitialItemRePrice();
    return ret;
}

void BASE_ReadItemPrice()
{
    FILE* fp = nullptr;
    fopen_s(&fp, ItemPrice_Path, "rb");
    if (!fp)
        return;
    const auto raw = ReadAllFileBytes(fp);
    fclose(fp);
    tmclient_apply_item_price_stream_raw(
        raw.data(),
        raw.size(),
        reinterpret_cast<uint8_t*>(g_pItemList));
}

void BASE_UnderBarToSpace(char* szStr)
{
    tmclient_underbar_to_space(reinterpret_cast<uint8_t*>(szStr));
}

int BASE_ParseUserCount(const char* szPage, int* pnUserCount, int nMax, int* pnWeek, int* pnDay)
{
    return tmclient_parse_user_count(
        reinterpret_cast<const uint8_t*>(szPage),
        pnUserCount,
        nMax,
        pnWeek,
        pnDay);
}

int BASE_GetHttpRequest(char* httpname, char* Request, int MaxBuffer)
{
    if (!Request || MaxBuffer <= 0)
        return 0;

    auto hSession = InternetOpen("DerustClient/1.0", 0, 0, 0, 0);
    if (!hSession)
        return 0;

    auto hHttpFile = InternetOpenUrl(hSession, httpname, 0, 0, 0x4000000u, 0);
    if (!hHttpFile)
    {
        GetLastError();
        InternetCloseHandle(hSession);
        return 0;
    }

    DWORD maxRead = static_cast<DWORD>(MaxBuffer - 1);
    if (maxRead > 1023u)
        maxRead = 1023u;

    DWORD dwBytesRead = 0;
    InternetReadFile(hHttpFile, Request, maxRead, &dwBytesRead);
    InternetCloseHandle(hHttpFile);
    if (dwBytesRead > maxRead)
        dwBytesRead = maxRead;

    Request[dwBytesRead] = 0;
    InternetCloseHandle(hSession);
    return 1;
}

int BASE_GetWeekNumber()
{
    time_t now = 0;
    time(&now);
    return tmclient_get_week_number(static_cast<int64_t>(now));
}

int ReadItemicon()
{
    FILE* fpBin = nullptr;
    fopen_s(&fpBin, ItemIcon_Path, "rb");
    if (fpBin)
    {
        (void)fread(g_itemicon, sizeof(g_itemicon), 1u, fpBin);
        fclose(fpBin);
    }
    return 1;
}

void ReadItemName()
{
    FILE* fpBin = nullptr;
    fopen_s(&fpBin, ItemName_Path, "rb");
    if (!fpBin)
        return;
    const auto raw = ReadAllFileBytes(fpBin);
    fclose(fpBin);
    tmclient_apply_item_name_stream_raw(
        raw.data(),
        raw.size(),
        reinterpret_cast<uint8_t*>(g_pItemList));
}

void ReadUIString()
{
    FILE* pFile = nullptr;
    fopen_s(&pFile, UIString_Path, "rt");
    if (!pFile)
        return;
    const auto raw = ReadAllFileBytes(pFile);
    fclose(pFile);
    tmclient_read_ui_string_stream(raw.data(), raw.size(), g_UIString);
}

char ReadNameFiltraDataBase() { return 1; }
char ReadChatFiltraDataBase() { return 1; }
void EnableSysKey() {}
bool CheckOS() { return false; }
void DisableSysKey() {}

int IsClearString(char* str, int target)
{
    return tmclient_is_clear_string(reinterpret_cast<const uint8_t*>(str), target);
}

int IsClearString2(char* str, int nTarget)
{
    return tmclient_is_clear_string2(reinterpret_cast<const uint8_t*>(str), nTarget);
}

int BASE_InitializeServerList()
{
    FILE* fpBin = nullptr;
    fopen_s(&fpBin, "./serverlist.bin", "rb");
    if (fpBin)
    {
        memset(&g_pServerList, 0, sizeof(g_pServerList));
        (void)fread(g_pServerList, 0x6E, 0x40u, fpBin);
        fclose(fpBin);

        tmclient_decode_server_list(reinterpret_cast<uint8_t*>(g_pServerList), sizeof(g_pServerList));
        return 1;
    }
    return 0;
}

char BASE_CheckValidString(char* name)
{
    return static_cast<char>(tmclient_check_valid_string(reinterpret_cast<const uint8_t*>(name)));
}

char* BASE_TransCurse(char* sz)
{
    return reinterpret_cast<char*>(tmclient_trans_curse(
        reinterpret_cast<uint8_t*>(sz),
        reinterpret_cast<const uint8_t*>(g_pCurseList.pCurseList),
        g_pCurseList.dnum));
}

int BASE_ReadTOTOList(char*)
{
    return 0;
}

char BASE_CheckChatValid(const char* Chat)
{
    return static_cast<char>(tmclient_check_chat_valid(reinterpret_cast<const uint8_t*>(Chat)));
}

int BASE_WrapChatText(const char* szText, size_t nMaxLineLen, char (*pOutLines)[128], int nMaxLines)
{
    return tmclient_wrap_chat_text(reinterpret_cast<const uint8_t*>(szText), nMaxLineLen, pOutLines, nMaxLines);
}

char CheckGuildName(const char* GuildName, bool bSubguild)
{
    return static_cast<char>(tmclient_check_guild_name(reinterpret_cast<const uint8_t*>(GuildName), bSubguild));
}

bool ParseItemHelpLine(const char* szLine, unsigned int* pOutColor, char* szOutHelp, size_t nHelpCap)
{
    return tmclient_parse_item_help_line(
        reinterpret_cast<const uint8_t*>(szLine),
        pOutColor,
        reinterpret_cast<uint8_t*>(szOutHelp),
        nHelpCap);
}

int ReadItemHelpStream(FILE* fp, STRUCT_ITEMHELP* pOutTable, int nMaxIndex)
{
    if (!fp || !pOutTable || nMaxIndex <= 0)
        return 0;
    const auto raw = ReadAllFileBytes(fp);
    return tmclient_read_item_help_stream(
        raw.data(),
        raw.size(),
        reinterpret_cast<uint8_t*>(pOutTable),
        nMaxIndex);
}

int ReadMixHelpStream(FILE* fp, STRUCT_MIXHELP* pOutTable, int nMaxIndex)
{
    if (!fp || !pOutTable || nMaxIndex <= 0)
        return 0;
    const auto raw = ReadAllFileBytes(fp);
    return tmclient_read_mix_help_stream(
        raw.data(),
        raw.size(),
        reinterpret_cast<uint8_t*>(pOutTable),
        nMaxIndex);
}

bool GetItemIconSheetCoord(int nIconIndex, int nSheetWidth, int* pOutSheet, int* pOutStartX, int* pOutStartY, int* pOutSize)
{
    return tmclient_item_icon_sheet_coord(nIconIndex, nSheetWidth, pOutSheet, pOutStartX, pOutStartY, pOutSize);
}
