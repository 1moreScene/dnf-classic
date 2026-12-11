using System.Globalization;
using System.Text;

namespace Citris60.Server;

public struct ItemDefinition
{
    public bool Valid;
    public bool Stackable;
    public byte Space;
    public uint Begin;
    public uint End;
    public uint StackLimit;

    public ItemDefinition()
    {
        Valid = false;
        Stackable = false;
        Space = 0;
        Begin = 0;
        End = 0;
        StackLimit = 1;
    }
}

public sealed class CommerceSequence
{
    public bool Initialized { get; set; }
    public ushort Last { get; set; }

    public bool Observe(ushort sequence)
    {
        ushort difference = unchecked((ushort)(sequence - Last));
        if (Initialized && (difference == 0 || difference >= 0x8000))
            return false;
        Initialized = true;
        Last = sequence;
        return true;
    }
}

public sealed class ItemCommerce
{
    public bool Valid { get; set; }
    public bool HasPrice { get; set; }
    public bool HasValue { get; set; }
    public bool OtherCurrency { get; set; }
    public bool UnsupportedShopCurrency { get; set; }
    public bool FinishPointPrice { get; set; }
    public bool ImpossibleDisjoint { get; set; }
    public uint Price { get; set; }
    public uint Value { get; set; }
    public uint Medal { get; set; }
    public uint Durability { get; set; }
    public uint Rarity { get; set; }
    public uint Grade { get; set; }
    public uint Material { get; set; }
    public uint MaterialCount { get; set; }
    public string Attach { get; set; } = string.Empty;
    public string EquipmentType { get; set; } = string.Empty;
}

/// <summary>
/// PVF 脚本词法切分、物品基础定义与本地化表查找工具（对应 item_definition.h / item_commerce.h / pvf_localized_text.h）。
/// </summary>
public static class PvfScriptHelpers
{
    private static readonly Lazy<ClientStringPack> DefaultStringPack = new(() => new ClientStringPack(null));
    public const uint TowerItemBegin = 6500;
    public const uint TowerItemEnd = 7000;

    public static bool HasShortcutStacks(byte space, uint begin, bool stackable) =>
        stackable && space == 0 && (begin == 41 || begin == 73 || begin == 137);

    public static bool IsTowerTemporaryItem(uint item) =>
        item >= TowerItemBegin && item < TowerItemEnd;

    public static uint SkillMaterialInDungeon(uint item, bool towerCube) =>
        towerCube && item == 3037 ? 6515u : item;

    public static bool FitsMainBagSlot(ItemDefinition rule, uint slot) =>
        rule.Valid && rule.Space == 0 &&
        ((slot >= rule.Begin && slot <= rule.End) ||
         (slot >= 3 && slot <= 8 && (rule.Begin == 9 || rule.Begin == 41 || rule.Begin == 73 || rule.Begin == 137)));

    public static bool FitsInventorySlot(ItemDefinition rule, byte space, uint slot)
    {
        if (!rule.Valid || rule.Space != space) return false;
        return space == 0
            ? FitsMainBagSlot(rule, slot)
            : ((space == 1 || space == 7) && slot >= rule.Begin && slot <= rule.End);
    }

    public static List<string> ItemScriptTokens(string text)
    {
        var tokens = new List<string>();
        if (string.IsNullOrEmpty(text)) return tokens;

        for (int i = 0; i < text.Length;)
        {
            if (text[i] <= 32) { i++; continue; }

            if (i + 1 < text.Length && text[i] == '/' && text[i + 1] == '*')
            {
                int end = text.IndexOf("*/", i + 2, StringComparison.Ordinal);
                if (end < 0) return [];
                i = end + 2;
                continue;
            }

            if (i + 1 < text.Length && text[i] == '/' && text[i + 1] == '/')
            {
                int nl = text.IndexOf('\n', i);
                if (nl < 0) break;
                i = nl + 1;
                continue;
            }

            char terminator = text[i] == '`' ? '`' : text[i] == '[' ? ']' : '\0';
            if (terminator != '\0')
            {
                int end = text.IndexOf(terminator, i + 1);
                if (end < 0) return [];
                tokens.Add(text.Substring(i, end - i + 1));
                i = end + 1;
            }
            else
            {
                int end = i;
                while (end < text.Length &&
                       text[end] != ' ' && text[end] != '\t' &&
                       text[end] != '\r' && text[end] != '\n' &&
                       !(end + 1 < text.Length && text[end] == '/' && (text[end + 1] == '/' || text[end + 1] == '*')))
                {
                    end++;
                }
                tokens.Add(text.Substring(i, end - i));
                i = end;
            }
        }
        return tokens;
    }

    public static Dictionary<uint, string> ParseItemList(string text)
    {
        var result = new Dictionary<uint, string>();
        var tokens = ItemScriptTokens(text);
        for (int i = 0; i + 1 < tokens.Count; i += 2)
        {
            string idToken = tokens[i];
            string pathToken = tokens[i + 1];
            if (!long.TryParse(idToken, NumberStyles.Integer, CultureInfo.InvariantCulture, out long id) ||
                id <= 0 || id > uint.MaxValue ||
                pathToken.Length < 2 || pathToken[0] != '`' || pathToken[^1] != '`')
            {
                continue;
            }
            result[(uint)id] = pathToken[1..^1];
        }
        return result;
    }

    public static ItemDefinition ParseItemDefinition(string text, bool stackable)
    {
        var tokens = ItemScriptTokens(text);
        string type = string.Empty;
        uint limit = stackable ? 1_000_000u : 1u;

        for (int i = 0; i < tokens.Count; i++)
        {
            if (tokens[i] == (stackable ? "[stackable type]" : "[equipment type]"))
            {
                if (i + 1 == tokens.Count) return new ItemDefinition();
                string value = tokens[i + 1];
                if (value.Length < 2 || value[0] != '`' || value[^1] != '`') return new ItemDefinition();
                type = value[1..^1];
            }
            if (stackable && tokens[i] == "[stack limit]")
            {
                if (i + 1 == tokens.Count) return new ItemDefinition();
                if (!long.TryParse(tokens[i + 1], NumberStyles.Integer, CultureInfo.InvariantCulture, out long val) ||
                    val <= 0 || val > int.MaxValue)
                {
                    return new ItemDefinition();
                }
                limit = (uint)val;
            }
        }

        var result = new ItemDefinition
        {
            Stackable = stackable,
            StackLimit = limit,
        };

        if (stackable)
        {
            ReadOnlySpan<string> types =
            [
                "[waste]", "[material]", "[material expert job]", "[recipe]", "[throw]",
                "[set]", "[legacy]", "[stackable legacy]", "[quest]", "[creature]", "[feed]",
                "[etc]", "[upgradable legacy]", "[cera package]", "[cera booster]", "[booster]",
                "[booster random]", "[unlimited waste]", "[quest receive]", "[avatar emblem]",
                "[unlimited etc]", "[disguise]", "[global effect]", "[expert town potion]",
                "[contract]", "[random upgradable legacy]", "[random ss upgradable legacy]",
                "[random goblin upgradable legacy]", "[avatar gift]", "[enchant waste]",
            ];
            int subtype = 0;
            while (subtype < types.Length && type != types[subtype])
                subtype++;
            if (type == "[avatar jewel]")
                subtype = 19;
            if (subtype == types.Length)
                return result;

            result.Begin = 41; result.End = 72;
            if (subtype == 1) { result.Begin = 73; result.End = 104; }
            if (subtype == 2) { result.Begin = 137; result.End = 168; }
            if (subtype == 8) { result.Begin = 105; result.End = 136; }
            if (subtype == 19) { result.Begin = 169; result.End = 231; }
            if (subtype is 9 or 10)
            {
                result.Space = 7;
                result.Begin = 189;
                result.End = 237;
            }
        }
        else
        {
            ReadOnlySpan<string> normal =
            [
                "[weapon]", "[title name]", "[coat]", "[shoulder]", "[pants]",
                "[shoes]", "[waist]", "[amulet]", "[wrist]", "[ring]",
            ];
            bool mainBag = false;
            foreach (string v in normal)
                if (type == v) { mainBag = true; break; }

            ReadOnlySpan<string> avatars =
            [
                "[hat avatar]", "[hair avatar]", "[face avatar]", "[coat avatar]",
                "[pants avatar]", "[shoes avatar]", "[breast avatar]", "[waist avatar]", "[skin avatar]",
            ];
            bool avatar = false;
            foreach (string v in avatars)
                if (type == v) { avatar = true; break; }

            if (mainBag) { result.Begin = 9; result.End = 40; }
            else if (avatar) { result.Space = 1; result.Begin = 0; result.End = 104; }
            else if (type == "[creature]") { result.Space = 7; result.Begin = 0; result.End = 139; }
            else if (type is "[artifact red]" or "[artifact blue]" or "[artifact green]")
            {
                result.Space = 7;
                result.Begin = 140;
                result.End = 188;
            }
            else
            {
                return result;
            }
        }

        result.Valid = true;
        return result;
    }

    public static bool CommerceNumber(string token, out uint value)
    {
        value = 0;
        if (string.IsNullOrEmpty(token) || token[0] == '-')
            return false;
        ulong parsed = 0;
        foreach (char ch in token)
        {
            if (ch is < '0' or > '9')
                return false;
            parsed = parsed * 10 + (uint)(ch - '0');
            if (parsed > int.MaxValue)
                return false;
        }
        value = (uint)parsed;
        return true;
    }

    public static ItemCommerce ReadItemCommerce(string text)
    {
        var result = new ItemCommerce();
        var tokens = ItemScriptTokens(text);
        if (tokens.Count == 0) return result;

        for (int i = 0; i < tokens.Count; i++)
        {
            string tag = tokens[i];
            if (tag == "[impossible contents]")
            {
                for (int j = i + 1; j < tokens.Count && tokens[j].StartsWith('`'); j++)
                {
                    if (tokens[j] is "`disjoint`" or "`[disjoint]`")
                        result.ImpossibleDisjoint = true;
                }
            }

            if (tag is "[price]" or "[value]" or "[durability]" or "[rarity]" or "[grade]")
            {
                if (i + 1 >= tokens.Count || !CommerceNumber(tokens[++i], out uint num))
                    return new ItemCommerce();
                switch (tag)
                {
                    case "[price]": result.Price = num; result.HasPrice = true; break;
                    case "[value]": result.Value = num; result.HasValue = true; break;
                    case "[durability]": result.Durability = num; break;
                    case "[rarity]": result.Rarity = num; break;
                    case "[grade]": result.Grade = num; break;
                }
            }
            else if (tag is "[attach type]" or "[equipment type]")
            {
                if (i + 1 >= tokens.Count) return new ItemCommerce();
                string v = tokens[++i];
                if (tag == "[attach type]") result.Attach = v;
                else result.EquipmentType = v;
            }
            else if (tag == "[need material]")
            {
                if (i + 2 >= tokens.Count ||
                    !CommerceNumber(tokens[i + 1], out uint mat) ||
                    !CommerceNumber(tokens[i + 2], out uint matCount) ||
                    mat == 0 || matCount == 0)
                {
                    return new ItemCommerce();
                }
                result.Material = mat;
                result.MaterialCount = matCount;
                i += 2;
            }
            else if (tag is "[cash]" or "[medal]" or "[finish point price]" or "[guild power war point]" or "[user power war point]")
            {
                if (i + 1 >= tokens.Count || !CommerceNumber(tokens[++i], out uint val))
                    return new ItemCommerce();
                if (val != 0)
                {
                    result.OtherCurrency = true;
                    if (tag == "[medal]")
                    {
                        result.Medal = val;
                    }
                    else
                    {
                        result.UnsupportedShopCurrency = true;
                        if (tag == "[finish point price]")
                            result.FinishPointPrice = true;
                    }
                }
            }
        }

        if (string.IsNullOrEmpty(result.Attach))
            result.Attach = "`[free]`";

        if (!result.HasValue && result.HasPrice)
        {
            result.Value = result.Price;
            result.HasValue = true;
        }
        result.Valid = result.Durability <= ushort.MaxValue && result.Rarity <= 5;
        return result;
    }

    public static bool CommerceProduct(uint unit, uint count, out uint total)
    {
        total = 0;
        ulong value = (ulong)unit * count;
        if (count == 0 || value > int.MaxValue) return false;
        total = (uint)value;
        return true;
    }

    public static bool ReadSellRate(string text, out uint rate)
    {
        rate = 0;
        var tokens = ItemScriptTokens(text);
        for (int i = 0; i + 1 < tokens.Count; i++)
        {
            if (tokens[i] == "[\uBE44\uC728]")
                return CommerceNumber(tokens[i + 1], out rate) && rate <= 1000;
        }
        return false;
    }

    public static bool ShopContainsItem(string text, uint key)
    {
        var tokens = ItemScriptTokens(text);
        bool selling = false;
        foreach (string token in tokens)
        {
            if (token == "[sell item]") { selling = true; continue; }
            if (token == "[/sell item]") { selling = false; continue; }
            if (selling && CommerceNumber(token, out uint id) && id == key)
                return true;
        }
        return false;
    }

    public static bool TownLoginArea(string text, out byte area)
    {
        area = 0;
        var tokens = ItemScriptTokens(text);
        uint current = uint.MaxValue;
        for (int i = 0; i < tokens.Count; i++)
        {
            if (tokens[i] == "[area]")
            {
                current = uint.MaxValue;
                if (i + 1 < tokens.Count && CommerceNumber(tokens[i + 1], out uint parsed))
                    current = parsed;
            }
            if (tokens[i] == "[/area]") current = uint.MaxValue;
            if (tokens[i] == "`[gate]`" && current <= byte.MaxValue)
            {
                area = (byte)current;
                return true;
            }
        }
        return false;
    }

    public static bool CanDestroyItem(ItemCommerce item) =>
        item.Valid && item.Attach is "`[free]`" or "`[trade]`" or "`[sealing]`" or "`[sealing trade]`";

    public static bool CanTransferItem(ItemCommerce item, bool isSealed) =>
        item.Valid && (item.Attach is "`[free]`" or "`[sealing trade]`" || (item.Attach == "`[sealing]`" && isSealed));

    /// <summary>
    /// 取物品用于出售/分解计价的价值：有 [value]/[price] 时用其值；称号缺失价格时按 0 处理；其余缺失价格返回 false。
    /// </summary>
    public static bool TryGetPricingValue(ItemCommerce item, out uint value)
    {
        if (item.HasValue)
        {
            value = item.Value;
            return true;
        }

        if (item.EquipmentType == "`[title name]`")
        {
            value = 0;
            return true;
        }

        value = 0;
        return false;
    }

    /// <summary>
    /// 计算 NPC 商店出售结算金币：对齐客户端与官服口径，仅禁止不可销毁道具及 [finish point price] != 0，
    /// 允许 [cash]/[medal] 等道具（如喇叭）及无 [price]/[value] 的可销毁道具以 0 金币出售。
    /// </summary>
    public static bool SellItemValue(ItemCommerce item, bool stackable, uint durability, uint count, uint rate, out uint gold)
    {
        gold = 0;
        if (!CanDestroyItem(item) || item.FinishPointPrice || rate > 1000)
            return false;
        if (!stackable && count != 1)
            return false;

        ulong unit = (ulong)item.Value * rate / 1000;
        if (!stackable && item.Durability != 0)
            unit = unit * Math.Min(durability, item.Durability) / item.Durability;
        if (unit > int.MaxValue)
            return false;
        return CommerceProduct((uint)unit, count, out gold);
    }

    public static string LowerPath(string value)
    {
        if (string.IsNullOrEmpty(value)) return string.Empty;
        var sb = new StringBuilder(value.Length);
        foreach (char ch in value)
            sb.Append(ch == '\\' ? '/' : char.ToLowerInvariant(ch));
        return sb.ToString();
    }

    public static bool FindListPath(string listText, uint wantedId, out string path)
    {
        var entries = ParseItemList(listText);
        if (entries.TryGetValue(wantedId, out string? found))
        {
            path = found;
            return true;
        }
        path = string.Empty;
        return false;
    }

    public static bool FindListId(string listText, string wantedPath, out ushort id)
    {
        id = 0;
        string normalized = LowerPath(wantedPath);
        foreach (var kv in ParseItemList(listText))
        {
            if (kv.Key <= ushort.MaxValue && LowerPath(kv.Value) == normalized)
            {
                id = (ushort)kv.Key;
                return true;
            }
        }
        return false;
    }

    /// <summary>
    /// 解析 PVF 本地化引用（如 &lt;4::key&gt;），返回客户端多字节编码结果 bytes（对应 pvf_localized_text.h）。
    /// </summary>
    public static bool PvfClientTextBytes(PvfReader pvf, string token, out byte[] clientBytes)
    {
        clientBytes = [];
        if (string.IsNullOrEmpty(token)) return false;
        if (token.Length >= 2 && token[0] == '`' && token[^1] == '`')
            token = token[1..^1];

        if (token.Length > 4 && token[0] == '<' && token[^1] == '>')
        {
            int sep = token.IndexOf("::", StringComparison.Ordinal);
            if (sep < 0) return false;
            uint id = 0;
            for (int i = 1; i < sep; i++)
            {
                char c = token[i];
                if (c is < '0' or > '9' || id > 6553) return false;
                id = id * 10 + (uint)(c - '0');
            }
            if (!FindListPath(pvf.ReadText("string.lst"), id, out string path))
                return false;

            string key = token.Substring(sep + 2, token.Length - sep - 3);
            if (pvf.StringPack is { Enabled: true } sp &&
                sp.TryLookup(path, key, out string localizedText) &&
                sp.TryEncodeForClient(localizedText, out byte[] localizedBytes))
            {
                clientBytes = localizedBytes;
                return true;
            }

            byte[] raw = pvf.Read(path);
            if (raw.Length == 0) return false;

            byte[] keyBytes = Encoding.ASCII.GetBytes(key + ">");
            int begin = 0;
            while (begin < raw.Length)
            {
                int end = begin;
                while (end < raw.Length && raw[end] != (byte)'\r' && raw[end] != (byte)'\n')
                    end++;

                if (end - begin >= keyBytes.Length &&
                    raw.AsSpan(begin, keyBytes.Length).SequenceEqual(keyBytes))
                {
                    var slice = raw.AsSpan(begin + keyBytes.Length, end - begin - keyBytes.Length);
                    byte[] transcoded = (pvf.StringPack ?? DefaultStringPack.Value).TranscodePvfOriginal(slice, out bool ok);
                    if (ok && transcoded.Length > 0 && Array.IndexOf(transcoded, (byte)0) < 0)
                    {
                        clientBytes = transcoded;
                        return true;
                    }
                    return false;
                }

                begin = end + 1;
            }
            return false;
        }

        return ClientText.EncodeClientText(token, 256, out clientBytes) && clientBytes.Length > 0;
    }

    public static bool PvfClientTextString(PvfReader pvf, string token, out string decodedText)
    {
        decodedText = string.Empty;
        return PvfClientTextBytes(pvf, token, out byte[] bytes) &&
               ClientText.DecodeClientText(bytes, out decodedText);
    }
}
