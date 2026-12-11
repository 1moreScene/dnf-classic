using System.Runtime.InteropServices;
using System.Text;

namespace Citris60.Server;

/// <summary>
/// 客户端外置汉化词条包（Strings\*.txt）加载与字符集安全转换器，
/// 对齐 client_mod/citris_dll/citris_clean.c 中的 StringPack 合并与代码页规则。
/// </summary>
public sealed class ClientStringPack
{
    private const long MaxStringFileBytes = 64L * 1024L * 1024L;

    private static readonly Encoding StrictUtf8 = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);
    private static readonly Lazy<Encoding> StrictCp949 = new(() =>
        Encoding.GetEncoding(949, EncoderFallback.ExceptionFallback, DecoderFallback.ExceptionFallback));

    private static readonly Dictionary<string, string> KorStrToTxtMap = new(StringComparer.Ordinal)
    {
        ["character/character.kor.str"] = @"Strings\character.txt",
        ["common/common.kor.str"] = @"Strings\common.txt",
        ["dungeon/dungeon.kor.str"] = @"Strings\dungeon.txt",
        ["equipment/equipment.kor.str"] = @"Strings\equipment.txt",
        ["etc/etc.kor.str"] = @"Strings\etc.txt",
        ["itemshop/itemshop.kor.str"] = @"Strings\itemshop.txt",
        ["map/map.kor.str"] = @"Strings\map.txt",
        ["monster/monster.kor.str"] = @"Strings\monster.txt",
        ["npc/npc.kor.str"] = @"Strings\npc.txt",
        ["passiveobject/passiveobject.kor.str"] = @"Strings\passiveobject.txt",
        ["pet/pet.kor.str"] = @"Strings\pet.txt",
        ["quest/quest.kor.str"] = @"Strings\quest.txt",
        ["skill/skill.kor.str"] = @"Strings\skill.txt",
        ["stackable/stackable.kor.str"] = @"Strings\stackable.txt",
        ["town/town.kor.str"] = @"Strings\town.txt",
        ["worldmap/worldmap.kor.str"] = @"Strings\worldmap.txt",
        ["creature/creature.kor.str"] = @"Strings\creature.txt",
        ["aicharacter/aicharacter.kor.str"] = @"Strings\aicharacter.txt",
        ["quest/epicquest.kor.str"] = @"Strings\epicquest.txt",
        ["region/region.kor.str"] = @"Strings\region.txt",
        ["ui/ui.kor.str"] = @"Strings\ui.txt",
    };

    private readonly object _cacheLock = new();
    private readonly Dictionary<string, Dictionary<string, string>> _cache = new(StringComparer.Ordinal);
    private readonly Encoding _strictClientEncoding;
    private readonly Encoding _lossyClientEncoding;

    static ClientStringPack()
    {
        Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern uint GetPrivateProfileIntW(
        string lpAppName, string lpKeyName, int nDefault, string lpFileName);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern uint GetPrivateProfileStringW(
        string lpAppName, string lpKeyName, string lpDefault,
        StringBuilder lpReturnedString, uint nSize, string lpFileName);

    public string ClientDir { get; }
    public int Lang { get; }
    public int CodePage { get; }
    public int StringPackValue { get; }
    public bool Enabled { get; }

    public ClientStringPack(string? clientDir)
    {
        Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);

        if (string.IsNullOrWhiteSpace(clientDir) || !Directory.Exists(clientDir))
        {
            ClientDir = string.Empty;
            Lang = 3;
            CodePage = 936;
            StringPackValue = 1;
            Enabled = false;
        }
        else
        {
            ClientDir = Path.GetFullPath(clientDir);
            string iniPath = Path.Combine(ClientDir, "citris.ini");

            Lang = File.Exists(iniPath)
                ? unchecked((int)GetPrivateProfileIntW("Settings", "Lang", 3, iniPath))
                : 3;

            int spVal = 1;
            if (File.Exists(iniPath))
            {
                var spRaw = new StringBuilder(32);
                GetPrivateProfileStringW("Settings", "StringPack", string.Empty, spRaw, (uint)spRaw.Capacity, iniPath);
                string trimmed = spRaw.ToString().Trim();
                if (trimmed.Length > 0 && int.TryParse(trimmed, out int parsed))
                    spVal = parsed;
            }

            StringPackValue = spVal;
            CodePage = MapLangToCodePage(Lang);
            Enabled = StringPackValue == 1;
        }

        _strictClientEncoding = Encoding.GetEncoding(
            CodePage,
            EncoderFallback.ExceptionFallback,
            DecoderFallback.ExceptionFallback);
        _lossyClientEncoding = Encoding.GetEncoding(
            CodePage,
            new EncoderReplacementFallback("?"),
            DecoderFallback.ExceptionFallback);
    }

    public bool TryLookup(string korStrPath, string key, out string text)
    {
        text = string.Empty;
        if (!Enabled || string.IsNullOrEmpty(korStrPath) || string.IsNullOrEmpty(key))
            return false;

        string normalized = NormalizeVirtualPath(korStrPath);
        if (!KorStrToTxtMap.TryGetValue(normalized, out string? relTxtPath))
            return false;

        Dictionary<string, string>? table;
        lock (_cacheLock)
        {
            if (!_cache.TryGetValue(normalized, out table))
            {
                table = LoadStringFile(Path.Combine(ClientDir, relTxtPath), relTxtPath);
                _cache[normalized] = table;
            }
        }

        if (table.TryGetValue(key, out string? found) && !string.IsNullOrEmpty(found))
        {
            text = found;
            return true;
        }

        return false;
    }

    public bool TryEncodeForClient(string text, out byte[] bytes)
    {
        bytes = [];
        if (string.IsNullOrEmpty(text) || ContainsControlBytes(text))
            return false;

        try
        {
            byte[] encoded = _strictClientEncoding.GetBytes(text);
            if (encoded.Length == 0 || ContainsControlBytes(encoded))
                return false;
            bytes = encoded;
            return true;
        }
        catch
        {
            return false;
        }
    }

    public byte[] TranscodePvfOriginal(ReadOnlySpan<byte> cp949Line, out bool ok)
    {
        ok = false;
        if (cp949Line.IsEmpty || ContainsControlBytes(cp949Line))
            return [];

        if (CodePage == 949)
        {
            try
            {
                string verified = StrictCp949.Value.GetString(cp949Line);
                if (string.IsNullOrEmpty(verified) || ContainsControlBytes(verified))
                    return [];
                ok = true;
                return cp949Line.ToArray();
            }
            catch
            {
                return [];
            }
        }

        try
        {
            string decoded = StrictCp949.Value.GetString(cp949Line);
            if (string.IsNullOrEmpty(decoded) || ContainsControlBytes(decoded))
                return [];

            byte[] encoded = _lossyClientEncoding.GetBytes(decoded);
            if (encoded.Length == 0 || ContainsControlBytes(encoded))
                return [];

            ok = true;
            return encoded;
        }
        catch
        {
            return [];
        }
    }

    private Dictionary<string, string> LoadStringFile(string fullPath, string relTxtPath)
    {
        var entries = new Dictionary<string, string>(StringComparer.Ordinal);
        if (!File.Exists(fullPath))
            return entries;

        byte[] raw;
        try
        {
            var info = new FileInfo(fullPath);
            if (!info.Exists || info.Length <= 0 || info.Length > MaxStringFileBytes)
                return entries;
            raw = File.ReadAllBytes(fullPath);
        }
        catch (Exception ex)
        {
            DnfLog.Warn("server", $"Citris client StringPack read failed file={relTxtPath} err={ex.Message}");
            return entries;
        }

        if (raw.Length == 0 || raw.Length > MaxStringFileBytes)
            return entries;

        int skipped = 0;
        if (raw.Length >= 3 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF)
        {
            string utf8Content;
            try
            {
                utf8Content = StrictUtf8.GetString(raw, 3, raw.Length - 3);
            }
            catch
            {
                DnfLog.Warn("server", $"Citris client StringPack invalid UTF-8 file={relTxtPath}");
                return entries;
            }

            skipped = ParseUtf8Lines(utf8Content, entries);
        }
        else
        {
            skipped = ParseMbcsLines(raw, entries);
        }

        if (skipped > 0)
            DnfLog.Warn("server", $"Citris client StringPack loaded file={relTxtPath} entries={entries.Count} skipped={skipped}");
        else
            DnfLog.Info("server", $"Citris client StringPack loaded file={relTxtPath} entries={entries.Count} skipped=0");

        return entries;
    }

    private static int ParseUtf8Lines(string content, Dictionary<string, string> entries)
    {
        int skipped = 0;
        int pos = 0;
        while (pos < content.Length)
        {
            int next = content.IndexOf('\n', pos);
            int lineEnd = next >= 0 ? next : content.Length;
            int nextPos = next >= 0 ? next + 1 : content.Length;

            while (lineEnd > pos && content[lineEnd - 1] is '\r' or ' ' or '\t')
                lineEnd--;

            ReadOnlySpan<char> line = content.AsSpan(pos, lineEnd - pos);
            pos = nextPos;

            if (line.IsEmpty || (line.Length >= 2 && line[0] == '/' && line[1] == '/'))
                continue;

            int gt = line.IndexOf('>');
            if (gt <= 0)
                continue;

            ReadOnlySpan<char> keySpan = line[..gt];
            if (!IsPrintableAscii(keySpan))
            {
                skipped++;
                continue;
            }

            ReadOnlySpan<char> valSpan = line[(gt + 1)..];
            if (valSpan.IsEmpty)
                continue;

            if (valSpan.Contains('\0'))
            {
                skipped++;
                continue;
            }

            entries[keySpan.ToString()] = valSpan.ToString();
        }
        return skipped;
    }

    private int ParseMbcsLines(byte[] raw, Dictionary<string, string> entries)
    {
        int skipped = 0;
        int pos = 0;
        while (pos < raw.Length)
        {
            int next = Array.IndexOf(raw, (byte)'\n', pos);
            int lineEnd = next >= 0 ? next : raw.Length;
            int nextPos = next >= 0 ? next + 1 : raw.Length;

            while (lineEnd > pos && raw[lineEnd - 1] is (byte)'\r' or (byte)' ' or (byte)'\t')
                lineEnd--;

            ReadOnlySpan<byte> line = raw.AsSpan(pos, lineEnd - pos);
            pos = nextPos;

            if (line.IsEmpty || (line.Length >= 2 && line[0] == (byte)'/' && line[1] == (byte)'/'))
                continue;

            int gt = line.IndexOf((byte)'>');
            if (gt <= 0)
                continue;

            ReadOnlySpan<byte> keySpan = line[..gt];
            if (!IsPrintableAscii(keySpan))
            {
                skipped++;
                continue;
            }

            ReadOnlySpan<byte> valSpan = line[(gt + 1)..];
            if (valSpan.IsEmpty)
                continue;

            if (valSpan.IndexOf((byte)0) >= 0)
            {
                skipped++;
                continue;
            }

            try
            {
                string val = _strictClientEncoding.GetString(valSpan);
                if (string.IsNullOrEmpty(val) || val.Contains('\0'))
                {
                    skipped++;
                    continue;
                }
                entries[Encoding.ASCII.GetString(keySpan)] = val;
            }
            catch
            {
                skipped++;
            }
        }
        return skipped;
    }

    private static int MapLangToCodePage(int lang) => lang switch
    {
        0 => 1252,
        1 => 949,
        2 => 950,
        4 => 932,
        _ => 936,
    };

    private static string NormalizeVirtualPath(string path)
    {
        return path.Replace('\\', '/').TrimStart('/').ToLowerInvariant();
    }

    private static bool IsPrintableAscii(ReadOnlySpan<char> span)
    {
        foreach (char c in span)
        {
            if (c < 0x20 || c > 0x7E)
                return false;
        }
        return !span.IsEmpty;
    }

    private static bool IsPrintableAscii(ReadOnlySpan<byte> span)
    {
        foreach (byte b in span)
        {
            if (b < 0x20 || b > 0x7E)
                return false;
        }
        return !span.IsEmpty;
    }

    private static bool ContainsControlBytes(string text) => text.IndexOfAny(['\0', '\r', '\n']) >= 0;

    private static bool ContainsControlBytes(ReadOnlySpan<byte> bytes)
    {
        return bytes.IndexOf((byte)0) >= 0 || bytes.IndexOf((byte)'\r') >= 0 || bytes.IndexOf((byte)'\n') >= 0;
    }
}
