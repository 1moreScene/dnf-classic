using System.Text;

namespace Citris60.Server;

/// <summary>
/// 附魔消耗栏位坐标（对应 C++ proto/expert_requests.h EnchantPosition）。
/// </summary>
public struct EnchantPosition
{
    public byte Space;
    public ushort Slot;

    public EnchantPosition(byte space = 0, ushort slot = 0)
    {
        Space = space;
        Slot = slot;
    }
}

/// <summary>
/// 副职业附魔请求（对应 C++ proto/expert_requests.h TryEnchantRequest）。
/// </summary>
public sealed class TryEnchantRequest
{
    public byte Mode { get; set; }
    public uint Recipe { get; set; }
    public List<EnchantPosition> Items { get; set; } = [];
}

/// <summary>
/// 副职业分解机摆摊请求（对应 C++ proto/expert_requests.h DisjointStoreRequest）。
/// </summary>
public sealed class DisjointStoreRequest
{
    public string Title { get; set; } = string.Empty;
    public byte[] TitleBytes { get; set; } = [];
    public uint Fee { get; set; }
    public ushort X { get; set; }
    public ushort Y { get; set; }
}

/// <summary>
/// 副职业分解服务使用请求（对应 C++ proto/expert_requests.h DisjointServiceRequest）。
/// </summary>
public struct DisjointServiceRequest
{
    public ushort Owner;
    public ushort Slot;
    public byte Space;

    public DisjointServiceRequest(ushort owner = 0, ushort slot = 0, byte space = 0)
    {
        Owner = owner;
        Slot = slot;
        Space = space;
    }
}

/// <summary>
/// 玩家邮件单个物品附件请求（对应 C++ proto/mail_request.h MailItemRequest）。
/// </summary>
public struct MailItemRequest
{
    public byte Space;
    public ushort Slot;
    public uint Item;
    public uint Count;
}

/// <summary>
/// 玩家发信请求（对应 C++ proto/mail_request.h PlayerMailRequest）。
/// </summary>
public sealed class PlayerMailRequest
{
    public string Recipient { get; set; } = string.Empty;
    public byte[] RecipientBytes { get; set; } = [];
    public string Body { get; set; } = string.Empty;
    public uint Gold { get; set; }
    public List<MailItemRequest> Items { get; set; } = [];
}

/// <summary>
/// 组队/PVP P2P 地址广播成员快照数据（用于解耦构建 PARTY_IPINFO 通知帧）。
/// </summary>
public readonly record struct PeerAddressMember(
    ushort ActorId,
    long AccountId,
    PeerAddress Network,
    byte Stamina);

/// <summary>
/// 通用请求包解析器与核心基础包构建函数集合
/// （对应 commerce_requests.h / expert_requests.h / item_lock_packets.h / mail_request.h / peer_packets.h / select_character.h）。
/// </summary>
public static class RequestPackets
{
    public delegate bool PeerMemberSnapshotFunc<in THandle>(
        THandle member,
        out ushort actorId,
        out long accountId,
        out PeerAddress network,
        out byte stamina);

    #region commerce_requests.h

    /// <summary>
    /// 校验解密后的 Citris 商业命令长度（允许精确长度或零填充的 16 字节 AES 块尾）。
    /// </summary>
    public static bool CommerceRequestLength(byte[] body, int length) =>
        body is not null && CommerceRequestLength(body.AsSpan(), length);

    public static bool CommerceRequestLength(ReadOnlySpan<byte> body, int length)
    {
        if (length < 0 || body.Length < length)
            return false;

        int padded = (length + 15) & ~15;
        if (body.Length != length && body.Length != padded)
            return false;

        for (int i = length; i < body.Length; i++)
        {
            if (body[i] != 0)
                return false;
        }
        return true;
    }

    #endregion

    #region expert_requests.h

    /// <summary>
    /// 校验副职业请求包长度（允许精确长度或零填充至 16 字节）。
    /// </summary>
    public static bool ExpertRequestLength(byte[] body, int length) =>
        body is not null && ExpertRequestLength(body.AsSpan(), length);

    public static bool ExpertRequestLength(ReadOnlySpan<byte> body, int length)
    {
        if (length < 0 || body.Length < length)
            return false;
        int padded = (length + 15) & ~15;
        if (body.Length != length && body.Length != padded)
            return false;

        for (int i = length; i < body.Length; i++)
        {
            if (body[i] != 0)
                return false;
        }
        return true;
    }

    public static ushort ExpertRequestWord(ReadOnlySpan<byte> body, int at) =>
        (ushort)(body[at] | (body[at + 1] << 8));

    public static uint ExpertRequestDword(ReadOnlySpan<byte> body, int at) =>
        (uint)ExpertRequestWord(body, at) | ((uint)ExpertRequestWord(body, at + 2) << 16);

    public static bool ReadTryEnchantRequest(byte[] body, out TryEnchantRequest result) =>
        ReadTryEnchantRequest(body is null ? ReadOnlySpan<byte>.Empty : body.AsSpan(), out result);

    public static bool ReadTryEnchantRequest(ReadOnlySpan<byte> body, out TryEnchantRequest result)
    {
        result = new TryEnchantRequest();
        if (body.IsEmpty || body[0] > 2)
            return false;

        var parsed = new TryEnchantRequest { Mode = body[0] };
        if (parsed.Mode == 2)
        {
            if (!ExpertRequestLength(body, 1))
                return false;
        }
        else
        {
            if (body.Length < 6)
                return false;

            int count = body[5];
            int totalLen = 6 + count * 3;
            if (!ExpertRequestLength(body, totalLen))
                return false;

            parsed.Recipe = ExpertRequestDword(body, 1);
            if (parsed.Recipe == 0 || parsed.Recipe > int.MaxValue)
                return false;

            parsed.Items.Capacity = count;
            for (int i = 6; i < totalLen; i += 3)
                parsed.Items.Add(new EnchantPosition(body[i], ExpertRequestWord(body, i + 1)));

            if (parsed.Mode == 0 && parsed.Items.Count != 1)
                return false;
        }

        result = parsed;
        return true;
    }

    public static bool ReadDisjointStoreRequest(byte[] body, out DisjointStoreRequest result) =>
        ReadDisjointStoreRequest(body is null ? ReadOnlySpan<byte>.Empty : body.AsSpan(), out result);

    public static bool ReadDisjointStoreRequest(ReadOnlySpan<byte> body, out DisjointStoreRequest result)
    {
        result = new DisjointStoreRequest();
        if (body.Length < 12)
            return false;

        uint size = ExpertRequestDword(body, 0);
        if (size > 256 || !ExpertRequestLength(body, 12 + (int)size))
            return false;

        ReadOnlySpan<byte> rawTitle = body.Slice(4, (int)size);
        if (rawTitle.IndexOf((byte)0) >= 0)
            return false;

        int offset = 4 + (int)size;
        uint fee = ExpertRequestDword(body, offset);
        ushort x = ExpertRequestWord(body, offset + 4);
        ushort y = ExpertRequestWord(body, offset + 6);
        if (fee > int.MaxValue)
            return false;

        string titleText = ClientText.DecodeClientText(rawTitle, out string decoded)
            ? decoded
            : Encoding.Latin1.GetString(rawTitle);

        result = new DisjointStoreRequest
        {
            Title = titleText,
            TitleBytes = rawTitle.ToArray(),
            Fee = fee,
            X = x,
            Y = y,
        };
        return true;
    }

    public static bool ReadDisjointServiceRequest(byte[] body, out DisjointServiceRequest result) =>
        ReadDisjointServiceRequest(body is null ? ReadOnlySpan<byte>.Empty : body.AsSpan(), out result);

    public static bool ReadDisjointServiceRequest(ReadOnlySpan<byte> body, out DisjointServiceRequest result)
    {
        result = default;
        if (!ExpertRequestLength(body, 5))
            return false;

        result = new DisjointServiceRequest(
            ExpertRequestWord(body, 0),
            ExpertRequestWord(body, 2),
            body[4]);
        return true;
    }

    #endregion

    #region item_lock_packets.h

    public static byte[] BuildItemLockList(IReadOnlyList<ItemLockState> rows)
    {
        if (rows is null || rows.Count == 0)
        {
            var empty = new ByteBuffer(2);
            empty.U16(0);
            return empty.Raw();
        }

        var outBuf = new ByteBuffer(2 + rows.Count * 8);
        outBuf.U16((ushort)rows.Count);
        for (int i = 0; i < rows.Count; i++)
        {
            ItemLockState row = rows[i];
            outBuf.U8(row.Space);
            outBuf.U16(row.Slot);
            outBuf.U8(row.State);
            if (row.State == 2)
                outBuf.U32(row.Remaining);
        }
        return outBuf.Raw();
    }

    #endregion

    #region mail_request.h

    public static bool ReadPlayerMailRequest(byte[] bytes, bool multiple, out PlayerMailRequest result) =>
        ReadPlayerMailRequest(bytes is null ? ReadOnlySpan<byte>.Empty : bytes.AsSpan(), multiple, out result);

    public static bool ReadPlayerMailRequest(ReadOnlySpan<byte> bytes, bool multiple, out PlayerMailRequest result)
    {
        result = new PlayerMailRequest();
        int at = 0;
        var parsed = new PlayerMailRequest();

        if (!TryReadBoundedWireBytes(bytes, ref at, limit: 30, out ReadOnlySpan<byte> recipientRaw) ||
            recipientRaw.IsEmpty)
        {
            return false;
        }

        if (!ClientText.DecodeClientText(recipientRaw, out string recipientName) || string.IsNullOrEmpty(recipientName))
            return false;

        parsed.Recipient = recipientName;
        parsed.RecipientBytes = recipientRaw.ToArray();

        if (bytes.Length - at < 4)
            return false;

        parsed.Gold = BinaryHelpers.RdU32(bytes.Slice(at, 4));
        at += 4;
        if (parsed.Gold > int.MaxValue)
            return false;

        int count = 1;
        if (multiple)
        {
            if (at == bytes.Length)
                return false;
            count = bytes[at++];
            if (count is < 2 or > 10)
                return false;
        }

        for (int i = 0; i < count; i++)
        {
            if (bytes.Length - at < 11)
                return false;

            var item = new MailItemRequest
            {
                Space = bytes[at],
                Slot = BinaryHelpers.RdU16(bytes.Slice(at + 1, 2)),
                Item = BinaryHelpers.RdU32(bytes.Slice(at + 3, 4)),
                Count = BinaryHelpers.RdU32(bytes.Slice(at + 7, 4)),
            };
            at += 11;

            if (item.Item == 0)
            {
                if (multiple || item.Space != 0 || item.Slot != 0 || item.Count != 0)
                    return false;
                continue;
            }

            if (item.Count == 0 || item.Count > int.MaxValue)
                return false;

            for (int p = 0; p < parsed.Items.Count; p++)
            {
                if (parsed.Items[p].Space == item.Space && parsed.Items[p].Slot == item.Slot)
                    return false;
            }

            parsed.Items.Add(item);
        }

        if (!TryReadBoundedWireBytes(bytes, ref at, limit: 512, out ReadOnlySpan<byte> bodyRaw) ||
            !ClientText.DecodeClientText(bodyRaw, out string decodedBody) ||
            bytes.Length - at < 4)
        {
            return false;
        }

        parsed.Body = decodedBody;
        if (BinaryHelpers.RdU32(bytes.Slice(at, 4)) != 0)
            return false;
        at += 4;

        int padded = (at + 15) & ~15;
        if (bytes.Length != at && bytes.Length != padded)
            return false;

        for (int i = at; i < bytes.Length; i++)
        {
            if (bytes[i] != 0)
                return false;
        }

        if (parsed.Items.Count == 0 && parsed.Gold == 0 && string.IsNullOrEmpty(parsed.Body))
            return false;

        result = parsed;
        return true;
    }

    public static uint PlayerMailPostage(uint gold, int attachments)
    {
        uint fee = (uint)Math.Min(10_000UL, (ulong)gold * 5 / 100);
        return 100u + (uint)Math.Max(0, attachments) * 1000u + fee;
    }

    private static bool TryReadBoundedWireBytes(
        ReadOnlySpan<byte> bytes,
        ref int at,
        uint limit,
        out ReadOnlySpan<byte> slice)
    {
        slice = default;
        if (bytes.Length - at < 4)
            return false;

        uint count = BinaryHelpers.RdU32(bytes.Slice(at, 4));
        at += 4;
        if (count >= limit || count > (uint)(bytes.Length - at))
            return false;

        slice = bytes.Slice(at, (int)count);
        at += (int)count;
        return slice.IndexOf((byte)0) < 0;
    }

    #endregion

    #region peer_packets.h

    public static WireFrame BuildPeerAddresses(IEnumerable<PeerAddressMember> members)
    {
        var rows = new ByteBuffer();
        byte count = 0;

        if (members is not null)
        {
            foreach (PeerAddressMember member in members)
            {
                if (!member.Network.Valid() || member.AccountId <= 0 || member.AccountId > uint.MaxValue)
                    continue;

                rows.U16(member.ActorId);
                rows.U32(member.Network.InnerIp);
                rows.U32(member.Network.OuterIp);
                rows.U16(member.Network.Port);
                rows.U32((uint)member.AccountId);
                rows.U8(member.Network.Nat);
                rows.U32(member.Network.Mtu);
                rows.U8(member.Stamina);
                count++;
                if (count == byte.MaxValue)
                    break;
            }
        }

        var body = new ByteBuffer(1 + rows.Size);
        body.U8(count);
        body.Append(rows.Raw());

        return new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.PARTY_IPINFO,
            Body = body.Raw(),
        };
    }

    public static WireFrame BuildPeerAddresses<THandle>(
        IEnumerable<THandle> members,
        PeerMemberSnapshotFunc<THandle> snapshot)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        var list = new List<PeerAddressMember>();
        if (members is not null)
        {
            foreach (THandle handle in members)
            {
                if (snapshot(handle, out ushort actorId, out long accountId, out PeerAddress net, out byte stamina))
                    list.Add(new PeerAddressMember(actorId, accountId, net, stamina));
            }
        }
        return BuildPeerAddresses(list);
    }

    #endregion

    #region select_character.h

    /// <summary>
    /// 构造选角成功响应包体（SELECT_CHARACTER OK，对应 C++ proto/select_character.h BuildSelectCharacterOk）。
    /// </summary>
    public static byte[] BuildSelectCharacterOk(
        CharacterRecord character,
        ushort actorId,
        uint cera,
        IEnumerable<(ushort Kind, long ExpiresAt)>? premiums,
        IReadOnlyDictionary<byte, byte[]>? completed,
        long? nowUnixSeconds = null)
    {
        long now = nowUnixSeconds ?? DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var activePremiums = new List<(byte Kind, uint Seconds)>();
        if (premiums is not null)
        {
            foreach ((ushort kind, long expiresAt) in premiums)
            {
                ushort citrisKind = kind == 256 ? (ushort)43 : kind;
                uint seconds = expiresAt <= now ? 0u : (uint)Math.Min((long)int.MaxValue, expiresAt - now);
                if (citrisKind < 45 && seconds > 0)
                    activePremiums.Add(((byte)citrisKind, seconds));
            }
        }

        return BuildSelectCharacterOk(character, actorId, cera, activePremiums, completed);
    }

    public static byte[] BuildSelectCharacterOk(
        CharacterRecord character,
        ushort actorId,
        uint cera,
        IReadOnlyList<(byte Kind, uint Seconds)>? activePremiums,
        IReadOnlyDictionary<byte, byte[]>? completed)
    {
        ArgumentNullException.ThrowIfNull(character);

        var outBuf = new ByteBuffer(256);
        outBuf.U8(1);
        outBuf.U32((uint)character.CharacterId);
        outBuf.U32(0);
        outBuf.U16(actorId);
        outBuf.U16(character.UsedFatigue);
        outBuf.U16(character.MaxFatigue);
        outBuf.U16(character.FatigueBuff);

        int premCount = activePremiums is null ? 0 : Math.Min(byte.MaxValue, activePremiums.Count);
        outBuf.U8((byte)premCount);
        for (int i = 0; i < premCount; i++)
        {
            (byte kind, uint seconds) = activePremiums![i];
            outBuf.U8(kind);
            outBuf.U32(seconds);
        }

        outBuf.U32(cera);

        for (int i = 0; i < 10; i++)
        {
            if (i < character.Quests.Count)
            {
                outBuf.U16(character.Quests[i].Id);
                outBuf.U32(character.Quests[i].Progress);
            }
            else
            {
                outBuf.U16(0xFFFF);
                outBuf.U32(0xFFFF);
            }
        }

        if (completed is null || completed.Count == 0)
        {
            outBuf.U8(0);
        }
        else
        {
            // 按分组键升序排列，严格对齐 C++ std::map<uint8_t, std::array<uint8_t, 64>>
            var orderedBlocks = completed.OrderBy(static kv => kv.Key).ToList();
            outBuf.U8((byte)orderedBlocks.Count);
            foreach (var block in orderedBlocks)
            {
                byte[] bits = block.Value ?? [];
                outBuf.U8(block.Key);
                outBuf.U32((uint)bits.Length);
                outBuf.Append(bits);
            }
        }

        outBuf.U8(character.Town);
        outBuf.U8(character.TutorialCompleted ? (byte)1 : (byte)0);
        outBuf.U8((byte)character.CompletedModules.Count);
        foreach (byte module in character.CompletedModules)
            outBuf.U8(module);

        outBuf.U16(0);
        outBuf.U16(0);
        return outBuf.Raw();
    }

    #endregion

    #region 基础会话与按键映射辅助包（session_packets.cpp / key_bindings.h）

    public const int CitrisKeyBindingBytes = 154;

    private static ReadOnlySpan<byte> DefaultGameSettings =>
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x03, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    private static ReadOnlySpan<ushort> DefaultKeyMap =>
    [
        0x0002, 0x0000, 0x0003, 0x0001, 0x004E, 0x0039, 0x0050, 0x000D,
        0x004C, 0x0043, 0x0041, 0x003F, 0x0045, 0x0047, 0x004B, 0x004A,
        0x0044, 0x004F, 0x0048, 0x004D, 0x0037, 0x0049, 0x003A, 0x003C,
        0x003D, 0x003E, 0x0051, 0x0052, 0x0053, 0x0054, 0x0055, 0x0056,
        0x002E, 0x002F, 0x0030, 0x0031, 0x0032, 0x0033, 0x0004, 0x001F,
        0x003B, 0x0057, 0x0086, 0x006C, 0x0034, 0x0035, 0x0036, 0x002D,
        0x001A, 0x0046, 0x0068, 0x0069, 0x0042, 0x001B, 0x006A, 0x0086,
        0x0086, 0x001D, 0x0038, 0x0086, 0x0086, 0x0016, 0x0040, 0x0086,
        0x0086, 0x0086,
    ];

    public static bool ValidKeyBindings(ReadOnlySpan<byte> keys)
        => KeyBindingRules.ValidKeyBindings(keys);

    public static bool ParseKeyBindings(ReadOnlySpan<byte> body, out byte[] keys)
        => KeyBindingRules.ParseKeyBindings(body, out keys);

    public static byte[] BuildLoginOk(byte channelType, ServerConfig config, uint account)
    {
        var outBuf = new ByteBuffer(48);
        outBuf.U8(1);
        outBuf.U8(0);
        outBuf.U8(4);
        outBuf.U8(channelType);
        outBuf.U8(1);
        outBuf.U8(0);
        outBuf.U32(account);

        string host = string.IsNullOrEmpty(config.RelayHost) ? config.AdvertisedHost : config.RelayHost;
        byte[] hostBytes = Encoding.ASCII.GetBytes(host ?? string.Empty);
        outBuf.U32((uint)hostBytes.Length);
        outBuf.Append(hostBytes);
        outBuf.U32(config.RelayTcpPort);
        outBuf.U32(config.RelayUdpPort);
        outBuf.AppendZeros(8);
        return outBuf.Raw();
    }

    public static byte[] BuildGameOptions(ReadOnlySpan<byte> saved, ReadOnlySpan<byte> keys = default)
    {
        var outBuf = new ByteBuffer(256);
        outBuf.U32(84);
        if (saved.Length == 84)
            outBuf.Append(saved);
        else
            outBuf.Append(DefaultGameSettings);

        if (ValidKeyBindings(keys))
        {
            outBuf.U32((uint)keys.Length);
            outBuf.Append(keys);
        }
        else
        {
            ReadOnlySpan<ushort> keyMap = DefaultKeyMap;
            outBuf.U32((uint)(keyMap.Length * sizeof(ushort)));
            for (int i = 0; i < keyMap.Length; i++)
                outBuf.U16(keyMap[i]);
        }
        return outBuf.Raw();
    }

    public static byte[] BuildCommandOk() => [1];
    public static byte[] BuildTownInit130Empty() => [1, 0];
    public static byte[] BuildModuleConfirmEmpty() => [0];

    public static byte[] BuildUserState(ushort actorId, byte state)
    {
        var outBuf = new ByteBuffer(4);
        outBuf.U8(1);
        outBuf.U16(actorId);
        outBuf.U8(state);
        return outBuf.Raw();
    }

    public static byte[] BuildUserArea(ushort actorId, byte town, byte area, ushort x, ushort y, byte direction)
    {
        var outBuf = new ByteBuffer(10);
        outBuf.U16(actorId);
        outBuf.U8(town);
        outBuf.U8(area);
        outBuf.U16(x);
        outBuf.U16(y);
        outBuf.U8(direction);
        outBuf.U8(3);
        return outBuf.Raw();
    }

    public static byte[] BuildAreaUsers(ushort actorId, byte town, byte area, ushort x, ushort y, byte direction)
    {
        var outBuf = new ByteBuffer(12);
        outBuf.U8(town);
        outBuf.U8(area);
        outBuf.U16(1);
        outBuf.U16(actorId);
        outBuf.U16(x);
        outBuf.U16(y);
        outBuf.U8(direction);
        outBuf.U8(3);
        return outBuf.Raw();
    }

    #endregion
}
