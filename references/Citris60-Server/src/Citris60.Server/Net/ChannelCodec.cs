using System.Text;

namespace Citris60.Server;

/// <summary>
/// 频道初始化包构建与静态 AES-128 频道命令解密辅助工具（对应 C++ net/channel_codec.cpp 与 proto/session_packets.cpp）。
/// </summary>
public static class ChannelCodec
{
    private static ReadOnlySpan<byte> StaticChannelKey =>
    [
        (byte)'7', (byte)':', (byte)';', (byte)':', (byte)'7', (byte)'8', (byte)'6', (byte)'7',
        (byte)'5', (byte)';', (byte)'5', (byte)'1', (byte)';', (byte)'3', (byte)'8', (byte)'5',
    ];

    private static ReadOnlySpan<byte> Hf2009CheckTokenBytes => "KRDNF60-LOCAL123"u8;

    /// <summary>
    /// 构造 HF2009 / Citris2009 前端频道连接初始 26 字节全零 CHANNELINFO 负载。
    /// </summary>
    public static byte[] BuildChannelInit() => new byte[26];

    /// <summary>
    /// 显式别名：构造 26 字节全零 CHANNELINFO 负载。
    /// </summary>
    public static byte[] BuildChannelInit26() => new byte[26];

    /// <summary>
    /// 构造 Citris 2009 原版客户端（DNF.exe @ 0x004236D7）精确格式的 CHANNELINFO（proto 1）包体，
    /// 保证进入频道后右上角频道编号、大区索引与频道名称（如 ch01.Citris）及全局时间戳正确同步。
    /// </summary>
    public static byte[] BuildCitris2009ChannelInit(ServerConfig config, byte serverGroup, byte channelId)
    {
        var outBuf = new ByteBuffer(80);
        // 0x00423709 -> 0x0092B5A0(keyIndex=0)，与 CitrisCompat.DecryptHf2009Command(..., keyIndex=0) 严格一致
        outBuf.U32(0);
        // 0x0042373C (reserved_80c)、0x00423748 (blobLen=0)、0x00423754 (reserved_92c)
        outBuf.U32(0);
        outBuf.U32(0);
        outBuf.U32(0);

        string chName = string.IsNullOrWhiteSpace(config.ChannelName) ? "Citris" : config.ChannelName;
        byte[] channelNameBytes = ClientText.EncodeClientText(chName, 63, out byte[] encoded)
            ? encoded
            : Encoding.ASCII.GetBytes("Citris");
        outBuf.U32((uint)channelNameBytes.Length);
        outBuf.Append(channelNameBytes);

        // TodaySeed1 / TodaySeed2
        outBuf.U32(1);
        outBuf.U32(1);
        // ServerIndex (0x010873C0) / channelIndex (0x010873C8)
        outBuf.U8(serverGroup);
        outBuf.U8(channelId);
        // globalTime (0x010873D8)
        outBuf.U32(unchecked((uint)DateTimeOffset.UtcNow.ToUnixTimeSeconds()));

        // NAT 主机列表与端口
        string advHost = string.IsNullOrWhiteSpace(config.AdvertisedHost) ? "127.0.0.1" : config.AdvertisedHost;
        byte[] hostBytes = Encoding.ASCII.GetBytes(advHost);
        outBuf.U32(1);
        outBuf.U32((uint)hostBytes.Length);
        outBuf.Append(hostBytes);
        outBuf.U32(config.NatPrimaryPort);
        outBuf.U32(config.NatSecondaryPort);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构造 HF2009 / Citris2009 频道握手 16 字节校验令牌（"KRDNF60-LOCAL123"）。
    /// </summary>
    public static byte[] BuildCheckToken() => Hf2009CheckTokenBytes.ToArray();

    /// <summary>
    /// 构造原生 Citris 频道初始化通知（CHANNELINFO, proto 1）包体。
    /// </summary>
    public static byte[] BuildChannelInit(ServerConfig config, byte serverGroup, byte channelId)
    {
        var outBuf = new ByteBuffer(64);
        outBuf.U32(0);

        byte[] channelName = Encoding.UTF8.GetBytes(config.ChannelName ?? string.Empty);
        outBuf.U32((uint)channelName.Length);
        outBuf.Append(channelName);

        outBuf.U32(1);
        outBuf.U32(1);
        outBuf.U8(serverGroup);
        outBuf.U8(channelId);
        outBuf.U32(unchecked((uint)DateTimeOffset.UtcNow.ToUnixTimeSeconds()));
        outBuf.U32(1);

        byte[] advHost = Encoding.UTF8.GetBytes(config.AdvertisedHost ?? string.Empty);
        outBuf.U32((uint)advHost.Length);
        outBuf.Append(advHost);

        outBuf.U32(config.NatPrimaryPort);
        outBuf.U32(config.NatSecondaryPort);
        return outBuf.Raw();
    }

    /// <summary>
    /// 使用 Citris 固定 16 字节静态密钥原地解密频道客户端命令包体。
    /// </summary>
    public static bool DecryptChannelCommand(byte[] body) =>
        body is not null && DecryptChannelCommand(body.AsSpan());

    public static bool DecryptChannelCommand(Span<byte> body)
    {
        if (body.IsEmpty)
            return true;
        if ((body.Length % 16) != 0)
            return false;

        using var aes = new Aes128Ecb();
        return aes.Ok && aes.SetKey(StaticChannelKey) && aes.Decrypt(body);
    }

    /// <summary>
    /// 输出前 limit 个字节的大写十六进制前缀（与 C++ net/channel_codec.cpp HexPrefix 完全一致）。
    /// </summary>
    public static string HexPrefix(byte[] bytes, int limit = 32) =>
        bytes is null ? string.Empty : HexPrefix(bytes.AsSpan(), limit);

    public static string HexPrefix(ReadOnlySpan<byte> bytes, int limit = 32)
    {
        int count = Math.Min(bytes.Length, Math.Max(0, limit));
        if (count == 0)
            return string.Empty;

        const string digits = "0123456789ABCDEF";
        var sb = new StringBuilder(count * 3);
        for (int i = 0; i < count; i++)
        {
            if (i != 0)
                sb.Append(' ');
            sb.Append(digits[bytes[i] >> 4]);
            sb.Append(digits[bytes[i] & 0x0F]);
        }
        return sb.ToString();
    }
}
