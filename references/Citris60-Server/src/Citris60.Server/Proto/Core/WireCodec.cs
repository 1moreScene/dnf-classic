namespace Citris60.Server;

/// <summary>
/// 协议线帧结构（对应 C++ proto/wire.h WireFrame）。
/// Type: 0 = Notification（服务端通知），1 = Command（客户端命令 / 命令响应）。
/// </summary>
public sealed class WireFrame
{
    public byte Type { get; set; }
    public ushort ProtocolId { get; set; }
    public uint DeclaredCrc { get; set; }
    public ushort Sequence { get; set; }
    public byte[] Body { get; set; } = [];

    public bool IsCommand => Type == 1;

    public WireFrame Clone() => new()
    {
        Type = Type,
        ProtocolId = ProtocolId,
        DeclaredCrc = DeclaredCrc,
        Sequence = Sequence,
        Body = Body.Length == 0 ? [] : (byte[])Body.Clone(),
    };
}

/// <summary>
/// 核心协议帧编解码器（对应 C++ proto/wire.h 与 proto/wire.cpp）。
/// 包含自动前端下行兼容适配、Notification 4 字节防下溢尾部填充与 ROL6/ROR6 ^ 0xB5 混淆。
/// </summary>
public sealed class WireCodec
{
    public const int kHeaderLength = 10;
    public const int kChannelHeaderLength = 7;
    public const int kClientCommandHeaderLength = 13;
    public const int kMaxFrame = 4 * 1024 * 1024;

    public const int HeaderLength = kHeaderLength;
    public const int ChannelHeaderLength = kChannelHeaderLength;
    public const int ClientCommandHeaderLength = kClientCommandHeaderLength;
    public const int MaxFrame = kMaxFrame;

    private readonly WireMode _mode;

    public WireCodec(WireMode mode) => _mode = mode;

    public WireMode Mode => _mode;

    private static byte RotLeft8(byte v, int n) => (byte)((v << n) | (v >> (8 - n)));
    private static byte RotRight8(byte v, int n) => (byte)((v >> n) | (v << (8 - n)));

    public static void XorRotBody(byte[] body, bool encode)
    {
        if (body is not null)
            XorRotBody(body.AsSpan(), encode);
    }

    public static void XorRotBody(Span<byte> body, bool encode)
    {
        for (int i = 0; i < body.Length; i++)
        {
            byte b = body[i];
            body[i] = encode
                ? RotRight8((byte)(b ^ 0xB5), 6)
                : (byte)(RotLeft8(b, 6) ^ 0xB5);
        }
    }

    public byte[] EncodeServer(WireFrame frame)
    {
        ArgumentNullException.ThrowIfNull(frame);

        WireFrame working = frame.Clone();
        FrontendEncodeState? frontend = CitrisCompat.CurrentFrontendEncodeState;
        if (frontend is not null && frontend.Profile != FrontendProfile.CitrisCore)
        {
            bool partyEventField = frontend.PartyEventExperienceField;
            if (!CitrisCompat.AdaptFrontendOutgoing(frontend.Profile, working, ref partyEventField, out bool suppress))
            {
                DnfLog.Err("citris",
                    $"outgoing packet adaptation failed profile={(uint)frontend.Profile} " +
                    $"type={frame.Type} opcode={frame.ProtocolId} bytes={frame.Body.Length}");
                return [];
            }
            frontend.PartyEventExperienceField = partyEventField;
            if (suppress)
                return [];
        }

        // Notification 帧（Type == 0）末尾固定补 4 字节 0：
        // 客户端通知分发器默认块（sub_42AD5A -> def_42ADC9 -> sub_C306B0）会额外读取 1 个 U32，
        // 若不留 4 字节余量会触发 sub_C98AA0 缓冲区下溢错误弹窗及 1% 概率 RaiseException(0xC0000025)。
        int slack = working.Type == 0 ? 4 : 0;
        byte[] body = new byte[working.Body.Length + slack];
        if (working.Body.Length > 0)
            Buffer.BlockCopy(working.Body, 0, body, 0, working.Body.Length);

        if (_mode == WireMode.Encrypted)
            XorRotBody(body, encode: true);

        var sized = new ByteBuffer(kChannelHeaderLength + body.Length);
        sized.U8(working.Type);
        sized.U16(working.ProtocolId);
        uint total = (uint)(kChannelHeaderLength + body.Length);
        sized.U32(total);
        sized.Append(body);
        return sized.Raw();
    }

    public byte[] EncodeEntrance(byte protocolId, byte[] payload) =>
        EncodeEntrance(protocolId, payload.AsSpan());

    public byte[] EncodeEntrance(byte protocolId, ReadOnlySpan<byte> payload)
    {
        var outBuf = new ByteBuffer(kHeaderLength + 1 + payload.Length);
        outBuf.U8(0);
        outBuf.U8(protocolId);
        uint total = (uint)(kHeaderLength + 1 + payload.Length);
        outBuf.U32(total);
        outBuf.U32(0);
        outBuf.U8(1);
        outBuf.Append(payload);
        return outBuf.Raw();
    }

    public static bool DecodeRaw(byte[] data, int length, out WireFrame frame)
    {
        frame = new WireFrame();
        if (data is null || length < 0 || length > data.Length)
            return false;
        return DecodeRaw(data.AsSpan(0, length), out frame);
    }

    public static bool DecodeRaw(ReadOnlySpan<byte> data, out WireFrame frame)
    {
        frame = new WireFrame();
        if (data.Length < 6)
            return false;

        uint total = BinaryHelpers.RdU32(data.Slice(2, 4));
        if (total < 6 || total > kMaxFrame || total > (uint)data.Length)
            return false;

        bool hasExtendedHeader = data.Length >= kHeaderLength && total >= kHeaderLength;
        frame.Type = data[0];
        frame.ProtocolId = data[1];
        frame.DeclaredCrc = hasExtendedHeader ? BinaryHelpers.RdU32(data.Slice(6, 4)) : 0u;
        int bodyOffset = hasExtendedHeader ? kHeaderLength : 6;
        frame.Body = data.Slice(bodyOffset, (int)total - bodyOffset).ToArray();
        return true;
    }

    public static bool DecodeChannel(byte[] data, int length, out WireFrame frame)
    {
        frame = new WireFrame();
        if (data is null || length < 0 || length > data.Length)
            return false;
        return DecodeChannel(data.AsSpan(0, length), out frame);
    }

    public static bool DecodeChannel(ReadOnlySpan<byte> data, out WireFrame frame)
    {
        frame = new WireFrame();
        if (data.Length < kClientCommandHeaderLength)
            return false;

        uint total = BinaryHelpers.RdU32(data.Slice(3, 4));
        if (total < kClientCommandHeaderLength || total > kMaxFrame || total > (uint)data.Length)
            return false;

        frame.Type = data[0];
        frame.ProtocolId = BinaryHelpers.RdU16(data.Slice(1, 2));
        frame.DeclaredCrc = BinaryHelpers.RdU32(data.Slice(7, 4));
        frame.Sequence = BinaryHelpers.RdU16(data.Slice(11, 2));
        frame.Body = data.Slice(kClientCommandHeaderLength, (int)total - kClientCommandHeaderLength).ToArray();
        return true;
    }
}
