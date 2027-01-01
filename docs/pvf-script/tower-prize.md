# 死亡之塔和迷妄之塔的奖励与槽位

两塔共用[结算流程](tower-result-flow.md)。下文用实测截图复算其中一场。图中右上角为「死亡之塔」，左上显示当前层 25，角色等级 60。按参考服团灭结算，成绩记 **24 层**，下发 **4 张**牌，客户端在该席绘制 **10 个**槽位。图中余下六个槽位整片空黑、金币缺图标及名称格式错误，均可从客户端绘制链检查。四笔金币和零经验本身符合参考服的取值范围。

## 楼层、牌数和槽位

| `dungeon/dungeon.lst` | 脚本 | 总层数 | 第 25 层地图 | `[tower max clear item num]` |
| --- | --- | ---: | ---: | ---: |
| 11000 死亡之塔 | `Towers/TowerOfDeath.dgn` | 45 | 30025 | 10 |
| 11001 迷妄之塔 | `Towers/TowerOfIllusion.dgn` | 25 | 31025 | 5 |

* 参考服 `TowerSettlementHandler.cs` 32–64、257–288 在全灭等待到期后按上一层和进入本层时的累计耗时结算，最低一层。失败没有破纪录额外牌。与[频道结算](../../crates/server/src/dungeon/play/tower_settlement.rs)中的 `record` 和 `flags` 相符。
* `HellAndTowerRules.cs` 1262–1303 和[奖励规则](../../crates/server/src/dungeon/rewards/tower.rs)按成绩层读取 `etc/deathtower.etc` 的 `[reward card num]`。第 24 层为 4 张。参考服 `DungeonAndTowerPackets.cs` 412–433 写通知 157，每席一个字节的实际张数，后接各张的物品编号与附加值，均为 u32。[TowerRewards](../../crates/protocol/src/dungeon/tower.rs) 以四个独立向量保存。每席最多十张。
* 客户端 `495EE3…495EF2 → 8AB5C0` 传入位于 `ebp−4F8h` 的临时地下城脚本。`8AD61E` 比较 `E8CF38` 的 `[tower max clear item num]`，`8AD634 → 899580` 取整数，`8AD639 → 8AD5FC…8AD606` 写入脚本偏移 `410h`。`4968CF…49694C` 从 `ebp−E8h`（`−4F8h+410h`）读取，写入地下城对象偏移 `308h`。
* `ACCA75…ACCA80 → B07960` 经 `[108BDD8] → +48h → +14h → +94h → +308h` 取得当前塔的槽位数。`ACCA90…ACCAE3` 每次移动 `4Ch`，逐槽调用 `ACC300`。翻牌起始 `ACB6A0`、结束检查 `ACB760` 也使用同一个上限。固定的十次循环 `ACC84C…ACC85F` 只负责重置容量。

## 收到牌和未收到牌的区别

`42ADAB` 读取本人经验，`42AEDD → ACB580` 保存。`42AE1E…42AEC4` 按席位和实际张数遍历，`4230C0` 取 `+A4h+席位×340h` 的席位数据，`4230A0` 取 `+3Ch+序号×4Ch` 的牌。槽位状态在偏移 0，物品编号在 `+8h`。

| 通知 157 的数据 | 初始化 | 翻牌完成后的表现 |
| --- | --- | --- |
| 本席向量长度以外的槽 | `ACC280…ACC2BF` 重置为状态 0，编号 −1 | `ACC3EB…ACC43D` 一直显示奖励图集帧 7 |
| 编号 `FFFFFFFF` | `ACBFB5…ACBFBB` 写状态 −1，保留编号 −1 | `ACC653 → ACC7D4` 在帧 4 上叠帧 6，偏移 (4,4) |
| 编号 0 | `ACBFC3` 记录编号，`ACC0C4` 保存金额 | 帧 4、帧 5、金币图标、金币名称及金额 |
| 装备编号 | `ACBFEA` 设显示数量 1，`ACC027` 按类别处理 | 帧 4、帧 5、装备图标和品级色名称，附加值不显示为数量 |

* `ACB6D3…ACB6E7` 只为状态 −1 的牌启动翻牌。金币和装备都经 `ACC677…ACC6C3` 在 (5,5) 画帧 5，在 (1,1) 以 0.71 倍画图标。编号 0 由 `483D3B…483D4C` 取资源序号 25、帧 10。`440686` 注册的图集为 `Sprite/Interface/ClearReward.img`。`48383B` 取词条 868，`4838F0 → 483927 → 483960` 给金币使用白色。
* `ACC713` 和 `ACC77D` 都传 `16h` 给 `ACC0F0`。名称超过 11 个 UTF-16 代码单元时，`ACC1DE…ACC1F5 → 446020` 从下标 9 起查找下标 10 处的值。通常保留前 10 个，若这两个值相同则保留前 9 个。`ACC207…ACC222` 在截断处追加 `EB5A58` 的 `..`。数量大于 1 时，`ACC6FB…ACC74A` 按 `EC14A4` 的 `%s %d` 拼接处理后的名称和数量。

## 截图金额和经验复算

* `HellAndTowerRules.cs` 1297–1302、1338–1378 将 `[reward item prob]` 前两项 50、49 分别乘以楼层系数 10，随机数取 0 到 999。0–499 给金币，500–989 再抽装备，990–999 留空。四张均抽到金币的概率为 1/16。
* `GameServices.cs` 722–740、`HellAndTowerRules.cs` 1323–1359 取 `etc/itemdropinfo_common.etc` 的 60 级金币基数 1029、浮动 ±15%，`etc/itemdropinfo_clearreward.etc` 的普通和单人倍率均为 1，`etc/serverparameter.etc` 的 `[clear rank exp bonusrate]` 第 2 项为 0.1。先取整得到 `175 × 1029 ÷ 1000 → 180`，再算 `floor(floor(630 × 1.1) ÷ 2 × 1.1) = 381`。每张金额为 `floor(381 × (100 + 浮动) ÷ 100) × 11`。截图 4774、4268、4477、4059 对应 +14%、+2%、+7%、−3%，合计 17578。截图只能确认显示值，不能证明数据库实际入账。
* `CharacterStore.Experience.cs` 27、36–57 和 `TowerSettlementHandler.cs` 69–122 以 1457、24、`[reward exp weight]` 第 24 项 2.6963 得到加成前基础经验 94284。`ExperienceAndFatigueRules.cs` 126–138 对 60 级角色的实际增量返回 0。项目沿用 [ExperienceLevels::add_experience](../../crates/game/src/character/experience.rs) 和 [Award::gained](../../crates/server/src/experience.rs)，通知 157 显示实际增量。

## 另有两处服务端差异

1. 参考服 `TowerSettlementHandler.cs` 79–122 还处理活动、黑钻、网吧和 COF 后再封顶。项目 `tower_prize` 只计频道加成。这些输入不改变满级样本的零增量，未核验非满级角色在各项生效时的实服结果。
2. 参考服在通知 158 后通过 `TradeInventorySync.cs` 49–82 合并金币余额，并由 `TowerSettlementHandler.cs` 380–399 发送通知 37。项目按各张牌生成物品变更，可能依次发送多次金币余额。未升级且经验增量为零时，`stage_progress` 可省略进度通知。此差异发生在通知 157 之后。

## 核对范围

本次用 Python 比对原版与项目 PVF 中上述清单、两份 DGN 和四份 ETC 的内容，逐字节一致。客户端地址来自本地 EXE 的静态反汇编。金额和经验依照本地参考服计算，未采集原进程的结算帧或本局网络包。其他通知与联机流程见[排名、奖励与退出](apc-tower-network.md#排名奖励与退出)。

| 来源 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| `Citris-60/Script.pvf` | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| `dnf-client/Script.pvf` | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| `Citris60-Server-src-20261206.zip` | `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d` |
