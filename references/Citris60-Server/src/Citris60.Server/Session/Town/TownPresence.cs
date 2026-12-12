namespace Citris60.Server;

/// <summary>
/// 城镇在线角色视野广播、区域同步、跨连接异步队列投递与在线 GM 指令缓冲器
/// （1:1 对应 C++ session/town_presence.{h,cpp}；SendDungeonTransfers/TakeDungeonTransfer 分片位于 Session/PartyPvp/PartyDungeon.cs）。
/// </summary>
public sealed partial class TownPresence
{
    /// <summary>
    /// 频道在线玩家 ActorId 最大分配上限，与地下城动态实体起始 UID（<see cref="DungeonWorldState.MinRuntimeObjectId"/> = 10000）互不重叠。
    /// </summary>
    public const ushort MaxPlayerActorId = DungeonWorldState.MinRuntimeObjectId - 1;

    private readonly object _mutex = new();
    private readonly SortedDictionary<ushort, Connection> _connections = new();
    private ushort _nextActor = 1;

    private static Connection? LockAlive(Connection? conn) =>
        conn is not null && !conn.IsClosed ? conn : null;

    private static bool SameChannel(Connection left, Connection right) =>
        left.State.CharacterId > 0 &&
        right.State.CharacterId > 0 &&
        !left.Disconnect &&
        !right.Disconnect &&
        !left.Overflow &&
        !right.Overflow &&
        left.State.Channel == right.State.Channel;

    private static bool SameArea(Connection left, Connection right) =>
        left.Visible &&
        right.Visible &&
        left.State.Channel == right.State.Channel &&
        left.State.Town == right.State.Town &&
        left.State.Area == right.State.Area &&
        left.State.PrivateOwner == right.State.PrivateOwner;

    private static void Queue(Connection target, ushort opcode, byte[] body, bool areaScoped = true, byte type = 0)
    {
        if (target.Overflow)
            return;

        byte[] safeBody = body ?? [];
        const int maxPendingCount = 8192;
        const int maxPendingBytes = 4 * 1024 * 1024;

        // 挂机防溢出保护：当队列接近阈值时，优先淘汰旧的可丢弃同区域移动广播（NOTI 22），避免城镇挂机被周围高频移动撑爆断线
        if (target.Pending.Count >= maxPendingCount || safeBody.Length > maxPendingBytes - target.PendingBytes)
        {
            var node = target.Pending.First;
            while (node is not null &&
                   (target.Pending.Count >= maxPendingCount || safeBody.Length > maxPendingBytes - target.PendingBytes))
            {
                var next = node.Next;
                if (node.Value.AreaScoped && node.Value.Frame.Type == 0 && node.Value.Frame.ProtocolId == 22)
                {
                    target.PendingBytes -= node.Value.Frame.Body.Length;
                    target.Pending.Remove(node);
                }
                node = next;
            }

            if (areaScoped && type == 0 && opcode == 22 &&
                (target.Pending.Count >= maxPendingCount || safeBody.Length > maxPendingBytes - target.PendingBytes))
            {
                return;
            }
        }

        if (target.Pending.Count >= maxPendingCount || safeBody.Length > maxPendingBytes - target.PendingBytes)
        {
            target.Pending.Clear();
            target.PendingBytes = 0;
            target.Overflow = true;
            return;
        }

        var packet = new WireFrame
        {
            Type = type,
            ProtocolId = opcode,
            Body = safeBody.Length == 0 ? [] : (byte[])safeBody.Clone(),
        };
        target.PendingBytes += packet.Body.Length;
        target.Pending.AddLast(new Connection.PendingPacket
        {
            Frame = packet,
            AreaScoped = areaScoped,
            IsDungeonTransfer = false,
        });
    }

    public Connection? Acquire()
    {
        lock (_mutex)
        {
            for (uint attempt = 0; attempt < MaxPlayerActorId; attempt++)
            {
                ushort id = _nextActor++;
                if (_nextActor > MaxPlayerActorId)
                    _nextActor = 1;

                if (_connections.TryGetValue(id, out Connection? found))
                {
                    if (!found.IsClosed)
                        continue;
                    _connections.Remove(id);
                }

                var connection = new Connection(id);
                _connections[id] = connection;
                return connection;
            }
            return null;
        }
    }

    private void LeaveLocked(Connection connection, TownPresenceState? destination = null, byte activity = 0)
    {
        if (connection.State.CharacterId > 0)
        {
            var body = new ByteBuffer(2);
            body.U16(connection.ActorId);
            byte[] leaveRaw = body.Raw();

            List<ushort>? closedKeys = null;
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is null)
                {
                    closedKeys ??= [];
                    closedKeys.Add(kv.Key);
                    continue;
                }

                if (!ReferenceEquals(peer, connection) &&
                    !peer.Disconnect &&
                    !peer.Overflow &&
                    peer.State.CharacterId > 0 &&
                    peer.State.Channel == connection.State.Channel)
                {
                    if (destination is not null)
                    {
                        if (SameArea(connection, peer))
                        {
                            Queue(
                                peer,
                                23,
                                WorldAndPvpPackets.BuildUserArea(
                                    connection.ActorId,
                                    destination.Town,
                                    destination.Area,
                                    destination.X,
                                    destination.Y,
                                    destination.Direction));
                        }
                    }
                    else if (activity != 0)
                    {
                        Queue(peer, 3, WorldAndPvpPackets.BuildUserState(connection.ActorId, activity), areaScoped: false);
                    }
                    else
                    {
                        Queue(peer, 6, leaveRaw, areaScoped: false);
                    }
                }
            }

            if (closedKeys is not null)
            {
                foreach (ushort key in closedKeys)
                    _connections.Remove(key);
            }
        }

        connection.Visible = false;
        connection.Activity = activity;

        var node = connection.Pending.First;
        while (node is not null)
        {
            var next = node.Next;
            if (node.Value.AreaScoped)
            {
                connection.PendingBytes -= node.Value.Frame.Body.Length;
                connection.Pending.Remove(node);
            }
            node = next;
        }
    }

    public void EnterDungeon(Connection? connection)
    {
        if (LockAlive(connection) is null)
            return;

        lock (_mutex)
        {
            bool leavingTown = connection!.Visible;
            LeaveLocked(connection, destination: null, activity: 1);

            // A66 GameWorld::goto_dungeon 在组队选图突发包前向离开者发送 area=255 的通知 23。
            // Citris case 23 即使 actor 为自身也会置位本地 UI 完成标志；State 仍保留真实门点以便返回城镇。
            if (leavingTown)
            {
                TownPresenceState s = connection.State;
                Queue(
                    connection,
                    23,
                    WorldAndPvpPackets.BuildUserArea(connection.ActorId, s.Town, byte.MaxValue, s.X, s.Y, s.Direction),
                    areaScoped: false);
            }
        }
    }

    public void EnterPvp(Connection? connection)
    {
        if (LockAlive(connection) is null)
            return;

        lock (_mutex)
        {
            LeaveLocked(connection!, destination: null, activity: 2);
        }
    }

    public void Leave(Connection? connection, bool forgetCharacter = false)
    {
        if (connection is null)
            return;

        lock (_mutex)
        {
            LeaveLocked(connection);
            if (forgetCharacter)
            {
                connection.DungeonTransfer = null;
                connection.Pending.Clear();
                connection.PendingBytes = 0;
                connection.PendingGmCommands.Clear();
                MarkFriendsChangedLocked(connection.State.CharacterId);
                MarkGuildRosterChangedLocked(connection.State.CharacterId);
                connection.WatchedFriends.Clear();
                connection.FriendsChanged = false;
                connection.WatchedGuildMembers.Clear();
                connection.GuildRosterChanged = false;
                connection.State = new TownPresenceState();
                connection.MarkClosed();
                _connections.Remove(connection.ActorId);
            }
        }
    }

    public void SetTownGhost(Connection? connection, bool ghost)
    {
        if (LockAlive(connection) is null)
            return;

        lock (_mutex)
        {
            if (!connection!.Visible)
                return;

            connection.State.VillageSiegeGhost = ghost;
            connection.Activity = ghost ? (byte)5 : (byte)0;
            byte[] stateBody = WorldAndPvpPackets.BuildUserState(connection.ActorId, connection.Activity);
            Queue(connection, 3, stateBody, areaScoped: false);

            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null && peer.Visible && !ReferenceEquals(peer, connection) && SameChannel(connection, peer))
                    Queue(peer, 3, stateBody, areaScoped: false);
            }
        }
    }

    public bool Enter(Connection? connection, TownPresenceState state)
    {
        if (LockAlive(connection) is null || state is null || state.Identity is null || state.Identity.Length == 0)
            return false;

        lock (_mutex)
        {
            if (connection!.Disconnect || connection.Overflow)
                return false;

            TownPresenceState nextState = state.Clone();
            bool sameCharacter = connection.State.CharacterId == nextState.CharacterId &&
                                 connection.State.Channel == nextState.Channel;

            LeaveLocked(connection, sameCharacter ? nextState : null);

            if (connection.State.CharacterId != nextState.CharacterId ||
                connection.State.Channel != nextState.Channel)
            {
                connection.Pending.Clear();
                connection.PendingBytes = 0;
            }

            long previousCharacter = connection.State.CharacterId;
            connection.State = nextState;
            connection.Visible = true;
            connection.Activity = connection.State.VillageSiegeGhost ? (byte)5 : (byte)0;

            if (!sameCharacter)
            {
                MarkFriendsChangedLocked(previousCharacter);
                MarkFriendsChangedLocked(connection.State.CharacterId);
                MarkGuildRosterChangedLocked(previousCharacter);
                MarkGuildRosterChangedLocked(connection.State.CharacterId);
            }

            var peers = new List<Connection>();
            List<ushort>? closedKeys = null;
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is null)
                {
                    closedKeys ??= [];
                    closedKeys.Add(kv.Key);
                    continue;
                }

                if (!ReferenceEquals(peer, connection) && SameChannel(connection, peer))
                {
                    Queue(connection, 2, peer.State.Identity, areaScoped: false);
                    Queue(connection, 3, WorldAndPvpPackets.BuildUserState(peer.ActorId, peer.Activity), areaScoped: false);
                    // 仅向处于城镇视野（Visible）的玩家实时推送新进城玩家详情与状态；
                    // 处于选图界面或地下城/决斗场中的玩家在其返回城镇调用 Enter 时会自动全量同步同频道在线列表。
                    if (peer.Visible)
                    {
                        Queue(peer, 2, connection.State.Identity, areaScoped: false);
                        Queue(peer, 3, WorldAndPvpPackets.BuildUserState(connection.ActorId, connection.Activity), areaScoped: false);
                    }

                    if (SameArea(connection, peer))
                    {
                        peers.Add(peer);
                        Queue(
                            peer,
                            23,
                            WorldAndPvpPackets.BuildUserArea(
                                connection.ActorId,
                                connection.State.Town,
                                connection.State.Area,
                                connection.State.X,
                                connection.State.Y,
                                connection.State.Direction));
                    }
                }
            }

            if (closedKeys is not null)
            {
                foreach (ushort key in closedKeys)
                    _connections.Remove(key);
            }

            TownPresenceState s = connection.State;
            Queue(connection, 23, WorldAndPvpPackets.BuildUserArea(connection.ActorId, s.Town, s.Area, s.X, s.Y, s.Direction));

            var area = new ByteBuffer(4 + (peers.Count + 1) * 8);
            area.U8(s.Town);
            area.U8(s.Area);
            area.U16((ushort)(peers.Count + 1));
            peers.Insert(0, connection);
            foreach (Connection peer in peers)
            {
                area.U16(peer.ActorId);
                area.U16(peer.State.X);
                area.U16(peer.State.Y);
                area.U8(peer.State.Direction);
                area.U8(3);
            }
            Queue(connection, 24, area.Raw());
            return !connection.Overflow;
        }
    }

    public void Move(Connection? connection, ushort x, ushort y, byte direction, ushort speed)
    {
        if (LockAlive(connection) is null)
            return;

        lock (_mutex)
        {
            if (!connection!.Visible)
                return;

            TownPresenceState state = connection.State;
            state.X = x;
            state.Y = y;
            state.Direction = direction;

            var body = new ByteBuffer(9);
            body.U16(connection.ActorId);
            body.U16(x);
            body.U16(y);
            body.U8(direction);
            body.U16(speed);
            byte[] raw = body.Raw();

            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null && !ReferenceEquals(peer, connection) && SameArea(connection, peer))
                    Queue(peer, 22, raw);
            }
        }
    }

    public void SendToArea(Connection? sender, WireFrame packet)
    {
        if (LockAlive(sender) is null || packet is null)
            return;

        lock (_mutex)
        {
            if (!sender!.Visible || sender.Disconnect || sender.Overflow)
                return;

            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null && SameArea(sender, peer) && !peer.Disconnect)
                    Queue(peer, packet.ProtocolId, packet.Body);
            }
        }
    }

    public void Refresh(Connection? connection, byte[] identity)
    {
        if (LockAlive(connection) is null || identity is null || identity.Length == 0)
            return;

        lock (_mutex)
        {
            if (identity.AsSpan().SequenceEqual(connection!.State.Identity))
                return;

            byte[] identityCopy = (byte[])identity.Clone();
            connection.State.Identity = identityCopy;
            byte[] stateBody = WorldAndPvpPackets.BuildUserState(connection.ActorId, connection.Activity);

            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null && peer.Visible && !ReferenceEquals(peer, connection) && SameChannel(connection, peer))
                {
                    Queue(peer, 2, identityCopy, areaScoped: false);
                    Queue(peer, 3, stateBody, areaScoped: false);
                }
            }
        }
    }

    public bool Drain(Connection? connection, List<WireFrame> packets)
    {
        if (connection is null)
            return true;

        lock (_mutex)
        {
            if (connection.IsClosed || connection.Overflow || connection.Disconnect)
                return false;

            while (connection.Pending.Count > 0 && !connection.Pending.First!.Value.IsDungeonTransfer)
            {
                Connection.PendingPacket pending = connection.Pending.First.Value;
                connection.PendingBytes -= pending.Frame.Body.Length;
                packets.Add(pending.Frame);
                connection.Pending.RemoveFirst();
            }
            return true;
        }
    }

    public bool Drain(Connection? connection, Queue<WireFrame> packets)
    {
        if (connection is null)
            return true;

        lock (_mutex)
        {
            if (connection.IsClosed || connection.Overflow || connection.Disconnect)
                return false;

            while (connection.Pending.Count > 0 && !connection.Pending.First!.Value.IsDungeonTransfer)
            {
                Connection.PendingPacket pending = connection.Pending.First.Value;
                connection.PendingBytes -= pending.Frame.Body.Length;
                packets.Enqueue(pending.Frame);
                connection.Pending.RemoveFirst();
            }
            return true;
        }
    }

    public bool Identity(Connection? connection, ushort actor, out byte[] body)
    {
        body = [];
        if (LockAlive(connection) is null)
            return false;

        lock (_mutex)
        {
            if (!_connections.TryGetValue(actor, out Connection? rawPeer))
                return false;

            Connection? peer = LockAlive(rawPeer);
            if (peer is null || !SameChannel(connection!, peer))
                return false;

            body = (byte[])peer.State.Identity.Clone();
            return true;
        }
    }

    public Connection? FindOnlineCharacter(long character)
    {
        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? player = LockAlive(kv.Value);
                if (player is not null && !player.Disconnect && !player.Overflow && player.State.CharacterId == character)
                    return player;
            }
            return null;
        }
    }

    public bool Snapshot(Connection? connection, out TownPresenceState state, bool requireTown = true)
    {
        state = new TownPresenceState();
        if (LockAlive(connection) is null)
            return false;

        lock (_mutex)
        {
            if (connection!.Disconnect ||
                connection.Overflow ||
                connection.State.CharacterId == 0 ||
                (requireTown && !connection.Visible))
            {
                return false;
            }

            state = connection.State.Clone();
            return true;
        }
    }

    public bool Lookup(Connection? requester, ushort actor, out TownPresenceState state, out Connection? target)
    {
        state = new TownPresenceState();
        target = null;
        if (LockAlive(requester) is null)
            return false;

        lock (_mutex)
        {
            if (!_connections.TryGetValue(actor, out Connection? rawPeer))
                return false;

            Connection? peer = LockAlive(rawPeer);
            if (peer is null ||
                !SameArea(requester!, peer) ||
                peer.Disconnect ||
                requester!.Disconnect ||
                peer.Overflow ||
                requester.Overflow)
            {
                return false;
            }

            state = peer.State.Clone();
            target = peer;
            return true;
        }
    }

    public bool LookupChannel(Connection? requester, ushort actor, out TownPresenceState state, out Connection? target, bool requireTown = true)
    {
        state = new TownPresenceState();
        target = null;
        if (LockAlive(requester) is null)
            return false;

        lock (_mutex)
        {
            if (!_connections.TryGetValue(actor, out Connection? rawPeer))
                return false;

            Connection? peer = LockAlive(rawPeer);
            if (peer is null ||
                !SameChannel(requester!, peer) ||
                (requireTown && (!requester!.Visible || !peer.Visible)))
            {
                return false;
            }

            state = peer.State.Clone();
            target = peer;
            return true;
        }
    }

    public bool FindName(Connection? requester, string name, out TownPresenceState state, out Connection? target)
    {
        state = new TownPresenceState();
        target = null;
        if (LockAlive(requester) is null || string.IsNullOrEmpty(name))
            return false;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is null ||
                    !SameArea(requester!, peer) ||
                    peer.Disconnect ||
                    requester!.Disconnect ||
                    peer.Overflow ||
                    requester.Overflow ||
                    !string.Equals(peer.State.Name, name, StringComparison.Ordinal))
                {
                    continue;
                }

                state = peer.State.Clone();
                target = peer;
                return true;
            }
            return false;
        }
    }

    public Connection? FindOnlineName(string name)
    {
        if (string.IsNullOrEmpty(name))
            return null;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null &&
                    !peer.Disconnect &&
                    !peer.Overflow &&
                    peer.State.CharacterId != 0 &&
                    string.Equals(peer.State.Name, name, StringComparison.Ordinal))
                {
                    return peer;
                }
            }
            return null;
        }
    }

    public bool Send(Connection? target, WireFrame packet, long expectedCharacter = 0)
    {
        if (LockAlive(target) is null || packet is null)
            return false;

        lock (_mutex)
        {
            if (target!.Disconnect ||
                target.Overflow ||
                (expectedCharacter != 0 && target.State.CharacterId != expectedCharacter))
            {
                return false;
            }

            Queue(target, packet.ProtocolId, packet.Body, areaScoped: false, type: packet.Type);
            return !target.Overflow;
        }
    }

    public void SendToCharacters(IReadOnlyList<long> characters, WireFrame packet)
    {
        if (characters is null || characters.Count == 0 || packet is null)
            return;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null &&
                    !peer.Disconnect &&
                    !peer.Overflow &&
                    peer.State.CharacterId > 0 &&
                    ContainsId(characters, peer.State.CharacterId))
                {
                    Queue(peer, packet.ProtocolId, packet.Body, areaScoped: false, type: packet.Type);
                }
            }
        }
    }

    public void BroadcastOnline(WireFrame packet, int channel = -1)
    {
        if (packet is null)
            return;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null &&
                    !peer.Disconnect &&
                    !peer.Overflow &&
                    peer.State.CharacterId > 0 &&
                    (channel < 0 || peer.State.Channel == channel))
                {
                    Queue(peer, packet.ProtocolId, packet.Body, areaScoped: false, type: packet.Type);
                }
            }
        }
    }

    public void Broadcast(byte channel, WireFrame packet, IReadOnlyList<Connection?>? extra = null)
    {
        if (packet is null)
            return;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? peer = LockAlive(kv.Value);
                if (peer is not null &&
                    !peer.Disconnect &&
                    ((peer.Visible && peer.State.Channel == channel) || ContainsConnection(extra, peer)))
                {
                    Queue(peer, packet.ProtocolId, packet.Body, areaScoped: false, type: packet.Type);
                }
            }
        }
    }

    public bool DisconnectPlayer(Connection? target)
    {
        if (LockAlive(target) is null)
            return false;

        lock (_mutex)
        {
            if (target!.Disconnect)
                return false;

            target.Disconnect = true;
            MarkGuildRosterChangedLocked(target.State.CharacterId);
            return true;
        }
    }

    public void UpdateStatus(Connection? player, ushort fatigue, byte stamina)
    {
        if (LockAlive(player) is null)
            return;

        lock (_mutex)
        {
            player!.State.Fatigue = fatigue;
            player.State.Stamina = stamina;
        }
    }

    public bool UpdateNetwork(Connection? player, PeerAddress address)
    {
        if (LockAlive(player) is null || !address.Valid())
            return false;

        lock (_mutex)
        {
            if (player!.Disconnect ||
                player.Overflow ||
                player.State.CharacterId == 0 ||
                player.State.Network == address)
            {
                return false;
            }

            player.State.Network = address;
            return true;
        }
    }

    public void MarkGuildChanged(IReadOnlyList<long> characters)
    {
        if (characters is null || characters.Count == 0)
            return;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? player = LockAlive(kv.Value);
                if (player is not null && ContainsId(characters, player.State.CharacterId))
                    player.GuildChanged = true;
            }
        }
    }

    public bool TakeGuildChanged(Connection? player)
    {
        lock (_mutex)
        {
            if (LockAlive(player) is null)
                return false;

            bool changed = player!.GuildChanged;
            player.GuildChanged = false;
            return changed;
        }
    }

    public void WatchGuildMembers(Connection? player, IReadOnlyList<long> members)
    {
        if (LockAlive(player) is null)
            return;

        lock (_mutex)
        {
            player!.WatchedGuildMembers = members is null ? [] : [.. members];
        }
    }

    private void MarkGuildRosterChangedLocked(long character)
    {
        if (character <= 0)
            return;

        foreach (var kv in _connections)
        {
            Connection? peer = LockAlive(kv.Value);
            if (peer is not null && peer.WatchedGuildMembers.Contains(character))
                peer.GuildRosterChanged = true;
        }
    }

    public bool TakeGuildRosterChanged(Connection? player)
    {
        if (LockAlive(player) is null)
            return false;

        lock (_mutex)
        {
            bool changed = player!.GuildRosterChanged;
            player.GuildRosterChanged = false;
            return changed;
        }
    }

    public void WatchFriends(Connection? player, IReadOnlyList<long> friends)
    {
        if (LockAlive(player) is null)
            return;

        lock (_mutex)
        {
            player!.WatchedFriends = friends is null ? [] : [.. friends];
        }
    }

    private void MarkFriendsChangedLocked(long character)
    {
        if (character <= 0)
            return;

        foreach (var kv in _connections)
        {
            Connection? peer = LockAlive(kv.Value);
            if (peer is not null && peer.WatchedFriends.Contains(character))
                peer.FriendsChanged = true;
        }
    }

    public void MarkFriendsChanged(long character)
    {
        lock (_mutex)
        {
            MarkFriendsChangedLocked(character);
        }
    }

    public bool TakeFriendsChanged(Connection? player)
    {
        if (LockAlive(player) is null)
            return false;

        lock (_mutex)
        {
            bool changed = player!.FriendsChanged;
            player.FriendsChanged = false;
            return changed;
        }
    }

    public List<(ushort ActorId, long AccountId, long CharacterId)> ListOnlinePlayers(long accountIdFilter = 0)
    {
        var list = new List<(ushort ActorId, long AccountId, long CharacterId)>();
        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? player = LockAlive(kv.Value);
                if (player is not null &&
                    !player.Disconnect &&
                    !player.Overflow &&
                    player.State.AccountId > 0 &&
                    player.State.CharacterId > 0 &&
                    (accountIdFilter <= 0 || player.State.AccountId == accountIdFilter))
                {
                    list.Add((player.ActorId, player.State.AccountId, player.State.CharacterId));
                }
            }
        }
        return list;
    }

    public bool QueueGmCommand(long accountId, long characterId, string command)
    {
        if (accountId <= 0 || characterId <= 0 || string.IsNullOrEmpty(command))
            return false;

        lock (_mutex)
        {
            foreach (var kv in _connections)
            {
                Connection? player = LockAlive(kv.Value);
                if (player is not null &&
                    !player.Disconnect &&
                    !player.Overflow &&
                    player.State.AccountId == accountId &&
                    player.State.CharacterId == characterId)
                {
                    if (player.PendingGmCommands.Count >= 64)
                        return false;

                    player.PendingGmCommands.Enqueue(command);
                    return true;
                }
            }
            return false;
        }
    }

    public void DrainGmCommands(Connection? connection, List<string> commands)
    {
        commands.Clear();
        if (LockAlive(connection) is null)
            return;

        lock (_mutex)
        {
            if (connection!.Disconnect || connection.Overflow)
                return;

            while (connection.PendingGmCommands.Count > 0)
                commands.Add(connection.PendingGmCommands.Dequeue());
        }
    }

    private static bool ContainsId(IReadOnlyList<long> list, long target)
    {
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] == target)
                return true;
        }
        return false;
    }

    private static bool ContainsConnection(IReadOnlyList<Connection?>? list, Connection target)
    {
        if (list is null)
            return false;

        for (int i = 0; i < list.Count; i++)
        {
            if (ReferenceEquals(list[i], target))
                return true;
        }
        return false;
    }
}
