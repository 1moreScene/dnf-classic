using System.Text;

namespace Citris60.Server;

/// <summary>
/// 城镇位置移动、切图校验、黑名单列表与教学模块启动回退、副本返回城镇重置及新手引导标志处理器
/// （1:1 对应 C++ handlers/town.cpp 与 handlers/tutorial.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    internal DispatchResult Handle_SET_USER_POSITION(WireFrame frame)
    {
        if (!character.selectedCharacterValid || character.dungeon.activeDungeonId != 0 || frame.Body.Length < 7)
            return DispatchResult.Continue;

        ushort x = BinaryHelpers.RdU16(frame.Body.AsSpan(0, 2));
        ushort y = BinaryHelpers.RdU16(frame.Body.AsSpan(2, 2));
        byte direction = frame.Body[4];
        byte town = character.selectedCharacter.Town;
        byte area = character.selectedCharacter.Area;

        if (!character.areaInitialized)
        {
            if (services.Pvf is null)
                return DispatchResult.Continue;

            Dictionary<uint, string> towns = PvfScriptHelpers.ParseItemList(services.Pvf.ReadText("town/town.lst"));
            if (!towns.TryGetValue(town, out string? townPath) ||
                !PvfScriptHelpers.TownLoginArea(services.Pvf.ReadText("town/" + townPath), out area))
            {
                DnfLog.Err("server", $"Citris login town gate missing town={town}");
                return DispatchResult.Continue;
            }
        }

        if (character.selectedCharacter.Town != town ||
            character.selectedCharacter.Area != area ||
            character.selectedCharacter.X != x ||
            character.selectedCharacter.Y != y ||
            character.selectedCharacter.Direction != direction)
        {
            if (!services.Characters.UpdateArea(character.selectedCharacter.CharacterId, town, area, x, y, direction))
            {
                DnfLog.Err("server", $"Citris town position persistence failed character={character.selectedCharacter.CharacterId}");
                return DispatchResult.Continue;
            }

            character.selectedCharacter.Town = town;
            character.selectedCharacter.Area = area;
            character.selectedCharacter.X = x;
            character.selectedCharacter.Y = y;
            character.selectedCharacter.Direction = direction;
            DnfLog.Info(
                "server",
                $"Citris town position updated actor={character.selectedActorId} town={character.selectedCharacter.Town} " +
                $"area={character.selectedCharacter.Area} x={x} y={y} direction={direction}");
        }

        if (character.areaInitialized)
        {
            services.Town.Move(character.actorConnection, x, y, direction, BinaryHelpers.RdU16(frame.Body.AsSpan(5, 2)));
            return DispatchResult.Continue;
        }

        character.areaInitialized = true;
        DnfLog.Info(
            "server",
            $"Citris login town position actor={character.selectedActorId} town={character.selectedCharacter.Town} " +
            $"area={character.selectedCharacter.Area} x={x} y={y} direction={direction}");

        var codec = new WireCodec(services.Config.Mode);
        {
            var reply = new WireFrame
            {
                Type = 0,
                ProtocolId = 3,
                Body = WorldAndPvpPackets.BuildUserState(
                    character.selectedActorId,
                    character.selectedCharacter.VillageSiegeGhostUntil > UnixNow() ? (byte)5 : (byte)0),
            };
            byte[] bytes = codec.EncodeServer(reply);
            bool sent = TcpServer.SendAll(client, bytes);
            DnfLog.Info("server", $"Citris town notification 3 sent ok={(sent ? 1u : 0u)} body={reply.Body.Length}");
        }

        if (!enterTownPresence() || !syncEvents(true) || !syncAuction() || !syncNpcFavor())
            return DispatchResult.Disconnect;

        if (character.selectedCharacter.Stamina < 100 && !syncStamina(false))
            return DispatchResult.Disconnect;

        bool fatigueSent = syncFatigue();
        if (!fatigueSent)
            return DispatchResult.Disconnect;

        DnfLog.Info(
            "server",
            $"Citris fatigue sent ok={(fatigueSent ? 1u : 0u)} current={character.selectedCharacter.Fatigue} " +
            $"max={character.selectedCharacter.MaxFatigue} used={character.selectedCharacter.UsedFatigue} " +
            $"buff={character.selectedCharacter.FatigueBuff}");

        if (fatigueSent && !character.townEntryInitialized && character.selectedCharacterValid)
        {
            // Notification 30 用于提交副本房间；城镇首次入场仅需模块启动包 136。
            var bootstrap = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_136,
                Body = [(byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0'],
            };
            byte[] bootstrapBytes = codec.EncodeServer(bootstrap);
            bool bootstrapSent = TcpServer.SendAll(client, bootstrapBytes);
            character.townEntryInitialized = bootstrapSent;
            List<byte> modules = character.selectedCharacter.CompletedModules;
            character.moduleDungeonRequestPending = _frontend.SupportsBootstrapTutorial &&
                                                    bootstrapSent &&
                                                    !modules.Contains(30);
            DnfLog.Info("server", $"Citris per-character town init: bootstrap={(bootstrapSent ? 1u : 0u)} actor={character.selectedActorId}");
            if (!bootstrapSent)
                return DispatchResult.Disconnect;
        }

        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_SET_USER_AREA(WireFrame frame)
    {
        if (!character.selectedCharacterValid || character.dungeon.activeDungeonId != 0 || frame.Body.Length < 7)
            return DispatchResult.Continue;

        // 对齐 A66 DisPatcher_SetArea::check_error：开启分解机摆摊期间禁止切图，回复错误 191。
        if (character.disjointShop.Open)
        {
            var denied = new WireFrame
            {
                Type = 1,
                ProtocolId = (ushort)ClientCommand.SET_USER_AREA,
                Body = [0, 191],
            };
            byte[] deniedBytes = new WireCodec(services.Config.Mode).EncodeServer(denied);
            bool deniedSent = TcpServer.SendAll(client, deniedBytes);
            DnfLog.Warn("server", $"Citris area change rejected: disjoint shop open actor={character.selectedActorId} sent={(deniedSent ? 1u : 0u)}");
            return deniedSent ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        byte town = frame.Body[0];
        byte area = frame.Body[1];
        ushort x = BinaryHelpers.RdU16(frame.Body.AsSpan(2, 2));
        ushort y = BinaryHelpers.RdU16(frame.Body.AsSpan(4, 2));
        byte direction = frame.Body[6];
        DnfLog.Info(
            "server",
            $"Citris area change request actor={character.selectedActorId} town={town} area={area} x={x} y={y} direction={direction}");

        Dictionary<uint, string> towns = services.Pvf is not null
            ? PvfScriptHelpers.ParseItemList(services.Pvf.ReadText("town/town.lst"))
            : [];

        if (!towns.ContainsKey(town))
        {
            var denied = new WireFrame
            {
                Type = 1,
                ProtocolId = (ushort)ClientCommand.SET_USER_AREA,
                Body = [0, 1],
            };
            byte[] deniedBytes = new WireCodec(services.Config.Mode).EncodeServer(denied);
            bool deniedSent = TcpServer.SendAll(client, deniedBytes);
            DnfLog.Warn("server", $"Citris area change rejected: unknown town={town} actor={character.selectedActorId} sent={(deniedSent ? 1u : 0u)}");
            return deniedSent ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.SET_USER_AREA,
            Body = [0, 0],
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);
        if (!sent)
            return DispatchResult.Continue;

        if (services.Characters.UpdateArea(character.selectedCharacter.CharacterId, town, area, x, y, direction))
        {
            character.selectedCharacter.Town = town;
            character.selectedCharacter.Area = area;
            character.selectedCharacter.X = x;
            character.selectedCharacter.Y = y;
            character.selectedCharacter.Direction = direction;
        }
        else
        {
            return DispatchResult.Disconnect;
        }

        bool notified = enterTownPresence(false);
        DnfLog.Info(
            "server",
            $"Citris area change success notifications={(notified ? 1u : 0u)} " +
            $"persisted={(character.selectedCharacter.Town == town && character.selectedCharacter.Area == area ? 1u : 0u)}");

        return notified ? DispatchResult.Continue : DispatchResult.Disconnect;
    }

    internal DispatchResult Handle_REQUEST_BLACKLIST(WireFrame frame)
    {
        var rows = new List<BlacklistEntry>();
        bool loaded = accountId > 0 &&
                      character.selectedCharacterValid &&
                      frame.Body.Length == 0 &&
                      services.Characters.ListBlacklist(accountId, rows);

        var list = new ByteBuffer();
        list.U8(loaded ? (byte)1 : (byte)0);
        if (loaded)
        {
            list.U8((byte)rows.Count);
            foreach (BlacklistEntry row in rows)
            {
                byte[] nameBytes = SocialSessionHelpers.EncodeWireBytes(row.Name, 30);
                list.WireString(nameBytes);
                DateTime localDate = DateTimeOffset.FromUnixTimeSeconds(row.CreatedAt).LocalDateTime;
                list.U8(unchecked((byte)(localDate.Year - 1900)));
                list.U8(unchecked((byte)(localDate.Month - 1)));
                list.U8((byte)localDate.Day);
            }
        }
        else
        {
            list.U8(19);
        }

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.REQUEST_BLACKLIST,
            Body = list.Raw(),
        };
        var codec = new WireCodec(services.Config.Mode);
        byte[] bytes = codec.EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);
        DnfLog.Info("server", $"Citris command 130 response sent ok={(sent ? 1u : 0u)} body={reply.Body.Length}");

        if (sent && character.selectedCharacterValid && !character.townEntryInitialized && character.areaInitialized)
        {
            // 城镇模块引导兜底：此处严禁发送副本 FINISH_LOADING。
            var bootstrap = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_136,
                Body = [(byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0'],
            };
            byte[] bootstrapBytes = codec.EncodeServer(bootstrap);
            bool bootstrapSent = TcpServer.SendAll(client, bootstrapBytes);
            character.townEntryInitialized = bootstrapSent;
            bool module30Completed = character.selectedCharacter.CompletedModules.Contains(30);

            // Citris 440493 在 module 30 已完成时跳过自动 command 15。
            character.moduleDungeonRequestPending = _frontend.SupportsBootstrapTutorial &&
                                                    bootstrapSent &&
                                                    !module30Completed;
            character.moduleDungeonSelectPending = false;
            DnfLog.Info(
                "server",
                $"Citris module bootstrap notification 136 sent ok={(bootstrapSent ? 1u : 0u)} body={bootstrap.Body.Length} " +
                $"module30={(module30Completed ? 1u : 0u)} auto15_pending={(character.moduleDungeonRequestPending ? 1u : 0u)}");
        }

        return DispatchResult.Continue;
    }

    internal bool returnToTown()
    {
        if (!character.selectedCharacterValid)
            return false;
        if (!finishVillageSiege())
            return false;
        if (!finishStamina() || !clearTowerItems(true))
            return false;

        bool firstTownEntry = !character.areaInitialized;
        TutorialDungeonDefinition tutorial = services.TutorialDungeon;
        if (tutorial.Valid && character.dungeon.activeDungeonId == tutorial.DungeonId)
        {
            if (!services.Characters.CompleteTutorial(character.selectedCharacter.CharacterId))
                return false;

            character.selectedCharacter.TutorialCompleted = true;
            List<byte> modules = character.selectedCharacter.CompletedModules;
            if (!modules.Contains(30))
                modules.Add(30);
            if (!modules.Contains(31))
                modules.Add(31);
            DnfLog.Info("server", $"Citris tutorial return persisted character={character.selectedCharacter.CharacterId} modules=30,31");
        }

        character.tutorialActive = false;
        character.dungeon.retryDungeonId = 0;
        character.dungeon.retrySelectionOpened = false;

        if (character.dungeon.partyRun is not null &&
            !character.dungeon.partyReturnTogether &&
            services.Parties.Count(character.selectedActorId) > 1)
        {
            services.Parties.Leave(services.Town, character.actorConnection);
            character.party = services.Parties.Get(character.selectedActorId);
        }

        leavePartyRun();

        DungeonWorldState world = character.dungeon.World();
        world.Altar = null;
        character.dungeon.partyReturnTogether = false;
        character.dungeon.activeDungeonId = 0;
        character.dungeon.towerFloor = 0;
        character.dungeon.towerCube = false;
        character.dungeon.towerConsumablesOnly = false;
        world.towerStageState = 0;
        world.towerFloorStartMs = 0;
        world.towerSettlementDeadline = 0;
        world.towerSettlementFailed = false;
        character.dungeon.towerReward = new TowerRewardState();
        character.dungeon.characterDead = false;
        character.dungeon.deathReturnDeadline = 0;
        character.dungeon.dungeonLoadingPending = false;
        character.moduleDungeonRequestPending = false;
        character.moduleDungeonSelectPending = false;
        character.dungeon.dungeonFatigueCharged = false;
        character.areaInitialized = true;

        world.roomLiveUids.Clear();
        world.roomMaps.Clear();
        world.roomSeeds.Clear();
        world.monsterRoom.Clear();
        world.groundGold.Clear();
        world.groundItems.Clear();
        world.runtimeToTemplate.Clear();
        world.runtimeToLevel.Clear();
        world.runtimeToKind.Clear();
        world.runtimeDropCounts.Clear();
        world.conditionalMonsters.Clear();
        world.hellMonsters.Clear();
        world.hellGroups.Clear();
        world.HellActive = false;
        world.HellProgress = null;
        world.bossHunt.Clear();
        world.questRoom = default;
        world.dummyRoute.Clear();
        world.dummyPosition = 0;
        world.reloadRooms.Clear();
        world.dummyBosses.Clear();

        character.dungeon.activeExperienceWeight = 0;
        character.dungeon.activeBasisLevel = 0;
        world.dungeonKillCount = 0;
        Array.Clear(world.dungeonKillsByKind);
        world.championMarks = 0;
        character.dungeon.clearCards = new ClearCards();
        character.dungeon.clearExperienceAwarded = false;
        character.dungeon.clearQuestScore = -1;
        character.dungeon.lockedStyleScore = -1;
        character.dungeon.lockedTechnicScore = -1;
        character.dungeon.rewardedClearQuests.Clear();
        world.bossChecks.Clear();
        world.bossClearDeadline = 0;
        world.dungeonClearSent = false;
        character.dungeon.playResultSent = false;
        world.roomPlayStarted = 0;
        world.dungeonPlayMs = 0;
        world.currentRoomKey = 0;

        var codec = new WireCodec(services.Config.Mode);
        ushort x = character.selectedCharacter.X;
        ushort y = character.selectedCharacter.Y;

        // A66 out_from_dungeon 在下发状态 0 之前插入区域包（23/24）。
        // Citris notification 24 加载场景并恢复摄像机目标；不重发 notification 9 避免重弹等级差弹窗。
        if (!enterTownPresence(firstTownEntry))
            return false;

        var stateReply = new WireFrame
        {
            Type = 0,
            ProtocolId = 3,
            Body = WorldAndPvpPackets.BuildUserState(
                character.selectedActorId,
                character.selectedCharacter.VillageSiegeGhostUntil > UnixNow() ? (byte)5 : (byte)0),
        };
        byte[] stateBytes = codec.EncodeServer(stateReply);
        if (!TcpServer.SendAll(client, stateBytes))
            return false;

        if (!syncEvents(true) || !syncFatigue())
            return false;

        if (firstTownEntry && (!syncAuction() || !syncNpcFavor()))
            return false;

        if ((character.selectedCharacter.Stamina < 100 || character.dungeon.weaknessApplied) &&
            !syncStamina(character.dungeon.weaknessApplied))
        {
            return false;
        }
        character.dungeon.weaknessApplied = false;

        DnfLog.Info(
            "server",
            $"Citris returned to town actor={character.selectedActorId} town={character.selectedCharacter.Town} " +
            $"area={character.selectedCharacter.Area} x={x} y={y}");
        return true;
    }

    internal DispatchResult Handle_CHANGE_TUTORIAL_FLAG(WireFrame frame)
    {
        byte[] raw = frame.Body;
        if (!character.selectedCharacterValid ||
            character.characterLease is null ||
            !character.characterLease.IsActive ||
            character.characterLease.CharacterId != character.selectedCharacter.CharacterId ||
            (raw.Length != 5 && raw.Length != 16) ||
            !ItemScriptSectionHelpers.AllZero(raw.AsSpan(5)))
        {
            return DispatchResult.Continue;
        }

        uint module = BinaryHelpers.RdU32(raw.AsSpan(0, 4));
        byte requestReward = raw[4];
        if (module >= 66 || requestReward > 1)
            return DispatchResult.Continue;

        uint gold = 0;
        bool rewardConfigured = false;
        var grants = new List<QuestItemGrant>();

        if (requestReward != 0)
        {
            foreach (TutorialRewardEntry reward in services.TutorialRewards)
            {
                if (reward.TutorialIndex != module)
                    continue;

                rewardConfigured = true;
                if (reward.Count == 0 || reward.Count > int.MaxValue)
                    return DispatchResult.Disconnect;

                if (reward.ItemId == 0)
                {
                    if (reward.Count > (uint)int.MaxValue - gold)
                        return DispatchResult.Disconnect;
                    gold += reward.Count;
                }
                else if (!services.StackableList.ContainsKey(reward.ItemId) &&
                         !services.EquipmentList.ContainsKey(reward.ItemId))
                {
                    DnfLog.Warn("server", $"Citris tutorial reward missing from PVF item lists module={module} item={reward.ItemId}");
                }
                else if (!ItemRewardGrantRules.AppendItemRewardGrants(services, reward.ItemId, reward.Count, grants))
                {
                    DnfLog.Err("server", $"Citris tutorial reward configuration invalid module={module} item={reward.ItemId}");
                    return DispatchResult.Disconnect;
                }
            }
        }

        var trade = new AccountTrade
        {
            AccountId = accountId,
            TutorialModule = (int)module,
        };
        var delivered = new List<CharacterItem>();
        var consumed = new List<CharacterItem>();
        StoreItemResult result = services.Characters.TradeItems(
            character.selectedCharacter.CharacterId,
            [],
            [],
            [],
            0,
            gold,
            grants,
            delivered,
            consumed,
            out uint balance,
            trade);

        if (result != StoreItemResult.Ok)
        {
            DnfLog.Err("server", $"Citris tutorial reward commit failed character={character.selectedCharacter.CharacterId} module={module} result={(uint)result}");
            return DispatchResult.Disconnect;
        }

        List<byte> completed = character.selectedCharacter.CompletedModules;
        if (!completed.Contains((byte)module))
            completed.Add((byte)module);
        if (module == 31 && !completed.Contains(30))
            completed.Add(30);
        character.selectedCharacter.Gold = balance;

        if (!trade.TutorialAlreadyCompleted && rewardConfigured)
        {
            var body = new ByteBuffer(2 + (delivered.Count + (gold != 0 ? 1 : 0)) * 10);
            body.U8(1);
            body.U8((byte)(delivered.Count + (gold != 0 ? 1 : 0)));
            if (gold != 0)
            {
                body.U16(0);
                body.U32(0);
                body.U32(gold);
            }
            foreach (CharacterItem item in delivered)
            {
                body.U16((ushort)item.SlotIndex);
                body.U32(item.ItemKey);
                body.U32(item.ItemCount);
            }

            var reply = new WireFrame
            {
                Type = 1,
                ProtocolId = (ushort)ClientCommand.CHANGE_TUTORIAL_FLAG,
                Body = body.Raw(),
            };
            byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
            if (!TcpServer.SendAll(client, bytes))
                return DispatchResult.Disconnect;
        }
        else if (requestReward != 0)
        {
            var reply = new WireFrame
            {
                Type = 1,
                ProtocolId = (ushort)ClientCommand.CHANGE_TUTORIAL_FLAG,
                Body = [1, 0],
            };
            byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
            if (!TcpServer.SendAll(client, bytes))
                return DispatchResult.Disconnect;
        }

        DnfLog.Info(
            "database",
            $"Citris tutorial module character={character.selectedCharacter.CharacterId} module={module} " +
            $"rewardRequest={requestReward} duplicate={(trade.TutorialAlreadyCompleted ? 1u : 0u)} " +
            $"gold={(trade.TutorialAlreadyCompleted ? 0u : gold)} items={delivered.Count} persisted=1");

        if (module == 31)
        {
            character.selectedCharacter.TutorialCompleted = true;
            TutorialDungeonDefinition tutorial = services.TutorialDungeon;
            bool returnFromTutorial = character.tutorialActive &&
                                      tutorial.Valid &&
                                      character.dungeon.activeDungeonId == tutorial.DungeonId;
            if (returnFromTutorial && !returnToTown())
                return DispatchResult.Disconnect;

            character.tutorialActive = false;
            DnfLog.Info(
                "server",
                $"Citris tutorial finished character={character.selectedCharacter.CharacterId} " +
                $"returned={(returnFromTutorial ? 1u : 0u)} dungeon={character.dungeon.activeDungeonId}");
        }

        return DispatchResult.Continue;
    }
}
