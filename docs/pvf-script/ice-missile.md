# CNIceMissile 冰刺

本机 Citris-60 的 `Script.pvf`、`raw-exe/DNF.exe` 为依据。EXE 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文地址使用这份 32 位原映像的虚拟地址。工厂映射见 [passive-lifecycle-exe.json](evidence/passive-lifecycle-exe.json)，创建及运动包见 [passive-playback.md](passive-playback.md)。

## 发射与归属

| 怪物 | 发射源 | 传给物件的参数 |
| --- | --- | --- |
| 3 青哥布林 | `Monster/Goblin/SeaGab.mob` 的 `[throw attack]`，槽 0，`[throw frame]` 2，单发 30057 | `[power]` 0 |
| 8、1021 | `84EE10` 在槽 0 帧号大于 2 时经 `+6F0` 到 `84E770` 发射 30058，`84F073` 重置发射标记 | `84E7A6` 读取怪物实例 `+301C` 的等级参数 |

两条路径都在本体正前方 20、同 Y、高 60 发射，使用 `PassiveObject/Common/Particle/IceMissile.ptl`。X 轴直线速度 200，Z 轴正弦振幅 5、周期 1600，变化周期 1000，往返变化，寿命 1500 毫秒。

发射控制席通过 `4FA610` 发送 15h，`4FA848 → 93CFE0` 按掩码传运动数据，接收端 `944F0D → 93CDB0 → 521F20` 还原物件。`dungeon/battle/summon.rs` 和 `vehicle.rs` 沿用创建者、发射席、网络号和对象号。30058 还要核对本次动作的等级和朝向。两份装饰粒子由本地物件各自推进，无独立攻击身份。

## 原生工厂与攻击

`610710` 对 30057、30058、30262、30265 进入 `616FD9`，对 42001、42002 进入 `618767`。两处分配都调用 `5EEF60`，它调用 `49C040`、写入虚表 `D50A74`，再把构造参数传给 `6BAD30`。

`6BADDB…6BAF4C` 通过 `+1D8 → 43E640` 读 OBJ 的 `[int data]`，缺项取零。以首项减一为区间长度，创建等级减一为位置，`BC7400` 分别对下标 1 和 2、3 和 4、5 和 6 的值插值。结果写回攻击力、首个异常的概率和等级，最后一项经过 `C5C294` 截断。与 `6BEED0` 的雷电共用 `factory::interpolate_attack`，其余 ATK 字段不变。

| 编号 | OBJ、ATK | 计算结果 |
| --- | --- | --- |
| 30057 | `SeaGabIcicle.obj`、`AttackInfo/SeaGabIcicle.atk` | `40 0 0`，固定攻击力和首异常概率均为 0，开启武器伤害。命中音 `ICICLE_HIT` |
| 30058 | `FlagSeaGabIcicle.obj`、`AttackInfo/FlagSeaGabIcicle.atk` | `40 0 0 1 40 1 20`，例如参数 21 时冰冻基础概率 21、等级 10。冰冻持续 2000 毫秒。命中音 `ATK_WATER` |

两种攻击都是水属性魔法武器攻击，推力 50、浮空 10，OBJ 穿刺力 50。`IceMissile1.ani` 的 8 帧均含一个攻击框 (-22, -8, -10, 49, 16, 20)，附层的 15 帧和五份单帧粒子均无框。战斗更新将物件的攻击框与本地角色的受击框求交，登记同一受体的命中历史后，经 `monster_projectile` 与 `Monster::strike` 结算武器伤害和异常。固定攻击力为零的冰刺仍有武器伤害。

## 附层、声音和粒子

1. `6BAD6D → +104 → 4A8C30` 在第 1 层挂第一份 ETC 动作 `IceMissile2.ani`，这份动画无攻击框。`6BAF76` 把 `ICICLE_CREATE` 写到 `+7C8`，首次更新由 `4AAE9F` 播放。
2. `6BAD96`、`6BADCE` 分别把 `DCA9E0`、`DCA968` 两条路径和本体交给 `456850`，将两个 CNRDParticle 实例保存在 `+87C` 和 `+880`。`IceMissileParticleLight.ptl` 使用三份 Light 动画，频率 40、标称寿命 700、随机范围 60、重力 30、速度 100 至 200。`IceMissileParticleTail.ptl` 使用两份 Tail 动画，频率 12、标称寿命 500、随机范围 30、速度 220。两者的创建范围均为 5 × 5 × 5。
3. `+194 → 6BAC30` 先更新主体 `4AAE90`。随后每轮读取 `+CC` 和当前 XYZ，面右时 X 减 15，面左时 X 加 15。`6BACB7 → +28 → 450D40` 设置发射点，`6BACC2 → +5C → 93BDA0` 抽样。创建者保存在 `+128`，`93BE67` 读取创建者朝向。`6BACD9 → 520160 → 51F090` 将每一批交给场景。
4. 游戏端 `advance_projectiles` 经 `ParticleScene::advance_motion_emitters` 分别推进两份时钟。已发出的粒子留在场景按自身 PTL 退场。客户端 `town.rs` 将 `Visual::Animation` 的位置、动画时钟、方向、缩放和透明度交给通用绘制器。主体、附层使用 `Common/CommonEffect/IceMissile1.img` 和 `IceMissile2.img`，五种粒子共用 `Common/CommonEffect/Water.img`。

## 验证范围

`tests/test_ice_missile.py` 执行固定 EXE 的工厂、构造函数及双向更新。保留原等级表读取、插值、写入、位移和循环，隔离堆分配、资源加载、声音名复制、粒子抽样和提交。Rust 测试 `charnak_ice_missile_` 读六份真实 OBJ，覆盖攻击参数、附层、创建音、两侧粒子和自然回收。接触测试在 9208 行 1、5605 行 0、9001 行 4 分别进入槽 0，给角色预留生命并降低回避，核对 30057、30058 在场、武器攻击开关、首异常概率以及实际扣血。另有 `monster_salvo_peer` 重放 8、1021 的发射与接收，校验错误等级、方向、运动和重放。上述本机验证未覆盖两台设备实联、人工听感和原客户端逐像素对照。
