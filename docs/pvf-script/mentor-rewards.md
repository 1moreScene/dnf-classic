# 师徒经验和贡献返还

## 版本与证据

本地 Citris 60，表中为 SHA-256。地址均为该客户端的十六进制虚拟地址。结算规则和调用范围依据本机参考服源码，客户端指令只能验证收包、格式和显示算法。

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60/Script.pvf，版本 50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| dnf-client/Script.pvf，版本 50325 | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| Citris60-Server-src-20261206.zip | `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d` |

以下源码路径相对于参考服 `src/Citris60.Server`。项目读取 [member_exp.tbl](../../config/member_exp.tbl)、[member_cnt_config.tbl](../../config/member_cnt_config.tbl) 和 [member_reward_config.etc](../../config/member_reward_config.etc)。`SocialAndGuildRules.MentorExperienceLevel` 以严格大于作为晋级条件，亲密经验为 0、3 时均为 1 级，4 时为 2 级，满值 880 为 10 级。师父 18～19 级可收 5 人，20～29 级 8 人，30 级起 10 人。两份 PVF 的 `etc/serverparameter.etc` 均没有 `[member bonus fatigue limit]`，依 `Services/GameServices.cs` 312～346 行取外部表的角色 10、账号 30。

## 徒弟经验

`Session/Social/MentorRegistry.cs` 363～413 行和 `Data/Social/CharacterStore.Mentor.cs` 307～378 行依当前角色查直接师父，需师父在线并与关系中的角色号相符。同队、同频道均非条件。师徒两人各自的角色经验与关系亲密经验独立。项目 [mentor/rewards.rs](../../crates/server/src/mentor/rewards.rs) 在当前发奖事务内核实关系，使用跨频道的在线角色目录。师父未上线、已离线或关系已断绝时不提供经验。

| 参考服调用 | 取值和分项 |
| --- | --- |
| `Handlers/Dungeon/MonsterExperienceHandler.cs` 62～144 行 | 个人基数为经过人数倍率、等级差和按人数分配后的击杀经验，已包含组队增量。以 64 位乘亲密等级后除以 100 取整，允许为零。公会技能和其他加成不参与。37 的偏移 5、9 依次为组队、师徒。 |
| `Handlers/Dungeon/SettlementHandler.cs` 421～507、597～605 行 | `reward.Total` 非零时以 `reward.Base` 乘亲密等级再除以 100，亲密等级非零时至少一点。评级、频道、装扮、宠物、活动和公会技能等不参与计算。37 只同步累计，35 单列师徒。 |

[普通地下城](../../crates/server/src/dungeon/play.rs)在每位成员完成公会技能计算后加入这一份加成，溢出使本次事务失败。任务、控制台、GM、转职和其他非战斗来源仍走原有入口。参考服的 COF 减益、资格、累计和豁免全部排除，业务路径不查询、不创建、不更新相关记录。项目的等级差衰减和深渊队伍等级差限制独立存在。

`Data/Character/CharacterStore.Experience.cs` 第 128 行调用 `Rules/World/ExperienceAndFatigueRules.cs` 126～139 行的 `CappedExperienceGain`，限制累计至 211790101，击杀 37 的分项保留封顶前计算值。已满级不加经验，通关保留项目既有的评分明细，师徒加成为零。经验和升级统一进入 [experience.rs](../../crates/server/src/experience.rs)，按项目规则仅达到新等级后发放该等级完整 SP，不预发，满 60 级共 3481 点。

### 客户端消费

- `Proto/Core/CitrisCompat.cs` 593～602 行将 37 调整至 23 字节，保留开头 15 字节。`42C484…42C4F2` 和 `42C5C0…42C5D2` 读进度，`42C71C…42C886` 从新旧累计之差扣组队、师徒和奖励三项。`42C73C`、`42C764` 按有符号数计算和比较，`42C798`、`42C7DC`、`42C826` 分别取 A4C9、A4CA、A4CB，格式串为 D1660C 和 D16600。实增 20，组队 5，师徒 2 时基础为 13。若只差 1 点封顶，实增为 1，同一组分项会使原格式化函数收到基础值 -6。项目沿用[聊天经验提示](../../crates/client/src/game_ui/chatting.rs)处理，实际余额没有扣减。
- `CitrisCompat.cs` 1500～1526 行将 35 的师徒字段由偏移 42 移至 38。`42BC8A…42BEAF`、`AA0A50` 读入[结算窗口](../resources/dungeon-result.md)并汇总，先拆出已含的组队项，再将各项计入一次。现有 `ClearReward::mentor`、`ClearReward::bonuses` 和 `Progress::master_apprentice_experience` 分别承担原字段，无新报文。

## 师父金币与疲劳

**中文指南与参考服有一处差异。** 同版 Citris.dll 的中文编号词条 1525 第三节将奖励按师父等级分开，未满 20 级给金币，达到 20 级给疲劳。来源见[语言表清单](../../dnf-client/character-language.json)，Citris.dll 的 SHA-256 为 `786ed3eabc78401218dc83d20aa408fcba632b549e56cd857df611e2e9e19023`。参考服 `CharacterStore.Mentor.cs` 429～454、527～628 行和下列调用方均没有该分界，师父等级参与名额和比例计算，金币与疲劳分别结算。项目采用参考服的实际路径，两个条件同时满足时同次返还两项。18 级和 55 级的回归样本均覆盖了双项返还。保留原版中文指南，无法据此断言当年线上服务器采用哪一种规则。

`CharacterStore.Mentor.cs` 383～449 行的 `RecordMentorContributionLocked` 仅记录师父在线期间实际发生的贡献。消耗、发奖和贡献在同一笔事务中提交，失败不改动贡献。关系解除时外键级联删除待结算记录，新师父不能继承。

| 来源 | 参考服调用与项目处理 |
| --- | --- |
| 拾取金币 | `Handlers/Items/InventoryHandlers.cs` 1687 行调用 `Data/Inventory/CharacterStore.Inventory.cs` 139 行。组队见 `Data/Dungeon/CharacterStore.PartyAndPvp.cs` 129～171 行。按每席实领值记账，整除的余数归拾取者。 |
| 普通翻牌 | `Data/Social/CharacterStore.Mail.cs` 17～93 行的 `StoreCardReward` 对免费牌和黄金牌只累加金币奖励原值，牌价不抵扣贡献。装备满栏转寄和取信不再增加贡献。 |
| 首次入场及首次进入新房 | `Data/Character/CharacterStore.DungeonState.cs` 383～449、747～866 行，`CharacterStore.PartyAndPvp.cs` 193～246 行和 `DungeonRoomsHandler.cs` 334～349 行。普通消耗疲劳的副本每人每次 1 点，重复进房无新增。依 `Rules/Dungeon/VillageSiegeAndEvents.cs` 第 713 行，现有活动表中 1 号活动生效时跳过师徒疲劳贡献。这只处理贡献，未扩展项目基础扣费或公会活动机制。 |

`CharacterStore.Mentor.cs` 450～641 行在结算时读取当前师父及在线直属徒弟人数。先以单精度计算 `亲密等级 × 0.01 + 在线徒弟数 ÷ 该师父当前名额 × 0.05`，再转双精度乘各项贡献，向零截断。1 级、1/5 人在线、1000 金币得 19，10 级、1/10 人在线得 104。金币不超过余额距 2147483647 的差。疲劳返还取已用疲劳和本游戏日角色、账号剩余额度的最小值。只降低已用量，累计、上限及增益不变。游戏日沿用东八区六点。离线师父无返还，本次贡献仍消费，重登不补发。交付、日限和贡献删除同成同败。

`Handlers/Social/ServerSession.Mentor.cs` 59～85 行与 `Session/Town/ServerSession.Stamina.cs` 第 272 行、`Handlers/Core/CharacterHandlers.cs` 第 400 行分别负责定时及离开结算。`MentorRegistry.cs` 415～445 行发 76，正文为金币 u32、疲劳 u16 和徒弟姓名。项目通过师父会话更新实际余额和疲劳，沿用 14、36 及加载快照。

## 范围和回归入口

- 参考服全局检索 `Mentors.AwardExperience` 仅找到上述击杀和正常通关两处。`TowerSettlementHandler.cs` 151～184 行单独交付整塔物品，未调用普通翻牌贡献。战场 92 见[原有分项取值](../resources/warroom-result-labels.md)。`Data/Dungeon/CharacterStore.TowerAndAltar.cs` 第 535 行的金币贡献属于 `AltarHandler.cs` 第 487 行调用的祭坛结算，`Rules/Dungeon/DungeonAdmissionAndMonsters.cs` 375～383 行要求 `[blood dungeon]`。两份 PVF 的 `dungeon/dungeon.lst` 各 64 个注册脚本均无该段，此分支未接入。
- [test_mentor_rewards.py](../../tests/test_mentor_rewards.py) 用两个独立协议连接走登记、组队、击杀、过门、评分、翻牌、上下线和跨频道结算。仅在隔离库夹具按 `Data/CharacterStore.Core.cs` 577～579 行注入历史 `character_cof.points`，还额外注入测试列 `characters.cof`。对照零值和 4294967295，逐人核查原值不变。项目建库、升级和运行逻辑均不需要这些字段。
- `test_offscreen_result` 用项目客户端 854×480 离屏走洛兰，检查 37 的师徒聊天提示和 35 的分项、实际 `result-bonus` 控件及截图。同文件的原版 37 指令测试与 [test_dungeon_result.py](../../tests/test_dungeon_result.py) 的 35 测试替换外部调用，未启动原生客户端。
- [rewards_test.rs](../../crates/server/src/mentor/rewards_test.rs) 覆盖临界封顶、整级 SP、比例截断、多个徒弟、账号共用额度、换日、离线和重复结算。[review_party_gold](../../crates/server/src/dungeon/play/play_test.rs) 固定余数、溢出、重复领取和黄金牌输入。[test_experience.py](../../tests/test_experience.py) 按原表逐级验证 SP。
