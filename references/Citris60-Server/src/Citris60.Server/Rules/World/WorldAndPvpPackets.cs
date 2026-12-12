using System.Text;

namespace Citris60.Server;

/// <summary>
/// PVP 房间单个座位信息（默认空座位 Actor=0xFFFF, Team=0xFF，对应 C++ proto/pvp_packets.h PvpSeatInfo）。
/// </summary>
public struct PvpSeatInfo
{
    public ushort Actor;
    public byte Team;
    public bool Ready;

    public PvpSeatInfo()
    {
        Actor = ushort.MaxValue;
        Team = byte.MaxValue;
        Ready = false;
    }

    public PvpSeatInfo(ushort actor, byte team, bool ready = false)
    {
        Actor = actor;
        Team = team;
        Ready = ready;
    }

    public static PvpSeatInfo Empty => new();
}

/// <summary>
/// PVP 房间状态快照（8 座位默认初始化为空座位，对应 C++ proto/pvp_packets.h PvpRoomInfo）。
/// </summary>
public sealed class PvpRoomInfo
{
    public ushort Id { get; set; }
    public ushort Map { get; set; }
    public byte Title { get; set; }
    public byte State { get; set; } = 1;
    public byte Host { get; set; }
    public byte Mode { get; set; } = 2;
    public string Name { get; set; } = string.Empty;
    public bool Password { get; set; }
    public uint Extra { get; set; }
    public PvpSeatInfo[] Seats { get; set; } = CreateEmptySeats();

    private static PvpSeatInfo[] CreateEmptySeats()
    {
        var seats = new PvpSeatInfo[8];
        for (int i = 0; i < seats.Length; i++)
            seats[i] = new PvpSeatInfo();
        return seats;
    }
}

/// <summary>
/// 创建 PVP 房间上行请求（对应 C++ proto/pvp_packets.h PvpCreateRequest）。
/// </summary>
public sealed class PvpCreateRequest
{
    public byte Title { get; set; }
    public ushort Map { get; set; }
    public bool Practice { get; set; }
    public string Name { get; set; } = string.Empty;
    public string Password { get; set; } = string.Empty;
}

/// <summary>
/// 角色进度通知、角色列表与详情、频道会话握手及 PVP 房间协议包构建器
/// （对应 C++ proto/progress.h / proto/pvp_packets.h / proto/pvp_packets.cpp / proto/character_packets.cpp / proto/session_packets.cpp）。
/// </summary>
public static class WorldAndPvpPackets
{
    public const int CitrisKeyBindingBytes = 154;

    public static ReadOnlySpan<byte> DefaultGameSettings =>
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x03, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    public static ReadOnlySpan<ushort> DefaultKeyMap =>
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

    // ==================== 1. 进度更新包 (proto/progress.h) ====================

    /// <summary>
    /// 构建角色等级/经验/SP/胜点进度同步通知（Citris Notification 37，对应 proto/progress.h BuildProgressUpdate）。
    /// </summary>
    public static byte[] BuildProgressUpdate(CharacterRecord character)
    {
        var body = new ByteBuffer(26);
        body.U8(character.Level);
        body.U32(character.Exp);
        body.U32(0);
        body.U32(0);
        body.U16(character.SkillPoints.Length > 0 ? character.SkillPoints[0] : (ushort)0);
        body.U16(character.SkillPoints.Length > 1 ? character.SkillPoints[1] : (ushort)0);
        // Citris notification 37 对比该总值以显示原生胜点获取提示。
        body.U32(character.WinPoints);
        body.U32(0);
        body.U8(0);
        return body.Raw();
    }

    // ==================== 2. PVP 协议解析与封包 (proto/pvp_packets.{h,cpp}) ====================

    public static byte PvpWireMode(byte mode) => unchecked((byte)(mode - 1));

    public static byte PvpServerMode(byte mode) => unchecked((byte)(mode + 1));

    /// <summary>
    /// 校验 PVP 请求包体长度（精确匹配或 16 字节块零填充对齐，对应 proto/pvp_packets.cpp PvpBodySize）。
    /// </summary>
    public static bool PvpBodySize(ReadOnlySpan<byte> body, int used)
    {
        if (used < 0 || body.Length < used)
            return false;
        if (body.Length != used && body.Length != ((used + 15) & ~15))
            return false;
        for (int i = used; i < body.Length; i++)
        {
            if (body[i] != 0)
                return false;
        }
        return true;
    }

    public static bool PvpBodySize(byte[]? body, int used)
        => body is not null && PvpBodySize(body.AsSpan(), used);

    /// <summary>
    /// 解析 MAKE_PVP_ROOM 创建房间请求（对应 proto/pvp_packets.cpp ReadPvpCreate）。
    /// </summary>
    public static bool ReadPvpCreate(ReadOnlySpan<byte> body, out PvpCreateRequest request)
    {
        request = new PvpCreateRequest();
        if (body.IsEmpty || body[0] > 127)
            return false;

        int offset = 1;
        request.Title = body[0];
        if (request.Title == 0)
        {
            if (!ReadPvpString(body, ref offset, 29, out string name) || name.Length == 0)
                return false;
            request.Name = name;
        }

        if (body.Length - offset < 3)
            return false;

        request.Map = BinaryHelpers.RdU16(body.Slice(offset, 2));
        offset += 2;

        byte hasPassword = body[offset++];
        if (hasPassword > 1)
            return false;
        if (hasPassword != 0)
        {
            if (!ReadPvpString(body, ref offset, 8, out string pwd))
                return false;
            request.Password = pwd;
        }

        if (offset == body.Length || body[offset] > 1)
            return false;

        request.Practice = body[offset++] != 0;
        return PvpBodySize(body, offset);
    }

    public static bool ReadPvpCreate(byte[]? body, out PvpCreateRequest request)
    {
        request = new PvpCreateRequest();
        return body is not null && ReadPvpCreate(body.AsSpan(), out request);
    }

    /// <summary>
    /// 解析 ENTER_PVP_ROOM 加入房间请求（对应 proto/pvp_packets.cpp ReadPvpJoin）。
    /// </summary>
    public static bool ReadPvpJoin(ReadOnlySpan<byte> body, out ushort room, out string password)
    {
        room = 0;
        password = string.Empty;
        if (body.Length < 3 || body[2] > 1)
            return false;

        room = BinaryHelpers.RdU16(body[..2]);
        int offset = 3;
        return (body[2] == 0 || ReadPvpString(body, ref offset, 8, out password)) && PvpBodySize(body, offset);
    }

    public static bool ReadPvpJoin(byte[]? body, out ushort room, out string password)
    {
        room = 0;
        password = string.Empty;
        return body is not null && ReadPvpJoin(body.AsSpan(), out room, out password);
    }

    public static byte[] BuildPvpRoomsBody(IReadOnlyList<PvpRoomInfo> rooms)
    {
        rooms ??= [];
        var body = new ByteBuffer();
        body.U16((ushort)rooms.Count);
        foreach (PvpRoomInfo room in rooms)
        {
            body.U16(room.Id);
            body.U8(room.Title);
            if (room.Title == 0)
            {
                byte[] nameBytes = EncodeClientWireBytes(room.Name, 30);
                body.WireString(nameBytes);
            }
            WritePvpRoomStateFields(body, room);
            for (int i = 0; i < 8; i++)
            {
                PvpSeatInfo seat = i < room.Seats.Length ? room.Seats[i] : PvpSeatInfo.Empty;
                body.U8(seat.Team);
                body.U16(seat.Actor);
            }
            body.U8(room.Password ? (byte)1 : (byte)0);
            body.U32(room.Extra);
        }
        return body.Raw();
    }

    public static WireFrame BuildPvpRooms(IReadOnlyList<PvpRoomInfo> rooms)
        => new() { ProtocolId = 41, Body = BuildPvpRoomsBody(rooms) };

    public static byte[] BuildPvpRoomStateBody(PvpRoomInfo room)
    {
        var body = new ByteBuffer(11);
        body.U16(room.Id);
        WritePvpRoomStateFields(body, room);
        body.U32(room.Extra);
        return body.Raw();
    }

    public static WireFrame BuildPvpRoomState(PvpRoomInfo room)
        => new() { ProtocolId = 42, Body = BuildPvpRoomStateBody(room) };

    public static byte[] BuildPvpSeatsBody(PvpRoomInfo room)
    {
        var body = new ByteBuffer(36);
        body.U16(room.Id);
        body.U8(PvpWireMode(room.Mode));
        body.U8(8);
        for (byte i = 0; i < 8; i++)
        {
            PvpSeatInfo seat = i < room.Seats.Length ? room.Seats[i] : PvpSeatInfo.Empty;
            body.U8(i);
            body.U8(seat.Team);
            body.U16(seat.Actor);
        }
        return body.Raw();
    }

    public static WireFrame BuildPvpSeats(PvpRoomInfo room)
        => new() { ProtocolId = 43, Body = BuildPvpSeatsBody(room) };

    public static byte[] BuildPvpReadyBody(byte seat, bool ready)
    {
        var body = new ByteBuffer(2);
        body.U8(seat);
        body.U8(ready ? (byte)1 : (byte)0);
        return body.Raw();
    }

    public static WireFrame BuildPvpReady(byte seat, bool ready)
        => new() { ProtocolId = 44, Body = BuildPvpReadyBody(seat, ready) };

    public static byte[] BuildPvpRecordBody(CharacterRecord character, PvpProgressRules rules)
    {
        var body = new ByteBuffer(22);
        body.U32(character.PvpWins);
        body.U32(character.PvpLosses);
        body.U32(character.PvpExperience);
        body.U32(rules.Lower(character.PvpGrade));
        body.U32(rules.Upper(character.PvpGrade));
        body.U8(character.PvpGrade);
        body.U8(0);
        return body.Raw();
    }

    public static WireFrame BuildPvpRecord(CharacterRecord character, PvpProgressRules rules)
        => new() { ProtocolId = 48, Body = BuildPvpRecordBody(character, rules) };

    // ==================== 3. 角色列表与属性技能包 (proto/character_packets.cpp) ====================

    /// <summary>
    /// 计算时装剩余秒数（0 表示永久，已过期或不足 1 秒时保底返回 1，上限 INT32_MAX，对应 proto/inventory.h AvatarRemainingSeconds）。
    /// </summary>
    public static uint AvatarRemainingSeconds(CharacterItem item, long now)
    {
        if (item is null || item.ExpiresAt == 0)
            return 0;
        long remaining = Math.Clamp(item.ExpiresAt - now, 1L, int.MaxValue);
        return (uint)remaining;
    }

    /// <summary>
    /// 构建账号角色选择列表通知（USERINFO sub=2，对应 proto/character_packets.cpp BuildCharacterRoster）。
    /// </summary>
    public static byte[] BuildCharacterRoster<TItems>(
        IReadOnlyList<CharacterRecord> characters,
        IReadOnlyDictionary<long, TItems> inventories)
        where TItems : IReadOnlyList<CharacterItem>
    {
        characters ??= [];
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        var outBuf = new ByteBuffer();
        outBuf.U8(2);
        outBuf.U16((ushort)characters.Count);

        foreach (CharacterRecord character in characters)
        {
            outBuf.U16(character.Slot);
            byte[] nameBytes = EncodeClientWireBytes(character.Name, 30);
            outBuf.WireString(nameBytes);
            outBuf.U8(0);
            outBuf.U8(character.Job);
            outBuf.U8((byte)(character.GrowType | (character.AwakeningType << 4)));
            outBuf.U8(character.Level);
            outBuf.U8(character.PvpGrade);
            outBuf.U8(0);

            var equipped = new List<CharacterItem>();
            if (inventories is not null && inventories.TryGetValue(character.CharacterId, out TItems? inv) && inv is not null)
            {
                foreach (CharacterItem item in inv)
                {
                    if (item.Space == 3 && item.SlotIndex < 23 && item.ItemKey != 0 &&
                        (item.ExpiresAt == 0 || item.ExpiresAt > now))
                    {
                        equipped.Add(item);
                    }
                }
            }

            outBuf.U8((byte)equipped.Count);
            foreach (CharacterItem item in equipped)
            {
                outBuf.U8((byte)item.SlotIndex);
                outBuf.U32(item.ItemKey);
                outBuf.U8((byte)(((item.ItemAttr & 31) << 1) | (item.EnhanceType != 0 ? 1 : 0)));
                outBuf.U32(item.SlotIndex < character.AvatarLooks.Length ? character.AvatarLooks[item.SlotIndex] : 0u);
                outBuf.U32(item.EnchantCard);
            }

            outBuf.U8(0);
            outBuf.U32(0);
            outBuf.U8(0);
            outBuf.U8(0);
            outBuf.U32(0);
            outBuf.U8(0);
            outBuf.U8(1);
            outBuf.U32(0);
        }

        return outBuf.Raw();
    }

    /// <summary>
    /// 构建返回角色选择界面成功响应（对应 proto/character_packets.cpp BuildReturnCharacterOk）。
    /// </summary>
    public static byte[] BuildReturnCharacterOk()
        => [1, 0];

    /// <summary>
    /// 构建创建角色结果响应（对应 proto/character_packets.cpp BuildCreateCharacterResult）。
    /// </summary>
    public static byte[] BuildCreateCharacterResult(CreateCharacterResult result)
    {
        return result == CreateCharacterResult.Ok
            ? [1]
            : [0, result == CreateCharacterResult.NameExists ? (byte)18 : (byte)2];
    }

    /// <summary>
    /// 构建城镇外观与身份广播快照（USERINFO sub=0，对应 proto/character_packets.cpp BuildCurrentCharacterInfo）。
    /// </summary>
    public static byte[] BuildCurrentCharacterInfo(
        CharacterRecord character,
        ushort actorId,
        IReadOnlyList<CharacterItem> items,
        byte serverGroup)
    {
        items ??= [];
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        byte[] nameBytes = EncodeClientWireBytes(character.Name, 30);
        byte[] guildNameBytes = EncodeClientWireBytes(character.GuildName, 64);

        CharacterItem? pet = null;
        byte equipmentCount = 0;
        foreach (CharacterItem item in items)
        {
            if (pet is null && item.Space == 3 && item.SlotIndex == 19 && item.ItemKey != 0 && item.CreatureUid != 0)
                pet = item;
            if (item.Space == 3 && item.SlotIndex < 23 && item.ItemKey != 0)
                equipmentCount++;
        }

        byte[] petNameBytes = pet is not null ? EncodeClientWireBytes(pet.CreatureName, 256) : [];

        var outBuf = new ByteBuffer(84 + nameBytes.Length + guildNameBytes.Length + petNameBytes.Length + 14 * equipmentCount);
        outBuf.U8(0);
        outBuf.U16(1);
        outBuf.U16(actorId);
        outBuf.WireString(nameBytes);
        outBuf.U8(character.Job);
        outBuf.U8((byte)(character.GrowType | (character.AwakeningType << 4)));
        outBuf.U8(character.Level);
        outBuf.U8(character.PvpGrade);
        outBuf.U8(0);
        outBuf.U8(character.VillageSiegeGhostUntil > now ? (byte)5 : (byte)0);

        outBuf.U8(equipmentCount);
        foreach (CharacterItem item in items)
        {
            if (item.Space != 3 || item.SlotIndex >= 23 || item.ItemKey == 0)
                continue;
            outBuf.U8((byte)item.SlotIndex);
            outBuf.U32(item.ItemKey);
            outBuf.U8((byte)(((item.ItemAttr & 31) << 1) | (item.EnhanceType != 0 ? 1 : 0)));
            outBuf.U32(item.SlotIndex < character.AvatarLooks.Length ? character.AvatarLooks[item.SlotIndex] : 0u);
            outBuf.U32(item.EnchantCard);
        }

        outBuf.U8(0);
        outBuf.U32(character.GuildId);
        outBuf.U8(character.PrivateStoreEnabled ? (byte)1 : (byte)0);
        outBuf.U32(pet?.ItemKey ?? 0u);
        outBuf.WireString(petNameBytes);
        outBuf.U8(pet is not null && pet.CreatureAlive ? (byte)1 : (byte)0);
        outBuf.U8(0);
        outBuf.U32(0);
        outBuf.U8(character.BlackDiamond ? (byte)1 : (byte)0);
        outBuf.U32(character.BlacklistPoints);
        outBuf.U8(character.GuildLevel);
        outBuf.WireString(guildNameBytes);
        outBuf.U32(0);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U8(character.ExpertJob);
        outBuf.U32(character.ExpertExperience);
        bool disguised = character.DisguiseType != 0 &&
                         (character.DisguiseExpiresAt == 0 || character.DisguiseExpiresAt > now);
        outBuf.U8(disguised ? character.DisguiseType : (byte)0);
        outBuf.U16(disguised ? character.DisguiseTargetId : (ushort)0);
        outBuf.U8(1);
        outBuf.U32(0);
        outBuf.U32(0);
        outBuf.U32(CofRules.WirePercent(character.CofPoints));
        outBuf.U8(character.Stamina);
        outBuf.U16(0);
        outBuf.U8(serverGroup);
        outBuf.U16(0);
        outBuf.U8(0);
        outBuf.U16(character.Emotion);
        outBuf.U8(character.SkillStyle);

        int expectedSize = 84 + nameBytes.Length + guildNameBytes.Length + petNameBytes.Length + 14 * equipmentCount;
        return outBuf.Size == expectedSize ? outBuf.Raw() : [];
    }

    /// <summary>
    /// 构建角色详细面板属性、穿戴装备与技能等级列表（USERINFO sub=1，对应 proto/character_packets.cpp BuildCharacterDetails）。
    /// </summary>
    public static byte[] BuildCharacterDetails(
        CharacterRecord character,
        ushort actorId,
        IReadOnlyList<CharacterItem>? items = null)
    {
        items ??= [];
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        var stats = new ByteBuffer(83);
        stats.U32(character.Stats.MaxHp);
        stats.U32(character.Stats.MaxMp);
        stats.I16(character.Stats.Strength);
        stats.I16(character.Stats.Vitality);
        stats.I16(character.Stats.Intelligence);
        stats.I16(character.Stats.Spirit);
        stats.I16(character.Stats.FireResistance);
        stats.I16(character.Stats.WaterResistance);
        stats.I16(character.Stats.DarkResistance);
        stats.I16(character.Stats.LightResistance);
        while (stats.Size < 58)
            stats.U8(0);
        stats.U32(character.Stats.InventoryLimit);
        stats.I16(character.Stats.HpRegen);
        stats.I16(character.Stats.MpRegen);
        stats.U16(character.Stats.MoveSpeed);
        stats.U16(0);
        stats.U16(character.Stats.AttackSpeed);
        stats.U16(character.Stats.CastSpeed);
        stats.I16(character.Stats.HitRecovery);
        stats.I16(character.Stats.JumpPower);
        stats.U32(character.Stats.Weight);
        stats.U8(character.Stamina);

        var outBuf = new ByteBuffer();
        outBuf.U8(1);
        outBuf.U16(1);
        outBuf.U16(actorId);
        outBuf.U32(character.Exp);
        outBuf.U32((uint)stats.Size);
        outBuf.Append(stats.Raw());

        byte equipmentCount = 0;
        foreach (CharacterItem item in items)
        {
            if (item.Space == 3 && item.SlotIndex <= 22)
                equipmentCount++;
        }
        outBuf.U8(equipmentCount);

        foreach (CharacterItem item in items)
        {
            if (item.Space != 3 || item.SlotIndex > 22)
                continue;

            outBuf.U8((byte)item.SlotIndex);
            outBuf.U32(item.ItemKey);
            outBuf.U32(item.SlotIndex < 9
                ? AvatarRemainingSeconds(item, now)
                : CharacterItem.ItemAdditionalInfo(item));
            outBuf.U8(item.ItemAttr);
            outBuf.U16((ushort)item.Durability);
            outBuf.U32(item.SlotIndex < character.AvatarLooks.Length ? character.AvatarLooks[item.SlotIndex] : 0u);
            outBuf.U32(item.EnchantCard);
            outBuf.U8((byte)item.EnhanceType);
            outBuf.U16((ushort)item.EnhanceValue);

            if (item.SlotIndex < 9)
            {
                outBuf.U32(30);
                if (item.AvatarSockets is { Length: 30 })
                {
                    outBuf.Append(item.AvatarSockets);
                }
                else
                {
                    int copyLen = item.AvatarSockets is null ? 0 : Math.Min(30, item.AvatarSockets.Length);
                    if (copyLen > 0)
                        outBuf.Append(item.AvatarSockets!.AsSpan(0, copyLen));
                    if (copyLen < 30)
                        outBuf.AppendZeros(30 - copyLen);
                }
            }
        }

        outBuf.U8(character.SkillStyle);
        for (byte tree = 0; tree < 2; tree++)
        {
            int countOffset = outBuf.Size;
            outBuf.U8(0);
            byte count = 0;

            foreach (CharacterSkill skill in character.Skills)
            {
                if (skill.Tree != tree || skill.Level == 0 || count == byte.MaxValue)
                    continue;
                outBuf.U8(skill.SkillId);
                outBuf.U8(skill.Level);
                count++;
            }

            foreach (GuildSkillLevel skill in character.GuildSkills)
            {
                if (skill.Level == 0 || skill.Id < 200 || skill.Id > 211 || count == byte.MaxValue)
                    continue;
                outBuf.U8(skill.Id);
                outBuf.U8(skill.Level);
                count++;
            }

            outBuf.RawList[countOffset] = count;
        }

        outBuf.U8(0);
        for (int i = 0; i < 3; i++)
        {
            outBuf.U8(i < character.DimensionRemaining.Length ? character.DimensionRemaining[i] : (byte)0);
        }
        outBuf.U8(character.RevengeRemaining);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建疲劳值同步通知（FATIGUE，对应 proto/character_packets.cpp BuildFatigue）。
    /// </summary>
    public static byte[] BuildFatigue(CharacterRecord character)
    {
        var outBuf = new ByteBuffer(8);
        outBuf.U16(character.UsedFatigue);
        outBuf.U16(character.MaxFatigue);
        outBuf.U16(character.CumulativeFatigue);
        outBuf.U16(character.FatigueBuff);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建查看其他玩家角色装备面板响应（USERINFO sub=3，对应 proto/character_packets.cpp BuildCharacterInspection）。
    /// </summary>
    public static byte[] BuildCharacterInspection(
        CharacterRecord character,
        ushort actorId,
        IReadOnlyList<CharacterItem> items)
    {
        byte[] common = BuildCharacterDetails(character, actorId, items);
        if (common.Length < 4)
            return [];

        common[0] = 3;
        var outBuf = new ByteBuffer(common.Length - 4 + 33);
        outBuf.Append(common.AsSpan(0, common.Length - 4));
        outBuf.U32(character.PvpWins);
        outBuf.U32(character.PvpLosses);
        outBuf.U32(character.PvpGrade);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U32(CofRules.WirePercent(character.CofPoints));
        outBuf.U16(0);
        outBuf.U32(0);
        outBuf.U32(0);
        outBuf.U8(0);
        outBuf.U8(0);
        outBuf.U8(0);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建双天赋树技能槽与公会被动技能同步包（CITRIS_NOTIFICATION_19，对应 proto/character_packets.cpp BuildSkillInfo）。
    /// </summary>
    public static byte[] BuildSkillInfo(CharacterRecord character)
    {
        var outBuf = new ByteBuffer();
        for (byte tree = 0; tree < 2; tree++)
        {
            outBuf.U16(tree < character.SkillPoints.Length ? character.SkillPoints[tree] : (ushort)0);
            int countOffset = outBuf.Size;
            outBuf.U8(0);
            byte count = 0;

            foreach (CharacterSkill skill in character.Skills)
            {
                if (skill.Tree != tree || skill.Level == 0 || count == byte.MaxValue)
                    continue;
                outBuf.U8(skill.Slot);
                outBuf.U8(skill.SkillId);
                outBuf.U8(skill.Level);
                count++;
            }

            foreach (GuildSkillLevel skill in character.GuildSkills)
            {
                if (skill.Level == 0 || skill.Id < 200 || skill.Id > 211 || count == byte.MaxValue)
                    continue;
                outBuf.U8((byte)(204 + skill.Id - 200));
                outBuf.U8(skill.Id);
                outBuf.U8(skill.Level);
                count++;
            }

            outBuf.RawList[countOffset] = count;
            outBuf.U8(0);
        }
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建当前可接取任务 ID 列表通知（ACCEPTABLE_QUEST_LIST，对应 proto/character_packets.cpp BuildAcceptableQuests）。
    /// </summary>
    public static byte[] BuildAcceptableQuests(byte level, IReadOnlyList<ushort> questIds)
    {
        questIds ??= [];
        var outBuf = new ByteBuffer(3 + questIds.Count * 2);
        outBuf.U8(level);
        outBuf.U16((ushort)questIds.Count);
        foreach (ushort questId in questIds)
            outBuf.U16(questId);
        return outBuf.Raw();
    }

    // ==================== 4. 会话握手、键位与城镇位置包 (proto/session_packets.cpp) ====================

    /// <summary>
    /// 校验 154 字节客户端键位绑定数据合法性（对应 key_bindings.h ValidKeyBindings）。
    /// </summary>
    public static bool ValidKeyBindings(ReadOnlySpan<byte> keys)
        => KeyBindingRules.ValidKeyBindings(keys);

    public static bool ValidKeyBindings(byte[]? keys)
        => keys is not null && KeyBindingRules.ValidKeyBindings(keys.AsSpan());

    /// <summary>
    /// 解析客户端键位保存请求 SAVE_GAME_OPTION_2（对应 key_bindings.h ParseKeyBindings，兼容 130B 与 154B）。
    /// </summary>
    public static bool ParseKeyBindings(ReadOnlySpan<byte> body, out byte[] keys)
        => KeyBindingRules.ParseKeyBindings(body, out keys);

    /// <summary>
    /// 构建进入游戏频道初始握手包（CHANNELINFO，对应 proto/session_packets.cpp BuildChannelInit）。
    /// </summary>
    public static byte[] BuildChannelInit(ServerConfig config, byte serverGroup, byte channelId)
    {
        var outBuf = new ByteBuffer();
        outBuf.U32(0);

        byte[] channelNameBytes = EncodeClientWireBytes(config.ChannelName, 256);
        outBuf.WireString(channelNameBytes);
        outBuf.U32(1);
        outBuf.U32(1);
        outBuf.U8(serverGroup);
        outBuf.U8(channelId);
        outBuf.U32((uint)DateTimeOffset.UtcNow.ToUnixTimeSeconds());
        outBuf.U32(1);

        byte[] hostBytes = Encoding.ASCII.GetBytes(config.AdvertisedHost ?? string.Empty);
        outBuf.WireString(hostBytes);
        outBuf.U32(config.NatPrimaryPort);
        outBuf.U32(config.NatSecondaryPort);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建 Citris 频道登录成功响应（含中继主机与 TCP/UDP 端口，对应 proto/session_packets.cpp BuildLoginOk）。
    /// </summary>
    public static byte[] BuildLoginOk(byte channelType, ServerConfig config, uint account)
    {
        var outBuf = new ByteBuffer();
        outBuf.U8(1);
        outBuf.U8(0);
        outBuf.U8(4);
        outBuf.U8(channelType);
        outBuf.U8(1);
        outBuf.U8(0);
        // Citris 411036 -> CB17E0 / CB23E0: account, relay host, TCP then UDP port.
        outBuf.U32(account);
        string host = string.IsNullOrEmpty(config.RelayHost) ? config.AdvertisedHost : config.RelayHost;
        byte[] hostBytes = Encoding.ASCII.GetBytes(host ?? string.Empty);
        outBuf.WireString(hostBytes);
        outBuf.U32(config.RelayTcpPort);
        outBuf.U32(config.RelayUdpPort);
        outBuf.AppendZeros(8);
        return outBuf.Raw();
    }

    /// <summary>
    /// 构建游戏设置与快捷键映射同步通知（GAME_OPTION，对应 proto/session_packets.cpp BuildGameOptions）。
    /// </summary>
    public static byte[] BuildGameOptions(ReadOnlySpan<byte> saved, ReadOnlySpan<byte> keys = default)
    {
        var outBuf = new ByteBuffer(250);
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
            ReadOnlySpan<ushort> defaultKeys = DefaultKeyMap;
            outBuf.U32((uint)(defaultKeys.Length * sizeof(ushort)));
            foreach (ushort key in defaultKeys)
                outBuf.U16(key);
        }

        return outBuf.Raw();
    }

    public static byte[] BuildGameOptions(byte[]? saved, byte[]? keys = null)
        => BuildGameOptions(
            saved is null ? ReadOnlySpan<byte>.Empty : saved.AsSpan(),
            keys is null ? ReadOnlySpan<byte>.Empty : keys.AsSpan());

    public static byte[] BuildCommandOk()
        => [1];

    public static byte[] BuildTownInit130Empty()
        => [1, 0];

    public static byte[] BuildModuleConfirmEmpty()
        => [0];

    public static byte[] BuildUserState(ushort actorId, byte state)
    {
        var outBuf = new ByteBuffer(4);
        outBuf.U8(1);
        outBuf.U16(actorId);
        outBuf.U8(state);
        return outBuf.Raw();
    }

    public static byte[] BuildUserArea(
        ushort actorId,
        byte town,
        byte area,
        ushort x,
        ushort y,
        byte direction)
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

    public static byte[] BuildAreaUsers(
        ushort actorId,
        byte town,
        byte area,
        ushort x,
        ushort y,
        byte direction)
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

    // ==================== 内部编解码辅助 ====================

    private static void WritePvpRoomStateFields(ByteBuffer body, PvpRoomInfo room)
    {
        body.U8(room.State);
        body.U8(room.Host);
        body.U16(room.Map);
        body.U8(PvpWireMode(room.Mode));
    }

    private static bool ReadPvpString(ReadOnlySpan<byte> body, ref int offset, int maximum, out string value)
    {
        value = string.Empty;
        if (offset < 0 || offset > body.Length || body.Length - offset < 4)
            return false;

        uint length = BinaryHelpers.RdU32(body.Slice(offset, 4));
        offset += 4;
        if (length > (uint)maximum || length > (uint)(body.Length - offset))
            return false;

        ReadOnlySpan<byte> slice = body.Slice(offset, (int)length);
        offset += (int)length;
        if (slice.IndexOf((byte)0) >= 0)
            return false;

        if (slice.IsEmpty)
            return true;

        if (ClientText.DecodeClientText(slice, out string decoded))
        {
            value = decoded;
        }
        else
        {
            value = Encoding.Latin1.GetString(slice);
        }
        return true;
    }

    private static byte[] EncodeClientWireBytes(string? text, int maxByteLimit)
    {
        if (string.IsNullOrEmpty(text))
            return [];
        if (ClientText.EncodeClientText(text, maxByteLimit, out byte[] encoded))
            return encoded;
        return Encoding.UTF8.GetBytes(text);
    }
}
