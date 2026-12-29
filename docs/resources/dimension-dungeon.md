# 异界地下城入场与次数

依据同版本 Citris-60 脚本和 PE32 客户端、Citris60-Server 20261206 源码。下文程序地址均为十六进制虚拟地址，命令和通知号为十进制。

| 证据 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe，映像基址 00400000 | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| dnf-client/Script.pvf，版本 50325 | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| Citris60-Server-src-20261206.zip | `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d` |

## 门与选图

`town/alfhlyra.twn` 要求通关 26。由赛利亚房间出门到阿法利亚城镇 4 区域 0，再经 `Alfhlyra.map` 的矩形 (321,442,81,29) 到区域 4。反向通道中心为 (965,142)。`D_Alfhlyra3.map` 的 (165,210,35,46) 对应 (-1,-1)。此区域的 `[dungeon gate]` 为 13，索引 `worldmap/outerworld1.wdm`。客户端和频道共用 [B20920 的目的地判断](../../crates/game/src/town.rs)。

| 地下城 | dungeon/impossible 下的脚本 | WDM 任务 | [dimension dungeon] |
| --- | --- | --- | --- |
| 62 哥布林王国 | goblinkingdom.dgn | -1 | 1 3 |
| 63 蠕动之城 | activeskycastle.dgn | -1 | 2 3 |
| 64 兰蒂卢斯的鹰犬 | ranjerusdogs.dgn | 5155，quest/blackhall/blackhall5.qst | 3 3 |

三份脚本的最低等级、基准等级均为 60，`[necessary party]` 均为 4，`[coin limit]` 均为 8。抗魔值及效果另见 [DGN](../pvf-script/dgn.md)。`B23FD4…B2401C` 逐项读取可用条件。原服 `Session/Dungeon/DungeonAdmission.cs:9` 的 dungeonQuestAccess 对已接或已完成任务放行。`Handlers/Dungeon/DungeonEntryHandler.cs:239…292` 对每个参与者核查，队长解锁不能替代队员进度。原服按所有 WDM 搜索同一地下城，本版三图只登记在当前 WDM。项目[频道选图](../../crates/server/src/dungeon.rs)保留所在门的限制。

## 入场条件

- `Rules/Dungeon/DungeonAdmissionAndMonsters.cs:296…330` 读最低人数 0～4 和异界组号、次数。`Services/GameServices.cs:1081…1098` 遍历 DGN，0 组不计次，非零组只允许 1～3、上限 1～127，重复组必须同上限。[登记表解析](../../crates/pvf/src/town/dungeon.rs)与收集入场物品共用一次遍历。
- `DungeonTicketPolicy.Load` 位于上述规则文件 491…506。配置包 `config/dungeon_tickets.ini` 的 `[DungeonTickets]` 下 `RequirePartySize=0`，读取缺省值也为 0。项目在 SQLite 文件或 MySQL 配置同目录读取这一项。默认允许单人，启用后检查非空席位数。原服另有调用方提供的 dataDir 备用目录，项目没有该目录参数。
- `DungeonEntryHandler.cs:196…204、253…292、339…344` 中，次数不足先报队长，再按物理席位递增查队员。命令 16 拒绝正文 `00 AC seat`，席位从零起，不压缩空位。人数不足为 `00 AA`，任务未解锁为 `00 08`。次数错误优先于人数和疲劳。客户端 `4124A5` 对应字符串 27005，`412562` 读席位、经 `403CD0` 取名并使用 27007。
- `Data/CharacterStore.Core.cs:422…423、541…546、833、989` 保存账号标志和按角色、组号唯一的 `character_entry_usage`。普通账号 `gm_enabled=0`，启用标志的账号免异界任务与次数，仍核验人数并扣疲劳。局域网和本机开发指令权限不参与判定。
- `Rules/World/ExperienceAndFatigueRules.cs:786` 的游戏日换算和项目 [stamina::day](../../crates/server/src/stamina.rs)一致。北京时间每日 06:00 换日，前一天的次数在成功入场时归 1，日期回退不得覆盖未来记录。`Data/Character/CharacterStore.Records.cs:308…330` 计算剩余次数，`CharacterStore.DungeonState.cs:641…697` 的 ChargeDungeonEntryLocked 仅允许小于本组上限时递增。`DungeonEntryHandler.cs:887…976` 将全队扣费放在同一入场事务。项目[异界收费](../../crates/server/src/dungeon/dimension.rs)以条件更新兼容 SQLite 和 MySQL，失败回滚全队次数、门票与疲劳，提交后才发布通知 28、29。转房不再扣入场次数。退出仍按[原规则免虚弱](return-town.md)。
- `Rules/World/WorldAndPvpPackets.cs:599…604` 在角色资料中写入三项剩余次数及复仇计数。`Proto/Core/CitrisCompat.cs:958…964` 面向此客户端时裁掉这四字节，改写三个零。`424418…424434` 实际只读三个 u8。沿用现有角色资料长度，不将次数或新消息附加到角色资料。

## 存档与验证

SQLite 启动时自动补列及表。MySQL 新库使用 [mysql.sql](../../crates/server/mysql.sql)，已有版本 3 由本地启动检查和 Ubuntu 安装器调用 [ensure_dimension_schema](../../tools/migrate_mysql.py)。补表前核对游戏账号和管理连接的实例 UUID、库名及版本，不修改已有权限标记。未运行启动检查或安装器的独立部署需先由管理员在对应库补齐此结构，游戏账号无建表权限。

[临时频道测试](../../tests/test_dimension_dungeon.py)覆盖单人、组队、三张图、GM、任务、拒绝码及席号、首房与加载确认。设置 `DNF_TEST_UBUNTU_MYSQL=1` 另测独占 MySQL 8 实例的旧 SQLite 迁移、旧 MySQL 补表、次数更新与原标志保留。[Rust 测试](../../crates/server/src/dungeon/dimension.rs)覆盖四席、非首席队长、空席、跨日与日期倒退。这些测试只检查入场链和存档，没有覆盖三图全程怪物机制或跨设备实机联机。
