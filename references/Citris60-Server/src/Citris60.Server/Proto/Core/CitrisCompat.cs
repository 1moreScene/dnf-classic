using System.Text;

namespace Citris60.Server;

/// <summary>
/// 前端接入协议画像：CitrisCore 为 Citris 核心协议，Hf2009 为 17001 兼容前端，Citris2009 为 17002 原版客户端前端。
/// </summary>
public enum FrontendProfile : byte
{
    CitrisCore = 0,
    Hf2009 = 1,
    Citris2009 = 2,
}

/// <summary>
/// 当前会话工作线程/异步上下文绑定的下行包编码转换状态。
/// </summary>
public sealed class FrontendEncodeState
{
    public FrontendProfile Profile { get; set; } = FrontendProfile.CitrisCore;
    public bool PartyEventExperienceField { get; set; }

    /// <summary>
    /// CitrisCore 与原版 Citris2009 客户端均支持 module 30 新手引导副本闭环；仅 Hf2009 跳过。
    /// </summary>
    public bool SupportsBootstrapTutorial => Profile is FrontendProfile.CitrisCore or FrontendProfile.Citris2009;
}

/// <summary>
/// 作用域化前端编码状态绑定器（基于 [ThreadStatic] + AsyncLocal 栈节点保存并恢复前序状态，完整兼容嵌套 null 原始发包与异步流转）。
/// </summary>
public sealed class ScopedFrontendEncodeState : IDisposable
{
    internal sealed record ScopeNode(FrontendEncodeState? State, ScopeNode? Previous);

    [ThreadStatic]
    private static ScopeNode? t_currentNode;

    private static readonly AsyncLocal<ScopeNode?> s_asyncNode = new();

    private readonly ScopeNode? _previousThreadNode;
    private readonly ScopeNode? _previousAsyncNode;
    private int _disposed;

    public ScopedFrontendEncodeState(FrontendEncodeState? state)
    {
        _previousThreadNode = t_currentNode;
        _previousAsyncNode = s_asyncNode.Value;
        var next = new ScopeNode(state, _previousThreadNode ?? _previousAsyncNode);
        t_currentNode = next;
        s_asyncNode.Value = next;
    }

    internal static FrontendEncodeState? Current =>
        (t_currentNode ?? s_asyncNode.Value)?.State;

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
        {
            t_currentNode = _previousThreadNode;
            s_asyncNode.Value = _previousAsyncNode;
        }
    }
}

/// <summary>
/// 27002 在线 GM 控制口单行 JSON 请求数据模型。
/// </summary>
public sealed class GmControlRequest
{
    public long AccountId { get; set; }
    public long CharacterId { get; set; }
    public string Command { get; set; } = string.Empty;
}

/// <summary>
/// HF2009 / Citris2009 入口握手会话（处理 11 / 5 / 9 / 1 号入口帧，对应 C++ Hf2009EntranceSession）。
/// </summary>
public sealed class Hf2009EntranceSession
{
    private static readonly string[] ServerGroupTypes =
    [
        "cain", "diregie", "siroco", "prey", "casillas",
        "hilder", "ruke", "seria", "anton", "roxy", "bakal", "ozma",
    ];

    private readonly byte[] _key = new byte[32];
    private readonly byte[] _token = new byte[16];
    private uint _id9Count;
    private uint _id1Count;
    private readonly bool _nativeCitris;

    public Hf2009EntranceSession(bool nativeCitris = false)
    {
        _nativeCitris = nativeCitris;
        "20090629 00002"u8.CopyTo(_key);
        "KRDNF60-LOCAL123"u8.CopyTo(_token);
    }

    public static bool IsEntranceId(ushort protocolId) =>
        protocolId is 11 or 5 or 9 or 1;

    public bool Handle(
        WireFrame request,
        string advertisedHost,
        ushort advertisedPort,
        byte[] channelScript,
        out byte[] encodedReply) =>
        Handle(request, advertisedHost, advertisedPort, channelScript.AsSpan(), out encodedReply);

    public bool Handle(
        WireFrame request,
        string advertisedHost,
        ushort advertisedPort,
        ReadOnlySpan<byte> channelScript,
        out byte[] encodedReply)
    {
        encodedReply = [];
        if (request is null)
            return false;

        switch (request.ProtocolId)
        {
            case 11:
            {
                var payload = new ByteBuffer(36);
                payload.U32(0);
                payload.Append(_key);
                encodedReply = EncodeEntranceFrame(12, payload.Raw());
                return true;
            }

            case 5:
            {
                var plain = new ByteBuffer(20);
                plain.U32(_nativeCitris ? 0u : 1u);
                plain.Append(_token);
                byte[] encrypted = Aes128Ecb.EncryptPadded(plain.Raw(), _key);
                if (encrypted.Length == 0)
                    return false;
                encodedReply = EncodeEntranceFrame(6, encrypted);
                return true;
            }

            case 9:
            {
                _id9Count++;
                byte[] plain;
                if (_id9Count == 1)
                {
                    plain = channelScript.ToArray();
                }
                else
                {
                    var elem = new ByteBuffer(20);
                    elem.U16(1);
                    elem.U16(0);
                    elem.U32(5);
                    elem.U32(100);
                    elem.U32(0);
                    elem.U32(0);
                    plain = EncodeEntranceFrame(9, elem.Raw());
                }

                byte[] encrypted = Aes128Ecb.EncryptPadded(plain, _key);
                byte[] compressed = ZStream.Deflate(encrypted);
                if (compressed.Length == 0)
                    return false;
                encodedReply = EncodeEntranceFrame(10, compressed);
                return true;
            }

            case 1:
            {
                _id1Count++;
                byte[] groups = Pad80(BuildHf2009ServerGroups(advertisedHost, advertisedPort));
                byte[] encrypted = Aes128Ecb.EncryptPadded(groups, _key);
                byte[] compressed = ZStream.Deflate(encrypted);
                if (compressed.Length == 0)
                    return false;
                encodedReply = EncodeEntranceFrame(3, compressed);
                return true;
            }

            default:
                return false;
        }
    }

    private static byte[] EncodeEntranceFrame(byte protocolId, ReadOnlySpan<byte> payload)
    {
        var outBuf = new ByteBuffer(11 + payload.Length);
        outBuf.U8(0);
        outBuf.U8(protocolId);
        outBuf.U32((uint)(11 + payload.Length));
        outBuf.U32(0);
        outBuf.U8(1);
        if (!payload.IsEmpty)
            outBuf.Append(payload);
        return outBuf.Raw();
    }

    private static byte[] Pad80(byte[] data)
    {
        int rem = data.Length % 80;
        if (rem == 0)
            return data;

        byte[] padded = new byte[data.Length + (80 - rem)];
        Buffer.BlockCopy(data, 0, padded, 0, data.Length);
        return padded;
    }

    private static byte[] BuildHf2009ServerGroups(string host, ushort _ /*port*/)
    {
        var outBuf = new ByteBuffer(4 + 12 * 72);
        outBuf.U32(12);
        byte[] hostRaw = Encoding.ASCII.GetBytes(host ?? string.Empty);

        foreach (string name in ServerGroupTypes)
        {
            Span<byte> serverName = stackalloc byte[20];
            serverName.Clear();
            byte[] nameBytes = Encoding.ASCII.GetBytes(name);
            int nameLen = Math.Min(nameBytes.Length, serverName.Length - 1);
            nameBytes.AsSpan(0, nameLen).CopyTo(serverName);
            outBuf.Append(serverName);
            outBuf.U32(1);

            Span<byte> channelName = stackalloc byte[20];
            channelName.Clear();
            channelName[0] = (byte)'1';
            outBuf.Append(channelName);
            outBuf.U32(100);
            outBuf.U32(5);

            Span<byte> ipBytes = stackalloc byte[16];
            ipBytes.Clear();
            int ipLen = Math.Min(hostRaw.Length, ipBytes.Length - 1);
            hostRaw.AsSpan(0, ipLen).CopyTo(ipBytes);
            outBuf.Append(ipBytes);
            outBuf.U32(0);
        }

        return outBuf.Raw();
    }
}

/// <summary>
/// HF2009 / Citris2009 兼容栈（密钥派生、上下行协议双向适配与 GM 控制口 JSON 编解码，对应 C++ proto/citris_compat.{h,cpp}）。
/// </summary>
public static class CitrisCompat
{
    private static readonly string[] Hf2009KeyStrings =
    [
        "0214799992158780", "1214670882044781", "2214528773140782", "3214398662149783",
        "4214278552191784", "5219178442142785", "6214978332143986", "7314078222145287",
        "8204478112146708", "9215878002147999", "0214238552191784", "8219148442132785",
        "7214928332123986", "6314018222115287", "1204488112196708", "2215898002167999",
    ];

    private static ReadOnlySpan<ushort> Hf2009KeyOffsets =>
    [
        9, 40, 71, 102, 133, 164, 195, 226, 257, 288, 325, 356, 387, 418, 449, 480,
    ];

    private static ReadOnlySpan<byte> Hf2009KeyConsts =>
    [
        5, 2, 4, 2, 0, 7, 2, 6, 3, 2, 2, 0, 7, 2, 6, 3,
    ];

    public static FrontendEncodeState? CurrentFrontendEncodeState =>
        ScopedFrontendEncodeState.Current;

    public static byte[] DeriveHf2009ClientKey(uint index)
    {
        byte[] key = new byte[16];
        DeriveHf2009ClientKey(index, key);
        return key;
    }

    public static void DeriveHf2009ClientKey(uint index, byte[] outKey)
    {
        ArgumentNullException.ThrowIfNull(outKey);
        DeriveHf2009ClientKey(index, outKey.AsSpan());
    }

    public static void DeriveHf2009ClientKey(uint index, Span<byte> outKey)
    {
        if (outKey.Length < 16)
            throw new ArgumentException("outKey must be at least 16 bytes.", nameof(outKey));

        ReadOnlySpan<ushort> offs = Hf2009KeyOffsets;
        ReadOnlySpan<byte> consts = Hf2009KeyConsts;
        for (int j = 0; j < 16; j++)
        {
            int slot = offs[j] / 32;
            int ch = offs[j] % 32;
            byte src = ch < 16 ? (byte)Hf2009KeyStrings[slot][ch] : (byte)0;
            outKey[j] = (byte)((src + index + consts[j]) & 0xFF);
        }
    }

    public static bool DecryptHf2009Command(byte[] body, uint keyIndex = 0) =>
        body is not null && DecryptHf2009Command(body.AsSpan(), keyIndex);

    public static bool DecryptHf2009Command(Span<byte> body, uint keyIndex = 0)
    {
        if (body.IsEmpty)
            return true;
        if ((body.Length % 16) != 0)
            return false;

        Span<byte> key = stackalloc byte[16];
        DeriveHf2009ClientKey(keyIndex, key);
        using var aes = new Aes128Ecb();
        return aes.Ok && aes.SetKey(key) && aes.Decrypt(body);
    }

    public static byte[] BuildHf2009LoginOk() =>
        [1, 0, 4, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    public static bool AdaptFrontendCommand(
        FrontendProfile profile,
        WireFrame frame,
        bool alreadyLoggedIn,
        out WireFrame immediateReply,
        out bool skipDispatch)
    {
        skipDispatch = false;
        immediateReply = new WireFrame();
        if (frame is null)
            return false;

        if (profile == FrontendProfile.CitrisCore || frame.Type != 1)
            return true;

        ushort opcode = frame.ProtocolId;
        if (opcode == 0)
        {
            // CHECK 心跳包直接由前端传输层吸收
            skipDispatch = true;
            return true;
        }

        if (opcode == 1)
        {
            if (alreadyLoggedIn)
            {
                immediateReply = new WireFrame
                {
                    Type = 1,
                    ProtocolId = 1,
                    Body = BuildHf2009LoginOk(),
                };
                skipDispatch = true;
                return true;
            }

            if (frame.Body.Length < 2)
                return false;

            // HF2009 / Citris2009 在账号字符串前带有 2 字节保留位
            frame.Body = frame.Body[2..];
            return true;
        }

        if (profile != FrontendProfile.Citris2009)
            return true;

        // Citris 2009 任务命令：补齐 Citris 服务端期望的前置 u16 命令号
        if (opcode is >= 33 and <= 36)
        {
            int payloadSize = opcode is 33 or 34 ? 2 : (opcode == 35 ? 3 : 6);
            int paddedSize = ((payloadSize + 15) / 16) * 16;
            if (frame.Body.Length != paddedSize || !IsZeroSlice(frame.Body, payloadSize))
                return false;

            byte[] adapted = new byte[2 + payloadSize];
            BinaryHelpers.WrU16(adapted, 0, opcode);
            Buffer.BlockCopy(frame.Body, 0, adapted, 2, payloadSize);
            frame.Body = adapted;
            return true;
        }

        // Citris 2009 商店出售：补齐 Citris 服务端期望的 u32(space + slot + count) 校验和
        if (opcode == 24)
        {
            if (frame.Body.Length != 16 || !IsZeroSlice(frame.Body, 5))
                return false;

            byte space = frame.Body[0];
            ushort slot = BinaryHelpers.RdU16(frame.Body, 1);
            ushort count = BinaryHelpers.RdU16(frame.Body, 3);
            byte[] adapted = new byte[9];
            Buffer.BlockCopy(frame.Body, 0, adapted, 0, 5);
            BinaryHelpers.WrU32(adapted, 5, (uint)space + slot + count);
            frame.Body = adapted;
            return true;
        }

        // Citris 2009 单技能树学习与快捷键移动：前插 tree = 0
        if (opcode is 30 or 31)
        {
            int payloadSize = opcode == 30 ? 2 : 1;
            if (frame.Body.Length != 16 || !IsZeroSlice(frame.Body, payloadSize))
                return false;

            byte[] adapted = new byte[1 + payloadSize];
            adapted[0] = 0;
            Buffer.BlockCopy(frame.Body, 0, adapted, 1, payloadSize);
            frame.Body = adapted;
            return true;
        }

        // Citris 2009 商城购买 / 赠送（CMD 67 = 0x43）：
        // 客户端发包（DNF.exe 0x00A891D7 单件 / 0x00A82AC4 批量与赠送）每条商品均不含 1 字节 payment 字段，
        // 统一在每行商品前插入 payment = 0 转为 CitrisCore 内部布局；畸形包交由 Handle_BUY_CERASHOP_ITEM 回失败包解锁 UI。
        if (opcode == (ushort)ClientCommand.BUY_CERASHOP_ITEM)
        {
            AdaptCitrisCashPurchaseCommand(frame);
            return true;
        }

        // Citris 2009 快捷键保存（CMD 211）：客户端固定发送 u32(130) + 65*u16 键位（共 134 字节，或 AES 对齐 144 字节）
        if (opcode == 211)
        {
            const int citrisKeyBytes = 130;
            const int citrisPayload = 4 + citrisKeyBytes;
            const int citrisPadded = ((citrisPayload + 15) / 16) * 16;
            if ((frame.Body.Length == citrisPayload ||
                 (frame.Body.Length == citrisPadded && IsZeroSlice(frame.Body, citrisPayload))) &&
                BinaryHelpers.RdU32(frame.Body, 0) == citrisKeyBytes)
            {
                byte[] adapted = new byte[4 + KeyBindingRules.CitrisKeyBindingBytes];
                BinaryHelpers.WrU32(adapted, 0, (uint)KeyBindingRules.CitrisKeyBindingBytes);
                Buffer.BlockCopy(frame.Body, 4, adapted, 4, citrisKeyBytes);
                // 补齐第 66 个扩展键槽为未绑定哨兵 0x0086，其余扩展尾字节置 0
                BinaryHelpers.WrU16(adapted, 4 + citrisKeyBytes, 0x0086);
                frame.Body = adapted;
                return true;
            }
        }

        // Citris 2009 (20090629) 客户端命令枚举在 222+ 段比内部核心枚举少 5 个枚举位：
        // 精确重映射有效业务命令，并将客户端独有上报/反外挂/基地命令拦截至安全空分支，严防串台误触副职业放弃或双天赋切换！
        if (opcode >= 222)
        {
            frame.ProtocolId = opcode switch
            {
                222 => (ushort)ClientCommand.UDP_CHARACTERISTIC,
                223 => (ushort)ClientCommand.LETHE_RESET_SKILL,
                224 => (ushort)ClientCommand.DISGUISE_REQUEST,
                225 => (ushort)ClientCommand.DISGUISE_CANCEL,
                229 => (ushort)ClientCommand.USE_VENDING_MACHINE,
                236 => (ushort)ClientCommand.GIVE_GIFT_TO_NPC,
                245 => (ushort)ClientCommand.HELLPARTY_START,
                248 => (ushort)ClientCommand.CREATE_DISJOINT_STORE,
                249 => (ushort)ClientCommand.REQUEST_DISJOINT_ITEM,
                250 => (ushort)ClientCommand.REPAIR_DISJOINT_MACHINE,
                251 => (ushort)ClientCommand.TELEPORT,
                252 => (ushort)ClientCommand.COMPOUND_ITEM_BY_EXPERT_JOB,
                253 => (ushort)ClientCommand.GIVEUP_EXPERT_JOB,
                254 => (ushort)ClientCommand.UPGRADE_DISJOINT_MACHINE,
                255 => (ushort)ClientCommand.ENTER_DISJOINT_STORE,
                256 => (ushort)ClientCommand.CLOSE_DISJOINT_STORE,
                264 => (ushort)ClientCommand.CITRIS_LOADING_TIME_REPORT,
                265 => (ushort)ClientCommand.LEARN_EXPERT_RECIPE,
                268 => (ushort)ClientCommand.CHANGE_EMOTION,
                269 => (ushort)ClientCommand.DIE_BLOOD_MONSTER,
                270 => (ushort)ClientCommand.COMPOUND_EMBLEM,
                _ => (ushort)ClientCommand.CITRIS_UNMAPPED_EXTENSION,
            };
        }

        return true;
    }

    public static bool AdaptFrontendOutgoing(
        FrontendProfile profile,
        WireFrame frame,
        ref bool partyEventExperienceField) =>
        AdaptFrontendOutgoing(profile, frame, ref partyEventExperienceField, out _);

    public static bool AdaptFrontendOutgoing(
        FrontendProfile profile,
        WireFrame frame,
        ref bool partyEventExperienceField,
        out bool suppress)
    {
        suppress = false;
        if (frame is null)
            return false;
        if (profile == FrontendProfile.CitrisCore)
            return true;

        byte kind = frame.Type;
        ushort opcode = frame.ProtocolId;
        bool nativeCitris = profile == FrontendProfile.Citris2009;

        if (kind == 1 && opcode == 1 && frame.Body.Length > 0 && frame.Body[0] == 1)
        {
            frame.Body = BuildHf2009LoginOk();
            return true;
        }

        if (kind == 0 && opcode == 2)
        {
            return AdaptUserInfo(frame, singleTree: nativeCitris);
        }

        // HF2009 / Citris 2009 原版客户端（DNF.exe 0x00427114 NOTI 12 与 0x004272F2 NOTI 126/131）
        // 均按 u8(type) + u16(actorId) + WireString(text) 解析，不含 CitrisCore 偏移 3 的 u8(serverGroup)。
        // 若未剥离该字节，客户端会把 serverGroup 错位拼入 u32 length（必然 >= 256）并显示 dnf.str[639]（信息长度有误）。
        if (kind == 0 && opcode is 12 or 126 or 131)
        {
            return AdaptLegacyChatNotification(frame);
        }

        if (!nativeCitris)
            return true;

        if (kind == 1)
        {
            opcode = opcode switch
            {
                (ushort)ClientCommand.UDP_CHARACTERISTIC => 222,
                (ushort)ClientCommand.DISGUISE_REQUEST => 224,
                (ushort)ClientCommand.DISGUISE_CANCEL => 225,
                (ushort)ClientCommand.USE_VENDING_MACHINE => 229,
                (ushort)ClientCommand.GIVE_GIFT_TO_NPC => 236,
                (ushort)ClientCommand.CREATE_DISJOINT_STORE => 248,
                (ushort)ClientCommand.REQUEST_DISJOINT_ITEM => 249,
                (ushort)ClientCommand.REPAIR_DISJOINT_MACHINE => 250,
                (ushort)ClientCommand.TELEPORT => 251,
                (ushort)ClientCommand.COMPOUND_ITEM_BY_EXPERT_JOB => 252,
                (ushort)ClientCommand.GIVEUP_EXPERT_JOB => 253,
                (ushort)ClientCommand.UPGRADE_DISJOINT_MACHINE => 254,
                (ushort)ClientCommand.ENTER_DISJOINT_STORE => 255,
                (ushort)ClientCommand.CLOSE_DISJOINT_STORE => 256,
                (ushort)ClientCommand.LEARN_EXPERT_RECIPE => 265,
                (ushort)ClientCommand.CHANGE_EMOTION => 268,
                (ushort)ClientCommand.DIE_BLOOD_MONSTER => 269,
                (ushort)ClientCommand.COMPOUND_EMBLEM => 270,
                _ => opcode,
            };
            frame.ProtocolId = opcode;
        }
        else if (kind == 0)
        {
            if (opcode == 231)
            {
                // Citris 2009 NOTI 230 = ENUM_NOTIPACKET_CLOSE_DISJOINT_STORE（NOTI 231 为公会改名通知）
                opcode = 230;
                frame.ProtocolId = 230;
            }
            else if (opcode == 233)
            {
                opcode = 232;
                frame.ProtocolId = 232;
            }
            else if (opcode > 244)
            {
                // Citris 2009 NotiDispatch (0x0042367E) 最大仅支持 NOTI <= 244；静默抑制高号扩展通知包（如 270/282/283/287）
                suppress = true;
                return true;
            }
        }

        if (kind == 1 && opcode is 30 or 31)
        {
            if (frame.Body.Length == 0 || frame.Body[0] != 1)
                return true;

            int expected = opcode == 30 ? 4 : 7;
            if (frame.Body.Length != expected || frame.Body[1] != 0)
                return false;

            byte[] trimmed = new byte[expected - 1];
            trimmed[0] = frame.Body[0];
            Buffer.BlockCopy(frame.Body, 2, trimmed, 1, expected - 2);
            frame.Body = trimmed;
            return true;
        }

        if (kind == 0 && opcode == 9)
            return AdaptCitrisPartyInfo(frame);

        if (kind == 0 && opcode == 19)
            return AdaptCitrisSkillInfo(frame);

        if (kind == 0 && opcode == 37)
        {
            if (frame.Body.Length != 26)
                return false;

            byte[] outBody = new byte[23];
            Buffer.BlockCopy(frame.Body, 0, outBody, 0, 15);
            Buffer.BlockCopy(frame.Body, 17, outBody, 15, 8);
            frame.Body = outBody;
            return true;
        }

        if (kind == 0 && opcode is 13 or 14)
            return AdaptCitrisInventory(opcode, frame);

        if (kind == 1 && opcode == (ushort)ClientCommand.BUY_CERASHOP_ITEM)
            return AdaptCitrisCashPurchaseReply(frame);

        if (kind == 1 && opcode == 83)
            return AdaptCitrisUpgradeReply(frame);

        if (kind == 0 && opcode == 97)
            return AdaptCitrisMailList(frame);

        if (kind == 0 && opcode == 28)
        {
            if (frame.Body.Length != 12)
                return false;

            frame.Body = frame.Body[..8];
            return true;
        }

        if (kind == 0 && opcode == 29)
            return AdaptCitrisStartMap(frame);

        if (kind == 0 && opcode == 155)
            return AdaptCitrisStartDeathTowerMap(frame);

        // 追踪活动状态包（Citris 实际发送 NOTI 120，同时兼容旧网关测试使用的 208）
        if (kind == 0 && opcode is 120 or 208)
        {
            if (opcode == 120)
            {
                partyEventExperienceField = EventStateHelpers.HasPartyEventExperienceField(frame.Body);
                return true;
            }
            return TrackEventStatePartyField(frame.Body, ref partyEventExperienceField);
        }

        if (kind == 0 && opcode == 35)
            return AdaptCitrisClearReward(frame, partyEventExperienceField);

        if (kind == 0 && opcode == 187)
            return AdaptCitrisGameOptions(frame);

        return true;
    }

    #region 下行包体精确转换实现

    /// <summary>
    /// 剥离 CitrisCore 聊天 / 宠物台词通知包（NOTI 12 / 126 / 131）偏移 3 的 serverGroup 字节，
    /// 对齐 HF2009 与 Citris 2009 客户端 u8(type) + u16(actorId) + u32(length) + text 线格式。
    /// </summary>
    private static bool AdaptLegacyChatNotification(WireFrame frame)
    {
        byte[] src = frame.Body;
        if (src.Length < 8)
            return false;

        uint textLength = BinaryHelpers.RdU32(src, 4);
        if (textLength == 0 || textLength >= 256 || (ulong)src.Length != 8UL + textLength)
            return false;

        byte[] dst = new byte[src.Length - 1];
        Buffer.BlockCopy(src, 0, dst, 0, 3);
        Buffer.BlockCopy(src, 4, dst, 3, src.Length - 4);
        frame.Body = dst;
        return true;
    }

    private ref struct PacketSliceReader
    {
        private readonly ReadOnlySpan<byte> _data;
        private int _pos;

        public PacketSliceReader(ReadOnlySpan<byte> data)
        {
            _data = data;
            _pos = 0;
        }

        public int Pos => _pos;
        public int Remaining => _data.Length - _pos;
        public bool Done => _pos == _data.Length;

        public bool Skip(int count)
        {
            if (count < 0 || count > Remaining)
                return false;
            _pos += count;
            return true;
        }

        public bool AppendSlice(int count, List<byte> output)
        {
            if (count < 0 || count > Remaining)
                return false;
            output.EnsureCapacity(output.Count + count);
            for (int i = 0; i < count; i++)
                output.Add(_data[_pos + i]);
            _pos += count;
            return true;
        }

        public bool ReadBytes(int count, out byte[] slice)
        {
            if (count < 0 || count > Remaining)
            {
                slice = [];
                return false;
            }
            slice = _data.Slice(_pos, count).ToArray();
            _pos += count;
            return true;
        }

        public bool ReadU8(out byte value)
        {
            if (Remaining < 1)
            {
                value = 0;
                return false;
            }
            value = _data[_pos++];
            return true;
        }

        public bool ReadU16(out ushort value)
        {
            if (Remaining < 2)
            {
                value = 0;
                return false;
            }
            value = BinaryHelpers.RdU16(_data.Slice(_pos, 2));
            _pos += 2;
            return true;
        }

        public bool ReadU32(out uint value)
        {
            if (Remaining < 4)
            {
                value = 0;
                return false;
            }
            value = BinaryHelpers.RdU32(_data.Slice(_pos, 4));
            _pos += 4;
            return true;
        }

        public bool PeekU32(out uint value)
        {
            if (Remaining < 4)
            {
                value = 0;
                return false;
            }
            value = BinaryHelpers.RdU32(_data.Slice(_pos, 4));
            return true;
        }

        public bool CopyWireString(List<byte> output)
        {
            if (!ReadU32(out uint length) || length > (uint)Remaining)
                return false;
            AppendLe32(output, length);
            return AppendSlice((int)length, output);
        }

        public bool SkipString()
        {
            return ReadU32(out uint length) && length <= (uint)Remaining && Skip((int)length);
        }
    }

    private static void AppendLe16(List<byte> output, ushort value)
    {
        output.Add((byte)(value & 0xFF));
        output.Add((byte)((value >> 8) & 0xFF));
    }

    private static void AppendLe32(List<byte> output, uint value)
    {
        output.Add((byte)(value & 0xFF));
        output.Add((byte)((value >> 8) & 0xFF));
        output.Add((byte)((value >> 16) & 0xFF));
        output.Add((byte)((value >> 24) & 0xFF));
    }

    private static void AppendRange(List<byte> output, ReadOnlySpan<byte> slice)
    {
        output.EnsureCapacity(output.Count + slice.Length);
        for (int i = 0; i < slice.Length; i++)
            output.Add(slice[i]);
    }

    private static void AppendDefaultRosterAppearance(byte job, List<byte> output)
    {
        // HF2009 / Citris2009 选角界面要求至少下发基础裸装外观行，否则角色模型不渲染
        Span<(byte Slot, uint ItemId)> rows = stackalloc (byte Slot, uint ItemId)[6];
        if (job == 5)
        {
            rows[0] = (1, 1610000);
            rows[1] = (4, 1640000);
            rows[2] = (5, 1650000);
            rows[3] = (7, 1670000);
            rows[4] = (8, 1680000);
            rows[5] = (9, 31000);
        }
        else
        {
            (uint avatarBase, uint weaponId) = job switch
            {
                0 => (39000u, 27000u),
                1 => (43000u, 29000u),
                2 => (47000u, 31000u),
                3 => (51000u, 33000u),
                4 => (55000u, 35000u),
                _ => (39000u, 27000u),
            };

            rows[0] = (1, avatarBase + 400);
            rows[1] = (4, avatarBase + 1600);
            rows[2] = (5, avatarBase + 2000);
            rows[3] = (7, avatarBase + 2800);
            rows[4] = (8, avatarBase + 3200);
            rows[5] = (9, weaponId);
        }

        output.Add(6);
        for (int i = 0; i < 6; i++)
        {
            output.Add(rows[i].Slot);
            AppendLe32(output, rows[i].ItemId);
            for (int z = 0; z < 9; z++)
                output.Add(0);
        }
    }

    private static bool AdaptUserInfo(WireFrame frame, bool singleTree)
    {
        var reader = new PacketSliceReader(frame.Body);
        if (!reader.ReadU8(out byte status) || !reader.ReadU16(out ushort count))
            return false;

        if (status is not (0 or 1 or 2 or 3))
            return true;

        var output = new List<byte>(frame.Body.Length + 64) { status };
        AppendLe16(output, count);

        for (int i = 0; i < count; i++)
        {
            if (!reader.ReadU16(out ushort actor))
                return false;
            AppendLe16(output, actor);

            if (status == 2)
            {
                if (!reader.CopyWireString(output))
                    return false;
                if (!reader.Skip(1)) // Citris 名字结尾字节，HF2009 不存在
                    return false;

                if (!reader.ReadBytes(5, out byte[] fields))
                    return false;
                if (!reader.ReadU8(out byte appearances))
                    return false;
                if (!reader.ReadBytes(appearances * 14, out byte[] rows))
                    return false;

                AppendRange(output, fields);
                if (appearances == 0)
                {
                    AppendDefaultRosterAppearance(fields[0], output);
                }
                else
                {
                    output.Add(appearances);
                    AppendRange(output, rows);
                }

                if (!reader.ReadBytes(12, out byte[] tail))
                    return false;
                tail[5] = 1; // 演员激活检查位
                AppendRange(output, tail);

                if (!reader.Skip(5)) // Citris 尾部扩展字段
                    return false;
            }
            else if (status == 0)
            {
                if (!reader.CopyWireString(output)) return false;
                if (!reader.AppendSlice(6, output)) return false;
                if (!reader.ReadU8(out byte appearances)) return false;
                output.Add(appearances);
                if (!reader.AppendSlice(appearances * 14, output)) return false;
                if (!reader.AppendSlice(10, output)) return false;
                if (!reader.CopyWireString(output)) return false;
                if (!reader.AppendSlice(6, output)) return false;
                if (!reader.Skip(1)) return false; // 黑钻标记在 HF2009 中不存在
                if (!reader.AppendSlice(5, output)) return false;
                if (!reader.CopyWireString(output)) return false;
                if (!reader.AppendSlice(15, output)) return false;
                if (!reader.AppendSlice(5, output)) return false;
                if (!reader.Skip(8)) return false; // Citris 额外 u32 与 COF
                if (!reader.AppendSlice(7, output)) return false;
                if (!reader.Skip(3)) return false; // Citris 表情与双天赋标记
            }
            else if (status is 1 or 3)
            {
                if (!reader.AppendSlice(4, output)) return false; // exp
                if (!reader.CopyWireString(output)) return false; // stats blob
                if (!reader.ReadU8(out byte equipmentCount)) return false;
                output.Add(equipmentCount);
                for (int eq = 0; eq < equipmentCount; eq++)
                {
                    if (!reader.ReadBytes(23, out byte[] item))
                        return false;
                    AppendRange(output, item);
                    if (item[0] < 9)
                    {
                        if (!reader.CopyWireString(output)) // 时装镶嵌孔字符串
                            return false;
                    }
                }

                if (!reader.ReadU8(out byte style))
                    return false;

                byte treeSkills0, treeSkills1;
                byte[] treeBytes0, treeBytes1;
                if (!reader.ReadU8(out treeSkills0) || !reader.ReadBytes(treeSkills0 * 2, out treeBytes0))
                    return false;
                if (!reader.ReadU8(out treeSkills1) || !reader.ReadBytes(treeSkills1 * 2, out treeBytes1))
                    return false;

                int chosen = singleTree ? 0 : (style <= 1 ? style : 0);
                if (chosen == 0)
                {
                    output.Add(treeSkills0);
                    AppendRange(output, treeBytes0);
                }
                else
                {
                    output.Add(treeSkills1);
                    AppendRange(output, treeBytes1);
                }

                if (!reader.AppendSlice(1, output)) return false; // 宠物等级
                if (status == 1)
                {
                    if (!reader.Skip(4)) return false;            // 异界与复仇计数（BuildCharacterInspection 已预先裁剪该 4 字节）
                }

                // DNF.exe 0x00424420..0x00424434 在判断 status == 3 前固定读取 3 个 u8 扩展位
                output.Add(0);
                output.Add(0);
                output.Add(0);

                if (status == 3)
                {
                    // DNF.exe 0x004244F7..0x0042467A 固定读取 33 字节查看他人面板尾部（决斗胜负/段位/COF/空签名串等）
                    if (!reader.AppendSlice(33, output)) return false;
                }
            }
        }

        if (!reader.Done)
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    /// <summary>
    /// 适配 Citris2009 游戏设置与快捷键同步包（NOTI 187，对应 DNF.exe @ 0x00436EF2）。
    /// 客户端全局键位表 0x0108D6F8 仅 130 字节（65*u16，距 0x0108D780 游戏设置表仅 136 字节），
    /// 必须裁剪为 130 字节以防覆盖相邻全局游戏设置内存。
    /// </summary>
    private static bool AdaptCitrisGameOptions(WireFrame frame)
    {
        var reader = new PacketSliceReader(frame.Body);
        if (!reader.ReadU32(out uint settingsLen) || settingsLen != 84 || !reader.ReadBytes(84, out byte[] settings))
            return false;
        if (!reader.ReadU32(out uint keysLen) || keysLen < 130 || !reader.ReadBytes((int)keysLen, out byte[] keys) || !reader.Done)
            return false;

        var output = new List<byte>(4 + 84 + 4 + 130);
        AppendLe32(output, 84);
        AppendRange(output, settings);
        AppendLe32(output, 130);
        for (int i = 0; i < 130; i++)
            output.Add(keys[i]);

        frame.Body = output.ToArray();
        return true;
    }

    /// <summary>
    /// 适配 Citris2009 队伍信息通知包（NOTI 9，对应 DNF.exe @ 0x0042601F..0x00426364）。
    /// 原版 Citris 客户端在 mode &lt;= 1 且 title == 0 时从本地字符串表 0x272 加载默认队名，不读取网络下发的 u32+bytes 队名；
    /// 若保留该字段会导致 Capacity、4 槽位 ActorId 与 Leader 字节错位，污染同频道玩家的 CParty 队长与成员状态。
    /// </summary>
    private static bool AdaptCitrisPartyInfo(WireFrame frame)
    {
        var reader = new PacketSliceReader(frame.Body);
        if (!reader.ReadU16(out ushort count))
            return false;

        var output = new List<byte>(frame.Body.Length);
        AppendLe16(output, count);

        for (int i = 0; i < count; i++)
        {
            if (!reader.ReadU16(out ushort partyId) || !reader.ReadU8(out byte mode))
                return false;

            AppendLe16(output, partyId);
            output.Add(mode);

            if (mode <= 1)
            {
                if (!reader.ReadU8(out byte title))
                    return false;
                output.Add(title);

                if (title == 0 && !reader.SkipString())
                    return false;

                if (!reader.ReadU8(out byte capacity))
                    return false;
                output.Add(capacity);
            }

            if (mode is 0 or 2)
            {
                if (!reader.AppendSlice(4 * 3 + 1, output))
                    return false;
            }
            else if (mode == 5)
            {
                if (!reader.AppendSlice(1, output))
                    return false;
            }
            else if (mode is not (1 or 3))
            {
                return false;
            }
        }

        if (!reader.Done)
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    private static bool AdaptCitrisSkillInfo(WireFrame frame)
    {
        var reader = new PacketSliceReader(frame.Body);
        int firstTreeEnd = 0;
        for (int tree = 0; tree < 2; tree++)
        {
            if (!reader.Skip(2))
                return false;
            if (!reader.ReadU8(out byte count) || !reader.Skip(count * 3))
                return false;
            if (!reader.ReadU8(out byte extra) || !reader.Skip(extra * 3))
                return false;
            if (tree == 0)
                firstTreeEnd = reader.Pos;
        }

        if (!reader.Done)
            return false;

        frame.Body = frame.Body[..firstTreeEnd];
        return true;
    }

    private static bool AdaptCitrisInventory(ushort opcode, WireFrame frame)
    {
        if (opcode is not (13 or 14) || frame.Body.Length == 0 || frame.Body[0] != 1)
            return true;

        var reader = new PacketSliceReader(frame.Body);
        if (!reader.ReadU8(out byte space) || !reader.ReadU16(out ushort count))
            return false;

        var output = new List<byte>(frame.Body.Length) { space };
        AppendLe16(output, count);
        for (int i = 0; i < count; i++)
        {
            if (!reader.AppendSlice(21, output))
                return false;
            if (!reader.CopyWireString(output))
                return false;
        }

        if (!reader.Done)
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    private static void AdaptCitrisCashPurchaseCommand(WireFrame frame)
    {
        byte[] body = frame.Body;
        if (body.Length == 0)
            return;

        byte mode = body[0];
        if (mode == 0)
        {
            // 单件直接购买（0x00A891D7）：[mode=0:u8][count=1:u8][option:u8][period:u8][goods:u32]（8B，AES 补零 16B）
            // 注：购物车 1 件非礼包商品（10B，末尾两字节为 0,0）在 16B 补零后字节完全相同，统一转为 9B 单件语义等价。
            if ((body.Length == 8 || (body.Length == 16 && IsZeroSlice(body, 8))) &&
                body[1] == 1 &&
                BinaryHelpers.RdU32(body, 4) != 0)
            {
                byte[] single = new byte[9];
                single[0] = 0;
                single[1] = 1;
                single[2] = 0; // payment = 0（默认点券/金币结算）
                Buffer.BlockCopy(body, 2, single, 3, 6);
                frame.Body = single;
                return;
            }

            var batchOut = new List<byte>(body.Length + 8) { 0 };
            if (TryAdaptCitrisCashRows(body, 1, batchOut))
            {
                frame.Body = batchOut.ToArray();
                return;
            }

            // 畸形包清空为 []，避免意外满足 CitrisCore 带 payment 布局，交由处理器下发失败回包解锁 UI
            frame.Body = [];
            return;
        }

        if (mode == 1)
        {
            // 赠送（0x00A82AC4）：[mode=1:u8][nameLen:u32][recipient][count:u8]{row}*count
            if (body.Length >= 6)
            {
                uint nameLen = BinaryHelpers.RdU32(body, 1);
                if (nameLen is >= 1 and <= 30 && body.Length >= 5 + (int)nameLen + 1)
                {
                    ReadOnlySpan<byte> nameSpan = body.AsSpan(5, (int)nameLen);
                    if (nameSpan.IndexOf((byte)0) < 0)
                    {
                        int rowsOffset = 5 + (int)nameLen;
                        var giftOut = new List<byte>(body.Length + 8);
                        AppendRange(giftOut, body.AsSpan(0, rowsOffset));
                        if (TryAdaptCitrisCashRows(body, rowsOffset, giftOut))
                        {
                            frame.Body = giftOut.ToArray();
                            return;
                        }
                    }
                }
            }

            frame.Body = [1];
            return;
        }

        frame.Body = [];
    }

    private static bool TryAdaptCitrisCashRows(byte[] body, int used, List<byte> output)
    {
        if (body.Length <= used)
            return false;

        int count = body[used++];
        if (count == 0 || count > 36)
            return false;
        output.Add((byte)count);

        ReadOnlySpan<byte> span = body;
        for (int i = 0; i < count; i++)
        {
            // 2009 每行头 7 字节：[option:u8][period:u8][goods:u32][itemOptionCount:u8]
            if (body.Length - used < 7)
                return false;

            uint goods = BinaryHelpers.RdU32(body, used + 2);
            byte itemOptionCount = body[used + 6];
            if (goods == 0 || itemOptionCount > 35)
                return false;

            output.Add(0); // payment = 0
            AppendRange(output, span.Slice(used, 7));
            used += 7;

            // itemOptions（0x00585450）：item:u32 + opt:u8
            int itemOptionBytes = itemOptionCount * 5;
            if (body.Length - used < itemOptionBytes + 1)
                return false;

            if (itemOptionBytes > 0)
            {
                AppendRange(output, span.Slice(used, itemOptionBytes));
                used += itemOptionBytes;
            }

            byte choiceCount = body[used++];
            if (choiceCount > 35)
                return false;
            output.Add(choiceCount);

            // packageChoices（0x00585500）：package:u32 + group:u16 + index:u16
            int choiceBytes = choiceCount * 8;
            if (body.Length - used < choiceBytes)
                return false;

            if (choiceBytes > 0)
            {
                AppendRange(output, span.Slice(used, choiceBytes));
                used += choiceBytes;
            }
        }

        int paddedLength = (used + 15) & ~15;
        return (body.Length == used || body.Length == paddedLength) && IsZeroSlice(body, used);
    }

    private static bool AdaptCitrisCashPurchaseReply(WireFrame frame)
    {
        byte[] body = frame.Body;
        if (body.Length == 0 || body[0] == 0)
            return true;

        // Citris 2009 成功回包（DNF.exe 0x004190CC）：
        // [0]=1, [1]=mode, [2..5]=category, [6..9]=goods, [10..13]=ordinal, [14..17]=total,
        // [18..21]=creatureEggIndex, [22..23]=rewardCount, [24..]=rewardCount*(item:u32, count:u32)
        // 当 ordinal == total 时（0x00419244），客户端会额外读取 2 个 u32（点券赠品 itemIndex 与 itemNumber）；
        // 服务端若不发送，read_u32(0x00BC82A0) 下溢清零为 0（!= 0xFFFFFFFF），会误触发 0x00A87740(0, 0)。
        if (body.Length < 24)
            return false;

        uint ordinal = BinaryHelpers.RdU32(body, 10);
        uint total = BinaryHelpers.RdU32(body, 14);
        ushort rewardCount = BinaryHelpers.RdU16(body, 22);
        int baseLen = 24 + rewardCount * 8;
        if (body.Length != baseLen)
            return body.Length == baseLen + 8 && ordinal == total;

        if (ordinal != total)
            return true;

        byte[] adapted = new byte[baseLen + 8];
        Buffer.BlockCopy(body, 0, adapted, 0, baseLen);
        BinaryHelpers.WrU32(adapted, baseLen, uint.MaxValue);
        BinaryHelpers.WrU32(adapted, baseLen + 4, 0u);
        frame.Body = adapted;
        return true;
    }

    private static bool AdaptCitrisUpgradeReply(WireFrame frame)
    {
        if (frame.Body.Length == 0 || frame.Body[0] != 1)
            return true;
        if (frame.Body.Length < 14 || frame.Body[10] > 3)
            return false;

        int expected = 14;
        if (frame.Body[10] == 3)
        {
            if (frame.Body.Length < 15)
                return false;
            expected = 15 + frame.Body[14] * 10;
        }

        if (frame.Body.Length != expected)
            return false;

        byte[] trimmed = new byte[expected - 2];
        Buffer.BlockCopy(frame.Body, 0, trimmed, 0, 8);
        Buffer.BlockCopy(frame.Body, 10, trimmed, 8, expected - 10);
        frame.Body = trimmed;
        return true;
    }

    private static bool AdaptCitrisMailList(WireFrame frame)
    {
        ReadOnlySpan<byte> bodySpan = frame.Body;
        var output = new List<byte>(bodySpan.Length);
        if (!TryAdaptCitrisMailListAt(bodySpan, 0, output))
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    private static bool TryAdaptCitrisMailListAt(ReadOnlySpan<byte> bodySpan, int pos, List<byte> output)
    {
        var reader = new PacketSliceReader(bodySpan[pos..]);
        if (!reader.ReadU8(out byte count) || !reader.ReadU8(out byte appendFlag))
            return false;

        output.Add(count);
        output.Add(appendFlag);
        return TryAdaptCitrisMailAttachmentsRecursive(bodySpan, pos + reader.Pos, count, output);
    }

    private static bool TryAdaptCitrisMailAttachmentsRecursive(
        ReadOnlySpan<byte> bodySpan,
        int pos,
        int remainingAttachments,
        List<byte> output)
    {
        if (remainingAttachments == 0)
        {
            var tailReader = new PacketSliceReader(bodySpan[pos..]);
            if (!tailReader.ReadU16(out _) || !tailReader.ReadU16(out ushort letterCount))
                return false;

            for (int i = 0; i < letterCount; i++)
            {
                if (!tailReader.Skip(8) || !tailReader.SkipString() || !tailReader.SkipString() || !tailReader.Skip(6))
                    return false;
            }

            if (!tailReader.Done)
                return false;

            AppendRange(output, bodySpan[pos..]);
            return true;
        }

        var reader = new PacketSliceReader(bodySpan[pos..]);
        // DNF.exe 0x00433EBE：Citris 2009 附件头仅有 1 个 u32 postal_id，必须剥离内部协议的第 2 个 u32(0)
        if (!reader.ReadU32(out uint postalId) || !reader.Skip(4))
            return false;

        int savedOutCount = output.Count;
        AppendLe32(output, postalId);
        if (!reader.CopyWireString(output) || !reader.AppendSlice(23, output))
        {
            output.RemoveRange(savedOutCount, output.Count - savedOutCount);
            return false;
        }

        int afterFixedPos = pos + reader.Pos;
        int afterFixedOutCount = output.Count;

        // 优先尝试含 34 字节时装镶嵌孔块（u32(30) + 30B）；若后续无法对齐末尾（如普通邮件恰好剩余 30 秒），自动回溯为无孔位分支
        if (reader.PeekU32(out uint marker) && marker == 30 && reader.Remaining >= 34 + 8)
        {
            var avatarReader = new PacketSliceReader(bodySpan[afterFixedPos..]);
            if (avatarReader.CopyWireString(output) && avatarReader.AppendSlice(8, output))
            {
                if (TryAdaptCitrisMailAttachmentsRecursive(
                        bodySpan,
                        afterFixedPos + avatarReader.Pos,
                        remainingAttachments - 1,
                        output))
                {
                    return true;
                }
            }
            output.RemoveRange(afterFixedOutCount, output.Count - afterFixedOutCount);
        }

        var plainReader = new PacketSliceReader(bodySpan[afterFixedPos..]);
        if (plainReader.AppendSlice(8, output) &&
            TryAdaptCitrisMailAttachmentsRecursive(
                bodySpan,
                afterFixedPos + plainReader.Pos,
                remainingAttachments - 1,
                output))
        {
            return true;
        }

        output.RemoveRange(savedOutCount, output.Count - savedOutCount);
        return false;
    }

    private static bool AdaptCitrisStartMap(WireFrame frame)
    {
        var reader = new PacketSliceReader(frame.Body);
        if (!reader.ReadBytes(8, out byte[] header))
            return false;

        if (header[7] == 0)
        {
            if (!reader.Done)
                return false;
            frame.Body = header;
            return true;
        }

        if (header[7] is not (1 or 2))
            return false;

        if (!reader.ReadBytes(3, out byte[] room))
            return false;

        var output = new List<byte>(frame.Body.Length);
        AppendRange(output, header);
        AppendRange(output, room);

        byte monsterCount = room[2];
        for (int i = 0; i < monsterCount; i++)
        {
            if (!reader.AppendSlice(2, output))
                return false;
            if (!reader.ReadU32(out uint placement) || placement > 255)
                return false;
            output.Add((byte)placement);
            if (!reader.AppendSlice(8, output))
                return false;
        }

        if (!reader.ReadU8(out byte dropCount))
            return false;
        output.Add(dropCount);
        if (!reader.AppendSlice(dropCount * 16 + 1, output))
            return false;

        if (!reader.Done)
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    /// <summary>
    /// 适配 Citris2009 死亡之塔/迷妄之塔楼层刷怪通知包（NOTI 155，对应 DNF.exe @ 0x00429EB0..0x0042A346）。
    /// 客户端在 0x00429FE1 按 1 字节 u8 读取怪物 ListIndex（每只怪 9 字节），而非 CitrisCore 内部的 4 字节 u32 placement；
    /// 末尾建筑掉落后不含普通副本的 hellEnabled 字节。
    /// </summary>
    private static bool AdaptCitrisStartDeathTowerMap(WireFrame frame)
    {
        var reader = new PacketSliceReader(frame.Body);
        // 头部 9 字节：u16(floor) + u32(roomSeed) + u16(mapId) + u8(monsterCount)
        if (!reader.ReadBytes(9, out byte[] header))
            return false;

        var output = new List<byte>(frame.Body.Length);
        AppendRange(output, header);

        byte monsterCount = header[8];
        for (int i = 0; i < monsterCount; i++)
        {
            if (!reader.ReadU32(out uint placement) || placement > 255)
                return false;
            output.Add((byte)placement);
            // u16(uid) + u16(templateId) + u8(level) + u8(kind) + u8(isBox) + u8(boxIndex) = 8 字节
            if (!reader.AppendSlice(8, output))
                return false;
        }

        if (!reader.ReadU8(out byte dropCount))
            return false;
        output.Add(dropCount);
        if (!reader.AppendSlice(dropCount * 16, output))
            return false;

        if (!reader.Done)
            return false;

        frame.Body = output.ToArray();
        return true;
    }

    private static bool TrackEventStatePartyField(ReadOnlySpan<byte> body, ref bool partyEventField)
    {
        var reader = new PacketSliceReader(body);
        if (!reader.ReadU16(out ushort count))
            return false;

        bool found = false;
        for (int i = 0; i < count; i++)
        {
            if (!reader.ReadU16(out ushort eventId))
                return false;
            if (eventId is 52 or 53 or 54 or 75)
                found = true;
        }

        if (!reader.ReadU8(out _))
            return false;

        partyEventField = found;
        return true;
    }

    private static bool AdaptCitrisClearReward(WireFrame frame, bool partyEventField)
    {
        ReadOnlySpan<byte> bodySpan = frame.Body;
        var reader = new PacketSliceReader(bodySpan);
        if (!reader.ReadBytes(46, out byte[] header))
            return false;

        if (!reader.ReadU32(out uint petXp))
            return false;

        // CitrisCore 50B 头部后 24 字节顺序：
        //   26=Premium(黑钻), 30=Supplemental, 34=PcRoom(网吧), 38=Channel(频道), 42=Mentor(师徒), 46=Pet(宠物)
        // Citris 2009 / Hf2009 46B 头部（DNF.exe 0x42bc8a）后 20 字节真实线序：
        //   26=Premium, 30=PcRoom/Supplemental(累加至 +0x110 并置位 +0x120),
        //   34=MatchedChannel(+0x114 Custom Channel), 38=Member(+0x100 师徒), 42=Creature(+0x108 宠物)
        uint supplementalBase = BinaryHelpers.RdU32(header, 30);
        uint pcRoomXp = BinaryHelpers.RdU32(header, 34);
        uint channelXp = BinaryHelpers.RdU32(header, 38);
        uint mentorXp = BinaryHelpers.RdU32(header, 42);

        ulong combinedPcRoomXp = (ulong)supplementalBase + pcRoomXp;
        if (combinedPcRoomXp > uint.MaxValue)
            return false;
        BinaryHelpers.WrU32(header, 30, (uint)combinedPcRoomXp);
        BinaryHelpers.WrU32(header, 34, channelXp);
        BinaryHelpers.WrU32(header, 38, mentorXp);
        BinaryHelpers.WrU32(header, 42, petXp);

        if (partyEventField)
        {
            if (!reader.ReadU32(out uint partyXp))
                return false;

            ulong eventXp = (ulong)BinaryHelpers.RdU32(header, 18) + partyXp;
            if (eventXp > uint.MaxValue)
                return false;
            BinaryHelpers.WrU32(header, 18, (uint)eventXp);
            if (partyXp != 0 && header[17] == 0)
                header[17] = 1;
        }

        int tailStart = reader.Pos;
        if (!reader.ReadU8(out byte objects) || objects != 0)
            return false;

        for (int group = 0; group < 3; group++)
        {
            for (int slot = 0; slot < 4; slot++)
            {
                if (!reader.ReadU8(out byte cardCount) || cardCount > 2)
                    return false;
                if (!reader.Skip(cardCount * 8))
                    return false;
            }
            if (group == 0 && !reader.Skip(4))
                return false;
        }

        if (!reader.Skip(4) || !reader.Done)
            return false;

        ReadOnlySpan<byte> tail = bodySpan[tailStart..];
        byte[] merged = new byte[header.Length + tail.Length];
        Buffer.BlockCopy(header, 0, merged, 0, header.Length);
        tail.CopyTo(merged.AsSpan(header.Length));
        frame.Body = merged;
        return true;
    }

    private static bool IsZeroSlice(byte[] data, int startIndex)
    {
        for (int i = startIndex; i < data.Length; i++)
        {
            if (data[i] != 0)
                return false;
        }
        return true;
    }

    #endregion

    #region 27002 GM 控制口 JSON 解析与格式化

    public static bool ParseGmControlJsonLine(string line, out GmControlRequest outReq, out string error)
    {
        outReq = new GmControlRequest();
        error = string.Empty;
        if (line is null)
        {
            error = "invalid JSON object";
            return false;
        }

        int i = 0;
        SkipJsonWs(line, ref i);
        if (i >= line.Length || line[i] != '{')
        {
            error = "invalid JSON object";
            return false;
        }
        i++;

        while (i < line.Length)
        {
            SkipJsonWs(line, ref i);
            if (i < line.Length && line[i] == '}')
            {
                i++;
                break;
            }

            if (!ParseJsonString(line, ref i, out string key))
            {
                error = "invalid JSON key";
                return false;
            }

            SkipJsonWs(line, ref i);
            if (i >= line.Length || line[i] != ':')
            {
                error = "expected ':' in JSON object";
                return false;
            }
            i++;

            if (key == "account_id")
            {
                if (!ParseJsonInt64(line, ref i, out long accId))
                {
                    error = "invalid account_id";
                    return false;
                }
                outReq.AccountId = accId;
            }
            else if (key == "character_id")
            {
                if (!ParseJsonInt64(line, ref i, out long charId))
                {
                    error = "invalid character_id";
                    return false;
                }
                outReq.CharacterId = charId;
            }
            else if (key == "command")
            {
                if (!ParseJsonString(line, ref i, out string cmd))
                {
                    error = "invalid command";
                    return false;
                }
                outReq.Command = cmd;
            }
            else
            {
                if (!SkipJsonValue(line, ref i))
                {
                    error = "invalid JSON field value";
                    return false;
                }
            }

            SkipJsonWs(line, ref i);
            if (i < line.Length && line[i] == ',')
            {
                i++;
                continue;
            }
            if (i < line.Length && line[i] == '}')
            {
                i++;
                break;
            }

            error = "unexpected token in JSON object";
            return false;
        }

        if (!outReq.Command.StartsWith("/gm", StringComparison.Ordinal) &&
            !outReq.Command.StartsWith("!gm", StringComparison.Ordinal) &&
            !(outReq.Command.StartsWith("//", StringComparison.Ordinal) && outReq.Command.Length >= 2))
        {
            error = "only /gm or // commands are accepted";
            return false;
        }

        int utf8ByteCount = Encoding.UTF8.GetByteCount(outReq.Command);
        if (string.IsNullOrEmpty(outReq.Command) ||
            utf8ByteCount >= 256 ||
            outReq.Command.Contains('\0'))
        {
            error = "invalid GM command text";
            return false;
        }

        return true;
    }

    public static string BuildGmControlJsonReply(bool ok, string error = "")
    {
        if (ok)
            return "{\"ok\":true}\n";
        return "{\"ok\":false,\"error\":\"" + EscapeJsonString(error ?? string.Empty) + "\"}\n";
    }

    private static void SkipJsonWs(string s, ref int i)
    {
        while (i < s.Length && s[i] is ' ' or '\t' or '\r' or '\n')
            i++;
    }

    private static bool ParseJsonString(string s, ref int i, out string result)
    {
        result = string.Empty;
        SkipJsonWs(s, ref i);
        if (i >= s.Length || s[i] != '"')
            return false;
        i++;

        var sb = new StringBuilder();
        while (i < s.Length)
        {
            char ch = s[i++];
            if (ch == '"')
            {
                result = sb.ToString();
                return true;
            }

            if (ch == '\\')
            {
                if (i >= s.Length)
                    return false;
                char esc = s[i++];
                switch (esc)
                {
                    case '"': sb.Append('"'); break;
                    case '\\': sb.Append('\\'); break;
                    case '/': sb.Append('/'); break;
                    case 'b': sb.Append('\b'); break;
                    case 'f': sb.Append('\f'); break;
                    case 'n': sb.Append('\n'); break;
                    case 'r': sb.Append('\r'); break;
                    case 't': sb.Append('\t'); break;
                    case 'u':
                    {
                        if (i + 4 > s.Length)
                            return false;
                        uint cp = 0;
                        for (int k = 0; k < 4; k++)
                        {
                            char hex = s[i++];
                            int d = hex switch
                            {
                                >= '0' and <= '9' => hex - '0',
                                >= 'a' and <= 'f' => hex - 'a' + 10,
                                >= 'A' and <= 'F' => hex - 'A' + 10,
                                _ => -1,
                            };
                            if (d < 0)
                                return false;
                            cp = (cp << 4) | (uint)d;
                        }
                        sb.Append((char)cp);
                        break;
                    }
                    default:
                        return false;
                }
            }
            else
            {
                sb.Append(ch);
            }
        }

        return false;
    }

    private static bool ParseJsonInt64(string s, ref int i, out long result)
    {
        result = 0;
        SkipJsonWs(s, ref i);
        if (i >= s.Length)
            return false;

        bool quoted = false;
        if (s[i] == '"')
        {
            quoted = true;
            i++;
        }

        int start = i;
        if (i < s.Length && s[i] == '-')
            i++;

        if (i >= s.Length || s[i] is < '0' or > '9')
            return false;

        while (i < s.Length && s[i] is >= '0' and <= '9')
            i++;

        if (!long.TryParse(s.AsSpan(start, i - start), System.Globalization.NumberStyles.AllowLeadingSign,
                System.Globalization.CultureInfo.InvariantCulture, out result))
        {
            return false;
        }

        if (quoted)
        {
            if (i >= s.Length || s[i] != '"')
                return false;
            i++;
        }

        return true;
    }

    private static bool SkipJsonValue(string s, ref int i)
    {
        SkipJsonWs(s, ref i);
        if (i >= s.Length)
            return false;

        if (s[i] == '"')
            return ParseJsonString(s, ref i, out _);

        if (s[i] is '{' or '[')
        {
            char open = s[i++];
            char close = open == '{' ? '}' : ']';
            int depth = 1;
            while (i < s.Length && depth > 0)
            {
                if (s[i] == '"')
                {
                    if (!ParseJsonString(s, ref i, out _))
                        return false;
                    continue;
                }
                if (s[i] == open)
                    depth++;
                else if (s[i] == close)
                    depth--;
                i++;
            }
            return depth == 0;
        }

        while (i < s.Length && s[i] is not (',' or '}' or ']' or ' ' or '\t' or '\r' or '\n'))
            i++;

        return true;
    }

    private static string EscapeJsonString(string text)
    {
        var sb = new StringBuilder(text.Length + 8);
        foreach (char c in text)
        {
            switch (c)
            {
                case '"': sb.Append("\\\""); break;
                case '\\': sb.Append("\\\\"); break;
                case '\b': sb.Append("\\b"); break;
                case '\f': sb.Append("\\f"); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (c < 0x20)
                        sb.Append($"\\u{(uint)c:x4}");
                    else
                        sb.Append(c);
                    break;
            }
        }
        return sb.ToString();
    }

    #endregion
}
