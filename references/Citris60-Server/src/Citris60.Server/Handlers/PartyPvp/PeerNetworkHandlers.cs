using System.Buffers.Binary;

namespace Citris60.Server;

/// <summary>
/// 客户端 P2P UDP 连通特征统计与内外网 NAT 地址注册处理器
/// （1:1 对应 C++ handlers/peer_network.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    private static readonly string[] UdpCharacteristicNames = ["party_result", "ping", "abnormal_exit"];

    internal DispatchResult Handle_UDP_CHARACTERISTIC(WireFrame frame)
    {
        // Citris C47BE0：固定 3 个 U16 字段（解密包体保留 AES 填充尾字节）。
        if (frame.Body.Length < 6)
        {
            DnfLog.Warn(
                "network",
                $"Citris UDP_CHARACTERISTIC rejected account={accountId} character={character.selectedCharacter.CharacterId} bytes={frame.Body.Length} reason=short_body");
            return DispatchResult.Continue;
        }

        ushort category = BinaryHelpers.RdU16(frame.Body.AsSpan(0, 2));
        if (category > 2)
        {
            DnfLog.Warn(
                "network",
                $"Citris UDP_CHARACTERISTIC rejected account={accountId} character={character.selectedCharacter.CharacterId} category={category} reason=unknown_category");
            return DispatchResult.Continue;
        }

        ushort first = BinaryHelpers.RdU16(frame.Body.AsSpan(2, 2));
        ushort second = BinaryHelpers.RdU16(frame.Body.AsSpan(4, 2));

        DnfLog.Info(
            "network",
            $"Citris UDP_CHARACTERISTIC account={accountId} character={character.selectedCharacter.CharacterId} actor={character.selectedActorId} " +
            $"category={category} kind={UdpCharacteristicNames[category]} first={first} second={second} total={(uint)first + second}");
        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_SET_IP(WireFrame frame)
    {
        if (accountId <= 0 || accountId > uint.MaxValue)
            return DispatchResult.Disconnect;

        if (!PeerAddressCodec.TryGetConnectedIpv4(client, out uint connectedIp) ||
            !PeerAddressCodec.ReadPeerAddress(frame.Body, connectedIp, out PeerAddress address))
        {
            DnfLog.Warn("network", $"Citris SET_IP rejected account={accountId} bytes={frame.Body.Length}");
            return DispatchResult.Disconnect;
        }

        peerAddress = address;
        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.SET_IP,
            Body = RequestPackets.BuildCommandOk(),
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        if (!TcpServer.SendAll(client, bytes))
            return DispatchResult.Disconnect;

        if (character.selectedCharacterValid && services.Town.UpdateNetwork(character.actorConnection, address))
        {
            services.Parties.RefreshNetwork(services.Town, character.actorConnection);
            services.Pvp.RefreshNetwork(services.Town, character.actorConnection);
        }

        ushort udpPort = BinaryPrimitives.ReverseEndianness(address.Port);
        DnfLog.Info(
            "network",
            $"Citris SET_IP registered account={accountId} nat={address.Nat} udpPort={udpPort} mtu={address.Mtu}");
        return DispatchResult.Continue;
    }
}
