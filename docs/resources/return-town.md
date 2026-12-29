# 系统菜单返回城镇、疲劳和虚弱

## 判定依据

客户端使用本地 Citris-60 的 DNF.exe（SHA-256 为 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a）。服务端依据本地配套 Citris60-Server 源码。菜单、收包和属性运算可由 EXE 静态验证，扣罚条件由服务端决定，不能据此断言历史国服所有版本执行过相同规则。未连接历史正式服，未对原 EXE 做在线实测。

配套服在结算时要求同时满足以下条件。

- 有效角色租约，存在已完成入场结算的挑战。取消选图、入场被拒、已经离开均不算。
- 当前角色等级至少 18，结算时无有效黑钻。地下城要求等级和推荐等级不参与。
- 共享战斗尚未发出通关通知 31，未享受副本或会话豁免，本次挑战也没有执行过虚弱惩罚。

符合时将体力直接设为 **10**，包括此前已经虚弱的角色。豁免只保留原体力，不自动补满。客户端帮助词条 1173 提及 Lv6 以上，A29220..A292E7 的显示条件涉及 5。服务端 Session/Town/ServerSession.Stamina.cs 的 finishStamina 明确排除 Level < 18，本项目按后者结算。

## 全部登记项

Script.pvf 版本 50325，两包 GUID 均为 13ff9a94-0204-0410-845a-ceeffe637190。外层包哈希不同，dungeon/ 和 worldmap/ 合计 171 个文件解密后逐字节相同。dungeon.lst 登记 64 项，15 份 WDM 引用 57 个不同编号。下表按正常进入对应玩法时的规则分类，不表示 Rust 已开放这些入口。[逐项记录](evidence/return-town.json)保留原路径、名称、WDM 编号和条件、相关标签、豁免来源与摘要，另列 14 个未登记的 DGN，不能仅凭文件存在认定可进入。

| 类别 | 编号和名称 | 普通疲劳 | 未通关时 |
|---|---|---|---|
| 世界地图，48 项 | 1–9、11–15、17、21–27、31、32、34–37、40–45、50、51、60、61、80–82、100、110–112、140、141、1000 | 扣 | 满足上述条件则虚弱 |
| 远古，4 项 | 33 王的遗迹、1500 比尔马克帝国试验场、1501 悲鸣洞穴、1502 诺伊佩拉 | 扣 | [ancient dungeon] 非零，免虚弱 |
| 异界，3 项 | 62 哥布林王国、63 蠕动之城、64 兰蒂卢斯的鹰犬 | 扣 | [dimension dungeon] 首值非零，免虚弱 |
| 塔，2 项 | 11000 死亡之塔、11001 迷妄之塔 | 不扣 | [dungeon type] 为 tower of death，免虚弱 |
| 未列入 WDM，3 项 | 2000–2002 WarRoom/Grenselos | 按一般入场规则扣 | 没有豁免标记，若正常建立收费挑战则适用 |
| 未列入 WDM，3 项 | 3000–3002 Chaos/MazeOfMillenium，显示名也为王的遗迹 | 按一般入场规则扣 | [ancient dungeon] 非零，免虚弱 |
| 教学，1 项 | 10000 Tutorial/Tutorial，显示名也为洛兰 | 教学时不扣 | tutorialActive 会话豁免，普通洛兰 1 不继承 |

因此 51 项有条件适用，12 项由 DGN 豁免，另有 1 项按教学入口豁免。100 南部溪谷是 power dungeon，[powerwar dungeon] 不等于 [event dungeon]。地狱模式、[hell dungeon]、[fatigue] 和 [fatigue result] 均不单独豁免。服务端还排除 [blood dungeon] 为 1 的祭坛、[event dungeon] 非零的活动副本，本登记表没有实例。攻城战 siegeFight 会话也免疲劳、免虚弱，不能仅凭 [village attack revenge dungeon] 推定正在攻城。

### 世界地图中有条件适用惩罚的 48 项

按 WDM 编号分组，各副本前为 dungeon.lst 编号。冰霜幽暗密林在同一 WDM 有两组条件，按同一编号只计一次。

| WDM | 副本 |
|---|---|
| 1 | 1 洛兰、2 洛兰深处 |
| 2 | 3 幽暗密林、4 幽暗密林深处、5 雷鸣废墟、6 猛毒雷鸣废墟、7 格拉卡、8 烈焰格拉卡、9 冰霜幽暗密林、1000 暗黑雷鸣废墟 |
| 3 | 11 龙人之塔、12 人偶玄关、13 石巨人塔、14 黑暗玄廊、15 城主宫殿、17 悬空城 |
| 4 | 21 神殿外围、22 树精丛林、23 炼狱、24 极昼、25 第一脊椎、26 第二脊椎、27 天帷禁地 |
| 5 | 31 浅栖之地、32 蜘蛛洞穴、35 暗精灵墓地 |
| 6 | 40 山脊、41 冰心少年、42 利库天井、43 白色废墟、44 冰雪宫殿、45 斯卡萨之巢、141 布万加的修炼场 |
| 7 | 50 堕落的盗贼、51 迷乱之村哈穆林 |
| 8 | 140 月光酒馆 |
| 9 | 110 GBL教阿拉德分部、111 GBL教研究所、112 GBL教孵化场 |
| 10 | 60 热血八番街、61 绿都格罗兹尼 |
| 11 | 34 熔岩穴、36 暗黑城入口、37 暗影迷宫 |
| 12 | 80 根特外围、81 根特东门、82 根特南门 |
| 14 | 100 南部溪谷 |

## 客户端静态调用链

以下为本版虚拟地址，跳表和关键区间的原字节摘要见逐项记录。区间摘要不含右端地址。

| 位置 | 用途 |
|---|---|
| 956B75..956BDB、95039B..9503EB、95051E..9505DF | 六个控件依次加入 +1A54，先将各行 +11 置 1。普通城镇模式 1 在 43FDE0 返回零时禁用返回城镇，允许选择角色。 |
| 9505DF → 950A02 → 950A90 → 950BBF | 地下城模式 3 继续写 +1A54 的按钮。950BF8、950BFF 关闭索引 2 选择角色，950C3C、950C43 关闭索引 3 选择频道，950C79 → 9509FA → 950C86 关闭索引 5 退出游戏。游戏设置、键盘设置和返回城镇保持启用。 |
| A4E930..A4E974、95456E..9545F9 | +11 为零时跳过分派和收起菜单。通过检查后，9547F4 表中索引 2、3 分别进入 9545A8 和 9545DA。配套服仍可处理命令 7 并结算体力，其存在不能证明副本菜单允许直接选角。 |
| A4E930..A4E958、954010 | 控件检查 +11 和 +0C。第五项索引 4 通过 95478C、9547F4 两表转 95456E、9545F9，模式 3 在 95480C 表转 95464A。 |
| 95464A..9546C8、A1BE33..A1BF0C | 沿 +2C、+14、+94、+78 读取副本编号。10000 单独用词条 6363 和 951100 打开 0x7A 提示，9A5F30..9A5FB3 确认才发送。普通副本直接走 4934A0 及条件性的 441340 统计命令 133，B772A0(4) 后 9546AF 压入 0x2D，经 B3CA20、B3DB10 发送无正文 GIVEUP_GAME。 |
| 4177FD..41787C、42914B、429427、4294D0..429598、42566A..42576C | 客户端存在命令 45 应答和 0x13 失败分支。配套服普通成功路径用通知 23、24、3 确认本人区域、街道名单和状态零。24 在模式 3 执行 403D20(1)、422D40(4) 等清理，教学另有分支。 |
| 42BA89..42BB35 | 通知 33 读一字节。非 100 时由 43FBD0、422CA0 保存上一副本信息，42BB1A 调虚表 +5F4 的 7A8090 写体力，42BB2A 调 +5EC 的 4DE3C0(1) 重算。 |
| 4257B1..425839、42C2DB..42C3C0 | 通知 4 是一般体力更新，模式 1 重算，到 100 播放 STAMINA_RECOVER。通知 36 连读四个 u16，依次为已用、上限、累计、增益。 |
| 4DE3C0..4DE425、4DE4E3..4DE665、4DE6AE..4DE765 | 441A70、43FBB0 选择模式。普通路径取 +2B94，四维记录 +2A84、+2A8C、+2A94、+2A9C 各自先乘体力再除以 1000 截断，之后才叠加装备。MP 的 +420、+418 和 HP 的 +244、+410 在重设当前值时以最终上限乘体力除以 100，上限本身保留。未将此结论推广到竞技等其他模式。 |
| 412103..41222A | 疲劳不足的命令 15 失败码 0x16 后读席位。本人用 723，队友用 724，聊天类别 23。 |

### HUD 疲劳条和悬停提示

- 4113EE..411410 和 42C38D..42C3C0 分别从选角应答、通知 36 覆盖已用量 10DC190 和上限 10DC198。42A451..42A464 在通知 29 的 IsSendMapInfo 为 1、2 时调用 56D750(1)。56D8A8..56D90C 将已用量限制到上限。普通副本首次加载和新房成功后客户端推进显示，复用房间保持原值，回城按通知 36 整体覆盖。持久化仍由服务器负责。
- A47DB0..A47E64 在普通模式选择 MainHUD 的 3、25 两帧。A54239 调 A489A0，在 (280,441) 绘制。已用量为零时直接绘制第 3 帧，否则由 BC7400 从 81 插值到 0，截断后从左侧显示对应宽度。剩余不超过 15 时切至第 25 帧，空条没有填充。两帧的 IMG 画布均为 81×2。
- A5564D..A55719 在上限非零且指针 x 为 280–361、y 为 437–443 时读取词条 193，先填剩余值再填上限。A55830..A55858 经 A52420 将提示底边居中在 (320,409)。范围含两端，独立于填充宽度。56D5E0 的蓄气疲劳和 442860 的燃烧活动另有数据与显示分支，当前普通疲劳及黑钻不启用。
- tests/test_return_town.py 的 test_fatigue_hud 独立解码原 IMG，对照两行像素、低值临界点、空槽、鼠标边界和提示位置。test_menu 检查进图和回城显示同一剩余值。

## 配套服务端

以下路径相对 Citris60-Server/src/Citris60.Server。源文件 SHA-256 见逐项记录。

1. Rules/Dungeon/DungeonAdmissionAndMonsters.cs 284–436 读取 DGN。Data/Dungeon/DungeonLoader.cs 1470 和 Handlers/Dungeon/DungeonEntryHandler.cs 215、393 补教学与攻城会话条件。后者 244–362、820–1001 检查全队并在入场成功后置 dungeonFatigueCharged。普通首房每人需有至少一点，失败向发起者返回命令 16 的 00 16 和命令 15 的 00 16 加席位，均为十六进制。
2. Handlers/Dungeon/DungeonRoomsHandler.cs 336、413 和 Data/Character/CharacterStore.DungeonState.cs 149、213、384、842 处理首次进入新格。成功首房及每个首次进入的格子各扣一点，折返不扣。途中用完仍能继续，已用量不超上限，累计另计至 65535。Session/Town/ServerSession.EventAndSiege.cs 开头区分燃烧活动，普通移动不逐房发送通知 36。
3. Handlers/Dungeon/CombatHandler.cs 688 在发送 31 时标记 dungeonClearSent。击杀领主、校验、结算和翻牌是不同阶段。Handlers/Dungeon/DungeonSelectionHandler.cs 10–136 区分放弃 45、选图取消 142、结算后队长的 EPLP_COMMAND 75。Session/Town/ServerSession.MainLoop.cs 375–404 还处理死亡与结算超时。
4. Handlers/Core/TownAndTutorialHandlers.cs 273–411 依次收尾攻城、结算体力、清塔物品、处理教学、脱离共享副本并清理，恢复街道后发送本人状态、事件、36、必要的 33 或 4 及身份资料 2。Session/PartyPvp/PartyRun.cs 86–214 处理剩余席位和房主。Handlers/Core/CharacterHandlers.cs 104、175、420 及 Session/Town/ServerSession.Stamina.cs 78–191 覆盖退选角、断线和升级。
5. Rules/World/ExperienceAndFatigueRules.cs 628、785，Rules/World/WorldAndPvpPackets.cs 611 和 Proto/Core/RequestPackets.cs 490–530 定义恢复、游戏日与包体。城镇在线每完整 60 秒恢复 9，离线每完整 6 秒恢复 1，上限 100。地下城内暂停，离开重设时钟，升级恢复满。每日东八区 06:00 重置疲劳。
6. Data/Inventory/CharacterStore.Premium.cs 474 及 Rules/Items/CreaturePremiumAndMiscRules.cs 272、334、446 读取账号权益。account_premiums 的 service_id 256 且 expires_at 严格大于当前 Unix 秒时有效，选角权益种类 43。普通上限 156，黑钻上限 188。激活给每个角色增加 20 点可用疲劳，至多 188，用 character_premium_effects 去重。失效时已用量截到 156，上限还原。退出按当时的有效期判定。

## Rust 范围与复核

当前接入已有普通副本的系统菜单、选角退出和断线结算、队伍个人离开、普通疲劳、黑钻有效期、虚弱属性及自然和升级恢复。入场事务提交才发布挑战，移除挑战避免重复处罚。[异界入场](dimension-dungeon.md)和[远古地下城门票](quest.md#任务迷宫难度和入场物品)另有条件。离场分类本身不开放其他特殊玩法。[虚弱 HUD 及金币恢复](stamina-recovery.md)另有说明。未增加商城、燃烧或不限疲劳活动、统计命令 133、结算组队指令 75 或死亡超时自动回城。本次没有核验原客户端的跨模式表现及统计消费者。

- python tools/return_town_evidence.py D:/BaiduNetdiskDownload/60Citris --check 复查 EXE 跳表、源码摘要、原包一致性和全表分类。去掉 --check 可重新生成。
- tests/test_return_town.py 的 native_disabled_rows 在私有映像中执行原六行初始化和模式分支，构造菜单容器，跳过与系统菜单无关的队伍查询。test_menu 使用离屏鼠标逐行点击禁用项，与原 EXE 的模式 1、3 启用位比对，再回城选角。回城体力降到 10 时也检查[血球和蓝球](hud-gauges.md)是否各自生成损失段。
- tests/test_return_town.py 的 StaminaInstructions 通过 tests/reference_attributes_exe.py 隔离执行 4DD440 和 4DE3C0 的普通分支，体力取 10、19、37、99、100。四维输入保留十分位，城镇 HP、MP 用给定最终上限，截取 +410、+418 的参数。保护存取、外部对象和最终上限使用既有夹具，未运行完整客户端。
- cargo test --offline -p dnf-server stamina:: 核验 Rust 全表和恢复边界。
- 构建 dnf-client 与 dnf-server 后，以 tests 为 Python 模块路径运行 python -m unittest test_return_town test_dungeon_battle.DungeonBattle.test_return_after_clear test_dungeon_battle.DungeonBattle.test_replay_death_and_gate。测试使用临时数据库、实际频道和离屏客户端，不操作桌面。
