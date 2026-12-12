namespace Citris60.Server;

/// <summary>
/// 双天赋切换、角色/公会技能学习与技能快捷槽位移动处理器
/// （1:1 对应 C++ handlers/skills.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    internal DispatchResult Handle_CHANGE_ANOTHER_SKILL_TREE(WireFrame frame)
    {
        bool changed = false;
        byte expected = frame.Body.Length == 0 ? byte.MaxValue : frame.Body[0];

        if (RequestPackets.CommerceRequestLength(frame.Body, 1) &&
            character.selectedCharacterValid &&
            character.characterLease is { IsActive: true } lease &&
            lease.CharacterId == character.selectedCharacter.CharacterId &&
            character.dungeon.activeDungeonId == 0 &&
            !character.moduleDungeonRequestPending &&
            !character.moduleDungeonSelectPending)
        {
            changed = services.Characters.ChangeSkillStyle(
                accountId,
                character.selectedCharacter.CharacterId,
                expected);
        }

        if (changed)
            character.selectedCharacter.SkillStyle = (byte)(expected ^ 1);

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.CHANGE_ANOTHER_SKILL_TREE,
            Body = changed ? [1, (byte)(expected ^ 1)] : [0, 19],
        };
        var codec = new WireCodec(services.Config.Mode);
        byte[] bytes = codec.EncodeServer(reply);

        DnfLog.Info(
            "server",
            $"Citris skill style character={character.selectedCharacter.CharacterId} expected={expected} changed={(changed ? 1 : 0)} active={character.selectedCharacter.SkillStyle}");

        return TcpServer.SendAll(client, bytes) ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_BUY_SKILL(WireFrame frame)
    {
        byte error = 0x15;
        CharacterSkill learned = default;
        ushort cost = 0;
        ushort remainingSp = 0;
        ushort requiredLevel = 0;
        ushort allowance = 0;
        byte tree = frame.Body.Length == 0 ? (byte)0xFF : frame.Body[0];
        byte id = frame.Body.Length < 2 ? (byte)0xFF : frame.Body[1];

        if (character.selectedCharacterValid &&
            character.dungeon.activeDungeonId == 0 &&
            frame.Body.Length >= 2 &&
            services.Pvf is not null &&
            character.selectedCharacter.Job < CharacterGrowthAndSkillRules.SkillListPaths.Length &&
            services.Characters.Get(accountId, character.selectedCharacter.Slot, character.selectedCharacter))
        {
            if (!syncPremiums(false))
                return DispatchResult.Disconnect;

            var definitions = services.PremiumDefinitions();
            if (definitions.TryGetValue(27, out PremiumDefinition? expert) &&
                PremiumRules.PremiumActive(character.premiums, PremiumKind.Expert, UnixNow()))
            {
                allowance = expert.SkillAllowance;
            }

            string skillListPath = "skill/" + CharacterGrowthAndSkillRules.SkillListPaths[character.selectedCharacter.Job];
            if (PvfScriptHelpers.FindListPath(services.Pvf.ReadText(skillListPath), id, out string path))
            {
                if (id is >= 200 and <= 211 &&
                    tree < 2 &&
                    frame.Body.Length <= 16 &&
                    ItemScriptSectionHelpers.AllZero(frame.Body.AsSpan(2)))
                {
                    var members = new List<long>();
                    error = SocialAndGuildRules.PrepareGuildSkill(
                        services.Pvf.ReadText("skill/" + PvfScriptHelpers.LowerPath(path)),
                        character.selectedCharacter,
                        id,
                        out GuildSkillPurchase purchase);

                    if (error == 0)
                    {
                        error = services.Characters.LearnGuildSkill(
                            accountId,
                            character.selectedCharacter.CharacterId,
                            purchase,
                            members);
                    }

                    if (error == 0)
                    {
                        learned = new CharacterSkill(tree, byte.MaxValue, id, (byte)(purchase.Previous + 1));
                        remainingSp = character.selectedCharacter.SkillPoints[tree];
                        // 对当前学习者跳过本次 NOTI 19 (SKILL_INFO)，避免客户端收到 NOTI 19 强制关闭公会技能窗；清空签名缓存确保 syncGuild() 下发 NOTI 70 实时刷新剩余 GSP 与技能等级
                        character.suppressNextGuildSkillInfo = true;
                        character.guildInfoPacket = [];
                        services.Town.MarkGuildChanged(members);
                    }
                }
                else
                {
                    error = CharacterGrowthAndSkillRules.PrepareSkillLearning(
                        services.Pvf.ReadText("skill/" + PvfScriptHelpers.LowerPath(path)),
                        character.selectedCharacter,
                        tree,
                        id,
                        out learned,
                        out cost,
                        allowance,
                        out requiredLevel);

                    if (error == 0 &&
                        !services.Characters.LearnSkill(
                            character.selectedCharacter.CharacterId,
                            learned,
                            (byte)(learned.Level - 1),
                            cost,
                            out remainingSp,
                            requiredLevel,
                            allowance))
                    {
                        error = 0x15;
                    }
                }
            }
        }

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.BUY_SKILL,
        };

        if (error == 0)
        {
            var body = new ByteBuffer(7);
            body.U8(1);
            body.U8(tree);
            body.U16(remainingSp);
            body.U8(learned.Slot);
            body.U8(id);
            body.U8(learned.Level);
            reply.Body = body.Raw();

            if (id < 200)
                services.Characters.Get(accountId, character.selectedCharacter.Slot, character.selectedCharacter);
        }
        else
        {
            reply.Body = [0, error];
        }

        var codec = new WireCodec(services.Config.Mode);
        byte[] bytes = codec.EncodeServer(reply);
        if (!TcpServer.SendAll(client, bytes))
            return DispatchResult.Disconnect;

        if (error == 0x12)
        {
            const string tip = "学习失败：技能已达上限，或人物等级、前置技能不满足要求。";
            if (!ClientText.EncodeClientText(tip, 256, out byte[] messageBytes) || messageBytes.Length == 0)
                return DispatchResult.Disconnect;

            var chatBody = new ByteBuffer(8 + messageBytes.Length);
            chatBody.U8(0);
            chatBody.U16(0);
            chatBody.U8(services.ChannelServerGroup);
            chatBody.WireString(messageBytes);

            var chatNotice = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.CHAT,
                Body = chatBody.Raw(),
            };
            byte[] chatEncoded = codec.EncodeServer(chatNotice);
            if (!TcpServer.SendAll(client, chatEncoded))
                return DispatchResult.Disconnect;
        }

        DnfLog.Info(
            "server",
            $"Citris learn skill character={character.selectedCharacter.CharacterId} tree={tree} skill={id} level={learned.Level} slot={learned.Slot} cost={cost} sp={remainingSp} error={error}");

        return flushTownPresence() ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_CHANGE_SKILLSLOT(WireFrame frame)
    {
        bool moved = false;
        if (character.selectedCharacterValid && frame.Body.Length >= 3)
        {
            byte tree = frame.Body[0];
            byte from = frame.Body[1];
            byte to = frame.Body[2];

            moved = services.Characters.MoveSkillSlot(character.selectedCharacter.CharacterId, tree, from, to);
            if (moved && from != to)
            {
                List<CharacterSkill> skills = character.selectedCharacter.Skills;
                for (int i = 0; i < skills.Count; i++)
                {
                    CharacterSkill skill = skills[i];
                    if (skill.Tree != tree)
                        continue;

                    if (skill.Slot == from)
                    {
                        skill.Slot = to;
                        skills[i] = skill;
                    }
                    else if (skill.Slot == to)
                    {
                        skill.Slot = from;
                        skills[i] = skill;
                    }
                }
            }
        }

        // Citris command 30 失败回复用于释放挂起的技能拖拽状态；成功回复中依次写入 [1, tree, to, from]。
        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = 30,
            Body = moved
                ? [1, frame.Body[0], frame.Body[2], frame.Body[1]]
                : [0, 0x15],
        };
        var codec = new WireCodec(services.Config.Mode);
        byte[] bytes = codec.EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);

        DnfLog.Info(
            "server",
            $"Citris skill slot move sent ok={(sent ? 1u : 0u)} persisted={(moved ? 1u : 0u)} tree={(frame.Body.Length >= 3 ? frame.Body[0] : 0u)} from={(frame.Body.Length >= 3 ? frame.Body[1] : 0u)} to={(frame.Body.Length >= 3 ? frame.Body[2] : 0u)} tx={BinaryHelpers.HexPrefix(bytes, 64)}");

        return sent ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    /// <summary>
    /// 遗忘之契约（PremiumKind.Lethe = 33）技能栏免费初始化（Citris 2009 / HF2009 CMD 223 = 0xDF）。
    /// 客户端 DNF.exe 0x009A292A 发送 u8(1)；回包 0x0041F27E：[1] 成功（弹出 [42102]），
    /// [0, 1] 非城镇可用状态（[42132]），[0, 3] 非遗忘之契约用户（[42105]）。
    /// </summary>
    internal DispatchResult Handle_LETHE_RESET_SKILL(WireFrame frame)
    {
        byte[] raw = frame.Body;
        bool sized = raw.Length >= 1 &&
                     (raw.Length == 1 || raw.Length == 16) &&
                     ItemScriptSectionHelpers.AllZero(raw.AsSpan(1));
        bool inTownReady = character.selectedCharacterValid &&
                           character.characterLease is { IsActive: true } lease &&
                           lease.CharacterId == character.selectedCharacter.CharacterId &&
                           services.Pvf is not null &&
                           character.dungeon.activeDungeonId == 0 &&
                           !character.dungeon.dungeonLoadingPending &&
                           !character.dungeon.characterDead &&
                           !character.moduleDungeonRequestPending &&
                           !character.moduleDungeonSelectPending;

        bool ok = false;
        byte error = 1;
        if (sized && inTownReady)
        {
            if (services.Characters.Get(accountId, character.selectedCharacter.Slot, out CharacterRecord current) &&
                services.ResetSkillSet(current, current.GrowType, out List<CharacterSkill> initial))
            {
                ok = services.Characters.ResetSkillsByLethe(
                    accountId,
                    current.CharacterId,
                    current.Job,
                    current.GrowType,
                    initial,
                    services.ExperienceThresholds,
                    UnixNow(),
                    out error);
            }
        }

        var codec = new WireCodec(services.Config.Mode);
        if (ok)
        {
            if (!services.Characters.Get(accountId, character.selectedCharacter.Slot, character.selectedCharacter))
                return DispatchResult.Disconnect;

            var skillsNotice = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_19,
                Body = WorldAndPvpPackets.BuildSkillInfo(character.selectedCharacter),
            };
            if (!TcpServer.SendAll(client, codec.EncodeServer(skillsNotice)) || !sendUpdatedStats())
                return DispatchResult.Disconnect;
        }

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.LETHE_RESET_SKILL,
            Body = ok ? [1] : [0, error],
        };
        bool sent = TcpServer.SendAll(client, codec.EncodeServer(reply));

        DnfLog.Info(
            "server",
            $"Citris lethe skill reset character={character.selectedCharacter.CharacterId} ok={(ok ? 1u : 0u)} error={error}");

        return sent ? DispatchResult.Continue : DispatchResult.Disconnect;
    }
}
