#define _CRT_SECURE_NO_WARNINGS
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <imm.h>
#include <intrin.h>
#include <stdio.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include "legacy_cash_kr_map.h"
#include "material_npc_i18n.h"
#include "cashshop_package_data.h"
#include "dorothy_shop_data.h"

#pragma intrinsic(_ReturnAddress)

/* ============================================================================
 * Citris 60 无壳纯净版客户端核心模块 (Citris.dll)
 *
 * 设计目标：
 *   1. 导出 DNF.exe 静态导入符号 ?Citris@@YAXXZ，彻底替代原版 9.6MB 加壳模块，根治杀软误报；
 *   2. 剔除私服远控后门线程、自定义封包加密钩子与冗余监控桩，保留原版 2009 标准通信协议；
 *   3. 旁路 HackShield 反作弊、韩国崩溃上报外连与非韩语系统地区（"82"）限制，修复空队列解引用崩溃；
 *   4. 同时支持 Citris 加密头 Script.pvf 与标准 GUID 头 Script.pvf 客户端原生直读；
 *   5. 完整支持 citris.ini 多语言代码页、Fonts/ 私有字体挂载与 Strings/*.txt 外置词条包；
 *   6. 内建本地/局域网服务器地址重定向、原生 D3D8 窗口化及任意窗口分辨率鼠标坐标自适应缩放。
 * ============================================================================ */

/* 2009 Citris DNF.exe 构建指纹常量 */
#define DNF_IMAGE_BASE          0x00400000u
#define DNF_TIME_DATE_STAMP     1245993176u
#define DNF_ENTRY_POINT_RVA     0x0086043Fu

/* DNF.exe 内部 CRT 内存分配与释放函数（用于跨模块安全移交 PVF 缓冲区） */
typedef void *(__cdecl *DnfOperatorNewFn)(size_t size);
typedef void  (__cdecl *DnfFreeFn)(void *ptr);
#define DNF_FN_OPERATOR_NEW     ((DnfOperatorNewFn)0x00C487F8)
#define DNF_FN_FREE             ((DnfFreeFn)0x00C5BC1F)

/* MSVC 8.0 (VS2005) std::basic_string<char> 内存布局（28 字节） */
#pragma pack(push, 4)
typedef struct Msvc80String
{
    void * allocator_proxy;
    union
    {
        char  buf[16];
        char *ptr;
    } bx;
    DWORD size;
    DWORD res;
} Msvc80String;
#pragma pack(pop)

/* 全局运行配置与状态 */
static INIT_ONCE        g_initOnce = INIT_ONCE_STATIC_INIT;
static CRITICAL_SECTION g_logLock;
static CRITICAL_SECTION g_strLock;
static BOOL             g_locksReady = FALSE;
static HANDLE           g_logFile = INVALID_HANDLE_VALUE;

static wchar_t          g_clientDir[MAX_PATH] = {0};
static char             g_gameHost[64] = "127.0.0.1";
static unsigned short   g_gamePort = 17002;
static BOOL             g_windowed = TRUE;
static int              g_screenWidth = 1280;
static int              g_screenHeight = 960;
static int              g_lang = 3;
static UINT             g_langCodePage = 936;
static DWORD            g_langCharSet = GB2312_CHARSET;
static int              g_stringPack = 1;
static char             g_pvfKeyHex[33] = "00000000000000000000000000000000";

static volatile LONG    g_backBufWidth = 640;
static volatile LONG    g_backBufHeight = 480;
static HWND             g_mainGameHwnd = NULL;
static HINSTANCE        g_selfInstance = NULL;

/* 内嵌 5 语种 LZNT1 压缩 dnf.str 资源 ID（对应 Lang=0..4） */
#define IDR_DNF_STR_BASE          200u
/* 内嵌商城礼包与内含装扮国服简体中文汉化表资源 ID（LZ5S + LZNT1 压缩） */
#define IDR_CASHSHOP_ZH_CN        205u
#define CASHSHOP_FLAG_SUFFIX_ONLY 0x8000u
#define LZNT1_FORMAT_STD          2u

/* ============================================================================
 * 日志与路径工具函数
 * ============================================================================ */

static void write_log(const char *fmt, ...)
{
    char buf[1024];
    SYSTEMTIME st;
    int prefix, n;
    DWORD written = 0;
    va_list args;

    if (g_logFile == INVALID_HANDLE_VALUE || !g_locksReady)
        return;

    GetLocalTime(&st);
    prefix = snprintf(buf, sizeof(buf), "%02u:%02u:%02u [CitrisClean] ",
                      st.wHour, st.wMinute, st.wSecond);
    if (prefix < 0 || prefix >= (int)sizeof(buf) - 4)
        return;

    va_start(args, fmt);
    n = vsnprintf(buf + prefix, sizeof(buf) - (size_t)prefix - 3, fmt, args);
    va_end(args);
    if (n < 0)
        return;

    n += prefix;
    if (n > (int)sizeof(buf) - 3)
        n = (int)sizeof(buf) - 3;
    buf[n++] = '\r';
    buf[n++] = '\n';
    buf[n] = '\0';

    EnterCriticalSection(&g_logLock);
    WriteFile(g_logFile, buf, (DWORD)n, &written, NULL);
    LeaveCriticalSection(&g_logLock);
}

static BOOL file_exists_w(const wchar_t *path)
{
    DWORD attr;
    if (!path || !path[0])
        return FALSE;
    attr = GetFileAttributesW(path);
    return (attr != INVALID_FILE_ATTRIBUTES) && ((attr & FILE_ATTRIBUTE_DIRECTORY) == 0);
}

static void build_client_path(const wchar_t *relPath, wchar_t *outPath)
{
    while (relPath && (*relPath == L'\\' || *relPath == L'/'))
        ++relPath;
    _snwprintf_s(outPath, MAX_PATH, _TRUNCATE, L"%s%s", g_clientDir, relPath ? relPath : L"");
}

static BOOL is_valid_hex32(const char *s)
{
    int i;
    if (!s)
        return FALSE;
    for (i = 0; i < 32; ++i)
    {
        char c = s[i];
        BOOL ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
        if (!ok)
            return FALSE;
    }
    return s[32] == '\0';
}

static void apply_lang_mapping(int lang)
{
    g_lang = lang;
    switch (lang)
    {
    case 0: /* 英文 */
        g_langCodePage = 1252;
        g_langCharSet = ANSI_CHARSET;
        break;
    case 1: /* 韩文 */
        g_langCodePage = 949;
        g_langCharSet = HANGEUL_CHARSET;
        break;
    case 2: /* 繁体中文 */
        g_langCodePage = 950;
        g_langCharSet = CHINESEBIG5_CHARSET;
        break;
    case 4: /* 日文 */
        g_langCodePage = 932;
        g_langCharSet = SHIFTJIS_CHARSET;
        break;
    case 3: /* 简体中文（默认） */
    default:
        g_lang = 3;
        g_langCodePage = 936;
        g_langCharSet = GB2312_CHARSET;
        break;
    }
}

static void load_configuration(HINSTANCE selfMod)
{
    wchar_t citrisIni[MAX_PATH] = {0};
    wchar_t localIni[MAX_PATH] = {0};
    wchar_t logPath[MAX_PATH] = {0};
    wchar_t uiTxtPath[MAX_PATH] = {0};
    char envBuf[128] = {0};

    if (GetEnvironmentVariableW(L"CITRIS_CLIENT_DIR", g_clientDir, MAX_PATH) == 0 || !g_clientDir[0])
    {
        wchar_t *slash;
        if (!GetModuleFileNameW(NULL, g_clientDir, MAX_PATH) || !g_clientDir[0])
            GetModuleFileNameW(selfMod, g_clientDir, MAX_PATH);
        slash = wcsrchr(g_clientDir, L'\\');
        if (slash)
            *(slash + 1) = L'\0';
        else
            wcscpy_s(g_clientDir, MAX_PATH, L".\\");
    }
    else
    {
        size_t len = wcslen(g_clientDir);
        if (len > 0 && g_clientDir[len - 1] != L'\\' && g_clientDir[len - 1] != L'/' && len + 1 < MAX_PATH)
        {
            g_clientDir[len] = L'\\';
            g_clientDir[len + 1] = L'\0';
        }
    }

    build_client_path(L"citris-network.log", logPath);
    g_logFile = CreateFileW(logPath, FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                            NULL, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);

    build_client_path(L"citris.ini", citrisIni);
    build_client_path(L"citris_local.ini", localIni);
    build_client_path(L"Strings\\ui.txt", uiTxtPath);

    /* 默认启用外置词条包（若客户端目录存在 Strings\*.txt 则自动加载，缺失时平滑回退原 PVF + 内置 dnf.str） */
    (void)uiTxtPath;
    apply_lang_mapping(3);
    g_stringPack = 1;

    /* 读取原版格式 citris.ini [Settings] */
    if (file_exists_w(citrisIni))
    {
        wchar_t spRaw[32] = {0};
        int w = (int)GetPrivateProfileIntW(L"Settings", L"ScreenWidth", g_screenWidth, citrisIni);
        int h = (int)GetPrivateProfileIntW(L"Settings", L"ScreenHeight", g_screenHeight, citrisIni);
        int lang = (int)GetPrivateProfileIntW(L"Settings", L"Lang", g_lang, citrisIni);
        GetPrivateProfileStringW(L"Settings", L"StringPack", L"", spRaw, _countof(spRaw), citrisIni);

        if (w >= 640 && w <= 7680)
            g_screenWidth = w;
        if (h >= 480 && h <= 4320)
            g_screenHeight = h;

        apply_lang_mapping(lang);
        if (spRaw[0] != L'\0')
            g_stringPack = _wtoi(spRaw);
    }

    /* 读取本地适配配置 citris_local.ini [citris] */
    if (file_exists_w(localIni))
    {
        wchar_t hostW[64] = L"127.0.0.1";
        wchar_t keyW[64] = {0};
        UINT portVal = GetPrivateProfileIntW(L"citris", L"port", g_gamePort, localIni);
        UINT winVal = GetPrivateProfileIntW(L"citris", L"windowed", 1, localIni);
        GetPrivateProfileStringW(L"citris", L"host", L"127.0.0.1", hostW, _countof(hostW), localIni);
        GetPrivateProfileStringW(L"citris", L"pvf_key", L"", keyW, _countof(keyW), localIni);

        WideCharToMultiByte(CP_ACP, 0, hostW, -1, g_gameHost, sizeof(g_gameHost), NULL, NULL);
        if (portVal > 0 && portVal <= 65535)
            g_gamePort = (unsigned short)portVal;
        g_windowed = (winVal != 0);

        if (keyW[0])
        {
            char keyA[64] = {0};
            WideCharToMultiByte(CP_ACP, 0, keyW, -1, keyA, sizeof(keyA), NULL, NULL);
            if (is_valid_hex32(keyA))
                memcpy(g_pvfKeyHex, keyA, 33);
        }
    }

    /* 环境变量最高优先级覆盖 */
    if (GetEnvironmentVariableA("CITRIS_HOST", envBuf, sizeof(envBuf)) > 0 && envBuf[0])
        strncpy_s(g_gameHost, sizeof(g_gameHost), envBuf, _TRUNCATE);
    if (GetEnvironmentVariableA("CITRIS_PORT", envBuf, sizeof(envBuf)) > 0)
    {
        int p = atoi(envBuf);
        if (p > 0 && p <= 65535)
            g_gamePort = (unsigned short)p;
    }
    if (GetEnvironmentVariableA("CITRIS_WINDOWED", envBuf, sizeof(envBuf)) > 0)
        g_windowed = (strcmp(envBuf, "0") != 0);
    if (GetEnvironmentVariableA("CITRIS_SCREEN_WIDTH", envBuf, sizeof(envBuf)) > 0)
    {
        int w = atoi(envBuf);
        if (w >= 640 && w <= 7680)
            g_screenWidth = w;
    }
    if (GetEnvironmentVariableA("CITRIS_SCREEN_HEIGHT", envBuf, sizeof(envBuf)) > 0)
    {
        int h = atoi(envBuf);
        if (h >= 480 && h <= 4320)
            g_screenHeight = h;
    }
    if (GetEnvironmentVariableA("CITRIS_LANG", envBuf, sizeof(envBuf)) > 0)
        apply_lang_mapping(atoi(envBuf));
    if (GetEnvironmentVariableA("CITRIS_STRINGPACK", envBuf, sizeof(envBuf)) > 0)
        g_stringPack = atoi(envBuf);
    if (GetEnvironmentVariableA("CITRIS_PVF_KEY", envBuf, sizeof(envBuf)) > 0 && is_valid_hex32(envBuf))
        memcpy(g_pvfKeyHex, envBuf, 33);
}

/* ============================================================================
 * 内存补丁与跳板工具函数
 * ============================================================================ */

static BOOL patch_bytes(DWORD va, const BYTE *data, SIZE_T len)
{
    BYTE *dst = (BYTE *)(DWORD_PTR)va;
    DWORD oldProt = 0;
    if (!VirtualProtect(dst, len, PAGE_EXECUTE_READWRITE, &oldProt))
        return FALSE;
    memcpy(dst, data, len);
    FlushInstructionCache(GetCurrentProcess(), dst, len);
    VirtualProtect(dst, len, oldProt, &oldProt);
    return TRUE;
}

static BOOL install_inline_detour(DWORD targetVa, SIZE_T stolenBytes, void *detourFn, void **outTrampoline)
{
    BYTE *src = (BYTE *)(DWORD_PTR)targetVa;
    BYTE *tramp;
    DWORD oldProt = 0;

    if (stolenBytes < 5)
        return FALSE;

    tramp = (BYTE *)VirtualAlloc(NULL, stolenBytes + 5, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp)
        return FALSE;

    memcpy(tramp, src, stolenBytes);
    tramp[stolenBytes] = 0xE9;
    *(LONG *)(tramp + stolenBytes + 1) = (LONG)((src + stolenBytes) - (tramp + stolenBytes + 5));
    FlushInstructionCache(GetCurrentProcess(), tramp, stolenBytes + 5);

    if (!VirtualProtect(src, stolenBytes, PAGE_EXECUTE_READWRITE, &oldProt))
    {
        VirtualFree(tramp, 0, MEM_RELEASE);
        return FALSE;
    }

    *outTrampoline = tramp;
    src[0] = 0xE9;
    *(LONG *)(src + 1) = (LONG)((BYTE *)detourFn - (src + 5));
    if (stolenBytes > 5)
        memset(src + 5, 0xCC, stolenBytes - 5);

    FlushInstructionCache(GetCurrentProcess(), src, stolenBytes);
    VirtualProtect(src, stolenBytes, oldProt, &oldProt);
    return TRUE;
}

static BOOL hook_iat_slot(DWORD iatVa, void *replacement, void **outOriginal)
{
    void **slot = (void **)(DWORD_PTR)iatVa;
    DWORD oldProt = 0;
    if (!VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &oldProt))
        return FALSE;
    if (outOriginal && *outOriginal == NULL)
        *outOriginal = *slot;
    *slot = replacement;
    VirtualProtect(slot, sizeof(void *), oldProt, &oldProt);
    return TRUE;
}

/* ============================================================================
 * 私有字体挂载与字体名映射（复刻并增强 Citris+0xE570）
 * ============================================================================ */

static void register_private_fonts(void)
{
    wchar_t pattern[MAX_PATH] = {0};
    WIN32_FIND_DATAW fd;
    HANDLE hFind;
    int count = 0;

    build_client_path(L"Fonts\\*.*", pattern);
    hFind = FindFirstFileW(pattern, &fd);
    if (hFind == INVALID_HANDLE_VALUE)
        return;

    do
    {
        const wchar_t *ext;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
            continue;
        ext = wcsrchr(fd.cFileName, L'.');
        if (!ext)
            continue;
        if (_wcsicmp(ext, L".ttf") == 0 ||
            _wcsicmp(ext, L".ttc") == 0 ||
            _wcsicmp(ext, L".otf") == 0 ||
            _wcsicmp(ext, L".fon") == 0)
        {
            wchar_t fullFont[MAX_PATH] = {0};
            _snwprintf_s(fullFont, MAX_PATH, _TRUNCATE, L"%sFonts\\%s", g_clientDir, fd.cFileName);
            if (AddFontResourceExW(fullFont, FR_PRIVATE, NULL) > 0)
                ++count;
        }
    } while (FindNextFileW(hFind, &fd));

    FindClose(hFind);
    write_log("Registered %d private font(s) from Fonts\\", count);
}

typedef int (__fastcall *LoadGameFontFn)(void *self, void *edxUnused, const wchar_t *fontFile, const wchar_t *faceName,
                                         int size, float a4, float a5);
static LoadGameFontFn g_origLoadGameFont = NULL;

/* LoadGameFont (0x00BA7B30..0x00BA7C32) 遍历 BMP 0..0xFFFF 求 max(abcB)+2 同时作为字格宽/高（行高）。
 * 简中回退宋体 / 日文 MS Gothic 时，U+FDFD (﷽, abcB=20) 等极少数罕见符号会把 12px 字体行高从 14 撑爆到 22，
 * 导致左上角聊天框第 8 行溢出黑底框下沿；在 LoadGameFont 期间钳制超宽 abcB 即可恢复与韩语原版一致的行高。
 *
 * 中文 NPC 对话框大字（size=30, scale=0.6f）与地区横幅大字（size=26, scale=0.9f）参考 55KR 方案深度修复：
 *   1. 原版 4 槽位字体将汉字硬编码指向韩文 "궁서"，中文系统回退为细笔画宋体 SimSun；在简/繁中模式下将 4 槽位
 *      统一切换为 Microsoft YaHei / Microsoft JhengHei（FW_SEMIBOLD, ANTIALIASED_QUALITY），并略微放大以对齐
 *      原版韩文 Gasinamu 视觉字身；
 *   2. 原版 0x00BA7048 读取 40x40 16-bit RGB555 DIB 低字节做 255-low_byte 作为 Alpha，导致 GDI 抗锯齿严重锯齿失真；
 *      通过 TextOutW (0x00D01084) 在 0x00BA6EFB 处直接用 GetGlyphOutlineW(GGO_GRAY8_BITMAP) + 5 点柔化核写入精确的
 *      (255 - alpha) 覆盖值，使 0.6x 下采样后的 NPC 对话字体饱满圆润、零毛刺。 */
static volatile DWORD g_loadFontTid = 0;
static volatile UINT  g_loadFontAbcCap = 0;
static volatile int   g_loadFontLargeMode = 0; /* 0=普通小字, 30=NPC 对话框大字, 26=横幅大字 */

typedef struct ZhSmoothFontEntry
{
    HFONT hFont;
    int   cellLimit;
} ZhSmoothFontEntry;

static ZhSmoothFontEntry g_zhSmoothFonts[16];
static volatile LONG     g_zhSmoothFontCount = 0;

static void register_zh_smooth_font(HFONT hFont, int cellLimit)
{
    LONG idx;
    if (!hFont)
        return;
    idx = InterlockedIncrement(&g_zhSmoothFontCount) - 1;
    if (idx >= 0 && idx < (LONG)_countof(g_zhSmoothFonts))
    {
        g_zhSmoothFonts[idx].hFont = hFont;
        g_zhSmoothFonts[idx].cellLimit = cellLimit;
    }
}

static int find_zh_smooth_font_cell_limit(HFONT hFont)
{
    LONG count = g_zhSmoothFontCount;
    LONG i;
    if (!hFont)
        return 0;
    if (count > (LONG)_countof(g_zhSmoothFonts))
        count = (LONG)_countof(g_zhSmoothFonts);
    for (i = 0; i < count; ++i)
    {
        if (g_zhSmoothFonts[i].hFont == hFont)
            return g_zhSmoothFonts[i].cellLimit;
    }
    return 0;
}

static int __fastcall hook_LoadGameFont(void *self, void *edxUnused,
                                        const wchar_t *fontFile, const wchar_t *faceName,
                                        int size, float a4, float a5)
{
    static wchar_t s_dotumPath[MAX_PATH] = {0};
    static wchar_t s_gasinamuPath[MAX_PATH] = {0};
    static wchar_t s_gothicPath[MAX_PATH] = {0};
    static BOOL s_pathsInit = FALSE;

    const wchar_t *mappedFile = fontFile;
    const wchar_t *mappedFace = faceName;
    (void)edxUnused;

    if (!s_pathsInit)
    {
        build_client_path(L"Fonts\\Dotum_Win7.ttf", s_dotumPath);
        build_client_path(L"Fonts\\Gasinamu2.ttf", s_gasinamuPath);
        build_client_path(L"Fonts\\MS-Gothic.ttf", s_gothicPath);
        s_pathsInit = TRUE;
    }

    if (faceName)
    {
        /* 0xAC00.. 韩文 "돋움" = \uB3CB\uC6C0 */
        if (wcscmp(faceName, L"\xB3CB\xC6C0") == 0)
        {
            if (file_exists_w(s_dotumPath))
            {
                mappedFile = s_dotumPath;
                mappedFace = L"\xB3CB\xC6C0_Win7";
            }
        }
        else if (wcscmp(faceName, L"Dotum") == 0)
        {
            if (file_exists_w(s_dotumPath))
            {
                mappedFile = s_dotumPath;
                mappedFace = L"Dotum_Win7";
            }
        }
        else if (wcscmp(faceName, L"Gasinamu") == 0 ||
                 wcscmp(faceName, L"-\xAC00\xC2DC\xB098\xBB34m") == 0) /* "-가시나무m" */
        {
            if (file_exists_w(s_gasinamuPath))
            {
                mappedFile = s_gasinamuPath;
                mappedFace = L"gasinamuM";
            }
        }
        else if (wcscmp(faceName, L"MS \x30B4\x30B7\x30C3\x30AF") == 0) /* "MS ゴシック" */
        {
            if (file_exists_w(s_gothicPath))
            {
                mappedFile = s_gothicPath;
                mappedFace = L"Dotum_Win7";
            }
        }
    }

    {
        DWORD curTid = GetCurrentThreadId();
        DWORD prevTid = g_loadFontTid;
        UINT prevCap = g_loadFontAbcCap;
        int prevLargeMode = g_loadFontLargeMode;
        UINT cap = 0;
        int largeMode = 0;
        int ret;

        /* 简体/繁体中文 NPC 对话大字 (size=30) 与地区横幅大字 (size=26) 启用 55KR 同款微软雅黑平滑渲染 */
        if ((g_lang == 3 || g_lang == 2) && (size == 30 || size == 26))
            largeMode = size;

        /* 仅对简中 (936) 与日文 (932) 启用异常字宽钳制，韩语 (949) / 英语 (1252) / 繁中 (950) 保持原样 */
        if ((g_langCodePage == 936 || g_langCodePage == 932) && size >= 10 && size <= 36)
        {
            cap = (size <= 12) ? 12u : (UINT)(size + 1);
            if (cap > 0x26u)
                cap = 0x26u;
        }
        else if (largeMode != 0)
        {
            cap = (UINT)(size + 1);
            if (cap > 0x26u)
                cap = 0x26u;
        }

        if (cap != 0 || largeMode != 0)
        {
            g_loadFontTid = curTid;
            g_loadFontAbcCap = cap;
            g_loadFontLargeMode = largeMode;
        }

        ret = g_origLoadGameFont(self, NULL, mappedFile, mappedFace, size, a4, a5);

        if (cap != 0 || largeMode != 0)
        {
            g_loadFontLargeMode = prevLargeMode;
            g_loadFontAbcCap = prevCap;
            g_loadFontTid = prevTid;
        }

        if (ret == 1 && self != NULL)
        {
            unsigned char *obj = (unsigned char *)self;
            if (largeMode != 0)
            {
                /* 保证大字单元格不小于预期高度（size=30 -> 33x33, size=26 -> 29x29），避免 y 下伸被裁切 */
                unsigned char minCell = (largeMode == 30) ? 33u : 29u;
                if (obj[0x2C] < minCell) obj[0x2C] = minCell;
                if (obj[0x2D] < minCell) obj[0x2D] = minCell;
                write_log("ZH smooth large font active: size=%d face=%S height=%d cell=%ux%u",
                          size, (g_lang == 2) ? L"Microsoft JhengHei" : L"Microsoft YaHei",
                          (largeMode == 30) ? 34 : 30, (unsigned)obj[0x2C], (unsigned)obj[0x2D]);
            }
            if (cap != 0)
            {
                write_log("Font loaded: size=%d cell=%ux%u abcCap=%u",
                          size, (unsigned)obj[0x2C], (unsigned)obj[0x2D], cap);
            }
        }
        return ret;
    }
}

/* ============================================================================
 * 双格式 Script.pvf 自动直读（0x00B352B0 CPack::Open + 0x00BF59F0 Botan 密钥注入）
 * ============================================================================ */

typedef void *(__fastcall *BotanReadAsStringFn)(void *self, void *edxUnused, Msvc80String *outStr, unsigned int msgId);
static BotanReadAsStringFn g_origBotanReadAsString = NULL;

static void *__fastcall hook_BotanReadAsString(void *self, void *edxUnused,
                                               Msvc80String *outStr, unsigned int msgId)
{
    void *retAddr = _ReturnAddress();
    void *res;
    (void)edxUnused;

    res = g_origBotanReadAsString(self, NULL, outStr, msgId);
    if ((DWORD_PTR)retAddr == 0x00BF3846u && outStr != NULL)
    {
        char *buf = (outStr->res >= 16) ? outStr->bx.ptr : outStr->bx.buf;
        if (buf && outStr->res >= 32)
        {
            memcpy(buf, g_pvfKeyHex, 32);
            buf[32] = '\0';
            outStr->size = 32;
            write_log("Injected 32-byte Citris PVF key into Botan::Pipe::read_as_string");
        }
    }
    return res;
}

typedef int  (__fastcall *CPackOpenFn)(void *self, void *edxUnused, const wchar_t *path, int a2, int a3);
typedef int  (__fastcall *CPackReadEntryFn)(void *self, void *edxUnused, const wchar_t *path, BYTE *buf, DWORD bufCap, DWORD *outRead);
typedef int  (__fastcall *CPackAllocReadFn)(void *self, void *edxUnused, const wchar_t *path, BYTE **outBuf, DWORD *outSize);
typedef BYTE (__fastcall *CPackExistsFn)(void *self, void *edxUnused, const wchar_t *path);
typedef int  (__cdecl    *PvfGetEntrySizeFn)(const wchar_t *path);

static CPackOpenFn       g_origCPackOpen = NULL;
static CPackReadEntryFn  g_origCPackReadEntry = NULL;
static CPackAllocReadFn  g_origCPackAllocRead = NULL;
static CPackExistsFn     g_origCPackExists = NULL;
static PvfGetEntrySizeFn g_origPvfGetEntrySize = NULL;

static BOOL detect_standard_guid_pvf(const wchar_t *path, BOOL *outIsStandard)
{
    HANDLE hf = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                            NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    BYTE head[20] = {0};
    DWORD got = 0;

    if (hf == INVALID_HANDLE_VALUE && path && path[0] && path[1] != L':')
    {
        wchar_t full[MAX_PATH] = {0};
        build_client_path(path, full);
        hf = CreateFileW(full, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                         NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    }
    if (hf == INVALID_HANDLE_VALUE)
        return FALSE;

    if (!ReadFile(hf, head, sizeof(head), &got, NULL) || got < sizeof(head))
    {
        CloseHandle(hf);
        return FALSE;
    }
    CloseHandle(hf);

    {
        DWORD guidLen = *(const DWORD *)head;
        BOOL asciiOk = (guidLen > 0 && guidLen <= 256);
        if (asciiOk)
        {
            DWORD checkLen = guidLen < 16 ? guidLen : 16;
            DWORD k;
            for (k = 0; k < checkLen; ++k)
            {
                BYTE c = head[4 + k];
                if (c < 0x20 || c > 0x7E)
                {
                    asciiOk = FALSE;
                    break;
                }
            }
        }
        *outIsStandard = asciiOk;
    }
    return TRUE;
}

/* ============================================================================
 * Strings/*.txt 外置词条包（StringPack = 1 加载合并 / StringPack = -1 原生导出）
 * ============================================================================ */

typedef struct StrPackMapItem
{
    const wchar_t *pvfPathW;
    const wchar_t *txtRelPathW;
    BYTE          *mergedBytes;
    DWORD          mergedSize;
    BOOL           attempted;
} StrPackMapItem;

static StrPackMapItem g_strPackItems[21] = {
    { L"character/character.kor.str",         L"Strings\\character.txt",     NULL, 0, FALSE },
    { L"common/common.kor.str",               L"Strings\\common.txt",        NULL, 0, FALSE },
    { L"dungeon/dungeon.kor.str",             L"Strings\\dungeon.txt",       NULL, 0, FALSE },
    { L"equipment/equipment.kor.str",         L"Strings\\equipment.txt",     NULL, 0, FALSE },
    { L"etc/etc.kor.str",                     L"Strings\\etc.txt",           NULL, 0, FALSE },
    { L"itemshop/itemshop.kor.str",           L"Strings\\itemshop.txt",      NULL, 0, FALSE },
    { L"map/map.kor.str",                     L"Strings\\map.txt",           NULL, 0, FALSE },
    { L"monster/monster.kor.str",             L"Strings\\monster.txt",       NULL, 0, FALSE },
    { L"npc/npc.kor.str",                     L"Strings\\npc.txt",           NULL, 0, FALSE },
    { L"passiveobject/passiveobject.kor.str", L"Strings\\passiveobject.txt", NULL, 0, FALSE },
    { L"pet/pet.kor.str",                     L"Strings\\pet.txt",           NULL, 0, FALSE },
    { L"quest/quest.kor.str",                 L"Strings\\quest.txt",         NULL, 0, FALSE },
    { L"skill/skill.kor.str",                 L"Strings\\skill.txt",         NULL, 0, FALSE },
    { L"stackable/stackable.kor.str",         L"Strings\\stackable.txt",     NULL, 0, FALSE },
    { L"town/town.kor.str",                   L"Strings\\town.txt",          NULL, 0, FALSE },
    { L"worldmap/worldmap.kor.str",           L"Strings\\worldmap.txt",      NULL, 0, FALSE },
    { L"creature/creature.kor.str",           L"Strings\\creature.txt",      NULL, 0, FALSE },
    { L"aicharacter/aicharacter.kor.str",     L"Strings\\aicharacter.txt",   NULL, 0, FALSE },
    { L"quest/epicquest.kor.str",             L"Strings\\epicquest.txt",     NULL, 0, FALSE },
    { L"region/region.kor.str",               L"Strings\\region.txt",        NULL, 0, FALSE },
    { L"ui/ui.kor.str",                       L"Strings\\ui.txt",            NULL, 0, FALSE },
};

static int match_strpack_index(const wchar_t *path)
{
    wchar_t norm[MAX_PATH];
    size_t i = 0;

    if (!path || !path[0])
        return -1;

    while (*path == L'/' || *path == L'\\')
        ++path;

    while (path[i] && i + 1 < MAX_PATH)
    {
        wchar_t c = path[i];
        if (c == L'\\')
            c = L'/';
        else if (c >= L'A' && c <= L'Z')
            c = (wchar_t)(c - L'A' + L'a');
        norm[i++] = c;
    }
    norm[i] = L'\0';

    /* 快速后缀筛查：所有目标均以 ".kor.str" 结尾 */
    if (i < 8 || wcscmp(norm + i - 8, L".kor.str") != 0)
        return -1;

    {
        int idx;
        for (idx = 0; idx < (int)_countof(g_strPackItems); ++idx)
        {
            if (wcscmp(norm, g_strPackItems[idx].pvfPathW) == 0)
                return idx;
        }
    }
    return -1;
}

typedef struct StrLineSlot
{
    const char *key;
    DWORD       keyLen;
    const char *line;
    DWORD       lineLen;
    DWORD       hash;
    BYTE        used;
    BYTE        emitted;
} StrLineSlot;

typedef struct ByteBuilder
{
    BYTE *data;
    DWORD len;
    DWORD cap;
} ByteBuilder;

static BOOL bb_reserve(ByteBuilder *bb, DWORD extra)
{
    DWORD need = bb->len + extra;
    DWORD newCap;
    BYTE *newBuf;

    if (need <= bb->cap)
        return TRUE;

    newCap = bb->cap ? bb->cap : 65536u;
    while (newCap < need)
        newCap *= 2u;

    newBuf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, newCap);
    if (!newBuf)
        return FALSE;

    if (bb->data)
    {
        if (bb->len > 0)
            memcpy(newBuf, bb->data, bb->len);
        HeapFree(GetProcessHeap(), 0, bb->data);
    }
    bb->data = newBuf;
    bb->cap = newCap;
    return TRUE;
}

static BOOL bb_append(ByteBuilder *bb, const void *src, DWORD len)
{
    if (len == 0)
        return TRUE;
    if (!bb_reserve(bb, len))
        return FALSE;
    memcpy(bb->data + bb->len, src, len);
    bb->len += len;
    return TRUE;
}

static DWORD hash_key_bytes(const char *s, DWORD len)
{
    DWORD h = 2166136261u;
    DWORD i;
    for (i = 0; i < len; ++i)
    {
        h ^= (BYTE)s[i];
        h *= 16777619u;
    }
    return h ? h : 1u;
}

/* 读取磁盘文件，若检测到 UTF-8 BOM 则自动转码为当前语言代码页 */
static BOOL read_external_txt_as_mbcs(const wchar_t *txtPath, BYTE **outBuf, DWORD *outLen)
{
    HANDLE hf = CreateFileW(txtPath, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                            NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    LARGE_INTEGER fsz;
    DWORD rawLen, got = 0;
    BYTE *rawBuf;

    *outBuf = NULL;
    *outLen = 0;
    if (hf == INVALID_HANDLE_VALUE)
        return FALSE;

    if (!GetFileSizeEx(hf, &fsz) || fsz.QuadPart <= 0 || fsz.QuadPart > 64 * 1024 * 1024)
    {
        CloseHandle(hf);
        return FALSE;
    }

    rawLen = (DWORD)fsz.QuadPart;
    rawBuf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, rawLen + 4);
    if (!rawBuf)
    {
        CloseHandle(hf);
        return FALSE;
    }

    if (!ReadFile(hf, rawBuf, rawLen, &got, NULL) || got != rawLen)
    {
        HeapFree(GetProcessHeap(), 0, rawBuf);
        CloseHandle(hf);
        return FALSE;
    }
    CloseHandle(hf);
    rawBuf[rawLen] = 0;

    /* 若带 UTF-8 BOM (EF BB BF)，自动转码为 g_langCodePage 多字节流 */
    if (rawLen >= 3 && rawBuf[0] == 0xEF && rawBuf[1] == 0xBB && rawBuf[2] == 0xBF)
    {
        const char *u8 = (const char *)(rawBuf + 3);
        int u8Len = (int)(rawLen - 3);
        int wLen = MultiByteToWideChar(CP_UTF8, 0, u8, u8Len, NULL, 0);
        if (wLen > 0)
        {
            wchar_t *wBuf = (wchar_t *)HeapAlloc(GetProcessHeap(), 0, (size_t)(wLen + 1) * sizeof(wchar_t));
            if (wBuf)
            {
                MultiByteToWideChar(CP_UTF8, 0, u8, u8Len, wBuf, wLen);
                wBuf[wLen] = L'\0';
                {
                    int mbLen = WideCharToMultiByte(g_langCodePage, 0, wBuf, wLen, NULL, 0, NULL, NULL);
                    if (mbLen > 0)
                    {
                        BYTE *mbBuf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)mbLen + 4);
                        if (mbBuf)
                        {
                            WideCharToMultiByte(g_langCodePage, 0, wBuf, wLen, (char *)mbBuf, mbLen, NULL, NULL);
                            mbBuf[mbLen] = 0;
                            HeapFree(GetProcessHeap(), 0, wBuf);
                            HeapFree(GetProcessHeap(), 0, rawBuf);
                            *outBuf = mbBuf;
                            *outLen = (DWORD)mbLen;
                            return TRUE;
                        }
                    }
                }
                HeapFree(GetProcessHeap(), 0, wBuf);
            }
        }
    }

    *outBuf = rawBuf;
    *outLen = rawLen;
    return TRUE;
}

static BOOL parse_key_line(const char *line, DWORD lineLen, DWORD *outKeyLen)
{
    const char *gt;
    if (lineLen == 0)
        return FALSE;
    if (lineLen >= 2 && line[0] == '/' && line[1] == '/')
        return FALSE;
    gt = (const char *)memchr(line, '>', lineLen);
    if (!gt || gt == line)
        return FALSE;
    *outKeyLen = (DWORD)(gt - line);
    return TRUE;
}

static BYTE *merge_strpack_buffer(const BYTE *origBytes, DWORD origLen,
                                  const BYTE *txtBytes, DWORD txtLen,
                                  DWORD *outMergedLen)
{
    DWORD estLines = 16;
    DWORD p;
    DWORD tableCap = 256;
    DWORD mask;
    StrLineSlot *table;
    DWORD *orderIdx;
    DWORD orderCount = 0;
    ByteBuilder bb = { NULL, 0, 0 };

    *outMergedLen = 0;
    for (p = 0; p < txtLen; ++p)
    {
        if (txtBytes[p] == '\n')
            ++estLines;
    }

    while (tableCap < estLines * 2u)
        tableCap *= 2u;
    mask = tableCap - 1u;

    table = (StrLineSlot *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (size_t)tableCap * sizeof(StrLineSlot));
    orderIdx = (DWORD *)HeapAlloc(GetProcessHeap(), 0, (size_t)estLines * sizeof(DWORD));
    if (!table || !orderIdx)
    {
        if (table) HeapFree(GetProcessHeap(), 0, table);
        if (orderIdx) HeapFree(GetProcessHeap(), 0, orderIdx);
        return NULL;
    }

    /* 第一遍：索引外置 Strings/*.txt 的全部 key>value 行 */
    p = 0;
    while (p < txtLen)
    {
        DWORD start = p;
        DWORD end, lineLen, keyLen = 0;
        while (p < txtLen && txtBytes[p] != '\n')
            ++p;
        end = p;
        if (p < txtLen && txtBytes[p] == '\n')
            ++p;
        while (end > start && (txtBytes[end - 1] == '\r' || txtBytes[end - 1] == ' ' || txtBytes[end - 1] == '\t'))
            --end;
        lineLen = end - start;
        if (parse_key_line((const char *)(txtBytes + start), lineLen, &keyLen))
        {
            const char *linePtr = (const char *)(txtBytes + start);
            DWORD h = hash_key_bytes(linePtr, keyLen);
            DWORD slot = h & mask;
            while (table[slot].used)
            {
                if (table[slot].hash == h && table[slot].keyLen == keyLen &&
                    memcmp(table[slot].key, linePtr, keyLen) == 0)
                {
                    table[slot].line = linePtr;
                    table[slot].lineLen = lineLen;
                    goto next_txt_line;
                }
                slot = (slot + 1u) & mask;
            }
            table[slot].used = 1;
            table[slot].emitted = 0;
            table[slot].hash = h;
            table[slot].key = linePtr;
            table[slot].keyLen = keyLen;
            table[slot].line = linePtr;
            table[slot].lineLen = lineLen;
            if (orderCount < estLines)
                orderIdx[orderCount++] = slot;
        }
    next_txt_line:;
    }

    bb_reserve(&bb, (origLen > txtLen ? origLen : txtLen) + 4096u);

    /* 第二遍：按原始 .kor.str 行序合并替换，保留未翻译词条且确保双字节安全 */
    p = 0;
    while (p < origLen)
    {
        DWORD start = p;
        DWORD end, lineLen, keyLen = 0;
        while (p < origLen && origBytes[p] != '\n')
            ++p;
        end = p;
        if (p < origLen && origBytes[p] == '\n')
            ++p;
        while (end > start && origBytes[end - 1] == '\r')
            --end;
        lineLen = end - start;

        if (parse_key_line((const char *)(origBytes + start), lineLen, &keyLen))
        {
            const char *origLine = (const char *)(origBytes + start);
            DWORD h = hash_key_bytes(origLine, keyLen);
            DWORD slot = h & mask;
            BOOL matched = FALSE;

            while (table[slot].used)
            {
                if (table[slot].hash == h && table[slot].keyLen == keyLen &&
                    memcmp(table[slot].key, origLine, keyLen) == 0)
                {
                    bb_append(&bb, table[slot].line, table[slot].lineLen);
                    bb_append(&bb, "\r\n", 2);
                    table[slot].emitted = 1;
                    matched = TRUE;
                    break;
                }
                slot = (slot + 1u) & mask;
            }

            if (!matched)
            {
                if (g_langCodePage == 949)
                {
                    bb_append(&bb, origLine, lineLen);
                    bb_append(&bb, "\r\n", 2);
                }
                else
                {
                    /* 将未翻译的 CP949 原始行安全转码为当前代码页，防止尾字节干扰后续行解析 */
                    int wLen = MultiByteToWideChar(949, 0, origLine, (int)lineLen, NULL, 0);
                    if (wLen > 0)
                    {
                        wchar_t *wTmp = (wchar_t *)HeapAlloc(GetProcessHeap(), 0, (size_t)wLen * sizeof(wchar_t));
                        if (wTmp)
                        {
                            int mbLen;
                            MultiByteToWideChar(949, 0, origLine, (int)lineLen, wTmp, wLen);
                            mbLen = WideCharToMultiByte(g_langCodePage, 0, wTmp, wLen, NULL, 0, "?", NULL);
                            if (mbLen > 0 && bb_reserve(&bb, (DWORD)mbLen + 2u))
                            {
                                WideCharToMultiByte(g_langCodePage, 0, wTmp, wLen,
                                                    (char *)(bb.data + bb.len), mbLen, "?", NULL);
                                bb.len += (DWORD)mbLen;
                                bb_append(&bb, "\r\n", 2);
                            }
                            HeapFree(GetProcessHeap(), 0, wTmp);
                        }
                    }
                }
            }
        }
    }

    /* 第三遍：追加外置 Strings/*.txt 中新增的扩展词条 */
    for (p = 0; p < orderCount; ++p)
    {
        DWORD slot = orderIdx[p];
        if (table[slot].used && !table[slot].emitted)
        {
            bb_append(&bb, table[slot].line, table[slot].lineLen);
            bb_append(&bb, "\r\n", 2);
            table[slot].emitted = 1;
        }
    }

    HeapFree(GetProcessHeap(), 0, orderIdx);
    HeapFree(GetProcessHeap(), 0, table);

    if (!bb.data)
        return NULL;

    if (bb_reserve(&bb, 2))
        bb.data[bb.len] = 0;
    *outMergedLen = bb.len;
    return bb.data;
}

static BOOL get_or_build_merged_str(int idx, const BYTE *origBytes, DWORD origLen,
                                    const BYTE **outData, DWORD *outLen)
{
    StrPackMapItem *item = &g_strPackItems[idx];

    EnterCriticalSection(&g_strLock);
    if (!item->attempted)
    {
        wchar_t txtPath[MAX_PATH] = {0};
        BYTE *txtBytes = NULL;
        DWORD txtLen = 0;

        item->attempted = TRUE;
        build_client_path(item->txtRelPathW, txtPath);
        if (read_external_txt_as_mbcs(txtPath, &txtBytes, &txtLen))
        {
            DWORD mergedLen = 0;
            BYTE *merged = merge_strpack_buffer(origBytes, origLen, txtBytes, txtLen, &mergedLen);
            HeapFree(GetProcessHeap(), 0, txtBytes);
            if (merged && mergedLen > 0)
            {
                item->mergedBytes = merged;
                item->mergedSize = mergedLen;
                write_log("StringPack loaded: %S (%lu -> %lu bytes)",
                          item->txtRelPathW, origLen, mergedLen);
            }
        }
    }

    if (item->mergedBytes && item->mergedSize > 0)
    {
        *outData = item->mergedBytes;
        *outLen = item->mergedSize;
        LeaveCriticalSection(&g_strLock);
        return TRUE;
    }

    LeaveCriticalSection(&g_strLock);
    return FALSE;
}

static void export_all_strpacks_from_pvf(void *cpackSelf)
{
    wchar_t stringsDir[MAX_PATH] = {0};
    wchar_t citrisIni[MAX_PATH] = {0};
    int i, exported = 0;

    if (!g_origCPackAllocRead)
        return;

    build_client_path(L"Strings", stringsDir);
    CreateDirectoryW(stringsDir, NULL);

    for (i = 0; i < (int)_countof(g_strPackItems); ++i)
    {
        BYTE *raw = NULL;
        DWORD rawSize = 0;
        if (g_origCPackAllocRead(cpackSelf, NULL, g_strPackItems[i].pvfPathW, &raw, &rawSize) == 0 && raw)
        {
            wchar_t outFile[MAX_PATH] = {0};
            HANDLE hf;
            build_client_path(g_strPackItems[i].txtRelPathW, outFile);
            hf = CreateFileW(outFile, GENERIC_WRITE, FILE_SHARE_READ, NULL,
                             CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
            if (hf != INVALID_HANDLE_VALUE)
            {
                DWORD written = 0;
                WriteFile(hf, raw, rawSize, &written, NULL);
                CloseHandle(hf);
                ++exported;
            }
            DNF_FN_FREE(raw);
        }
    }

    build_client_path(L"citris.ini", citrisIni);
    if (file_exists_w(citrisIni))
        WritePrivateProfileStringW(L"Settings", L"StringPack", L"0", citrisIni);
    g_stringPack = 0;
    write_log("Exported %d original .kor.str files to Strings\\ (StringPack=-1 completed)", exported);
}

static int __fastcall hook_CPackOpen(void *self, void *edxUnused,
                                     const wchar_t *path, int a2, int a3)
{
    BOOL isStd = FALSE;
    int rc;
    (void)edxUnused;

    if (detect_standard_guid_pvf(path, &isStd))
    {
        ((BYTE *)self)[0x7C] = isStd ? 0 : 1;
        write_log("CPack::Open '%S' -> mode=%s", path ? path : L"(null)",
                  isStd ? "StandardGuid(0)" : "CitrisEncrypted(1)");
    }

    rc = g_origCPackOpen(self, NULL, path, a2, a3);
    write_log("CPack::Open '%S' returned rc=%d", path ? path : L"(null)", rc);
    if (rc == 0 && path != NULL)
    {
        size_t len = wcslen(path);
        if (len >= 10 && _wcsicmp(path + len - 10, L"Script.pvf") == 0)
        {
            if (g_stringPack == -1)
            {
                export_all_strpacks_from_pvf(self);
            }
            else if (g_stringPack == 1 && GetEnvironmentVariableW(L"CITRIS_VERIFY_STRPACK", NULL, 0) > 0)
            {
                BYTE *testBuf = NULL;
                DWORD testLen = 0;
                int rdRc = ((CPackAllocReadFn)0x00B343C0u)(self, NULL, L"ui/ui.kor.str", &testBuf, &testLen);
                write_log("StringPack self-verify ui/ui.kor.str rc=%d bytes=%lu", rdRc, testLen);
                if (rdRc == 0 && testBuf)
                    DNF_FN_FREE(testBuf);
            }
        }
    }
    return rc;
}

/* ============================================================================
 * 虚拟 PVF 内存叠加层（零改动磁盘 Script.pvf，提供 //hirokun 落雷 46010 脚本与称号说明）
 * ============================================================================ */

#define ADMIN_TITLE_ITEM_ID      26058u
#define ADMIN_LIGHTNING_OBJ_ID   46010
#define ADMIN_LIGHTNING_DAMAGE   100000

static const char kAdminBoltObjScript[] =
    "[floating height]\r\n"
    "1\r\n"
    "[layer]\r\n"
    "`[normal]`\r\n"
    "[pass type]\r\n"
    "`[pass all]`\r\n"
    "[piercing power]\r\n"
    "1000\r\n"
    "[basic motion]\r\n"
    "`Animation/ThunderBolt.ani`\r\n"
    "[attack info]\r\n"
    "`AttackInfo/dnf_admin.atk`\r\n";

static const char kAdminBoltAtkScript[] =
    "[attack type]\r\n"
    "`[magic]`\r\n"
    "[damage]\r\n"
    "0\r\n"
    "[absolute damage]\r\n"
    "100000\r\n"
    "[weapon damage apply]\r\n"
    "0\r\n"
    "[attack enemy]\r\n"
    "1\r\n"
    "[attack friend]\r\n"
    "0\r\n"
    "[attack myself]\r\n"
    "0\r\n"
    "[damage reaction]\r\n"
    "`[damage]`\r\n"
    "[attack direction]\r\n"
    "`[hit horizon]`\r\n"
    "[hit info]\r\n"
    "`[blow]`\r\n"
    "`[no blood]`\r\n"
    "100\r\n"
    "1.0\r\n";

static const char kAdminPassiveListAppend[] =
    "\r\n46010\r\n`Common/dnf_admin.obj`\r\n";

typedef enum VirtualPvfKind
{
    VPVF_NONE = 0,
    VPVF_ADMIN_BOLT_OBJ = 1,
    VPVF_ADMIN_BOLT_ATK = 2,
    VPVF_PASSIVEOBJECT_LST = 3,
    VPVF_ADMIN_TITLE_EQU = 4,
    VPVF_COIN_STK = 5,
    VPVF_MATERIAL_NPC_REAL = 6,
    VPVF_MATERIAL_NPC = 7,
    VPVF_OTHERVERSE_GOBLIN = 8,
    VPVF_OTHERVERSE_CASTLE = 9,
    VPVF_OTHERVERSE_DOGS = 10
} VirtualPvfKind;

static BYTE *g_augPassiveListBytes = NULL;
static DWORD g_augPassiveListSize = 0;
static BOOL  g_augPassiveListAttempted = FALSE;

static BYTE *g_augAdminTitleBytes = NULL;
static DWORD g_augAdminTitleSize = 0;
static BOOL  g_augAdminTitleAttempted = FALSE;
static BYTE *g_augCoinStkBytes = NULL;
static DWORD g_augCoinStkSize = 0;
static BOOL  g_augCoinStkAttempted = FALSE;
static BYTE *g_augMaterialNpcRealBytes = NULL;
static DWORD g_augMaterialNpcRealSize = 0;
static BOOL  g_augMaterialNpcRealAttempted = FALSE;
static BYTE *g_augMaterialNpcBytes = NULL;
static DWORD g_augMaterialNpcSize = 0;
static BOOL  g_augMaterialNpcAttempted = FALSE;
static BYTE *g_augOtherverseBytes[3] = { NULL, NULL, NULL };
static DWORD g_augOtherverseSize[3] = { 0, 0, 0 };
static BOOL  g_augOtherverseAttempted[3] = { FALSE, FALSE, FALSE };
static BOOL  g_loggedVirtualBoltObj = FALSE;
static BOOL  g_loggedVirtualBoltAtk = FALSE;

static VirtualPvfKind match_virtual_pvf_kind(const wchar_t *path)
{
    wchar_t norm[MAX_PATH];
    size_t i = 0;
    const wchar_t *p = path;

    if (!p || !p[0])
        return VPVF_NONE;

    while (*p == L'/' || *p == L'\\')
        ++p;

    while (*p && i + 1 < MAX_PATH)
    {
        wchar_t c = *p++;
        if (c == L'\\')
            c = L'/';
        else if (c >= L'A' && c <= L'Z')
            c = (wchar_t)(c - L'A' + L'a');
        if (c == L'/' && i > 0 && norm[i - 1] == L'/')
            continue;
        norm[i++] = c;
    }
    norm[i] = L'\0';

    if (wcsncmp(norm, L"script/", 7) == 0)
        p = norm + 7;
    else
        p = norm;

    if (wcscmp(p, L"passiveobject/common/dnf_admin.obj") == 0)
        return VPVF_ADMIN_BOLT_OBJ;
    if (wcscmp(p, L"passiveobject/common/attackinfo/dnf_admin.atk") == 0)
        return VPVF_ADMIN_BOLT_ATK;
    if (wcscmp(p, L"passiveobject/passiveobject.lst") == 0)
        return VPVF_PASSIVEOBJECT_LST;
    if (wcscmp(p, L"equipment/character/common/title/dnf_administrator.equ") == 0)
        return VPVF_ADMIN_TITLE_EQU;
    if (wcscmp(p, L"stackable/coin.stk") == 0)
        return VPVF_COIN_STK;
    if (g_lang != 1)
    {
        if (wcscmp(p, L"etc/materialitemwithnpc_real.tbl") == 0)
            return VPVF_MATERIAL_NPC_REAL;
        if (wcscmp(p, L"etc/materialitemwithnpc.tbl") == 0)
            return VPVF_MATERIAL_NPC;
    }
    if (wcscmp(p, L"dungeon/impossible/goblinkingdom.dgn") == 0)
        return VPVF_OTHERVERSE_GOBLIN;
    if (wcscmp(p, L"dungeon/impossible/activeskycastle.dgn") == 0)
        return VPVF_OTHERVERSE_CASTLE;
    if (wcscmp(p, L"dungeon/impossible/ranjerusdogs.dgn") == 0)
        return VPVF_OTHERVERSE_DOGS;
    return VPVF_NONE;
}

static BOOL build_admin_title_explain_block(char *outBuf, size_t outCap, DWORD *outLen)
{
    const wchar_t *descW;
    char descMb[512] = {0};
    int mbLen;
    int written;

    switch (g_lang)
    {
    case 0:
        descW = L"In dungeons and battlefields, strikes every live enemy in the current room with lightning every second for 100,000 fixed damage.";
        break;
    case 1:
        descW = L"\xB358\xC804\xACFC \xC804\xC7A5\xC5D0\xC11C " L"1\xCD08\xB9C8\xB2E4 \xD604\xC7AC \xBC29\xC758 \xBAA8\xB4E0 \xC801\xC5D0\xAC8C \xAC01\xAC01 \xBC88\xAC1C\xB97C \xB5A8\xC5B4\xB728\xB824 \xC801\xC911\xD560 \xB54C\xB9C8\xB2E4 " L"100000\xC758 \xACE0\xC815 \xD53C\xD574\xB97C \xC90D\xB2C8\xB2E4.";
        break;
    case 2:
        descW = L"\x5730\x4E0B\x57CE\x8207\x6230\x5834\x4E2D\xFF0C\x6BCF\x79D2\x5C0D\x7576\x524D\x623F\x9593\x7684\x6240\x6709\x6575\x4EBA\x5404\x843D\x96F7\x4E00\x6B21\xFF0C\x6BCF\x6B21\x547D\x4E2D\x9020\x6210" L"100000\x9EDE\x56FA\x5B9A\x50B7\x5BB3\x3002";
        break;
    case 4:
        descW = L"\x30C0\x30F3\x30B8\x30E7\x30F3\x30FB\x6226\x5834\x3067" L"1\x79D2\x3054\x3068\x306B\x73FE\x5728\x306E\x90E8\x5C4B\x306E\x5168\x3066\x306E\x6575\x306B\x843D\x96F7\x3092\x843D\x3068\x3057\x3001\x547D\x4E2D\x3054\x3068\x306B" L"100000\x306E\x56FA\x5B9A\x30C0\x30E1\x30FC\x30B8\x3092\x4E0E\x3048\x307E\x3059\x3002";
        break;
    case 3:
    default:
        descW = L"\x5730\x4E0B\x57CE\x4E0E\x6218\x573A\x4E2D\xFF0C\x6BCF\x79D2\x5BF9\x5F53\x524D\x623F\x95F4\x7684\x6240\x6709\x654C\x4EBA\x5404\x843D\x96F7\x4E00\x6B21\xFF0C\x6BCF\x6B21\x547D\x4E2D\x9020\x6210" L"100000\x70B9\x56FA\x5B9A\x4F24\x5BB3\x3002";
        break;
    }

    mbLen = WideCharToMultiByte(g_langCodePage, 0, descW, -1, descMb, (int)sizeof(descMb), "?", NULL);
    if (mbLen <= 1)
        return FALSE;

    written = snprintf(outBuf, outCap, "\r\n[explain]\r\n`%s`\r\n", descMb);
    if (written <= 0 || (size_t)written >= outCap)
        return FALSE;

    *outLen = (DWORD)written;
    return TRUE;
}

static BOOL build_coin_stk_header_block(char *outBuf, size_t outCap, DWORD *outLen)
{
    const wchar_t *nameW;
    const wchar_t *descW;
    char nameMb[128] = {0};
    char descMb[512] = {0};
    int nLen, dLen, written;

    switch (g_lang)
    {
    case 0:
        nameW = L"Life Token";
        descW = L"Use to revive immediately after dying in a dungeon.";
        break;
    case 1:
        nameW = L"\xCF54\xC778";
        descW = L"\xC774\xAC83\xC744 \xC0AC\xC6A9\xD558\xBA74 \xB358\xC804\xC5D0\xC11C \xC8FD\xC5C8\xC744 \xB54C \xB2E4\xC2DC \xBD80\xD65C\xD560 \xC218 \xC788\xB2E4.";
        break;
    case 2:
        nameW = L"\x5FA9\x6D3B\x5E63";
        descW = L"\x4F7F\x7528\x5F8C\x53EF\x5728\x5730\x4E0B\x57CE\x6B7B\x4EA1\x6642\x7ACB\x5373\x5FA9\x6D3B\x3002";
        break;
    case 4:
        nameW = L"\x30B3\x30A4\x30F3";
        descW = L"\x30C0\x30F3\x30B8\x30E7\x30F3\x3067\x6B7B\x4EA1\x3057\x305F\x969B\x306B\x5FA9\x6D3B\x3059\x308B\x3053\x3068\x304C\x3067\x304D\x307E\x3059\x3002";
        break;
    case 3:
    default:
        nameW = L"\x590D\x6D3B\x5E01";
        descW = L"\x4F7F\x7528\x540E\x53EF\x5728\x5730\x4E0B\x57CE\x6B7B\x4EA1\x65F6\x7ACB\x5373\x590D\x6D3B\x3002";
        break;
    }

    nLen = WideCharToMultiByte(g_langCodePage, 0, nameW, -1, nameMb, (int)sizeof(nameMb), "?", NULL);
    dLen = WideCharToMultiByte(g_langCodePage, 0, descW, -1, descMb, (int)sizeof(descMb), "?", NULL);
    if (nLen <= 1 || dLen <= 1)
        return FALSE;

    written = snprintf(outBuf, outCap, "[name]\r\n`%s`\r\n[explain]\r\n`%s`\r\n", nameMb, descMb);
    if (written <= 0 || (size_t)written >= outCap)
        return FALSE;

    *outLen = (DWORD)written;
    return TRUE;
}

static const wchar_t *find_material_npc_name_w(int npcId)
{
    size_t i;
    for (i = 0; i < _countof(g_materialNpcNameMap); ++i)
    {
        if (g_materialNpcNameMap[i].npcId == npcId)
        {
            switch (g_lang)
            {
            case 0:
                return g_materialNpcNameMap[i].en;
            case 2:
                return g_materialNpcNameMap[i].zhTw;
            case 4:
                return g_materialNpcNameMap[i].ja;
            case 3:
            default:
                return g_materialNpcNameMap[i].zhCn;
            }
        }
    }
    return NULL;
}

/* 解析纯正整数行（忽略首尾空白），失败返回 FALSE */
static BOOL parse_positive_int_line(const char *s, DWORD len, int *outVal)
{
    DWORD p = 0;
    int val = 0;
    BOOL hasDigit = FALSE;

    while (p < len && (s[p] == ' ' || s[p] == '\t'))
        ++p;
    while (p < len && s[p] >= '0' && s[p] <= '9')
    {
        hasDigit = TRUE;
        if (val > 100000000)
            return FALSE;
        val = val * 10 + (int)(s[p] - '0');
        ++p;
    }
    while (p < len && (s[p] == ' ' || s[p] == '\t'))
        ++p;
    if (!hasDigit || p != len)
        return FALSE;
    *outVal = val;
    return TRUE;
}

/* 本地化 etc/materialitemwithnpc*.tbl 的 [npc] 段硬编码韩文 NPC 名称，完整保留后续任务材料映射 */
static BOOL build_localized_material_npc_tbl(const BYTE *orig, DWORD origLen,
                                             BYTE **outBuf, DWORD *outLen,
                                             int *outReplaced)
{
    DWORD npcTagOff = (DWORD)-1;
    DWORD npcBodyOff = 0;
    DWORD endNpcOff = (DWORD)-1;
    DWORD pos;
    DWORD i;
    int replaced = 0;
    ByteBuilder bb = { NULL, 0, 0 };

    *outBuf = NULL;
    *outLen = 0;
    if (outReplaced)
        *outReplaced = 0;
    if (!orig || origLen < 16u || g_lang == 1)
        return FALSE;

    for (i = 0; i + 5u <= origLen; ++i)
    {
        if (memcmp(orig + i, "[npc]", 5u) == 0)
        {
            npcTagOff = i;
            break;
        }
    }
    if (npcTagOff == (DWORD)-1)
        return FALSE;

    npcBodyOff = npcTagOff + 5u;
    while (npcBodyOff < origLen && orig[npcBodyOff] != '\n')
        ++npcBodyOff;
    if (npcBodyOff < origLen && orig[npcBodyOff] == '\n')
        ++npcBodyOff;

    for (i = npcBodyOff; i + 6u <= origLen; ++i)
    {
        if (memcmp(orig + i, "[/npc]", 6u) == 0)
        {
            endNpcOff = i;
            break;
        }
    }
    if (endNpcOff == (DWORD)-1 || endNpcOff <= npcBodyOff)
        return FALSE;

    if (!bb_append(&bb, orig, npcBodyOff))
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }

    pos = npcBodyOff;
    while (pos < endNpcOff)
    {
        DWORD lineStart = pos;
        DWORD lineEnd = pos;
        DWORD nextPos;
        DWORD trimmedLen;
        int npcId = 0;

        while (lineEnd < endNpcOff && orig[lineEnd] != '\n')
            ++lineEnd;
        nextPos = (lineEnd < endNpcOff && orig[lineEnd] == '\n') ? (lineEnd + 1u) : lineEnd;
        trimmedLen = lineEnd - lineStart;
        while (trimmedLen > 0 && orig[lineStart + trimmedLen - 1u] == '\r')
            --trimmedLen;

        if (parse_positive_int_line((const char *)(orig + lineStart), trimmedLen, &npcId) && nextPos < endNpcOff)
        {
            DWORD nameStart = nextPos;
            DWORD nameEnd = nameStart;
            DWORD afterNamePos;
            DWORD nameTrimLen;
            const wchar_t *locW;

            while (nameEnd < endNpcOff && orig[nameEnd] != '\n')
                ++nameEnd;
            afterNamePos = (nameEnd < endNpcOff && orig[nameEnd] == '\n') ? (nameEnd + 1u) : nameEnd;
            nameTrimLen = nameEnd - nameStart;
            while (nameTrimLen > 0 && orig[nameStart + nameTrimLen - 1u] == '\r')
                --nameTrimLen;

            locW = find_material_npc_name_w(npcId);
            if (locW && nameTrimLen >= 2u && orig[nameStart] == '`' && orig[nameStart + nameTrimLen - 1u] == '`')
            {
                char nameMb[128] = {0};
                char pairBuf[192] = {0};
                int mbLen = WideCharToMultiByte(g_langCodePage, 0, locW, -1, nameMb, (int)sizeof(nameMb), "?", NULL);
                if (mbLen > 1)
                {
                    int w = snprintf(pairBuf, sizeof(pairBuf), "%d\r\n`%s`\r\n", npcId, nameMb);
                    if (w > 0 && (size_t)w < sizeof(pairBuf))
                    {
                        if (!bb_append(&bb, pairBuf, (DWORD)w))
                        {
                            HeapFree(GetProcessHeap(), 0, bb.data);
                            return FALSE;
                        }
                        ++replaced;
                        pos = afterNamePos;
                        continue;
                    }
                }
            }
        }

        if (!bb_append(&bb, orig + lineStart, nextPos - lineStart))
        {
            HeapFree(GetProcessHeap(), 0, bb.data);
            return FALSE;
        }
        pos = nextPos;
    }

    if (replaced <= 0 || !bb_append(&bb, orig + endNpcOff, origLen - endNpcOff) || !bb_reserve(&bb, 1u))
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }
    bb.data[bb.len] = 0;

    *outBuf = bb.data;
    *outLen = bb.len;
    if (outReplaced)
        *outReplaced = replaced;
    return TRUE;
}

/* 将异界地图脚本的 [necessary party] 人数下限原地改写为 1（单人即可进入，等字节长度零扩张） */
static BOOL build_solo_otherverse_dgn(const BYTE *orig, DWORD origLen, BYTE **outBuf, DWORD *outLen)
{
    static const char kTag[] = "[necessary party]";
    const DWORD kTagLen = (DWORD)(sizeof(kTag) - 1u);
    BYTE *copy;
    DWORD i;
    BOOL patched = FALSE;

    *outBuf = NULL;
    *outLen = 0;
    if (!orig || origLen <= kTagLen)
        return FALSE;

    copy = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)origLen + 2u);
    if (!copy)
        return FALSE;
    memcpy(copy, orig, origLen);
    copy[origLen] = 0;

    for (i = 0; i + kTagLen < origLen; ++i)
    {
        if (memcmp(copy + i, kTag, kTagLen) == 0)
        {
            DWORD p = i + kTagLen;
            while (p < origLen && (copy[p] == ' ' || copy[p] == '\t' || copy[p] == '\r' || copy[p] == '\n'))
                ++p;
            if (p < origLen && copy[p] >= '2' && copy[p] <= '9')
            {
                copy[p] = '1';
                patched = TRUE;
                break;
            }
        }
    }

    if (!patched)
    {
        HeapFree(GetProcessHeap(), 0, copy);
        return FALSE;
    }

    *outBuf = copy;
    *outLen = origLen;
    return TRUE;
}

static BOOL get_virtual_pvf_bytes(void *cpackSelf, VirtualPvfKind kind,
                                  const BYTE **outData, DWORD *outLen)
{
    *outData = NULL;
    *outLen = 0;

    if (kind == VPVF_ADMIN_BOLT_OBJ)
    {
        *outData = (const BYTE *)kAdminBoltObjScript;
        *outLen = (DWORD)(sizeof(kAdminBoltObjScript) - 1u);
        if (!g_loggedVirtualBoltObj)
        {
            g_loggedVirtualBoltObj = TRUE;
            write_log("Virtual PVF served passiveobject/common/dnf_admin.obj (%lu bytes)", *outLen);
        }
        return TRUE;
    }
    if (kind == VPVF_ADMIN_BOLT_ATK)
    {
        *outData = (const BYTE *)kAdminBoltAtkScript;
        *outLen = (DWORD)(sizeof(kAdminBoltAtkScript) - 1u);
        if (!g_loggedVirtualBoltAtk)
        {
            g_loggedVirtualBoltAtk = TRUE;
            write_log("Virtual PVF served passiveobject/common/attackinfo/dnf_admin.atk (%lu bytes)", *outLen);
        }
        return TRUE;
    }

    if (!cpackSelf || !g_origCPackAllocRead)
        return FALSE;

    EnterCriticalSection(&g_strLock);
    if (kind == VPVF_PASSIVEOBJECT_LST)
    {
        if (!g_augPassiveListAttempted)
        {
            BYTE *orig = NULL;
            DWORD origLen = 0;
            g_augPassiveListAttempted = TRUE;
            if (g_origCPackAllocRead(cpackSelf, NULL, L"passiveobject/passiveobject.lst", &orig, &origLen) == 0 && orig && origLen > 0)
            {
                DWORD extraLen = (DWORD)(sizeof(kAdminPassiveListAppend) - 1u);
                BYTE *buf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)origLen + extraLen + 2u);
                if (buf)
                {
                    memcpy(buf, orig, origLen);
                    memcpy(buf + origLen, kAdminPassiveListAppend, extraLen);
                    buf[origLen + extraLen] = 0;
                    g_augPassiveListBytes = buf;
                    g_augPassiveListSize = origLen + extraLen;
                    write_log("Virtual PVF augmented passiveobject/passiveobject.lst (+46010, %lu -> %lu bytes)",
                              origLen, g_augPassiveListSize);
                }
                DNF_FN_FREE(orig);
            }
        }
        if (g_augPassiveListBytes && g_augPassiveListSize > 0)
        {
            *outData = g_augPassiveListBytes;
            *outLen = g_augPassiveListSize;
            LeaveCriticalSection(&g_strLock);
            return TRUE;
        }
    }
    else if (kind == VPVF_ADMIN_TITLE_EQU)
    {
        if (!g_augAdminTitleAttempted)
        {
            BYTE *orig = NULL;
            DWORD origLen = 0;
            g_augAdminTitleAttempted = TRUE;
            if (g_origCPackAllocRead(cpackSelf, NULL, L"equipment/character/common/title/dnf_administrator.equ", &orig, &origLen) == 0 && orig && origLen > 0)
            {
                char explainBlock[600] = {0};
                DWORD extraLen = 0;
                if (build_admin_title_explain_block(explainBlock, sizeof(explainBlock), &extraLen))
                {
                    BYTE *buf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)origLen + extraLen + 2u);
                    if (buf)
                    {
                        memcpy(buf, orig, origLen);
                        memcpy(buf + origLen, explainBlock, extraLen);
                        buf[origLen + extraLen] = 0;
                        g_augAdminTitleBytes = buf;
                        g_augAdminTitleSize = origLen + extraLen;
                        write_log("Virtual PVF augmented dnf_administrator.equ (%lu -> %lu bytes)",
                                  origLen, g_augAdminTitleSize);
                    }
                }
                DNF_FN_FREE(orig);
            }
        }
        if (g_augAdminTitleBytes && g_augAdminTitleSize > 0)
        {
            *outData = g_augAdminTitleBytes;
            *outLen = g_augAdminTitleSize;
            LeaveCriticalSection(&g_strLock);
            return TRUE;
        }
    }
    else if (kind == VPVF_COIN_STK)
    {
        if (!g_augCoinStkAttempted)
        {
            BYTE *orig = NULL;
            DWORD origLen = 0;
            g_augCoinStkAttempted = TRUE;
            if (g_origCPackAllocRead(cpackSelf, NULL, L"stackable/coin.stk", &orig, &origLen) == 0 && orig && origLen > 0)
            {
                char hdrBlock[768] = {0};
                DWORD hdrLen = 0;
                const char *gradePos = NULL;
                DWORD i;
                for (i = 0; i + 7u <= origLen; ++i)
                {
                    if (memcmp(orig + i, "[grade]", 7u) == 0)
                    {
                        gradePos = (const char *)(orig + i);
                        break;
                    }
                }
                if (gradePos != NULL && build_coin_stk_header_block(hdrBlock, sizeof(hdrBlock), &hdrLen))
                {
                    DWORD tailOff = (DWORD)((const BYTE *)gradePos - orig);
                    DWORD tailLen = origLen - tailOff;
                    BYTE *buf = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)hdrLen + tailLen + 2u);
                    if (buf)
                    {
                        memcpy(buf, hdrBlock, hdrLen);
                        memcpy(buf + hdrLen, orig + tailOff, tailLen);
                        buf[hdrLen + tailLen] = 0;
                        g_augCoinStkBytes = buf;
                        g_augCoinStkSize = hdrLen + tailLen;
                        write_log("Virtual PVF localized stackable/coin.stk (%lu -> %lu bytes)",
                                  origLen, g_augCoinStkSize);
                    }
                }
                DNF_FN_FREE(orig);
            }
        }
        if (g_augCoinStkBytes && g_augCoinStkSize > 0)
        {
            *outData = g_augCoinStkBytes;
            *outLen = g_augCoinStkSize;
            LeaveCriticalSection(&g_strLock);
            return TRUE;
        }
    }
    else if (kind == VPVF_MATERIAL_NPC_REAL || kind == VPVF_MATERIAL_NPC)
    {
        const wchar_t *pvfName = (kind == VPVF_MATERIAL_NPC_REAL)
            ? L"etc/materialitemwithnpc_real.tbl"
            : L"etc/materialitemwithnpc.tbl";
        BYTE **cacheBytes = (kind == VPVF_MATERIAL_NPC_REAL)
            ? &g_augMaterialNpcRealBytes
            : &g_augMaterialNpcBytes;
        DWORD *cacheSize = (kind == VPVF_MATERIAL_NPC_REAL)
            ? &g_augMaterialNpcRealSize
            : &g_augMaterialNpcSize;
        BOOL *attempted = (kind == VPVF_MATERIAL_NPC_REAL)
            ? &g_augMaterialNpcRealAttempted
            : &g_augMaterialNpcAttempted;

        if (!*attempted)
        {
            BYTE *orig = NULL;
            DWORD origLen = 0;
            *attempted = TRUE;
            if (g_origCPackAllocRead(cpackSelf, NULL, pvfName, &orig, &origLen) == 0 && orig && origLen > 0)
            {
                BYTE *locBuf = NULL;
                DWORD locLen = 0;
                int replaced = 0;
                if (build_localized_material_npc_tbl(orig, origLen, &locBuf, &locLen, &replaced) && locBuf && locLen > 0)
                {
                    *cacheBytes = locBuf;
                    *cacheSize = locLen;
                    write_log("Virtual PVF localized %S (lang=%d cp=%u, replaced=%d, %lu -> %lu bytes)",
                              pvfName, g_lang, (unsigned)g_langCodePage, replaced, origLen, locLen);
                }
                DNF_FN_FREE(orig);
            }
        }
        if (*cacheBytes && *cacheSize > 0)
        {
            *outData = *cacheBytes;
            *outLen = *cacheSize;
            LeaveCriticalSection(&g_strLock);
            return TRUE;
        }
    }
    else if (kind == VPVF_OTHERVERSE_GOBLIN || kind == VPVF_OTHERVERSE_CASTLE || kind == VPVF_OTHERVERSE_DOGS)
    {
        static const wchar_t *const kOtherversePaths[3] = {
            L"dungeon/impossible/goblinkingdom.dgn",
            L"dungeon/impossible/activeskycastle.dgn",
            L"dungeon/impossible/ranjerusdogs.dgn"
        };
        int slot = (int)(kind - VPVF_OTHERVERSE_GOBLIN);
        if (!g_augOtherverseAttempted[slot])
        {
            BYTE *orig = NULL;
            DWORD origLen = 0;
            g_augOtherverseAttempted[slot] = TRUE;
            if (g_origCPackAllocRead(cpackSelf, NULL, kOtherversePaths[slot], &orig, &origLen) == 0 && orig && origLen > 0)
            {
                BYTE *soloBuf = NULL;
                DWORD soloLen = 0;
                if (build_solo_otherverse_dgn(orig, origLen, &soloBuf, &soloLen) && soloBuf && soloLen > 0)
                {
                    g_augOtherverseBytes[slot] = soloBuf;
                    g_augOtherverseSize[slot] = soloLen;
                    write_log("Virtual PVF patched Otherverse solo entry %S ([necessary party] -> 1, %lu bytes)",
                              kOtherversePaths[slot], soloLen);
                }
                DNF_FN_FREE(orig);
            }
        }
        if (g_augOtherverseBytes[slot] && g_augOtherverseSize[slot] > 0)
        {
            *outData = g_augOtherverseBytes[slot];
            *outLen = g_augOtherverseSize[slot];
            LeaveCriticalSection(&g_strLock);
            return TRUE;
        }
    }
    LeaveCriticalSection(&g_strLock);
    return FALSE;
}

/* ============================================================================
 * 通用 PVF 内联脚本文本外置词条化叠加层（零改动磁盘 Script.pvf）
 * 将 stackable/（含 1,649 张异界远古二/净化增幅书设计图与硬编码消耗品）、
 * equipment/（硬编码装备/称号/宠物装备）及 equipment/character/partset/（56 套远古二异界套装
 * 与高级/稀有装扮套装）中硬编码字面量，在内存中按外置 Strings\*.txt 精确改写为 <13::key>/<3::key>
 * ============================================================================ */

typedef struct PathIdSlot
{
    DWORD       hash;
    const char *path;
    DWORD       pathLen;
    DWORD       itemId;
    BYTE        used;
} PathIdSlot;

typedef struct PathIdTable
{
    PathIdSlot *slots;
    DWORD       cap;
    DWORD       count;
    char       *arena;
} PathIdTable;

typedef struct ExtKeySlot
{
    DWORD       hash;
    const char *key;
    DWORD       keyLen;
    BYTE        used;
} ExtKeySlot;

typedef struct ExtKeyTable
{
    ExtKeySlot *slots;
    DWORD       cap;
    DWORD       count;
    char       *arena;
} ExtKeyTable;

static PathIdTable g_stkPathMap = { NULL, 0, 0, NULL };
static PathIdTable g_eqPathMap  = { NULL, 0, 0, NULL };
static ExtKeyTable g_stkExtKeys = { NULL, 0, 0, NULL };
static ExtKeyTable g_eqExtKeys  = { NULL, 0, 0, NULL };
static BOOL        g_inlineLocAttempted = FALSE;
static volatile LONG g_inlineLocReady = 0;
static volatile LONG g_inlineLocRewrittenCount = 0;
static volatile LONG g_inlineLocPartsetCount = 0;

static BOOL normalize_pvf_path_ascii(const wchar_t *path, char *outNorm, size_t outCap)
{
    size_t i = 0;
    const wchar_t *p = path;

    if (!p || !p[0] || outCap < 16u)
        return FALSE;

    while (*p == L'/' || *p == L'\\')
        ++p;

    while (*p && i + 1u < outCap)
    {
        wchar_t c = *p++;
        if (c > 0x7Fu)
            return FALSE;
        if (c == L'\\')
            c = L'/';
        else if (c >= L'A' && c <= L'Z')
            c = (wchar_t)(c - L'A' + L'a');
        if (c == L'/' && i > 0u && outNorm[i - 1u] == '/')
            continue;
        outNorm[i++] = (char)c;
    }
    if (*p != L'\0')
        return FALSE;
    outNorm[i] = '\0';

    if (i > 7u && memcmp(outNorm, "script/", 7u) == 0)
    {
        memmove(outNorm, outNorm + 7u, i - 6u);
    }
    return outNorm[0] != '\0';
}

static BOOL is_ws_byte(BYTE b)
{
    return (b == ' ' || b == '\t' || b == '\r' || b == '\n');
}

static BOOL build_path_id_table_from_lst(const BYTE *buf, DWORD len, PathIdTable *tbl)
{
    DWORD estPairs = 64u;
    DWORD p = 0;
    DWORD cap = 256u;
    DWORD mask;
    PathIdSlot *slots;
    char *arena;
    DWORD arenaPos = 0;
    BOOL hasId = FALSE;
    DWORD curId = 0;

    if (!buf || len == 0 || !tbl)
        return FALSE;

    for (p = 0; p < len; ++p)
    {
        if (buf[p] == '`')
            ++estPairs;
    }
    estPairs = (estPairs / 2u) + 32u;
    while (cap < estPairs * 2u)
        cap *= 2u;
    mask = cap - 1u;

    slots = (PathIdSlot *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (size_t)cap * sizeof(PathIdSlot));
    arena = (char *)HeapAlloc(GetProcessHeap(), 0, (size_t)len + 64u);
    if (!slots || !arena)
    {
        if (slots) HeapFree(GetProcessHeap(), 0, slots);
        if (arena) HeapFree(GetProcessHeap(), 0, arena);
        return FALSE;
    }

    p = 0;
    while (p < len)
    {
        while (p < len && is_ws_byte(buf[p]))
            ++p;
        if (p >= len)
            break;

        /* 跳过行注释或 #PVF_File 头部标记 */
        if ((p + 1u < len && buf[p] == '/' && buf[p + 1u] == '/') || buf[p] == '#')
        {
            while (p < len && buf[p] != '\n')
                ++p;
            continue;
        }

        if (buf[p] >= '0' && buf[p] <= '9')
        {
            DWORD val = 0;
            BOOL ok = TRUE;
            while (p < len && !is_ws_byte(buf[p]))
            {
                if (buf[p] < '0' || buf[p] > '9')
                {
                    ok = FALSE;
                    while (p < len && !is_ws_byte(buf[p]))
                        ++p;
                    break;
                }
                val = val * 10u + (DWORD)(buf[p] - '0');
                ++p;
            }
            hasId = ok;
            curId = val;
            continue;
        }

        if (buf[p] == '`')
        {
            DWORD start = p + 1u;
            DWORD end = start;
            while (end < len && buf[end] != '`')
                ++end;
            if (end < len && hasId && end > start)
            {
                DWORD q;
                DWORD outStart = arenaPos;
                for (q = start; q < end; ++q)
                {
                    char ch = (char)buf[q];
                    if (ch == '\\')
                        ch = '/';
                    else if (ch >= 'A' && ch <= 'Z')
                        ch = (char)(ch - 'A' + 'a');
                    if (ch == '/' && arenaPos == outStart)
                        continue;
                    if (ch == '/' && arenaPos > outStart && arena[arenaPos - 1u] == '/')
                        continue;
                    arena[arenaPos++] = ch;
                }
                if (arenaPos > outStart)
                {
                    DWORD pathLen = arenaPos - outStart;
                    const char *normPath = arena + outStart;
                    DWORD h = hash_key_bytes(normPath, pathLen);
                    DWORD slot = h & mask;
                    arena[arenaPos++] = '\0';
                    while (slots[slot].used)
                    {
                        if (slots[slot].hash == h && slots[slot].pathLen == pathLen &&
                            memcmp(slots[slot].path, normPath, pathLen) == 0)
                        {
                            break;
                        }
                        slot = (slot + 1u) & mask;
                    }
                    if (!slots[slot].used)
                    {
                        slots[slot].used = 1;
                        slots[slot].hash = h;
                        slots[slot].path = normPath;
                        slots[slot].pathLen = pathLen;
                        slots[slot].itemId = curId;
                        ++tbl->count;
                    }
                }
            }
            hasId = FALSE;
            p = (end < len) ? (end + 1u) : len;
            continue;
        }

        hasId = FALSE;
        while (p < len && !is_ws_byte(buf[p]))
            ++p;
    }

    tbl->slots = slots;
    tbl->cap = cap;
    tbl->arena = arena;
    return tbl->count > 0;
}

static BOOL lookup_path_id(const PathIdTable *tbl, const char *relPath, DWORD relLen, DWORD *outItemId)
{
    DWORD mask, h, slot;
    if (!tbl || !tbl->slots || tbl->cap == 0 || !relPath || relLen == 0)
        return FALSE;
    mask = tbl->cap - 1u;
    h = hash_key_bytes(relPath, relLen);
    slot = h & mask;
    while (tbl->slots[slot].used)
    {
        if (tbl->slots[slot].hash == h && tbl->slots[slot].pathLen == relLen &&
            memcmp(tbl->slots[slot].path, relPath, relLen) == 0)
        {
            *outItemId = tbl->slots[slot].itemId;
            return TRUE;
        }
        slot = (slot + 1u) & mask;
    }
    return FALSE;
}

static BOOL build_ext_key_table(const wchar_t *relTxtPathW, ExtKeyTable *tbl)
{
    wchar_t fullPath[MAX_PATH] = {0};
    BYTE *txtBytes = NULL;
    DWORD txtLen = 0;
    DWORD estLines = 64u;
    DWORD p, cap = 256u, mask;
    DWORD totalKeyBytes = 64u;
    ExtKeySlot *slots;
    char *arena;
    DWORD arenaPos = 0;

    build_client_path(relTxtPathW, fullPath);
    if (!read_external_txt_as_mbcs(fullPath, &txtBytes, &txtLen) || !txtBytes || txtLen == 0)
        return FALSE;

    /* 第一遍估算行数与键名总字节数（仅保留有非空译文的 key，避免替换为空串） */
    p = 0;
    while (p < txtLen)
    {
        DWORD start = p, end, lineLen, keyLen = 0;
        while (p < txtLen && txtBytes[p] != '\n')
            ++p;
        end = p;
        if (p < txtLen && txtBytes[p] == '\n')
            ++p;
        while (end > start && (txtBytes[end - 1u] == '\r' || txtBytes[end - 1u] == ' ' || txtBytes[end - 1u] == '\t'))
            --end;
        lineLen = end - start;
        if (parse_key_line((const char *)(txtBytes + start), lineLen, &keyLen) && keyLen + 1u < lineLen)
        {
            ++estLines;
            totalKeyBytes += keyLen + 1u;
        }
    }

    while (cap < estLines * 2u)
        cap *= 2u;
    mask = cap - 1u;

    slots = (ExtKeySlot *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (size_t)cap * sizeof(ExtKeySlot));
    arena = (char *)HeapAlloc(GetProcessHeap(), 0, (size_t)totalKeyBytes + 64u);
    if (!slots || !arena)
    {
        if (slots) HeapFree(GetProcessHeap(), 0, slots);
        if (arena) HeapFree(GetProcessHeap(), 0, arena);
        HeapFree(GetProcessHeap(), 0, txtBytes);
        return FALSE;
    }

    p = 0;
    while (p < txtLen)
    {
        DWORD start = p, end, lineLen, keyLen = 0;
        while (p < txtLen && txtBytes[p] != '\n')
            ++p;
        end = p;
        if (p < txtLen && txtBytes[p] == '\n')
            ++p;
        while (end > start && (txtBytes[end - 1u] == '\r' || txtBytes[end - 1u] == ' ' || txtBytes[end - 1u] == '\t'))
            --end;
        lineLen = end - start;
        if (parse_key_line((const char *)(txtBytes + start), lineLen, &keyLen) && keyLen + 1u < lineLen)
        {
            const char *kPtr = (const char *)(txtBytes + start);
            DWORD h = hash_key_bytes(kPtr, keyLen);
            DWORD slot = h & mask;
            while (slots[slot].used)
            {
                if (slots[slot].hash == h && slots[slot].keyLen == keyLen &&
                    memcmp(slots[slot].key, kPtr, keyLen) == 0)
                {
                    goto next_ext_key_line;
                }
                slot = (slot + 1u) & mask;
            }
            if (arenaPos + keyLen + 1u <= totalKeyBytes + 64u)
            {
                char *dst = arena + arenaPos;
                memcpy(dst, kPtr, keyLen);
                dst[keyLen] = '\0';
                arenaPos += keyLen + 1u;
                slots[slot].used = 1;
                slots[slot].hash = h;
                slots[slot].key = dst;
                slots[slot].keyLen = keyLen;
                ++tbl->count;
            }
        }
    next_ext_key_line:;
    }

    HeapFree(GetProcessHeap(), 0, txtBytes);
    tbl->slots = slots;
    tbl->cap = cap;
    tbl->arena = arena;
    return tbl->count > 0;
}

static BOOL ext_key_exists(const ExtKeyTable *tbl, const char *key, DWORD keyLen)
{
    DWORD mask, h, slot;
    if (!tbl || !tbl->slots || tbl->cap == 0 || !key || keyLen == 0)
        return FALSE;
    mask = tbl->cap - 1u;
    h = hash_key_bytes(key, keyLen);
    slot = h & mask;
    while (tbl->slots[slot].used)
    {
        if (tbl->slots[slot].hash == h && tbl->slots[slot].keyLen == keyLen &&
            memcmp(tbl->slots[slot].key, key, keyLen) == 0)
        {
            return TRUE;
        }
        slot = (slot + 1u) & mask;
    }
    return FALSE;
}

static void ensure_inline_loc_tables(void *cpackSelf)
{
    if (g_inlineLocReady || !cpackSelf || !g_origCPackAllocRead)
        return;

    EnterCriticalSection(&g_strLock);
    if (!g_inlineLocAttempted)
    {
        BYTE *stkLst = NULL, *eqLst = NULL;
        DWORD stkLstLen = 0, eqLstLen = 0;
        g_inlineLocAttempted = TRUE;

        if (g_origCPackAllocRead(cpackSelf, NULL, L"stackable/stackable.lst", &stkLst, &stkLstLen) == 0 && stkLst && stkLstLen > 0)
        {
            build_path_id_table_from_lst(stkLst, stkLstLen, &g_stkPathMap);
            DNF_FN_FREE(stkLst);
        }
        if (g_origCPackAllocRead(cpackSelf, NULL, L"equipment/equipment.lst", &eqLst, &eqLstLen) == 0 && eqLst && eqLstLen > 0)
        {
            build_path_id_table_from_lst(eqLst, eqLstLen, &g_eqPathMap);
            DNF_FN_FREE(eqLst);
        }

        build_ext_key_table(L"Strings\\stackable.txt", &g_stkExtKeys);
        build_ext_key_table(L"Strings\\equipment.txt", &g_eqExtKeys);

        if (g_stkExtKeys.count > 0 || g_eqExtKeys.count > 0)
        {
            InterlockedExchange(&g_inlineLocReady, 1);
            write_log("Inline PVF script localization ready: stkIds=%lu eqIds=%lu stkKeys=%lu eqKeys=%lu",
                      (unsigned long)g_stkPathMap.count, (unsigned long)g_eqPathMap.count,
                      (unsigned long)g_stkExtKeys.count, (unsigned long)g_eqExtKeys.count);
        }
    }
    LeaveCriticalSection(&g_strLock);
}

static BOOL match_tag_at(const BYTE *buf, DWORD len, DWORD pos, const char *tag, DWORD tagLen)
{
    if (pos + tagLen > len)
        return FALSE;
    if (pos > 0u && !is_ws_byte(buf[pos - 1u]))
        return FALSE;
    if (memcmp(buf + pos, tag, tagLen) != 0)
        return FALSE;
    if (pos + tagLen < len && !is_ws_byte(buf[pos + tagLen]))
        return FALSE;
    return TRUE;
}

static BOOL rewrite_partset_inline_script(const char *norm, const BYTE *orig, DWORD origLen,
                                          BYTE **outBuf, DWORD *outLen)
{
    const char *base = norm + 28; /* 跳过 "equipment/character/partset/" */
    size_t baseLen = strlen(base);
    char stem[96] = {0};
    char setKey[128] = {0};
    int setKeyLen;
    DWORD p = 0, copyFrom = 0;
    int currentTier = 0;
    int replaced = 0;
    ByteBuilder bb = { NULL, 0, 0 };

    if (baseLen <= 4u || baseLen >= sizeof(stem) + 4u || strcmp(base + baseLen - 4u, ".equ") != 0)
        return FALSE;
    memcpy(stem, base, baseLen - 4u);
    stem[baseLen - 4u] = '\0';

    setKeyLen = snprintf(setKey, sizeof(setKey), "%s_set_name", stem);
    if (setKeyLen <= 0 || (size_t)setKeyLen >= sizeof(setKey))
        return FALSE;
    if (!ext_key_exists(&g_eqExtKeys, setKey, (DWORD)setKeyLen))
        return FALSE;

    while (p < origLen)
    {
        if (orig[p] != '[')
        {
            ++p;
            continue;
        }

        if (match_tag_at(orig, origLen, p, "[piece set ability]", 19u))
        {
            DWORD q = p + 19u;
            int val = 0;
            BOOL hasDigit = FALSE;
            while (q < origLen && is_ws_byte(orig[q]))
                ++q;
            while (q < origLen && orig[q] >= '0' && orig[q] <= '9')
            {
                hasDigit = TRUE;
                val = val * 10 + (int)(orig[q] - '0');
                ++q;
            }
            currentTier = hasDigit ? val : 0;
            p = q;
            continue;
        }
        if (match_tag_at(orig, origLen, p, "[/piece set ability]", 20u))
        {
            currentTier = 0;
            p += 20u;
            continue;
        }

        if (match_tag_at(orig, origLen, p, "[set name]", 10u))
        {
            DWORD q = p + 10u;
            while (q < origLen && is_ws_byte(orig[q]))
                ++q;
            if (q < origLen && orig[q] == '`')
            {
                DWORD end = q + 1u;
                while (end < origLen && orig[end] != '`')
                    ++end;
                if (end < origLen && end > q + 1u)
                {
                    char refBuf[160];
                    int refLen = snprintf(refBuf, sizeof(refBuf), "<3::%s>", setKey);
                    if (refLen > 0 && (size_t)refLen < sizeof(refBuf))
                    {
                        if (!bb_append(&bb, orig + copyFrom, q - copyFrom) ||
                            !bb_append(&bb, refBuf, (DWORD)refLen))
                        {
                            if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
                            return FALSE;
                        }
                        copyFrom = end + 1u;
                        ++replaced;
                        p = copyFrom;
                        continue;
                    }
                }
            }
            p = q;
            continue;
        }

        if (currentTier > 0 && match_tag_at(orig, origLen, p, "[parameter basic explain]", 25u))
        {
            DWORD q = p + 25u;
            while (q < origLen && is_ws_byte(orig[q]))
                ++q;
            if (q < origLen && orig[q] == '`')
            {
                DWORD end = q + 1u;
                while (end < origLen && orig[end] != '`')
                    ++end;
                if (end < origLen && end > q + 1u)
                {
                    char pKey[128];
                    int pKeyLen = snprintf(pKey, sizeof(pKey), "%s_partset%d", stem, currentTier);
                    if (pKeyLen > 0 && (size_t)pKeyLen < sizeof(pKey) &&
                        ext_key_exists(&g_eqExtKeys, pKey, (DWORD)pKeyLen))
                    {
                        char refBuf[160];
                        int refLen = snprintf(refBuf, sizeof(refBuf), "<3::%s>", pKey);
                        if (refLen > 0 && (size_t)refLen < sizeof(refBuf))
                        {
                            if (!bb_append(&bb, orig + copyFrom, q - copyFrom) ||
                                !bb_append(&bb, refBuf, (DWORD)refLen))
                            {
                                if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
                                return FALSE;
                            }
                            copyFrom = end + 1u;
                            ++replaced;
                            p = copyFrom;
                            continue;
                        }
                    }
                }
            }
            p = q;
            continue;
        }

        ++p;
    }

    if (replaced <= 0)
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }

    if (!bb_append(&bb, orig + copyFrom, origLen - copyFrom) || !bb_reserve(&bb, 2u))
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }
    bb.data[bb.len] = 0;
    *outBuf = bb.data;
    *outLen = bb.len;

    if (InterlockedIncrement(&g_inlineLocPartsetCount) <= 3)
    {
        write_log("Inline PVF partset localized: %s -> %d field(s)", norm, replaced);
    }
    return TRUE;
}

static BOOL rewrite_item_inline_script(const char *norm, BOOL isStackable, DWORD itemId,
                                       const BYTE *orig, DWORD origLen,
                                       BYTE **outBuf, DWORD *outLen)
{
    typedef struct TagSpec
    {
        const char *tag;
        DWORD       tagLen;
        const char *prefix;
    } TagSpec;

    static const TagSpec kStkTags[] = {
        { "[name]",        6u,  "name"        },
        { "[explain]",     9u,  "explain"     },
        { "[flavor text]", 13u, "flavor_text" },
    };
    static const TagSpec kEqTags[] = {
        { "[name]",           6u,  "name"           },
        { "[explain]",        9u,  "explain"        },
        { "[basic explain]",  15u, "basic_explain"  },
        { "[detail explain]", 16u, "detail_explain" },
        { "[flavor text]",    13u, "flavor_text"    },
    };

    const TagSpec *tags = isStackable ? kStkTags : kEqTags;
    size_t tagCount = isStackable ? _countof(kStkTags) : _countof(kEqTags);
    const ExtKeyTable *keyTbl = isStackable ? &g_stkExtKeys : &g_eqExtKeys;
    int fileId = isStackable ? 13 : 3;
    DWORD p = 0, copyFrom = 0;
    int replaced = 0;
    ByteBuilder bb = { NULL, 0, 0 };

    while (p < origLen)
    {
        size_t ti;
        if (orig[p] != '[')
        {
            ++p;
            continue;
        }

        for (ti = 0; ti < tagCount; ++ti)
        {
            if (match_tag_at(orig, origLen, p, tags[ti].tag, tags[ti].tagLen))
            {
                DWORD q = p + tags[ti].tagLen;
                while (q < origLen && is_ws_byte(orig[q]))
                    ++q;
                if (q < origLen && orig[q] == '`')
                {
                    DWORD end = q + 1u;
                    while (end < origLen && orig[end] != '`')
                        ++end;
                    if (end < origLen && end > q + 1u)
                    {
                        char keyBuf[64];
                        int keyLen = snprintf(keyBuf, sizeof(keyBuf), "%s_%lu",
                                              tags[ti].prefix, (unsigned long)itemId);
                        if (keyLen > 0 && (size_t)keyLen < sizeof(keyBuf) &&
                            ext_key_exists(keyTbl, keyBuf, (DWORD)keyLen))
                        {
                            char refBuf[96];
                            int refLen = snprintf(refBuf, sizeof(refBuf), "<%d::%s>", fileId, keyBuf);
                            if (refLen > 0 && (size_t)refLen < sizeof(refBuf))
                            {
                                if (!bb_append(&bb, orig + copyFrom, q - copyFrom) ||
                                    !bb_append(&bb, refBuf, (DWORD)refLen))
                                {
                                    if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
                                    return FALSE;
                                }
                                copyFrom = end + 1u;
                                ++replaced;
                                p = copyFrom;
                                goto next_item_scan;
                            }
                        }
                    }
                }
                p = q;
                goto next_item_scan;
            }
        }
        ++p;
    next_item_scan:;
    }

    if (replaced <= 0)
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }

    if (!bb_append(&bb, orig + copyFrom, origLen - copyFrom) || !bb_reserve(&bb, 2u))
    {
        if (bb.data) HeapFree(GetProcessHeap(), 0, bb.data);
        return FALSE;
    }
    bb.data[bb.len] = 0;
    *outBuf = bb.data;
    *outLen = bb.len;

    if (InterlockedIncrement(&g_inlineLocRewrittenCount) <= 3)
    {
        write_log("Inline PVF script localized (sample): %s (id=%lu) -> %d field(s)",
                  norm, (unsigned long)itemId, replaced);
    }
    return TRUE;
}

static BOOL try_localize_inline_pvf_script(void *cpackSelf, const wchar_t *path,
                                           const BYTE *orig, DWORD origLen,
                                           BYTE **outBuf, DWORD *outLen)
{
    char norm[MAX_PATH];
    size_t normLen;
    BOOL isStk = FALSE, isEq = FALSE;

    *outBuf = NULL;
    *outLen = 0;

    if (g_stringPack != 1 || g_langCodePage == 949 || !path || !orig || origLen < 8u)
        return FALSE;
    /* 跳过二进制 0xB0D0 脚本（Citris 2009 为明文脚本，仅防御性检查） */
    if (orig[0] == 0xB0u && orig[1] == 0xD0u)
        return FALSE;

    if (!normalize_pvf_path_ascii(path, norm, sizeof(norm)))
        return FALSE;
    normLen = strlen(norm);
    if (normLen < 12u)
        return FALSE;

    if (memcmp(norm, "stackable/", 10u) == 0)
        isStk = TRUE;
    else if (memcmp(norm, "equipment/", 10u) == 0)
        isEq = TRUE;
    else
        return FALSE;

    /* 排除 .lst / .str 等列表与词条表文件 */
    if (normLen >= 4u && (memcmp(norm + normLen - 4u, ".lst", 4u) == 0 ||
                          memcmp(norm + normLen - 4u, ".str", 4u) == 0))
        return FALSE;

    ensure_inline_loc_tables(cpackSelf);
    if (!g_inlineLocReady)
        return FALSE;

    if (isEq && normLen > 32u && memcmp(norm, "equipment/character/partset/", 28u) == 0)
    {
        return rewrite_partset_inline_script(norm, orig, origLen, outBuf, outLen);
    }

    {
        const char *rel = norm + 10u;
        DWORD relLen = (DWORD)(normLen - 10u);
        DWORD itemId = 0;
        if (lookup_path_id(isStk ? &g_stkPathMap : &g_eqPathMap, rel, relLen, &itemId))
        {
            return rewrite_item_inline_script(norm, isStk, itemId, orig, origLen, outBuf, outLen);
        }
    }
    return FALSE;
}

static BYTE __fastcall hook_CPackExists(void *self, void *edxUnused, const wchar_t *path)
{
    VirtualPvfKind vkind = match_virtual_pvf_kind(path);
    (void)edxUnused;
    if (vkind == VPVF_ADMIN_BOLT_OBJ || vkind == VPVF_ADMIN_BOLT_ATK)
        return 1;
    return g_origCPackExists(self, NULL, path);
}

static int __cdecl hook_PvfGetEntrySize(const wchar_t *path)
{
    VirtualPvfKind vkind = match_virtual_pvf_kind(path);
    if (vkind != VPVF_NONE)
    {
        const BYTE *vdata = NULL;
        DWORD vlen = 0;
        if (get_virtual_pvf_bytes((void *)0x010E2AE0u, vkind, &vdata, &vlen))
            return (int)vlen;
    }
    return g_origPvfGetEntrySize(path);
}

static int __fastcall hook_CPackAllocRead(void *self, void *edxUnused,
                                          const wchar_t *path, BYTE **outBuf, DWORD *outSize)
{
    VirtualPvfKind vkind = match_virtual_pvf_kind(path);
    int rc;
    int idx;
    (void)edxUnused;

    if (vkind != VPVF_NONE && outBuf && outSize)
    {
        const BYTE *vdata = NULL;
        DWORD vlen = 0;
        if (get_virtual_pvf_bytes(self, vkind, &vdata, &vlen))
        {
            DWORD allocBytes = (vlen + 7u) & ~3u;
            BYTE *dnfBuf = (BYTE *)DNF_FN_OPERATOR_NEW(allocBytes);
            if (dnfBuf)
            {
                memcpy(dnfBuf, vdata, vlen);
                memset(dnfBuf + vlen, 0, allocBytes - vlen);
                *outBuf = dnfBuf;
                *outSize = vlen;
                return 0;
            }
        }
    }

    rc = g_origCPackAllocRead(self, NULL, path, outBuf, outSize);
    if (rc != 0 || !outBuf || !*outBuf || !outSize)
        return rc;

    if (g_stringPack != 1)
        return rc;

    idx = match_strpack_index(path);
    if (idx >= 0)
    {
        const BYTE *merged = NULL;
        DWORD mergedLen = 0;
        if (get_or_build_merged_str(idx, *outBuf, *outSize, &merged, &mergedLen))
        {
            DWORD allocBytes = (mergedLen + 7u) & ~3u;
            BYTE *dnfBuf = (BYTE *)DNF_FN_OPERATOR_NEW(allocBytes);
            if (dnfBuf)
            {
                memcpy(dnfBuf, merged, mergedLen);
                memset(dnfBuf + mergedLen, 0, allocBytes - mergedLen);
                DNF_FN_FREE(*outBuf);
                *outBuf = dnfBuf;
                *outSize = mergedLen;
            }
        }
    }
    else if (g_langCodePage != 949 && *outSize > 0)
    {
        BYTE *rewritten = NULL;
        DWORD rewrittenLen = 0;
        if (try_localize_inline_pvf_script(self, path, *outBuf, *outSize, &rewritten, &rewrittenLen) && rewritten)
        {
            DWORD allocBytes = (rewrittenLen + 7u) & ~3u;
            BYTE *dnfBuf = (BYTE *)DNF_FN_OPERATOR_NEW(allocBytes);
            if (dnfBuf)
            {
                memcpy(dnfBuf, rewritten, rewrittenLen);
                memset(dnfBuf + rewrittenLen, 0, allocBytes - rewrittenLen);
                DNF_FN_FREE(*outBuf);
                *outBuf = dnfBuf;
                *outSize = rewrittenLen;
            }
            HeapFree(GetProcessHeap(), 0, rewritten);
        }
    }
    return rc;
}

static int __fastcall hook_CPackReadEntry(void *self, void *edxUnused,
                                          const wchar_t *path, BYTE *buf, DWORD bufCap, DWORD *outRead)
{
    VirtualPvfKind vkind = match_virtual_pvf_kind(path);
    int rc;
    int idx;
    (void)edxUnused;

    if (vkind != VPVF_NONE && buf && outRead)
    {
        const BYTE *vdata = NULL;
        DWORD vlen = 0;
        if (get_virtual_pvf_bytes(self, vkind, &vdata, &vlen) && vlen <= bufCap)
        {
            memcpy(buf, vdata, vlen);
            if (vlen < bufCap)
                buf[vlen] = 0;
            *outRead = vlen;
            return 0;
        }
    }

    if (g_stringPack == 1 && buf && outRead)
    {
        idx = match_strpack_index(path);
        if (idx >= 0 && g_origCPackAllocRead)
        {
            BYTE *origBuf = NULL;
            DWORD origSize = 0;
            if (g_origCPackAllocRead(self, NULL, path, &origBuf, &origSize) == 0 && origBuf)
            {
                const BYTE *merged = NULL;
                DWORD mergedLen = 0;
                if (get_or_build_merged_str(idx, origBuf, origSize, &merged, &mergedLen) && mergedLen <= bufCap)
                {
                    memcpy(buf, merged, mergedLen);
                    if (mergedLen < bufCap)
                        buf[mergedLen] = 0;
                    *outRead = mergedLen;
                    DNF_FN_FREE(origBuf);
                    return 0;
                }
                DNF_FN_FREE(origBuf);
            }
        }
    }

    rc = g_origCPackReadEntry(self, NULL, path, buf, bufCap, outRead);
    if (rc == 0 && g_stringPack == 1 && g_langCodePage != 949 && buf && outRead && *outRead > 0)
    {
        BYTE *rewritten = NULL;
        DWORD rewrittenLen = 0;
        if (try_localize_inline_pvf_script(self, path, buf, *outRead, &rewritten, &rewrittenLen) && rewritten)
        {
            if (rewrittenLen <= bufCap)
            {
                memcpy(buf, rewritten, rewrittenLen);
                if (rewrittenLen < bufCap)
                    buf[rewrittenLen] = 0;
                *outRead = rewrittenLen;
            }
            HeapFree(GetProcessHeap(), 0, rewritten);
        }
    }
    return rc;
}

/* ============================================================================
 * 内置 5 语种 dnf.str 替换钩子（0x00C5D581 fwrite，1:1 对齐原版 Citris+0xE730）
 * ============================================================================ */

typedef size_t (__cdecl *DnfFwriteFn)(const void *buf, size_t size, size_t count, void *fp);
static DnfFwriteFn g_origDnfFwrite = NULL;

typedef LONG (NTAPI *RtlDecompressBufferFn)(USHORT format, PUCHAR uncompressedBuf, ULONG uncompressedBufSize,
                                            PUCHAR compressedBuf, ULONG compressedBufSize, PULONG finalUncompressedSize);

static BOOL load_embedded_lz5s_resource(WORD resId, BYTE **outBuf, DWORD *outLen)
{
    HRSRC hRes;
    HGLOBAL hData;
    const BYTE *blob;
    DWORD blobLen, rawLen;
    ULONG finalLen = 0;
    BYTE *plain;
    HMODULE ntdll;
    RtlDecompressBufferFn fnDecompress;

    *outBuf = NULL;
    *outLen = 0;

    if (!g_selfInstance)
    {
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           (LPCWSTR)&load_embedded_lz5s_resource, &g_selfInstance);
    }
    if (!g_selfInstance)
        return FALSE;

    hRes = FindResourceW(g_selfInstance, MAKEINTRESOURCEW(resId), (LPCWSTR)RT_RCDATA);
    if (!hRes)
        return FALSE;

    blobLen = SizeofResource(g_selfInstance, hRes);
    hData = LoadResource(g_selfInstance, hRes);
    blob = hData ? (const BYTE *)LockResource(hData) : NULL;
    if (!blob || blobLen <= 8u || memcmp(blob, "LZ5S", 4) != 0)
        return FALSE;

    rawLen = *(const DWORD *)(blob + 4);
    if (rawLen == 0 || rawLen > 8u * 1024u * 1024u)
        return FALSE;

    ntdll = GetModuleHandleW(L"ntdll.dll");
    if (!ntdll)
        ntdll = LoadLibraryW(L"ntdll.dll");
    fnDecompress = ntdll ? (RtlDecompressBufferFn)GetProcAddress(ntdll, "RtlDecompressBuffer") : NULL;
    if (!fnDecompress)
        return FALSE;

    plain = (BYTE *)HeapAlloc(GetProcessHeap(), 0, (size_t)rawLen + 4u);
    if (!plain)
        return FALSE;

    if (fnDecompress(LZNT1_FORMAT_STD, plain, rawLen, (PUCHAR)(blob + 8), blobLen - 8u, &finalLen) != 0 ||
        finalLen == 0 || finalLen > rawLen)
    {
        HeapFree(GetProcessHeap(), 0, plain);
        return FALSE;
    }

    plain[finalLen] = 0;
    *outBuf = plain;
    *outLen = finalLen;
    return TRUE;
}

static BOOL load_embedded_dnf_str(int lang, BYTE **outBuf, DWORD *outLen)
{
    if (lang < 0 || lang > 4)
        lang = 3;
    return load_embedded_lz5s_resource((WORD)(IDR_DNF_STR_BASE + (WORD)lang), outBuf, outLen);
}

/* 商城礼包及内含装扮简体中文汉化字典（仅在 Lang=3 模式下于初始化阶段一次性加载，后续无锁只读） */
static const BYTE  *g_cashShopZhBlob = NULL;
static DWORD        g_cashShopZhBlobLen = 0;
static DWORD        g_cashShopZhCount = 0;
static const DWORD *g_cashShopZhOffsets = NULL;

static void load_cashshop_zh_table(void)
{
    BYTE *buf = NULL;
    DWORD len = 0;
    DWORD count;

    if (g_lang != 3 || g_cashShopZhBlob != NULL)
        return;

    if (!load_embedded_lz5s_resource((WORD)IDR_CASHSHOP_ZH_CN, &buf, &len))
    {
        write_log("WARN: Failed to load embedded CashShop zh-CN dictionary (RCDATA #%u)", (unsigned)IDR_CASHSHOP_ZH_CN);
        return;
    }

    if (len < 4u)
    {
        HeapFree(GetProcessHeap(), 0, buf);
        return;
    }

    count = *(const DWORD *)buf;
    if (count == 0 || count > 100000u || (size_t)len < 4u + (size_t)count * 4u)
    {
        HeapFree(GetProcessHeap(), 0, buf);
        return;
    }

    g_cashShopZhBlob = buf;
    g_cashShopZhBlobLen = len;
    g_cashShopZhCount = count;
    g_cashShopZhOffsets = (const DWORD *)(buf + 4);
    write_log("CashShop zh-CN dictionary loaded (%lu entries, %lu bytes)",
              (unsigned long)count, (unsigned long)len);
}

static size_t __cdecl hook_DnfFwrite(const void *buf, size_t size, size_t count, void *fp)
{
    /* DNF.exe 0x00B2E7AA 调用 0x00C5D581 写出解密后的临时 dnf.str，返回地址固定为 0x00B2E7AF */
    if ((DWORD_PTR)_ReturnAddress() == 0x00B2E7AFu && fp != NULL)
    {
        BYTE *customBuf = NULL;
        DWORD customLen = 0;
        const char *sourceTag = NULL;

        if (g_stringPack == 1)
        {
            wchar_t extDnfTxt[MAX_PATH] = {0};
            build_client_path(L"Strings\\dnf.txt", extDnfTxt);
            if (read_external_txt_as_mbcs(extDnfTxt, &customBuf, &customLen) && customBuf && customLen > 0)
                sourceTag = "Strings\\dnf.txt";
        }

        if (!customBuf && load_embedded_dnf_str(g_lang, &customBuf, &customLen))
            sourceTag = "embedded";

        if (customBuf && customLen > 0)
        {
            size_t written = g_origDnfFwrite(customBuf, (size_t)customLen, 1, fp);
            write_log("Replaced dnf.str (%s, lang=%d cp=%u, %lu -> %lu bytes)",
                      sourceTag ? sourceTag : "embedded", g_lang, g_langCodePage,
                      (unsigned long)(size * count), (unsigned long)customLen);
            HeapFree(GetProcessHeap(), 0, customBuf);
            return written;
        }
    }

    return g_origDnfFwrite(buf, size, count, fp);
}

/* ============================================================================
 * 多语言代码页与字符集 IAT 适配（免 Locale Emulator 跨语言系统零乱码）
 * ============================================================================ */

static UINT (WINAPI *g_realGetACP)(void) = NULL;
static UINT (WINAPI *g_realGetOEMCP)(void) = NULL;
static BOOL (WINAPI *g_realGetCPInfo)(UINT, LPCPINFO) = NULL;
static int  (WINAPI *g_realGetLocaleInfoW)(LCID, LCTYPE, LPWSTR, int) = NULL;
static int  (WINAPI *g_realMultiByteToWideChar)(UINT, DWORD, LPCCH, int, LPWSTR, int) = NULL;
static int  (WINAPI *g_realWideCharToMultiByte)(UINT, DWORD, LPCWCH, int, LPSTR, int, LPCCH, LPBOOL) = NULL;
static HFONT (WINAPI *g_realCreateFontW)(int, int, int, int, int, DWORD, DWORD, DWORD,
                                         DWORD, DWORD, DWORD, DWORD, DWORD, LPCWSTR) = NULL;
static BOOL  (WINAPI *g_realGetCharABCWidthsW)(HDC, UINT, UINT, LPABC) = NULL;
static BOOL  (WINAPI *g_realTextOutW)(HDC, int, int, LPCWSTR, int) = NULL;
static HANDLE (WINAPI *g_realCreateFileW)(LPCWSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE) = NULL;
static HANDLE (WINAPI *g_realCreateFileA)(LPCSTR, DWORD, DWORD, LPSECURITY_ATTRIBUTES, DWORD, DWORD, HANDLE) = NULL;
static BOOL g_loggedPvfShareRelax = FALSE;

static HANDLE WINAPI iat_CreateFileW(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
                                     LPSECURITY_ATTRIBUTES lpSecurityAttributes, DWORD dwCreationDisposition,
                                     DWORD dwFlagsAndAttributes, HANDLE hTemplateFile)
{
    if (lpFileName && dwDesiredAccess == GENERIC_READ && dwShareMode == 0)
    {
        /* 原版 DNF.exe CPack::Open (0x00B34BCD) 以 dwShareMode=0 独占打开 Script.pvf，导致游戏运行期间
         * 启动器装备辞典与服务端均无法共享只读；对纯只读打开统一放宽为 FILE_SHARE_READ | FILE_SHARE_WRITE */
        dwShareMode = FILE_SHARE_READ | FILE_SHARE_WRITE;
        if (!g_loggedPvfShareRelax && (wcsstr(lpFileName, L"Script.pvf") || wcsstr(lpFileName, L"script.pvf")))
        {
            g_loggedPvfShareRelax = TRUE;
            write_log("Relaxed exclusive Script.pvf read lock to shared read mode");
        }
    }
    return g_realCreateFileW(lpFileName, dwDesiredAccess, dwShareMode,
                             lpSecurityAttributes, dwCreationDisposition,
                             dwFlagsAndAttributes, hTemplateFile);
}

static HANDLE WINAPI iat_CreateFileA(LPCSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
                                     LPSECURITY_ATTRIBUTES lpSecurityAttributes, DWORD dwCreationDisposition,
                                     DWORD dwFlagsAndAttributes, HANDLE hTemplateFile)
{
    if (lpFileName && dwDesiredAccess == GENERIC_READ && dwShareMode == 0)
        dwShareMode = FILE_SHARE_READ | FILE_SHARE_WRITE;
    return g_realCreateFileA(lpFileName, dwDesiredAccess, dwShareMode,
                             lpSecurityAttributes, dwCreationDisposition,
                             dwFlagsAndAttributes, hTemplateFile);
}

static UINT WINAPI iat_GetACP(void)
{
    return g_langCodePage;
}

static UINT WINAPI iat_GetOEMCP(void)
{
    return g_langCodePage;
}

static BOOL WINAPI iat_GetCPInfo(UINT codePage, LPCPINFO lpCPInfo)
{
    if (codePage == CP_ACP || codePage == CP_OEMCP)
        codePage = g_langCodePage;
    return g_realGetCPInfo(codePage, lpCPInfo);
}

static int WINAPI iat_GetLocaleInfoW(LCID locale, LCTYPE lcType, LPWSTR lpLCData, int cchData)
{
    if (lcType == LOCALE_ICOUNTRY && (DWORD_PTR)_ReturnAddress() == 0x0040CEF6u)
    {
        if (lpLCData && cchData >= 3)
        {
            lpLCData[0] = L'8';
            lpLCData[1] = L'2';
            lpLCData[2] = L'\0';
            return 3;
        }
    }
    return g_realGetLocaleInfoW(locale, lcType, lpLCData, cchData);
}

static const wchar_t *lookup_legacy_cash_kr_translation(LPCCH src, int cbMultiByte)
{
    unsigned char first;
    size_t len, i;

    if (g_lang == 1 || !src)
        return NULL;

    first = (unsigned char)src[0];
    /* 快速路径过滤：仅匹配高位字节或 '1'/'2'/'5'/'C'/'P' 开头（100개/200개/500개 세트、Coin 10/50/100、PvP 승점） */
    if (first < 0x80u && first != '1' && first != '2' && first != '5' && first != 'C' && first != 'P')
        return NULL;

    if (cbMultiByte < 0)
    {
        len = 0;
        while (len < 220u && src[len] != '\0')
            ++len;
        if (len >= 220u)
            return NULL;
    }
    else
    {
        len = (size_t)cbMultiByte;
        while (len > 0 && src[len - 1] == '\0')
            --len;
        if (len == 0 || len >= 220u)
            return NULL;
    }

    for (i = 0; i < _countof(g_legacyCashKrMap); ++i)
    {
        if (g_legacyCashKrMap[i].cp949Len == len &&
            memcmp(g_legacyCashKrMap[i].cp949Bytes, src, len) == 0)
        {
            switch (g_lang)
            {
            case 0: return g_legacyCashKrMap[i].en;
            case 2: return g_legacyCashKrMap[i].zhTw;
            case 4: return g_legacyCashKrMap[i].ja;
            case 3:
            default:
                return g_legacyCashKrMap[i].zhCn;
            }
        }
    }
    return NULL;
}

typedef struct CashShopSuffixEntry
{
    const char    *asciiSuffix;
    size_t         asciiLen;
    const wchar_t *zhSuffix;
    size_t         zhWlen;
} CashShopSuffixEntry;

/* 商城装扮颜色/款式后缀映射表（与 cashshop_zh_cn.lz 严格同步，采用 \u 转义避免代码页歧义） */
static const CashShopSuffixEntry g_cashShopSuffixTable[] = {
    { "[Type A]",     8,  L" [A\u6B3E]",      6 },
    { "[Type B]",     8,  L" [B\u6B3E]",      6 },
    { "[Type C]",     8,  L" [C\u6B3E]",      6 },
    { "[Type D]",     8,  L" [D\u6B3E]",      6 },
    { "[A]",          3,  L" [A\u6B3E]",      6 },
    { "[B]",          3,  L" [B\u6B3E]",      6 },
    { "[C]",          3,  L" [C\u6B3E]",      6 },
    { "[D]",          3,  L" [D\u6B3E]",      6 },
    { "[Red Set]",    9,  L" [\u7EA2]",       4 },
    { "[red set]",    9,  L" [\u7EA2]",       4 },
    { "[Blue Set]",   10, L" [\u84DD]",       4 },
    { "[blue set]",   10, L" [\u84DD]",       4 },
    { "[Black Set]",  11, L" [\u9ED1]",       4 },
    { "[black set]",  11, L" [\u9ED1]",       4 },
    { "[White Set]",  11, L" [\u767D]",       4 },
    { "[white set]",  11, L" [\u767D]",       4 },
    { "[Pink Set]",   10, L" [\u7C89]",       4 },
    { "[pink set]",   10, L" [\u7C89]",       4 },
    { "[Purple Set]", 12, L" [\u7D2B]",       4 },
    { "[purple set]", 12, L" [\u7D2B]",       4 },
    { "[Brown Set]",  11, L" [\u68D5]",       4 },
    { "[brown set]",  11, L" [\u68D5]",       4 },
    { "[Navy set]",   10, L" [\u85CF\u9752]", 5 },
    { "[Navy Set]",   10, L" [\u85CF\u9752]", 5 }
};

static DWORD fnv1a_32_bytes(const BYTE *p, size_t len)
{
    DWORD h = 2166136261u;
    size_t i;
    for (i = 0; i < len; ++i)
    {
        h ^= (DWORD)p[i];
        h *= 16777619u;
    }
    return h;
}

static const wchar_t *find_cashshop_zh_exact(const BYTE *src, size_t len, BOOL allowSuffixOnly, size_t *outWlen)
{
    DWORD targetHash;
    DWORD lo = 0, hi = g_cashShopZhCount;

    if (!g_cashShopZhBlob || g_cashShopZhCount == 0 || !src || len == 0 || len > 0xFFFFu)
        return NULL;

    targetHash = fnv1a_32_bytes(src, len);
    while (lo < hi)
    {
        DWORD mid = lo + ((hi - lo) >> 1);
        DWORD off = g_cashShopZhOffsets[mid];
        DWORD recHash;

        if (off + 8u > g_cashShopZhBlobLen)
            return NULL;
        recHash = *(const DWORD *)(g_cashShopZhBlob + off);
        if (recHash < targetHash)
        {
            lo = mid + 1u;
        }
        else if (recHash > targetHash)
        {
            hi = mid;
        }
        else
        {
            /* 命中哈希后定位到同哈希区间首条并顺序精确比对，完整兼容哈希碰撞 */
            DWORD idx = mid;
            while (idx > 0)
            {
                DWORD prevOff = g_cashShopZhOffsets[idx - 1u];
                if (prevOff + 4u > g_cashShopZhBlobLen ||
                    *(const DWORD *)(g_cashShopZhBlob + prevOff) != targetHash)
                    break;
                --idx;
            }
            while (idx < g_cashShopZhCount)
            {
                DWORD curOff = g_cashShopZhOffsets[idx];
                WORD recSrcLen, recZhWlenFlags, zwlen;
                size_t zhByteOff, zhTotalBytes;

                if (curOff + 8u > g_cashShopZhBlobLen)
                    break;
                if (*(const DWORD *)(g_cashShopZhBlob + curOff) != targetHash)
                    break;

                recSrcLen = *(const WORD *)(g_cashShopZhBlob + curOff + 4u);
                recZhWlenFlags = *(const WORD *)(g_cashShopZhBlob + curOff + 6u);
                zwlen = (WORD)(recZhWlenFlags & 0x7FFFu);
                zhByteOff = (size_t)curOff + 8u + (size_t)recSrcLen + ((size_t)recSrcLen & 1u);
                zhTotalBytes = ((size_t)zwlen + 1u) * sizeof(wchar_t);

                if ((size_t)recSrcLen == len &&
                    zhByteOff + zhTotalBytes <= (size_t)g_cashShopZhBlobLen &&
                    memcmp(g_cashShopZhBlob + curOff + 8u, src, len) == 0)
                {
                    if (!allowSuffixOnly && (recZhWlenFlags & CASHSHOP_FLAG_SUFFIX_ONLY) != 0)
                        return NULL;
                    if (outWlen)
                        *outWlen = (size_t)zwlen;
                    return (const wchar_t *)(g_cashShopZhBlob + zhByteOff);
                }
                ++idx;
            }
            return NULL;
        }
    }
    return NULL;
}

static const wchar_t *lookup_cashshop_zh_translation(LPCCH src, int cbMultiByte,
                                                     wchar_t *stackBuf, size_t stackCap,
                                                     size_t *outWlen)
{
    unsigned char first;
    size_t len;
    const wchar_t *exactHit;

    if (g_lang != 3 || !g_cashShopZhBlob || !src)
        return NULL;

    /* 快速路径过滤：全部商城礼包与散件原串均以英文字母或 '2'/'8' 开头 */
    first = (unsigned char)src[0];
    if (!((first >= 'A' && first <= 'Z') ||
          (first >= 'a' && first <= 'z') ||
          first == '2' || first == '8'))
        return NULL;

    if (cbMultiByte < 0)
    {
        len = 0;
        while (len <= 96u && src[len] != '\0')
            ++len;
        if (len < 10u || len > 96u)
            return NULL;
    }
    else
    {
        len = (size_t)cbMultiByte;
        while (len > 0 && src[len - 1u] == '\0')
            --len;
        if (len < 10u || len > 96u)
            return NULL;
    }

    /* 1. 优先精确命中（仅允许独立出现的礼包名、副标题与无后缀散件） */
    exactHit = find_cashshop_zh_exact((const BYTE *)src, len, FALSE, outWlen);
    if (exactHit != NULL)
        return exactHit;

    /* 2. 尾部为 ']' 时尝试剥离款式/颜色后缀并动态拼接（兼容零空格或双空格变体） */
    if (src[len - 1u] == ']' && stackBuf != NULL && stackCap > 0)
    {
        size_t i;
        for (i = 0; i < _countof(g_cashShopSuffixTable); ++i)
        {
            const CashShopSuffixEntry *ent = &g_cashShopSuffixTable[i];
            if (len > ent->asciiLen &&
                memcmp(src + len - ent->asciiLen, ent->asciiSuffix, ent->asciiLen) == 0)
            {
                size_t baseLen = len - ent->asciiLen;
                size_t baseWlen = 0;
                const wchar_t *baseZh;

                while (baseLen > 0 && src[baseLen - 1u] == ' ')
                    --baseLen;
                if (baseLen < 3u)
                    break;

                baseZh = find_cashshop_zh_exact((const BYTE *)src, baseLen, TRUE, &baseWlen);
                if (baseZh != NULL && baseWlen + ent->zhWlen + 1u <= stackCap)
                {
                    memcpy(stackBuf, baseZh, baseWlen * sizeof(wchar_t));
                    memcpy(stackBuf + baseWlen, ent->zhSuffix, ent->zhWlen * sizeof(wchar_t));
                    stackBuf[baseWlen + ent->zhWlen] = L'\0';
                    if (outWlen)
                        *outWlen = baseWlen + ent->zhWlen;
                    return stackBuf;
                }
                break;
            }
        }
    }

    return NULL;
}

static int WINAPI iat_MultiByteToWideChar(UINT codePage, DWORD dwFlags,
                                          LPCCH lpMultiByteStr, int cbMultiByte,
                                          LPWSTR lpWideCharStr, int cchWideChar)
{
    /* 修复原版 Script.pvf 硬编码 CP949 韩文消耗品乱码，并在简体中文模式下汉化商城礼包与内含装扮 */
    if ((codePage == CP_ACP || codePage == CP_OEMCP || codePage == g_langCodePage) &&
        lpMultiByteStr != NULL && cbMultiByte != 0)
    {
        wchar_t cashShopStackBuf[128];
        size_t wlen = 0;
        const wchar_t *mapped = lookup_legacy_cash_kr_translation(lpMultiByteStr, cbMultiByte);
        if (mapped != NULL)
            wlen = wcslen(mapped);
        else if (g_lang == 3)
            mapped = lookup_cashshop_zh_translation(lpMultiByteStr, cbMultiByte,
                                                    cashShopStackBuf, _countof(cashShopStackBuf), &wlen);

        if (mapped != NULL)
        {
            BOOL includeNull = (cbMultiByte < 0) || (cbMultiByte > 0 && lpMultiByteStr[cbMultiByte - 1] == '\0');
            int needed = (int)(wlen + (includeNull ? 1u : 0u));
            if (cchWideChar == 0)
                return needed;
            if (!lpWideCharStr || cchWideChar < needed)
            {
                SetLastError(ERROR_INSUFFICIENT_BUFFER);
                return 0;
            }
            if (wlen > 0)
                memcpy(lpWideCharStr, mapped, wlen * sizeof(wchar_t));
            if (includeNull)
                lpWideCharStr[wlen] = L'\0';
            return needed;
        }
    }

    /* 仅重定向默认 ANSI/OEM 代码页，不劫持显式传入的代码页（DNF 内部已通过 0x01079A2C 统一驱动） */
    if (codePage == CP_ACP || codePage == CP_OEMCP)
        codePage = g_langCodePage;
    return g_realMultiByteToWideChar(codePage, dwFlags, lpMultiByteStr, cbMultiByte, lpWideCharStr, cchWideChar);
}

static int WINAPI iat_WideCharToMultiByte(UINT codePage, DWORD dwFlags,
                                          LPCWCH lpWideCharStr, int cchWideChar,
                                          LPSTR lpMultiByteStr, int cbMultiByte,
                                          LPCCH lpDefaultChar, LPBOOL lpUsedDefaultChar)
{
    if (codePage == CP_ACP || codePage == CP_OEMCP)
        codePage = g_langCodePage;
    return g_realWideCharToMultiByte(codePage, dwFlags, lpWideCharStr, cchWideChar,
                                     lpMultiByteStr, cbMultiByte, lpDefaultChar, lpUsedDefaultChar);
}

static HFONT WINAPI iat_CreateFontW(int cHeight, int cWidth, int cEscapement, int cOrientation,
                                    int cWeight, DWORD bItalic, DWORD bUnderline, DWORD bStrikeOut,
                                    DWORD iCharSet, DWORD iOutPrecision, DWORD iClipPrecision,
                                    DWORD iQuality, DWORD iPitchAndFamily, LPCWSTR pszFaceName)
{
    int largeMode = g_loadFontLargeMode;
    if (largeMode != 0 && g_loadFontTid == GetCurrentThreadId())
    {
        /* 中文 NPC 对话框 (size=30 -> 34px) 与横幅大字 (size=26 -> 30px) 统一采用微软雅黑/正黑 Semibold，
         * 避免 4 槽位汉字映射回退为细笔画宋体 SimSun */
        LPCWSTR smoothFace = (g_lang == 2) ? L"Microsoft JhengHei" : L"Microsoft YaHei";
        int smoothHeight = (largeMode == 30) ? 34 : 30;
        int cellLimit = (largeMode == 30) ? 33 : 29;
        HFONT hf = g_realCreateFontW(smoothHeight, 0, cEscapement, cOrientation, FW_SEMIBOLD,
                                     bItalic, bUnderline, bStrikeOut, g_langCharSet,
                                     iOutPrecision, iClipPrecision, ANTIALIASED_QUALITY,
                                     iPitchAndFamily, smoothFace);
        if (hf)
        {
            register_zh_smooth_font(hf, cellLimit);
            return hf;
        }
    }

    if (iCharSet == HANGEUL_CHARSET || iCharSet == DEFAULT_CHARSET || iCharSet == ANSI_CHARSET)
        iCharSet = g_langCharSet;
    return g_realCreateFontW(cHeight, cWidth, cEscapement, cOrientation, cWeight,
                             bItalic, bUnderline, bStrikeOut, iCharSet,
                             iOutPrecision, iClipPrecision, iQuality, iPitchAndFamily, pszFaceName);
}

static BOOL render_zh_smooth_glyph_cell(HDC hdc, int drawX, wchar_t ch, int cellLimit)
{
    DIBSECTION ds;
    MAT2 identity;
    GLYPHMETRICS gm;
    TEXTMETRICW tm;
    BYTE coverage[48 * 48];
    DWORD rc;
    int w, h, stride, drawW, drawH, left, top, py, px;
    int maxW, maxH;
    WORD *dst;

    memset(&ds, 0, sizeof(ds));
    if (GetObjectW(GetCurrentObject(hdc, OBJ_BITMAP), sizeof(ds), &ds) != (int)sizeof(ds) ||
        !ds.dsBm.bmBits || ds.dsBmih.biWidth != 40 ||
        (ds.dsBmih.biHeight != 40 && ds.dsBmih.biHeight != -40) ||
        ds.dsBmih.biBitCount != 16 || ds.dsBm.bmWidthBytes != 80)
    {
        return FALSE;
    }

    memset(&identity, 0, sizeof(identity));
    identity.eM11.value = 1;
    identity.eM22.value = 1;
    memset(&gm, 0, sizeof(gm));
    memset(&tm, 0, sizeof(tm));

    if (!GetTextMetricsW(hdc, &tm))
        return FALSE;

    rc = GetGlyphOutlineW(hdc, (UINT)ch, GGO_GRAY8_BITMAP, &gm, sizeof(coverage), coverage, &identity);
    if (rc == GDI_ERROR)
        return FALSE;

    w = (int)gm.gmBlackBoxX;
    h = (int)gm.gmBlackBoxY;
    if (w <= 0 || h <= 0)
        return TRUE; /* 空格或不可见空白符：保持 0x0101 背景透明即可 */

    stride = (w + 3) & ~3;
    if (stride * h > (int)sizeof(coverage))
        return FALSE;

    maxH = (cellLimit > 0 && cellLimit <= 40) ? cellLimit : 33;
    maxW = (maxH >= 2) ? (maxH - 2) : maxH; /* 0x00BA6ED2 扫描列上界为 cellW - 2 */
    drawW = (w < maxW) ? w : maxW;
    drawH = (h < maxH) ? h : maxH;

    /* 0x00BA6EF1 传入 drawX = -max(0, abcA)，与 gmptGlyphOrigin.x 相加即精确对齐左边界 0，避免右侧超扫被裁 */
    left = drawX + gm.gmptGlyphOrigin.x;
    if (left < 0) left = 0;
    if (left > maxW - drawW) left = maxW - drawW;

    top = tm.tmAscent - gm.gmptGlyphOrigin.y;
    if (top < 0) top = 0;
    if (top > maxH - drawH) top = maxH - drawH;

    GdiFlush();
    dst = (WORD *)ds.dsBm.bmBits;
    for (py = 0; py < drawH; ++py)
    {
        for (px = 0; px < drawW; ++px)
        {
            const BYTE *p = coverage + py * stride + px;
            unsigned sum = 8u * (unsigned)p[0];
            unsigned alpha;
            if (px > 0)     sum += (unsigned)p[-1];
            if (px + 1 < w) sum += (unsigned)p[1];
            if (py > 0)     sum += (unsigned)p[-stride];
            if (py + 1 < h) sum += (unsigned)p[stride];
            alpha = (sum * 255u + 384u) / 768u; /* 12 权重 × 64 级灰度，匹配 55KR 柔化核 */
            if (alpha > 255u) alpha = 255u;
            if (alpha > 0u)
                dst[(top + py) * 40 + (left + px)] = (WORD)(255u - alpha);
        }
    }
    return TRUE;
}

static BOOL WINAPI iat_TextOutW(HDC hdc, int x, int y, LPCWSTR lpString, int c)
{
    if ((DWORD_PTR)_ReturnAddress() == 0x00BA6EFBu && hdc != NULL && lpString != NULL && c == 1)
    {
        int cellLimit = find_zh_smooth_font_cell_limit((HFONT)GetCurrentObject(hdc, OBJ_FONT));
        if (cellLimit > 0 && render_zh_smooth_glyph_cell(hdc, x, lpString[0], cellLimit))
            return TRUE;
    }
    return g_realTextOutW(hdc, x, y, lpString, c);
}

static BOOL WINAPI iat_GetCharABCWidthsW(HDC hdc, UINT uFirstChar, UINT uLastChar, LPABC lpabc)
{
    BOOL ok = g_realGetCharABCWidthsW(hdc, uFirstChar, uLastChar, lpabc);
    if (ok && lpabc != NULL && uFirstChar == uLastChar)
    {
        UINT cap = g_loadFontAbcCap;
        if (cap != 0 && g_loadFontTid == GetCurrentThreadId() && lpabc->abcB > cap)
            lpabc->abcB = cap;
    }
    return ok;
}

/* ============================================================================
 * 窗口化、ScreenWidth/ScreenHeight 分辨率缩放与鼠标坐标精准同步
 * ============================================================================ */

typedef int (__fastcall *BuildDeviceListFn)(void *self, void *edxUnused);
static BuildDeviceListFn g_origBuildDeviceList = NULL;

static int __fastcall hook_BuildDeviceList(void *self, void *edxUnused)
{
    int hr;
    (void)edxUnused;

    if (g_windowed)
        ((BYTE *)self)[0x0D] = 0; /* m_bFullScreen = FALSE */

    hr = g_origBuildDeviceList(self, NULL);
    if (hr < 0)
    {
        /* 仅在无硬件 HAL（如远程桌面/受限会话）时兜底初始化第 0 适配器槽，避免 0x00BAAB4E 负下标越界崩溃 */
        BYTE *b = (BYTE *)self;
        *(DWORD *)(b + 0x27FC) = 0;
        *(DWORD *)(b + 0x2804 + 0x438) = 22u;                  /* D3DFMT_X8R8G8B8 */
        *(DWORD *)(b + 0x2804 + 0x4388) = 0;
        *(DWORD *)(b + 0x2804 + 0x440 + 0xC9C) = 0;
        *(DWORD *)(b + 0x2804 + 0x440 + 0xCA4) = 0;            /* D3DMULTISAMPLE_NONE */
        *(DWORD *)(b + 0x2804 + 0x440 + 0xE4 + 0x0C) = 0x40u;  /* D3DCREATE_HARDWARE_VERTEXPROCESSING */
        *(DWORD *)(b + 0x2804 + 0x440 + 0xE4 + 0x10) = 75u;    /* D3DFMT_D24S8 */
    }
    return hr;
}

static BOOL    (WINAPI *g_realAdjustWindowRect)(LPRECT, DWORD, BOOL) = NULL;
static BOOL    (WINAPI *g_realAdjustWindowRectEx)(LPRECT, DWORD, BOOL, DWORD) = NULL;
static HWND    (WINAPI *g_realCreateWindowExW)(DWORD, LPCWSTR, LPCWSTR, DWORD, int, int, int, int,
                                               HWND, HMENU, HINSTANCE, LPVOID) = NULL;
static BOOL    (WINAPI *g_realSetWindowPos)(HWND, HWND, int, int, int, int, UINT) = NULL;
static LRESULT (WINAPI *g_realDispatchMessageW)(const MSG *) = NULL;
static BOOL    (WINAPI *g_realClientToScreen)(HWND, LPPOINT) = NULL;

static void rewrite_client_rect_if_game_res(LPRECT rc)
{
    if (!g_windowed || !rc)
        return;
    if (rc->left == 0 && rc->top == 0 &&
        ((rc->right == 640 && rc->bottom == 480) || (rc->right == 800 && rc->bottom == 600)))
    {
        rc->right = g_screenWidth;
        rc->bottom = g_screenHeight;
    }
}

static BOOL WINAPI iat_AdjustWindowRect(LPRECT lpRect, DWORD dwStyle, BOOL bMenu)
{
    rewrite_client_rect_if_game_res(lpRect);
    return g_realAdjustWindowRect(lpRect, dwStyle, bMenu);
}

static BOOL WINAPI iat_AdjustWindowRectEx(LPRECT lpRect, DWORD dwStyle, BOOL bMenu, DWORD dwExStyle)
{
    rewrite_client_rect_if_game_res(lpRect);
    return g_realAdjustWindowRectEx(lpRect, dwStyle, bMenu, dwExStyle);
}

static void enable_physical_pixel_dpi_awareness(void)
{
    typedef BOOL (WINAPI *SetProcessDpiAwarenessContextFn)(HANDLE);
    typedef BOOL (WINAPI *SetProcessDPIAwareFn)(void);
    HMODULE user32 = GetModuleHandleW(L"user32.dll");
    if (!user32)
        user32 = LoadLibraryW(L"user32.dll");
    if (!user32)
        return;

    /* 提前启用 Per-Monitor V2 DPI 感知（-4），保证 125%/150%/200% 系统缩放下窗口按精确物理像素渲染 */
    {
        SetProcessDpiAwarenessContextFn setCtx =
            (SetProcessDpiAwarenessContextFn)GetProcAddress(user32, "SetProcessDpiAwarenessContext");
        if (setCtx && setCtx((HANDLE)(LONG_PTR)-4))
            return;
    }
    {
        SetProcessDPIAwareFn setLegacy =
            (SetProcessDPIAwareFn)GetProcAddress(user32, "SetProcessDPIAware");
        if (setLegacy)
            setLegacy();
    }
}

static void center_on_monitor_work_area(HWND hwnd, int w, int h, int *outX, int *outY)
{
    MONITORINFO mi;
    HMONITOR hMon;
    POINT pt = { 0, 0 };

    mi.cbSize = sizeof(mi);
    hMon = hwnd ? MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
                : MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
    if (hMon && GetMonitorInfoW(hMon, &mi))
    {
        int workW = mi.rcWork.right - mi.rcWork.left;
        int workH = mi.rcWork.bottom - mi.rcWork.top;
        const RECT *area = (w > workW || h > workH) ? &mi.rcMonitor : &mi.rcWork;
        int areaW = area->right - area->left;
        int areaH = area->bottom - area->top;
        *outX = area->left + (areaW > w ? (areaW - w) / 2 : 0);
        *outY = area->top + (areaH > h ? (areaH - h) / 2 : 0);
        return;
    }

    {
        int scrW = GetSystemMetrics(SM_CXSCREEN);
        int scrH = GetSystemMetrics(SM_CYSCREEN);
        *outX = scrW > w ? (scrW - w) / 2 : 0;
        *outY = scrH > h ? (scrH - h) / 2 : 0;
    }
}

static HWND WINAPI iat_CreateWindowExW(DWORD dwExStyle, LPCWSTR lpClassName, LPCWSTR lpWindowName,
                                       DWORD dwStyle, int x, int y, int nWidth, int nHeight,
                                       HWND hWndParent, HMENU hMenu, HINSTANCE hInstance, LPVOID lpParam)
{
    HWND hwnd;
    if (g_windowed && hWndParent == NULL && nWidth >= 640 && nHeight >= 480)
    {
        /* 保持原生 windowMode=1 无边框 WS_POPUP 窗口（无标题栏/边框）与满帧 PeekMessage 循环不变 */
        dwStyle = (dwStyle & ~(WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_DLGFRAME |
                               WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_POPUP;
        dwExStyle &= ~(WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME | WS_EX_STATICEDGE);
        nWidth = g_screenWidth;
        nHeight = g_screenHeight;
        center_on_monitor_work_area(NULL, nWidth, nHeight, &x, &y);
    }

    hwnd = g_realCreateWindowExW(dwExStyle, lpClassName, lpWindowName, dwStyle,
                                 x, y, nWidth, nHeight, hWndParent, hMenu, hInstance, lpParam);
    if (hwnd && hWndParent == NULL && nWidth >= 640 && nHeight >= 480)
        g_mainGameHwnd = hwnd;
    return hwnd;
}

static BOOL WINAPI iat_SetWindowPos(HWND hWnd, HWND hWndInsertAfter, int x, int y, int cx, int cy, UINT uFlags)
{
    if (g_windowed && g_mainGameHwnd != NULL && hWnd == g_mainGameHwnd &&
        !(uFlags & SWP_NOSIZE) && cx > 0 && cy > 0)
    {
        DWORD style = (DWORD)GetWindowLongW(hWnd, GWL_STYLE);
        DWORD exStyle = (DWORD)GetWindowLongW(hWnd, GWL_EXSTYLE);
        RECT rc640 = { 0, 0, 640, 480 };
        RECT rc800 = { 0, 0, 800, 600 };
        RECT rcTarget = { 0, 0, g_screenWidth, g_screenHeight };
        int w640 = 640, h640 = 480, w800 = 800, h800 = 600;
        int targetOuterW = g_screenWidth, targetOuterH = g_screenHeight;

        if (g_realAdjustWindowRectEx)
        {
            if (g_realAdjustWindowRectEx(&rc640, style, FALSE, exStyle))
            {
                w640 = rc640.right - rc640.left;
                h640 = rc640.bottom - rc640.top;
            }
            if (g_realAdjustWindowRectEx(&rc800, style, FALSE, exStyle))
            {
                w800 = rc800.right - rc800.left;
                h800 = rc800.bottom - rc800.top;
            }
            if (g_realAdjustWindowRectEx(&rcTarget, style, FALSE, exStyle))
            {
                targetOuterW = rcTarget.right - rcTarget.left;
                targetOuterH = rcTarget.bottom - rcTarget.top;
            }
        }

        if ((cx == 640 && cy == 480) || (cx == 800 && cy == 600) ||
            (cx == w640 && cy == h640) || (cx == w800 && cy == h800))
        {
            cx = targetOuterW;
            cy = targetOuterH;
            if (!(uFlags & SWP_NOMOVE))
                center_on_monitor_work_area(hWnd, cx, cy, &x, &y);
        }
    }
    return g_realSetWindowPos(hWnd, hWndInsertAfter, x, y, cx, cy, uFlags);
}

static LRESULT WINAPI iat_DispatchMessageW(const MSG *lpMsg)
{
    if (g_windowed && lpMsg &&
        lpMsg->message >= WM_MOUSEMOVE && lpMsg->message <= WM_XBUTTONDBLCLK &&
        lpMsg->message != WM_MOUSEWHEEL)
    {
        HWND hwnd = lpMsg->hwnd ? lpMsg->hwnd : g_mainGameHwnd;
        RECT rc;
        if (hwnd && GetClientRect(hwnd, &rc))
        {
            int clientW = rc.right - rc.left;
            int clientH = rc.bottom - rc.top;
            int logicW = (int)g_backBufWidth;
            int logicH = (int)g_backBufHeight;
            if (clientW > 0 && clientH > 0 && logicW > 0 && logicH > 0 &&
                (clientW != logicW || clientH != logicH))
            {
                MSG scaledMsg = *lpMsg;
                int rawX = (short)LOWORD(lpMsg->lParam);
                int rawY = (short)HIWORD(lpMsg->lParam);
                int mappedX = MulDiv(rawX, logicW, clientW);
                int mappedY = MulDiv(rawY, logicH, clientH);
                scaledMsg.lParam = MAKELPARAM((WORD)(short)mappedX, (WORD)(short)mappedY);
                return g_realDispatchMessageW(&scaledMsg);
            }
        }
    }
    return g_realDispatchMessageW(lpMsg);
}

static BOOL WINAPI iat_ClientToScreen(HWND hWnd, LPPOINT lpPoint)
{
    if (g_windowed && hWnd && lpPoint)
    {
        RECT rc;
        if (GetClientRect(hWnd, &rc))
        {
            int clientW = rc.right - rc.left;
            int clientH = rc.bottom - rc.top;
            int logicW = (int)g_backBufWidth;
            int logicH = (int)g_backBufHeight;
            if (clientW > 0 && clientH > 0 && logicW > 0 && logicH > 0 &&
                (clientW != logicW || clientH != logicH))
            {
                lpPoint->x = MulDiv(lpPoint->x, clientW, logicW);
                lpPoint->y = MulDiv(lpPoint->y, clientH, logicH);
            }
        }
    }
    return g_realClientToScreen(hWnd, lpPoint);
}

/* D3D8 窗口化设备包装器与高刷显示器模式去重缓存（保留全色深且防 BuildDeviceList 栈溢出） */
typedef struct D3D8DisplayMode
{
    UINT Width;
    UINT Height;
    UINT RefreshRate;
    UINT Format;
} D3D8DisplayMode;

static void *(WINAPI *g_realDirect3DCreate8)(UINT) = NULL;
static void **g_origD3d8Vtable = NULL;
static void  *g_windowedD3d8Vtable[17];
typedef HRESULT (WINAPI *CreateDevice8Fn)(void *, UINT, UINT, HWND, DWORD, void *, void **);
typedef UINT    (WINAPI *GetAdapterModeCount8Fn)(void *, UINT);
typedef HRESULT (WINAPI *EnumAdapterModes8Fn)(void *, UINT, UINT, D3D8DisplayMode *);

#define MAX_DEDUP_MODES 96u
static D3D8DisplayMode g_dedupModes[MAX_DEDUP_MODES];
static UINT            g_dedupModeCount = 0;
static UINT            g_dedupAdapter = 0xFFFFFFFFu;

static void rebuild_dedup_modes(void *self, UINT adapter)
{
    UINT rawCount = ((GetAdapterModeCount8Fn)g_origD3d8Vtable[6])(self, adapter);
    UINT i;
    g_dedupModeCount = 0;
    g_dedupAdapter = adapter;

    for (i = 0; i < rawCount && g_dedupModeCount < MAX_DEDUP_MODES; ++i)
    {
        D3D8DisplayMode m;
        UINT j;
        BOOL exists = FALSE;
        if (((EnumAdapterModes8Fn)g_origD3d8Vtable[7])(self, adapter, i, &m) != S_OK)
            continue;
        for (j = 0; j < g_dedupModeCount; ++j)
        {
            if (g_dedupModes[j].Width == m.Width &&
                g_dedupModes[j].Height == m.Height &&
                g_dedupModes[j].Format == m.Format)
            {
                if (m.RefreshRate == 60u || (g_dedupModes[j].RefreshRate != 60u && m.RefreshRate > g_dedupModes[j].RefreshRate))
                    g_dedupModes[j].RefreshRate = m.RefreshRate;
                exists = TRUE;
                break;
            }
        }
        if (!exists)
            g_dedupModes[g_dedupModeCount++] = m;
    }
}

static UINT WINAPI hook_D3D8GetAdapterModeCount(void *self, UINT adapter)
{
    rebuild_dedup_modes(self, adapter);
    return g_dedupModeCount;
}

static HRESULT WINAPI hook_D3D8EnumAdapterModes(void *self, UINT adapter, UINT modeIndex, D3D8DisplayMode *outMode)
{
    if (!outMode)
        return E_INVALIDARG;
    if (adapter != g_dedupAdapter || g_dedupModeCount == 0)
        rebuild_dedup_modes(self, adapter);
    if (modeIndex >= g_dedupModeCount)
        return (HRESULT)0x8876086CL; /* D3DERR_INVALIDCALL */
    *outMode = g_dedupModes[modeIndex];
    return S_OK;
}

static HRESULT WINAPI hook_D3D8CreateDevice(void *self, UINT adapter, UINT devType, HWND hwnd,
                                            DWORD behavior, void *presentParams, void **outDevice)
{
    BYTE *pp = (BYTE *)presentParams;
    void **vtbl = g_origD3d8Vtable;
    HRESULT hr;

    if (pp)
    {
        UINT bbW = *(UINT *)(pp + 0x00);
        UINT bbH = *(UINT *)(pp + 0x04);
        if (bbW >= 320 && bbH >= 240)
        {
            InterlockedExchange(&g_backBufWidth, (LONG)bbW);
            InterlockedExchange(&g_backBufHeight, (LONG)bbH);
        }

        if (g_windowed)
        {
            D3D8DisplayMode mode;
            *(DWORD *)(pp + 0x10) = 0;    /* MultiSampleType = D3DMULTISAMPLE_NONE */
            if (*(DWORD *)(pp + 0x14) < 1 || *(DWORD *)(pp + 0x14) > 3)
                *(DWORD *)(pp + 0x14) = 1; /* SwapEffect = D3DSWAPEFFECT_DISCARD */
            *(DWORD *)(pp + 0x1C) = TRUE; /* Windowed = TRUE */
            *(DWORD *)(pp + 0x2C) = 0;    /* FullScreen_RefreshRateInHz = 0 */
            *(DWORD *)(pp + 0x30) = 0;    /* FullScreen_PresentationInterval = 0 */
            if (((HRESULT (WINAPI *)(void *, UINT, D3D8DisplayMode *))vtbl[8])(self, adapter, &mode) == S_OK)
                *(DWORD *)(pp + 0x08) = mode.Format;
        }
    }

    if (hwnd)
        g_mainGameHwnd = hwnd;

    hr = ((CreateDevice8Fn)vtbl[15])(self, adapter, devType, hwnd, behavior, presentParams, outDevice);
    if (FAILED(hr) && pp && *(DWORD *)(pp + 0x20) != 0)
    {
        static const DWORD depthFallbacks[2] = { 75u, 80u };
        int k;
        for (k = 0; k < 2 && FAILED(hr); ++k)
        {
            *(DWORD *)(pp + 0x24) = depthFallbacks[k];
            hr = ((CreateDevice8Fn)vtbl[15])(self, adapter, devType, hwnd, behavior, presentParams, outDevice);
        }
    }
    write_log("D3D8 CreateDevice devType=%u beh=0x%lX fmt=%lu swap=%lu windowed=%d backbuf=%ldx%ld window=%dx%d hr=0x%08lX",
              devType, behavior, pp ? *(DWORD *)(pp + 0x08) : 0u, pp ? *(DWORD *)(pp + 0x14) : 0u,
              g_windowed, g_backBufWidth, g_backBufHeight, g_screenWidth, g_screenHeight, hr);
    return hr;
}

static void *WINAPI iat_Direct3DCreate8(UINT sdkVersion)
{
    void *obj = g_realDirect3DCreate8(sdkVersion);
    if (obj)
    {
        g_origD3d8Vtable = *(void ***)obj;
        memcpy(g_windowedD3d8Vtable, g_origD3d8Vtable, sizeof(g_windowedD3d8Vtable));
        g_windowedD3d8Vtable[6]  = (void *)hook_D3D8GetAdapterModeCount;
        g_windowedD3d8Vtable[7]  = (void *)hook_D3D8EnumAdapterModes;
        g_windowedD3d8Vtable[15] = (void *)hook_D3D8CreateDevice;
        *(void ***)obj = g_windowedD3d8Vtable;
    }
    return obj;
}

/* ============================================================================
 * Winsock 本地/局域网连接重定向与已停服外网 HTTP/遥测零延迟旁路（IAT 钩子）
 * ============================================================================ */

static struct hostent *(WSAAPI *g_realHostByName)(const char *) = NULL;
static int (WSAAPI *g_realConnect)(SOCKET, const struct sockaddr *, int) = NULL;
static void *(WINAPI *g_realInternetOpenUrlW)(void *, LPCWSTR, LPCWSTR, DWORD, DWORD, DWORD_PTR) = NULL;
static void *(WINAPI *g_realInternetConnectW)(void *, LPCWSTR, WORD, LPCWSTR, LPCWSTR, DWORD, DWORD, DWORD_PTR) = NULL;
static DWORD (WINAPI *g_realInternetAttemptConnect)(DWORD) = NULL;
static BOOL  (WINAPI *g_realHttpSendRequestW)(void *, LPCWSTR, DWORD, LPVOID, DWORD) = NULL;
static BOOL  (WINAPI *g_realHttpSendRequestA)(void *, LPCSTR, DWORD, LPVOID, DWORD) = NULL;
static HRESULT (WINAPI *g_realUrlDownloadToCacheFileW)(void *, LPCWSTR, LPWSTR, DWORD, DWORD, void *) = NULL;

static BOOL is_local_or_configured_host_w(const wchar_t *host)
{
    wchar_t cfgHostW[64] = {0};
    if (!host || !host[0])
        return FALSE;
    if (_wcsicmp(host, L"127.0.0.1") == 0 || _wcsicmp(host, L"localhost") == 0)
        return TRUE;
    if (MultiByteToWideChar(CP_ACP, 0, g_gameHost, -1, cfgHostW, _countof(cfgHostW)) > 0 && cfgHostW[0])
    {
        if (_wcsicmp(host, cfgHostW) == 0)
            return TRUE;
    }
    return FALSE;
}

static BOOL is_local_or_configured_url_w(const wchar_t *url)
{
    const wchar_t *p = url;
    wchar_t host[128] = {0};
    size_t i = 0;

    if (!p || !p[0])
        return FALSE;
    if (_wcsnicmp(p, L"http://", 7) == 0)
        p += 7;
    else if (_wcsnicmp(p, L"https://", 8) == 0)
        p += 8;

    while (p[i] && p[i] != L'/' && p[i] != L':' && p[i] != L'?' && i + 1 < _countof(host))
    {
        host[i] = p[i];
        ++i;
    }
    host[i] = L'\0';
    return is_local_or_configured_host_w(host);
}

static void *WINAPI iat_InternetOpenUrlW(void *hInternet, LPCWSTR lpszUrl, LPCWSTR lpszHeaders,
                                         DWORD dwHeadersLength, DWORD dwFlags, DWORD_PTR dwContext)
{
    if (!is_local_or_configured_url_w(lpszUrl))
    {
        write_log("Blocked legacy HTTP URL: %ls", lpszUrl ? lpszUrl : L"(null)");
        SetLastError(12029u); /* ERROR_INTERNET_CANNOT_CONNECT */
        return NULL;
    }
    return g_realInternetOpenUrlW(hInternet, lpszUrl, lpszHeaders, dwHeadersLength, dwFlags, dwContext);
}

static void *WINAPI iat_InternetConnectW(void *hInternet, LPCWSTR lpszServerName, WORD nServerPort,
                                         LPCWSTR lpszUserName, LPCWSTR lpszPassword,
                                         DWORD dwService, DWORD dwFlags, DWORD_PTR dwContext)
{
    if (!is_local_or_configured_host_w(lpszServerName))
    {
        write_log("Blocked legacy HTTP host: %ls:%u", lpszServerName ? lpszServerName : L"(null)", (unsigned)nServerPort);
        SetLastError(12029u); /* ERROR_INTERNET_CANNOT_CONNECT */
        return NULL;
    }
    return g_realInternetConnectW(hInternet, lpszServerName, nServerPort, lpszUserName, lpszPassword,
                                  dwService, dwFlags, dwContext);
}

static DWORD WINAPI iat_InternetAttemptConnect(DWORD dwReserved)
{
    (void)dwReserved;
    return ERROR_SUCCESS;
}

static BOOL WINAPI iat_HttpSendRequestW(void *hRequest, LPCWSTR lpszHeaders, DWORD dwHeadersLength,
                                        LPVOID lpOptional, DWORD dwOptionalLength)
{
    if (!hRequest)
    {
        SetLastError(12029u);
        return FALSE;
    }
    return g_realHttpSendRequestW(hRequest, lpszHeaders, dwHeadersLength, lpOptional, dwOptionalLength);
}

static BOOL WINAPI iat_HttpSendRequestA(void *hRequest, LPCSTR lpszHeaders, DWORD dwHeadersLength,
                                        LPVOID lpOptional, DWORD dwOptionalLength)
{
    if (!hRequest)
    {
        SetLastError(12029u);
        return FALSE;
    }
    return g_realHttpSendRequestA(hRequest, lpszHeaders, dwHeadersLength, lpOptional, dwOptionalLength);
}

static HRESULT WINAPI iat_UrlDownloadToCacheFileW(void *lpUnkcaller, LPCWSTR szURL, LPWSTR szFileName,
                                                  DWORD cchFileName, DWORD dwReserved, void *lpBSC)
{
    if (!is_local_or_configured_url_w(szURL))
    {
        write_log("Blocked legacy URLDownload: %ls", szURL ? szURL : L"(null)");
        return (HRESULT)0x800C0005L; /* INET_E_RESOURCE_NOT_FOUND */
    }
    return g_realUrlDownloadToCacheFileW(lpUnkcaller, szURL, szFileName, cchFileName, dwReserved, lpBSC);
}

static BOOL is_dead_legacy_ipv4(unsigned long ipNetOrder, unsigned long configuredIp)
{
    unsigned long hostOrder;
    if (ipNetOrder == configuredIp || ipNetOrder == inet_addr("127.0.0.1"))
        return FALSE;
    if (ipNetOrder == inet_addr("103.109.102.98") ||
        ipNetOrder == inet_addr("192.168.20.8") ||
        ipNetOrder == inet_addr("192.168.20.40") ||
        ipNetOrder == inet_addr("192.168.8.20") ||
        ipNetOrder == inet_addr("121.253.14.226") ||
        ipNetOrder == inet_addr("211.189.29.106") ||
        ipNetOrder == inet_addr("211.189.29.107") ||
        ipNetOrder == inet_addr("211.189.29.108") ||
        ipNetOrder == inet_addr("211.189.29.109"))
        return TRUE;

    /* 拦截代理 Fake-IP 网段 198.18.0.0/15（避免已停服域名被解析为 Fake-IP 后同步卡死 21 秒） */
    hostOrder = ntohl(ipNetOrder);
    if ((hostOrder & 0xFFFE0000u) == 0xC6120000u)
        return TRUE;

    return FALSE;
}

static unsigned long resolve_configured_ipv4(void)
{
    unsigned long direct = inet_addr(g_gameHost);
    if (direct != INADDR_NONE && direct != INADDR_ANY)
        return direct;

    if (g_realHostByName)
    {
        struct hostent *he = g_realHostByName(g_gameHost);
        if (he && he->h_addrtype == AF_INET && he->h_length == 4 && he->h_addr_list && he->h_addr_list[0])
            return *(const unsigned long *)he->h_addr_list[0];
    }
    return INADDR_NONE;
}

static BOOL ends_with_ci_a(const char *str, const char *suffix)
{
    size_t slen, flen;
    if (!str || !suffix)
        return FALSE;
    slen = strlen(str);
    flen = strlen(suffix);
    if (slen < flen)
        return FALSE;
    return _stricmp(str + slen - flen, suffix) == 0;
}

static BOOL is_dead_legacy_domain_a(const char *name)
{
    if (!name || !name[0])
        return FALSE;
    if (_stricmp(name, g_gameHost) == 0)
        return FALSE;
    return ends_with_ci_a(name, ".citris.net") ||
           _stricmp(name, "citris.net") == 0 ||
           ends_with_ci_a(name, ".candybar.co.kr") ||
           ends_with_ci_a(name, ".nefficient.co.kr") ||
           ends_with_ci_a(name, ".neople.co.kr") ||
           ends_with_ci_a(name, ".nexon.com");
}

static struct hostent *WSAAPI iat_gethostbyname(const char *name)
{
    if (name && _stricmp(name, "love_live.citris.net") == 0)
        name = g_gameHost;
    else if (is_dead_legacy_domain_a(name))
    {
        write_log("Blocked legacy DNS lookup: %s", name);
        WSASetLastError(WSAHOST_NOT_FOUND);
        return NULL;
    }
    return g_realHostByName(name);
}

static int WSAAPI iat_connect(SOCKET sock, const struct sockaddr *addr, int namelen)
{
    if (addr && addr->sa_family == AF_INET && namelen >= (int)sizeof(struct sockaddr_in))
    {
        struct sockaddr_in target = *(const struct sockaddr_in *)addr;
        unsigned port = ntohs(target.sin_port);
        unsigned long ip = target.sin_addr.s_addr;
        unsigned long configuredIp = resolve_configured_ipv4();
        BOOL legacyRemote = (ip == inet_addr("192.168.20.8") || ip == inet_addr("103.109.102.98")) && port == 7001;
        BOOL localDefault = (ip == inet_addr("127.0.0.1") || (configuredIp != INADDR_NONE && ip == configuredIp)) &&
                            (port == 0 || port == 7001 || port == 17001 || port == 17002);
        if (legacyRemote || localDefault)
        {
            if (configuredIp == INADDR_NONE)
            {
                WSASetLastError(WSAHOST_NOT_FOUND);
                return SOCKET_ERROR;
            }
            write_log("Redirect connect %s:%u -> %s:%u",
                      inet_ntoa(target.sin_addr), port, g_gameHost, (unsigned)g_gamePort);
            target.sin_addr.s_addr = configuredIp;
            target.sin_port = htons(g_gamePort);
            return g_realConnect(sock, (const struct sockaddr *)&target, sizeof(target));
        }
        if (is_dead_legacy_ipv4(ip, configuredIp))
        {
            write_log("Blocked dead legacy connect %s:%u", inet_ntoa(target.sin_addr), port);
            WSASetLastError(WSAECONNREFUSED);
            return SOCKET_ERROR;
        }
    }
    return g_realConnect(sock, addr, namelen);
}

/* ============================================================================
 * 选图界面难度上限与切角残留状态修复（修复 2009 DNF.exe 原版三处选图缺陷）
 *
 * 缺陷说明：
 *   1. 0x00B24250（BuildWorldMapDungeons）：艾尔文防线 Lv<=5 接取 Q1004~Q1009 时强行将
 *      selectedIndex ([ebp-0x10]) 切为 1（洛兰深处），但未同步重算/钳制 selectedDifficulty
 *      ([ebp-0x1C])，导致把洛兰已解锁的高难度（如冒险级 1）错套到未解锁的洛兰深处（max=0）。
 *   2. 0x00B22C92 / 0x00B2316A：右箭头启用判定误用 current != max（setne / je）而非
 *      current < max（setl / jge），一旦 current > max，右箭头永久亮起，可一路点到王者级。
 *   3. 0x00445AE0（返回选角重置会话）：清空了权限表 0x0108E4C0，但遗漏重置 GameStateDungeonSelect
 *      的 lastDungeonId (+0x1B0) 与 lastDifficulty (+0x1B4)，导致切角后串用前角色难度。
 * ============================================================================ */

typedef void (__fastcall *DungeonSelectSetFn)(void *self, void *edxUnused, int index, int difficulty);
typedef void (__fastcall *ResetCharSessionFn)(void *self, void *edxUnused);
typedef int  (__fastcall *PartyGetHostSlotFn)(void *partyMgr, void *edxUnused);
typedef int  (__fastcall *ReadEncryptedIntFn)(void *encInt, void *edxUnused);
typedef void *(__fastcall *FindLocalCharFn)(void *charMgr, void *edxUnused, int actorId);
typedef void (__fastcall *VirtualDeletingDtorFn)(void *self, void *edxUnused, int flags);
typedef void (__fastcall *StopTowerLoadTimerFn)(void *self, void *edxUnused);
typedef void (__fastcall *SelectDungeonCardDtorFn)(void *card, void *edxUnused);
typedef void (__cdecl *DnfDeleteFn)(void *ptr);
typedef DWORD (__fastcall *CDungeonLoadMapFn)(void *self, void *edxUnused, int mapX, int mapY);

static DungeonSelectSetFn g_origSetSelectedDungeonAndDifficulty = NULL;
static DungeonSelectSetFn g_origSelectDungeonAndDifficulty = NULL;
static ResetCharSessionFn g_origResetCharacterSession = NULL;
static CDungeonLoadMapFn  g_origCDungeonLoadMap = NULL;

static BOOL is_local_party_host(void)
{
    void *partyMgr = *(void **)0x0108C6CCu;
    void *charMgr = *(void **)0x0108C6BCu;
    void *hostMember = NULL;
    void *localPlayer = NULL;
    int hostSlot;

    if (!partyMgr || !charMgr)
        return FALSE;

    hostSlot = ((PartyGetHostSlotFn)0x00570FE0u)(partyMgr, NULL);
    if (hostSlot >= 0 && hostSlot < 4)
        hostMember = *(void **)((BYTE *)partyMgr + 0x10 + (size_t)hostSlot * 4u);

    localPlayer = *(void **)((BYTE *)charMgr + 0x2C);
    if (!localPlayer)
    {
        int localId = ((ReadEncryptedIntFn)0x00402180u)((void *)0x010DC180u, NULL);
        localPlayer = ((FindLocalCharFn)0x0056E250u)(charMgr, NULL, localId);
        *(void **)((BYTE *)charMgr + 0x2C) = localPlayer;
    }

    return hostMember != NULL && hostMember == localPlayer;
}

static int clamp_host_dungeon_difficulty(void *self, int index, int difficulty)
{
    BYTE *cardsBegin;
    BYTE *cardsEnd;
    int count;
    int maxDiff;

    if (!self || index < 0 || difficulty == 4)
        return difficulty;

    cardsBegin = *(BYTE **)((BYTE *)self + 0x198);
    cardsEnd = *(BYTE **)((BYTE *)self + 0x19C);
    if (!cardsBegin || cardsEnd <= cardsBegin)
        return difficulty;

    count = (int)((cardsEnd - cardsBegin) / 0x38);
    if (index >= count)
        return difficulty;

    maxDiff = *(int *)(cardsBegin + (size_t)index * 0x38u + 0x08u);
    if (maxDiff < 0)
        maxDiff = 0;
    else if (maxDiff > 3)
        maxDiff = 3;

    if (difficulty < 0)
        return 0;
    if (difficulty > maxDiff)
        return maxDiff;
    return difficulty;
}

static void __fastcall hook_SetSelectedDungeonAndDifficulty(void *self, void *edxUnused, int index, int difficulty)
{
    (void)edxUnused;
    if (is_local_party_host())
        difficulty = clamp_host_dungeon_difficulty(self, index, difficulty);
    g_origSetSelectedDungeonAndDifficulty(self, NULL, index, difficulty);
}

static void __fastcall hook_SelectDungeonAndDifficulty(void *self, void *edxUnused, int index, int difficulty)
{
    (void)edxUnused;
    if (is_local_party_host())
        difficulty = clamp_host_dungeon_difficulty(self, index, difficulty);
    g_origSelectDungeonAndDifficulty(self, NULL, index, difficulty);
}

/* 清理残留的塔层专属加载图全局变量 [0x010873A8]（先置空防重入，再调用虚析构） */
static void clear_stale_map_loading_image(void)
{
    void **slot = (void **)(DWORD_PTR)0x010873A8u;
    void *img = *slot;
    void **vtable;

    if (!img)
        return;

    *slot = NULL;
    vtable = *(void ***)img;
    if (vtable && vtable[0])
        ((VirtualDeletingDtorFn)vtable[0])(img, NULL, 1);
}

/* 停止残留的亡者峡谷/迷妄之塔 3000ms 加载提示计时器 [0x010873AC]（不释放对象本身） */
static void stop_stale_tower_load_timer(void)
{
    void *timer = *(void **)(DWORD_PTR)0x010873ACu;
    if (timer)
        ((StopTowerLoadTimerFn)0x00A748A0u)(timer, NULL);
}

/* 切回选角时重置选图模块残留的旧区域背景、卡片列表与区域状态，防止新角色串用上个角色的区域贴图 */
static void reset_select_dungeon_region_state(BYTE *dungeonSelect)
{
    BYTE *cardsBegin;
    BYTE *cardsEnd;
    BYTE *it;

    if (!dungeonSelect)
        return;

    /* [dungeonSelect + 0x190] 是图像管理器借用指针，不能 delete */
    *(void **)(dungeonSelect + 0x190u) = NULL;

    cardsBegin = *(BYTE **)(dungeonSelect + 0x198u);
    cardsEnd = *(BYTE **)(dungeonSelect + 0x19Cu);
    if (cardsBegin)
    {
        for (it = cardsBegin; it < cardsEnd; it += 0x38u)
            ((SelectDungeonCardDtorFn)0x00448030u)(it, NULL);
        ((DnfDeleteFn)0x00C5ABE3u)(cardsBegin);
    }

    *(BYTE **)(dungeonSelect + 0x198u) = NULL;
    *(BYTE **)(dungeonSelect + 0x19Cu) = NULL;
    *(BYTE **)(dungeonSelect + 0x1A0u) = NULL;
    *(int *)(dungeonSelect + 0x1A4u) = -1;
    *(int *)(dungeonSelect + 0x1A8u) = -1;
    *(int *)(dungeonSelect + 0x1ACu) = 0;
    *(int *)(dungeonSelect + 0x1B0u) = -1;
    *(int *)(dungeonSelect + 0x1B4u) = 0;
    *(int *)(dungeonSelect + 0x1BCu) = 0;
    *(int *)(dungeonSelect + 0x1D8u) = -1;
    *(int *)(dungeonSelect + 0x1DCu) = 3;
}

static void __fastcall hook_ResetCharacterSession(void *self, void *edxUnused)
{
    BYTE *dungeonSelect = NULL;
    (void)edxUnused;
    g_origResetCharacterSession(self, NULL);
    clear_stale_map_loading_image();
    stop_stale_tower_load_timer();
    if (self)
        dungeonSelect = *(BYTE **)((BYTE *)self + 0x28u);
    reset_select_dungeon_region_state(dungeonSelect);
}

static DWORD __fastcall hook_CDungeonLoadMap(void *self, void *edxUnused, int mapX, int mapY)
{
    (void)edxUnused;
    /* 进图前先释放上一张塔层地图遗留的加载图指针；若当前地图自身配置了塔层加载图，原函数会重新赋值 */
    clear_stale_map_loading_image();
    return g_origCDungeonLoadMap(self, NULL, mapX, mapY);
}

static void __cdecl on_clear_loading_callbacks(void)
{
    *(DWORD *)(DWORD_PTR)0x010DE3FCu = 0u;
    *(DWORD *)(DWORD_PTR)0x0116B2A8u = 0u;
    clear_stale_map_loading_image();
}

static __declspec(naked) void hook_ClearLoadCallbacksAndMapImage(void)
{
    __asm {
        pushfd
        push eax
        push ecx
        push edx
        call on_clear_loading_callbacks
        pop edx
        pop ecx
        pop eax
        popfd
        ret
    }
}

static void install_loading_image_reset_patches(void)
{
    static const BYTE expectedLoadMapPrologue[10] = {
        0x55, 0x8B, 0xEC, 0x6A, 0xFF, 0x68, 0x0F, 0x9C, 0xCA, 0x00
    };
    static const BYTE expectedClearLoadCbBlock[20] = {
        0x39, 0x3D, 0xFC, 0xE3, 0x0D, 0x01,
        0x74, 0x0C,
        0x89, 0x3D, 0xFC, 0xE3, 0x0D, 0x01,
        0x89, 0x3D, 0xA8, 0xB2, 0x16, 0x01
    };
    int applied = 0;

    if (memcmp((const void *)0x00494520u, expectedLoadMapPrologue, sizeof(expectedLoadMapPrologue)) == 0 &&
        install_inline_detour(0x00494520u, 5, (void *)hook_CDungeonLoadMap, (void **)&g_origCDungeonLoadMap))
    {
        ++applied;
    }

    if (memcmp((const void *)0x0044477Fu, expectedClearLoadCbBlock, sizeof(expectedClearLoadCbBlock)) == 0)
    {
        BYTE patch[12];
        patch[0] = 0xE8; /* call hook_ClearLoadCallbacksAndMapImage */
        *(LONG *)(patch + 1) = (LONG)((BYTE *)(DWORD_PTR)hook_ClearLoadCallbacksAndMapImage - ((BYTE *)(DWORD_PTR)0x00444787u + 5));
        memset(patch + 5, 0x90, sizeof(patch) - 5);
        if (patch_bytes(0x00444787u, patch, sizeof(patch)))
            ++applied;
    }

    write_log("Loading image & region reset patches installed (%d/2)", applied);
}

static void install_dungeon_select_difficulty_patches(void)
{
    static const BYTE expectedRightBtnA[17] = {
        0x8B, 0x50, 0x08, 0x8B, 0x48, 0x04, 0x8B, 0x43, 0x28,
        0x3B, 0xCA, 0x0F, 0x95, 0xC2, 0x88, 0x50, 0x11
    };
    static const BYTE patchSetlDl[3] = { 0x0F, 0x9C, 0xC2 }; /* setl dl (current < max) */

    static const BYTE expectedRightBtnB[11] = {
        0x8B, 0x54, 0x08, 0x04, 0x03, 0xC1, 0x3B, 0x50, 0x08, 0x74, 0x0F
    };
    static const BYTE patchJge[1] = { 0x7D }; /* jge (current >= max 时禁用右箭头) */

    static const BYTE expectedLorienQuestFocus[7] = {
        0xC7, 0x45, 0xF0, 0x01, 0x00, 0x00, 0x00 /* mov dword ptr [ebp-0x10], 1 */
    };
    static const BYTE expectedSetSelectedPrologue[6] = {
        0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x08
    };
    static const BYTE expectedSelectAndBroadcastPrologue[7] = {
        0x55, 0x8B, 0xEC, 0x56, 0x8B, 0x75, 0x08
    };
    static const BYTE expectedResetSessionPrologue[6] = {
        0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x08
    };

    int applied = 0;

    if (memcmp((const void *)0x00B22C87u, expectedRightBtnA, sizeof(expectedRightBtnA)) == 0 &&
        patch_bytes(0x00B22C92u, patchSetlDl, sizeof(patchSetlDl)))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00B23161u, expectedRightBtnB, sizeof(expectedRightBtnB)) == 0 &&
        patch_bytes(0x00B2316Au, patchJge, sizeof(patchJge)))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00B24250u, expectedLorienQuestFocus, sizeof(expectedLorienQuestFocus)) == 0)
    {
        /* 在强切索引至洛兰深处 ([ebp-0x10]=1) 时，查询 dungeons[1] 的已解锁最高难度并钳制 [ebp-0x1C] */
        static const BYTE stubTemplate[50] = {
            0xC7, 0x45, 0xF0, 0x01, 0x00, 0x00, 0x00, /* mov dword ptr [ebp-0x10], 1 */
            0x8B, 0x43, 0x04,                         /* mov eax, dword ptr [ebx+4] (dungeons[1]) */
            0x50,                                     /* push eax */
            0xB8, 0x20, 0x3B, 0x49, 0x00,             /* mov eax, 0x00493B20 (GetDungeonPermission) */
            0xFF, 0xD0,                               /* call eax */
            0x83, 0xC4, 0x04,                         /* add esp, 4 */
            0x85, 0xC0,                               /* test eax, eax */
            0x79, 0x02,                               /* jns +2 */
            0x31, 0xC0,                               /* xor eax, eax */
            0x83, 0xF8, 0x03,                         /* cmp eax, 3 */
            0x7E, 0x05,                               /* jle +5 */
            0xB8, 0x03, 0x00, 0x00, 0x00,             /* mov eax, 3 */
            0x39, 0x45, 0xE4,                         /* cmp dword ptr [ebp-0x1C], eax */
            0x7E, 0x03,                               /* jle +3 */
            0x89, 0x45, 0xE4,                         /* mov dword ptr [ebp-0x1C], eax */
            0xE9, 0x00, 0x00, 0x00, 0x00              /* jmp 0x00B24257 */
        };
        BYTE *stub = (BYTE *)VirtualAlloc(NULL, sizeof(stubTemplate), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        if (stub)
        {
            BYTE jumpPatch[7] = { 0xE9, 0x00, 0x00, 0x00, 0x00, 0x90, 0x90 };
            memcpy(stub, stubTemplate, sizeof(stubTemplate));
            *(LONG *)(stub + 46) = (LONG)((BYTE *)(DWORD_PTR)0x00B24257u - (stub + sizeof(stubTemplate)));
            FlushInstructionCache(GetCurrentProcess(), stub, sizeof(stubTemplate));
            *(LONG *)(jumpPatch + 1) = (LONG)(stub - ((BYTE *)(DWORD_PTR)0x00B24250u + 5));
            if (patch_bytes(0x00B24250u, jumpPatch, sizeof(jumpPatch)))
                ++applied;
            else
                VirtualFree(stub, 0, MEM_RELEASE);
        }
    }

    if (memcmp((const void *)0x00B22A70u, expectedSetSelectedPrologue, sizeof(expectedSetSelectedPrologue)) == 0 &&
        install_inline_detour(0x00B22A70u, 6, (void *)hook_SetSelectedDungeonAndDifficulty, (void **)&g_origSetSelectedDungeonAndDifficulty))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00B23520u, expectedSelectAndBroadcastPrologue, sizeof(expectedSelectAndBroadcastPrologue)) == 0 &&
        install_inline_detour(0x00B23520u, 7, (void *)hook_SelectDungeonAndDifficulty, (void **)&g_origSelectDungeonAndDifficulty))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00445AE0u, expectedResetSessionPrologue, sizeof(expectedResetSessionPrologue)) == 0 &&
        install_inline_detour(0x00445AE0u, 6, (void *)hook_ResetCharacterSession, (void **)&g_origResetCharacterSession))
    {
        ++applied;
    }

    write_log("Dungeon select difficulty guard installed (%d/6)", applied);
}

/* ============================================================================
 * 55KR 玩家快捷指令双端联动补丁：
 *   1. 聊天栏 Enter 提交入口（0x00A63B6C）拦截 6 个普通玩家快捷指令（//hirokun、//pl、
 *      //mscp、//style、//tech、//technic），绕过原版 0x00A5D170 的 0xBA GM 封包与
 *      0x00A5AC80 本地 /help 拦截，直接经 0x00A62E80（CMD 17 CHAT）发往服务端；
 *   2. //hirokun 称号（26058）普通/深渊/死亡之塔地下城与战场中，每秒对当前房间全部存活敌怪及敌方 APC 降下 100,000 固伤落雷（46010）；
 *   3. //style / //tech / //technic 实时锁定本局评分并立即刷新客户端右侧评分 HUD。
 * ============================================================================ */

typedef void *(__cdecl    *CreatePassiveObjectFn)(int id, int param);
typedef void *(__fastcall *ThunderBoltCtorFn)(void *self, void *edxUnused, int id, int param, int variant);
typedef void  (__fastcall *ApplyHitModifiersFn)(void *modifiers, void *edxUnused, int *damage, void *source);
typedef void  (__fastcall *MonsterProcFn)(void *monster, void *edxUnused);
typedef void  (__fastcall *AiCharacterProcFn)(void *aiChar, void *edxUnused);
typedef int   (__cdecl    *WarRoomGetLocalSeatFn)(void);
typedef int   (__cdecl    *SpawnPassiveCoordsFn)(void *owner, int id, int level, int x, int y, int z,
                                                 int dir, void *target, int p8, int p9, int p10, const void *p11);
typedef int   (__cdecl    *ReadChatStrWFn)(wchar_t *dst, int cap, const wchar_t *fallback);
typedef void  (__fastcall *ScoreEvalFn)(void *scoreMgr, void *edxUnused, DWORD uid, int kind, int value);
typedef void *(__fastcall *EquipGetMetaFn)(void *equip, void *edxUnused);
typedef int   (__fastcall *ActorCoordFn)(void *actor, void *edxUnused);
typedef BYTE  (__fastcall *ActorBoolFn)(void *actor, void *edxUnused);
typedef DWORD (__fastcall *ActorGetUidFn)(void *actor, void *edxUnused);
typedef BYTE  (__fastcall *ProcessGmSlashFn)(void *chatUi, void *edxUnused, const wchar_t *body);
typedef void  (__fastcall *SendChatFn)(void *chatUi, void *edxUnused, const wchar_t *text,
                                       int chatType, int peerId, const wchar_t *targetName);

static CreatePassiveObjectFn g_origCreatePassiveObject = NULL;
static ApplyHitModifiersFn   g_origApplyHitModifiers = NULL;
static MonsterProcFn         g_origMonsterProc = NULL;
static AiCharacterProcFn     g_origAiCharacterProc = NULL;
static BOOL                  g_loggedAdminBoltSpawn = FALSE;
static BOOL                  g_loggedAdminBoltCreate = FALSE;
static BOOL                  g_loggedAdminBoltHit = FALSE;

static void *g_pendingScoreRun = NULL;
static int   g_pendingScores[2] = { -1, -1 };

typedef struct AdminLightningWave
{
    void *run;
    void *room;
    DWORD started;
    BOOL  ready;
    DWORD count;
    void *targets[128];
} AdminLightningWave;

static AdminLightningWave g_adminLightningWave = { NULL, NULL, 0, FALSE, 0, { NULL } };

static int get_current_game_state(void)
{
    BYTE *app = *(BYTE **)0x0108BDD8u;
    if (!app)
        return -1;
    return ((ReadEncryptedIntFn)0x00402180u)(app + 0x18u, NULL);
}

static BOOL is_normal_dungeon_state(void)
{
    return get_current_game_state() == 3;
}

static void *get_admin_lightning_run(void)
{
    int state = get_current_game_state();
    if (state == 3 || state == 10)
        return *(void **)0x01087390u;

    if (state == 6)
    {
        BYTE *warRoom = *(BYTE **)0x010DC638u;
        int seat;
        if (!warRoom)
            return NULL;
        seat = ((WarRoomGetLocalSeatFn)0x0057ADF0u)();
        if (seat < 0 || seat >= 8)
            return NULL;
        /* CNWarRoom + 0x58 == 3 表示 BattleSpawn 实战中 */
        if (*(int *)(warRoom + 0x58u) != 3)
            return NULL;
        return warRoom;
    }

    return NULL;
}

static BOOL is_wearing_admin_title(void *actor)
{
    void *title;
    void **vt;
    void *meta;

    if (!actor)
        return FALSE;

    /* 装备栏槽位 10 为称号槽：[actor + 0x1DB0 + 10*4] = [actor + 0x1DD8] */
    title = *(void **)((BYTE *)actor + 0x1DD8u);
    if (!title)
        return FALSE;

    vt = *(void ***)title;
    if (!vt)
        return FALSE;

    meta = ((EquipGetMetaFn)vt[0x18u / 4u])(title, NULL);
    if (!meta)
        return FALSE;

    return *(DWORD *)((BYTE *)meta + 8u) == ADMIN_TITLE_ITEM_ID;
}

static BOOL admin_lightning_wave_due(void *run, void *room, void *monster, DWORD now)
{
    DWORD i;
    if (g_adminLightningWave.run != run || g_adminLightningWave.room != room)
    {
        g_adminLightningWave.run = run;
        g_adminLightningWave.room = room;
        g_adminLightningWave.started = now;
        g_adminLightningWave.ready = FALSE;
        g_adminLightningWave.count = 0;
    }

    if ((DWORD)(now - g_adminLightningWave.started) >= 1000u)
    {
        g_adminLightningWave.started = now;
        g_adminLightningWave.ready = TRUE;
        g_adminLightningWave.count = 0;
    }

    if (!g_adminLightningWave.ready)
        return FALSE;

    for (i = 0; i < g_adminLightningWave.count; ++i)
    {
        if (g_adminLightningWave.targets[i] == monster)
            return FALSE;
    }

    if (g_adminLightningWave.count < _countof(g_adminLightningWave.targets))
        g_adminLightningWave.targets[g_adminLightningWave.count++] = monster;
    return TRUE;
}

static void *__cdecl hook_CreatePassiveObject(int id, int param)
{
    if (id == ADMIN_LIGHTNING_OBJ_ID)
    {
        void *mem = ((DnfOperatorNewFn)0x00401E80u)(0x884u);
        void *obj;
        if (!mem)
            return NULL;
        /* variant=1：将可选魔攻清零，伤害完全由 dnf_admin.atk 与 ApplyHitModifiers 固伤控制，播完动画自动销毁 */
        obj = ((ThunderBoltCtorFn)0x005EF040u)(mem, NULL, ADMIN_LIGHTNING_OBJ_ID, 0, 1);
        if (!g_loggedAdminBoltCreate)
        {
            g_loggedAdminBoltCreate = TRUE;
            write_log("Admin title lightning object created: id=%d ptr=%p", ADMIN_LIGHTNING_OBJ_ID, obj);
        }
        return obj;
    }
    return g_origCreatePassiveObject(id, param);
}

static void __fastcall hook_ApplyHitModifiers(void *modifiers, void *edxUnused, int *damage, void *source)
{
    (void)edxUnused;
    /* CNThunderBolt 虚表为 0x00D50E0C，CPassiveObject 对象 ID 位于 +0x874 */
    if (source != NULL &&
        *(DWORD *)source == 0x00D50E0Cu &&
        *(int *)((BYTE *)source + 0x874u) == ADMIN_LIGHTNING_OBJ_ID &&
        damage != NULL &&
        *damage > 0)
    {
        if (!g_loggedAdminBoltHit)
        {
            g_loggedAdminBoltHit = TRUE;
            write_log("Admin title lightning hit normalized: raw=%d -> %d", *damage, ADMIN_LIGHTNING_DAMAGE);
        }
        *damage = ADMIN_LIGHTNING_DAMAGE;
    }
    g_origApplyHitModifiers(modifiers, NULL, damage, source);
}

static void try_trigger_admin_lightning(void *target, BOOL isApc)
{
    void *actor;
    void *run;
    void *room;
    void **tvt;
    void **avt;
    int x, y;
    int spawnRc;

    actor = *(void **)0x010DC134u;
    if (!target || !actor || target == actor || !is_wearing_admin_title(actor))
        return;

    run = get_admin_lightning_run();
    if (!run)
        return;

    room = *(void **)((BYTE *)actor + 0xD4u);
    if (!room || room != *(void **)((BYTE *)target + 0xD4u))
        return;

    tvt = *(void ***)target;
    avt = *(void ***)actor;
    if (!tvt || !avt)
        return;

    /* IRDAICharacter 与五职业共有同一虚表分支：通过 vt+0x34 ([this+0x3118]!=0) 区分 APC 与真人玩家 */
    if (isApc && ((ActorBoolFn)tvt[0x34u / 4u])(target, NULL) == 0)
        return;

    /* 校验双方未退场（+0x1BC）、未死亡（vt+0x400 / vt+0x240 HP>0）、目标已激活（+0x158）且敌对阵营（+0x47C） */
    if (*(BYTE *)((BYTE *)target + 0x1BCu) != 0 ||
        *(BYTE *)((BYTE *)actor + 0x1BCu) != 0 ||
        *(BYTE *)((BYTE *)target + 0x158u) == 0 ||
        *(int *)((BYTE *)target + 0x47Cu) == *(int *)((BYTE *)actor + 0x47Cu) ||
        ((ActorBoolFn)tvt[0x400u / 4u])(target, NULL) != 0 ||
        ((ActorBoolFn)avt[0x400u / 4u])(actor, NULL) != 0 ||
        ((ActorCoordFn)tvt[0x240u / 4u])(target, NULL) <= 0 ||
        ((ActorCoordFn)avt[0x240u / 4u])(actor, NULL) <= 0)
    {
        return;
    }

    if (!admin_lightning_wave_due(run, room, target, GetTickCount()))
        return;

    x = ((ActorCoordFn)tvt[0x98u / 4u])(target, NULL);
    y = ((ActorCoordFn)tvt[0x9Cu / 4u])(target, NULL);
    spawnRc = ((SpawnPassiveCoordsFn)0x004FA3A0u)(actor, ADMIN_LIGHTNING_OBJ_ID, 1, x, y, 0, 0, NULL, 0, 0, 0, NULL);
    if (!g_loggedAdminBoltSpawn)
    {
        g_loggedAdminBoltSpawn = TRUE;
        write_log("Admin title lightning triggered: obj=%d pos=(%d,%d) rc=0x%X",
                  ADMIN_LIGHTNING_OBJ_ID, x, y, (unsigned)spawnRc);
    }
}

static void __fastcall hook_MonsterProc(void *monster, void *edxUnused)
{
    (void)edxUnused;
    g_origMonsterProc(monster, NULL);
    try_trigger_admin_lightning(monster, FALSE);
}

static void __fastcall hook_AICharacterProc(void *aiChar, void *edxUnused)
{
    (void)edxUnused;
    g_origAiCharacterProc(aiChar, NULL);
    try_trigger_admin_lightning(aiChar, TRUE);
}

static void remember_pending_score(const wchar_t *action, const wchar_t *args)
{
    BOOL isStyle = (_wcsicmp(action, L"//style") == 0);
    const wchar_t *p = args;
    int val = 0;
    int digits = 0;

    if (!isStyle && _wcsicmp(action, L"//tech") != 0 && _wcsicmp(action, L"//technic") != 0)
        return;

    while (*p == L' ' || *p == L'\t')
        ++p;
    while (*p >= L'0' && *p <= L'9')
    {
        val = val * 10 + (int)(*p - L'0');
        ++digits;
        ++p;
        if (val > 70)
            return;
    }
    while (*p == L' ' || *p == L'\t')
        ++p;
    if (*p != L'\0')
        return;
    if (digits == 0)
        val = 70;

    g_pendingScoreRun = is_normal_dungeon_state() ? *(void **)0x01087390u : NULL;
    g_pendingScores[isStyle ? 0 : 1] = val;
}

static BYTE __fastcall hook_PlayerChatCommand(void *ui, void *edxUnused, const wchar_t *body)
{
    static const wchar_t *kShortcuts[] = {
        L"//hirokun", L"//style", L"//tech", L"//technic", L"//mscp", L"//pl"
    };
    BYTE *chat = (BYTE *)ui;
    BYTE *whisperTarget = *(BYTE **)0x0108C708u;
    (void)edxUnused;

    /* 对齐 0x00A63940..0x00A639CD：非私聊目标、无私聊接收者、非回复私聊，且处于普通（或地下城队伍）频道 */
    if (body != NULL && body[0] == L'/' && body[1] == L'/' && chat != NULL &&
        whisperTarget != NULL && *(USHORT *)(whisperTarget + 4u) == 0xFFFFu &&
        *(DWORD *)(chat + 0x1F0u) == 0u && *(BYTE *)(chat + 0x1F8u) == 0u)
    {
        int chatTab = *(int *)(chat + 0x1D8u);
        if (chatTab == 0 || (chatTab == 1 && is_normal_dungeon_state()))
        {
            const wchar_t *sep = body;
            size_t cmdLen;
            size_t i;

            while (*sep != L'\0' && *sep != L' ' && *sep != L'\t')
                ++sep;
            cmdLen = (size_t)(sep - body);

            for (i = 0; i < _countof(kShortcuts); ++i)
            {
                if (wcslen(kShortcuts[i]) == cmdLen && _wcsnicmp(body, kShortcuts[i], cmdLen) == 0)
                {
                    remember_pending_score(kShortcuts[i], sep);
                    ((SendChatFn)0x00A62E80u)(ui, NULL, body, 3, 0, NULL);
                    return 1;
                }
            }
        }
    }

    return ((ProcessGmSlashFn)0x00A5D170u)(ui, NULL, body);
}

static void try_apply_locked_score_from_chat(const wchar_t *text)
{
    BOOL isStyle = FALSE;
    const wchar_t *p;
    int val = 0;
    int digits = 0;
    BYTE *scoreMgr;
    void *actor;
    void **avt;
    DWORD uid;
    int slotIdx;

    if (!text)
        return;

    if (wcsncmp(text, L"style: ", 7) == 0)
    {
        isStyle = TRUE;
        p = text + 7;
    }
    else if (wcsncmp(text, L"tech: ", 6) == 0)
    {
        isStyle = FALSE;
        p = text + 6;
    }
    else
    {
        return;
    }

    while (*p >= L'0' && *p <= L'9')
    {
        val = val * 10 + (int)(*p - L'0');
        ++digits;
        ++p;
        if (val > 70)
            return;
    }

    if (digits == 0 || wcscmp(p, L" (this dungeon)") != 0)
        return;

    if (!is_normal_dungeon_state())
        return;

    scoreMgr = *(BYTE **)0x01087390u;
    actor = *(void **)0x010DC134u;
    if (!scoreMgr || !actor)
        return;

    /* 仅接受本人刚才在当前副本提交的 //style / //tech 服务端回执，防止他人伪造文本篡改本地 HUD */
    slotIdx = isStyle ? 0 : 1;
    if (g_pendingScoreRun != (void *)scoreMgr || g_pendingScores[slotIdx] != val)
        return;
    g_pendingScores[slotIdx] = -1;

    avt = *(void ***)actor;
    if (!avt)
        return;

    /* 写入客户端原生每局覆盖槽（+0x428 Style / +0x42C Technic，新副本由 0x0052D470 自动清零） */
    *(float *)(scoreMgr + (isStyle ? 0x428u : 0x42Cu)) = (float)val;
    uid = ((ActorGetUidFn)avt[0x44u / 4u])(actor, NULL);
    ((ScoreEvalFn)0x0052CDC0u)(scoreMgr, NULL, uid, isStyle ? 0 : 3, 0);
}

static int __cdecl hook_Noti12ReadChatW(wchar_t *dst, int cap, const wchar_t *fallback)
{
    int rc = ((ReadChatStrWFn)0x00B3E570u)(dst, cap, fallback);
    if (dst && cap > 0)
    {
        dst[cap - 1] = L'\0';
        try_apply_locked_score_from_chat(dst);
    }
    return rc;
}

static void install_player_shortcut_patches(void)
{
    static const BYTE expectedCreatePassive[9] = {
        0x55, 0x8B, 0xEC, 0x64, 0xA1, 0x00, 0x00, 0x00, 0x00
    };
    static const BYTE expectedApplyHit[6] = {
        0x55, 0x8B, 0xEC, 0x51, 0x53, 0x57
    };
    static const BYTE expectedMonsterProc[6] = {
        0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x2C /* CMonster::Proc (vt+0x194, 0x0050D200) 每帧更新入口 */
    };
    static const BYTE expectedAiCharProc[6] = {
        0xA1, 0x34, 0xC1, 0x0D, 0x01, 0x56 /* IRDAICharacter::Proc (vt+0x194, 0x004CF040) APC 每帧更新入口 */
    };
    static const BYTE expectedNoti12Call[5] = {
        0xE8, 0x1A, 0x74, 0x71, 0x00
    };
    static const BYTE expectedChatSlashCall[5] = {
        0xE8, 0xFF, 0x95, 0xFF, 0xFF /* call 0x00A5D170 (CNChatting::ProcessSlashSlashCommand) */
    };
    static const BYTE expectedGmStyleCheck[16] = {
        0x8B, 0x0D, 0xD8, 0xBD, 0x08, 0x01, 0xE8, 0xA8,
        0x02, 0x9E, 0xFF, 0x84, 0xC0, 0x0F, 0x84, 0xDA
    };
    static const BYTE expectedGmTechCheck[16] = {
        0x8B, 0x0D, 0xD8, 0xBD, 0x08, 0x01, 0xE8, 0xC7,
        0x01, 0x9E, 0xFF, 0x84, 0xC0, 0x0F, 0x84, 0xF9
    };
    static const BYTE patchXorAlAl[2] = { 0x32, 0xC0 }; /* 令 je 0x00A5DC6A 恒成立，统一由服务端处理 //style 与 //technic */

    int applied = 0;

    if (memcmp((const void *)0x00610710u, expectedCreatePassive, sizeof(expectedCreatePassive)) == 0 &&
        install_inline_detour(0x00610710u, 9, (void *)hook_CreatePassiveObject, (void **)&g_origCreatePassiveObject))
    {
        ++applied;
    }

    if (memcmp((const void *)0x004C5DB0u, expectedApplyHit, sizeof(expectedApplyHit)) == 0 &&
        install_inline_detour(0x004C5DB0u, 6, (void *)hook_ApplyHitModifiers, (void **)&g_origApplyHitModifiers))
    {
        ++applied;
    }

    if (memcmp((const void *)0x0050D200u, expectedMonsterProc, sizeof(expectedMonsterProc)) == 0 &&
        install_inline_detour(0x0050D200u, 6, (void *)hook_MonsterProc, (void **)&g_origMonsterProc))
    {
        ++applied;
    }

    if (memcmp((const void *)0x004CF040u, expectedAiCharProc, sizeof(expectedAiCharProc)) == 0 &&
        install_inline_detour(0x004CF040u, 6, (void *)hook_AICharacterProc, (void **)&g_origAiCharacterProc))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00427151u, expectedNoti12Call, sizeof(expectedNoti12Call)) == 0)
    {
        BYTE callPatch[5] = { 0xE8, 0x00, 0x00, 0x00, 0x00 };
        *(LONG *)(callPatch + 1) = (LONG)((BYTE *)(DWORD_PTR)&hook_Noti12ReadChatW - ((BYTE *)(DWORD_PTR)0x00427151u + 5));
        if (patch_bytes(0x00427151u, callPatch, sizeof(callPatch)))
            ++applied;
    }

    if (memcmp((const void *)0x00A63B6Cu, expectedChatSlashCall, sizeof(expectedChatSlashCall)) == 0)
    {
        BYTE callPatch[5] = { 0xE8, 0x00, 0x00, 0x00, 0x00 };
        *(LONG *)(callPatch + 1) = (LONG)((BYTE *)(DWORD_PTR)&hook_PlayerChatCommand - ((BYTE *)(DWORD_PTR)0x00A63B6Cu + 5));
        if (patch_bytes(0x00A63B6Cu, callPatch, sizeof(callPatch)))
            ++applied;
    }

    if (memcmp((const void *)0x00A60A7Du, expectedGmStyleCheck, sizeof(expectedGmStyleCheck)) == 0 &&
        patch_bytes(0x00A60A88u, patchXorAlAl, sizeof(patchXorAlAl)))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00A60B5Eu, expectedGmTechCheck, sizeof(expectedGmTechCheck)) == 0 &&
        patch_bytes(0x00A60B69u, patchXorAlAl, sizeof(patchXorAlAl)))
    {
        ++applied;
    }

    write_log("Player shortcut runtime hooks installed (%d/8)", applied);
}

/* ============================================================================
 * 中文/CJK 输入法原版候选词多字扩展与实时拼音回显补丁
 *
 * 在 100% 保留原版 DNF.exe 候选词消息链路（WM_IME_* 全部返回 0、0x00BCCEC0(-1000,-1000)、
 * 原版 0x00BCD0B0 不交 DefWindowProcW 杜绝白底默认框）的基础上，精准修复以下 6 处缺陷：
 *   1. 原版 0x00BCD0B0 按韩文单字汉字设计（push 3 仅拷 2 字节+NUL），多字中文候选词被截断为单字；
 *      现通过 ImmGetCandidateListW 读取当前页完整 UTF-16 词组，经 DNF 原生字体引擎 0x00BCA890
 *      在 CControlEdit::DrawCand (0x00BA2FB0) / CControlMultiEdit::DrawCand (0x00BB55F0) 完整渲染，
 *      并高亮当前选中项、修正页码 off-by-one、同步真实词宽到 0x0128E0F8+4 与防右边界裁切；
 *   2. 严禁将多字拼音写入 DNF 单字预编辑槽 0x0128D3F0（彻底根除 fa -> 发a 残留与“立即删除”定长框溢出），
 *      同时实时读取 GCS_COMPSTR/GCS_COMPREADSTR 并在 DrawCand 中于光标位置 (caretX+3, editY)
 *      以原生描边亮金色回显当前正在键入的拼音字母，选词/取消即清，100% 零残留；
 *   3. WM_IME_COMPOSITION 收到 GCS_RESULTSTR 时通过有效 ImmGetContext + ImmGetCompositionStringW
 *      转 CP936 写入 g_resultBuf (0x0128D8F8)；
 *   4. WM_IME_STARTCOMPOSITION 保留未读取的 g_resultBuf，避免连续快打吞字；
 *   5. WM_CHAR 完整转码 UTF-16（修复中文标点截断）并保留 lParam==1 直出字符；
 *   6. WM_KEYDOWN 拦截非韩文组词期间的 VK_PROCESSKEY，防止按退格删拼音时误删已上屏文字。
 * ============================================================================ */

typedef DWORD (__fastcall *CimeMsgProcFn)(void *imeSelf, void *edxUnused, UINT msg, WPARAM wParam, LPARAM lParam);
typedef DWORD (__fastcall *CimeSetPosFn)(void *imeSelf, void *edxUnused, int x, int y);
typedef void  (__fastcall *ControlEditDrawCandFn)(void *editSelf, void *edxUnused, int caretX, int editY);
typedef void  (__fastcall *DnfFontDrawTextFn)(void *font, void *edxUnused, void *surface,
                                              int x, int y, DWORD color, int outline, const wchar_t *text);
typedef int   (__fastcall *DnfFontGetHeightFn)(void *font, void *edxUnused);
typedef int   (__fastcall *DnfFontGetWidthFn)(void *font, void *edxUnused, const wchar_t *text, int maxChars);

#define MAX_IME_PAGE_ITEMS 16u
#define MAX_IME_CAND_CHARS 64u
#define MAX_IME_COMP_CHARS 128u

static CimeMsgProcFn         g_origCimeMsgProc = NULL;
static ControlEditDrawCandFn g_origControlEditDrawCand = NULL;
static ControlEditDrawCandFn g_origControlMultiEditDrawCand = NULL;

static wchar_t g_imeCandPageItemsW[MAX_IME_PAGE_ITEMS][MAX_IME_CAND_CHARS];
static DWORD   g_imeCandPageItemCount = 0;
static DWORD   g_imeCandTotalCount = 0;
static DWORD   g_imeCandPageStart = 0;
static DWORD   g_imeCandPageSize = 5;
static DWORD   g_imeCandSelection = 0;
static BOOL    g_imeCandValid = FALSE;

static wchar_t g_imeLiveCompW[MAX_IME_COMP_CHARS];
static DWORD   g_imeLastFocusedId = 0xFFFFFFFFu;
static BOOL    g_loggedNativeImeNotify = FALSE;

static BOOL is_korean_ime_layout(void)
{
    HKL hkl = GetKeyboardLayout(0);
    LANGID langId = (LANGID)(DWORD_PTR)hkl;
    return PRIMARYLANGID(langId) == LANG_KOREAN;
}

static UINT current_dnf_codepage(void)
{
    UINT cp = *(const UINT *)0x01079A2Cu;
    return cp != 0 ? cp : g_langCodePage;
}

static HWND current_ime_hwnd(void)
{
    HWND hwnd = *(HWND *)0x01290604u;
    if (!hwnd)
        hwnd = g_mainGameHwnd;
    return hwnd;
}

static void clear_ime_overlay_state(BOOL clearComp, BOOL clearCand)
{
    if (clearComp)
        g_imeLiveCompW[0] = L'\0';
    if (clearCand)
    {
        g_imeCandValid = FALSE;
        g_imeCandPageItemCount = 0;
        g_imeCandTotalCount = 0;
    }
}

static void refresh_live_comp_from_himc(HIMC hImc)
{
    LONG bytes;
    DWORD queryFlag = GCS_COMPSTR;

    if (!hImc)
    {
        g_imeLiveCompW[0] = L'\0';
        return;
    }

    bytes = ImmGetCompositionStringW(hImc, GCS_COMPSTR, NULL, 0);
    if (bytes <= 0)
    {
        queryFlag = GCS_COMPREADSTR;
        bytes = ImmGetCompositionStringW(hImc, GCS_COMPREADSTR, NULL, 0);
    }

    if (bytes > 0)
    {
        DWORD toRead = (DWORD)bytes;
        if (toRead > (DWORD)((MAX_IME_COMP_CHARS - 1u) * sizeof(wchar_t)))
            toRead = (DWORD)((MAX_IME_COMP_CHARS - 1u) * sizeof(wchar_t));
        toRead &= ~1u;
        if (toRead > 0)
        {
            LONG got = ImmGetCompositionStringW(hImc, queryFlag, g_imeLiveCompW, toRead);
            if (got > 0)
            {
                DWORD chars = (DWORD)got / (DWORD)sizeof(wchar_t);
                if (chars >= MAX_IME_COMP_CHARS)
                    chars = MAX_IME_COMP_CHARS - 1u;
                g_imeLiveCompW[chars] = L'\0';
                return;
            }
        }
    }

    g_imeLiveCompW[0] = L'\0';
}

static void refresh_candidate_list_w(HWND hwnd)
{
    HIMC hImc;
    DWORD bufSize;
    CANDIDATELIST *list;
    DWORD pageSize, pageStart, totalCount, sel, i, maxLen = 0;
    void *font;

    if (!hwnd)
    {
        clear_ime_overlay_state(FALSE, TRUE);
        return;
    }

    hImc = ImmGetContext(hwnd);
    if (!hImc)
    {
        clear_ime_overlay_state(FALSE, TRUE);
        return;
    }

    /* 同步一次实时拼音串，避免部分输入法在退格/翻页时只发 WM_IME_NOTIFY 不重发 WM_IME_COMPOSITION */
    refresh_live_comp_from_himc(hImc);

    bufSize = ImmGetCandidateListW(hImc, 0, NULL, 0);
    if (bufSize < sizeof(CANDIDATELIST) || bufSize > 256u * 1024u)
    {
        ImmReleaseContext(hwnd, hImc);
        clear_ime_overlay_state(FALSE, TRUE);
        return;
    }

    list = (CANDIDATELIST *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, bufSize);
    if (!list)
    {
        ImmReleaseContext(hwnd, hImc);
        return;
    }

    if (ImmGetCandidateListW(hImc, 0, list, bufSize) < sizeof(CANDIDATELIST) || list->dwCount == 0)
    {
        HeapFree(GetProcessHeap(), 0, list);
        ImmReleaseContext(hwnd, hImc);
        clear_ime_overlay_state(FALSE, TRUE);
        return;
    }

    totalCount = list->dwCount;
    sel = (list->dwSelection < totalCount) ? list->dwSelection : 0;
    pageSize = list->dwPageSize;
    if (pageSize == 0)
        pageSize = *(const DWORD *)0x0107F0E4u;
    if (pageSize == 0)
        pageSize = 5;
    if (pageSize > MAX_IME_PAGE_ITEMS)
        pageSize = MAX_IME_PAGE_ITEMS;

    pageStart = list->dwPageStart;
    if (pageStart >= totalCount || sel < pageStart || sel >= pageStart + pageSize)
        pageStart = (sel / pageSize) * pageSize;

    g_imeCandTotalCount = totalCount;
    g_imeCandSelection = sel;
    g_imeCandPageStart = pageStart;
    g_imeCandPageSize = pageSize;
    g_imeCandPageItemCount = 0;

    font = *(void **)0x0128D398u;
    if (!font)
        font = *(void **)0x0129061Cu;

    for (i = 0; i < pageSize && (pageStart + i) < totalCount; ++i)
    {
        DWORD idx = pageStart + i;
        DWORD off;
        const wchar_t *srcW;
        size_t maxCharsLeft, k;

        if ((size_t)&list->dwOffset[idx] - (size_t)list + sizeof(DWORD) > bufSize)
            break;

        off = list->dwOffset[idx];
        if (off >= bufSize)
            break;

        srcW = (const wchar_t *)((const BYTE *)list + off);
        maxCharsLeft = (size_t)(bufSize - off) / sizeof(wchar_t);
        if (maxCharsLeft > MAX_IME_CAND_CHARS - 1u)
            maxCharsLeft = MAX_IME_CAND_CHARS - 1u;

        for (k = 0; k < maxCharsLeft && srcW[k] != L'\0'; ++k)
            g_imeCandPageItemsW[i][k] = srcW[k];
        g_imeCandPageItemsW[i][k] = L'\0';
        if (k > maxLen)
            maxLen = (DWORD)k;

        /* 将完整词组的真实渲染宽度同步写入 DNF 候选表 +4 槽，让原版背景框测宽函数 0x00BA2950 同步撑宽 */
        if (font && idx < 0x400u)
        {
            void **fvt = *(void ***)font;
            if (fvt)
            {
                int w = ((DnfFontGetWidthFn)fvt[0x24u / 4u])(font, NULL, g_imeCandPageItemsW[i], -1);
                if (w > 0)
                    *(int *)(0x0128E0F8u + idx * 8u + 4u) = w;
            }
        }

        g_imeCandPageItemCount = i + 1u;
    }

    g_imeCandValid = (g_imeCandPageItemCount > 0);
    if (g_imeCandValid)
    {
        /* 与原版全局候选状态保持一致，确保 IsCandidateOpen (0x00BA2910) 正常返回 TRUE */
        *(DWORD *)0x01290614u = totalCount;
        *(int   *)0x0107F0E0u = (int)sel;
        *(DWORD *)0x01290618u = pageStart;
        *(DWORD *)0x0107F0E4u = pageSize;
    }

    HeapFree(GetProcessHeap(), 0, list);
    ImmReleaseContext(hwnd, hImc);

    if (!g_loggedNativeImeNotify && g_imeCandValid)
    {
        g_loggedNativeImeNotify = TRUE;
        write_log("Original DNF WM_IME_NOTIFY multi-char active (candCount=%lu pageItems=%lu pageSize=%lu maxLen=%lu)",
                  (unsigned long)totalCount, (unsigned long)g_imeCandPageItemCount,
                  (unsigned long)pageSize, (unsigned long)maxLen);
    }
}

static void draw_cjk_comp_and_candidates(void *editSelf, int caretX, int editY, BOOL isMulti)
{
    BYTE *ctrl = (BYTE *)editSelf;
    DWORD focusedId;
    void *font;
    void *surface;
    void **fvt;
    int lineH;
    DWORD textColor;
    DnfFontDrawTextFn drawText = (DnfFontDrawTextFn)0x00BCA890u;

    if (!ctrl || editY < 0 || caretX < 0)
        return;

    focusedId = *(const DWORD *)0x0107F0C4u;
    if (*(const DWORD *)(ctrl + 0x0Cu) != focusedId)
        return;

    if (g_imeLastFocusedId != focusedId)
    {
        g_imeLastFocusedId = focusedId;
        clear_ime_overlay_state(TRUE, TRUE);
    }

    font = *(void **)0x0128D398u;
    surface = *(void **)0x0128D388u;
    if (!font || !surface)
        return;

    fvt = *(void ***)font;
    if (!fvt)
        return;

    lineH = ((DnfFontGetHeightFn)fvt[0x18u / 4u])(font, NULL);
    if (lineH < 11 || lineH > 24)
        lineH = 13;

    textColor = *(const DWORD *)(ctrl + 0x88u);
    if (textColor == 0)
        textColor = 0xFFFFFFFFu;

    /* 1. 在输入框光标处以原生描边亮金色实时回显当前键入的拼音字母（不进入文本缓冲，100% 零残留、不溢定长框） */
    if (g_imeLiveCompW[0] != L'\0')
    {
        int editX = *(const int *)(ctrl + 0x14u);
        int compW = ((DnfFontGetWidthFn)fvt[0x24u / 4u])(font, NULL, g_imeLiveCompW, -1);
        int compX = caretX + 3;
        if (compW > 0 && compX + compW > 636)
            compX = 636 - compW;
        if (compX < editX)
            compX = editX;
        if (compX < 4)
            compX = 4;

        drawText(font, NULL, surface, compX, editY, 0xFFFFE066u, 1, g_imeLiveCompW);
    }

    /* 2. 渲染完整多字中文候选词列表与页码（高亮当前选中项，自动避让屏幕上下右边界） */
    if (*(const int *)0x0107F0E0u == -1)
        return;

    if (!g_imeCandValid || g_imeCandPageItemCount == 0)
    {
        if (isMulti)
            g_origControlMultiEditDrawCand(editSelf, NULL, caretX, editY);
        else
            g_origControlEditDrawCand(editSelf, NULL, caretX, editY);
        return;
    }

    {
        DWORD count = g_imeCandPageItemCount;
        DWORD pageSize = g_imeCandPageSize > 0 ? g_imeCandPageSize : 5u;
        DWORD totalPages = (g_imeCandTotalCount + pageSize - 1u) / pageSize;
        DWORD curPage = (g_imeCandPageStart / pageSize) + 1u;
        int rowH = lineH + 2;
        int totalH = (int)(count + 1u) * rowH + 6;
        int dir = isMulti ? *(const int *)(ctrl + 0x118u) : *(const int *)(ctrl + 0x110u);
        BOOL drawAbove = (dir == 0);
        int maxItemW = 28;
        int drawX = caretX;
        int startY, pageY;
        DWORD i;
        wchar_t pageBuf[32];

        if (totalPages == 0)
            totalPages = 1;
        if (curPage > totalPages)
            curPage = totalPages;

        for (i = 0; i < count; ++i)
        {
            int w = ((DnfFontGetWidthFn)fvt[0x24u / 4u])(font, NULL, g_imeCandPageItemsW[i], -1);
            if (w + 12 > maxItemW)
                maxItemW = w + 12;
        }

        if (drawX + maxItemW > 636)
            drawX = 636 - maxItemW;
        if (drawX < 4)
            drawX = 4;

        if (drawAbove && editY - totalH < 4)
            drawAbove = FALSE;
        else if (!drawAbove && editY + lineH + 6 + totalH > 476)
            drawAbove = TRUE;

        /* 同步原版候选区高度字段（CControlEdit +0x108 / CControlMultiEdit +0x110） */
        if (isMulti)
            *(int *)(ctrl + 0x110u) = totalH;
        else
            *(int *)(ctrl + 0x108u) = totalH;

        if (drawAbove)
        {
            pageY = editY - rowH - 3;
            startY = pageY - (int)count * rowH;
        }
        else
        {
            startY = editY + lineH + 6;
            pageY = startY + (int)count * rowH;
        }

        for (i = 0; i < count; ++i)
        {
            int itemY = startY + (int)i * rowH;
            int keyNum = ((i + 1u) == 10u) ? 0 : (int)(i + 1u);
            DWORD itemColor = ((g_imeCandPageStart + i) == g_imeCandSelection) ? 0xFFFFE066u : textColor;
            wchar_t numBuf[8];

            _snwprintf(numBuf, _countof(numBuf) - 1, L"%d", keyNum);
            numBuf[_countof(numBuf) - 1] = L'\0';

            drawText(font, NULL, surface, drawX, itemY, itemColor, 1, numBuf);
            drawText(font, NULL, surface, drawX + 10, itemY, itemColor, 1, g_imeCandPageItemsW[i]);
        }

        _snwprintf(pageBuf, _countof(pageBuf) - 1, L" %lu/%lu", (unsigned long)curPage, (unsigned long)totalPages);
        pageBuf[_countof(pageBuf) - 1] = L'\0';
        drawText(font, NULL, surface, drawX, pageY, 0xFFD0D8E0u, 1, pageBuf);
    }
}

static void __fastcall hook_ControlEditDrawCand(void *editSelf, void *edxUnused, int caretX, int editY)
{
    (void)edxUnused;
    if (is_korean_ime_layout())
    {
        g_origControlEditDrawCand(editSelf, NULL, caretX, editY);
        return;
    }
    draw_cjk_comp_and_candidates(editSelf, caretX, editY, FALSE);
}

static void __fastcall hook_ControlMultiEditDrawCand(void *editSelf, void *edxUnused, int caretX, int editY)
{
    (void)edxUnused;
    if (is_korean_ime_layout())
    {
        g_origControlMultiEditDrawCand(editSelf, NULL, caretX, editY);
        return;
    }
    draw_cjk_comp_and_candidates(editSelf, caretX, editY, TRUE);
}

static void append_utf16_to_ime_result(const wchar_t *wstr, int wlen)
{
    char *resultBuf = (char *)0x0128D8F8u;
    char mbTmp[1024];
    int mbLen;
    size_t curLen;
    UINT cp;

    if (!wstr || wlen <= 0)
        return;

    cp = current_dnf_codepage();
    mbLen = g_realWideCharToMultiByte
        ? g_realWideCharToMultiByte(cp, 0, wstr, wlen, mbTmp, (int)sizeof(mbTmp) - 1, NULL, NULL)
        : WideCharToMultiByte(cp, 0, wstr, wlen, mbTmp, (int)sizeof(mbTmp) - 1, NULL, NULL);
    if (mbLen <= 0)
        return;

    resultBuf[1023] = '\0';
    curLen = strlen(resultBuf);
    if (curLen >= 1023u)
        return;
    if ((size_t)mbLen > 1023u - curLen)
        mbLen = (int)(1023u - curLen);

    memcpy(resultBuf + curLen, mbTmp, (size_t)mbLen);
    resultBuf[curLen + (size_t)mbLen] = '\0';
}

static DWORD __fastcall hook_CimeMsgProc(void *imeSelf, void *edxUnused, UINT msg, WPARAM wParam, LPARAM lParam)
{
    HWND hwnd;
    BOOL koreanIme;
    (void)edxUnused;

    if (!imeSelf || *(const BYTE *)((const BYTE *)imeSelf + 4u) == 0)
        return 0x80000001u;

    hwnd = current_ime_hwnd();
    koreanIme = is_korean_ime_layout();

    if (msg == WM_KEYDOWN)
    {
        /* 中文/日文输入法组词期间，退格等按键属于输入法自身，禁止原版 0x00BCD54D 往 g_resultBuf 塞 '\b' */
        if (wParam == VK_PROCESSKEY && !koreanIme)
            return 0u;
        return g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);
    }

    if (msg == WM_CHAR)
    {
        /* 完整转码 UTF-16 中文标点/直出字符，修复原版 0x00BCD5B8 单字节截断与 lParam==1 丢弃 */
        if (wParam >= 0x80u && wParam <= 0xFFFFu)
        {
            wchar_t wc = (wchar_t)wParam;
            if (wc < 0xD800u || wc > 0xDFFFu)
                append_utf16_to_ime_result(&wc, 1);
            return 0u;
        }
        if (wParam >= 0x20u && wParam <= 0x7Eu && lParam == 1)
        {
            if ((GetAsyncKeyState(VK_LCONTROL) & 0x8000) == 0 &&
                (GetAsyncKeyState(VK_RCONTROL) & 0x8000) == 0)
            {
                wchar_t wc = (wchar_t)wParam;
                append_utf16_to_ime_result(&wc, 1);
            }
            return 0u;
        }
        return g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);
    }

    if (msg == WM_IME_STARTCOMPOSITION)
    {
        if (koreanIme)
            return g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);

        /* 与原版一致调用 0x00BCCEC0(-1000,-1000) 并返回 0（不交 DefWindowProcW，不弹白底合成条），
         * 仅保留尚未被下一帧读取的 g_resultBuf (0x0128D8F8) 防止连续快打吞字 */
        clear_ime_overlay_state(TRUE, FALSE);
        *(BYTE *)0x012905FFu = 0;
        *(BYTE *)0x01290600u = 0;
        *(BYTE *)0x01290620u = 0;
        ((CimeSetPosFn)0x00BCCEC0u)(imeSelf, NULL, -1000, -1000);
        memset((void *)0x012900F8u, 0, 0x400u);
        memset((void *)0x0128D3F0u, 0, 0x400u);
        *(BYTE *)0x012905FEu = 0;
        return 0u;
    }

    if (msg == WM_IME_ENDCOMPOSITION)
    {
        if (!koreanIme)
        {
            clear_ime_overlay_state(TRUE, TRUE);
            *(int *)0x0107F0E0u = -1;
        }
        return g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);
    }

    if (msg == WM_IME_NOTIFY)
    {
        DWORD rc = g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);
        if (!koreanIme)
        {
            if (wParam == IMN_CLOSECANDIDATE)
            {
                clear_ime_overlay_state(FALSE, TRUE);
                if (hwnd)
                {
                    HIMC hImc = ImmGetContext(hwnd);
                    if (hImc)
                    {
                        refresh_live_comp_from_himc(hImc);
                        ImmReleaseContext(hwnd, hImc);
                    }
                }
            }
            else if (wParam == IMN_OPENCANDIDATE || wParam == IMN_CHANGECANDIDATE)
            {
                refresh_candidate_list_w(hwnd);
            }
        }
        return rc;
    }

    if (msg == WM_IME_COMPOSITION)
    {
        HIMC hImc;

        /* 与原版 0x00BCD6B7 一致：隐藏默认白底合成条并保持返回 0（不交 DefWindowProcW） */
        ((CimeSetPosFn)0x00BCCEC0u)(imeSelf, NULL, -1000, -1000);

        hImc = hwnd ? ImmGetContext(hwnd) : NULL;
        if (hImc)
        {
            if ((lParam & GCS_RESULTSTR) != 0)
            {
                LONG resBytes = ImmGetCompositionStringW(hImc, GCS_RESULTSTR, NULL, 0);
                if (resBytes > 0)
                {
                    wchar_t wbuf[512];
                    DWORD toRead = (DWORD)resBytes;
                    if (toRead > (DWORD)(sizeof(wbuf) - sizeof(wchar_t)))
                        toRead = (DWORD)(sizeof(wbuf) - sizeof(wchar_t));
                    toRead &= ~1u;
                    if (toRead > 0)
                    {
                        LONG got = ImmGetCompositionStringW(hImc, GCS_RESULTSTR, wbuf, toRead);
                        if (got > 0)
                            append_utf16_to_ime_result(wbuf, (int)(got / (LONG)sizeof(wchar_t)));
                    }
                }
                memset((void *)0x0128D3F0u, 0, 0x400u);
                *(BYTE *)0x012905FFu = 0;
                *(BYTE *)0x01290600u = 0;
                *(BYTE *)0x01290601u = 1;
                *(BYTE *)0x01290620u = 0;
            }

            if (koreanIme)
            {
                if (lParam == 0)
                {
                    memset((void *)0x0128D3F0u, 0, 0x400u);
                    *(BYTE *)0x012905FFu = 0;
                }
                else if ((lParam & GCS_COMPSTR) != 0)
                {
                    LONG compBytes = ImmGetCompositionStringW(hImc, GCS_COMPSTR, NULL, 0);
                    memset((void *)0x0128D3F0u, 0, 0x400u);
                    if (compBytes == (LONG)sizeof(wchar_t))
                    {
                        wchar_t wc = 0;
                        if (ImmGetCompositionStringW(hImc, GCS_COMPSTR, &wc, sizeof(wc)) == (LONG)sizeof(wchar_t))
                        {
                            UINT cp = current_dnf_codepage();
                            int mbLen = g_realWideCharToMultiByte
                                ? g_realWideCharToMultiByte(cp, 0, &wc, 1, (char *)0x0128D3F0u, 1023, NULL, NULL)
                                : WideCharToMultiByte(cp, 0, &wc, 1, (char *)0x0128D3F0u, 1023, NULL, NULL);
                            if (mbLen > 0 && mbLen < 1024)
                            {
                                ((char *)0x0128D3F0u)[mbLen] = '\0';
                                *(BYTE *)0x012905FFu = 1;
                                *(BYTE *)0x01290600u = 0;
                            }
                            else
                            {
                                *(BYTE *)0x012905FFu = 0;
                            }
                        }
                    }
                    else
                    {
                        *(BYTE *)0x012905FFu = 0;
                    }
                }
            }
            else
            {
                /* 中文/日文输入法：保持 0x0128D3F0 清空（杜绝拼音残留），同时同步 g_imeLiveCompW 用于光标处实时回显 */
                memset((void *)0x0128D3F0u, 0, 0x400u);
                *(BYTE *)0x012905FFu = 0;
                *(BYTE *)0x01290600u = 0;
                if (lParam == 0)
                    clear_ime_overlay_state(TRUE, TRUE);
                else if ((lParam & (GCS_COMPSTR | GCS_COMPREADSTR)) != 0)
                    refresh_live_comp_from_himc(hImc);
                else if ((lParam & GCS_RESULTSTR) != 0)
                    clear_ime_overlay_state(TRUE, FALSE);
            }

            ImmReleaseContext(hwnd, hImc);
        }
        else if (!koreanIme)
        {
            memset((void *)0x0128D3F0u, 0, 0x400u);
            *(BYTE *)0x012905FFu = 0;
            *(BYTE *)0x01290600u = 0;
            clear_ime_overlay_state(TRUE, FALSE);
        }

        return 0u;
    }

    return g_origCimeMsgProc(imeSelf, NULL, msg, wParam, lParam);
}

static void install_cjk_ime_adapter(void)
{
    static const BYTE expectedCimeMsgProc[6] = {
        0x55, 0x8B, 0xEC, 0x56, 0x8B, 0xF1
    };
    static const BYTE expectedEditDrawCand[6] = {
        0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x5C
    };
    static const BYTE expectedMultiEditDrawCand[6] = {
        0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x5C
    };

    int applied = 0;

    if (memcmp((const void *)0x00BCD470u, expectedCimeMsgProc, sizeof(expectedCimeMsgProc)) == 0 &&
        install_inline_detour(0x00BCD470u, 6, (void *)hook_CimeMsgProc, (void **)&g_origCimeMsgProc))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00BA2FB0u, expectedEditDrawCand, sizeof(expectedEditDrawCand)) == 0 &&
        install_inline_detour(0x00BA2FB0u, 6, (void *)hook_ControlEditDrawCand, (void **)&g_origControlEditDrawCand))
    {
        ++applied;
    }

    if (memcmp((const void *)0x00BB55F0u, expectedMultiEditDrawCand, sizeof(expectedMultiEditDrawCand)) == 0 &&
        install_inline_detour(0x00BB55F0u, 6, (void *)hook_ControlMultiEditDrawCand, (void **)&g_origControlMultiEditDrawCand))
    {
        ++applied;
    }

    write_log("Chinese/CJK multi-char IME adapter installed (%d/3)", applied);
}

/* ============================================================================
 * 非主线系列任务链（转职 / 觉醒 / 副职业 / 深渊派对 / 普通唯一 / 成就链）完成自动续接补丁
 *
 * 根因：原版 DNF.exe 任务奖励结算弹窗 CNRDQuestRewardWindow (Window 0x37)
 * 关闭回调 0x00A22320 仅对 [grade]==2 ([epic]) 且收录在 quest/epicquest.lst 的
 * 主线任务链自动弹出下一环任务接取窗（Window 9 + Window 0x6B）；深渊派对
 * (Ep1~Ep4 1/2->2/2)、转职/觉醒/副职业以及普通唯一/成就系列任务均属于
 * [common unique](grade=1) / [achievement](grade=3)，在 0x00554940 检查
 * [quest+0x84]==2 时直接返回 false，导致完成后不会自动弹出下一环。
 * 修复：安全 Hook 0x00A22320，先完整执行原版主线与新手引导逻辑；若刚完成的是
 * 非主线一次性/成就任务（grade ∈ {1,3}）或转职链任务（jc ∈ {1,2,10,20}），
 * 则从服务端同步下来的客户端当前可接非主线列表 [QuestManager+0x14]（+0x18..+0x1C）中：
 *   1. 优先精确匹配 PVF 显式配置的同 NPC [relation quest] (+0x1AC)（涵盖全部深渊派对、
 *      转职/觉醒/副职业、修炼/武斗家/勇者等系列链）；
 *   2. 无 [relation quest] 时回退匹配同 NPC 且 [pre required quest] (+0xB8) 包含
 *      刚完成任务 ID 的非重复下一环（普通 jc==0 链额外要求唯一可接候选，杜绝多分支
 *      或重复/每日任务误弹），复用原版 0x00A22452..0x00A22481 的同一组 UI 调用弹出。
 * ============================================================================ */

#pragma pack(push, 4)
typedef struct Msvc80VecInt
{
    void *allocator_proxy;
    int  *begin;
    int  *end;
    int  *cap;
} Msvc80VecInt;
#pragma pack(pop)

typedef void (__fastcall *QuestRewardOnCloseFn)(void *self, void *edx);
typedef BYTE (__fastcall *QuestMgrCheckIdFn)(void *qm, void *edx, int questId);
typedef void (__fastcall *QuestDetailSetQuestFn)(void *detailWnd, void *edx, void *quest);
typedef void (__fastcall *UiShowWindowFn)(void *uiMgr, void *edx, int windowId, int toggle);
typedef void *(__fastcall *UiOpenPopupWindowFn)(void *uiMgr, void *edx, int popupId, void *arg1, int arg2);

static QuestRewardOnCloseFn g_origQuestRewardWindowOnClose = NULL;

static BOOL quest_has_pre_required_id(const BYTE *quest, int targetQuestId)
{
    const Msvc80VecInt *grpBegin;
    const Msvc80VecInt *grpEnd;
    const Msvc80VecInt *grp;
    size_t grpCount;

    if (!quest || targetQuestId <= 0)
        return FALSE;

    grpBegin = *(const Msvc80VecInt *const *)(quest + 0xBC);
    grpEnd   = *(const Msvc80VecInt *const *)(quest + 0xC0);
    if (!grpBegin || !grpEnd || grpEnd <= grpBegin)
        return FALSE;

    grpCount = (size_t)(grpEnd - grpBegin);
    if (grpCount > 32u)
        return FALSE;

    for (grp = grpBegin; grp < grpEnd; ++grp)
    {
        const int *idPtr;
        size_t idCount;

        if (!grp->begin || !grp->end || grp->end <= grp->begin)
            continue;
        idCount = (size_t)(grp->end - grp->begin);
        if (idCount > 64u)
            continue;
        for (idPtr = grp->begin; idPtr < grp->end; ++idPtr)
        {
            if (*idPtr == targetQuestId)
                return TRUE;
        }
    }
    return FALSE;
}

static BYTE *find_next_non_epic_quest(BYTE *qm, const BYTE *finishedQuest, const char **outMode)
{
    int finishedId;
    int jcType;
    BOOL isJobChain;
    int relationId;
    int completeNpc;
    BYTE **vecBegin;
    BYTE **vecEnd;
    BYTE **it;
    size_t count;
    BYTE *fallbackRepeat = NULL;
    BYTE *uniquePreMatch = NULL;
    int uniquePreCount = 0;
    QuestMgrCheckIdFn fnIsCompleted = (QuestMgrCheckIdFn)0x004817C0u;
    QuestMgrCheckIdFn fnIsInProgress = (QuestMgrCheckIdFn)0x00553750u;

    if (outMode)
        *outMode = "none";
    if (!qm || !finishedQuest)
        return NULL;

    finishedId = *(const int *)(finishedQuest + 0x00);
    jcType     = *(const int *)(finishedQuest + 0x88);
    isJobChain = (jcType == 1 || jcType == 2 || jcType == 10 || jcType == 20);
    relationId = *(const int *)(finishedQuest + 0x1AC);
    completeNpc = *(const int *)(finishedQuest + 0x94);
    if (completeNpc < 0)
        completeNpc = *(const int *)(finishedQuest + 0x90);

    vecBegin = *(BYTE ***)(qm + 0x18);
    vecEnd   = *(BYTE ***)(qm + 0x1C);
    if (!vecBegin || !vecEnd || vecEnd <= vecBegin)
        return NULL;

    count = (size_t)(vecEnd - vecBegin);
    if (count > 4096u)
        return NULL;

    /* 1. 优先精确匹配 PVF 显式配置的 [relation quest] (+0x1AC) */
    if (relationId > 0 && relationId != finishedId &&
        !fnIsCompleted(qm, NULL, relationId) && !fnIsInProgress(qm, NULL, relationId))
    {
        for (it = vecBegin; it < vecEnd; ++it)
        {
            BYTE *q = *it;
            int qGrade;
            if (!q)
                continue;
            if (*(const int *)(q + 0x00) != relationId)
                continue;
            if (*(const int *)(q + 0x88) != jcType)
                continue;
            if (*(const BYTE *)(q + 0x1B1) == 0)
                continue;
            if (completeNpc >= 0 && *(const int *)(q + 0x90) != completeNpc)
                continue;
            qGrade = *(const int *)(q + 0x84);
            if (!isJobChain && qGrade != 1 && qGrade != 3)
                continue;
            if (outMode)
                *outMode = "relation";
            return q;
        }
    }

    /* 2. 回退匹配无 [relation quest] 的同交接 NPC 连续任务链：
     *    - 转职/觉醒/宠物进化/副职业链保持原有同 jcType 匹配规则；
     *    - 普通唯一/成就系列链（jc==0）严格限定同 NPC、同 jc==0、非重复/非主线/非每日
     *      且当前唯一可接（uniquePreCount == 1），防止多分支支线或重复买票任务误弹。 */
    for (it = vecBegin; it < vecEnd; ++it)
    {
        BYTE *q = *it;
        int qid;
        int qGrade;

        if (!q)
            continue;
        qid = *(const int *)(q + 0x00);
        if (qid <= 0 || qid == finishedId)
            continue;
        if (*(const int *)(q + 0x88) != jcType)
            continue;
        if (*(const BYTE *)(q + 0x1B1) == 0)
            continue;
        if (*(const int *)(q + 0x90) != completeNpc)
            continue;
        if (!quest_has_pre_required_id(q, finishedId))
            continue;
        if (fnIsCompleted(qm, NULL, qid) || fnIsInProgress(qm, NULL, qid))
            continue;

        qGrade = *(const int *)(q + 0x84);
        if (isJobChain)
        {
            if (qGrade != 0)
            {
                if (outMode)
                    *outMode = "job-pre";
                return q;
            }
            if (!fallbackRepeat && jcType == 10)
                fallbackRepeat = q;
        }
        else if (qGrade == 1 || qGrade == 3)
        {
            uniquePreMatch = q;
            ++uniquePreCount;
        }
    }

    if (isJobChain)
    {
        if (fallbackRepeat && outMode)
            *outMode = "job-repeat";
        return fallbackRepeat;
    }

    if (uniquePreCount == 1 && uniquePreMatch)
    {
        if (outMode)
            *outMode = "unique-pre";
        return uniquePreMatch;
    }

    return NULL;
}

static void __fastcall hook_QuestRewardWindowOnClose(void *self, void *edx)
{
    BYTE *finishedQuest = self ? *(BYTE **)((BYTE *)self + 0xF4) : NULL;

    /* 先执行原版奖励结算关闭回调，完整保留新手引导与主线任务自动续接 */
    if (g_origQuestRewardWindowOnClose)
        g_origQuestRewardWindowOnClose(self, edx);

    if (!finishedQuest)
        return;

    /* 跳过原版已处理的主线任务 ([epic] == 2) */
    {
        int finishedGrade = *(const int *)(finishedQuest + 0x84);
        int jcType = *(const int *)(finishedQuest + 0x88);
        BOOL isJobChain = (jcType == 1 || jcType == 2 || jcType == 10 || jcType == 20);
        BYTE *qm;
        BYTE *uiMgr;
        void *questDetailWnd;
        int finishedId;
        const char *matchMode = "none";
        BYTE *nextQuest;

        if (finishedGrade == 2)
            return;
        /* 非转职链仅处理普通唯一(1)与成就(3)系列任务，跳过重复(0)与每日(4)任务 */
        if (!isJobChain && finishedGrade != 1 && finishedGrade != 3)
            return;

        qm = *(BYTE **)0x0108C70Cu;
        uiMgr = *(BYTE **)0x0108C6F0u;
        if (!qm || !uiMgr)
            return;

        finishedId = *(const int *)(finishedQuest + 0x00);
        if (((QuestMgrCheckIdFn)0x00553750u)(qm, NULL, finishedId))
            return;

        nextQuest = find_next_non_epic_quest(qm, finishedQuest, &matchMode);
        if (!nextQuest)
            return;

        questDetailWnd = *(void **)(uiMgr + 0x94);
        if (!questDetailWnd)
            return;

        ((QuestDetailSetQuestFn)0x00987790u)(questDetailWnd, NULL, nextQuest);
        ((UiShowWindowFn)0x00953440u)(uiMgr, NULL, 9, 0);
        ((UiOpenPopupWindowFn)0x00951100u)(uiMgr, NULL, 0x6B, nextQuest, 1);

        write_log("Non-epic quest chain auto-next opened: finished=%d -> next=%d (grade=%d, jc=%d, mode=%s)",
                  finishedId, *(const int *)(nextQuest + 0x00), finishedGrade, jcType, matchMode);
    }
}

static void install_job_change_quest_auto_next_hook(void)
{
    static const BYTE expectedRewardOnClose[9] = {
        0x55,                               /* push ebp */
        0x8B, 0xEC,                         /* mov ebp, esp */
        0x81, 0xEC, 0x08, 0x02, 0x00, 0x00  /* sub esp, 0x208 */
    };

    if (memcmp((const void *)0x00A22320u, expectedRewardOnClose, sizeof(expectedRewardOnClose)) == 0 &&
        install_inline_detour(0x00A22320u, 9, (void *)hook_QuestRewardWindowOnClose,
                              (void **)&g_origQuestRewardWindowOnClose))
    {
        write_log("Job change quest auto-next hook installed (0x00A22320)");
    }
}

/* ============================================================================
 * 商城礼包全量预览图补全 + 按当前角色职业筛选礼包页签
 *   1. CNRDAvatarPackagePreviewPopupWindow::Open (0x009EBCD0):
 *      先执行原版逻辑保留 53 个官方 [avatar package preview info] 预览图；
 *      若原版返回 0（无官方预览配置），则按 itemId 查表加载独立补丁包
 *      ImagePacks2\sprite_interface_cashshop_citris_preview.NPK 中的
 *      Interface/CashShop/citris_pkg_preview.img 对应帧，实现全 421 礼包 100% 预览。
 *   2. CNRDCashShop::RebuildPackageTabList (0x00A929C0):
 *      原版构建完 [this + 0x8318] 礼包显示指针数组后，读取当前登录角色职业
 *      ([0x010DC134]->vtable[+0x370] -> 0..5)，原地仅保留当前职业可装备的礼包
 *      （以及未限定职业的通用礼包），分页总数随之自动收敛，切角重进商城即时刷新。
 *   3. CNRDCashShop::ShowAvatarTab (0x00A925D0):
 *      原版在再次打开商城或切回装扮大标签时虽调用 m_avatarSubTab->GetSelectedIndex()
 *      (0x00BC1850)，却丢弃了返回值并硬编码读取 [this + job*0x320 + 0x7158]（即 slot=3
 *      “上衣”的商品数）调用 m_pageCtrl->SetMaxPage(0x00AD3A00)，导致停留在“克隆”/“皮肤”
 *      等页数少于“上衣”的子标签时，重开商城后错误显示上衣的总页数（如女枪克隆 1/5）且可翻
 *      出空白页。本钩子在原版执行后按当前实际选中子标签对应的槽位重新计算并同步真实总页数。
 * ============================================================================ */

typedef BYTE (__fastcall *AvatarPkgPreviewOpenFn)(void *self, void *edx, void *itemInst, int arg2);
typedef void (__fastcall *CashShopRebuildPkgListFn)(void *self, void *edx);
typedef void (__fastcall *CashShopShowAvatarTabFn)(void *self, void *edx, BYTE show);
typedef int  (__fastcall *CashShopGetSelectedTabFn)(void *tabCtrl, void *edx);
typedef void (__fastcall *CashShopPageCtrlSetMaxFn)(void *pageCtrl, void *edx, int maxPage);
typedef void *(__fastcall *ItemInstGetInfoFn)(void *itemInst, void *edx);
typedef void *(__fastcall *SpriteMgrLoadImgFn)(void *sprMgr, void *edx, const wchar_t *imgPath);
typedef int  (__fastcall *SpriteImgGetCountFn)(void *imgObj, void *edx);
typedef int  (__fastcall *PlayerGetJobFn)(void *player, void *edx);
typedef void (__fastcall *CashShopSwitchTabFn)(void *cashShop, void *edx, int tabIdx);

static AvatarPkgPreviewOpenFn   g_origAvatarPkgPreviewOpen = NULL;
static CashShopRebuildPkgListFn g_origCashShopRebuildPkgList = NULL;
static CashShopShowAvatarTabFn  g_origCashShopShowAvatarTab = NULL;
static BOOL g_loggedPkgPreviewFallback = FALSE;
static BOOL g_loggedPkgPreviewMissingNpk = FALSE;
static BOOL g_loggedAvatarTabPageSync = FALSE;
static int  g_lastLoggedPkgFilterJob = -1;

static int find_citris_pkg_preview_frame(int itemId)
{
    size_t lo = 0u;
    size_t hi = ARRAYSIZE(g_citrisPkgPreviewMap);
    while (lo < hi)
    {
        size_t mid = lo + ((hi - lo) >> 1u);
        int cur = g_citrisPkgPreviewMap[mid].itemId;
        if (cur == itemId)
            return (int)g_citrisPkgPreviewMap[mid].frameIndex;
        if (cur < itemId)
            lo = mid + 1u;
        else
            hi = mid;
    }
    return -1;
}

static unsigned char find_citris_pkg_job_mask(int itemId)
{
    size_t lo = 0u;
    size_t hi = ARRAYSIZE(g_citrisPkgJobMaskMap);
    while (lo < hi)
    {
        size_t mid = lo + ((hi - lo) >> 1u);
        int cur = g_citrisPkgJobMaskMap[mid].itemId;
        if (cur == itemId)
            return g_citrisPkgJobMaskMap[mid].jobMask;
        if (cur < itemId)
            lo = mid + 1u;
        else
            hi = mid;
    }
    return 0x3Fu; /* 未登记在单职业表中的通用礼包默认全职业可见 */
}

static BYTE __fastcall hook_AvatarPackagePreviewOpen(void *self, void *edx, void *itemInst, int arg2)
{
    BYTE ret = 0;
    if (g_origAvatarPkgPreviewOpen)
        ret = g_origAvatarPkgPreviewOpen(self, edx, itemInst, arg2);
    if (ret != 0 || !self || !itemInst)
        return ret;

    {
        void **itemVt = *(void ***)itemInst;
        BYTE *itemInfo;
        int itemId;
        int frameIdx;
        void *sprMgr;
        void **sprVt;
        void *img;
        int frameCount;

        if (!itemVt || !itemVt[6]) /* vtable[+0x18] GetItemInfo */
            return 0;
        itemInfo = (BYTE *)((ItemInstGetInfoFn)itemVt[6])(itemInst, NULL);
        if (!itemInfo)
            return 0;

        itemId = *(const int *)(itemInfo + 8);
        /* 0x00A95C1D..0x00A95C95 已对老礼包区间（含月下教诲 74..83、木偶剧团 112..131）
         * 弹出原版 0x7E 预览窗，此处跳过 0x7F 回退以避免双预览窗重叠 */
        if ((itemId >= 0x3F && itemId <= 0x60) ||
            (itemId >= 0x63 && itemId <= 0x6C) ||
            (itemId >= 0x70 && itemId <= 0x83))
            return 0;

        frameIdx = find_citris_pkg_preview_frame(itemId);
        if (frameIdx < 0)
            return 0;

        sprMgr = *(void **)0x0108C65Cu;
        if (!sprMgr)
            return 0;
        sprVt = *(void ***)sprMgr;
        if (!sprVt || !sprVt[4]) /* vtable[+0x10] LoadImg(const wchar_t *) */
            return 0;

        img = ((SpriteMgrLoadImgFn)sprVt[4])(sprMgr, NULL, L"Interface/CashShop/citris_pkg_preview.img");
        if (!img)
        {
            if (!g_loggedPkgPreviewMissingNpk)
            {
                g_loggedPkgPreviewMissingNpk = TRUE;
                write_log("CashShop package preview NPK not loaded (Interface/CashShop/citris_pkg_preview.img)");
            }
            return 0;
        }

        frameCount = ((SpriteImgGetCountFn)0x00BB08A0u)(img, NULL);
        if (frameIdx >= frameCount)
            return 0;

        *(void **)((BYTE *)self + 0xD4) = itemInst;
        *(void **)((BYTE *)self + 0xD0) = img;
        *(int *)((BYTE *)self + 0xD8) = frameIdx;

        if (!g_loggedPkgPreviewFallback)
        {
            g_loggedPkgPreviewFallback = TRUE;
            write_log("CashShop package preview fallback active (itemId=%d -> frame=%d/%d)",
                      itemId, frameIdx, frameCount);
        }
        return 1;
    }
}

static void __fastcall hook_CashShopRebuildPackageList(void *self, void *edx)
{
    if (g_origCashShopRebuildPkgList)
        g_origCashShopRebuildPkgList(self, edx);
    if (!self)
        return;

    {
        void *player = *(void **)0x010DC134u;
        void **playerVt;
        int job;
        BYTE **begin;
        BYTE **end;
        BYTE **readPtr;
        BYTE **writePtr;
        unsigned char jobBit;
        size_t totalBefore;
        size_t totalAfter;

        if (!player)
            return;
        playerVt = *(void ***)player;
        if (!playerVt || !playerVt[0x370u / 4u])
            return;
        job = ((PlayerGetJobFn)playerVt[0x370u / 4u])(player, NULL);
        if (job < 0 || job > 5)
            return;

        begin = *(BYTE ***)((BYTE *)self + 0x831Cu);
        end   = *(BYTE ***)((BYTE *)self + 0x8320u);
        if (!begin || !end || end <= begin)
            return;

        jobBit = (unsigned char)(1u << (unsigned int)job);
        totalBefore = (size_t)(end - begin);
        writePtr = begin;

        for (readPtr = begin; readPtr < end; ++readPtr)
        {
            BYTE *shopItem = *readPtr;
            int itemId;
            if (!shopItem)
                continue;
            itemId = *(const int *)(shopItem + 0x14);
            if ((find_citris_pkg_job_mask(itemId) & jobBit) != 0)
                *writePtr++ = shopItem;
        }

        *(BYTE ***)((BYTE *)self + 0x8320u) = writePtr;
        totalAfter = (size_t)(writePtr - begin);

        if (totalAfter == 0u)
        {
            BYTE *pkgTabBtn = *(BYTE **)((BYTE *)self + 0x94u);
            if (pkgTabBtn)
                *(pkgTabBtn + 0x11) = 0;
            if (*(const int *)((BYTE *)self + 0x3C4u) == 3)
                ((CashShopSwitchTabFn)0x00A92700u)(self, NULL, 1);
        }

        if (g_lastLoggedPkgFilterJob != job)
        {
            g_lastLoggedPkgFilterJob = job;
            write_log("CashShop package job filter applied: job=%d (%u -> %u packages)",
                      job, (unsigned)totalBefore, (unsigned)totalAfter);
        }
    }
}

static void __fastcall hook_CashShopShowAvatarTab(void *self, void *edx, BYTE show)
{
    if (g_origCashShopShowAvatarTab)
        g_origCashShopShowAvatarTab(self, edx, show);
    if (!show || !self)
        return;

    {
        int job = *(const int *)((const BYTE *)self + 0x3C8u);
        void *subTab = *(void **)((BYTE *)self + 0xB0u);
        void *pageCtrl = *(void **)((BYTE *)self + 0xC0u);
        int tabIdx;
        int slot;
        size_t vecOffset;
        const BYTE *vecBase;
        const BYTE *begin;
        const BYTE *end;
        size_t count;
        int maxPage;

        if (job < 0 || job >= 6 || !subTab || !pageCtrl)
            return;

        tabIdx = ((CashShopGetSelectedTabFn)0x00BC1850u)(subTab, NULL);
        if (tabIdx < 0 || tabIdx >= 10)
            return;

        /* 装扮子标签 UI 索引 -> 内部部位槽位映射表（0x00EBF634，步长 8B，与 0x00A8A66F/0x00A8AB75 一致） */
        slot = *(const int *)(0x00EBF634u + (unsigned int)tabIdx * 8u);
        if (slot < 0 || slot >= 10)
            return;

        /* 装扮展示向量基址：[this + 0x7068 + (job * 10 + slot) * 0x50]（与 0x00A8A688/0x00A8AC43 一致） */
        vecOffset = 0x7068u + (size_t)(job * 10 + slot) * 0x50u;
        vecBase = (const BYTE *)self + vecOffset;
        begin = *(const BYTE *const *)(vecBase + 4u);
        end   = *(const BYTE *const *)(vecBase + 8u);
        count = (begin != NULL && end > begin) ? ((size_t)(end - begin) / sizeof(void *)) : 0u;
        maxPage = (count > 0u) ? (int)(((count - 1u) >> 3u) + 1u) : 1;

        ((CashShopPageCtrlSetMaxFn)0x00AD3A00u)(pageCtrl, NULL, maxPage);

        if (slot != 3 && !g_loggedAvatarTabPageSync)
        {
            g_loggedAvatarTabPageSync = TRUE;
            write_log("CashShop avatar tab pagination synced: job=%d tab=%d slot=%d items=%u maxPage=%d",
                      job, tabIdx, slot, (unsigned)count, maxPage);
        }
    }
}

static void install_cashshop_package_hooks(void)
{
    static const BYTE expectedPreviewOpen[6] = {
        0x55,                   /* push ebp */
        0x8B, 0xEC,             /* mov ebp, esp */
        0x56,                   /* push esi */
        0x8B, 0xF1              /* mov esi, ecx */
    };
    static const BYTE expectedPreviewGate[17] = {
        0x8B, 0x03,                         /* mov eax, dword ptr [ebx] */
        0x8B, 0xCB,                         /* mov ecx, ebx */
        0xFF, 0x50, 0x18,                   /* call dword ptr [eax + 0x18] */
        0x8A, 0x88, 0xA0, 0x00, 0x00, 0x00, /* mov cl, byte ptr [eax + 0xA0] */
        0x84, 0xC9,                         /* test cl, cl */
        0x74, 0x73                          /* je 0x00A95D1E */
    };
    static const BYTE patchNop2[2] = { 0x90, 0x90 };
    static const BYTE expectedRebuildPkgList[6] = {
        0x55,                   /* push ebp */
        0x8B, 0xEC,             /* mov ebp, esp */
        0x83, 0xEC, 0x0C        /* sub esp, 0x0C */
    };
    static const BYTE expectedShowAvatarTab[8] = {
        0x55,                               /* push ebp */
        0x8B, 0xEC,                         /* mov ebp, esp */
        0xA1, 0xBC, 0xC6, 0x08, 0x01        /* mov eax, dword ptr [0x0108C6BC] */
    };

    if (memcmp((const void *)0x009EBCD0u, expectedPreviewOpen, sizeof(expectedPreviewOpen)) == 0 &&
        install_inline_detour(0x009EBCD0u, 6, (void *)hook_AvatarPackagePreviewOpen,
                              (void **)&g_origAvatarPkgPreviewOpen))
    {
        if (memcmp((const void *)0x00A95C9Au, expectedPreviewGate, sizeof(expectedPreviewGate)) == 0)
            patch_bytes(0x00A95CA9u, patchNop2, sizeof(patchNop2));
        write_log("CashShop package preview fallback hook installed (0x009EBCD0 + gate 0x00A95CA9, %u entries)",
                  (unsigned)ARRAYSIZE(g_citrisPkgPreviewMap));
    }

    if (memcmp((const void *)0x00A929C0u, expectedRebuildPkgList, sizeof(expectedRebuildPkgList)) == 0 &&
        install_inline_detour(0x00A929C0u, 6, (void *)hook_CashShopRebuildPackageList,
                              (void **)&g_origCashShopRebuildPkgList))
    {
        write_log("CashShop package job filter hook installed (0x00A929C0, %u entries)",
                  (unsigned)ARRAYSIZE(g_citrisPkgJobMaskMap));
    }

    if (memcmp((const void *)0x00A925D0u, expectedShowAvatarTab, sizeof(expectedShowAvatarTab)) == 0 &&
        install_inline_detour(0x00A925D0u, 8, (void *)hook_CashShopShowAvatarTab,
                              (void **)&g_origCashShopShowAvatarTab))
    {
        write_log("CashShop avatar tab pagination hook installed (0x00A925D0)");
    }
}

/* ============================================================================
 * 拍卖行上架窗口手续费提示动态同步补丁（0x009630EE）
 *
 * 根因：原版拍卖行上架窗口渲染函数 0x00962E10 在格式化 dnf.str[60140]（"手续费%d%%"）
 * 时，在 0x009630EE 处直接硬编码 push 5，未查询拍卖行优惠券特权状态（与 0x00A3BDC0
 * 可上架数 30/10 及 0x00966349 点券物品上架校验共用的 [0x0108BDD8] + 0x340），
 * 导致服务端已按优惠券 3% 实际结算、可上架上限已变 30，但界面仍固定显示“手续费5%”。
 * 修复：在 0x009630EE 处安装轻量跳板，实时通过 0x00402180 解密读取 [0x0108BDD8]+0x340，
 * 持有有效拍卖行优惠券（service_id=29）时压入 3，否则压入 5，全 5 语种实时生效。
 * ============================================================================ */

static __declspec(noinline) int __cdecl query_auction_fee_percent(void)
{
    BYTE *app = *(BYTE **)0x0108BDD8u;
    if (app && ((ReadEncryptedIntFn)0x00402180u)(app + 0x340u, NULL) != 0)
        return 3;
    return 5;
}

static __declspec(naked) void hook_AuctionRegisterFeePercent(void)
{
    __asm {
        call query_auction_fee_percent
        push eax                /* 动态替代原 0x009630EE: push 5 -> 3 或 5 */
        push 0x0000EAEC         /* 原 0x009630F0: push 60140 ("手续费%d%%") */
        mov eax, 0x009630F5
        jmp eax                 /* 跳回 0x009630F5: call 0x00B2EB90 (GetString) */
    }
}

static void install_auction_fee_display_patch(void)
{
    static const BYTE expectedAuctionFeePush[15] = {
        0x6A, 0x05,                         /* 009630EE: push 5 */
        0x68, 0xEC, 0xEA, 0x00, 0x00,       /* 009630F0: push 0xEAEC (dnf.str 60140) */
        0xE8, 0x96, 0xBA, 0x1C, 0x00,       /* 009630F5: call 0x00B2EB90 (GetString) */
        0x83, 0xC4, 0x04                    /* 009630FA: add esp, 4 */
    };

    if (memcmp((const void *)0x009630EEu, expectedAuctionFeePush, sizeof(expectedAuctionFeePush)) == 0)
    {
        BYTE jmpPatch[7] = { 0xE9, 0x00, 0x00, 0x00, 0x00, 0x90, 0x90 };
        *(LONG *)(jmpPatch + 1) = (LONG)((DWORD)(DWORD_PTR)hook_AuctionRegisterFeePercent - (0x009630EEu + 5u));
        patch_bytes(0x009630EEu, jmpPatch, sizeof(jmpPatch));
        write_log("Auction register fee display patch applied (0x009630EE: 3%% with ticket / 5%% normal)");
    }
}

/* ============================================================================
 * 背包多格堆叠计数累加与强化/增幅/异界书跨格材料选槽校验补丁
 * ============================================================================ */

typedef int (__fastcall *EncryptedIntGetFn)(void *encInt, void *edxUnused);
typedef int (__fastcall *MainInvFindSlotByPtrFn)(void *inv, void *edxUnused, void *itemPtr);
typedef int (__fastcall *MainInvGetItemCountFn)(void *inv, void *edxUnused, int itemId);
typedef BYTE (__fastcall *UpgradeCheckMaterialsFn)(void *upgradeWnd, void *edxUnused);

static MainInvGetItemCountFn   g_origMainInventoryGetItemCount = NULL;
static UpgradeCheckMaterialsFn g_origCheckAmplifyMaterials     = NULL;
static UpgradeCheckMaterialsFn g_origCheckUpgradeMaterials     = NULL;

static int citris_read_encrypted_int(void *encInt)
{
    return ((EncryptedIntGetFn)0x00402180u)(encInt, NULL);
}

static void *citris_item_get_template(void *item)
{
    void **vt = item ? *(void ***)item : NULL;
    typedef void *(__fastcall *GetTplFn)(void *, void *);
    if (!vt)
        return NULL;
    return ((GetTplFn)vt[0x18u / 4u])(item, NULL);
}

static int citris_item_get_id(void *item)
{
    void *tpl = citris_item_get_template(item);
    return tpl ? *(const int *)((const BYTE *)tpl + 8) : -1;
}

static BYTE citris_item_is_stackable(void *item)
{
    void **vt = item ? *(void ***)item : NULL;
    typedef BYTE (__fastcall *IsTypeFn)(void *, void *, int);
    if (!vt)
        return 0;
    return ((IsTypeFn)vt[0x1Cu / 4u])(item, NULL, 1);
}

static DWORD citris_item_get_count(void *item)
{
    void **vt = item ? *(void ***)item : NULL;
    typedef DWORD (__fastcall *GetCountFn)(void *, void *);
    if (!vt)
        return 0;
    return ((GetCountFn)vt[0x34u / 4u])(item, NULL);
}

static BOOL citris_get_inv_slots(void *inv, int *outCap, void ***outSlots)
{
    int cap;
    void **slots;

    if (!inv || !outCap || !outSlots)
        return FALSE;

    cap = citris_read_encrypted_int((BYTE *)inv + 0x10);
    slots = *(void ***)((BYTE *)inv + 0x20);
    if (!slots || cap <= 0 || cap > 4096)
        return FALSE;

    *outCap = cap;
    *outSlots = slots;
    return TRUE;
}

/* 原版 MainInventory::GetItemCount (0x004862A0) 在遇到第一个匹配的可堆叠槽位后直接返回单格数量，
 * 导致炼金/附魔/控偶/设计图材料被拆成多格（或快捷栏留有零头）时提示材料不足。
 * 此处改写为遍历全部 0..cap-1 槽位累加总数量。 */
static int __fastcall hook_MainInventoryGetItemCount(void *self, void *edxUnused, int itemId)
{
    int cap = 0;
    void **slots = NULL;
    int i;
    unsigned long long total = 0;
    (void)edxUnused;

    if (!citris_get_inv_slots(self, &cap, &slots))
    {
        return g_origMainInventoryGetItemCount
            ? g_origMainInventoryGetItemCount(self, NULL, itemId)
            : 0;
    }

    for (i = 0; i < cap; ++i)
    {
        void *item = slots[i];
        if (!item)
            continue;
        if (citris_item_get_id(item) != itemId)
            continue;

        if (citris_item_is_stackable(item))
            total += (unsigned long long)citris_item_get_count(item);
        else
            total += 1ull;
    }

    if (total > 0x7FFFFFFFull)
        total = 0x7FFFFFFFull;
    return (int)total;
}

/* 强化/增幅/异界气息书选槽辅助：优先挑选同 ID 中堆叠数量最大的一格（数量相同时优先主背包页签 i >= 9），
 * 避免仅命中快捷栏 3..8 或前方零头格而触发单格数量不足误报。 */
static int __fastcall hook_FindBestStackSlot(void *self, void *edxUnused, int itemId)
{
    int cap = 0;
    void **slots = NULL;
    int i;
    int bestSlot = -1;
    DWORD bestCount = 0;
    (void)edxUnused;

    if (!citris_get_inv_slots(self, &cap, &slots))
        return -1;

    for (i = 0; i < cap; ++i)
    {
        void *item = slots[i];
        DWORD cnt;
        if (!item)
            continue;
        if (citris_item_get_id(item) != itemId)
            continue;

        if (!citris_item_is_stackable(item))
            return i;

        cnt = citris_item_get_count(item);
        if (bestSlot < 0 ||
            cnt > bestCount ||
            (cnt == bestCount && bestSlot < 9 && i >= 9))
        {
            bestSlot = i;
            bestCount = cnt;
        }
    }

    return bestSlot;
}

static BYTE check_upgrade_or_amplify_materials_cross_stack(
    void *self,
    BOOL isUpgrade,
    UpgradeCheckMaterialsFn origFn)
{
    void *mainInv;
    int cap = 0;
    void **slots = NULL;
    void *goldItem;
    void *equipItem;
    void *matItem;
    DWORD needGold;
    DWORD needMat;
    DWORD singleCount;
    int matId;
    int totalCount;

    if (!self)
        return origFn ? origFn(self, NULL) : 0;

    if (isUpgrade)
    {
        DWORD mode = *(const DWORD *)((const BYTE *)self + 0xD8);
        if (mode >= 2u && mode <= 5u)
            return origFn ? origFn(self, NULL) : 0;
    }

    mainInv = *(void *const *)0x0108C6F4u;
    if (!citris_get_inv_slots(mainInv, &cap, &slots))
        return origFn ? origFn(self, NULL) : 0;

    goldItem = slots[0];
    if (!goldItem)
        return origFn ? origFn(self, NULL) : 0;

    needGold = (DWORD)citris_read_encrypted_int((BYTE *)self + 0x180);
    if (citris_item_get_count(goldItem) < needGold)
        return origFn ? origFn(self, NULL) : 0;

    equipItem = *(void *const *)((const BYTE *)self + 0x11C);
    matItem   = *(void *const *)((const BYTE *)self + 0x120);
    if (!equipItem || !matItem)
        return origFn ? origFn(self, NULL) : 0;

    if (((MainInvFindSlotByPtrFn)0x00486430u)(mainInv, NULL, equipItem) < 0 ||
        ((MainInvFindSlotByPtrFn)0x00486430u)(mainInv, NULL, matItem) < 0)
    {
        return origFn ? origFn(self, NULL) : 0;
    }

    needMat = (DWORD)citris_read_encrypted_int((BYTE *)self + 0x178);
    singleCount = citris_item_get_count(matItem);
    if (singleCount >= needMat)
        return origFn ? origFn(self, NULL) : 0;

    matId = citris_item_get_id(matItem);
    if (matId <= 0)
        return origFn ? origFn(self, NULL) : 0;

    totalCount = hook_MainInventoryGetItemCount(mainInv, NULL, matId);
    if ((DWORD)totalCount >= needMat)
        return 1;

    return origFn ? origFn(self, NULL) : 0;
}

static BYTE __fastcall hook_CheckAmplifyMaterials(void *self, void *edxUnused)
{
    (void)edxUnused;
    return check_upgrade_or_amplify_materials_cross_stack(self, FALSE, g_origCheckAmplifyMaterials);
}

static BYTE __fastcall hook_CheckUpgradeMaterials(void *self, void *edxUnused)
{
    (void)edxUnused;
    return check_upgrade_or_amplify_materials_cross_stack(self, TRUE, g_origCheckUpgradeMaterials);
}

static BOOL patch_rel32_call(DWORD callVa, const BYTE *expectedBytes, void *targetFn)
{
    BYTE patch[5];
    if (memcmp((const void *)(DWORD_PTR)callVa, expectedBytes, 5u) != 0)
        return FALSE;

    patch[0] = 0xE8;
    *(LONG *)(patch + 1) = (LONG)((BYTE *)targetFn - ((BYTE *)(DWORD_PTR)callVa + 5));
    return patch_bytes(callVa, patch, sizeof(patch));
}

static void install_inventory_stack_count_and_upgrade_hooks(void)
{
    static const BYTE expectedGetItemCount[6]    = { 0x55, 0x8B, 0xEC, 0x83, 0xEC, 0x08 };
    static const BYTE expectedCheckAmplify[5]    = { 0xA1, 0xF4, 0xC6, 0x08, 0x01 };
    static const BYTE expectedCheckUpgrade[10]   = { 0x53, 0x56, 0x8B, 0xF1, 0x8B, 0x86, 0xD8, 0x00, 0x00, 0x00 };
    static const BYTE expectedCallAmplify[5]     = { 0xE8, 0x0C, 0x7E, 0xB0, 0xFF }; /* 0x0097E55F */
    static const BYTE expectedCallUpgrade[5]     = { 0xE8, 0x60, 0x78, 0xB0, 0xFF }; /* 0x0097EB0B */
    static const BYTE expectedCallPurify[5]      = { 0xE8, 0x77, 0xC0, 0xFF, 0xFF }; /* 0x0048A2F4 */
    static const BYTE expectedCallInvest[5]      = { 0xE8, 0x2C, 0xB9, 0xFF, 0xFF }; /* 0x0048AA3F */
    static const BYTE expectedCallReinvest[5]    = { 0xE8, 0xC1, 0xB7, 0xFF, 0xFF }; /* 0x0048ABAA */
    int patchedCalls = 0;

    if (memcmp((const void *)0x004862A0u, expectedGetItemCount, sizeof(expectedGetItemCount)) == 0)
    {
        if (install_inline_detour(0x004862A0u, 6u,
                                  (void *)hook_MainInventoryGetItemCount,
                                  (void **)&g_origMainInventoryGetItemCount))
        {
            write_log("MainInventory::GetItemCount multi-stack sum hook installed (0x004862A0)");
        }
    }

    if (patch_rel32_call(0x0097E55Fu, expectedCallAmplify, (void *)hook_FindBestStackSlot)) ++patchedCalls;
    if (patch_rel32_call(0x0097EB0Bu, expectedCallUpgrade, (void *)hook_FindBestStackSlot)) ++patchedCalls;
    if (patch_rel32_call(0x0048A2F4u, expectedCallPurify, (void *)hook_FindBestStackSlot))  ++patchedCalls;
    if (patch_rel32_call(0x0048AA3Fu, expectedCallInvest, (void *)hook_FindBestStackSlot))  ++patchedCalls;
    if (patch_rel32_call(0x0048ABAAu, expectedCallReinvest, (void *)hook_FindBestStackSlot)) ++patchedCalls;
    if (patchedCalls > 0)
        write_log("Best stack slot selector patched at %d call sites", patchedCalls);

    if (memcmp((const void *)0x0097DA50u, expectedCheckAmplify, sizeof(expectedCheckAmplify)) == 0)
    {
        if (install_inline_detour(0x0097DA50u, 5u,
                                  (void *)hook_CheckAmplifyMaterials,
                                  (void **)&g_origCheckAmplifyMaterials))
        {
            write_log("CheckAmplifyMaterials cross-stack hook installed (0x0097DA50)");
        }
    }

    if (memcmp((const void *)0x0097DBC0u, expectedCheckUpgrade, sizeof(expectedCheckUpgrade)) == 0)
    {
        if (install_inline_detour(0x0097DBC0u, 10u,
                                  (void *)hook_CheckUpgradeMaterials,
                                  (void **)&g_origCheckUpgradeMaterials))
        {
            write_log("CheckUpgradeMaterials cross-stack hook installed (0x0097DBC0)");
        }
    }
}

/* ============================================================================
 * 异界管理校将杜罗西商店（shopId=34）按转职精细过滤与 7 列整行规整排版补丁
 *
 * 根因：原版 itemshop/EquipmentShop18.shp 将全职业 1,032 件商品（12 药剂 + 130 套装 +
 *   890 散件）混在同一列表，且每组仅用单个 -1 分隔未按 7 列对齐，导致界面冗长且黑洞错位。
 * 修复：拦截 CItemShopWindow::SetShop (0x0097C140)，当 shopId == 34 时按当前角色职业与转职
 *   （0=未转职及圣职未开放第4转职时回退本基础职业全量）筛选并按「药剂->套装->武器->防具->
 *   首饰」固定顺序重排，每类末尾自动补 NULL 对齐 7 列整行并同步刷新滚动条范围。
 * ============================================================================ */

typedef void (__fastcall *ItemShopSetShopFn)(void *shopWnd, void *edxUnused, int shopId);
typedef void (__fastcall *ScrollBarSetMaxFn)(void *scrollBar, void *edxUnused, int maxScroll);
typedef void (__fastcall *ScrollBarSetPosFn)(void *scrollBar, void *edxUnused, int pos);

static ItemShopSetShopFn g_origItemShopWindowSetShop = NULL;
static int               g_lastDorothyFilterJob = -1;
static int               g_lastDorothyFilterGrow = -1;

static BOOL is_dorothy_known_item_id(int itemId)
{
    size_t lo = 0u;
    size_t hi = ARRAYSIZE(g_dorothyKnownIds);

    while (lo < hi)
    {
        size_t mid = lo + (hi - lo) / 2u;
        int cur = g_dorothyKnownIds[mid];
        if (cur == itemId)
            return TRUE;
        if (cur < itemId)
            lo = mid + 1u;
        else
            hi = mid;
    }
    return FALSE;
}

static BOOL query_local_player_job_and_grow(int *outJob, int *outGrow)
{
    void *player;
    void **playerVt;
    int job;
    int grow;

    if (!outJob || !outGrow)
        return FALSE;

    player = *(void **)0x010DC134u;
    if (!player)
        return FALSE;

    playerVt = *(void ***)player;
    if (!playerVt || !playerVt[0x370u / 4u])
        return FALSE;

    job = ((PlayerGetJobFn)playerVt[0x370u / 4u])(player, NULL);
    if (job < 0 || job > 5)
        return FALSE;

    grow = *(const int *)((const BYTE *)player + 0x2418u);
    if (grow < 0 || grow > 4)
        grow &= 0x0F;
    if (grow < 0 || grow > 4)
        grow = 0;

    *outJob = job;
    *outGrow = grow;
    return TRUE;
}

static void __fastcall hook_ItemShopWindowSetShop(void *self, void *edxUnused, int shopId)
{
    int job = -1;
    int grow = -1;
    int prevShopId;
    DWORD prevToken;
    DWORD curToken;
    BOOL origWouldSkip;
    void **vecBegin;
    void **vecEnd;
    void **vecCapPtr;
    size_t origCount;
    size_t vecCap;

    if (!g_origItemShopWindowSetShop)
        return;

    if (!self || shopId != 34 || !query_local_player_job_and_grow(&job, &grow))
    {
        g_origItemShopWindowSetShop(self, edxUnused, shopId);
        return;
    }

    prevShopId = *(const int *)((const BYTE *)self + 0xF8u);
    prevToken  = *(const DWORD *)((const BYTE *)self + 0xFCu);
    curToken   = *(const DWORD *)0x0108C654u;
    origWouldSkip = (prevShopId == shopId && prevToken == curToken);

    /* 若切角或转职后角色职业/转职发生变化，清缓存标记以强制原函数重建完整列表 */
    if (origWouldSkip &&
        (job != g_lastDorothyFilterJob || grow != g_lastDorothyFilterGrow || g_lastDorothyFilterJob < 0))
    {
        *(int *)((BYTE *)self + 0xF8u) = -1;
        origWouldSkip = FALSE;
    }

    g_origItemShopWindowSetShop(self, edxUnused, shopId);
    if (origWouldSkip)
        return;

    vecBegin  = *(void ***)((const BYTE *)self + 0x108u);
    vecEnd    = *(void ***)((const BYTE *)self + 0x10Cu);
    vecCapPtr = *(void ***)((const BYTE *)self + 0x110u);
    if (!vecBegin || !vecEnd || !vecCapPtr || vecEnd <= vecBegin || vecCapPtr < vecEnd)
        return;

    origCount = (size_t)(vecEnd - vecBegin);
    vecCap    = (size_t)(vecCapPtr - vecBegin);
    if (origCount > 1536u || vecCap == 0u)
        return;

    {
        typedef struct DorothyHashSlot
        {
            int itemId;
            void *itemPtr;
            unsigned char used;
            unsigned char emitted;
        } DorothyHashSlot;

        typedef struct DorothyOrigItem
        {
            int itemId;
            void *itemPtr;
        } DorothyOrigItem;

        enum { DOROTHY_HASH_CAP = 2048u };
        size_t hashBytes = (size_t)DOROTHY_HASH_CAP * sizeof(DorothyHashSlot);
        size_t origBytes = origCount * sizeof(DorothyOrigItem);
        size_t outBytes  = vecCap * sizeof(void *);
        BYTE *workBuf = (BYTE *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, hashBytes + origBytes + outBytes);
        DorothyHashSlot *hashTable;
        DorothyOrigItem *origList;
        void **outPtrs;
        size_t origValidCount = 0u;
        size_t i;
        int effJob;
        int effGrow;
        BOOL hasGrowItems = FALSE;
        size_t outCount = 0u;
        size_t emittedItems = 0u;
        int cat;

        if (!workBuf)
            return;

        hashTable = (DorothyHashSlot *)workBuf;
        origList  = (DorothyOrigItem *)(workBuf + hashBytes);
        outPtrs   = (void **)(workBuf + hashBytes + origBytes);

        for (i = 0u; i < origCount; ++i)
        {
            void *item = vecBegin[i];
            int itemId;
            unsigned int h;
            size_t probes;

            if (!item)
                continue;
            itemId = citris_item_get_id(item);
            if (itemId <= 0)
                continue;

            origList[origValidCount].itemId  = itemId;
            origList[origValidCount].itemPtr = item;
            ++origValidCount;

            h = ((unsigned int)itemId * 2654435761u) & (DOROTHY_HASH_CAP - 1u);
            for (probes = 0u; probes < DOROTHY_HASH_CAP; ++probes)
            {
                if (!hashTable[h].used)
                {
                    hashTable[h].itemId  = itemId;
                    hashTable[h].itemPtr = item;
                    hashTable[h].used    = 1u;
                    hashTable[h].emitted = 0u;
                    break;
                }
                h = (h + 1u) & (DOROTHY_HASH_CAP - 1u);
            }
        }

        effJob  = (job == 5) ? 2 : job;
        effGrow = (grow >= 1 && grow <= 4) ? grow : 0;
        if (effGrow != 0)
        {
            for (i = 0u; i < ARRAYSIZE(g_dorothyShopEntries); ++i)
            {
                if (g_dorothyShopEntries[i].job == (unsigned char)effJob &&
                    g_dorothyShopEntries[i].grow == (unsigned char)effGrow)
                {
                    hasGrowItems = TRUE;
                    break;
                }
            }
            if (!hasGrowItems)
                effGrow = 0;
        }

        for (cat = 0; cat <= 11; ++cat)
        {
            size_t catAdded = 0u;

            for (i = 0u; i < ARRAYSIZE(g_dorothyShopEntries); ++i)
            {
                const CitrisDorothyShopEntry *e = &g_dorothyShopEntries[i];
                unsigned int h;
                size_t probes;

                if (e->cat != (unsigned char)cat)
                    continue;
                if (e->job != 0xFFu &&
                    (e->job != (unsigned char)effJob || (effGrow != 0 && e->grow != (unsigned char)effGrow)))
                {
                    continue;
                }

                h = ((unsigned int)e->itemId * 2654435761u) & (DOROTHY_HASH_CAP - 1u);
                for (probes = 0u; probes < DOROTHY_HASH_CAP; ++probes)
                {
                    if (!hashTable[h].used)
                        break;
                    if (hashTable[h].itemId == e->itemId && !hashTable[h].emitted)
                    {
                        if (outCount < vecCap)
                        {
                            outPtrs[outCount++] = hashTable[h].itemPtr;
                            hashTable[h].emitted = 1u;
                            ++catAdded;
                            ++emittedItems;
                        }
                        break;
                    }
                    h = (h + 1u) & (DOROTHY_HASH_CAP - 1u);
                }
            }

            /* 每类商品按 7 列整行对齐，不足一行的尾部用 NULL 空槽填充 */
            if (catAdded > 0u)
            {
                while ((outCount % 7u) != 0u && outCount < vecCap)
                    outPtrs[outCount++] = NULL;
            }
        }

        /* 保留自定义 PVF 可能追加到杜罗西商店的其他非已知 ID 商品 */
        {
            size_t customAdded = 0u;
            for (i = 0u; i < origValidCount; ++i)
            {
                if (!is_dorothy_known_item_id(origList[i].itemId) && outCount < vecCap)
                {
                    outPtrs[outCount++] = origList[i].itemPtr;
                    ++customAdded;
                    ++emittedItems;
                }
            }
            if (customAdded > 0u)
            {
                while ((outCount % 7u) != 0u && outCount < vecCap)
                    outPtrs[outCount++] = NULL;
            }
        }

        if (emittedItems > 0u && outCount > 0u && outCount <= vecCap)
        {
            void *scrollBar = *(void **)((const BYTE *)self + 0xE0u);
            int shopType = *(const int *)((const BYTE *)self + 0xB8u);
            int visibleRows = (shopType != 2) ? 7 : 3;
            int totalRows = (int)(((outCount - 1u) / 7u) + 1u);
            int maxScroll = (totalRows > visibleRows) ? (totalRows - visibleRows) : 0;

            memcpy(vecBegin, outPtrs, outCount * sizeof(void *));
            *(void ***)((BYTE *)self + 0x10Cu) = vecBegin + outCount;

            if (scrollBar)
            {
                void **sbVt = *(void ***)scrollBar;
                if (sbVt && sbVt[0x28u / 4u])
                    ((ScrollBarSetMaxFn)sbVt[0x28u / 4u])(scrollBar, NULL, maxScroll);
                ((ScrollBarSetPosFn)0x00BBA740u)(scrollBar, NULL, 0);
            }

            if (g_lastDorothyFilterJob != job || g_lastDorothyFilterGrow != grow)
            {
                g_lastDorothyFilterJob = job;
                g_lastDorothyFilterGrow = grow;
                write_log("Dorothy shop (34) filtered & aligned: job=%d grow=%d (eff=%d/%d) %u -> %u slots (%u rows, %u items)",
                          job, grow, effJob, effGrow,
                          (unsigned)origCount, (unsigned)outCount, (unsigned)(outCount / 7u), (unsigned)emittedItems);
            }
        }

        HeapFree(GetProcessHeap(), 0, workBuf);
    }
}

static void install_dorothy_shop_filter_hook(void)
{
    static const BYTE expectedSetShop[10] = {
        0x55, 0x8B, 0xEC, 0x6A, 0xFF, 0x68, 0x67, 0xE4, 0xCD, 0x00
    };

    if (memcmp((const void *)0x0097C140u, expectedSetShop, sizeof(expectedSetShop)) == 0 &&
        install_inline_detour(0x0097C140u, 5u,
                              (void *)hook_ItemShopWindowSetShop,
                              (void **)&g_origItemShopWindowSetShop))
    {
        write_log("Dorothy shop (34) job/grow filter hook installed (0x0097C140, %u entries)",
                  (unsigned)ARRAYSIZE(g_dorothyShopEntries));
    }
}

/* ============================================================================
 * 远古装扮合成器 (#40001000) 客户端适配：
 *   1. CStackableEtc::OnUse (0x0058B7B0) 仅硬编码放行 itemId == 21，拦截 40001000
 *      执行城镇/交易状态及女神枪手职业检查后，打开装扮合成窗口 (winId = 0x14)。
 *   2. CNRDCompoundAvatarWindow::OnOpen (0x009F2B70) 按 toolItemId 在普通合成表
 *      (etc/CompoundAvatar.etc) 与远古合成表 (etc/ancient_compound_avatar/40001000.etc)
 *      之间隔离切换全局表 (0x01161070) 与下拉缓存 (0x0116106C)。
 *   3. CompoundAvatarJobVec::GetByGrade (0x008B3910) 在远古合成器模式下将客户端
 *      硬编码查询的 grade=1 重定向至 40001000_*.etc 配置的 grade=2 高级装扮池。
 * ============================================================================ */

typedef void   (__fastcall *StackableEtcUseFn)(void *self, void *edx, int a1, int a2, int a3);
typedef BYTE   (__fastcall *CompoundAvatarWindowOpenFn)(void *self, void *edx, void *arg1, DWORD toolItemId);
typedef void * (__fastcall *CompoundAvatarGetByGradeFn)(void *self, void *edx, int gradeIndex);
typedef int    (__fastcall *ReadEncIntFn)(void *encInt, void *edx);
typedef void * (__fastcall *GetCharInfoByIdxFn)(void *charMgr, void *edx, int idx);
typedef void * (__fastcall *UiOpenWindowFn)(void *uiMgr, void *edx, int winId, void *arg1, DWORD arg2);
typedef const wchar_t * (__cdecl *GetDnfStringFn)(int strId);
typedef void   (__fastcall *ChatAddMsgFn)(void *chatWin, void *edx, const wchar_t *msg, DWORD color, int type, int a4, int a5);
typedef void   (__cdecl *PlaySoundByNameFn)(const wchar_t *name, int a2, int a3, int a4);
typedef void * (__cdecl *DnfNewArrayFn)(size_t bytes);
typedef void * (__cdecl *DnfAllocObjFn)(size_t bytes);
typedef void * (__fastcall *UsableStackableCtorFn)(void *self, void *edx, DWORD itemId);
typedef void   (__stdcall *EhVecCtorFn)(void *ptr, size_t elemSize, int count, void *ctor, void *dtor);
typedef int    (__cdecl *LoadCompoundAvatarTableFn)(const wchar_t *dir, const wchar_t *file, void *tableOut);

static StackableEtcUseFn          g_origStackableEtcUse = NULL;
static CompoundAvatarWindowOpenFn g_origCompoundAvatarWindowOpen = NULL;
static CompoundAvatarGetByGradeFn g_origCompoundAvatarGetByGrade = NULL;

static void *g_normalCompoundTable = NULL;
static void *g_normalCompoundCache = NULL;
static void *g_ancientCompoundTable = NULL;
static void *g_ancientCompoundCache = NULL;
static BOOL  g_ancientCompoundLoadFailed = FALSE;
static BOOL  g_ancientCompoundMode = FALSE;

static void __fastcall hook_StackableEtcUse(void *self, void *edx, int a1, int a2, int a3)
{
    DWORD itemId;
    void *gameStateMgr;
    void *uiMgr;
    void *chatWin;
    void *charMgr;
    void *charInfo;
    const wchar_t *msg;

    if (!self)
    {
        if (g_origStackableEtcUse)
            g_origStackableEtcUse(self, edx, a1, a2, a3);
        return;
    }

    itemId = *(const DWORD *)((const BYTE *)self + 0x10);
    if (itemId != 40001000u)
    {
        if (g_origStackableEtcUse)
            g_origStackableEtcUse(self, edx, a1, a2, a3);
        return;
    }

    *(DWORD *)0x010DD0DCu = 40001000u;

    uiMgr = *(void *const *)0x0108C6F0u;
    gameStateMgr = *(void *const *)0x0108BDD8u;
    if (gameStateMgr && ((ReadEncIntFn)0x00402180u)((BYTE *)gameStateMgr + 0x18, NULL) != 1)
    {
        chatWin = uiMgr ? *(void **)((BYTE *)uiMgr + 0x50) : NULL;
        if (chatWin)
        {
            msg = ((GetDnfStringFn)0x00B2EB90u)(0x4B1);
            ((ChatAddMsgFn)0x00A5BD20u)(chatWin, NULL, msg, 0xFF9BC8E6u, 0x10, 0, 0);
        }
        ((PlaySoundByNameFn)0x004498C0u)((const wchar_t *)0x00D35BFCu, -1, 0, 0);
        return;
    }

    if (!uiMgr)
        return;

    if (*(const DWORD *)((const BYTE *)uiMgr + 0xD0) == 0xAu)
    {
        chatWin = *(void **)((BYTE *)uiMgr + 0x50);
        if (chatWin)
        {
            msg = ((GetDnfStringFn)0x00B2EB90u)(0x7D0);
            ((ChatAddMsgFn)0x00A5BD20u)(chatWin, NULL, msg, 0xFF9BC8E6u, 0x1C, 0, 0);
        }
        ((PlaySoundByNameFn)0x004498C0u)((const wchar_t *)0x00D35BFCu, -1, 0, 0);
        return;
    }

    charMgr = *(void *const *)0x0108C6BCu;
    charInfo = NULL;
    if (charMgr)
    {
        charInfo = *(void **)((BYTE *)charMgr + 0x2C);
        if (!charInfo)
            charInfo = ((GetCharInfoByIdxFn)0x0056E250u)(
                charMgr, NULL, ((ReadEncIntFn)0x00402180u)((void *)0x010DC180u, NULL));
    }

    if (charInfo && *(const DWORD *)((const BYTE *)charInfo + 0x14) == 5u)
    {
        chatWin = *(void **)((BYTE *)uiMgr + 0x50);
        if (chatWin)
        {
            const wchar_t *kAtGunnerDeniedZhCn = L"\u5973\u795E\u67AA\u624B\u65E0\u6CD5\u4F7F\u7528\u8FDC\u53E4\u88C5\u626E\u5408\u6210\u5668\u3002";
            const wchar_t *kAtGunnerDeniedZhTw = L"\u5973\u795E\u69CD\u624B\u7121\u6CD5\u4F7F\u7528\u9060\u53E4\u88DD\u626E\u5408\u6210\u5668\u3002";
            const wchar_t *kAtGunnerDeniedEn   = L"Female Gunner cannot use Ancient Bind Cube.";
            const wchar_t *kAtGunnerDeniedKo   = L"\uC5EC\uC131 \uAC70\uB108\uB294 \uACE0\uB300 \uBC14\uC778\uB4DC \uD050\uBE0C\uB97C \uC0AC\uC6A9\uD560 \uC218 \uC5C6\uC2B5\uB2C8\uB2E4.";
            const wchar_t *kAtGunnerDeniedJa   = L"\u5973\u30AC\u30F3\u30CA\u30FC\u306F\u53E4\u4EE3\u306E\u30D0\u30A4\u30F3\u30C9\u30AD\u30E5\u30FC\u30D6\u3092\u4F7F\u7528\u3067\u304D\u307E\u305B\u3093\u3002";

            msg = kAtGunnerDeniedZhCn;
            if (g_lang == 0) msg = kAtGunnerDeniedEn;
            else if (g_lang == 1) msg = kAtGunnerDeniedKo;
            else if (g_lang == 2) msg = kAtGunnerDeniedZhTw;
            else if (g_lang == 4) msg = kAtGunnerDeniedJa;
            ((ChatAddMsgFn)0x00A5BD20u)(chatWin, NULL, msg, 0xFF9BC8E6u, 0x10, 0, 0);
        }
        ((PlaySoundByNameFn)0x004498C0u)((const wchar_t *)0x00D35BFCu, -1, 0, 0);
        return;
    }

    ((UiOpenWindowFn)0x00951100u)(uiMgr, NULL, 0x14, self, 40001000u);
}

static BYTE __fastcall hook_CompoundAvatarWindowOpen(void *self, void *edx, void *arg1, DWORD toolItemId)
{
    void *curTable;
    void *buf;
    void *table;
    int rc;

    curTable = *(void *const *)0x01161070u;
    if (!g_normalCompoundTable && curTable)
        g_normalCompoundTable = curTable;

    if (g_ancientCompoundMode)
        g_ancientCompoundCache = *(void *const *)0x0116106Cu;
    else
        g_normalCompoundCache = *(void *const *)0x0116106Cu;

    if (toolItemId == 40001000u)
    {
        if (!g_ancientCompoundTable && !g_ancientCompoundLoadFailed)
        {
            buf = ((DnfNewArrayFn)0x00C487F8u)(0x64u);
            if (!buf)
            {
                g_ancientCompoundLoadFailed = TRUE;
                write_log("ERROR: failed to allocate ancient compound avatar table");
                return 0;
            }
            *(DWORD *)buf = 6u;
            table = (BYTE *)buf + 4;
            ((EhVecCtorFn)0x00C5B4EBu)(table, 0x10u, 6, (void *)0x00587160u, (void *)0x009F4140u);
            rc = ((LoadCompoundAvatarTableFn)0x008BDED0u)(
                L"etc/ancient_compound_avatar/", L"40001000.etc", table);
            if (rc == 0)
            {
                g_ancientCompoundTable = table;
                write_log("Ancient bind cube table loaded (etc/ancient_compound_avatar/40001000.etc)");
            }
            else
            {
                g_ancientCompoundLoadFailed = TRUE;
                write_log("ERROR: failed to load etc/ancient_compound_avatar/40001000.etc (line %d)", rc);
                return 0;
            }
        }

        if (g_ancientCompoundTable)
        {
            *(void **)0x01161070u = g_ancientCompoundTable;
            *(void **)0x0116106Cu = g_ancientCompoundCache;
            g_ancientCompoundMode = TRUE;
        }
    }
    else
    {
        if (g_normalCompoundTable)
            *(void **)0x01161070u = g_normalCompoundTable;
        *(void **)0x0116106Cu = g_normalCompoundCache;
        g_ancientCompoundMode = FALSE;
    }

    if (self)
        *(DWORD *)((BYTE *)self + 0xF4) = 0xFFFFFFFFu;

    return g_origCompoundAvatarWindowOpen
        ? g_origCompoundAvatarWindowOpen(self, edx, arg1, toolItemId)
        : 0;
}

static void * __fastcall hook_CompoundAvatarGetByGrade(void *self, void *edx, int gradeIndex)
{
    int effectiveGrade;

    effectiveGrade = gradeIndex;
    if (g_ancientCompoundMode &&
        gradeIndex == 1 &&
        g_ancientCompoundTable &&
        (const BYTE *)self >= (const BYTE *)g_ancientCompoundTable &&
        (const BYTE *)self < (const BYTE *)g_ancientCompoundTable + 6 * 0x10)
    {
        effectiveGrade = 2;
    }

    return g_origCompoundAvatarGetByGrade
        ? g_origCompoundAvatarGetByGrade(self, edx, effectiveGrade)
        : NULL;
}

static void * __cdecl create_ancient_bind_cube_item(DWORD itemId)
{
    void *obj;

    obj = ((DnfAllocObjFn)0x00401E80u)(0x214u);
    if (!obj)
        return NULL;
    return ((UsableStackableCtorFn)0x00594F80u)(obj, NULL, itemId);
}

static __declspec(naked) void thunk_CreateSpecialStackable(void)
{
    __asm {
        cmp ebx, 40001000
        je create_ancient
        mov eax, 0x005956A0
        jmp eax
    create_ancient:
        push ecx
        push edx
        push ebx
        call create_ancient_bind_cube_item
        add esp, 4
        pop edx
        pop ecx
        ret
    }
}

static void install_ancient_bind_cube_hooks(void)
{
    static const BYTE expectedCallCreateSpecial[5] = { 0xE8, 0xEF, 0x77, 0xFF, 0xFF }; /* 0x0059DEAC -> 0x005956A0 */
    static const BYTE expectedStackableUse[7]      = { 0x56, 0x57, 0x8B, 0xF9, 0x8B, 0x47, 0x10 };
    static const BYTE expectedCompoundOpen[8]      = { 0x55, 0x8B, 0xEC, 0xA1, 0xBC, 0xC6, 0x08, 0x01 };
    static const BYTE expectedGetByGrade[7]        = { 0x55, 0x8B, 0xEC, 0x57, 0x8B, 0x7D, 0x08 };

    if (patch_rel32_call(0x0059DEACu, expectedCallCreateSpecial, (void *)thunk_CreateSpecialStackable))
        write_log("Ancient bind cube item factory hook installed (0x0059DEAC)");

    if (memcmp((const void *)0x0058B7B0u, expectedStackableUse, sizeof(expectedStackableUse)) == 0 &&
        install_inline_detour(0x0058B7B0u, 7u,
                              (void *)hook_StackableEtcUse,
                              (void **)&g_origStackableEtcUse))
    {
        write_log("Ancient bind cube StackableEtc::OnUse hook installed (0x0058B7B0)");
    }

    if (memcmp((const void *)0x009F2B70u, expectedCompoundOpen, sizeof(expectedCompoundOpen)) == 0 &&
        install_inline_detour(0x009F2B70u, 8u,
                              (void *)hook_CompoundAvatarWindowOpen,
                              (void **)&g_origCompoundAvatarWindowOpen))
    {
        write_log("Ancient bind cube CompoundAvatarWindow::OnOpen hook installed (0x009F2B70)");
    }

    if (memcmp((const void *)0x008B3910u, expectedGetByGrade, sizeof(expectedGetByGrade)) == 0 &&
        install_inline_detour(0x008B3910u, 7u,
                              (void *)hook_CompoundAvatarGetByGrade,
                              (void **)&g_origCompoundAvatarGetByGrade))
    {
        write_log("Ancient bind cube CompoundAvatar::GetByGrade hook installed (0x008B3910)");
    }
}

/* ============================================================================
 * 按钮超宽文本居中溢出修复（CNRDButton::Draw 12 处 shr -> sar）
 * 与社交界面硬编码英文贴图多语种实时重绘（师徒表头 #355 / 名称标签 #157）
 *
 * 根因 1：原版 CNRDButton::Draw (0x00B909B0..0x00B90E36) 在计算按钮文字居中偏移
 *   (buttonWidth - textWidth) / 2 与 (buttonHeight - textHeight) / 2 时误用无符号逻辑右移
 *   shr ecx/edx, 1 (D1 E9 / D1 EA)。一旦翻译文案略宽于按钮（如 56px 按钮上 5~6 个汉字），
 *   差值为负数，经无符号右移立刻溢出为 +21.47 亿像素，导致按钮文字画到屏幕外而完全空白。
 *   将全部 12 处 shr 改为有符号算术右移 sar (D1 F9 / D1 FA) 即可根治全游戏同类按钮空白问题。
 *
 * 根因 2：师徒列表顶栏“Level / Name / Status / Alliance”与添加好友/师徒弹窗“Name:”
 *   并非读取 dnf.str，而是直接硬画在官方贴图 sprite/interface/community.img 的 #355 与 #157 帧上。
 *   在不修改原版 NPK 与 DNF.exe 的前提下，非英文模式下于 0x009E19B1 / 0x009E212C / 0x009E3A4C
 *   拦截 DrawSprite 调用，利用原生子矩形绘制 Surface::DrawSpriteRect (0x00BCBBB0) 保留原始半透明
 *   底条与输入框外框，再通过原生字体引擎 (0x00BCA890) 居中叠加对应语种描边文字；英文模式保持原版。
 * ============================================================================ */

typedef void (__fastcall *DnfSurfaceDrawSpriteFn)(void *surface, void *edxUnused, int x, int y, void *sprite);
typedef void (__fastcall *DnfSurfaceDrawSpriteRectFn)(void *surface, void *edxUnused,
                                                      const RECT *dstRect, const RECT *srcRect, void *sprite);

static void install_button_text_centering_patch(void)
{
    static const struct
    {
        DWORD va;
        BYTE  prev2[2];
        BYTE  expected[2];
        BYTE  patched[2];
    } kShrSites[12] = {
        { 0x00B90A87u, { 0x2B, 0xC8 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90A96u, { 0xCB, 0x50 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90AE7u, { 0x2B, 0xC8 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90AF6u, { 0xCB, 0x50 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90BCFu, { 0x2B, 0xC8 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90BDEu, { 0xCB, 0x50 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90CCFu, { 0x2B, 0xC8 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90CDEu, { 0xCB, 0x50 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90DB3u, { 0x2B, 0xC8 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90DC2u, { 0xCB, 0x50 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90E16u, { 0x46, 0x18 }, { 0xD1, 0xE9 }, { 0xD1, 0xF9 } },
        { 0x00B90E20u, { 0xD3, 0x51 }, { 0xD1, 0xEA }, { 0xD1, 0xFA } }
    };
    int patched = 0;
    size_t i;

    for (i = 0; i < ARRAYSIZE(kShrSites); ++i)
    {
        const BYTE *p = (const BYTE *)(DWORD_PTR)(kShrSites[i].va - 2u);
        if (memcmp(p, kShrSites[i].prev2, 2u) == 0 &&
            memcmp(p + 2u, kShrSites[i].expected, 2u) == 0 &&
            patch_bytes(kShrSites[i].va, kShrSites[i].patched, 2u))
        {
            ++patched;
        }
    }

    write_log("Button text signed centering patch applied (%d/12 shr->sar in CNRDButton::Draw)", patched);
}

static void *get_ui_label_font(void)
{
    void *font = *(void **)0x01087284u;
    if (!font)
        font = *(void **)0x0128D398u;
    return font;
}

static void __fastcall hook_DrawMentorHeaderSprite(void *surface, void *edxUnused, int x, int y, void *sprite)
{
    void *font;
    void *fontSurface;
    void **fvt;
    RECT dstRect;
    RECT srcRect;
    int lineH;
    int drawY;
    int i;
    static const int kColCenters[4] = { 71, 121, 168, 210 };
    static const wchar_t *const kColsZhCn[4] = {
        L"\u7B49\u7EA7",             /* 等级 */
        L"\u89D2\u8272\u540D",       /* 角色名 */
        L"\u72B6\u6001",             /* 状态 */
        L"\u4EB2\u5BC6\u5EA6"        /* 亲密度 */
    };
    static const wchar_t *const kColsZhTw[4] = {
        L"\u7B49\u7D1A",             /* 等級 */
        L"\u89D2\u8272\u540D",       /* 角色名 */
        L"\u72C0\u614B",             /* 狀態 */
        L"\u89AA\u5BC6\u5EA6"        /* 親密度 */
    };
    static const wchar_t *const kColsJa[4] = {
        L"\u30EC\u30D9\u30EB",       /* レベル */
        L"\u540D\u524D",             /* 名前 */
        L"\u72B6\u614B",             /* 状態 */
        L"\u89AA\u5BC6\u5EA6"        /* 親密度 */
    };
    static const wchar_t *const kColsKo[4] = {
        L"\uB808\uBCA8",             /* 레벨 */
        L"\uC774\uB984",             /* 이름 */
        L"\uC0C1\uD0DC",             /* 상태 */
        L"\uCE5C\uBC00\uB3C4"        /* 친밀도 */
    };
    const wchar_t *const *cols = kColsZhCn;
    (void)edxUnused;

    if (g_lang == 0 || !surface || !sprite)
    {
        ((DnfSurfaceDrawSpriteFn)0x00BCBAF0u)(surface, NULL, x, y, sprite);
        return;
    }

    font = get_ui_label_font();
    fontSurface = *(void **)0x0128D388u;
    if (!fontSurface)
        fontSurface = surface;
    fvt = font ? *(void ***)font : NULL;
    if (!font || !fvt || !fontSurface)
    {
        ((DnfSurfaceDrawSpriteFn)0x00BCBAF0u)(surface, NULL, x, y, sprite);
        return;
    }

    if (g_lang == 2) cols = kColsZhTw;
    else if (g_lang == 4) cols = kColsJa;
    else if (g_lang == 1) cols = kColsKo;

    /* 复用 #355 左侧 x=2..56 纯 0x80000000 半透明暗底条纹拉伸铺满 236x22 区域，保留原汁原味底栏 */
    dstRect.left   = x;
    dstRect.top    = y;
    dstRect.right  = x + 236;
    dstRect.bottom = y + 22;
    srcRect.left   = 2;
    srcRect.top    = 0;
    srcRect.right  = 56;
    srcRect.bottom = 22;
    ((DnfSurfaceDrawSpriteRectFn)0x00BCBBB0u)(surface, NULL, &dstRect, &srcRect, sprite);

    lineH = ((DnfFontGetHeightFn)fvt[0x18u / 4u])(font, NULL);
    if (lineH < 10 || lineH > 20)
        lineH = 12;
    drawY = y + (22 - lineH) / 2;

    for (i = 0; i < 4; ++i)
    {
        int w = ((DnfFontGetWidthFn)fvt[0x24u / 4u])(font, NULL, cols[i], -1);
        int drawX = x + kColCenters[i] - (w / 2);
        ((DnfFontDrawTextFn)0x00BCA890u)(font, NULL, fontSurface, drawX, drawY, 0xFFD5C8B7u, 1, cols[i]);
    }
}

static void __fastcall hook_DrawCommunityNameInputSprite(void *surface, void *edxUnused, int x, int y, void *sprite)
{
    void *font;
    void *fontSurface;
    void **fvt;
    RECT dstRect;
    RECT srcRect;
    int lineH;
    int textW;
    int drawX;
    int drawY;
    const wchar_t *labelW = L"\u540D\u79F0:"; /* 名称: */
    (void)edxUnused;

    if (g_lang == 0 || !surface || !sprite)
    {
        ((DnfSurfaceDrawSpriteFn)0x00BCBAF0u)(surface, NULL, x, y, sprite);
        return;
    }

    font = get_ui_label_font();
    fontSurface = *(void **)0x0128D388u;
    if (!fontSurface)
        fontSurface = surface;
    fvt = font ? *(void ***)font : NULL;
    if (!font || !fvt || !fontSurface)
    {
        ((DnfSurfaceDrawSpriteFn)0x00BCBAF0u)(surface, NULL, x, y, sprite);
        return;
    }

    if (g_lang == 2) labelW = L"\u540D\u7A31:";       /* 名稱: */
    else if (g_lang == 4) labelW = L"\u540D\u524D:";  /* 名前: */
    else if (g_lang == 1) labelW = L"\uC774\uB984:";  /* 이름: */

    /* 1:1 绘制 #157 右侧 x=33..155 原始输入框底图，仅替换左侧 x=0..32 英文 "Name:" 像素 */
    dstRect.left   = x + 33;
    dstRect.top    = y;
    dstRect.right  = x + 155;
    dstRect.bottom = y + 18;
    srcRect.left   = 33;
    srcRect.top    = 0;
    srcRect.right  = 155;
    srcRect.bottom = 18;
    ((DnfSurfaceDrawSpriteRectFn)0x00BCBBB0u)(surface, NULL, &dstRect, &srcRect, sprite);

    lineH = ((DnfFontGetHeightFn)fvt[0x18u / 4u])(font, NULL);
    if (lineH < 10 || lineH > 18)
        lineH = 12;
    textW = ((DnfFontGetWidthFn)fvt[0x24u / 4u])(font, NULL, labelW, -1);
    drawX = x + 31 - textW;
    if (drawX < x - 2)
        drawX = x - 2;
    drawY = y + (18 - lineH) / 2;
    ((DnfFontDrawTextFn)0x00BCA890u)(font, NULL, fontSurface, drawX, drawY, 0xFFE8D598u, 1, labelW);
}

static void install_community_sprite_i18n_hooks(void)
{
    static const BYTE expectedMentorHeader[36] = {
        0x8B, 0x8E, 0xD0, 0x00, 0x00, 0x00, /* 009E1992: mov ecx, [esi+0xD0] */
        0x68, 0x63, 0x01, 0x00, 0x00,       /* 009E1998: push 0x163 (frame #355) */
        0xE8, 0x3E, 0xAD, 0x1C, 0x00,       /* 009E199D: call 0x00BAC6E0 */
        0x8B, 0x0D, 0x24, 0xA5, 0x16, 0x01, /* 009E19A2: mov ecx, [0x0116A524] */
        0x50,                               /* 009E19A8: push eax */
        0x8D, 0x57, 0x28,                   /* 009E19A9: lea edx, [edi+0x28] */
        0x52,                               /* 009E19AC: push edx */
        0x8D, 0x43, 0x02,                   /* 009E19AD: lea eax, [ebx+2] */
        0x50,                               /* 009E19B0: push eax */
        0xE8, 0x3A, 0xA1, 0x1E, 0x00        /* 009E19B1: call 0x00BCBAF0 */
    };
    static const BYTE expectedFriendNameInput[30] = {
        0x68, 0x9D, 0x00, 0x00, 0x00,       /* 009E2113: push 0x9D (frame #157) */
        0xE8, 0xC3, 0xA5, 0x1C, 0x00,       /* 009E2118: call 0x00BAC6E0 */
        0x8B, 0x0D, 0x24, 0xA5, 0x16, 0x01, /* 009E211D: mov ecx, [0x0116A524] */
        0x50,                               /* 009E2123: push eax */
        0x83, 0xC7, 0x15,                   /* 009E2124: add edi, 0x15 */
        0x57,                               /* 009E2127: push edi */
        0x83, 0xC3, 0x05,                   /* 009E2128: add ebx, 5 */
        0x53,                               /* 009E212B: push ebx */
        0xE8, 0xBF, 0x99, 0x1E, 0x00        /* 009E212C: call 0x00BCBAF0 */
    };
    static const BYTE expectedMentorNameInput[30] = {
        0x68, 0x9D, 0x00, 0x00, 0x00,       /* 009E3A33: push 0x9D (frame #157) */
        0xE8, 0xA3, 0x8C, 0x1C, 0x00,       /* 009E3A38: call 0x00BAC6E0 */
        0x8B, 0x0D, 0x24, 0xA5, 0x16, 0x01, /* 009E3A3D: mov ecx, [0x0116A524] */
        0x50,                               /* 009E3A43: push eax */
        0x83, 0xC7, 0x15,                   /* 009E3A44: add edi, 0x15 */
        0x57,                               /* 009E3A47: push edi */
        0x83, 0xC3, 0x08,                   /* 009E3A48: add ebx, 8 */
        0x53,                               /* 009E3A4B: push ebx */
        0xE8, 0x9F, 0x80, 0x1E, 0x00        /* 009E3A4C: call 0x00BCBAF0 */
    };
    int patched = 0;

    if (g_lang == 0)
        return;

    if (memcmp((const void *)0x009E1992u, expectedMentorHeader, sizeof(expectedMentorHeader)) == 0 &&
        patch_rel32_call(0x009E19B1u, expectedMentorHeader + 31u, (void *)hook_DrawMentorHeaderSprite))
    {
        ++patched;
    }

    if (memcmp((const void *)0x009E2113u, expectedFriendNameInput, sizeof(expectedFriendNameInput)) == 0 &&
        patch_rel32_call(0x009E212Cu, expectedFriendNameInput + 25u, (void *)hook_DrawCommunityNameInputSprite))
    {
        ++patched;
    }

    if (memcmp((const void *)0x009E3A33u, expectedMentorNameInput, sizeof(expectedMentorNameInput)) == 0 &&
        patch_rel32_call(0x009E3A4Cu, expectedMentorNameInput + 25u, (void *)hook_DrawCommunityNameInputSprite))
    {
        ++patched;
    }

    write_log("Community English sprite i18n hooks installed (%d/3, lang=%d)", patched, g_lang);
}

/* ============================================================================
 * 遗忘之契约技能学习窗合并通用技能补丁（0x00A505C6）
 *
 * 原版逻辑：点击底部 HUD“遗忘之契约”图标时，0x00A5057A..0x00A505D4 仅按当前角色职业
 * 获取本职业导师 NPC（G.S.D / 风振 / 凯丽 / 莎兰 / 歌兰蒂斯），调用 CNRDSkillBuyWindow::SetNpc
 * (0x0098B970) 打开技能学习窗；由于原版 PVF 中 5 位职业导师的 [skill] 段均不含 [common] 通用技能
 * （13 个通用技能仅配置在赛丽亚 seria.npc #2），导致打开后“通用”页签为空，仍须切去赛丽亚学习。
 *
 * 优化方案：仅在遗忘之契约快捷入口 0x00A505C6 处拦截 SetNpc 调用，先执行原版 SetNpc(trainerNpc)，
 * 再读取赛丽亚 (#2) 对应职业槽位的 [common] 技能列表，去重合并至持久静态向量 g_letheMergedSkillVec
 * 并重调 CNRDSkillBuyWindow::LoadSkillList (0x0098B4B0)。持久向量保证学技能/初始化技能时
 * 0x0040FCE0 刷新 [this+0x16C] 始终有效；普通找各职业导师或赛丽亚对话仍 100% 保持原版清单。
 * ============================================================================ */

typedef void  (__fastcall *SkillBuySetNpcFn)(void *skillBuyWnd, void *edxUnused, void *npcInfo);
typedef void  (__fastcall *SkillBuyLoadListFn)(void *skillBuyWnd, void *edxUnused, const Msvc80VecInt *skillList);
typedef void *(__cdecl *GetNpcInfoByIdFn)(int npcId);

static int          g_letheMergedSkillIds[512];
static Msvc80VecInt g_letheMergedSkillVec = { NULL, NULL, NULL, NULL };
static int          g_lastLoggedLetheMergeJob = -1;

static void __fastcall hook_LetheOpenSkillBuySetNpc(void *skillBuyWnd, void *edxUnused, void *trainerNpc)
{
    BYTE *charMgr;
    BYTE *jobInfo;
    int job;
    void *seriaNpc;
    const Msvc80VecInt *trainerVec;
    const Msvc80VecInt *seriaVec;
    size_t trainerCount = 0u;
    size_t seriaCount = 0u;
    size_t outCount = 0u;
    size_t addedCommon = 0u;
    size_t i;
    (void)edxUnused;

    /* 先执行原版 SetNpc，初始化 m_npcId、m_shopMode 与职业导师原生技能列表 */
    ((SkillBuySetNpcFn)0x0098B970u)(skillBuyWnd, NULL, trainerNpc);
    if (!skillBuyWnd || !trainerNpc)
        return;

    charMgr = *(BYTE **)0x0108C6BCu;
    if (!charMgr)
        return;
    jobInfo = *(BYTE **)(charMgr + 0x2Cu);
    if (!jobInfo)
        return;
    job = *(const int *)(jobInfo + 0x14u);
    if (job < 0 || job >= 6)
        return;

    /* 加载赛丽亚 (npcId = 2) 信息，读取其对应职业槽位的 [common] 通用技能列表 */
    seriaNpc = ((GetNpcInfoByIdFn)0x00560590u)(2);
    if (!seriaNpc)
        return;

    trainerVec = (const Msvc80VecInt *)((const BYTE *)trainerNpc + 0x108u + (size_t)job * 0x10u);
    seriaVec   = (const Msvc80VecInt *)((const BYTE *)seriaNpc   + 0x108u + (size_t)job * 0x10u);

    if (trainerVec->begin && trainerVec->end >= trainerVec->begin)
    {
        trainerCount = (size_t)(trainerVec->end - trainerVec->begin);
        if (trainerCount > 256u)
            return;
        for (i = 0u; i < trainerCount && outCount < ARRAYSIZE(g_letheMergedSkillIds); ++i)
            g_letheMergedSkillIds[outCount++] = trainerVec->begin[i];
    }

    if (seriaVec->begin && seriaVec->end > seriaVec->begin)
    {
        seriaCount = (size_t)(seriaVec->end - seriaVec->begin);
        if (seriaCount > 128u)
            return;
        for (i = 0u; i < seriaCount && outCount < ARRAYSIZE(g_letheMergedSkillIds); ++i)
        {
            int sid = seriaVec->begin[i];
            BOOL dup = FALSE;
            size_t k;
            for (k = 0u; k < outCount; ++k)
            {
                if (g_letheMergedSkillIds[k] == sid)
                {
                    dup = TRUE;
                    break;
                }
            }
            if (!dup)
            {
                g_letheMergedSkillIds[outCount++] = sid;
                ++addedCommon;
            }
        }
    }

    if (addedCommon == 0u || outCount == 0u)
        return;

    g_letheMergedSkillVec.allocator_proxy = NULL;
    g_letheMergedSkillVec.begin = g_letheMergedSkillIds;
    g_letheMergedSkillVec.end   = g_letheMergedSkillIds + outCount;
    g_letheMergedSkillVec.cap   = g_letheMergedSkillIds + ARRAYSIZE(g_letheMergedSkillIds);

    ((SkillBuyLoadListFn)0x0098B4B0u)(skillBuyWnd, NULL, &g_letheMergedSkillVec);

    if (g_lastLoggedLetheMergeJob != job)
    {
        g_lastLoggedLetheMergeJob = job;
        write_log("Lethe contract skill shop merged common skills: job=%d trainer=%u + common=%u -> total=%u",
                  job, (unsigned)trainerCount, (unsigned)addedCommon, (unsigned)outCount);
    }
}

static void install_lethe_common_skill_merge_hook(void)
{
    static const BYTE expectedLetheOpenCall[43] = {
        0x8B, 0x15, 0xF0, 0xC6, 0x08, 0x01, /* 00A505AE: mov edx, [0x0108C6F0] */
        0x8B, 0xB2, 0x80, 0x00, 0x00, 0x00, /* 00A505B4: mov esi, [edx+0x80] (CNRDSkillBuyWindow) */
        0x50,                               /* 00A505BA: push eax (trainerNpcId) */
        0xE8, 0xD0, 0xFF, 0xB0, 0xFF,       /* 00A505BB: call 0x00560590 (GetNpcInfo) */
        0x83, 0xC4, 0x04,                   /* 00A505C0: add esp, 4 */
        0x50,                               /* 00A505C3: push eax (trainerNpc) */
        0x8B, 0xCE,                         /* 00A505C4: mov ecx, esi */
        0xE8, 0xA5, 0xB3, 0xF3, 0xFF,       /* 00A505C6: call 0x0098B970 (SetNpc) */
        0x8B, 0x0D, 0xF0, 0xC6, 0x08, 0x01, /* 00A505CB: mov ecx, [0x0108C6F0] */
        0x53,                               /* 00A505D1: push ebx */
        0x6A, 0x04,                         /* 00A505D2: push 4 */
        0xE8, 0x67, 0x2E, 0xF0, 0xFF        /* 00A505D4: call 0x00953440 (ShowWindow) */
    };

    if (memcmp((const void *)0x00A505AEu, expectedLetheOpenCall, sizeof(expectedLetheOpenCall)) == 0 &&
        patch_rel32_call(0x00A505C6u, expectedLetheOpenCall + 24u, (void *)hook_LetheOpenSkillBuySetNpc))
    {
        write_log("Lethe contract common skill merge hook installed (0x00A505C6 -> +Seria #2)");
    }
}

/* ============================================================================
 * 核心补丁与钩子总装入口
 * ============================================================================ */

static BOOL is_supported_dnf_host(void)
{
    HMODULE exe = GetModuleHandleW(NULL);
    IMAGE_DOS_HEADER *dos;
    IMAGE_NT_HEADERS32 *nt;

    if ((DWORD_PTR)exe != DNF_IMAGE_BASE)
        return FALSE;

    dos = (IMAGE_DOS_HEADER *)exe;
    if (dos->e_magic != IMAGE_DOS_SIGNATURE)
        return FALSE;

    nt = (IMAGE_NT_HEADERS32 *)((BYTE *)exe + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE)
        return FALSE;

    return nt->FileHeader.TimeDateStamp == DNF_TIME_DATE_STAMP &&
           nt->OptionalHeader.AddressOfEntryPoint == DNF_ENTRY_POINT_RVA;
}

static BOOL install_dnf_patches_and_hooks(void)
{
    static const BYTE patchRet[1]         = { 0xC3 };
    static const BYTE patchHsInit[5]      = { 0x33, 0xC0, 0xC2, 0x18, 0x00 }; /* xor eax,eax; ret 18h */
    static const BYTE patchHsStart[3]     = { 0x33, 0xC0, 0xC3 };             /* xor eax,eax; ret */
    static const BYTE patchCrashUpload[5] = { 0xB0, 0x01, 0xC2, 0x04, 0x00 }; /* mov al,1; ret 4 */
    static const BYTE patchNop3[3]        = { 0x90, 0x90, 0x90 };
    static const BYTE patchNegOneRet[5]   = { 0x83, 0xC8, 0xFF, 0xC3, 0x90 }; /* or eax,-1; ret; nop */
    static const BYTE patchRegionJmp[6]   = { 0xE9, 0x8B, 0x00, 0x00, 0x00, 0x90 };
    static const BYTE patch5D[1]          = { 0x5D };
    static const BYTE patchEB[1]          = { 0xEB };
    static const BYTE patch74[1]          = { 0x74 };
    static const BYTE patch031B[2]        = { 0x1B, 0x03 };

    /* 1. HackShield、韩国崩溃上报与同步外网遥测（wiselog）旁路 */
    patch_bytes(0x00CF6710u, patchRet, sizeof(patchRet));
    patch_bytes(0x00C74288u, patchHsInit, sizeof(patchHsInit));
    patch_bytes(0x00C74517u, patchHsStart, sizeof(patchHsStart));
    patch_bytes(0x00B72740u, patchCrashUpload, sizeof(patchCrashUpload));
    patch_bytes(0x00B72E30u, patchRet, sizeof(patchRet)); /* wiselog 外网 HTTP 遥测旁路，消除进频道/选人/赛丽亚房 21 秒阻塞 */
    patch_bytes(0x00B851C0u, patchRet, sizeof(patchRet));
    patch_bytes(0x00BD28D0u, patchRet, sizeof(patchRet));

    /* 2. 原版客户端空指针解引用、全局代码页与 UI 修正补丁 */
    patch_bytes(0x00930503u, patchNop3, sizeof(patchNop3));
    patch_bytes(0x00930561u, patchNegOneRet, sizeof(patchNegOneRet));
    patch_bytes(0x0040CF4Au, patchRegionJmp, sizeof(patchRegionJmp));
    patch_bytes(0x004891AAu, patch5D, sizeof(patch5D));
    patch_bytes(0x00550D7Au, patchEB, sizeof(patchEB));
    patch_bytes(0x009EFCD0u, patch74, sizeof(patch74));
    patch_bytes(0x009EFCDCu, patch031B, sizeof(patch031B));

    /* 隐藏 2009 原版客户端硬编码常驻的“势力战介绍”底部 HUD 图标 (id=0xF, [esi+0x13A4])；
     * 该图标位于 0x00A50F05..0x00A50F2B，不读取服务端 NOTI 120 或数据库 dnf_event_log，
     * 单机单频道无势力战频道，直接短跳至 0x00A50F2B 即可彻底关闭入口与弹窗 */
    {
        static const BYTE expectedGuildWar[9] = { 0x6A, 0x0F, 0x8B, 0xCE, 0xE8, 0x42, 0xDC, 0xFF, 0xFF };
        static const BYTE patchSkipGuildWar[2] = { 0xEB, 0x24 }; /* jmp 0x00A50F2B */
        if (memcmp((const void *)0x00A50F05u, expectedGuildWar, sizeof(expectedGuildWar)) == 0)
            patch_bytes(0x00A50F05u, patchSkipGuildWar, sizeof(patchSkipGuildWar));
    }

    /* 修复选图界面难度上限误判（setne/je）、艾尔文防线任务引导切图未重算难度及切角残留上次选图记忆 */
    install_dungeon_select_difficulty_patches();

    /* 修复切角与进图残留塔层加载图 [0x010873A8] 及选图旧区域贴图导致的跨角色串图 */
    install_loading_image_reset_patches();

    /* 安装 //hirokun 称号落雷与 //style //tech 评分 HUD 实时同步补丁 */
    install_player_shortcut_patches();

    /* 组队通关类任务（[condition under clear] sub type=5, Targets[2]>=2）单人可完成补丁：
     * 原版 CUserQuest 通关检查位于 0x00552EA9..0x00552EBD，当所需人数 > 1 时调用 GetPartyMemberCount(0)
     * 并在人数不足时跳过 SendSetQuestTrigger(questId, 0)；此处在 Targets[2] > 1 分支直跳 0x00552ED8 发包，
     * 完整保留前面地下城 ID/难度检查与 Targets[2] == 1 单人专属任务语义（与服务端 QuestRules 对齐） */
    {
        static const BYTE expectedPartyQuestCheck[21] = {
            0x83, 0x7E, 0x08, 0x01,             /* cmp dword ptr [esi+8], 1 */
            0x7E, 0x35,                         /* jle 0x00552EE4 */
            0x8B, 0x0D, 0xCC, 0xC6, 0x08, 0x01, /* mov ecx, [0x0108C6CC] */
            0x6A, 0x00,                         /* push 0 */
            0xE8, 0x54, 0xE1, 0x01, 0x00,       /* call 0x00571010 (GetPartyMemberCount) */
            0xEB, 0x15                          /* jmp 0x00552ED3 */
        };
        static const BYTE patchSoloTrigger[15] = {
            0xEB, 0x27,                         /* jmp 0x00552ED8 (SendSetQuestTrigger(questId, 0)) */
            0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
            0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90
        };
        if (memcmp((const void *)0x00552EA9u, expectedPartyQuestCheck, sizeof(expectedPartyQuestCheck)) == 0)
        {
            patch_bytes(0x00552EAFu, patchSoloTrigger, sizeof(patchSoloTrigger));
            write_log("Party clear quest solo patch applied (0x00552EAF -> 0x00552ED8)");
        }
    }

    /* 决斗等级任务（[pvp rank], CQuest::type == 5）简化为默认 10 级（PvpGrade == 0）即可完成补丁：
     * 原版 CUserQuest::CheckPvpRankQuests 位于 0x00552B10，在 0x00552C08 比对 player.pvp_grade < intData[0]
     * 时通过 0x00552C0D (jl 0x00552C51) 拒绝完成并重置触发器；将 0x00552C0D 置为 NOP 后，
     * 角色以默认 10 级接取 Q1702/Q1704/Q1712/Q1751/Q1752 即可立刻发送 SET_QUEST_TRIGGER(0) 并交付 */
    {
        static const BYTE expectedPvpRankCheck[18] = {
            0x8D, 0x88, 0xA8, 0x01, 0x00, 0x00, /* lea ecx, [eax+0x1A8] (player.pvp_grade) */
            0xE8, 0x78, 0xF5, 0xEA, 0xFF,       /* call 0x00402180 (GetPlayerPvpGrade) */
            0x3B, 0x07,                         /* cmp eax, dword ptr [edi] */
            0x53,                               /* push ebx */
            0x8B, 0xCE,                         /* mov ecx, esi */
            0x7C, 0x42                          /* jl 0x00552C51 */
        };
        static const BYTE patchPvpRankNop[2] = { 0x90, 0x90 };
        if (memcmp((const void *)0x00552BFDu, expectedPvpRankCheck, sizeof(expectedPvpRankCheck)) == 0)
        {
            patch_bytes(0x00552C0Du, patchPvpRankNop, sizeof(patchPvpRankNop));
            write_log("PVP rank quest grade-10 solo patch applied (0x00552C0D)");
        }
    }

    /* 主线任务（[epic], grade == 2）NPC 头顶与小地图/大地图图标同步显示补丁：
     * 原版 QuestManager::AddAcceptableQuest (0x005553F0) 在处理通过 Episode 绑定校验 (0x00554940)
     * 的主线任务时，先将其写入任务手册列表 [QM + 0x74] (0x00555160) 并移出未来预告表 [QM + 0x98]
     * (0x00557A10)，随后在 0x00555455 处提前执行 pop edi; pop esi; pop ebp; ret 4，未滑落至
     * 0x0055545B 将该任务同步加入可接任务数组 [QM + 0x14]。
     * 而客户端所有场景图标与指引子系统（NPC 头顶 0x004A3110、小地图 0x00AB1080、大地图 0x00AB2CD8、
     * 城镇出口路标 0x00A6BC8B、NPC 任务列表 0x00981510、新主线闪烁 0x005560A0/0x005537B0）
     * 均已完整实现 grade == 2 主线图标优先级与接取/放弃/完成自动清理链路，但仅从 [QM + 0x14] ->
     * [QM + 0x24] 读取。将 0x00555455 处的 6 字节提前返回置为 NOP，使其沿 [ebp + 8] == esi
     * 滑落执行 0x0055545B 写入 [QM + 0x14]，即可在保留任务手册 (W) 原样体验的同时恢复全部主线图标。 */
    {
        static const BYTE expectedEpicEarlyRet[36] = {
            0x8D, 0x55, 0x08,                   /* 00555443: lea edx, [ebp + 8] */
            0x52,                               /* 00555446: push edx */
            0x8D, 0x8F, 0x98, 0x00, 0x00, 0x00, /* 00555447: lea ecx, [edi + 0x98] */
            0x89, 0x75, 0x08,                   /* 0055544D: mov dword ptr [ebp + 8], esi */
            0xE8, 0xBB, 0x25, 0x00, 0x00,       /* 00555450: call 0x00557A10 */
            0x5F,                               /* 00555455: pop edi */
            0x5E,                               /* 00555456: pop esi */
            0x5D,                               /* 00555457: pop ebp */
            0xC2, 0x04, 0x00,                   /* 00555458: ret 4 */
            0x8D, 0x45, 0x08,                   /* 0055545B: lea eax, [ebp + 8] */
            0x50,                               /* 0055545E: push eax */
            0x8D, 0x4F, 0x14,                   /* 0055545F: lea ecx, [edi + 0x14] */
            0xE8, 0xC9, 0x39, 0x00, 0x00        /* 00555462: call 0x00558E30 */
        };
        static const BYTE patchEpicFallthrough[6] = { 0x90, 0x90, 0x90, 0x90, 0x90, 0x90 };
        if (memcmp((const void *)0x00555443u, expectedEpicEarlyRet, sizeof(expectedEpicEarlyRet)) == 0)
        {
            patch_bytes(0x00555455u, patchEpicFallthrough, sizeof(patchEpicFallthrough));
            write_log("Epic quest NPC/map icon sync patch applied (0x00555455 -> fallthrough 0x0055545B)");
        }
    }

    /* 城镇准入被拒提醒补丁（0x00A79625 赫顿玛尔 / 0x00A79677 阿法利亚营地）：
     * 玩家未通关前置副本（赫顿玛尔=洛兰深处#2，阿法利亚营地=第2脊椎#26）尝试进入城镇时，
     * 0x00B20F35 调用 0x00A79610 尝试弹出莱纳斯引导窗（0x00A785C0），若返回 0 则由 0x00B20F5F
     * 输出系统提醒 dnf.str[534]「缺少地图，无法前往[%s]」。
     * 但原版 0x00A79625 与 0x00A79677 硬编码 mov al, 1 覆盖了 0x00A785C0 的返回值，
     * 导致勾选跳过新手引导（DNF.cfg ESCALAE SKIP TUTORIAL=1）后引导窗不弹且系统提醒也被吞掉。
     * 将两处 mov al, 1 (B0 01) 置为 NOP 后，直接透传 0x00A785C0 返回值：未跳过引导仍弹莱纳斯对话窗，
     * 已跳过引导则正常回退输出系统提醒，且受 0x00B20B2B/0x00B20FA7 传送门指针去重锁保护不刷屏。 */
    {
        static const BYTE expectedTown2GuideRet[14] = {
            0x6A, 0x13,                         /* push 0x13 */
            0xE8, 0x9B, 0xEF, 0xFF, 0xFF,       /* call 0x00A785C0 */
            0xB0, 0x01,                         /* mov al, 1 */
            0x5B,                               /* pop ebx */
            0x5D,                               /* pop ebp */
            0xC2, 0x04, 0x00                    /* ret 4 */
        };
        static const BYTE expectedTown4GuideRet[17] = {
            0x50,                               /* push eax */
            0x8B, 0xCB,                         /* mov ecx, ebx */
            0xE8, 0x4B, 0xEF, 0xFF, 0xFF,       /* call 0x00A785C0 */
            0x5F,                               /* pop edi */
            0x5E,                               /* pop esi */
            0xB0, 0x01,                         /* mov al, 1 */
            0x5B,                               /* pop ebx */
            0x5D,                               /* pop ebp */
            0xC2, 0x04, 0x00                    /* ret 4 */
        };
        static const BYTE patchNop2[2] = { 0x90, 0x90 };
        if (memcmp((const void *)0x00A7961Eu, expectedTown2GuideRet, sizeof(expectedTown2GuideRet)) == 0 &&
            memcmp((const void *)0x00A7966Du, expectedTown4GuideRet, sizeof(expectedTown4GuideRet)) == 0)
        {
            patch_bytes(0x00A79625u, patchNop2, sizeof(patchNop2));
            patch_bytes(0x00A79677u, patchNop2, sizeof(patchNop2));
            write_log("Town enter denied fallback notice patch applied (0x00A79625, 0x00A79677)");
        }
    }

    /* 重复任务批量完成次数输入弹窗硬编码韩文汉化补丁（0x009B0973 -> push 0x00EB4560 L"몇회 완료하시겠습니까?"）：
     * 原版 DNF.exe 未通过 dnf.str 读取该弹窗标题，直接将 .rdata 中 UTF-16LE 韩文常量传给 CTextControl::SetText (0x00BC2BF0)。
     * 非韩语模式下将 push 立即数重定向至对应语种宽字符串常量（简中/繁中/英/日），韩语模式保留原版不变。 */
    if (g_lang != 1)
    {
        static const BYTE expectedRepeatPrompt[10] = {
            0x68, 0x60, 0x45, 0xEB, 0x00,       /* push 0x00EB4560 */
            0xE8, 0x73, 0x22, 0x21, 0x00        /* call 0x00BC2BF0 */
        };
        static const wchar_t kRepeatPromptEn[]   = L"Complete how many times?";
        static const wchar_t kRepeatPromptZhTw[] = L"\u8981\u5B8C\u6210\u5E7E\u6B21\uFF1F";
        static const wchar_t kRepeatPromptZhCn[] = L"\u8981\u5B8C\u6210\u51E0\u6B21\uFF1F";
        static const wchar_t kRepeatPromptJa[]   = L"\u4F55\u56DE\u5B8C\u4E86\u3057\u307E\u3059\u304B\uFF1F";
        if (memcmp((const void *)0x009B0973u, expectedRepeatPrompt, sizeof(expectedRepeatPrompt)) == 0)
        {
            const wchar_t *locText = kRepeatPromptZhCn;
            DWORD textAddr;
            if (g_lang == 0) locText = kRepeatPromptEn;
            else if (g_lang == 2) locText = kRepeatPromptZhTw;
            else if (g_lang == 4) locText = kRepeatPromptJa;
            textAddr = (DWORD)(DWORD_PTR)locText;
            patch_bytes(0x009B0974u, (const BYTE *)&textAddr, sizeof(textAddr));
            write_log("Repeat quest count prompt localized (0x009B0973, lang=%d)", g_lang);
        }
    }

    /* 安装中文/CJK 输入法适配补丁（解决搜狗/微软拼音多字残留、UTF-16 截断、退格串删与候选框定位问题） */
    install_cjk_ime_adapter();

    /* 安装转职/觉醒/副职业任务链完成自动续接下一环接取窗补丁 */
    install_job_change_quest_auto_next_hook();

    /* 安装商城全礼包预览图补全与按当前角色职业筛选礼包页签补丁 */
    install_cashshop_package_hooks();

    /* 安装拍卖行上架窗口手续费提示动态同步补丁（持有优惠券显示 3%，否则显示 5%） */
    install_auction_fee_display_patch();

    /* 安装背包多格堆叠计数累加与强化/增幅/异界书跨格选槽校验补丁 */
    install_inventory_stack_count_and_upgrade_hooks();

    /* 安装远古装扮合成器 (#40001000) 客户端开启、表切换与高级装扮池适配补丁 */
    install_ancient_bind_cube_hooks();

    /* 安装异界管理校将杜罗西商店按转职精细过滤与 7 列对齐补丁 */
    install_dorothy_shop_filter_hook();

    /* 修复按钮超宽文本无符号右移居中溢出导致的按钮空白问题，并本地化师徒表头与名称输入英文贴图 */
    install_button_text_centering_patch();
    install_community_sprite_i18n_hooks();

    /* 遗忘之契约快捷入口自动合并赛丽亚 (#2) 通用技能，支持一站式学习职业技能与通用技能 */
    install_lethe_common_skill_merge_hook();

    /* 写入 DNF.exe 全局多字节代码页变量 0x01079A2C（原版默认 949，按 Lang 同步为 1252/949/950/936/932） */
    {
        DWORD cpVal = (DWORD)g_langCodePage;
        patch_bytes(0x01079A2Cu, (const BYTE *)&cpVal, sizeof(cpVal));
    }
    if (g_windowed)
    {
        DWORD dispMode = 1u;
        patch_bytes(0x0107E520u, (const BYTE *)&dispMode, sizeof(dispMode));
    }

    /* 3. PVF 双格式直读、内置 5 语种 dnf.str、StringPack 词条合并、字体加载与 D3D8 内联钩子
     * 注意：绝不修改 0x00BCA760 InitGameWindow 的 windowMode=1，确保 MainLoop 走 0x00BC9F4B 满帧 PeekMessage 循环！ */
    if (!install_inline_detour(0x00BF59F0u, 7, (void *)hook_BotanReadAsString, (void **)&g_origBotanReadAsString))
        return FALSE;
    if (!install_inline_detour(0x00B352B0u, 5, (void *)hook_CPackOpen, (void **)&g_origCPackOpen))
        return FALSE;
    if (!install_inline_detour(0x00B343C0u, 6, (void *)hook_CPackAllocRead, (void **)&g_origCPackAllocRead))
        return FALSE;
    if (!install_inline_detour(0x00B34320u, 6, (void *)hook_CPackReadEntry, (void **)&g_origCPackReadEntry))
        return FALSE;
    if (!install_inline_detour(0x00B34550u, 6, (void *)hook_CPackExists, (void **)&g_origCPackExists))
        return FALSE;
    if (!install_inline_detour(0x0089A1B0u, 7, (void *)hook_PvfGetEntrySize, (void **)&g_origPvfGetEntrySize))
        return FALSE;
    if (!install_inline_detour(0x00C5D581u, 7, (void *)hook_DnfFwrite, (void **)&g_origDnfFwrite))
        return FALSE;
    if (!install_inline_detour(0x00BA7980u, 9, (void *)hook_LoadGameFont, (void **)&g_origLoadGameFont))
        return FALSE;
    if (!install_inline_detour(0x00BAA2E0u, 9, (void *)hook_BuildDeviceList, (void **)&g_origBuildDeviceList))
        return FALSE;

    /* 4. DNF.exe IAT 钩子（零系统 DLL 代码段改写，兼容全系 Windows） */
    hook_iat_slot(0x00D0127Cu, (void *)iat_GetACP, (void **)&g_realGetACP);
    hook_iat_slot(0x00D011ECu, (void *)iat_GetOEMCP, (void **)&g_realGetOEMCP);
    hook_iat_slot(0x00D01144u, (void *)iat_GetCPInfo, (void **)&g_realGetCPInfo);
    hook_iat_slot(0x00D01290u, (void *)iat_GetLocaleInfoW, (void **)&g_realGetLocaleInfoW);
    hook_iat_slot(0x00D012C0u, (void *)iat_CreateFileW, (void **)&g_realCreateFileW);
    hook_iat_slot(0x00D0122Cu, (void *)iat_CreateFileA, (void **)&g_realCreateFileA);
    hook_iat_slot(0x00D01384u, (void *)iat_MultiByteToWideChar, (void **)&g_realMultiByteToWideChar);
    hook_iat_slot(0x00D01388u, (void *)iat_WideCharToMultiByte, (void **)&g_realWideCharToMultiByte);
    hook_iat_slot(0x00D01084u, (void *)iat_TextOutW, (void **)&g_realTextOutW);
    hook_iat_slot(0x00D01098u, (void *)iat_GetCharABCWidthsW, (void **)&g_realGetCharABCWidthsW);
    hook_iat_slot(0x00D0109Cu, (void *)iat_CreateFontW, (void **)&g_realCreateFontW);

    hook_iat_slot(0x00D014FCu, (void *)iat_AdjustWindowRect, (void **)&g_realAdjustWindowRect);
    hook_iat_slot(0x00D01524u, (void *)iat_AdjustWindowRectEx, (void **)&g_realAdjustWindowRectEx);
    hook_iat_slot(0x00D01590u, (void *)iat_CreateWindowExW, (void **)&g_realCreateWindowExW);
    hook_iat_slot(0x00D01528u, (void *)iat_SetWindowPos, (void **)&g_realSetWindowPos);
    hook_iat_slot(0x00D014B8u, (void *)iat_DispatchMessageW, (void **)&g_realDispatchMessageW);
    hook_iat_slot(0x00D014DCu, (void *)iat_ClientToScreen, (void **)&g_realClientToScreen);

    hook_iat_slot(0x00D015B4u, (void *)iat_InternetOpenUrlW, (void **)&g_realInternetOpenUrlW);
    hook_iat_slot(0x00D015D0u, (void *)iat_InternetConnectW, (void **)&g_realInternetConnectW);
    hook_iat_slot(0x00D015D4u, (void *)iat_InternetAttemptConnect, (void **)&g_realInternetAttemptConnect);
    hook_iat_slot(0x00D015CCu, (void *)iat_HttpSendRequestW, (void **)&g_realHttpSendRequestW);
    hook_iat_slot(0x00D015E8u, (void *)iat_HttpSendRequestA, (void **)&g_realHttpSendRequestA);
    hook_iat_slot(0x00D01774u, (void *)iat_UrlDownloadToCacheFileW, (void **)&g_realUrlDownloadToCacheFileW);

    hook_iat_slot(0x00D0162Cu, (void *)iat_gethostbyname, (void **)&g_realHostByName);
    hook_iat_slot(0x00D01688u, (void *)iat_connect, (void **)&g_realConnect);
    hook_iat_slot(0x00D016B0u, (void *)iat_Direct3DCreate8, (void **)&g_realDirect3DCreate8);

    /* 通知 citris60_local.dll 无需重复挂载网络与 D3D8 钩子 */
    SetEnvironmentVariableW(L"CITRIS60_ADAPTER_ACTIVE", L"1");
    return TRUE;
}

static BOOL CALLBACK init_once_callback(PINIT_ONCE once, PVOID param, PVOID *ctx)
{
    (void)once;
    (void)param;
    (void)ctx;

    InitializeCriticalSection(&g_logLock);
    InitializeCriticalSection(&g_strLock);
    g_locksReady = TRUE;

    load_configuration(g_selfInstance);
    write_log("Initializing clean Citris.dll pid=%lu host=%s:%u windowed=%d res=%dx%d lang=%d(cp=%u) stringpack=%d",
              GetCurrentProcessId(), g_gameHost, (unsigned)g_gamePort,
              g_windowed, g_screenWidth, g_screenHeight, g_lang, g_langCodePage, g_stringPack);

    if (!is_supported_dnf_host())
    {
        write_log("Host process is not target 2009 DNF.exe; skipping inline patches");
        return TRUE;
    }

    if (g_windowed)
        enable_physical_pixel_dpi_awareness();

    register_private_fonts();
    load_cashshop_zh_table();
    if (!install_dnf_patches_and_hooks())
    {
        write_log("ERROR: Failed to install one or more DNF.exe hooks");
        return FALSE;
    }

    write_log("Clean Citris.dll ready (standard 2009 protocol preserved, dual-PVF enabled)");
    return TRUE;
}

void __cdecl CitrisInitExport(void)
{
    InitOnceExecuteOnce(&g_initOnce, init_once_callback, NULL, NULL);
}

__declspec(dllexport) DWORD __cdecl Citris60CleanMarker(void)
{
    return 0x30364343u; /* 'CC60' */
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH)
    {
        g_selfInstance = instance;
        DisableThreadLibraryCalls(instance);
        InitOnceExecuteOnce(&g_initOnce, init_once_callback, NULL, NULL);
    }
    return TRUE;
}
