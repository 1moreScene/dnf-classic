# 两塔内的物品丢弃、拾取和换层

死亡之塔和迷妄之塔都允许把满足交易、稀有度和物品类型条件的主背包物品丢到当前层。**换层时还在地上的物品会消失。** 背包里的临时道具随角色上楼，退出挑战时回收。

## 原版依据

本地映像和脚本按 SHA-256 标识。地址为原客户端 PE32 虚拟地址。

| 来源 | SHA-256 |
|---|---|
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| `Citris-60/Script.pvf` | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| `Citris60-Server-src-20261206.zip` | `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d` |

逐项比较原包与项目宽屏包，`dungeon/dungeon.lst`、`equipment/equipment.lst`、`stackable/stackable.lst` 以及下列两份 DGN、四份 EQU、三十份 STK 的正文均相同。参考服行号从压缩包的 `Citris60-Server/src/Citris60.Server/` 起算。

## 物品栏分流

`953540` 处理有效的拖出释放。`953777…9537BA` 再取主背包槽位并核对模板，`9537CE…9537E4` 让模块 3 和模块 10 进入同一路径。以虚表 `D20C14` 为例，`+54 → 4840E0` 在普通物品上调用 `+58 → 48BE90`。实例 `+2C` 为 0 或为 3 且 `+30` 封装标志非零时通过。类型 13h 的特殊检查另见[普通物品栏丢弃](../resources/inventory-discard.md)。

| 当前物品 | 在两塔拖到空地后的处理 |
|---|---|
| 普通无色 3037、普通药水 1110、装备 27000，均为 `[free]` | 允许落地 |
| 装备 27044，`[sealing]` | 仍封装可落地，已解封需确认销毁 |
| 邀请函 4183 和 `stackable/fp/` 下登记的 6500 至 6525 共 26 种临时道具，均为 `[trade]` | 不可落地，需确认销毁。包括塔内无色 6515 |
| 物品 1，`[trade delete]` | 禁止落地和销毁 |
| 仍封装的拳套 30246（稀有度 3）和称号 26231（稀有度 2） | 参考服拒绝稀有度大于 2 或称号类物品落地。项目在发包前拦截，保留原物品 |

1. `9537F1…953833` 对单件直接调用 `488080`。多件先开 `A74BA0` 模式 4，确认后经 `A7581C` 落地。桌面单件落地不弹销毁确认。
2. 未通过交易检查时，`953837 → +5C → 484070` 检查能否销毁。`+2C` 为 2 时在 `953874` 取词条 `018F`。其余普通物品单件进窗口 36，多件先经数量窗口模式 0，再进窗口 36。确认后 `487BC0` 发命令 18，手动销毁原因是 1。技能自动耗材原因 2 独立处理。
3. `Pvf/PvfScriptHelpers.cs` 第 81 至 84、427 至 431 行校验主空间槽位、封装状态及可交易类型。`Rules/Items/CompoundDisjointAndUpgradeRules.cs` 第 227 至 232 行的 `CanDropDungeonItem` 要求可交易、稀有度不超过 2，并且是堆叠品或具有有效类型的非称号装备。客户端和频道共用 [discard_kind](../../crates/game/src/inventory.rs)，落地被拒时不得补发销毁。

两份 `dungeon/Towers/` 脚本中，`TowerOfDeath.dgn` 的 `[tower limit of stackable item]` 为 1，`TowerOfIllusion.dgn` 为 0，后者另有 `[tower item drop] 0`。前者限制使用普通消耗品，后者的掉落开关控制怪物、APC 的塔内掉落。拖出物品时仍按上述交易规则判断。因此 1110 在死亡之塔不能饮用，但可落地。

## 频道和房间

- `48812F…4881DF` 写命令 50，依次为角色 X、Y 各两字节，主空间一字节，槽两字节，件数四字节，标志一字节。请求不含模板编号。`Handlers/Items/InventoryHandlers.cs` 第 424 至 578 行检查当前挑战、加载、死亡、槽和库存，按件数转移原实例。扣除失败不保留地面物品。成功应答在 `417DFB` 处理。
- 通知 40 广播给当前房间。原版 `42DEC0…42E0B5` 读取地面 UID、坐标、丢弃者和实例显示字段，经 `43F500` 建立地面物，初始高度 60，重力 −1500。第四个短整数表示丢弃者，不能据此限制拾取人。项目 [Session::discard](../../crates/server/src/dungeon/play/discard.rs) 成功提交后发布地面记录和来源私有通知 14。
- 命令 46 只接受本房有效 UID。参考 `Handlers/Items/InventoryHandlers.cs` 第 1670 至 1731 行与 `Handlers/PartyPvp/PartyPickupHandlers.cs` 第 30 至 139 行。项目 [Combat::distribute](../../crates/server/src/dungeon/play.rs) 使用原实例进行入包和队伍分配，成功后清除地面记录与保留实例。通知 39 广播分配结果，通知 14 只更新获得者。重复拾取失败。
- `Handlers/Dungeon/TowerHandler.cs` 第 151 至 185 行递增楼层并清空旧层物品，再发通知 155。项目 [Combat::tower_map](../../crates/server/src/dungeon/play/tower.rs) 在切层副本上同时清空 `ground` 和 `transferred`，下一层建立成功后才替换原状态，UID 计数不回退。普通地下城折返和两塔换层的保存范围不同。
- `Data/Inventory/CharacterStore.Inventory.cs` 第 39 至 72 行按 `6500 ≤ 编号 < 7000` 回收主空间和穿戴栏的临时道具。项目 [cleanup](../../crates/server/src/dungeon/play/tower_settlement.rs) 复用通知 14，普通药、普通无色和未消耗的邀请函不在回收区间。

## 复核范围

[test_tower_discard.py](../../tests/test_tower_discard.py) 在隔离映像执行原始模块分支、交易判定和命令 50 写包。临时频道覆盖死亡之塔单人和迷妄之塔双人，检查加载期、余量、拒绝、确认销毁、广播、拾取、重复请求和第二层拒绝旧 UID。[tower_discard](../../crates/server/src/dungeon/play/tower_discard_test.rs) 核对两塔换层失败与成功时的地面登记和原实例。[tower_use_stackable](../../crates/server/src/dungeon/play/tests/tower_consumables_test.rs) 固定地面物品抽取结果，检查命令 46 入包、命令 47 用药、组冷却和回城清理。固定抽取结果的测试不验证自然掉率，隔离执行也不代表完整原客户端实机体验。

## 使用药剂与丢弃的区别

使用药剂走命令 47。参考服 `InventoryHandlers.cs` 第 914 至 919、1074 至 1080、1126 至 1133 行检查塔内资格，并按 `Rules/Items/EquipmentAndConsumableRules.cs` 第 361 至 364、426 至 437 行解析 `[waste]`、`[cool time]` 和 `[cooltime group]`。冷却键在有组号时取组号，没有时取物品号。6516 和 6522 共用组 1，6517 使用组 2，6518 和 6519 各自计时，以上均为 10000 毫秒。

6507 至 6510 也声明了 `[waste]` 和 10000 毫秒的组 10 冷却。按参考服源码，符合条件的命令 47 经 `Services/GameServices.cs` 第 628 至 646 行、`Data/Inventory/CharacterStore.ItemLocksAndTimed.cs` 第 186 至 217 行，调用 `CharacterStore.Inventory.cs` 第 1061 至 1073 行扣除一件，扣除成功后才记录冷却。`InventoryHandlers.cs` 第 1140 至 1161 行成功时回显槽位与空间，失败回错误 19 和空间。这里说明参考服收到有效请求后的行为，原客户端的使用分派和发包另见[物品工厂及原版隔离测试](tower-item-visuals.md)。

以下为同一压缩包内各文件未转换换行符的 SHA-256。

| 源文件 | SHA-256 |
|---|---|
| `Handlers/Items/InventoryHandlers.cs` | `9bb33fd28ec50c51d15a8d9437e846502c2bf74e9c938898ea92aa023eee99e8` |
| `Rules/Items/EquipmentAndConsumableRules.cs` | `6883b5443f5de146a737b9cee47cf55d4422df2f28f2fb7f1164cc4d4e695cfc` |
| `Services/GameServices.cs` | `f22056cc097a4f234f909f0ebeeea737d83c3d5c13ddb40e900c9dfd90733220` |
| `Data/Inventory/CharacterStore.ItemLocksAndTimed.cs` | `4a54e21b1a13b160c154380b06b8d07e7a3ab004af6735790c0f679e2a91646d` |
| `Data/Inventory/CharacterStore.Inventory.cs` | `0fa3baefd5fd119fa3d8dbfa51fb604132bf70fa0e724be5f7346f0627ed73de` |
