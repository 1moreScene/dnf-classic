using System.Runtime.CompilerServices;
using System.Text;

namespace Citris60.Server;

/// <summary>
/// 组队入场快照一致性互斥锁守卫（对应 C++ PartyRegistry::LockEntry 返回的 std::unique_lock&lt;std::mutex&gt;）。
/// Dispose / Unlock 时幂等释放 PartyRegistry._mutex。
/// </summary>
public sealed class PartyEntryLock : IDisposable
{
    private object? _mutex;
    private bool _locked;

    public PartyEntryLock()
    {
    }

    internal PartyEntryLock(object mutex)
    {
        _mutex = mutex;
        Monitor.Enter(mutex, ref _locked);
    }

    public bool OwnsLock => _locked;
    public bool IsLocked => _locked;

    public bool owns_lock() => _locked;

    public void Unlock()
    {
        if (_locked && _mutex is not null)
        {
            _locked = false;
            Monitor.Exit(_mutex);
        }
        _mutex = null;
    }

    public void unlock() => Unlock();

    public void Dispose() => Unlock();
}

/// <summary>
/// 组队房间、邀请应答、队长移交/踢人、入场选图快照与 P2P 地址广播注册表
/// （1:1 对应 C++ session/party_registry.h 与 session/party_registry.cpp）。
/// </summary>
public sealed partial class PartyRegistry
{
    private const ulong InvitationDurationMs = 30_000UL;

    private sealed class Party
    {
        public PartyIdentity Identity { get; set; } = new();
        public byte Title { get; set; }
        public byte Capacity { get; set; } = 4;
        public byte Leader { get; set; }
        public string Name { get; set; } = string.Empty;
        public byte[] NameBytes { get; set; } = [];
        public TownPresence.Connection?[] Members { get; } = new TownPresence.Connection?[4];
    }

    private sealed class Invitation
    {
        public TownPresence.Connection? Source { get; init; }
        public TownPresence.Connection? Target { get; init; }
        public ulong Expires { get; init; }
        public PartyIdentity? SourceParty { get; init; }
        public PartyIdentity? TargetParty { get; init; }
        public long SourceCharacter { get; init; }
        public long TargetCharacter { get; init; }
    }

    private readonly object _mutex = new();
    private readonly SortedDictionary<ushort, Party> _parties = new();
    private readonly Dictionary<ushort, ushort> _membership = [];
    private readonly Dictionary<(ushort SourceActor, ushort TargetActor), Invitation> _invitations = [];
    private ushort _nextId = 1;

    private static bool IsAlive(TownPresence.Connection? conn) =>
        conn is not null && !conn.IsClosed;

    private static TownPresence.Connection? LockAlive(TownPresence.Connection? conn) =>
        conn is not null && !conn.IsClosed ? conn : null;

    private static bool TryEncodePartyName(string? name, out byte[] wireBytes)
    {
        wireBytes = [];
        if (string.IsNullOrEmpty(name))
            return true;

        if (name.Contains('\0'))
            return false;

        // 兼容直接以 Latin1 包装传入的原始客户端多字节切片
        bool allLatin1 = true;
        bool hasHighByte = false;
        foreach (char ch in name)
        {
            if (ch > 0xFF)
            {
                allLatin1 = false;
                break;
            }
            if (ch >= 0x80)
                hasHighByte = true;
        }

        if (allLatin1 && hasHighByte)
        {
            byte[] raw = Encoding.Latin1.GetBytes(name);
            if (raw.Length > 31 || raw.AsSpan().IndexOf((byte)0) >= 0)
                return false;
            wireBytes = raw;
            return true;
        }

        if (ClientText.EncodeClientText(name, 32, out byte[] encoded))
        {
            if (encoded.Length > 31 || encoded.AsSpan().IndexOf((byte)0) >= 0)
                return false;
            wireBytes = encoded;
            return true;
        }

        if (allLatin1)
        {
            byte[] ascii = Encoding.Latin1.GetBytes(name);
            if (ascii.Length <= 31 && ascii.AsSpan().IndexOf((byte)0) < 0)
            {
                wireBytes = ascii;
                return true;
            }
        }

        return false;
    }

    private static void CopyPresenceState(TownPresenceState source, TownPresenceState target)
    {
        target.Channel = source.Channel;
        target.Town = source.Town;
        target.Area = source.Area;
        target.Direction = source.Direction;
        target.X = source.X;
        target.Y = source.Y;
        target.PrivateOwner = source.PrivateOwner;
        target.Identity = [.. source.Identity];
        target.AccountId = source.AccountId;
        target.CharacterId = source.CharacterId;
        target.Slot = source.Slot;
        target.Fatigue = source.Fatigue;
        target.Stamina = source.Stamina;
        target.VillageSiegeGhost = source.VillageSiegeGhost;
        target.Name = source.Name;
        target.Network = source.Network;
    }

    private static WireFrame BuildPartyPeerAddresses(TownPresence town, IReadOnlyList<TownPresence.Connection> members) =>
        RequestPackets.BuildPeerAddresses(
            members,
            (TownPresence.Connection member, out ushort actorId, out long accountId, out PeerAddress net, out byte stamina) =>
            {
                actorId = 0;
                accountId = 0;
                net = default;
                stamina = 0;
                if (!IsAlive(member) || !town.Snapshot(member, out TownPresenceState state, false))
                    return false;
                actorId = member.ActorId;
                accountId = state.AccountId;
                net = state.Network;
                stamina = state.Stamina;
                return true;
            });

    public bool Chat(TownPresence town, TownPresence.Connection? player, WireFrame packet)
    {
        if (!IsAlive(player))
            return false;

        lock (_mutex)
        {
            Party? party = Find(player!.ActorId);
            if (party is null)
                return false;

            bool isMember = false;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (ReferenceEquals(LockAlive(party.Members[i]), player))
                {
                    isMember = true;
                    break;
                }
            }
            if (!isMember)
                return false;

            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                if (peer is not null)
                    town.Send(peer, packet.Clone());
            }
            return true;
        }
    }

    private Party? Find(ushort actor)
    {
        if (!_membership.TryGetValue(actor, out ushort partyId))
            return null;
        return _parties.TryGetValue(partyId, out Party? party) ? party : null;
    }

    private Party? Create(TownPresence.Connection leader, TownPresenceState state)
    {
        for (uint attempt = 0; attempt < ushort.MaxValue - 1u; attempt++)
        {
            ushort id = _nextId++;
            if (_nextId == ushort.MaxValue)
                _nextId = 1;
            if (_parties.ContainsKey(id))
                continue;

            var party = new Party
            {
                Identity = new PartyIdentity
                {
                    Id = id,
                    Leader = state.CharacterId,
                    Channel = state.Channel,
                },
            };
            party.Members[0] = leader;
            _parties[id] = party;
            _membership[leader.ActorId] = id;
            return party;
        }
        return null;
    }

    private void Publish(TownPresence town, Party party, byte mode, TownPresence.Connection? target = null)
    {
        TownPresence.Connection? aliveTarget = LockAlive(target);

        void Send(WireFrame frame)
        {
            if (target is not null)
            {
                if (aliveTarget is not null)
                    town.Send(aliveTarget, frame);
            }
            else
            {
                var members = new List<TownPresence.Connection>(4);
                for (int i = 0; i < party.Members.Length; i++)
                {
                    TownPresence.Connection? peer = LockAlive(party.Members[i]);
                    if (peer is not null)
                        members.Add(peer);
                }
                town.Broadcast(party.Identity.Channel, frame, members);
            }
        }

        if (mode != 3)
        {
            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                if (peer is null || !town.Snapshot(peer, out TownPresenceState state, false))
                    continue;

                var identity = new WireFrame
                {
                    ProtocolId = 2,
                    Body = [.. state.Identity],
                };
                Send(identity);
            }
        }

        var body = new ByteBuffer(64);
        body.U16(1);
        body.U16(party.Identity.Id);
        body.U8(mode);

        if (mode <= 1)
        {
            body.U8(party.Title);
            if (party.Title == 0)
            {
                body.U32((uint)party.NameBytes.Length);
                body.Append(party.NameBytes);
            }
            body.U8(party.Capacity);
        }

        if (mode == 0 || mode == 2)
        {
            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                body.U16(peer is not null ? peer.ActorId : ushort.MaxValue);
                body.U8(peer is not null ? (byte)1 : byte.MaxValue);
            }
            body.U8(party.Leader);
        }

        if (mode == 0 || mode == 2)
            SendNetwork(town, party, target);

        static uint ActorOf(TownPresence.Connection? member)
        {
            TownPresence.Connection? peer = LockAlive(member);
            return peer is not null ? peer.ActorId : ushort.MaxValue;
        }

        DnfLog.Info(
            "server",
            $"Citris party publish party={party.Identity.Id} mode={mode} target={(aliveTarget is not null ? aliveTarget.ActorId : 0)} " +
            $"leader={party.Leader} members={ActorOf(party.Members[0])},{ActorOf(party.Members[1])},{ActorOf(party.Members[2])},{ActorOf(party.Members[3])}");

        Send(new WireFrame
        {
            ProtocolId = 9,
            Body = body.Raw(),
        });
    }

    private void SendNetwork(TownPresence town, Party party, TownPresence.Connection? target = null)
    {
        TownPresence.Connection? aliveTarget = LockAlive(target);
        if (target is not null && aliveTarget is null)
            return;

        var members = new List<TownPresence.Connection>(4);
        for (int i = 0; i < party.Members.Length; i++)
        {
            TownPresence.Connection? peer = LockAlive(party.Members[i]);
            if (peer is not null &&
                town.Snapshot(peer, out TownPresenceState state, false) &&
                state.Channel == party.Identity.Channel)
            {
                members.Add(peer);
            }
        }

        if (aliveTarget is not null && !members.Exists(m => ReferenceEquals(m, aliveTarget)))
            return;

        WireFrame frame = BuildPartyPeerAddresses(town, members);
        if (frame.Body.Length == 0 || frame.Body[0] == 0)
            return;

        if (aliveTarget is not null)
        {
            town.Send(aliveTarget, frame);
        }
        else
        {
            foreach (TownPresence.Connection member in members)
                town.Send(member, frame.Clone());
        }
    }

    public void RefreshNetwork(TownPresence town, TownPresence.Connection? player)
    {
        if (!IsAlive(player))
            return;

        lock (_mutex)
        {
            Party? party = Find(player!.ActorId);
            if (party is null)
                return;

            bool isMember = false;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (ReferenceEquals(LockAlive(party.Members[i]), player))
                {
                    isMember = true;
                    break;
                }
            }
            if (!isMember)
                return;

            SendNetwork(town, party);
        }
    }

    private void ExpireInvitations()
    {
        ulong now = ServerSession.TickMs();
        List<(ushort SourceActor, ushort TargetActor)>? expiredKeys = null;
        foreach (var kv in _invitations)
        {
            Invitation inv = kv.Value;
            if (inv.Expires <= now || !IsAlive(inv.Source) || !IsAlive(inv.Target))
            {
                expiredKeys ??= [];
                expiredKeys.Add(kv.Key);
            }
        }

        if (expiredKeys is not null)
        {
            foreach (var key in expiredKeys)
                _invitations.Remove(key);
        }
    }

    private static bool IsPartyMember(Party party, TownPresence.Connection player)
    {
        for (int i = 0; i < party.Members.Length; i++)
        {
            if (ReferenceEquals(LockAlive(party.Members[i]), player))
                return true;
        }
        return false;
    }

    /// <summary>
    /// 校验队伍当前全员处于同频道城镇内（不在副本或决斗场中）且队长在线有效，同时统计当前人数与首个空槽位。
    /// </summary>
    private static bool TryInspectTownParty(
        TownPresence town,
        Party party,
        out TownPresence.Connection? leaderConn,
        out TownPresenceState leaderState,
        out int memberCount,
        out int freeSlot)
    {
        leaderConn = null;
        leaderState = new TownPresenceState();
        memberCount = 0;
        freeSlot = party.Members.Length;

        if (party.Leader >= party.Members.Length)
            return false;

        TownPresence.Connection? host = LockAlive(party.Members[party.Leader]);
        if (host is null ||
            !town.Snapshot(host, out leaderState) ||
            leaderState.CharacterId != party.Identity.Leader ||
            leaderState.Channel != party.Identity.Channel)
        {
            return false;
        }

        for (int i = 0; i < party.Members.Length; i++)
        {
            TownPresence.Connection? peer = LockAlive(party.Members[i]);
            if (peer is null)
            {
                if (freeSlot == party.Members.Length)
                    freeSlot = i;
                continue;
            }

            if (!town.Snapshot(peer, out TownPresenceState peerState) ||
                peerState.Channel != party.Identity.Channel)
            {
                return false;
            }

            memberCount++;
        }

        leaderConn = host;
        return memberCount > 0;
    }

    public byte SetInfo(
        TownPresence town,
        TownPresence.Connection? player,
        byte title,
        byte capacity,
        string name = "")
    {
        name ??= string.Empty;
        lock (_mutex)
        {
            if (!IsAlive(player) ||
                !town.Snapshot(player, out TownPresenceState state) ||
                title > 6 ||
                capacity < 1 ||
                capacity > 4 ||
                (title != 0 && name.Length != 0) ||
                !TryEncodePartyName(name, out byte[] nameBytes))
            {
                return 19;
            }

            Party? party = Find(player!.ActorId);
            bool existing = party is not null;
            if (party is not null)
            {
                if (!ReferenceEquals(LockAlive(party.Members[party.Leader]), player))
                    return 19;

                int count = 0;
                for (int i = 0; i < party.Members.Length; i++)
                {
                    if (IsAlive(party.Members[i]))
                        count++;
                }
                if (count > capacity)
                    return 4;
            }
            else
            {
                party = Create(player, state);
            }

            if (party is null)
                return 4;

            party.Title = title;
            party.Capacity = capacity;
            party.Name = name;
            party.NameBytes = nameBytes;
            Publish(town, party, existing ? (byte)1 : (byte)0);
            return 0;
        }
    }

    public byte Invite(TownPresence town, TownPresence.Connection? player, ushort target, uint argument)
    {
        lock (_mutex)
        {
            ExpireInvitations();
            if (!IsAlive(player) ||
                !town.Snapshot(player, out TownPresenceState state) ||
                !town.LookupChannel(player, target, out TownPresenceState targetState, out TownPresence.Connection? targetConn) ||
                !IsAlive(targetConn) ||
                ReferenceEquals(targetConn, player))
            {
                return 3;
            }

            Party? sourceParty = Find(player!.ActorId);
            Party? targetParty = Find(target);
            if (sourceParty is not null && targetParty is not null)
                return 18;

            TownPresence.Connection recipientConn = targetConn!;
            TownPresenceState recipientState = targetState;

            if (sourceParty is not null)
            {
                // 场景 ①：已在队伍中的成员（队长或普通队员）向无队路人发起组队邀请
                if (!IsPartyMember(sourceParty, player) ||
                    !TryInspectTownParty(town, sourceParty, out _, out _, out int count, out _))
                {
                    return 19;
                }

                if (count >= sourceParty.Capacity)
                    return 4;
            }
            else if (targetParty is not null)
            {
                // 场景 ②：无队路人右键点击队伍成员（队长或普通队员）申请入队，自动路由至该队在线城镇队长
                if (!IsPartyMember(targetParty, targetConn!) ||
                    !TryInspectTownParty(town, targetParty, out TownPresence.Connection? leaderConn, out TownPresenceState leaderState, out int count, out _) ||
                    leaderConn is null ||
                    ReferenceEquals(leaderConn, player))
                {
                    return 19;
                }

                if (count >= targetParty.Capacity)
                    return 4;

                recipientConn = leaderConn;
                recipientState = leaderState;
            }

            var inviteKey = (player.ActorId, recipientConn.ActorId);
            if (_invitations.ContainsKey(inviteKey))
                return 18;

            var body = new ByteBuffer(11);
            body.U16(player.ActorId);
            body.U8(0);
            body.U32(argument);
            body.U16(state.Fatigue);
            body.U16(state.Stamina);

            var notice = new WireFrame
            {
                ProtocolId = 7,
                Body = body.Raw(),
            };
            if (!town.Send(recipientConn, notice))
                return 3;

            _invitations[inviteKey] = new Invitation
            {
                Source = player,
                Target = recipientConn,
                Expires = ServerSession.TickMs() + InvitationDurationMs,
                SourceParty = sourceParty?.Identity,
                TargetParty = targetParty?.Identity,
                SourceCharacter = state.CharacterId,
                TargetCharacter = recipientState.CharacterId,
            };
            return 0;
        }
    }

    public byte Accept(TownPresence town, TownPresence.Connection? player, ushort source)
    {
        lock (_mutex)
        {
            ExpireInvitations();
            if (!IsAlive(player))
                return 19;

            var inviteKey = (source, player!.ActorId);
            if (!_invitations.TryGetValue(inviteKey, out Invitation? pending))
                return 19;

            TownPresence.Connection? sourceConn = LockAlive(pending.Source);
            if (sourceConn is null ||
                sourceConn.ActorId != source ||
                !ReferenceEquals(LockAlive(pending.Target), player))
            {
                return 19;
            }

            PartyIdentity? sourceIdentity = pending.SourceParty;
            PartyIdentity? targetIdentity = pending.TargetParty;
            long sourceCharacter = pending.SourceCharacter;
            long targetCharacter = pending.TargetCharacter;
            _invitations.Remove(inviteKey);

            if (!town.Snapshot(player, out TownPresenceState state) ||
                !town.LookupChannel(player, source, out TownPresenceState sourceState, out TownPresence.Connection? verified) ||
                !ReferenceEquals(verified, sourceConn))
            {
                return 3;
            }

            if (state.CharacterId != targetCharacter || sourceState.CharacterId != sourceCharacter)
                return 19;

            Party? sourceParty = Find(source);
            Party? targetParty = Find(player.ActorId);
            if (sourceParty is not null && targetParty is not null)
                return 18;

            Party? party;
            TownPresence.Connection joining;
            int freeSlot;
            bool created = false;

            if (sourceIdentity is not null)
            {
                // 场景 ①：有队成员 M 邀请无队路人 P，当前点同意者为 P
                if (targetParty is not null)
                    return 18;
                if (sourceParty is null ||
                    !ReferenceEquals(sourceParty.Identity, sourceIdentity) ||
                    !IsPartyMember(sourceParty, sourceConn) ||
                    !TryInspectTownParty(town, sourceParty, out _, out _, out int count, out freeSlot))
                {
                    return 19;
                }
                if (count >= sourceParty.Capacity || freeSlot >= sourceParty.Members.Length)
                    return 4;

                party = sourceParty;
                joining = player;
            }
            else if (targetIdentity is not null)
            {
                // 场景 ②：无队路人 P 申请加入队伍，当前点同意者为队长 Leader
                if (sourceParty is not null)
                    return 18;
                if (targetParty is null ||
                    !ReferenceEquals(targetParty.Identity, targetIdentity) ||
                    !TryInspectTownParty(town, targetParty, out TownPresence.Connection? leaderConn, out _, out int count, out freeSlot) ||
                    !ReferenceEquals(leaderConn, player))
                {
                    return 19;
                }
                if (count >= targetParty.Capacity || freeSlot >= targetParty.Members.Length)
                    return 4;

                party = targetParty;
                joining = sourceConn;
            }
            else
            {
                // 场景 ③：邀请发出时 A 无队；若此前其他受邀者已先同意建队，则直接衔接加入 A 所在队伍
                if (targetParty is not null)
                    return 18;

                if (sourceParty is null)
                {
                    party = Create(sourceConn, sourceState);
                    if (party is null)
                        return 4;

                    freeSlot = 1;
                    created = true;
                }
                else
                {
                    if (!IsPartyMember(sourceParty, sourceConn) ||
                        !TryInspectTownParty(town, sourceParty, out _, out _, out int count, out freeSlot))
                    {
                        return 19;
                    }
                    if (count >= sourceParty.Capacity || freeSlot >= sourceParty.Members.Length)
                        return 4;

                    party = sourceParty;
                }

                joining = player;
            }

            party.Members[freeSlot] = joining;
            _membership[joining.ActorId] = party.Identity.Id;

            var body = new ByteBuffer(7);
            body.U16(player.ActorId);
            body.U8(0);
            body.U32(source);

            town.Send(sourceConn, new WireFrame
            {
                ProtocolId = 8,
                Body = body.Raw(),
            });

            Publish(town, party, created ? (byte)0 : (byte)2);
            return 0;
        }
    }

    public byte Reject(TownPresence town, TownPresence.Connection? player, ushort source)
    {
        lock (_mutex)
        {
            ExpireInvitations();
            if (!IsAlive(player))
                return 19;

            var inviteKey = (source, player!.ActorId);
            if (!_invitations.TryGetValue(inviteKey, out Invitation? invitation))
                return 19;

            TownPresence.Connection? sourceConn = LockAlive(invitation.Source);
            if (sourceConn is null ||
                sourceConn.ActorId != source ||
                !ReferenceEquals(LockAlive(invitation.Target), player))
            {
                return 19;
            }

            _invitations.Remove(inviteKey);

            if (!town.Snapshot(player, out TownPresenceState state) ||
                !town.Snapshot(sourceConn, out TownPresenceState sourceState) ||
                state.CharacterId != invitation.TargetCharacter ||
                sourceState.CharacterId != invitation.SourceCharacter)
            {
                return 19;
            }

            var reply = new WireFrame
            {
                Type = 1,
                ProtocolId = 11,
                Body = [0, 0x83, 0],
            };
            return town.Send(sourceConn, reply) ? (byte)0 : (byte)3;
        }
    }

    public byte Leave(TownPresence town, TownPresence.Connection? player)
    {
        if (player is null)
            return 19;

        lock (_mutex)
        {
            return LeaveLocked(town, player);
        }
    }

    private byte LeaveLocked(TownPresence town, TownPresence.Connection player)
    {
        List<(ushort SourceActor, ushort TargetActor)>? removeInvites = null;
        foreach (var kv in _invitations)
        {
            if (ReferenceEquals(kv.Value.Source, player) || ReferenceEquals(kv.Value.Target, player))
            {
                removeInvites ??= [];
                removeInvites.Add(kv.Key);
            }
        }
        if (removeInvites is not null)
        {
            foreach (var key in removeInvites)
                _invitations.Remove(key);
        }

        Party? party = Find(player.ActorId);
        if (party is null)
            return 19;

        ushort id = party.Identity.Id;
        _membership.Remove(player.ActorId);
        for (int i = 0; i < party.Members.Length; i++)
        {
            if (ReferenceEquals(party.Members[i], player))
                party.Members[i] = null;
        }

        TownPresence.Connection? leader = LockAlive(party.Members[party.Leader]);
        if (leader is null)
        {
            for (byte i = 0; i < party.Members.Length; i++)
            {
                leader = LockAlive(party.Members[i]);
                if (leader is not null)
                {
                    party.Leader = i;
                    break;
                }
            }
        }

        if (leader is null)
        {
            // 在地下城内退队的玩家不可见于城镇广播，且已从 Members 移除，单独补发自身退队通知。
            Publish(town, party, 3, player);
            Publish(town, party, 3);
            _parties.Remove(id);
            return 0;
        }

        if (town.Snapshot(leader, out TownPresenceState leaderState, false))
        {
            party.Identity = new PartyIdentity
            {
                Id = id,
                Leader = leaderState.CharacterId,
                Channel = party.Identity.Channel,
                Hell = party.Identity.Hell,
            };
        }

        Publish(town, party, 2, player);
        Publish(town, party, 2);
        return 0;
    }

    public byte ControlMember(TownPresence town, TownPresence.Connection? player, byte seat, bool kick)
    {
        if (!IsAlive(player))
            return 19;

        lock (_mutex)
        {
            Party? party = Find(player!.ActorId);
            if (party is null)
                return 19;
            if (!ReferenceEquals(LockAlive(party.Members[party.Leader]), player))
                return 8;
            if (seat >= party.Members.Length)
                return 4;

            TownPresence.Connection? target = LockAlive(party.Members[seat]);
            if (target is null)
                return 4;
            if (ReferenceEquals(target, player))
                return 18;

            TownPresenceState? targetState = null;
            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                if (peer is not null)
                {
                    if (!town.Snapshot(peer, out TownPresenceState state))
                        return 19;
                    if (ReferenceEquals(peer, target))
                        targetState = state;
                }
            }

            if (targetState is null)
                return 19;

            var notice = new WireFrame
            {
                ProtocolId = kick ? (ushort)10 : (ushort)ServerNotification.HOST_INFO,
                Body = kick ? [seat, 0] : [seat],
            };
            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                if (peer is not null)
                    town.Send(peer, notice.Clone());
            }

            if (kick)
                return LeaveLocked(town, target);

            party.Leader = seat;
            party.Identity = new PartyIdentity
            {
                Id = party.Identity.Id,
                Leader = targetState.CharacterId,
                Channel = party.Identity.Channel,
                Hell = party.Identity.Hell,
            };
            Publish(town, party, 2);
            return 0;
        }
    }

    public void SendList(TownPresence town, TownPresence.Connection? player)
    {
        lock (_mutex)
        {
            if (!IsAlive(player) || !town.Snapshot(player, out TownPresenceState state))
                return;

            Party? own = Find(player!.ActorId);
            if (own is not null)
                Publish(town, own, 2, player);

            foreach (var entry in _parties)
            {
                Party party = entry.Value;
                if (party.Identity.Channel != state.Channel)
                    continue;

                bool containsSelf = false;
                for (int i = 0; i < party.Members.Length; i++)
                {
                    if (ReferenceEquals(LockAlive(party.Members[i]), player))
                    {
                        containsSelf = true;
                        break;
                    }
                }
                if (!containsSelf)
                    Publish(town, party, 0, player);
            }
        }
    }

    public PartyIdentity? Get(ushort actor)
    {
        lock (_mutex)
        {
            return Find(actor)?.Identity;
        }
    }

    public void ResetSoloHell(ushort actor, PartyIdentity? identity)
    {
        lock (_mutex)
        {
            Party? party = Find(actor);
            if (party is null || !ReferenceEquals(party.Identity, identity))
                return;

            int count = 0;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (IsAlive(party.Members[i]))
                    count++;
            }
            if (count <= 1)
                party.Identity.Hell.Reset();
        }
    }

    [OverloadResolutionPriority(1)]
    public bool LookupMember(
        TownPresence town,
        TownPresence.Connection? player,
        ushort actor,
        out TownPresenceState state)
    {
        state = new TownPresenceState();
        if (!IsAlive(player))
            return false;

        lock (_mutex)
        {
            Party? party = Find(player!.ActorId);
            if (party is null)
                return false;

            bool requesterInParty = false;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (ReferenceEquals(LockAlive(party.Members[i]), player))
                {
                    requesterInParty = true;
                    break;
                }
            }
            if (!requesterInParty)
                return false;

            if (!town.Snapshot(player, out TownPresenceState requester, false) ||
                requester.Channel != party.Identity.Channel)
            {
                return false;
            }

            for (int i = 0; i < party.Members.Length; i++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[i]);
                if (peer is not null &&
                    peer.ActorId == actor &&
                    town.Snapshot(peer, out TownPresenceState found, false) &&
                    found.Channel == requester.Channel)
                {
                    state = found.Clone();
                    return true;
                }
            }
            return false;
        }
    }

    public bool LookupMember(
        TownPresence town,
        TownPresence.Connection? player,
        ushort actor,
        TownPresenceState state)
    {
        if (state is null || !LookupMember(town, player, actor, out TownPresenceState resolved))
            return false;
        CopyPresenceState(resolved, state);
        return true;
    }

    public int Count(ushort actor)
    {
        lock (_mutex)
        {
            Party? party = Find(actor);
            if (party is null)
                return 0;

            int count = 0;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (IsAlive(party.Members[i]))
                    count++;
            }
            return count;
        }
    }

    public bool HostSlot(TownPresence town, TownPresence.Connection? player, out byte slot)
    {
        slot = 0;
        if (!IsAlive(player))
            return false;

        lock (_mutex)
        {
            Party? party = Find(player!.ActorId);
            if (party is null)
            {
                slot = 0;
                return true;
            }

            if (!town.Snapshot(player, out TownPresenceState source, false))
                return false;

            bool isMember = false;
            for (int i = 0; i < party.Members.Length; i++)
            {
                if (ReferenceEquals(LockAlive(party.Members[i]), player))
                {
                    isMember = true;
                    break;
                }
            }

            if (party.Leader >= party.Members.Length ||
                party.Identity.Channel != source.Channel ||
                !isMember)
            {
                return false;
            }

            TownPresence.Connection? hostConn = LockAlive(party.Members[party.Leader]);
            if (!town.Snapshot(hostConn, out TownPresenceState host, false) ||
                host.CharacterId != party.Identity.Leader ||
                host.Channel != source.Channel)
            {
                return false;
            }

            slot = party.Leader;
            return true;
        }
    }

    [OverloadResolutionPriority(1)]
    public bool EntrySnapshot(
        TownPresence town,
        TownPresence.Connection? player,
        out PartyEntrySnapshot result)
    {
        result = new PartyEntrySnapshot();
        if (!IsAlive(player))
            return false;

        lock (_mutex)
        {
            var pending = new PartyEntrySnapshot();
            if (!town.Snapshot(player, out TownPresenceState source, false))
                return false;

            Party? party = Find(player!.ActorId);
            if (party is null)
            {
                pending.Members[0] = new PartyEntryMember
                {
                    Connection = player,
                    State = source.Clone(),
                };
                result = pending;
                return true;
            }

            if (party.Leader >= party.Members.Length ||
                !ReferenceEquals(LockAlive(party.Members[party.Leader]), player) ||
                party.Identity.Leader != source.CharacterId ||
                party.Identity.Channel != source.Channel)
            {
                return false;
            }

            pending.Identity = party.Identity;
            pending.Leader = party.Leader;

            for (int slot = 0; slot < party.Members.Length; slot++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[slot]);
                if (peer is null)
                    continue;

                if (!town.Snapshot(peer, out TownPresenceState memberState, false) ||
                    memberState.Channel != source.Channel ||
                    memberState.Town != source.Town ||
                    memberState.Area != source.Area ||
                    memberState.PrivateOwner != source.PrivateOwner)
                {
                    return false;
                }

                if (!_membership.TryGetValue(peer.ActorId, out ushort registeredParty) ||
                    registeredParty != party.Identity.Id)
                {
                    return false;
                }

                for (int previous = 0; previous < slot; previous++)
                {
                    if (pending.Members[previous].Connection is not null &&
                        (pending.Members[previous].State.CharacterId == memberState.CharacterId ||
                         pending.Members[previous].State.AccountId == memberState.AccountId))
                    {
                        return false;
                    }
                }

                pending.Members[slot].Connection = peer;
                pending.Members[slot].State = memberState.Clone();
            }

            result = pending;
            return true;
        }
    }

    public bool EntrySnapshot(
        TownPresence town,
        TownPresence.Connection? player,
        PartyEntrySnapshot result)
    {
        if (result is null || !EntrySnapshot(town, player, out PartyEntrySnapshot pending))
            return false;

        result.Identity = pending.Identity;
        result.Leader = pending.Leader;
        for (int i = 0; i < 4; i++)
        {
            result.Members[i].Connection = pending.Members[i].Connection;
            result.Members[i].State = pending.Members[i].State;
        }
        return true;
    }

    public PartyEntryLock LockEntry(
        TownPresence town,
        TownPresence.Connection? leader,
        PartyEntrySnapshot snapshot)
    {
        if (snapshot is null)
            return new PartyEntryLock();

        var guard = new PartyEntryLock(_mutex);
        bool ok = false;
        try
        {
            Party? party = IsAlive(leader) ? Find(leader!.ActorId) : null;
            if (party is null ||
                !ReferenceEquals(party.Identity, snapshot.Identity) ||
                party.Leader != snapshot.Leader ||
                !ReferenceEquals(LockAlive(party.Members[party.Leader]), leader))
            {
                return new PartyEntryLock();
            }

            for (int slot = 0; slot < party.Members.Length; slot++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[slot]);
                PartyEntryMember expected = snapshot.Members[slot];
                if (!ReferenceEquals(peer, expected.Connection))
                    return new PartyEntryLock();
                if (peer is null)
                    continue;

                if (!town.Snapshot(peer, out TownPresenceState current, false) ||
                    current.CharacterId != expected.State.CharacterId ||
                    current.AccountId != expected.State.AccountId ||
                    current.Channel != expected.State.Channel ||
                    current.Town != expected.State.Town ||
                    current.Area != expected.State.Area ||
                    current.PrivateOwner != expected.State.PrivateOwner)
                {
                    return new PartyEntryLock();
                }
            }

            ok = true;
            return guard;
        }
        finally
        {
            if (!ok)
                guard.Unlock();
        }
    }

    [OverloadResolutionPriority(1)]
    public bool BeginSelection(
        TownPresence town,
        TownPresence.Connection? leader,
        PartyEntrySnapshot snapshot,
        IReadOnlyList<WireFrame> details,
        byte[] selectionBody,
        WireFrame? selectionNotice = null)
    {
        if (snapshot is null || details is null || selectionBody is null)
            return false;

        lock (_mutex)
        {
            Party? party = IsAlive(leader) ? Find(leader!.ActorId) : null;
            if (party is null ||
                !ReferenceEquals(party.Identity, snapshot.Identity) ||
                party.Leader != snapshot.Leader ||
                !ReferenceEquals(LockAlive(party.Members[party.Leader]), leader))
            {
                return false;
            }

            byte count = 0;
            var rows = new ByteBuffer(16);
            for (int slot = 0; slot < party.Members.Length; slot++)
            {
                TownPresence.Connection? peer = LockAlive(party.Members[slot]);
                PartyEntryMember expected = snapshot.Members[slot];
                if (!ReferenceEquals(peer, expected.Connection))
                    return false;
                if (peer is null)
                    continue;

                if (!town.Snapshot(peer, out TownPresenceState current) ||
                    current.CharacterId != expected.State.CharacterId ||
                    current.Channel != expected.State.Channel ||
                    current.Town != expected.State.Town ||
                    current.Area != expected.State.Area ||
                    current.PrivateOwner != expected.State.PrivateOwner)
                {
                    return false;
                }

                rows.U16(peer.ActorId);
                rows.U8(1);
                count++;
            }

            if (count == 0 || details.Count != count)
                return false;

            var body = new ByteBuffer(1 + rows.Size);
            body.U8(count);
            body.Append(rows.Raw());

            var state = new WireFrame
            {
                ProtocolId = (ushort)ServerNotification.USER_STATE,
                Body = body.Raw(),
            };
            var host = new WireFrame
            {
                ProtocolId = (ushort)ServerNotification.HOST_INFO,
                Body = [snapshot.Leader],
            };
            var selection = new WireFrame
            {
                ProtocolId = 27,
                Body = (byte[])selectionBody.Clone(),
            };

            foreach (PartyEntryMember member in snapshot.Members)
            {
                if (member.Connection is not null)
                    town.EnterDungeon(member.Connection);
            }

            bool sent = true;
            foreach (PartyEntryMember member in snapshot.Members)
            {
                if (member.Connection is null)
                    continue;

                sent = town.Send(member.Connection, state.Clone()) && sent;
                foreach (WireFrame detail in details)
                    sent = town.Send(member.Connection, detail.Clone()) && sent;
                sent = town.Send(member.Connection, host.Clone()) && sent;
                sent = town.Send(member.Connection, selection.Clone()) && sent;
                if (selectionNotice is not null)
                    sent = town.Send(member.Connection, selectionNotice.Clone()) && sent;
            }

            return sent;
        }
    }

    public bool BeginSelection(
        TownPresence town,
        TownPresence.Connection? leader,
        PartyEntrySnapshot snapshot,
        IReadOnlyList<WireFrame> details,
        IReadOnlyList<byte> selectionBody,
        WireFrame? selectionNotice = null) =>
        selectionBody is not null &&
        BeginSelection(town, leader, snapshot, details, selectionBody as byte[] ?? [.. selectionBody], selectionNotice);
}
