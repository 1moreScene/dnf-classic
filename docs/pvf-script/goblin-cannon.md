# 哥布林王国的炮弹召唤与同队机关

原档为 Citris-60 的 `Script.pvf`，版本 50325，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。下文地址来自 `raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。地下城 62 的 MAP 16108 为 `map/goblinkingdom/impossible09.map`，原 `[monster team]` 依次为 100、0。

## 第 0 行的 56507

`monster/newmonsters/goblinkingdom/goblincannon/goblincannon.mob` 的攻击动作槽 0 至 21 使用 Fire 和 Fire1 至 Fire21，槽 22、23 为 Die 和 FireReady。22 个发射动作合计 127 发，引用 25 份 PTL。Z 初速 300，重力 600，均未指定 `[landing type]`。以 Fire 为例，帧 9 在相对坐标 (28, 0, 87) 连发三枚 8347。各炮弹即使有 ATK，主体 ANI 也没有攻击框。对应 `passiveobject/actionobject/breakableobject/action/` 的行为如下。

| OBJ | ACT | 召唤怪物 |
| --- | --- | --- |
| 8347 | Goblin | 61513 |
| 8356 | GoblinStun | 61514 |
| 8357 | GoblinSleep | 61515 |
| 8358 | GoblinStone | 61516 |
| 8359 | GoblinHold | 61517 |
| 8360 | GoblinSpeed | 61518 |
| 8361 | GoblinRed | 61519 |
| 8365 | GoblinSlow | 61521 |

八份 ACT 都在自身 `[ZPOS] [<=] 1` 时依次创建 8554，召唤 60 级、队伍 100 的怪物，执行 `[DESTROY]`。8554 的 WarpCloud.act 在帧 5 销毁，云雾也无攻击框。

### 越过地面的一帧

`5EDFF0` 建立 `CNRDPooledPassiveObject`，虚表 `D4CB04`。运动块初始化见 `522430`。在 `523220…523457` 中，`93D260` 推进 PTL，足迹能通行后 `523287` 仍调用 `+B4 → 43E410` 检查高度。负高度引发 `+288 → 4AB330`，经 `+538` 和 `4A8E70` 的控制检查后请求 `+170 → 4ABA40 → 4A5DD0`。这一步发送 17h 并置位 `+1BC`。本帧 `4A8B4D → AE7840 → AE4FA0` 仍执行动作，Z 读取链 `4084A0 → 4A5D60 → 521AE0 → 4A23B0` 取 PTL 的 `+A8`，保留负号。

[原指令测试](../../tests/test_goblin_cannon.py) 的 `test_negative_height` 用同版编译器读取 8347 的原触发器。行为只保留原注销指令，隔离创建、召唤、时间、足迹检测、外部类型检查和网络写入。下表记录隔离环境向网络写入的请求顺序，未包含 15h、16h。

| PTL 年龄（毫秒） | 读到的 Z | 控制席请求 |
| --- | --- | --- |
| 1220 | 7 | 无 |
| 1234 | 1 | 33h 后 17h |
| 1240 | −2 | 17h 后 33h |
| 1300 | −29 | 17h 后 33h |

在 1240 毫秒把控制权关闭，两个请求都不发。此处没有断言正式联机环境中各种包的到达顺序。

项目的本机注销会立即清除实例。普通 PTL 在足迹放行且 Z 已为负值、当前 ACT 已开始时，先通过 `advance_action_events` 交付这一帧，再结束本机实例。已有落地方式、撞墙、碰人、专用类和无 ACT 的路径保留原处理。移动碰撞、直达命中以及 `[APPEND HIT]` 待结算时仍由对应处理程序完成注销。原档中同时含 `[APPEND HIT]` 和 `[DESTROY]` 的 8214、8498 由无 PTL 的行为创建，未观察到它们与此次跨地面路径相交。

`AEBD44…AEC1B1` 的无召唤阵分支在行为执行时取位置。项目在 15h 登记来源时仍核对 ACT。到触发帧才填写随来源变化的轴，绝对坐标和不继承的 Z 保留脚本声明。16h 继续校验来源、控制席、怪物、方向、等级、队伍、固定轴及其余参数，已接受的来源不能重放。接收席无需先推进至同一运动帧。[goblin_cannon_landing](../../crates/game/src/dungeon/battle/peer/tests/goblin_cannon_test.rs) 逐一驱动这 22 槽，在两个房间实例中核对每发炮弹、8554 和召唤记录，另拒绝改写 Z、队伍与重复投递。

## 第 1 行的 61520

`monster/newmonsters/goblinkingdom/dummytank/dummytank.mob` 的创建者在 (632, 256)，属于队伍 0。三个机关都用地图绝对坐标。以下数值为 ATK 原始物理伤害，实际扣血仍经过受体伤害计算。

| 动作 | 物件及打击时机 | 对象结束条件 |
| --- | --- | --- |
| LastAction | 从 (1400, 250, 0) 发出 4 个 8371。Fire1.ptl 横向速度 600，Spiner.atk 物理 1500，友方开、敌方关。 | PTL 寿命 5000 毫秒。 |
| LastAction2 | 45 组预警和 8349。Parachute.act 高度不大于 70 时创建 8370，SmallBoom2.atk 物理 2000，允许攻击友方。 | 8349 当场销毁。8370 的爆炸攻击框只在帧 1、2，末帧无框。未声明动作结束注销。 |
| LastAction3 | 4 组预警和 8366。ShootTrap_Stay.act 在角色距离不大于 100 时切自定义动作 0。ShootTrap.atk 物理 1000，允许攻击双方。 | 8366 声明 `[hp destroy] 1`、`[hp max] 20000`，未声明固定寿命。 |

预警 48012 由 `6CBD60` 更新。对 8370 的留帧，见 [test_pooled_last_frame](../../tests/test_monster_object_lifetime.py) 对 `4AAB70` 和 `+554` 的对照。未给无结束声明的机关追加统一计时器。

### 谁能受到机关攻击

`51D914` 检查受体控制权，`51D92A` 调用攻击物件的 `+248 → 4FED50`。资格分支 `4FEDBC…4FEE44` 先读 `+258` 自身开关，`+2B4 → 43EE00` 沿直接创建者取根对象。再读 `+260` 友方开关，受体字段 `+424` 可跳过友方过滤，见 [OBJ](obj.md) 中的 `4AD885`。同根且允许自击也能通过该分支。最后 `+268` 敌方开关仍独立生效。普通怪物生成的投射物和目标角色、APC 有不同的根对象。

`4FB700` 从 `+2B8` 取属性来源。混乱对 `111h` 角色目标不强制改敌。常规地下城走 `4FB7A1…4FB7BD`，通过双方 `+1D0 → 43E3F0` 读取当前队伍，继续由 `4FF2C0` 应用关系附加。物件创建时 `4AD9CE` 装入 OBJ 队伍，有直接父对象时 `944E75 → 4AA383` 复制父方队伍。`4FB7F0 → 4FA010` 仍检查交集，`4FEF15` 登记历史，`4FAF50` 提交 13h，`944736` 交给物件命中回调。

项目 `DungeonMap::hostile` 依据 MAP 队伍维护清房阵营，脚本友军仍由 `Monster::active` 参与更新。原本玩家路径把该阵营当作攻击许可，APC 路径直接排除同队，均可在读取 ATK 前误拒。现在普通物件对角色和 APC、需受体回报的 13h 路径都通过既有 `can_attack_with_source` 查实际队伍、属性来源与 ATK。攻击开关、受体参与及控制权、命中历史、场景判交、精灵和装置限制各自保留。本次没有改变角色主动攻击、怪物本体、寻敌和清房条件。

- `test_friend_permission` 在原版物件、怪物和角色虚表上执行资格分支、敌我比较和空附加容器。受保护整数读取做了隔离，覆盖同队许可、异队拒绝、同源例外和受体字段 `+424`。
- [goblin_trap_map](../../crates/game/src/dungeon/battle/peer/tests/goblin_trap_test.rs) 对原 MAP 三槽分别固定受体站位，在面左的第一槽和其余两槽确认对应物件的命中与实际扣血。`goblin_trap_character_and_apc` 分开更改木桩队伍和攻击开关，核对角色及 APC 正反例。`goblin_trap_report` 将木桩贯穿值改零以进入需回报的通用分支，拒绝冒认受体、关闭友方开关或重复投递的 13h。原始 8371 贯穿为 5000。
- 三个原指令及原档测试可用 `.venv/bin/python tests/test_goblin_cannon.py -v` 运行。战斗验证是项目本地回放，未包含原版实机、跨设备网络或自然 AI 选招频率。
