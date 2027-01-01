# 地下城复活币与团灭回城

## 本版实际限额

按 Citris60-1.1.0-full 的 `Citris-60/Script.pvf` 中 `dungeon/dungeon.lst` 登记的 64 条记录统计。13 条有 `[coin limit]`。全归档扫描得到 14 份，另一份为未登记的 `sample/dungeonsample.dgn`。宽屏归档的 3000 至 3002 修订了领主地图标签，两份归档的全部限额一致。

| 地下城编号 | 地下城或 DGN | 一次挑战的全队上限 | 其他限制 |
| --- | --- | --- | --- |
| 33 | 王的遗迹 | 3 | 深渊仍受普通限额约束 |
| 1500、1501、1502 | 比尔马克帝国试验场、悲鸣洞穴、诺伊佩拉 | 3 | 深渊仍受普通限额约束 |
| 62、63、64 | 哥布林王国、蠕动之城、兰蒂卢斯的鹰犬 | 8 | 每日入场次数单独计算 |
| 2000 至 2002 | WarRoom/Grenselos 三份等级脚本 | 3 | 只核对 DGN，普通选图不开放 WarRoom |
| 3000 至 3002 | Chaos/MazeOfMillenium 三份等级脚本 | 3 | 只核对 DGN |
| 11000、11001 | 死亡之塔、迷妄之塔 | 无标签 | 模块 10 跳过用币和购买，团灭五秒进入塔结算 |
| 41 | 冰心少年 | 无标签 | 保护对象 CNColdHeart 1034 死亡后禁用 |
| 其余 48 条，含 10000 | 普通地下城、教学等 | 无标签 | 仍校验本人余额、已加载、在场、死亡、未通关和未超时 |

这里的上限按一次挑战计算，跨房间、折返和队长离线均保留。限额未随难度变化。表中登记情况与各模式的实际入口独立，服务端选图仍按原有 WDM、任务、队伍、难度和特殊入口校验。决斗场生存战走独立的 [复活通知 132](pvp.md)，[修炼场](../resources/training.md) 的临时角色不进入频道支付。

## 数据与处理顺序

- `Rules/Dungeon/DungeonAdmissionAndMonsters.cs:333..346` 取同名标签最后一个整数，缺省值和 -1 表示不限，0 表示禁止，低于 -1 拒绝。客户端和频道共用 `DungeonScript::remaining_coins`。有上限时按已成功付款次数取饱和差，再取剩余额度中的较小值。
- `Handlers/Dungeon/DungeonEntryHandler.cs:408..429,602..659` 为主动和随机深渊设置本轮状态。`Session/Core/SessionContracts.cs:391..397` 的 `RevivalAllowed` 同时检查全队 `[coin limit]`、深渊开启且未清空时的全队 `[hell coin limit]` 及付款者 `[character coin limit]`。参考服 [CombatHandler.cs](../../references/Citris60-Server/src/Citris60.Server/Handlers/Dungeon/CombatHandler.cs) 344 至 360 行用最后一波清空标记解除深渊限制。登记表中 40 条带 `[hell dungeon] 1`，无一使用额外深渊或个人限额。组合、重名和边界用构造输入验证。
- `Handlers/Dungeon/RevivalHandler.cs:23..183` 接收命令 43 的两个坐标，身份取当前连接。通知 32 发送角色号和 0。有效神圣祝福紧接着发送 32/2，无扣款、无次数。原客户端 `42B4FA`、`42B5E8..42B651` 对 32/1 恢复全额，对 32/2 恢复三分之一。
- 命令 44 只携带目标 ActorId。频道先查限额，再查目标和时间。已用尽返回 22，余额不足、目标已活或不在场等返回 19。本人或队友都能付款，按 `Data/CharacterStore.Core.cs:948..965` 同时校验账号、角色和正余额，事务成功才记入队伍及付款人次数。全队收到通知 32/1，付款人另收到命令 44 成功应答、通知 14 的主背包固定槽 1。换房加载取更新后的货币快照。倒计时购买按 `Handlers/Items/CashShopHandlers.cs:105..143` 复用本人死亡、限额和期限，商城事务另验余额为零。
- 普通补币物品 42、7180、7181 通过命令 32 使用。`Handlers/Items/PermanentItemHandlers.cs:24..60,141..154` 在加载期间和本人阵亡时拒绝使用，成功后同步货币槽 1。副本内按 `4C7448..4C74A8` 复用塔内消耗品筛选，等待回城时也不再接受补币。
- `Session/PartyPvp/PartyRun.cs:103..129` 和 `Session/Town/ServerSession.MainLoop.cs:376..391` 要求最后一个活人死亡或离队才开始计时。已死亡者离队不延长。复活撤销本次到期事件，通关或更换挑战后忽略旧期限。非塔普通挑战十秒到期，全队保留席位和队长，按 `Handlers/Core/TownAndTutorialHandlers.cs:273..405` 恢复城镇区域并回写疲劳与虚弱。本人依次收到通知 23、24、3、36，必要时另收 33 或 4 及身份更新。塔按 `Handlers/Dungeon/TowerSettlementHandler.cs:275..279` 用五秒期限进入成绩和奖励流程。
- 参考服 `RevivalHandler` 本身未额外禁止两塔和保护失败。原客户端 `429ED4 → 955305`、`A9FF27`、`A47485` 在塔内模块 10 跳过复活币入口。`86A4F0 → 86A638` 在保护失败时写 `108E480`，`4893B1`、`A4746A`、`A9FF51` 阻止用币及相关界面。项目在频道也拒绝这两类请求，复用限额拒绝码 22。保护对象必须先通过本房间运行编号、控制席和死亡来源校验，再检查模板，不扩大到其他非阻塞行。
- 调试命令 `//revive` 不计频道付款次数。由于同样使用 32/1，其他客户端单凭该通知不能区分免费 GM 复活与用币。任务 414、920、1001、4423 的不复活条件检查频道记录的全队用币次数，只有已知且为零才通过。

## 保护失败与护送任务

冰心少年使用 `dungeon/act5/theboywithcoldheart.dgn` 和 `monster/coldheart/coldheart.mob`。这两份原脚本均未声明失败时立即回城或单独计时。[原版对象的注销](cold-boy.md) 在 `86A4F0` 触发，`51D490` 令控制席上的同队存活对象生命归零。参考服 `CombatHandler.cs:249..292` 对非必杀目标的 42 只执行注销及通知 38，不生成角色的 43，也不直接回城。频道收到最后一名玩家的 43 后仍按通常的十秒团灭期限执行回城，复活币界面是否显示不改变这个时间。提前主动离场用命令 45。`Handlers/Dungeon/DungeonSelectionHandler.cs:10..133` 的 142 不接受已进图角色，EPLP_COMMAND 另有结算条件。

原 `quest/quest.lst` 中十条 `[clear map]` 且 `[sub type] 0` 的护送任务为 3919 至 3921、4307、4308、4312、4329、4358、4408、4421。其 `[int data]` 为目的地图及护送 APC 模板。`Session/Dungeon/DungeonWorldState.cs:14..94` 在非必杀 APC 死亡时移除其运行时记录，`Handlers/Dungeon/QuestsHandler.cs:362..377` 验收时检查目标地图、清场和仍存在的 APC 数量。未发现这些条件会更改复活资格、全灭计时或触发立即回城。

## 复核

```sh
cargo test --locked --offline -p dnf-pvf --lib revival_
cargo test --locked --offline -p dnf-server --bin dnf-server -- revival_deadline_and_party_seats holy_blessing_team clear_without_revival escort_mazes --test-threads=1
cargo build --locked --offline -p dnf-server
DNF_TEST_PEER_TIMEOUT=120 .venv/bin/python tests/test_revival_server.py -v
PYTHONPATH=tests DNF_TEST_PEER_TIMEOUT=120 .venv/bin/python -m unittest -v test_quest_catalog.QuestSession.test_coin test_holy_blessing.Channel
```

Python 测试通过临时 MySQL 和本机随机端口检查频道报文及数据库，不操作正式存档。指定其他构建目录时，用环境变量 `DNF_TEST_SERVER` 传入频道程序绝对路径。测试范围包括洛兰两人同时为同一目标付款、重复和非法请求、换房、团灭重开、最后活人断线、比尔马克深渊单人回城及免虚弱、哥布林王国、冰心少年及两塔。测试中命令 43 由协议夹具发送，不能代替所有副本自然战斗或跨公网客户端验收。

## 本地证据版本

下表使用 SHA-256。原服 C# 文件取自本地 Citris60-Server 快照 `artifacts/consumables-impl/ref/`，其中 `CombatHandler.cs` 与仓内 `references/Citris60-Server/src/Citris60.Server/` 的对应文件一致。

| 文件 | SHA-256 |
| --- | --- |
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60/Script.pvf | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| dnf-client/Script.pvf | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| DungeonAdmissionAndMonsters.cs | `5599568fe1790812869d46a0c6d19e1020e8e40c9fb39609b41fcfaf04fabacd` |
| SessionContracts.cs | `2baf685c7e20ee0cb45b5b94a918abc952487c0d890642e0aebb1682af344d6b` |
| DungeonEntryHandler.cs | `9a334aaa79ce4914bae4d1b27e2dad1b7902d67a38ff9ac6f2c55e4141b51636` |
| CombatHandler.cs | `6882bb99b602a27f74a5520c4b8cc529909ee621038ddd41d16738cf1266130c` |
| DungeonWorldState.cs | `3c3324484e2c01558b2ec24765ab80fe282ec0dc200a680032905c8d5dd57e58` |
| QuestsHandler.cs | `8010e638c226cd3a057ec62504d33313831f6e87c5c623cbcd956f901b5c53f9` |
| DungeonSelectionHandler.cs | `d698c62a396bc6a692be0b5ae882351ebdc2bc0dd285d57626729c10993d33ac` |
| RevivalHandler.cs | `cd7a161e72eaa1829999667e70e72c54ccce91eedf887d366ff8ade5de1654ba` |
| CharacterStore.Core.cs | `4bc521324267f20ba92c8be6a782906c5a731e7a32bd412c2d520d0d280181cd` |
| PartyRun.cs | `d5d4c3f50fa34139e9c391e227c85fb2c0bad86243cb5cf9ff67d5aafb110966` |
| ServerSession.MainLoop.cs | `aab9125c0e5257c8e4fc33f757586df56a40d439697649654291d0cef6b1090e` |
| TownAndTutorialHandlers.cs | `ef3273874c89f79a596826565946b17b96963608f191ba79820d762a8a14ccd1` |
| CashShopHandlers.cs | `1ee81352400ec5950555d5406d9cd9e560066bd792530696b81bd28ced0afba1` |
| PermanentItemHandlers.cs | `891ec23574f96b3a737bbdefde7b5b0daa05faefc31b54d7a2a4ac8e68aae2f2` |
| TowerSettlementHandler.cs | `52182de0e023796363cb75831561ddc9c52956bcaa4ab5db7535c71eb2f8bda1` |
