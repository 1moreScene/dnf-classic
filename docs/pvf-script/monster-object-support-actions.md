# 七个攻击槽的油瓶、吸血圈和扬尘

[522 槽复查表](evidence/monster-object-followups.tsv)中，下列七项在两组回放里均无物件攻击框、物件命中或召唤记录。**七项都有其他扣血来源，所查生成物全部退场。** 单独按物件无攻击框筛选还会选出第 89、403 项，两者的 30514 已有物件命中和扣血记录，另行核对。

## 逐槽结论

序号沿用复查表的首列。MAP 行、攻击槽和帧从 0 起算。两组均按原槽发动，第一组用[首轮登记场地](evidence/monster-object-lifetime.tsv)，第二组借 MAP 14 第 2 行。表中两列次数为各 5 次回放里角色结束时 HP 下降的次数，不能归到单个 OBJ。第 242 项的第一组本身就是隔离场地。

| 序号 | MOB、攻击槽 | 第一组 MAP / 行 | 第一组 | 第二组 | 原档中的扣血来源及物件职责 | 最后一次见到物件时的年龄（毫秒） |
| --- | --- | --- | --- | --- | --- | --- |
| 153 | 50034 油桶欧力克，1 | 5005 / 2 | 4 | 4 | 投掷本体有攻击框。30323 落地留 30322，油迹受火属性攻击后才能派生攻击 | 30323 为 740，30322 为 11460 或 11470 |
| 231 | 56113 魔剑阿波菲斯，1 | 6802 / 0 | 5 | 5 | EvilEdge1 的横斩本体，8637 为挥斩扬尘 | 600 或 610 |
| 242 | 56123 魔剑阿波菲斯，1 | 10 / 0，隔离 | 5 | 5 | EvilEdge 的横斩本体，另有出血声明，同用 8637 | 600 或 610 |
| 290 | 56801 暴戾搜捕团祭司诺比斯，2 | 7104 / 3 | 5 | 5 | 角色受范围 HP 附加影响，8260 显示吸血圈及末动作 | 主体 5100，末动作 460 或 470 |
| 326 | 61110 章鱼怪骑乘者，1 | 13026 / 3 | 4 | 4 | 加速冲刺本体，8209 为短时扬尘 | 300 |
| 338 | 61126 散漫的拉克西斯，1 | 16203 / 1 | 5 | 4 | 俯冲本体用 MoveAttack.atk，8574 为近地扬尘 | 500 或 510 |
| 339 | 61126 散漫的拉克西斯，4 | 16203 / 1 | 5 | 4 | 俯冲本体用 MoveAttack1.atk，同用 8574 | 500 或 510 |

## 原档与退出条件

### 第 153 项

`monster/magma/oilsellerolrek.mob` 槽 1 使用 `Animation_OilSellerOlrek/ThrowAttack.ani`，第 3、4 帧有攻击框，配 `OlrekThrowAttack.atk` 的物理武器攻击。原入口 `7E61D0` 取 MOB 的 `[int data] 20 30323 10` 中的 30323。以下文件均在 `passiveobject/monster/magma/` 下。

* `OlreksRedOilFlask.obj` 有 `OlreksRedOilFlask.atk`，但 `../../ThrowItem/Animation/RedOilFlask.ani` 两帧都只有受击框。投射用 `Particle/RedOilFlask.ptl`，直线 X 速度 300、重力 700、落地方式 `[vanish]`。原工厂 `617583 → 5F0580`，虚表 `D559EC`。控制席的 `4AAEF2` 发现运动块 +34 返回 0 时，`4AAEFF` 请求注销。+168 的 `6B7000` 按 `6B70B0` 读出的 `30322 0` 生成后继。
* `OlreksRedOil.obj` 经 `617549 → 60AA60`，虚表 `DA1B3C`。主体 `RedOilDummy.ani` 和独立显示的 `RedOil.ani` 都无攻击框。`6B8303…6B8329` 读取 +880 指向的显示动画结束位，未请求过才调用 +170。显示动画总长 11480 毫秒，主体单帧 10000 毫秒。十次回放均未点燃，油迹均随显示动画退出。
* 火属性接触另有入口。`6B8540` 保存投放者并转队伍 201，`6B83A0` 筛火属性，`6B7FC0` 从 40002、40003、40006 中选取派生物。见[熔岩穴](underfoot.md)和[油迹判交](gent-outer.md)。[已有双席用例](../../crates/game/src/dungeon/battle/peer/tests/underfoot_test.rs)的 `underfoot_oil_monster_fire_peer` 检查火弹命中油迹、原投放者、派生数量和拒绝重放。此次单槽未覆盖二次点燃后每种火焰对角色的伤害。

### 第 231、242 项

`monster/newmonsters/screamingcave/` 下分别为 `eviledge1/eviledge1.mob` 和 `eviledge/eviledge.mob`。各自 `Action/AttackSide.act` 的主动画 `Animation/AttackSide.ani` 第 3 至 9 帧有攻击框，附层 `Animation/Effect/AttackSide.ani` 无攻击框。两份 `AttackInfo/Attack.atk` 都启用物理武器攻击，56123 还写有 `[damage] 100` 和 `[bleeding] 70 5 5000 9000`。整场 HP 差值未拆分出血份额。

第 4 帧两者都在相对位置 `80 0 -50` 创建 `passiveobject/actionobject/monster/screamingcave/SlashDust.obj`（8637）。`Action/SlashDust.act` 播放 `WIND_THROW`，第 0 帧设 X 速度 50，`TurningBack.ani` 共 10 帧 620 毫秒，无攻击框。OBJ 声明 `[on end of animation]`，原更新检查动画结束位。

### 第 290 项

`monster/newmonsters/grim_priest/grimpriest_nubelus/grimpriest_nubelus.mob` 的 `[action list]` 槽 2 是 `Action/bloodsucking.act`，对应 ATK 为空，主动画和三份附层均无攻击框。第 1 帧对角色执行 `[HP APPENDAGE] 1000 400 [ENEMY TEAM] [%] [HP MAX] -1 500`，第 10 帧返回第 1 帧，满 5000 毫秒跳到第 11 帧。原 `AF7F14 → AEF727` 读取参数与来源，`579700` 替换同来源附加，`5E8740 → 578EA0 → 578430` 做范围检查，`5E879E` 要求经过时间大于周期。见[范围扣血](monster-attacks.md#抓取追加命中和范围扣血)。本批每次 HP 减少 60000，记录的是整场总量。[圈内外对照](../../crates/game/src/dungeon/battle/peer/tests/monster_audit_test.rs)的 `monster_salvo_aura` 在怪物离开攻击动作时停表，单独记录攻击期间的周期变化。

第 0 帧在 `40 0 90` 创建 `passiveobject/actionobject/monster/grim/priest_noirfera/BloodSucking.obj`（8260）。`blood_ball_start.act` 第 4 帧切到 `blood_ball.act`，其中 `blood_normal.ani` 循环。怪物第 12 帧选择 8260 执行 `[DESTROY]`，`4ADA00…4ADB66` 另建 `blood_ball_end.act` 的末动作，主动画 6 帧共 480 毫秒。三段共 18 份主、附动画均无攻击框。OBJ 另设 `[time limite] 10000`，十次正常施放都先经过第 12 帧。两条 8260 记录分别对应起始实例和独立末动作。

### 第 326 项

`monster/newmonsters/goblin/tentaclerider/tentaclerider.mob` 槽 1 的 `Action/SpeedUp.act` 进入时附加 4000 毫秒移动速度 +20%，第 5 帧沿朝向将 X 速度设为 300。此帧 `Animation/Tentacle/SpeedUp.ani` 有攻击框，`AttackInfo/Attack2.atk` 启用物理武器攻击并设 `[damage bonus] 20`。同帧创建等级 45 的 `passiveobject/actionobject/common/Dash_Dust_Small.obj`（8209）。对应 ACT 只播放同名 ANI，三帧各 100 毫秒，无攻击框，OBJ 使用 `[time limite] 300`。

### 第 338、339 项

`monster/newmonsters/flydragon/serimalion/real_serimalion.mob` 的槽 1、4 均引用 `Action/Dash.act`。主动画 `Dash.ani` 和附层 `DashEffect.ani` 第 0 至 3 帧都有攻击框，槽 1 的 `MoveAttack.atk` 写入浮空 460，槽 4 的 `MoveAttack1.atk` 写入浮空 230。第 3 帧声明结束后转攻击槽 2。

同一 ACT 在自身 Z≤40 时限一次创建 `passiveobject/actionobject/common/oli/DragonDust.obj`（8574）。`Action/Dust.act` 第 4 帧播放 `WINDMILL_HIT`，第 9 帧对自身执行 `[DESTROY]`。无攻击框的 `Dust.ani` 总长 670 毫秒，第 9 帧从 520 毫秒开始。原程序在这里已触发销毁，不必等待全片结束。

## 复核方式与范围

* 对照 Citris-60 原 `Script.pvf`，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。经 `monster.lst`、`passiveobject.lst` 取实际路径，按相对引用展开，使用[独立 ANI 读取器](../../tests/reference_ani.py)逐帧区分代码 14 的受击框和 15 的攻击框。
* `raw-exe/DNF.exe` 基址 `400000`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。用[原指令夹具](../../tests/reference_passive_action.py)运行 `610710` 至分配调用，8637、8260、8209、8574 都返回 `610BEA`，对应 `5EDFF0`、虚表 `D4CB04`。四者的 +248 为 `4FED50`，本次查到的 ACT 均无 `[APPEND HIT]`。
* 隔离执行 `4AAE90` 中的 `4AAB70`，给定 +554 的模式和外部时钟。模式 0 的 `4AAB9D` 查 ANI +168 的 20h 位，置位才请求销毁。模式 2 的 `4AABF7` 比较经过时间和 +5B4 的限时，300、10000 毫秒等值均不触发，各多 1 毫秒后 `4AAD47` 调用 +170(0)。对 30323 给定运动块存活位，只有控制席且失效时请求销毁。对 30322 给定显示动画结束位和 +1BC，结束且未请求时才调用。上述检查均在 `4ABA40` 记录入参，未执行实际联机发送。
* 对 8574 复用[原 ACT 编译与容器装配](../../tests/test_ridge_snowball.py)，由 `AE4FA0` 输入第 8、9 帧。控制席仅第 9 帧写入 33h 的触发器 0、行为 0 并请求 `4ABA40(0)`，观察席第 9 帧无请求。网络写入和销毁入口由夹具记录。
* [逐槽回放](../../tests/test_monster_object_followups.py)的全量入口为 `MONSTER_OBJECT_FOLLOWUPS=1 .venv/bin/python tests/test_monster_object_followups.py Followups.test_slots`。读取 `target/mob-skill-audit/followups/samples.jsonl`，按 `index`、`slot` 对表。[采样器](../../crates/game/src/dungeon/battle/peer/tests/monster_audit/object_lifetime_test.rs)按实例取最后与首次见到的时刻之差，离散采样会早于实际销毁。70 份回放共 90 条生命周期记录，`boxes`、`active`、`history` 和 `live` 均为假。此处验证指定槽发动后所见行为，未检验自然选招概率或原客户端实机联机。
