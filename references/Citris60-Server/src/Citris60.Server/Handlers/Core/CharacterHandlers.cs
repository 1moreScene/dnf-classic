using System.Text;

namespace Citris60.Server;

/// <summary>
/// 角色选择列表、槽位移动、进入游戏选角完整同步流、返回选角、创角（含 Citris2009 自动完成新手引导）与删角处理器
/// （1:1 对应 C++ handlers/character.cpp 与 handlers/delete_character.cpp）。
/// </summary>
public sealed partial class ServerSession
{
    private const bool kTutorialEnabled = true;

    internal bool sendCharacterRoster()
    {
        List<CharacterRecord> characters = services.Characters.List(accountId);
        var inventories = new Dictionary<long, List<CharacterItem>>(characters.Count);
        foreach (CharacterRecord entry in characters)
            inventories[entry.CharacterId] = services.Characters.ListItems(entry.CharacterId);

        var reply = new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.USERINFO,
            Body = WorldAndPvpPackets.BuildCharacterRoster(characters, inventories),
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        rosterSent = TcpServer.SendAll(client, bytes);
        rosterCharacters.Clear();
        if (rosterSent)
        {
            foreach (CharacterRecord entry in characters)
                rosterCharacters.Add((entry.CharacterId, entry.Slot));
        }

        DnfLog.Info("server", $"Citris character roster account={accountId} count={characters.Count} sent={(rosterSent ? 1u : 0u)}");
        return rosterSent;
    }

    internal DispatchResult Handle_CHANGE_CHARAC_SLOT(WireFrame frame)
    {
        if (accountId <= 0 ||
            character.selectedCharacterValid ||
            character.selectResponseSent ||
            character.characterLease is not null)
        {
            return DispatchResult.Continue;
        }

        if (!rosterSent)
            return sendCharacterRoster() ? DispatchResult.Continue : DispatchResult.Disconnect;

        if ((frame.Body.Length != 8 && frame.Body.Length != 16) ||
            !ItemScriptSectionHelpers.AllZero(frame.Body.AsSpan(8)))
        {
            return sendCharacterRoster() ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        uint from = BinaryHelpers.RdU32(frame.Body.AsSpan(0, 4));
        uint to = BinaryHelpers.RdU32(frame.Body.AsSpan(4, 4));
        if (!services.Characters.MoveCharacter(accountId, rosterCharacters, from, to))
            return sendCharacterRoster() ? DispatchResult.Continue : DispatchResult.Disconnect;

        // 客户端本地移动槽位，A66 无命令确认回包，服务端立即更新内存索引映射。
        DnfLog.Info("server", $"Citris character order saved account={accountId} from={from} to={to}");
        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_SELECT_CHARACTER(WireFrame frame)
    {
        DispatchResult Reject(byte error)
        {
            var errReply = new WireFrame
            {
                Type = 1,
                ProtocolId = frame.ProtocolId,
                Body = [0, error],
            };
            byte[] errBytes = new WireCodec(services.Config.Mode).EncodeServer(errReply);
            bool errSent = TcpServer.SendAll(client, errBytes);
            DnfLog.Info("server", $"Citris select-character rejected account={accountId} error={error} ok={(errSent ? 1u : 0u)}");
            return errSent ? DispatchResult.Continue : DispatchResult.Disconnect;
        }

        if (character.selectResponseSent)
            return Reject(19);

        if (accountId <= 0 ||
            (frame.Body.Length != 1 && frame.Body.Length != 16) ||
            !ItemScriptSectionHelpers.AllZero(frame.Body.AsSpan(1)))
        {
            return Reject(21);
        }

        if (!rosterSent && !sendCharacterRoster())
            return DispatchResult.Disconnect;

        byte index = frame.Body[0];
        if (index >= rosterCharacters.Count)
            return Reject(21);

        (long expectedId, ushort slot) = rosterCharacters[index];
        long nowSec = UnixNow();
        long currentDay = ExperienceAndFatigueRules.CurrentGameDay();
        if (!services.Characters.RefreshAccountDailyFatigue(accountId, currentDay) ||
            !services.Characters.ReconcileBlackDiamond(accountId, nowSec))
        {
            return DispatchResult.Disconnect;
        }

        var premiums = new List<PremiumState>();
        if (!services.Characters.LoadPremiums(accountId, premiums))
            return DispatchResult.Disconnect;

        if (!services.Characters.Get(accountId, slot, out CharacterRecord candidate) ||
            candidate.CharacterId != expectedId)
        {
            DnfLog.Info("database", $"select-character ignored: account={accountId} slot={slot}");
            return Reject(21);
        }

        if (character.characterLease is null || !character.characterLease.IsActive)
        {
            character.characterLease?.Dispose();
            character.characterLease = services.AcquireCharacterLease(candidate.CharacterId);
            if (character.characterLease is null)
                return Reject(19);
        }

        if (character.characterLease.CharacterId != candidate.CharacterId)
            return Reject(19);

        if (!services.Characters.Get(accountId, slot, out candidate) ||
            candidate.CharacterId != character.characterLease.CharacterId)
        {
            character.characterLease.Dispose();
            character.characterLease = null;
            return Reject(21);
        }

        if (!services.Characters.ReconcilePremiumSkills(accountId, candidate.CharacterId, nowSec))
            return DispatchResult.Disconnect;

        var expiredItems = new List<CharacterItem>();
        if (!services.Characters.ExpireItems(accountId, candidate.CharacterId, expiredItems))
            return DispatchResult.Disconnect;

        var staleTowerItems = new List<CharacterItem>();
        if (!services.Characters.RemoveTowerItems(candidate.CharacterId, staleTowerItems))
            return DispatchResult.Disconnect;

        if (!reconcileEquipment(candidate.CharacterId))
            return DispatchResult.Disconnect;

        character.premiums = premiums;
        character.selectedCharacter = candidate;

        if (!services.Characters.AddExperience(
                character.selectedCharacter.CharacterId,
                0,
                out _,
                services.ExperienceThresholds,
                out _) ||
            !services.Characters.Get(accountId, slot, out CharacterRecord reconciled))
        {
            DnfLog.Err("database", "select-character experience reconciliation failed");
            character.characterLease.Dispose();
            character.characterLease = null;
            return DispatchResult.Disconnect;
        }
        character.selectedCharacter = reconciled;

        var codec = new WireCodec(services.Config.Mode);
        character.selectResponseSent = true;
        character.selectedCharacterValid = true;
        if (!recoverStamina(true, true, false))
            return DispatchResult.Disconnect;

        character.townEntryInitialized = false;
        character.blackDiamondAnnounced = false;
        character.moduleDungeonRequestPending = false;
        character.moduleDungeonSelectPending = false;

        character.selectedCharacter.CompletedModules =
            services.Characters.ListCompletedModules(character.selectedCharacter.CharacterId);

        // 非引导前端（Hf2009）直接跳过新手副本；若支持引导的前端上次中途断线（已落库 module 30 但未完成 31），
        // 客户端二次选角会按已完成处理直接进城，此处同步补齐 tutorial_completed=1 防止双端状态分叉。
        if (!character.selectedCharacter.TutorialCompleted &&
            (!_frontend.SupportsBootstrapTutorial || character.selectedCharacter.CompletedModules.Contains(30)))
        {
            if (services.Characters.CompleteCitrisBootstrapTutorial(character.selectedCharacter.CharacterId))
            {
                character.selectedCharacter.TutorialCompleted = true;
                if (!character.selectedCharacter.CompletedModules.Contains(30))
                    character.selectedCharacter.CompletedModules.Add(30);
            }
        }

        character.tutorialActive = _frontend.SupportsBootstrapTutorial &&
                                   kTutorialEnabled &&
                                   services.TutorialDungeon.Valid &&
                                   !character.selectedCharacter.TutorialCompleted;

        DnfLog.Info(
            "server",
            $"Citris tutorial state completed={(character.selectedCharacter.TutorialCompleted ? 1u : 0u)} " +
            $"active={(character.tutorialActive ? 1u : 0u)} slot={slot}");

        character.actorConnection = services.Town.Acquire();
        if (character.actorConnection is null)
            return DispatchResult.Disconnect;

        character.selectedActorId = character.actorConnection.ActorId;
        character.dungeon.World().nextDungeonObjectId = Math.Max(
            DungeonWorldState.MinRuntimeObjectId,
            unchecked((ushort)(character.selectedActorId + 1)));

        if (!services.Characters.LoadAccountCurrency(accountId, out uint cera))
            return DispatchResult.Disconnect;

        List<ushort> completedQuests = services.Characters.CompletedQuests(character.selectedCharacter.CharacterId);
        var completedBlocks = QuestRules.BuildQuestCompletionBlocks(completedQuests, services.QuestCompletionMap);

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.SELECT_CHARACTER,
            Body = RequestPackets.BuildSelectCharacterOk(
                character.selectedCharacter,
                character.selectedActorId,
                cera,
                character.premiums.Select(static p => (p.Kind, p.ExpiresAt)),
                completedBlocks),
        };

        DnfLog.Info(
            "server",
            $"Citris completed quests synchronized character={character.selectedCharacter.CharacterId} " +
            $"quests={completedQuests.Count} blocks={completedBlocks.Count}");

        byte[] bytes = codec.EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);
        DnfLog.Info("server", $"Citris select-character response sent ok={(sent ? 1u : 0u)} body={reply.Body.Length} tx={ChannelCodec.HexPrefix(bytes, 128)}");

        if (sent)
        {
            // 官方 A5 抓包顺序：选角响应后先下发背包通知 13，再下发当前角色外观与详情通知 2。
            if (!syncCreatureInventory())
                return DispatchResult.Disconnect;

            List<CharacterItem> allItems = services.Characters.ListItems(character.selectedCharacter.CharacterId);
            if (!services.RepairInventorySlots(character.selectedCharacter.CharacterId, allItems))
                DnfLog.Err("server", "Citris inventory slot repair failed; original records retained");

            if (!services.Characters.LoadCargoCapacity(accountId, character.selectedCharacter.CharacterId, out ushort cargoCapacity))
                return DispatchResult.Disconnect;

            ReadOnlySpan<byte> spaces = [0, 1, 2, 7];
            foreach (byte space in spaces)
            {
                var bagItems = new List<CharacterItem>();
                if (space == 0)
                    bagItems.AddRange(InventoryPackets.CharacterCurrencyItems(character.selectedCharacter));

                foreach (CharacterItem item in allItems)
                {
                    if (item.Space == space)
                        bagItems.Add(item);
                }

                var inv = new WireFrame
                {
                    Type = 0,
                    ProtocolId = (ushort)ServerNotification.ITEM_LIST,
                    Body = InventoryPackets.BuildInventorySync(space, bagItems, cargoCapacity),
                };
                byte[] invBytes = codec.EncodeServer(inv);
                bool invSent = TcpServer.SendAll(client, invBytes);
                DnfLog.Info(
                    "server",
                    $"Citris inventory sync section={(uint)space} count={bagItems.Count} body={inv.Body.Length} ok={(invSent ? 1u : 0u)}");
                if (!invSent)
                    return DispatchResult.Disconnect;
            }
            character.syncedCargoCapacity = cargoCapacity;

            List<CharacterItem> equippedSnapshot = services.Characters.ListItems(character.selectedCharacter.CharacterId);
            var current = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.USERINFO,
                Body = WorldAndPvpPackets.BuildCurrentCharacterInfo(
                    character.selectedCharacter,
                    character.selectedActorId,
                    equippedSnapshot,
                    services.ChannelServerGroup),
            };
            byte[] currentBytes = codec.EncodeServer(current);
            bool currentSent = TcpServer.SendAll(client, currentBytes);
            DnfLog.Info("server", $"Citris current-character info sent ok={(currentSent ? 1u : 0u)} body={current.Body.Length} tx={ChannelCodec.HexPrefix(currentBytes, 128)}");

            if (currentSent)
            {
                var details = new WireFrame
                {
                    Type = 0,
                    ProtocolId = (ushort)ServerNotification.USERINFO,
                    Body = WorldAndPvpPackets.BuildCharacterDetails(
                        character.selectedCharacter,
                        character.selectedActorId,
                        services.Characters.ListItems(character.selectedCharacter.CharacterId)),
                };
                byte[] detailsBytes = codec.EncodeServer(details);
                bool detailsSent = TcpServer.SendAll(client, detailsBytes);
                DnfLog.Info("server", $"Citris character details sent ok={(detailsSent ? 1u : 0u)} body={details.Body.Length} tx={ChannelCodec.HexPrefix(detailsBytes, 160)}");

                if (detailsSent)
                {
                    var skills = new WireFrame
                    {
                        Type = 0,
                        ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_19,
                        Body = WorldAndPvpPackets.BuildSkillInfo(character.selectedCharacter),
                    };
                    byte[] skillBytes = codec.EncodeServer(skills);
                    bool skillsSent = TcpServer.SendAll(client, skillBytes);
                    DnfLog.Info(
                        "server",
                        $"Citris skill info sent ok={(skillsSent ? 1u : 0u)} count={character.selectedCharacter.Skills.Count} body={skills.Body.Length}");

                    if (!syncExpertJob() || !syncTimedItems() || !syncItemLocks(true))
                        return DispatchResult.Disconnect;

                    List<(ushort DungeonId, byte MaxDifficulty)> unlocked = services.Characters.DungeonPermissions(accountId);
                    var permissions = new WireFrame
                    {
                        Type = 0,
                        ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_5,
                        Body = DungeonAndTowerPackets.BuildDungeonPermissions(unlocked),
                    };
                    byte[] permissionBytes = codec.EncodeServer(permissions);
                    if (!TcpServer.SendAll(client, permissionBytes))
                        return DispatchResult.Disconnect;

                    DnfLog.Info(
                        "server",
                        $"Citris dungeon permissions loaded account={accountId} character={character.selectedCharacter.CharacterId} count={unlocked.Count}");

                    List<ushort> available = availableQuests();
                    var quests = new WireFrame
                    {
                        Type = 0,
                        ProtocolId = (ushort)ServerNotification.ACCEPTABLE_QUEST_LIST,
                        Body = WorldAndPvpPackets.BuildAcceptableQuests(character.selectedCharacter.Level, available),
                    };
                    DnfLog.Info(
                        "server",
                        $"Citris acceptable quest wire character={character.selectedCharacter.CharacterId} count={available.Count} " +
                        $"has1701={(available.Contains(1701) ? 1u : 0u)} body={quests.Body.Length}");

                    byte[] questBytes = codec.EncodeServer(quests);
                    bool questsSent = TcpServer.SendAll(client, questBytes);
                    DnfLog.Info(
                        "server",
                        $"Citris acceptable quests sent ok={(questsSent ? 1u : 0u)} count={available.Count} active={character.selectedCharacter.Quests.Count}");

                    if (questsSent && _frontend.Profile == FrontendProfile.Citris2009 && character.tutorialActive)
                    {
                        // Citris 2009 客户端在 module 30 未完成时不会在选角后进入城镇或发送 SET_USER_POSITION，
                        // 必须由服务端在选角初始化末主动推送 Notification 136，触发客户端自动发起新手副本 10000。
                        var bootstrap = new WireFrame
                        {
                            Type = 0,
                            ProtocolId = (ushort)ServerNotification.CITRIS_NOTIFICATION_136,
                            Body = [(byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0', (byte)'0'],
                        };
                        byte[] bootstrapBytes = codec.EncodeServer(bootstrap);
                        bool bootstrapSent = TcpServer.SendAll(client, bootstrapBytes);
                        if (!bootstrapSent)
                            return DispatchResult.Disconnect;

                        character.townEntryInitialized = true;
                        character.moduleDungeonRequestPending = true;
                        character.moduleDungeonSelectPending = false;
                        DnfLog.Info(
                            "server",
                            $"Citris tutorial bootstrap notification 136 sent on select-character ok=1 actor={character.selectedActorId}");
                    }
                }
            }
        }

        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_RETURN_SELECT_CHARACTER(WireFrame frame)
    {
        _ = frame;
        if (character.selectedCharacterValid &&
            (!services.Mentors.Settle(services, character.selectedCharacter.CharacterId) ||
             !services.Mentors.Presence(services, character.actorConnection, false)))
        {
            return DispatchResult.Disconnect;
        }

        if (character.mentorOnlineAnnounced)
        {
            if (!GuildPresence.NotifyGuildPresence(services, character.actorConnection, false))
                return DispatchResult.Disconnect;
            character.mentorOnlineAnnounced = false;
        }

        if (character.tutorialActive && character.selectedCharacterValid)
        {
            services.Characters.CompleteCitrisBootstrapTutorial(character.selectedCharacter.CharacterId);
            character.tutorialActive = false;
        }

        services.Enchants.Cancel(services, character.actorConnection);
        if (!finishVillageSiege(false) || !finishStamina() || !clearTowerItems(false))
            return DispatchResult.Disconnect;

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.RETURN_SELECT_CHARACTER,
            Body = WorldAndPvpPackets.BuildReturnCharacterOk(),
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        bool sent = TcpServer.SendAll(client, bytes);
        DnfLog.Info("server", $"Citris return-character success sent ok={(sent ? 1u : 0u)}");

        rosterSent = false;
        rosterCharacters.Clear();
        services.Pvp.Leave(services, character.actorConnection, false);
        services.Parties.Leave(services.Town, character.actorConnection);
        services.Town.Leave(character.actorConnection, forgetCharacter: true);
        character.actorConnection?.MarkClosed();
        leavePartyRun();
        character.characterLease?.Dispose();
        character = new CharacterSessionState();

        nextSiegeSync = 0;
        siegeAreaKey = uint.MaxValue;
        siegeWindowWins = uint.MaxValue;
        siegeRevengeEntries = uint.MaxValue;
        siegeAnnounced = false;
        siegeSnapshot = [];
        mailCharacter = 0;
        nextMailPoll = 0;
        mailPending = ushort.MaxValue;
        loadedMail.Clear();

        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_CREATE_CHARACTER(WireFrame frame)
    {
        if (frame.Body.Length < 8)
            return DispatchResult.Continue;

        byte job = frame.Body[0];
        uint nameLength = BinaryHelpers.RdU32(frame.Body.AsSpan(1, 4));
        if (nameLength == 0 || nameLength > 29 || frame.Body.Length < 5 + (int)nameLength)
            return DispatchResult.Continue;

        ReadOnlySpan<byte> rawName = frame.Body.AsSpan(5, (int)nameLength);
        var created = new CharacterRecord();
        bool giftReady = ItemRewardGrantRules.MakeItemRewardGrant(services, 2680698, 1, out QuestItemGrant eventGift);

        CreateCharacterResult result;
        if (!services.InitialStats.TryGetValue(job, out CharacterStats? initialStats))
        {
            result = CreateCharacterResult.Invalid;
        }
        else
        {
            IReadOnlyList<CharacterSkill> initialSkills = services.InitialSkills.TryGetValue(job, out List<CharacterSkill>? foundSkills)
                ? foundSkills
                : [];

            result = services.Characters.Create(
                accountId,
                job,
                rawName,
                initialStats,
                initialSkills,
                created,
                giftReady ? eventGift : null);
        }

        ClientText.DecodeClientText(rawName, out string logName);
        DnfLog.Info("database", $"create-character account={accountId} job={job} name={logName} result={(uint)result}");

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.CREATE_CHARACTER,
            Body = WorldAndPvpPackets.BuildCreateCharacterResult(result),
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        TcpServer.SendAll(client, bytes);

        if (result == CreateCharacterResult.Ok)
        {
            if (!_frontend.SupportsBootstrapTutorial || !services.TutorialDungeon.Valid)
                services.Characters.CompleteCitrisBootstrapTutorial(created.CharacterId);

            if (!sendCharacterRoster())
                return DispatchResult.Disconnect;
        }

        return DispatchResult.Continue;
    }

    internal DispatchResult Handle_DELETE_CHARACTER(WireFrame frame)
    {
        byte error = 21;
        if (accountId <= 0 || character.selectedCharacterValid || !rosterSent)
        {
            error = 19;
        }
        else if (frame.Body.Length >= 6)
        {
            byte index = frame.Body[0];
            uint length = BinaryHelpers.RdU32(frame.Body.AsSpan(1, 4));
            int size = 5 + (int)length;
            if (index < rosterCharacters.Count &&
                length > 0 &&
                length <= 29 &&
                frame.Body.Length >= size &&
                (frame.Body.Length == size || frame.Body.Length == ((size + 15) & ~15)) &&
                ItemScriptSectionHelpers.AllZero(frame.Body.AsSpan(size)))
            {
                ReadOnlySpan<byte> rawName = frame.Body.AsSpan(5, (int)length);
                if (rawName.IndexOf((byte)0) < 0 &&
                    ClientText.DecodeClientText(rawName, out string decodedName) &&
                    !string.IsNullOrEmpty(decodedName))
                {
                    (long expectedId, ushort slot) = rosterCharacters[index];
                    if (services.Characters.Get(accountId, slot, out CharacterRecord candidate) &&
                        candidate.CharacterId == expectedId &&
                        string.Equals(candidate.Name, decodedName, StringComparison.Ordinal))
                    {
                        using CharacterLease? lease = services.AcquireCharacterLease(candidate.CharacterId);
                        error = lease is null
                            ? (byte)19
                            : (services.Characters.Delete(accountId, candidate.CharacterId, slot, rawName) ? (byte)0 : (byte)2);
                    }
                }
            }
        }

        var reply = new WireFrame
        {
            Type = 1,
            ProtocolId = (ushort)ClientCommand.DELETE_CHARACTER,
            Body = error != 0 ? [0, error] : [1],
        };
        byte[] bytes = new WireCodec(services.Config.Mode).EncodeServer(reply);
        if (!TcpServer.SendAll(client, bytes))
            return DispatchResult.Disconnect;

        if (error == 0 && !sendCharacterRoster())
            return DispatchResult.Disconnect;

        DnfLog.Info("server", $"Citris delete-character account={accountId} result={error}");
        return DispatchResult.Continue;
    }

    internal bool sendUpdatedStats()
    {
        var codec = new WireCodec(services.Config.Mode);
        if (character.dungeon.activeDungeonId == 0)
        {
            var identity = new WireFrame
            {
                Type = 0,
                ProtocolId = (ushort)ServerNotification.USERINFO,
                Body = WorldAndPvpPackets.BuildCurrentCharacterInfo(
                    character.selectedCharacter,
                    character.selectedActorId,
                    services.Characters.ListItems(character.selectedCharacter.CharacterId),
                    services.ChannelServerGroup),
            };
            services.Town.Refresh(character.actorConnection, identity.Body);
            byte[] packet = codec.EncodeServer(identity);
            if (!TcpServer.SendAll(client, packet))
                return false;
        }

        var details = new WireFrame
        {
            Type = 0,
            ProtocolId = (ushort)ServerNotification.USERINFO,
            Body = WorldAndPvpPackets.BuildCharacterDetails(
                character.selectedCharacter,
                character.selectedActorId,
                services.Characters.ListItems(character.selectedCharacter.CharacterId)),
        };
        byte[] bytes = codec.EncodeServer(details);
        bool sent = TcpServer.SendAll(client, bytes);
        DnfLog.Info(
            "server",
            $"Citris level-up stats id={character.selectedCharacter.CharacterId} level={character.selectedCharacter.Level} " +
            $"hp={character.selectedCharacter.Stats.MaxHp} mp={character.selectedCharacter.Stats.MaxMp} " +
            $"str={character.selectedCharacter.Stats.Strength} vit={character.selectedCharacter.Stats.Vitality} " +
            $"int={character.selectedCharacter.Stats.Intelligence} spr={character.selectedCharacter.Stats.Spirit} sent={(sent ? 1u : 0u)}");
        if (!sent)
            return false;

        details.ProtocolId = (ushort)ServerNotification.ACCEPTABLE_QUEST_LIST;
        details.Body = WorldAndPvpPackets.BuildAcceptableQuests(character.selectedCharacter.Level, availableQuests());
        byte[] questBytes = codec.EncodeServer(details);
        return TcpServer.SendAll(client, questBytes);
    }
}
