namespace Citris60.Server;

/// <summary>
/// 领主校验（Command 127）、阵营清空（Command 148）、被动建筑破坏、怪物击杀掉落（DIE_MONSTER）、
/// 领主房/副本通关结算及领主残怪超时清场处理器（对应 C++ handlers/combat.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    [ThreadStatic]
    private static Random? t_combatRandom;

    private static Random CombatRandom => t_combatRandom ??= new Random();

    internal DispatchResult Handle_CITRIS_COMMAND_127(WireFrame frame)
    {
        if (!character.selectedCharacterValid || character.dungeon.activeDungeonId == 0 || frame.Body.Length < 8)
            return DispatchResult.Continue;

        if (character.dungeon.dungeonLoadingPending ||
            (character.dungeon.partyRun is not null &&
             (partyRunSlot() < 0 || character.dungeon.partyRun.Loading || character.dungeon.partyRun.Returning)))
        {
            return DispatchResult.Continue;
        }

        ushort actorId = BinaryHelpers.RdU16(frame.Body);
        ushort bossUid = BinaryHelpers.RdU16(frame.Body, 2);
        DungeonWorldState world = character.dungeon.World();

        bool hasBoss = world.bossChecks.TryGetValue(bossUid, out bool bossChecked);
        bool hasRoom = world.monsterRoom.TryGetValue(bossUid, out uint bossRoom);

        if (world.dummyBosses.ContainsKey(bossUid) &&
            hasRoom &&
            bossRoom == world.currentRoomKey)
        {
            var refused = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_127,
                Body = [0, 21],
            };
            return sendDungeonPacket(refused) ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        if (!hasBoss || !hasRoom || bossRoom != world.currentRoomKey || bossChecked)
        {
            DnfLog.Warn("server", $"Citris boss-check ignored actor={actorId} boss={bossUid} room={world.currentRoomKey}");
            return DispatchResult.Continue;
        }

        int remaining = 0;
        foreach (var entry in world.bossChecks)
        {
            if (entry.Key != bossUid &&
                !entry.Value &&
                world.monsterRoom.TryGetValue(entry.Key, out uint otherRoom) &&
                otherRoom == world.currentRoomKey)
            {
                remaining++;
            }
        }

        var body = new ByteBuffer(4);
        body.U8(1);
        body.U8(remaining == 0 ? (byte)1 : (byte)0);
        body.U16(bossUid);

        var reply = new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_127,
            Body = body.Raw(),
        };

        bool sent = sendDungeonPacket(reply);
        if (sent)
        {
            world.bossChecks[bossUid] = true;
            if (remaining == 0 && character.dungeon.towerFloor == 0 && !character.tutorialActive)
            {
                world.bossClearDeadline = TickMs() + 1000UL;
                world.bossClearRoom = world.currentRoomKey;
            }
        }

        DnfLog.Info(
            "server",
            $"Citris boss-check 127 boss={bossUid} remaining={remaining} clear={(remaining == 0 ? 1u : 0u)} ok={(sent ? 1u : 0u)}");

        return sent && finishBossRoom() ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_CITRIS_COMMAND_148(WireFrame frame)
    {
        DnfLog.Info("server", $"Citris client camp-clear 148 room={character.dungeon.World().currentRoomKey}");
        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_DIE_MONSTER(WireFrame frame)
    {
        if (frame.Body.Length < 4)
            return DispatchResult.Continue;

        // A66 DieMob：U8 计数的 10 字节伤害贡献行之后跟 U16/U16/U8/U8 与被动对象标志。被动对象 ID 为模板号而非运行时 UID。
        if (frame.Body.Length > 20)
        {
            int objectFlag = 26 + 10 * frame.Body[20];
            if (objectFlag >= frame.Body.Length)
                return DispatchResult.Continue;
            if (frame.Body[objectFlag] == 1)
                return processPassiveObjectDestruction(BinaryHelpers.RdU16(frame.Body));
            if (frame.Body[objectFlag] != 0)
                return DispatchResult.Continue;
        }

        return processMonsterDeath(BinaryHelpers.RdU16(frame.Body), BinaryHelpers.RdU16(frame.Body, 2), frame.Body.Length);
    }

    internal DispatchResult processPassiveObjectDestruction(ushort objectId)
    {
        DungeonSessionState dungeon = character.dungeon;
        DungeonWorldState world = dungeon.World();

        if (!character.selectedCharacterValid ||
            dungeon.activeDungeonId == 0 ||
            services.Pvf is null ||
            dungeon.dungeonLoadingPending ||
            dungeon.towerFloor != 0 ||
            character.tutorialActive ||
            world.dungeonClearSent ||
            (dungeon.partyRun is not null &&
             (partyRunSlot() < 0 || dungeon.partyRun.Loading || dungeon.partyRun.Returning)))
        {
            return DispatchResult.Continue;
        }

        if (!world.roomMaps.TryGetValue(world.currentRoomKey, out ushort mapId) ||
            !DungeonLoader.FindListPath(services.Pvf.ReadText("map/map.lst"), mapId, out string path) ||
            !DungeonClearConditionRules.MapContainsPassiveObject(services.Pvf.ReadText("map/" + DungeonLoader.LowerPath(path)), objectId))
        {
            return DispatchResult.Continue;
        }

        bool cleared = DungeonClearConditionRules.AdvanceDungeonClearTarget(
            DungeonClearConditionRules.ReadDungeonClearTargets(world.mazeScript),
            world.clearConditionProgress,
            "[destroy object]",
            objectId);

        DnfLog.Info(
            "server",
            $"Citris passive-object destroyed dungeon={dungeon.activeDungeonId} map={mapId} object={objectId} clear={(cleared ? 1u : 0u)}");

        return !cleared || finishDungeon() ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult processMonsterDeath(ushort monsterRuntimeId, ushort killerUserId, int requestBytes)
    {
        DungeonWorldState world = character.dungeon.World();
        if (world.Altar is not null && world.Altar.Waves.Living().Contains(monsterRuntimeId))
        {
            if (!character.selectedCharacterValid ||
                character.dungeon.dungeonLoadingPending ||
                (character.dungeon.partyRun is not null &&
                 (partyRunSlot() < 0 || character.dungeon.partyRun.Loading || character.dungeon.partyRun.Returning)))
            {
                return DispatchResult.Continue;
            }

            // 狂暴/领主血色怪物使用命令 42 并等待通知 38；普通血色怪使用命令 274 批量上报。
            var body = new ByteBuffer(6);
            body.U16(monsterRuntimeId);
            body.U8(0);
            body.U8(0);
            body.U8(byte.MaxValue);
            body.U8(0);

            var died = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.DIE_MONSTER,
                Body = body.Raw(),
            };
            if (!sendDungeonPacket(died))
                return DispatchResult.Disconnect;

            DnfLog.Info("server", $"Citris altar individual death acknowledged uid={monsterRuntimeId}");

            var report = new WireFrame
            {
                Type = 1,
                ProtocolId = (ushort)ClientCommand.DIE_BLOOD_MONSTER,
                Body = [1, (byte)(monsterRuntimeId & 0xFF), (byte)(monsterRuntimeId >> 8)],
            };
            return Handle_ALTAR(report);
        }

        if (!character.selectedCharacterValid ||
            character.dungeon.activeDungeonId == 0 ||
            character.dungeon.dungeonLoadingPending)
        {
            return DispatchResult.Continue;
        }

        if (character.dungeon.partyRun is not null)
        {
            if (partyRunSlot() < 0 || character.dungeon.partyRun.Returning || character.dungeon.partyRun.Loading)
                return DispatchResult.Continue;
        }

        bool hasTemplate = world.runtimeToTemplate.TryGetValue(monsterRuntimeId, out ushort templateId);
        bool hasDeathRoom = world.monsterRoom.TryGetValue(monsterRuntimeId, out uint sourceRoom);
        bool trackedDeath = world.CanReportActorDeath(monsterRuntimeId);
        if (!trackedDeath || !hasTemplate || !hasDeathRoom)
            return DispatchResult.Continue;

        uint towerPoints = 0;
        if (character.dungeon.towerFloor != 0 &&
            world.runtimeToCamp.TryGetValue(monsterRuntimeId, out ushort camp) &&
            camp is 100 or 200 &&
            world.runtimeToKind.TryGetValue(monsterRuntimeId, out byte towerKind) &&
            towerKind is >= 5 and <= 8 &&
            services.Pvf is not null)
        {
            if (!DungeonLoader.FindListPath(services.Pvf.ReadText("aicharacter/aicharacter.lst"), templateId, out string aiPath))
                return DispatchResult.Disconnect;

            List<double> bounds = DropRules.DropNumbers(
                DropRules.ReadDropSections(services.Pvf.ReadText("aicharacter/" + DungeonLoader.LowerPath(aiPath))),
                "[pvp win point]");

            if (bounds.Count > 0)
            {
                if (bounds.Count != 2 ||
                    bounds[0] < 0 ||
                    bounds[1] < bounds[0] ||
                    bounds[1] > int.MaxValue ||
                    Math.Floor(bounds[0]) != bounds[0] ||
                    Math.Floor(bounds[1]) != bounds[1])
                {
                    return DispatchResult.Disconnect;
                }

                towerPoints = DungeonRandom.NextUInt32Inclusive(CombatRandom, (uint)bounds[0], (uint)bounds[1]);
            }
        }

        List<ushort> liveActors = world.roomLiveUids[sourceRoom];
        if (!liveActors.Contains(monsterRuntimeId))
        {
            if (!world.RemoveNonBlockingActor(monsterRuntimeId))
                return DispatchResult.Continue;

            DnfLog.Info(
                "server",
                $"Citris nonblocking actor death character={character.selectedCharacter.CharacterId} uid={monsterRuntimeId} " +
                $"template={templateId} sourceRoom={sourceRoom} currentRoom={world.currentRoomKey} party={(character.dungeon.partyRun is not null ? 1u : 0u)}");

            if (towerPoints != 0)
            {
                if (character.dungeon.partyRun is not null)
                {
                    queuePartyEvent(new PartyDungeonEvent
                    {
                        Type = PartyDungeonEvent.Kind.Kill,
                        Monster = templateId,
                        MonsterKind = 5,
                        TowerPoints = towerPoints,
                    });
                }
                else if (!awardMonsterKill(templateId, 0, 5, 1, !character.dungeon.characterDead, 1, towerPoints))
                {
                    return DispatchResult.Disconnect;
                }
            }

            var nonBlockingBody = new ByteBuffer(6);
            nonBlockingBody.U16(monsterRuntimeId);
            nonBlockingBody.U8(0);
            nonBlockingBody.U8(0);
            nonBlockingBody.U8(byte.MaxValue);
            nonBlockingBody.U8(0);

            var notice = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.DIE_MONSTER,
                Body = nonBlockingBody.Raw(),
            };
            return sendDungeonPacket(notice) ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        bool revealBoss = world.dummyBosses.ContainsKey(monsterRuntimeId);
        byte expMonsterLevel = world.runtimeToLevel.TryGetValue(monsterRuntimeId, out byte lvl) ? lvl : (byte)0;
        byte expMonsterKind = world.runtimeToKind.TryGetValue(monsterRuntimeId, out byte knd) ? knd : byte.MaxValue;
        byte role = MonsterLevelRules.MonsterRole(expMonsterKind);

        var hellReward = new HellMonsterReward();
        bool isHell = world.hellMonsters.TryGetValue(monsterRuntimeId, out HellMonsterReward foundHell);
        if (isHell)
        {
            hellReward = foundHell;
            if (!world.hellGroups.TryGetValue(hellReward.GroupKey, out ushort groupRemaining) || groupRemaining == 0)
                return DispatchResult.Continue;
            hellReward.LastInGroup = groupRemaining == 1;
        }

        List<GeneratedDrop> rolled = [];
        if (character.dungeon.towerFloor != 0)
        {
            rolled = services.GenerateTowerDrops(templateId, character.dungeon.activeDungeonId, expMonsterKind, partyRunCount());
        }
        else if (world.runtimeDropCounts.TryGetValue(monsterRuntimeId, out var counts))
        {
            rolled = services.GenerateMonsterDrops(
                templateId,
                character.dungeon.activeDungeonId,
                expMonsterLevel,
                character.dungeon.activeBasisLevel,
                expMonsterKind,
                character.dungeon.dungeonDifficulty,
                counts.RandomCount,
                counts.SpecificCount,
                partyRunCount(),
                isHell ? hellReward : null);
        }

        if (!revealBoss)
        {
            if (!services.ActiveEventEffects(out EventEffects effects))
                return DispatchResult.Disconnect;

            if (effects.SeriaDecoration)
                SeriaDecorationDrops.Load(services.Config.DatabasePath).Roll(true, CombatRandom, rolled);
        }

        uint goldAmount = 0;

        if (world.monsterRoom.TryGetValue(monsterRuntimeId, out uint mRoom) &&
            world.roomLiveUids.TryGetValue(mRoom, out List<ushort>? live))
        {
            live.Remove(monsterRuntimeId);
        }

        if (isHell)
        {
            if (world.hellGroups.TryGetValue(hellReward.GroupKey, out ushort countLeft))
            {
                if (countLeft <= 1)
                    world.hellGroups.Remove(hellReward.GroupKey);
                else
                    world.hellGroups[hellReward.GroupKey] = (ushort)(countLeft - 1);
            }
            world.hellMonsters.Remove(monsterRuntimeId);
            world.HellCleared = world.hellGroups.Count == 0;
            DnfLog.Info(
                "server",
                $"Citris hell death uid={monsterRuntimeId} group={hellReward.GroupKey} last={(hellReward.LastInGroup ? 1u : 0u)} " +
                $"remainingGroups={world.hellGroups.Count} cleared={(world.HellCleared ? 1u : 0u)}");
        }

        foreach (BossHuntCondition rule in world.bossHunt)
        {
            if (rule.Monster == templateId && expMonsterKind < 5 && rule.Killed < uint.MaxValue)
                rule.Killed++;
        }

        world.dummyBosses.Remove(monsterRuntimeId);
        world.runtimeToTemplate.Remove(monsterRuntimeId);
        world.runtimeToLevel.Remove(monsterRuntimeId);
        world.runtimeToKind.Remove(monsterRuntimeId);
        world.runtimeDropCounts.Remove(monsterRuntimeId);

        const int freeGroundIds = byte.MaxValue;
        if (rolled.Count > freeGroundIds)
        {
            DnfLog.Warn("server", "Citris ground item capacity reached; limiting new drops");
            rolled.RemoveRange(freeGroundIds, rolled.Count - freeGroundIds);
        }

        var dieBody = new ByteBuffer(8 + rolled.Count * 17);
        dieBody.U16(monsterRuntimeId);
        dieBody.U8((byte)rolled.Count);

        for (int i = 0; i < rolled.Count; i++)
        {
            ushort groundUid = allocateGroundUid();
            if (groundUid == 0)
            {
                rolled.RemoveRange(i, rolled.Count - i);
                dieBody.RawList[2] = (byte)i;
                break;
            }

            // 兜底高塔或特殊掉落路径生成的金币袋（1199），确保按怪物/副本等级计算动态金币数而非 1 金币
            if (rolled[i].ItemId == 1199 && rolled[i].AddInfo <= 1)
            {
                uint fallbackLevel = expMonsterLevel != 0
                    ? expMonsterLevel
                    : (character.dungeon.activeBasisLevel != 0
                        ? character.dungeon.activeBasisLevel
                        : Math.Max(1u, (uint)character.selectedCharacter.Level));
                rolled[i].AddInfo = services.DropRules.RollGoldBundleAmount(fallbackLevel, CombatRandom);
            }

            var dropped = new DungeonWorldState.GroundItem
            {
                Room = world.currentRoomKey,
                Item = new CharacterItem
                {
                    ItemKey = rolled[i].ItemId,
                    ItemCount = rolled[i].AddInfo,
                    QualitySeed = rolled[i].QualitySeed,
                    Durability = rolled[i].Durability,
                    EnhanceType = rolled[i].Upgrade,
                    EnhanceValue = rolled[i].UpgradeValue,
                    Sealed = rolled[i].Sealed,
                },
            };

            dieBody.U16(groundUid);
            dieBody.U32(dropped.Item.ItemKey);
            dieBody.U32(rolled[i].AdditionalInfo());
            dieBody.U16((ushort)dropped.Item.Durability);
            dieBody.U8((byte)dropped.Item.EnhanceType);
            dieBody.U16((ushort)dropped.Item.EnhanceValue);
            dieBody.U16(0xFFFF);

            if (rolled[i].ItemId == 0 || rolled[i].ItemId == 1199)
            {
                world.groundGold[groundUid] = new DungeonWorldState.GroundGold
                {
                    Amount = dropped.Item.ItemCount,
                    Room = world.currentRoomKey,
                };
                goldAmount += dropped.Item.ItemCount;
            }
            else
            {
                world.groundItems[groundUid] = dropped;
            }

            DnfLog.Info(
                "server",
                $"Citris ground-drop uid={groundUid} item={rolled[i].ItemId} addInfo={rolled[i].AddInfo} source={rolled[i].Source}");
        }

        dieBody.U8(0);
        if (role == 1 && world.championMarks < sbyte.MaxValue)
        {
            if (DungeonRandom.NextUInt32Inclusive(CombatRandom, 0, 99) > 0)
                world.championMarks++;
        }

        dieBody.U8(role is > 0 and <= 3 ? world.championMarks : byte.MaxValue);
        dieBody.U8(revealBoss ? (byte)1 : (byte)0);
        if (revealBoss)
        {
            dieBody.U8(world.BossX);
            dieBody.U8(world.BossY);
        }

        var dieNotice = new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.DIE_MONSTER,
            Body = dieBody.Raw(),
        };

        bool dieSent = sendDungeonPacket(dieNotice);
        if (dieSent && world.dungeonKillCount < uint.MaxValue)
        {
            world.dungeonKillCount++;
            if (role < world.dungeonKillsByKind.Length)
                world.dungeonKillsByKind[role]++;
        }

        DnfLog.Info(
            "server",
            $"Citris monster-death command 42 -> notification 38 uid={monsterRuntimeId} killer={killerUserId} " +
            $"template={templateId} drops={rolled.Count} gold={goldAmount} cmdLen={requestBytes} ok={(dieSent ? 1u : 0u)}");

        if (dieSent)
        {
            if (role == 1)
            {
                var champion = new WireFrame
                {
                    Type = 0,
                    ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_50,
                    Body = [world.championMarks],
                };
                if (!sendDungeonPacket(champion))
                    return DispatchResult.Disconnect;

                DnfLog.Info("server", $"Citris champion mark uid={monsterRuntimeId} kind={expMonsterKind} marks={world.championMarks}");
            }

            if (character.dungeon.partyRun is not null)
            {
                queuePartyEvent(new PartyDungeonEvent
                {
                    Type = PartyDungeonEvent.Kind.Kill,
                    Monster = templateId,
                    Level = expMonsterLevel,
                    MonsterKind = expMonsterKind,
                    ExperienceMultiplier = isHell ? hellReward.Experience : (ushort)1,
                    TowerPoints = towerPoints,
                });
            }
            else if (!awardMonsterKill(
                         templateId,
                         expMonsterLevel,
                         expMonsterKind,
                         1,
                         !character.dungeon.characterDead,
                         isHell ? hellReward.Experience : (ushort)1,
                         towerPoints))
            {
                return DispatchResult.Disconnect;
            }
        }

        if (dieSent &&
            character.dungeon.towerFloor == 0 &&
            !world.dungeonClearSent &&
            !character.tutorialActive)
        {
            if (world.roomLiveUids.TryGetValue(world.currentRoomKey, out List<ushort>? currentLive))
            {
                bool hasBlockingMonsters = false;
                foreach (ushort uid in currentLive)
                {
                    if (!world.conditionalMonsters.TryGetValue(uid, out bool dormant) || !dormant)
                    {
                        hasBlockingMonsters = true;
                        break;
                    }
                }

                if (!hasBlockingMonsters)
                {
                    if (character.dungeon.partyRun is not null)
                        queuePartyEvent(new PartyDungeonEvent { Type = PartyDungeonEvent.Kind.RoomCleared });
                    else if (!awardCreatureExperience())
                        return DispatchResult.Disconnect;
                }
            }

            if (!finishBossRoom())
                return DispatchResult.Disconnect;
        }

        return DispatchResult.Continue;
    }

    internal bool finishBossRoom()
    {
        if (character.dungeon.World().Altar is not null)
            return true;

        DungeonSessionState dungeon = character.dungeon;
        DungeonWorldState world = dungeon.World();
        if (dungeon.activeDungeonId == 0 ||
            dungeon.towerFloor != 0 ||
            character.tutorialActive ||
            dungeon.dungeonLoadingPending ||
            world.dungeonClearSent)
        {
            return true;
        }

        if (dungeon.siegeFight is not null)
        {
            return !world.roomLiveUids.TryGetValue(world.currentRoomKey, out List<ushort>? siegeLive) ||
                   siegeLive.Count > 0 ||
                   finishDungeon();
        }

        List<DungeonClearTarget> conditions = DungeonClearConditionRules.ReadDungeonClearTargets(world.mazeScript);
        if (conditions.Count > 0)
        {
            if (!world.roomLiveUids.TryGetValue(world.currentRoomKey, out List<ushort>? condLive) ||
                !world.roomMaps.TryGetValue(world.currentRoomKey, out ushort mapId))
            {
                return true;
            }

            foreach (ushort uid in condLive)
            {
                if (!world.conditionalMonsters.TryGetValue(uid, out bool dormant) || !dormant)
                    return true;
            }

            if (world.clearConditionRooms.Add(world.currentRoomKey) &&
                DungeonClearConditionRules.AdvanceDungeonClearTarget(conditions, world.clearConditionProgress, "[clear map]", mapId))
            {
                return finishDungeon();
            }

            return true;
        }

        bool hasBoss = false;
        foreach (var boss in world.bossChecks)
        {
            if (!world.monsterRoom.TryGetValue(boss.Key, out uint room) || room != world.currentRoomKey)
                continue;
            hasBoss = true;
            if (!boss.Value)
                return true;
        }

        if (!hasBoss)
            return true;

        if (world.roomLiveUids.TryGetValue(world.currentRoomKey, out List<ushort>? live))
        {
            foreach (ushort uid in live)
            {
                if (!world.conditionalMonsters.TryGetValue(uid, out bool dormant) || !dormant)
                    return true;
            }
        }

        return finishDungeon();
    }

    internal bool finishDungeon()
    {
        if (character.dungeon.World().Altar is not null)
            return true;

        DungeonSessionState dungeon = character.dungeon;
        DungeonWorldState world = dungeon.World();
        if (dungeon.activeDungeonId == 0 ||
            dungeon.towerFloor != 0 ||
            character.tutorialActive ||
            dungeon.dungeonLoadingPending ||
            world.dungeonClearSent)
        {
            return true;
        }

        var clear = new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_31,
        };

        if (world.roomPlayStarted != 0)
        {
            world.dungeonPlayMs += TickMs() - world.roomPlayStarted;
            world.roomPlayStarted = 0;
        }

        if (dungeon.partyRun is not null)
        {
            PartyDungeonRun run = dungeon.partyRun;
            if (!services.ActiveEventEffects(out EventEffects effects))
                return false;

            Span<byte> jobs = [byte.MaxValue, byte.MaxValue, byte.MaxValue, byte.MaxValue];
            for (int i = 0; i < run.Members.Length; i++)
            {
                PartyDungeonMember member = run.Members[i];
                if (!member.Active || member.Character == 0)
                    continue;
                if (!services.Characters.Get(member.Account, member.Slot, out CharacterRecord current) ||
                    current.CharacterId != member.Character)
                {
                    return false;
                }
                jobs[i] = current.Job;
            }

            if (!ExperienceAndFatigueRules.PartyEventExperiencePercent(effects, jobs, out uint percent))
                return false;

            run.ClearMemberCount = partyRunCount();
            run.ClearEvents = effects;
            run.ClearPartyEventPercent = percent;
            run.ClearEventsKnown = true;
        }

        long clearedAt = UnixNow();
        world.dungeonClearSent = sendDungeonPacket(clear);
        if (!world.dungeonClearSent)
            return false;

        if (dungeon.partyRun is null && !sendSecretShopItems())
            return false;

        if (dungeon.siegeFight is not null)
        {
            DateTime local = DateTimeOffset.FromUnixTimeSeconds(clearedAt).LocalDateTime;
            if (VillageSiegePolicy.Load(services.Config.DatabasePath).Open(local))
                dungeon.siegeFight.ClearedAt = clearedAt;
        }

        world.bossClearDeadline = 0;
        if (!growRandomHell())
            return false;

        if (dungeon.partyRun is not null)
            queuePartyEvent(new PartyDungeonEvent { Type = PartyDungeonEvent.Kind.Clear });
        else if (!advanceQuestObjectives(0, true))
            return false;

        DnfLog.Info("server", $"Citris dungeon-clear 31 room={world.currentRoomKey} ok=1");
        return true;
    }

    internal bool tickBossClear()
    {
        DungeonSessionState dungeon = character.dungeon;
        DungeonWorldState world = dungeon.World();
        if (world.bossClearDeadline == 0)
            return true;

        if (dungeon.activeDungeonId == 0 ||
            dungeon.towerFloor != 0 ||
            character.tutorialActive ||
            world.dungeonClearSent ||
            world.bossClearRoom != world.currentRoomKey)
        {
            world.bossClearDeadline = 0;
            return true;
        }

        if (dungeon.dungeonLoadingPending ||
            (dungeon.partyRun is not null &&
             (partyRunSlot() < 0 || dungeon.partyRun.Loading || dungeon.partyRun.Returning)) ||
            TickMs() < world.bossClearDeadline)
        {
            return true;
        }

        world.bossClearDeadline = 0;
        bool hasBoss = false;
        foreach (var boss in world.bossChecks)
        {
            if (!world.monsterRoom.TryGetValue(boss.Key, out uint room) || room != world.currentRoomKey)
                continue;
            hasBoss = true;
            if (!boss.Value)
                return true;
        }

        if (!hasBoss)
            return true;

        var targets = new List<ushort>();
        if (world.roomLiveUids.TryGetValue(world.currentRoomKey, out List<ushort>? live))
        {
            foreach (ushort uid in live)
            {
                if (world.runtimeToTemplate.ContainsKey(uid) &&
                    (!world.conditionalMonsters.TryGetValue(uid, out bool dormant) || !dormant))
                {
                    targets.Add(uid);
                }
            }
        }

        DnfLog.Info("server", $"Citris final-boss timeout room={world.currentRoomKey} remainingHostile={targets.Count}");
        foreach (ushort uid in targets)
        {
            if (processMonsterDeath(uid, ushort.MaxValue, 0) == DispatchResult.Disconnect)
                return false;
        }

        return finishBossRoom();
    }
}
