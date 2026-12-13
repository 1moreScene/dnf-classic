using System.Net;
using System.Net.Sockets;

namespace Citris60.Server;

/// <summary>
/// P2P 对端网络地址与 NAT 特征结构（对应 C++ net/peer_address.h）。
/// </summary>
public struct PeerAddress : IEquatable<PeerAddress>
{
    public uint InnerIp;
    public uint OuterIp;
    public uint Mtu;
    public ushort Port;
    public byte Nat;

    public readonly bool Valid() =>
        Nat >= 1 && Nat <= 4 && InnerIp != 0 && OuterIp != 0 && Port != 0 && Mtu != 0;

    public readonly bool IsValid => Valid();

    public readonly bool Equals(PeerAddress other) =>
        InnerIp == other.InnerIp &&
        OuterIp == other.OuterIp &&
        Port == other.Port &&
        Mtu == other.Mtu &&
        Nat == other.Nat;

    public override readonly bool Equals(object? obj) =>
        obj is PeerAddress other && Equals(other);

    public override readonly int GetHashCode() =>
        HashCode.Combine(InnerIp, OuterIp, Mtu, Port, Nat);

    public static bool operator ==(PeerAddress left, PeerAddress right) => left.Equals(right);
    public static bool operator !=(PeerAddress left, PeerAddress right) => !left.Equals(right);

    public static bool Read(ReadOnlySpan<byte> body, uint connectedIp, out PeerAddress result) =>
        PeerAddressCodec.ReadPeerAddress(body, connectedIp, out result);
}

/// <summary>
/// SET_IP 命令对端地址解析与严格边界校验（对应 C++ net/peer_address.h ReadPeerAddress）。
/// </summary>
public static class PeerAddressCodec
{
    public static bool ReadPeerAddress(byte[] body, uint connectedIp, out PeerAddress result) =>
        ReadPeerAddress(body.AsSpan(), connectedIp, out result);

    public static bool ReadPeerAddress(ReadOnlySpan<byte> body, uint connectedIp, out PeerAddress result)
    {
        result = default;
        if (body.Length < 19)
            return false;

        uint length = BinaryHelpers.RdU32(body.Slice(15, 4));
        if (length > 64)
            return false;

        int used = 19 + (int)length;
        int padded = (used + 15) & ~15;
        if (body.Length < used || (body.Length != used && body.Length != padded))
            return false;

        for (int i = used; i < body.Length; i++)
        {
            if (body[i] != 0)
                return false;
        }

        var parsed = new PeerAddress
        {
            Nat = body[0],
            InnerIp = BinaryHelpers.RdU32(body.Slice(1, 4)),
            OuterIp = BinaryHelpers.RdU32(body.Slice(5, 4)),
            Port = BinaryHelpers.RdU16(body.Slice(9, 2)),
            Mtu = BinaryHelpers.RdU32(body.Slice(11, 4)),
        };

        byte innerFirst = (byte)(parsed.InnerIp & 0xFF);
        if (!parsed.Valid() ||
            parsed.OuterIp != connectedIp ||
            innerFirst == 0 ||
            innerFirst >= 224 ||
            parsed.InnerIp == uint.MaxValue ||
            parsed.Mtu < 576 ||
            parsed.Mtu > 65507)
        {
            return false;
        }

        result = parsed;
        return true;
    }

    /// <summary>
    /// 提取已连接 Socket 的远端 IPv4 地址（按小端 u32 表示，与 Winsock sockaddr_in.sin_addr.s_addr 完全一致）。
    /// </summary>
    public static bool TryGetConnectedIpv4(Socket? socket, out uint connectedIp)
    {
        connectedIp = 0;
        if (socket is null)
            return false;

        try
        {
            if (socket.RemoteEndPoint is not IPEndPoint remoteEp ||
                remoteEp.AddressFamily != AddressFamily.InterNetwork)
            {
                return false;
            }

            Span<byte> addrBytes = stackalloc byte[4];
            if (!remoteEp.Address.TryWriteBytes(addrBytes, out int written) || written != 4)
                return false;

            connectedIp = BinaryHelpers.RdU32(addrBytes);
            return true;
        }
        catch
        {
            return false;
        }
    }
}
