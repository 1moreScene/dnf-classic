using System.Net.Sockets;
using System.Text;

namespace Citris60.Server;

/// <summary>
/// 账号认证登录、角色列表/他人面板详情查询、游戏设置与快捷键保存及安全退出处理器
/// （1:1 对应 C++ handlers/account.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    internal DispatchResult Handle_LOGIN(WireFrame frame)
    {
        if (accountId != 0)
            return DispatchResult.Disconnect;

        string account = string.Empty;
        string password = string.Empty;
        bool credentialsValid = false;

        ReadOnlySpan<byte> body = frame.Body;
        if (body.Length >= 8)
        {
            uint accountLength = BinaryHelpers.RdU32(body.Slice(0, 4));
            if (accountLength > 0 && accountLength <= 64 && body.Length >= 4 + (int)accountLength + 4)
            {
                ReadOnlySpan<byte> accSlice = body.Slice(4, (int)accountLength);
                int passwordOffset = 4 + (int)accountLength;
                uint passwordLength = BinaryHelpers.RdU32(body.Slice(passwordOffset, 4));
                if (passwordLength <= 128 && body.Length >= passwordOffset + 4 + (int)passwordLength)
                {
                    ReadOnlySpan<byte> pwdSlice = body.Slice(passwordOffset + 4, (int)passwordLength);
                    if (accSlice.IndexOf((byte)0) < 0 && pwdSlice.IndexOf((byte)0) < 0)
                    {
                        account = Encoding.UTF8.GetString(accSlice);
                        password = Encoding.UTF8.GetString(pwdSlice);
                        credentialsValid = !account.Contains('\0') && !password.Contains('\0');
                    }
                }
            }
        }

        if (!credentialsValid)
            return DispatchResult.Disconnect;

        accountId = services.Characters.Login(account, password);
        if (accountId <= 0)
        {
            DnfLog.Warn("server", "Citris login rejected: credentials did not authenticate");
            return DispatchResult.Disconnect;
        }

        if (accountId > uint.MaxValue)
            return DispatchResult.Disconnect;

        relayLease?.Dispose();
        relayLease = services.Relay.Admit((uint)accountId);

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.LOGIN,
            Body = WorldAndPvpPackets.BuildLoginOk(services.Channels.ChannelType(channelId), services.Config, (uint)accountId),
        };

        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);
        DnfLog.Info(
            "server",
            $"Citris login response sent channel={channelId} type={services.Channels.ChannelType(channelId)} " +
            $"ok={(sent ? 1u : 0u)} body={reply.Body.Length} tx={ChannelCodec.HexPrefix(bytes, 96)}");

        return sent ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_GET_USERINFO(WireFrame frame)
    {
        if (accountId <= 0 || frame.Body.Length < 3)
            return DispatchResult.Disconnect;

        byte subType = frame.Body[2];
        if (subType != 2)
        {
            if (!character.selectedCharacterValid)
                return DispatchResult.Continue;

            ushort actor = BinaryHelpers.RdU16(frame.Body.AsSpan(0, 2));
            var reply = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.USERINFO,
            };

            if (subType == 0)
            {
                if (!services.Town.Identity(character.actorConnection, actor, out byte[] identityBody))
                {
                    if (!services.Parties.LookupMember(services.Town, character.actorConnection, actor, out TownPresenceState member))
                        return DispatchResult.Continue;
                    identityBody = member.Identity;
                }
                reply.Body = identityBody;
            }
            else if (subType == 1)
            {
                CharacterRecord selected;
                if (actor == character.selectedActorId)
                {
                    selected = character.selectedCharacter;
                }
                else
                {
                    if (!services.Parties.LookupMember(services.Town, character.actorConnection, actor, out TownPresenceState member) ||
                        !services.Characters.Get(member.AccountId, member.Slot, out selected) ||
                        selected.CharacterId != member.CharacterId)
                    {
                        return DispatchResult.Continue;
                    }
                }
                reply.Body = WorldAndPvpPackets.BuildCharacterDetails(selected, actor, services.Characters.ListItems(selected.CharacterId));
            }
            else if (subType == 3)
            {
                if ((!services.Town.LookupChannel(character.actorConnection, actor, out TownPresenceState targetState, out _, requireTown: false) &&
                     !services.Parties.LookupMember(services.Town, character.actorConnection, actor, out targetState)) ||
                    !services.Characters.Get(targetState.AccountId, targetState.Slot, out CharacterRecord selected) ||
                    selected.CharacterId != targetState.CharacterId)
                {
                    return DispatchResult.Continue;
                }

                reply.Body = WorldAndPvpPackets.BuildCharacterInspection(selected, actor, services.Characters.ListItems(selected.CharacterId));
                DnfLog.Info(
                    "server",
                    $"Citris inspect-player requester={character.selectedCharacter.CharacterId} actor={actor} " +
                    $"target={selected.CharacterId} bytes={reply.Body.Length}");
            }
            else
            {
                return DispatchResult.Continue;
            }

            byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
            return TcpServer.SendAll(client, bytes) ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        if (character.selectedCharacterValid)
            return DispatchResult.Continue;

        var codec = new WireCodec(services.Config.Mode);
        bool sent = sendCharacterRoster();
        if (sent)
        {
            services.Characters.LoadGameSettings(accountId, out byte[] savedSettings);
            bool keysLoaded = services.Characters.LoadKeyBindings(accountId, out byte[] savedKeys);

            var options = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.GAME_OPTION,
                Body = WorldAndPvpPackets.BuildGameOptions(savedSettings, savedKeys),
            };
            DnfLog.Info("server", $"Citris key bindings loaded account={accountId} saved={(keysLoaded ? 1u : 0u)} bytes={savedKeys.Length}");

            byte[] optionBytes = codec.EncodeServer(options);
            bool optionSent = TcpServer.SendAll(client, optionBytes);
            DnfLog.Info(
                "server",
                $"Citris game options sent ok={(optionSent ? 1u : 0u)} saved={(savedSettings.Length == 84 ? 1u : 0u)} body={options.Body.Length}");
        }

        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_SAVE_GAME_OPTION_1(WireFrame frame)
    {
        bool saved = false;
        if (accountId > 0 && frame.Body.Length >= 88 && BinaryHelpers.RdU32(frame.Body.AsSpan(0, 4)) == 84)
        {
            ReadOnlySpan<byte> settings = frame.Body.AsSpan(4, 84);
            saved = services.Characters.SaveGameSettings(accountId, settings);
        }

        DnfLog.Info("database", $"Citris game options saved account={accountId} ok={(saved ? 1u : 0u)}");
        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_EXIT(WireFrame frame)
    {
        uint reason = frame.Body.Length == 0 ? 0u : frame.Body[0];
        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.EXIT,
            Body = [1],
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);

        bool sendClosed = false;
        int shutdownError = 0;
        try
        {
            client.Shutdown(SocketShutdown.Send);
            sendClosed = true;
        }
        catch (SocketException ex)
        {
            shutdownError = (int)ex.SocketErrorCode;
        }
        catch
        {
            shutdownError = -1;
        }

        DnfLog.Info(
            "server",
            $"Citris exit requested account={accountId} reason={reason} acknowledged={(sent ? 1u : 0u)} " +
            $"sendClosed={(sendClosed ? 1u : 0u)} wsa={shutdownError}; cleaning session");
        return DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_SAVE_GAME_OPTION_2(WireFrame frame)
    {
        byte[] keys = [];
        bool valid = accountId > 0 && WorldAndPvpPackets.ParseKeyBindings(frame.Body, out keys);
        bool saved = valid && services.Characters.SaveKeyBindings(accountId, keys);
        DnfLog.Info(
            "database",
            $"Citris key bindings saved account={accountId} valid={(valid ? 1u : 0u)} ok={(saved ? 1u : 0u)} bytes={keys.Length}");
        return DispatchResult.Continue;
    }
}
