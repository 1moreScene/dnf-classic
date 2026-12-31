# 第一脊椎、第二脊椎的控制权交接与对象创建

[本地原版与两份 PVF 的摘要](spine-lotus.md#版本与入口)及[组队战斗的对等消息表](../resources/party-combat.md#对等消息)沿用同一版证据。下列地址来自 `raw-exe/DNF.exe`，对等操作码用十六进制。Citris60-Server 的 `Net/PeerRelayServer.cs` 负责转发。项目对房主提交的 06 增加了[频道登记及 TLS 确认](../resources/party-combat.md#召唤来源与控制者)，这个等待过程只存在于项目。

## 原版如何确定对象

| 消息 | 入口、查找与实际作用 |
| --- | --- |
| 06 | `50FF2E…50FF95` 依次发送对象网络号、实例号、新控制角色号。接收端 `942E5A` 经 `51CC50` 查对象，`942F9B` 调用 +344。怪物 `5008F0` 在新控制者为本机时经 `520AC0 → 5228A0` 提交运动。 |
| 15、17 | [雷沃斯 603](spine-wisp.md) 的 `82823C → 4FA8F0 → 4FA610` 发射 23010。接收端 `944E4A → 610710` 创建，`944E75` 绑定来源，`944E8D → 51F090` 登记新物件。`4A5DD0` 发送 17 时只有物件自身的两个 16 位标识。`9459A1 → 51CC50` 需要查到这个实例。 |
| 16 | `4FAC9C…4FACA0` 提交一份召唤表。`945597…945779` 分别读取来源与每一行的身份，`945796 → 7C22C0` 创建怪物，`945800` 调用 +378 设置来源，`945852 → 51F090` 逐只登记。后续控制者和来源可以不同。 |
| 04、05、09、0C、0D | `942B3D` 的运动基准、`942C54` 的状态、`943511` 的运动轨迹、`943BCE` 及 `943D2A` 的生命和魔法值都按本体身份处理。 |
| 13、20、22、30 | `944433` 需要攻击者与受击者。`500840 → 943037` 写入并查找本体和目标，目标不存在时会清空选敌。`51CF90 → 9461A6` 按每行对象处理 AI 条件。`5007D0 → 94339B` 还要核对霸体消息所属的控制者。 |
| 33、34 | [原 8540 的攻击命令](gbl-hatchery.md) 可复核公共路径。`AFD5A0` 写行为来源和受体列表，`946928` 查找受体与来源。`AEDBE8` 发送的 34 含受体身份及控制角色号，省略了行为来源。`943177 → 4F90D0 → 7AC510` 对受体校验控制角色并执行命令。8540 用来核实公共字段和顺序，未将这条 ACT 加入脊椎。 |

## 项目发送顺序

[战斗对象收发](../../crates/game/src/dungeon/battle/peer.rs)把反射产生的 15 放在物件注销之前。[客户端](../../crates/client/src/characters.rs)逐包调用 [prepare_peer](../../crates/protocol/src/lib.rs)。原先队列只按 06 的对象号等待确认。刚接手的 603 可以在确认前发射又销毁光球，15 被来源的 06 暂留，17 按光球自己的身份提前发出。接收席此时还查不到光球，稍后只会收到创建。同样，延迟 16 后，子怪的首个运动或状态也可能先发。

[待确认队列](../../crates/protocol/src/peer/master.rs)沿用既有报文和解码器，按网络号与实例号共同匹配。

- 15 记录新物件，16 记录每一行。各自的后续消息、下一层创建、注销以及同席复用待注销编号的创建随原包等待。不同席位同号互不影响。子怪又提交 06 时，此后的消息跟随最近一次适用的委派。22 继续按行处理。
- 13、20 和 33 同时考虑还没创建的目标。33 保留整份受体列表，连续发往该列表的 34 随该行为排队。下一条其他操作终止这次关联，独立命令继续正常发送。
- 玩家或其他在场对象命中待创建的召唤怪时，只延迟这次命中及必要的来源注销。玩家接下来的移动和换状态仍立即发送。若频道撤销委派，放弃未登记的受体及其命中，对在场来源的注销重新检查它本身的交接状态。
- [罗特斯的第 14 槽](../../crates/game/src/dungeon/battle/lotus.rs)每次以独立的一行 16 创建 250、252 或 253。[祭司法阵](../../crates/game/src/dungeon/battle/act_summon.rs)的 48024 与 603 分用两个实例号，15 和 16 都保留祭司来源。元素 4 在法阵高度上增加 40 后生成雷沃斯。两条链均共用上述队列。

## 验证和边界

[协议测试](../../crates/protocol/src/peer/master/tests/spine_test.rs)覆盖确认前注销、嵌套创建和编号复用、跨席同号、拒绝及重复确认、单行和合并行召唤、法阵与子怪分别换主、行为来源或第二个受体尚未发布，以及撤销时玩家后续动作和独立注销。两行 16、多个 33 受体用来验证字段遍历，未据此推断罗特斯会合并发送。

[控制权和召唤来源](../../tests/test_monster_control.py)、[雷沃斯](../../tests/test_spine_wisp.py)与[攻击命令](../../tests/test_gbl_attack_command.py)在隔离环境中分别执行原版指令。16 的 CPU 测试从 `9457F8` 进入已创建对象的来源安装分支。23 项协议库测试和以下 8 项原版与资源检查通过。

```sh
CARGO_TARGET_DIR=target/spine-ai CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=1 cargo --config 'profile.dev.package.dnf-game.opt-level=0' test --offline --locked -p dnf-protocol --lib
PYTHONPATH=tools:tests .venv/bin/python -m unittest -v \
    test_monster_control.MasterControl.test_receive_master \
    test_monster_control.MasterControl.test_summon_owner_and_master \
    test_monster_control.MasterControl.test_boss_objects \
    test_spine_wisp.SpineWisp.test_receive test_gbl_attack_command
```

本次验证的是同一发送席进入对等广播前的顺序。另一条连接先送来子怪 06 的情形由[召唤物接收端](../../crates/game/src/dungeon/battle/summon.rs)暂存。跨连接、可靠与非可靠报文的实际到达先后未做双机实测。
