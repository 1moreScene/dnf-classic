# 燃烧之赫拉的灼伤动画

死亡之塔第 8 层的火焰原图有六帧。旧实现遇到高灼伤抗性或高火抗，直接把状态已用时间设成持续时间。每次战斗更新都会立即移除灼伤，随后赫拉又给自身施加灼伤，于是火焰始终显示第 0 帧。修复点在公共灼伤的计时和结算。

## 本地证据范围

使用 Citris-60 PE32 的十六进制虚拟地址，基址 400000。原包与项目宽屏档逐条核对。MAP 的宽屏摆放有变化，以下两份 MOB 和火焰 ANI 字节一致。

| 文件 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60 的 `Script.pvf` | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 宽屏 `dnf-client/Script.pvf` | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| 50033 `monster/magma/burninghella.mob` | `163107ede39f1ad74a3ac3cdd489e74034ceea4002d2e94091305cd7fd3cf48e` |
| 50501 `monster/magma/tower_burninghella.mob` | `ea076113657a7aa656a9431b0629b83467d60cc3d4f9dd2ab63cb13bda81df84` |
| `common/activestatus/animation/activestatus_burndamage_effect.ani` | `5caa70e0aebe71b6b80f77a8844ec73f41ba0f8a753095e72638afbddcdd2242` |
| `sprite/common/activestatus/activestatus_burndamage_effect.img` | `86a46d17cf0de4e34de30666660d2a42b96f59989d7c87bf069086c53c3b47a2` |

`map/deadtower/008f.map` 的七条固定普通怪物中，零基序号 2、4、5 是等级 50 的 50501。宽屏的三个落点为 (328,248)、(715,263)、(836,265)。50033 和 50501 的 `[fire resistance]` 与 `[burn resistance]` 都是 1500，`[int data]` 都是 2、5、10、100、1、3000。`[etc motion]` 中的 Bite 和 ReleaseBite 是撕咬动作。

## 自灼与传播的生命周期

1. CNBurningHela 在 838EA1 经 +430(9) 取灼伤槽，838EB3 的 +8 检查活动位。已有灼伤直接到 839024。仅在缺少时通过 +1D8 读 MOB 参数，838FA6 压入 3B9AC9FFh，838FBD 经 +42C 调 4C4000。以自身为来源，等级 10，时长 999999999 毫秒，参数为 0、100、1、3000。直接安装不经过概率判定和 0E 请求。见[怪物更新](../../crates/game/src/dungeon/battle/magma.rs)。
2. 52A2D7 至 52A2F1 初始化宿主累计量和飘字节拍。52A315、52A31A 至 52A336 为传播另建时钟，用参数向量 +18 的第四项设置间隔。52983D 以状态号减一查表，529C84 指向 529880，随后调用 528010。52801A 至 52802E 检查暂停和活动位。52803D 至 5280A5 从受体 +368(3) 取火抗和灼伤抗性，分别含倍率和截断。
3. **灼伤抗性大于等于 100 或火抗大于等于 150** 时，5280AD 或 5280BD 直接转 5282E7。宿主扣血和飘字段 5280C3 至 5282E1 不执行，5282E9 仍调 5274A0。5274C4 经 4A8E70 检查本机控制权。527522 至 527556 到达间隔才重置传播时钟，含相等边界。
4. 529887 回到 529B5D 的公共计时。529BEA 至 529BF4 检查实际时间是否达到该条持续时间，到期才经 529C23 至 529C4B 的 +10 和 525A20 解除并移出记录。外部主动解除和暂停独立处理。[公共状态推进](../../crates/game/src/character/active_status/update.rs)按此分开宿主伤害、传播和到期，犬人哈多等同槽消费者也遵循此规则。
5. 本机控制端通过[即时攻击](../../crates/client/src/dungeon/party_hit.rs)收集灼伤攻击，按队伍开关、距离、目标抗性和命中资格筛选，仍由 48039 走 15h 创建、13h 命中和 14h 伤害确认。接收端推进自己的状态动画，不另发传播。具体资格和归属见[公共异常状态](../resources/active-status.md#伤害与组队)。

## 实例、尺寸与绘制

- 5249D4 按槽号查表，525090 指向 524C97。524CB6 从 D2C6B8 取上表中的 ANI，524CBD 调 ADE260，524CC3 存到状态槽 +8。此分支只有一份循环 ANI。没有给常驻火焰附加 PTL。成功撕咬等接触另有 8393A0 的 30320 爆炸及粒子，见[熔岩穴](underfoot.md)。
- 52A399 仅在初次安装时向下执行，52A3A6 重启动画。52A3AB 至 52A3F0 经 +394 取[待机主体](monster-height.md)，AD8030(0) 选首帧。图像 +1C、+1E 是裁剪后的宽高。52A40D 至 52A44B 分别乘 D1BBAC 的 1.5、当轴帧倍率和 D15FF4、D2D02C 的单精度倒数 1/100、1/141，写回单精度。52A44E 至 52A47C 对每轴取上限 1。52A487 调 AD7B20 写整个实例和当前缓存。赫拉待机 `monster/magma/animation_burninghella/stay.ani` 的首帧取 `BurningHella.img` 的 0，原包 `sprite_monster_magma.NPK` 序号 1，裁剪尺寸 47×107。原指令得到横纵倍率位型 3F347AE1、3F800000，约为 0.705、1。
- 4A6FB1、4A72AF 分背面和正面遍历，怪物在 5052ED、505306 经 4C9F20 到 +38。5264AE 查 526CC4 表，槽 9 到 5265AC，背面不提交。5266A1 至 5266BD 对 +8 调 ADABE0 和 AD9230，使用受体屏幕坐标，最后一参为零，左右朝向都不翻转。5265B9 至 52669F 另有受体颜色处理，本次未核实整套主体变色与其他叠色的优先级。
- 火焰 ANI 声明 `[LOOP] 1`、`[SHADOW] 0`。六帧图号 0 至 5，位置 (−82,−174)，每帧 `[DELAY] 100`、`[INTERPOLATION] 1`、`[GRAPHIC EFFECT] 2`。原包 `sprite_common_activestatus.NPK` 序号 0 与项目 `active_status_sprite_common_activestatus.npk` 序号 0、`dungeon_monster_actions.npk` 序号 12 一致。逐帧解码确认六套不同的像素。
- [战斗更新](../../crates/game/src/dungeon/battle.rs)先经 `advance_equipment` 推进状态再经 `advance_magma` 检查赫拉。[状态表现](../../crates/game/src/character/active_status/effects.rs)从首次安装的时间起建一份 `CNRDAnimation`，用 `setImageRate` 和 `ProcAnimation` 保持实例倍率与时钟，最后一条状态结束时撤销。[房间更新和绘制](../../crates/client/src/dungeon/combat.rs)与[角色和 APC](../../crates/client/src/actor_view.rs)共用首帧测量。房间把当前坐标、朝向、时间和粒子场景交给 `advance_visuals`。灼伤走 ANI 分支，经[投影](../../crates/client/src/actor_view/status.rs)和 `sync_game_animation` 提交前景。

## 复查

[Python 隔离测试](../../tests/test_tower_actor_frames.py)执行 529810 到分支入口，抗性在 99/100、149/150 和 1500 取样，检查 2999、3000 毫秒。它用外部时钟和虚接口输入，未执行实际网络与图形驱动。投影测试仅记录 AD9230 参数，倍率测试执行 52A3AB 至 52A48C 和 AD7B20。运行 `.venv/bin/python -B tests/test_tower_actor_frames.py -v` 可重复核对。

[控制端与接收端](../../crates/game/src/character/active_status/active_status_test.rs)检查免伤、普通伤害、传播边界和到期。[犬人哈多](../../crates/game/src/dungeon/battle/peer/tests/hakudo_test.rs)检查变身自灼和受击解除。[宽屏房间测试](../../crates/client/src/dungeon/tower_actor_test.rs)用第 8 层实际 MAP 记录创建七只怪物，观察三条独立时钟、图层和像素差异，预备楼层只通过通知推进。可设 `DNF_TOWER_ACTOR_PREVIEW` 为已经存在的目录保留 854×480 画面。该回放不覆盖原客户端联网实战。

本次 `monster_fire_animation_resistance`、`underfoot_hela_native`、`hakudo_dog_lifecycle`、`status_projection_temporary_contact` 和 `monster_fire_animation` 均通过。实测三个实例均在房间第 1 毫秒安装，期间各保留一条灼伤记录，开始时刻不变。下表是对应的前景 ANI 及场景图号。每次绘制后都在相同场景关闭三层火焰复绘，确认火焰确实改变了目标画布。

| 施加灼伤后经过的毫秒数 | 0 | 50 | 150 | 250 | 350 | 450 | 550 | 650 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 三只赫拉各自的图号 | 0 | 0 | 1 | 2 | 3 | 4 | 5 | 0 |
