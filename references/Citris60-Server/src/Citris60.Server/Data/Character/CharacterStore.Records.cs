using System.Text;
using SQLitePCL;

namespace Citris60.Server;

/// <summary>
/// 角色档案列表、槽位排序移动、创建、按槽位查询与基础回填（对应 C++ data/character_records.cpp 及跨文件归入的 CharacterCreatedAt / BackfillSkills / ReadQuests）。
/// </summary>
public sealed partial class CharacterStore
{
    private const string CharacterSelectColumnsSql =
        "SELECT character_id,slot_index,name,job,grow_type,level,exp,gold,town_id,area_id,pos_x,pos_y,direction," +
        "max_hp,max_mp,strength,vitality,intelligence,spirit,fire_resistance,water_resistance,dark_resistance,light_resistance," +
        "inventory_limit,hp_regen,mp_regen,move_speed,attack_speed,cast_speed,hit_recovery,jump_power,weight,character_weight," +
        "MAX(0,max_fatigue-used_fatigue),max_fatigue,used_fatigue,fatigue_buff,skill_points,skill_points2,tutorial_completed,revival_coins,win_points,emotion,stamina,stamina_updated_at," +
        "EXISTS(SELECT 1 FROM account_premiums p WHERE p.account_id=characters.account_id AND p.service_id=256 AND p.expires_at>CAST(strftime('%s','now') AS INTEGER))," +
        "awakening_type,expert_job,expert_exp,expert_revision,expert_machine_level,expert_endurance,expert_giveup_count,pvp_exp,pvp_grade,pvp_wins,pvp_losses,pvp_draws ";

    internal static bool TryDecodeCharacterNameInput(ReadOnlySpan<byte> rawName, out string storedName)
    {
        storedName = string.Empty;
        if (rawName.IsEmpty || rawName.Length > 29)
            return false;
        return ClientText.DecodeClientText(rawName, out storedName) && !string.IsNullOrEmpty(storedName);
    }

    internal static bool TryDecodeCharacterNameInput(string? name, out string storedName)
    {
        storedName = string.Empty;
        if (string.IsNullOrEmpty(name) || name.Contains('\0'))
            return false;

        // 兼容上层直接将原始多字节协议切片以 Latin1 包装传入的字符串
        bool allLatin1 = true;
        bool hasHighByte = false;
        foreach (char c in name)
        {
            if (c > 0xFF)
            {
                allLatin1 = false;
                break;
            }
            if (c >= 0x80)
                hasHighByte = true;
        }

        if (allLatin1 && hasHighByte && name.Length <= 29)
        {
            byte[] rawBytes = Encoding.Latin1.GetBytes(name);
            if (TryDecodeCharacterNameInput(rawBytes, out storedName))
                return true;
        }

        string clean = name;
        if (clean[0] == '\uFEFF')
        {
            clean = clean[1..];
            if (clean.Length == 0 || clean[0] == '\uFEFF')
                return false;
        }

        if (!ClientText.EncodeClientText(clean, 30, out _) &&
            Encoding.UTF8.GetByteCount(clean) > 29)
        {
            return false;
        }

        storedName = clean;
        return true;
    }

    public bool MoveCharacter(long accountId, List<(long CharacterId, ushort Slot)> roster, uint from, uint to)
    {
        if (roster is null)
            return false;

        lock (_mutex)
        {
            if (_db is null || accountId <= 0 || from >= (uint)roster.Count || to >= (uint)roster.Count)
                return false;

            using var tx = BeginWrite();
            if (!tx.Ok)
                return false;

            var current = new List<(long CharacterId, ushort Slot)>(16);
            {
                using var query = Prepare(
                    "SELECT character_id,slot_index FROM characters WHERE account_id=?1 " +
                    "ORDER BY CASE WHEN display_order<0 THEN slot_index ELSE display_order END,slot_index LIMIT 16;");
                if (!query.IsValid)
                    return false;
                query.BindInt64(1, accountId);

                int status;
                while ((status = query.Step()) == raw.SQLITE_ROW)
                {
                    current.Add((query.ColInt64(0), query.ColUShort(1)));
                }
                if (status != raw.SQLITE_DONE || !current.SequenceEqual(roster))
                    return false;
            }

            // A66 CUser::ChangeCharacSlot：先移除再插入，保持其余角色相对顺序不变。
            var moved = current[(int)from];
            current.RemoveAt((int)from);
            current.Insert((int)to, moved);

            using var update = Prepare("UPDATE characters SET display_order=?1 WHERE account_id=?2 AND character_id=?3;");
            if (!update.IsValid)
                return false;

            for (int i = 0; i < current.Count; i++)
            {
                update.Reset();
                update.BindInt64(1, i);
                update.BindInt64(2, accountId);
                update.BindInt64(3, current[i].CharacterId);
                if (!update.StepDone() || Changes() != 1)
                    return false;
            }

            if (!tx.Commit())
                return false;

            roster.Clear();
            roster.AddRange(current);
            return true;
        }
    }

    internal bool ReadCharacter(SqlStmt statement, CharacterRecord character)
    {
        if (!statement.IsValid || character is null)
            return false;

        character.AwakeningType = statement.ColByte(46);
        character.ExpertJob = statement.ColByte(47);
        character.ExpertExperience = statement.ColUInt(48);
        character.ExpertRevision = statement.ColUInt(49);
        character.ExpertMachineLevel = statement.ColUInt(50);
        character.ExpertEndurance = statement.ColUInt(51);
        character.ExpertGiveupCount = statement.ColByte(52);
        character.PvpExperience = statement.ColUInt(53);
        character.PvpGrade = (byte)statement.ColInt64(54);
        character.PvpWins = statement.ColUInt(55);
        character.PvpLosses = statement.ColUInt(56);
        character.PvpDraws = statement.ColUInt(57);
        character.BlackDiamond = statement.ColInt(45) != 0;
        character.CharacterId = statement.ColInt64(0);

        {
            using var stall = Prepare(
                "SELECT EXISTS(SELECT 1 FROM account_premiums p JOIN characters c " +
                "ON c.account_id=p.account_id WHERE c.character_id=?1 AND p.service_id IN (8,29) AND p.expires_at>CAST(strftime('%s','now') AS INTEGER));");
            if (!stall.IsValid)
                return false;
            stall.BindInt64(1, character.CharacterId);
            if (!stall.StepRow())
                return false;
            character.PrivateStoreEnabled = stall.ColInt(0) != 0;
        }

        if (!ReadBlacklistPointsLocked(character.CharacterId, out uint blacklistPoints, false) ||
            !ReadCofPointsLocked(character.CharacterId, out uint cofPoints))
        {
            return false;
        }
        character.BlacklistPoints = blacklistPoints;
        character.CofPoints = cofPoints;

        character.Slot = statement.ColUShort(1);
        string name = statement.ColText(2);
        if (string.IsNullOrEmpty(name) || !ClientText.EncodeClientText(name, 30, out _))
            return false;
        character.Name = name;

        character.Job = statement.ColByte(3);
        character.GrowType = statement.ColByte(4);
        character.Level = statement.ColByte(5);
        character.Exp = statement.ColUInt(6);
        character.Gold = statement.ColUInt(7);
        character.Town = statement.ColByte(8);
        character.Area = statement.ColByte(9);
        character.X = statement.ColUShort(10);
        character.Y = statement.ColUShort(11);
        character.Direction = statement.ColByte(12);

        character.Stats.MaxHp = statement.ColUInt(13);
        character.Stats.MaxMp = statement.ColUInt(14);
        character.Stats.Strength = (short)statement.ColInt(15);
        character.Stats.Vitality = (short)statement.ColInt(16);
        character.Stats.Intelligence = (short)statement.ColInt(17);
        character.Stats.Spirit = (short)statement.ColInt(18);
        character.Stats.FireResistance = (short)statement.ColInt(19);
        character.Stats.WaterResistance = (short)statement.ColInt(20);
        character.Stats.DarkResistance = (short)statement.ColInt(21);
        character.Stats.LightResistance = (short)statement.ColInt(22);
        character.Stats.InventoryLimit = statement.ColUInt(23);
        character.Stats.HpRegen = (short)statement.ColInt(24);
        character.Stats.MpRegen = (short)statement.ColInt(25);
        character.Stats.MoveSpeed = statement.ColUShort(26);
        character.Stats.AttackSpeed = statement.ColUShort(27);
        character.Stats.CastSpeed = statement.ColUShort(28);
        character.Stats.HitRecovery = (short)statement.ColInt(29);
        character.Stats.JumpPower = (short)statement.ColInt(30);
        character.Stats.Weight = statement.ColUInt(31);
        character.Stats.CharacterWeight = statement.ColByte(32);

        character.Fatigue = statement.ColUShort(33);
        character.MaxFatigue = statement.ColUShort(34);
        character.UsedFatigue = statement.ColUShort(35);

        long currentDay = ExperienceAndFatigueRules.CurrentGameDay();
        {
            using var cumulative = Prepare(
                "SELECT CASE WHEN cumulative_fatigue_day=?2 THEN cumulative_fatigue ELSE 0 END,fatigue_day FROM characters WHERE character_id=?1;");
            if (!cumulative.IsValid)
                return false;
            cumulative.BindInt64(1, character.CharacterId);
            cumulative.BindInt64(2, currentDay);
            if (!cumulative.StepRow())
                return false;
            character.CumulativeFatigue = cumulative.ColUShort(0);
            character.FatigueDay = cumulative.ColInt64(1);
        }

        character.FatigueBuff = statement.ColUShort(36);
        if (character.FatigueDay < currentDay)
        {
            character.UsedFatigue = 0;
            character.CumulativeFatigue = 0;
            character.FatigueBuff = 0;
            character.Fatigue = character.MaxFatigue;
        }
        if (character.SkillPoints.Length < 2)
            character.SkillPoints = new ushort[2];
        character.SkillPoints[0] = statement.ColUShort(37);
        character.SkillPoints[1] = statement.ColUShort(38);

        {
            using var style = Prepare("SELECT skill_style FROM characters WHERE character_id=?1;");
            if (!style.IsValid)
                return false;
            style.BindInt64(1, character.CharacterId);
            if (!style.StepRow())
                return false;
            character.SkillStyle = style.ColByte(0);
        }

        character.TutorialCompleted = statement.ColInt(39) != 0;
        character.RevivalCoins = statement.ColUInt(40);
        character.WinPoints = statement.ColUInt(41);
        character.Emotion = statement.ColUShort(42);
        character.Stamina = statement.ColByte(43);
        character.StaminaUpdatedAt = statement.ColInt64(44);

        character.GuildId = 0;
        character.GuildLevel = 0;
        character.GuildName = string.Empty;
        {
            using var guild = Prepare(
                "SELECT g.guild_id,g.name,s.level FROM guild_members m JOIN guilds g ON g.guild_id=m.guild_id " +
                "JOIN guild_state s ON s.guild_id=g.guild_id WHERE m.character_id=?1;");
            if (!guild.IsValid)
                return false;
            guild.BindInt64(1, character.CharacterId);
            int guildStatus = guild.Step();
            if (guildStatus == raw.SQLITE_ROW)
            {
                character.GuildId = guild.ColUInt(0);
                character.GuildLevel = guild.ColByte(2);
                if (guild.ColIsNull(1))
                    return false;
                string guildName = guild.ColText(1);
                if (string.IsNullOrEmpty(guildName) || !ClientText.EncodeClientText(guildName, 64, out _))
                    return false;
                character.GuildName = guildName;
            }
            else if (guildStatus != raw.SQLITE_DONE)
            {
                return false;
            }
        }

        if (character.AvatarLooks.Length != 9)
            character.AvatarLooks = new uint[9];
        else
            Array.Clear(character.AvatarLooks);

        {
            using var looks = Prepare("SELECT slot,item_key FROM character_avatar_looks WHERE character_id=?1;");
            if (!looks.IsValid)
                return false;
            looks.BindInt64(1, character.CharacterId);
            int lookStatus;
            while ((lookStatus = looks.Step()) == raw.SQLITE_ROW)
            {
                int slot = looks.ColInt(0);
                if (slot < 0 || slot >= 9)
                    return false;
                character.AvatarLooks[slot] = looks.ColUInt(1);
            }
            if (lookStatus != raw.SQLITE_DONE)
                return false;
        }

        if (character.DimensionRemaining.Length != 3)
            character.DimensionRemaining = new byte[3];
        character.DimensionRemaining[0] = _dimensionLimits[0];
        character.DimensionRemaining[1] = _dimensionLimits[1];
        character.DimensionRemaining[2] = _dimensionLimits[2];

        {
            using var entries = Prepare(
                "SELECT entry_group,used_count FROM character_entry_usage WHERE character_id=?1 AND game_day>=?2;");
            if (!entries.IsValid)
                return false;
            entries.BindInt64(1, character.CharacterId);
            entries.BindInt64(2, currentDay);
            int entryStatus;
            while ((entryStatus = entries.Step()) == raw.SQLITE_ROW)
            {
                int group = entries.ColInt(0);
                if (group < 1 || group > 3)
                    continue;
                long used = entries.ColInt64(1);
                if (used < 0 || used > int.MaxValue)
                    return false;
                character.DimensionRemaining[group - 1] = (byte)Math.Max(0, _dimensionLimits[group - 1] - (int)used);
            }
            if (entryStatus != raw.SQLITE_DONE)
                return false;
        }

        character.RevengeRemaining = 0;
        {
            using var revenge = Prepare(
                "SELECT entries FROM character_village_siege_period WHERE character_id=?1 AND cycle_start=?2;");
            if (!revenge.IsValid)
                return false;
            revenge.BindInt64(1, character.CharacterId);
            long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            revenge.BindInt64(2, VillageSiegeRewardClock.Start(now, _siegeRewardAnchor));
            int revengeStatus = revenge.Step();
            if (revengeStatus == raw.SQLITE_ROW)
            {
                int remaining = revenge.ColInt(0);
                if (remaining < 0 || remaining > 3)
                    return false;
                character.RevengeRemaining = (byte)remaining;
            }
            else if (revengeStatus != raw.SQLITE_DONE)
            {
                return false;
            }
        }

        return true;
    }

    internal bool ReadSkills(long characterId, CharacterRecord character)
    {
        if (character is null)
            return false;

        using (var statement = Prepare(
            "SELECT tree_index,slot_index,skill_id,skill_level FROM character_skills " +
            "WHERE character_id=?1 ORDER BY tree_index,slot_index;"))
        {
            if (!statement.IsValid)
                return false;
            statement.BindInt64(1, characterId);
            character.Skills.Clear();
            while (statement.StepRow())
            {
                character.Skills.Add(new CharacterSkill(
                    statement.ColByte(0),
                    statement.ColByte(1),
                    statement.ColByte(2),
                    statement.ColByte(3)));
            }
        }

        character.GuildSkills.Clear();
        if (character.GuildId == 0)
            return true;

        // A66 send_skill_info 将见习成员（grade=0）排除在公会被动技能之外。
        using var membership = Prepare("SELECT grade FROM guild_members WHERE character_id=?1 AND guild_id=?2;");
        if (!membership.IsValid)
            return false;
        membership.BindInt64(1, characterId);
        membership.BindInt64(2, character.GuildId);
        int status = membership.Step();
        if (status == raw.SQLITE_DONE)
            return true;
        if (status != raw.SQLITE_ROW)
            return false;
        if (membership.ColInt(0) == 0)
            return true;

        return ReadGuildSkillsLocked(character.GuildId, character.GuildSkills);
    }

    internal bool ReadQuests(long characterId, CharacterRecord character)
    {
        if (character is null)
            return false;

        using var statement = Prepare(
            "SELECT quest_id,progress FROM character_quests WHERE character_id=?1 ORDER BY quest_id;");
        if (!statement.IsValid)
            return false;
        statement.BindInt64(1, characterId);
        character.Quests.Clear();

        int result;
        while ((result = statement.Step()) == raw.SQLITE_ROW)
        {
            character.Quests.Add(new CharacterQuest(
                statement.ColUShort(0),
                statement.ColUInt(1)));
        }

        return result == raw.SQLITE_DONE && character.Quests.Count <= 10;
    }

    public List<CharacterRecord> List(long accountId)
    {
        var result = new List<CharacterRecord>();
        lock (_mutex)
        {
            if (_db is null || accountId <= 0)
                return result;

            using var readTx = BeginRead();
            if (!readTx.Ok)
                return result;

            using var statement = Prepare(
                CharacterSelectColumnsSql +
                "FROM characters WHERE account_id=?1 " +
                "ORDER BY CASE WHEN display_order<0 THEN slot_index ELSE display_order END,slot_index LIMIT 16;");
            if (!statement.IsValid)
                return result;

            statement.BindInt64(1, accountId);
            int status;
            while ((status = statement.Step()) == raw.SQLITE_ROW)
            {
                var character = new CharacterRecord();
                long rowCharId = statement.ColInt64(0);
                if (!ReadCharacter(statement, character) ||
                    !ReadSkills(character.CharacterId, character) ||
                    !ReadQuests(character.CharacterId, character))
                {
                    string err = _db is not null && !_db.IsInvalid
                        ? raw.sqlite3_errmsg(_db).utf8_to_string()
                        : string.Empty;
                    DnfLog.Err("database", $"List skipped character account={accountId} character={rowCharId} err={err}");
                    continue;
                }
                result.Add(character);
            }

            if (status != raw.SQLITE_DONE)
                result.Clear();

            return result;
        }
    }

    public bool Get(long accountId, ushort slot, out CharacterRecord character)
    {
        character = new CharacterRecord();
        return Get(accountId, slot, character);
    }

    public bool Get(long accountId, ushort slot, CharacterRecord character)
    {
        if (character is null)
            return false;

        lock (_mutex)
        {
            if (_db is null || accountId <= 0)
                return false;

            using var readTx = BeginRead();
            if (!readTx.Ok)
                return false;

            using var statement = Prepare(
                CharacterSelectColumnsSql +
                "FROM characters WHERE account_id=?1 AND slot_index=?2;");
            if (!statement.IsValid)
                return false;

            statement.BindInt64(1, accountId);
            statement.BindInt(2, slot);
            if (!statement.StepRow() || !ReadCharacter(statement, character))
                return false;

            return ReadSkills(character.CharacterId, character) &&
                   ReadQuests(character.CharacterId, character);
        }
    }

    public CreateCharacterResult Create(
        long accountId,
        byte job,
        ReadOnlySpan<byte> rawName,
        CharacterStats stats,
        IReadOnlyList<CharacterSkill> initialSkills,
        CharacterRecord character,
        QuestItemGrant? eventGift = null)
    {
        if (accountId <= 0 || stats is null || initialSkills is null || character is null ||
            !TryDecodeCharacterNameInput(rawName, out string storedName))
        {
            return CreateCharacterResult.Invalid;
        }
        return CreateWithStoredName(accountId, job, storedName, stats, initialSkills, character, eventGift);
    }

    public CreateCharacterResult Create(
        long accountId,
        byte job,
        string name,
        CharacterStats stats,
        IReadOnlyList<CharacterSkill> initialSkills,
        out CharacterRecord character,
        QuestItemGrant? eventGift = null)
    {
        character = new CharacterRecord();
        return Create(accountId, job, name, stats, initialSkills, character, eventGift);
    }

    public CreateCharacterResult Create(
        long accountId,
        byte job,
        string name,
        CharacterStats stats,
        IReadOnlyList<CharacterSkill> initialSkills,
        CharacterRecord character,
        QuestItemGrant? eventGift = null)
    {
        if (accountId <= 0 || stats is null || initialSkills is null || character is null ||
            !TryDecodeCharacterNameInput(name, out string storedName))
        {
            return CreateCharacterResult.Invalid;
        }
        return CreateWithStoredName(accountId, job, storedName, stats, initialSkills, character, eventGift);
    }

    private CreateCharacterResult CreateWithStoredName(
        long accountId,
        byte job,
        string storedName,
        CharacterStats stats,
        IReadOnlyList<CharacterSkill> initialSkills,
        CharacterRecord character,
        QuestItemGrant? eventGift)
    {
        lock (_mutex)
        {
            if (_db is null)
                return CreateCharacterResult.DatabaseError;

            using var tx = BeginWrite();
            if (!tx.Ok)
                return CreateCharacterResult.DatabaseError;

            {
                using var duplicate = Prepare("SELECT 1 FROM characters WHERE name=?1;");
                if (!duplicate.IsValid)
                    return CreateCharacterResult.DatabaseError;
                duplicate.BindText(1, storedName);
                int dupStatus = duplicate.Step();
                if (dupStatus == raw.SQLITE_ROW)
                    return CreateCharacterResult.NameExists;
                if (dupStatus != raw.SQLITE_DONE)
                    return CreateCharacterResult.DatabaseError;
            }

            int slot = -1;
            {
                using var slots = Prepare("SELECT slot_index FROM characters WHERE account_id=?1 ORDER BY slot_index;");
                if (!slots.IsValid)
                    return CreateCharacterResult.DatabaseError;
                slots.BindInt64(1, accountId);

                Span<bool> used = stackalloc bool[16];
                int slotStatus;
                while ((slotStatus = slots.Step()) == raw.SQLITE_ROW)
                {
                    int value = slots.ColInt(0);
                    if (value is >= 0 and < 16)
                        used[value] = true;
                }
                if (slotStatus != raw.SQLITE_DONE)
                    return CreateCharacterResult.DatabaseError;

                for (int i = 0; i < 16; i++)
                {
                    if (!used[i])
                    {
                        slot = i;
                        break;
                    }
                }
            }

            if (slot < 0)
                return CreateCharacterResult.SlotsFull;

            // 新角色创建默认发放 10,000 点决斗胜点，供觉醒及胜点类任务直接使用（原版任务消耗规则保持不变）。
            const int InitialCharacterWinPoints = 10000;
            long currentDay = ExperienceAndFatigueRules.CurrentGameDay();
            using (var insert = Prepare(
                "INSERT INTO characters(account_id,slot_index,name,job,max_hp,max_mp,strength,vitality,intelligence,spirit," +
                "fire_resistance,water_resistance,dark_resistance,light_resistance,inventory_limit,hp_regen,mp_regen,move_speed," +
                "attack_speed,cast_speed,hit_recovery,jump_power,weight,character_weight,tutorial_completed,win_points,fatigue_day,display_order) " +
                "VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,0,?26,?25," +
                "(SELECT COALESCE(MAX(CASE WHEN display_order<0 THEN slot_index ELSE display_order END),-1)+1 FROM characters WHERE account_id=?1));"))
            {
                if (!insert.IsValid)
                    return CreateCharacterResult.DatabaseError;

                insert.BindInt64(1, accountId);
                insert.BindInt(2, slot);
                insert.BindText(3, storedName);
                insert.BindInt(4, job);
                insert.BindInt64(5, stats.MaxHp);
                insert.BindInt64(6, stats.MaxMp);
                insert.BindInt(7, stats.Strength);
                insert.BindInt(8, stats.Vitality);
                insert.BindInt(9, stats.Intelligence);
                insert.BindInt(10, stats.Spirit);
                insert.BindInt(11, stats.FireResistance);
                insert.BindInt(12, stats.WaterResistance);
                insert.BindInt(13, stats.DarkResistance);
                insert.BindInt(14, stats.LightResistance);
                insert.BindInt64(15, stats.InventoryLimit);
                insert.BindInt(16, stats.HpRegen);
                insert.BindInt(17, stats.MpRegen);
                insert.BindInt(18, stats.MoveSpeed);
                insert.BindInt(19, stats.AttackSpeed);
                insert.BindInt(20, stats.CastSpeed);
                insert.BindInt(21, stats.HitRecovery);
                insert.BindInt(22, stats.JumpPower);
                insert.BindInt64(23, stats.Weight);
                insert.BindInt(24, stats.CharacterWeight);
                insert.BindInt64(25, currentDay);
                insert.BindInt(26, InitialCharacterWinPoints);

                if (!insert.StepDone())
                    return CreateCharacterResult.DatabaseError;
            }

            long createdId = LastInsertRowId();
            using (var insertSkill = Prepare(
                "INSERT INTO character_skills(character_id,tree_index,slot_index,skill_id,skill_level) " +
                "VALUES(?1,?2,?3,?4,?5);"))
            {
                if (!insertSkill.IsValid)
                    return CreateCharacterResult.DatabaseError;

                foreach (CharacterSkill skill in initialSkills)
                {
                    insertSkill.Reset();
                    insertSkill.BindInt64(1, createdId);
                    insertSkill.BindInt(2, skill.Tree);
                    insertSkill.BindInt(3, skill.Slot);
                    insertSkill.BindInt(4, skill.SkillId);
                    insertSkill.BindInt(5, skill.Level);
                    if (!insertSkill.StepDone())
                        return CreateCharacterResult.DatabaseError;
                }
            }

            var events = new EventRuntime();
            if (!LoadEventRuntimeSnapshotLocked(DateTimeOffset.UtcNow.ToUnixTimeSeconds(), events))
                return CreateCharacterResult.DatabaseError;

            if (events.Effects.GrowthGift && job == 5)
            {
                if (eventGift is null ||
                    eventGift.Item.ItemKey != 2680698 ||
                    eventGift.Item.ItemCount != 1 ||
                    eventGift.Item.Space != 0)
                {
                    return CreateCharacterResult.Invalid;
                }

                var delivered = new List<CharacterItem>();
                var consumed = new List<CharacterItem>();
                if (TradeItemsLocked(createdId, [], [], [], 0, 0, [eventGift], delivered, consumed, out _, null, false) != StoreItemResult.Ok)
                    return CreateCharacterResult.DatabaseError;
            }

            if (!tx.Commit())
                return CreateCharacterResult.DatabaseError;

            character.CharacterId = createdId;
            character.Slot = (ushort)slot;
            character.Name = storedName;
            character.Job = job;
            character.Stats = stats.Clone();
            character.Skills = [.. initialSkills];
            character.TutorialCompleted = false;
            return CreateCharacterResult.Ok;
        }
    }

    // 注：CharacterCreatedAt(long account, long character, out uint timestamp) 已在兄弟分片
    // Data/Social/CharacterStore.PlayerExchange.cs 中完整实现（对应 data/player_exchange.cpp），此处避免 CS0111 重复声明。

    public bool BackfillStats(byte job, CharacterStats stats)
    {
        if (stats is null)
            return false;

        lock (_mutex)
        {
            if (_db is null)
                return false;

            using var update = Prepare(
                "UPDATE characters SET max_hp=?2,max_mp=?3,strength=?4,vitality=?5,intelligence=?6,spirit=?7," +
                "fire_resistance=?8,water_resistance=?9,dark_resistance=?10,light_resistance=?11,inventory_limit=?12," +
                "hp_regen=?13,mp_regen=?14,move_speed=?15,attack_speed=?16,cast_speed=?17,hit_recovery=?18,jump_power=?19," +
                "weight=?20,character_weight=?21 WHERE job=?1 AND max_hp=0;");
            if (!update.IsValid)
                return false;

            update.BindInt(1, job);
            update.BindInt64(2, stats.MaxHp);
            update.BindInt64(3, stats.MaxMp);
            update.BindInt(4, stats.Strength);
            update.BindInt(5, stats.Vitality);
            update.BindInt(6, stats.Intelligence);
            update.BindInt(7, stats.Spirit);
            update.BindInt(8, stats.FireResistance);
            update.BindInt(9, stats.WaterResistance);
            update.BindInt(10, stats.DarkResistance);
            update.BindInt(11, stats.LightResistance);
            update.BindInt64(12, stats.InventoryLimit);
            update.BindInt(13, stats.HpRegen);
            update.BindInt(14, stats.MpRegen);
            update.BindInt(15, stats.MoveSpeed);
            update.BindInt(16, stats.AttackSpeed);
            update.BindInt(17, stats.CastSpeed);
            update.BindInt(18, stats.HitRecovery);
            update.BindInt(19, stats.JumpPower);
            update.BindInt64(20, stats.Weight);
            update.BindInt(21, stats.CharacterWeight);

            return update.StepDone();
        }
    }

    public bool BackfillSkills(byte job, IReadOnlyList<CharacterSkill> skills)
    {
        if (skills is null || skills.Count == 0)
            return false;

        lock (_mutex)
        {
            if (_db is null)
                return false;

            using var tx = BeginWrite();
            if (!tx.Ok)
                return false;

            using var characters = Prepare(
                "SELECT c.character_id,(SELECT COUNT(*) FROM character_skills s " +
                "WHERE s.character_id=c.character_id) FROM characters c WHERE c.job=?1;");
            using var remove = Prepare("DELETE FROM character_skills WHERE character_id=?1;");
            using var insert = Prepare(
                "INSERT INTO character_skills(character_id,tree_index,slot_index,skill_id,skill_level) " +
                "VALUES(?1,?2,?3,?4,?5);");

            if (!characters.IsValid || !remove.IsValid || !insert.IsValid)
                return false;

            characters.BindInt(1, job);
            while (characters.StepRow())
            {
                long characterId = characters.ColInt64(0);
                int currentCount = characters.ColInt(1);
                if (currentCount != 0 && currentCount != skills.Count)
                    continue;

                if (currentCount != 0)
                {
                    remove.Reset();
                    remove.BindInt64(1, characterId);
                    if (!remove.StepDone())
                        return false;
                }

                foreach (CharacterSkill skill in skills)
                {
                    insert.Reset();
                    insert.BindInt64(1, characterId);
                    insert.BindInt(2, skill.Tree);
                    insert.BindInt(3, skill.Slot);
                    insert.BindInt(4, skill.SkillId);
                    insert.BindInt(5, skill.Level);
                    if (!insert.StepDone())
                        return false;
                }
            }

            return tx.Commit();
        }
    }
}
