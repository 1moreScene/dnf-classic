# 第九阶段　技能归属与测试隔离

本阶段以第八阶段完成后的工作树为起点。目录表达实现归属，已有的 Rust 公开入口、测试模块名和 Cargo 测试目标名继续保留。本文使用的状态号、职业编号和数据来源沿用 Citris-60 证据。临时附层槽、触控快捷栏和拒收前检查描述本项目的实现。

## 如何查找一个技能

从 [六职业清单](phase6.tsv) 的「当前入口」和「当前消费点」进入源码。「入口」和「消费点」保留第六阶段初查时的定位。[收发清单](phase7.tsv) 记录直接调用方和消费者。每个职业用转职名或 `common` 作为第二层，技能目录保存入口、动作阶段、专属参数、收发和就近测试。职业目录顶层保留构造、职业状态、输入调度与跨技能回调。多技能共用的处理留在最近的公共模块。

| 职业 | 分工与入口 |
|---|---|
| 鬼剑士 | [普通鬼斩](../../crates/game/src/jobs/swordman/common/hard_attack/mod.rs)和[噬灵鬼斩](../../crates/game/src/jobs/swordman/soul_bender/hard_attack/mod.rs)共用状态 20。未学 6 时由 5 发出 `[0, 0]`，28 只解锁普攻取消。学会 6 时以 `[1, 0]` 进入蓄力。[动作分派](../../crates/game/src/jobs/swordman/attack.rs)按请求参数选择消费者。装载、输入、施法、状态和物件分到 [techniques](../../crates/game/src/jobs/swordman/techniques/) 下。 |
| 格斗家 | [身体接触](../../crates/game/src/jobs/fighter/common/contact/mod.rs)通过 BodyContactTarget 读取实际受体。[螺旋念气场](../../crates/game/src/jobs/fighter/nen_master/aura/)管理跟随和叠色。抓取复用同一套坐标换向。 |
| 神枪手、女神枪手 | [乱射与枪舞](../../crates/game/src/jobs/gunner/ranger/dance/)等两性共用的动作保留性别参数。[超温重火器](../../crates/game/src/jobs/at_gunner/launcher/overheat/)归女枪炮师。女机械师的 [G系扩张](../../crates/game/src/jobs/at_gunner/mechanic/g_extension/)和 [改装 : G-0战争领主](../../crates/game/src/jobs/at_gunner/mechanic/g0/)分别处理 95、96。[共用 G 系](../../crates/game/src/jobs/gunner/mechanic/gseries/)处理 79 至 81 的机体与归属。首发复用 g0_input_enabled，合体中继续核验 can_start_g0。 |
| 魔法师 | [职业回调](../../crates/game/src/jobs/mage/callbacks.rs)先检查请求，再撤销旧状态。[施法](../../crates/game/src/jobs/mage/common/caster/mod.rs)和[召唤](../../crates/game/src/jobs/mage/summoner/skills/mod.rs)分别检查法术动作和技能静态数据。 |
| 圣职者 | [驱魔师领域](../../crates/game/src/jobs/priest/exorcist/fields.rs)持有技能来源、参数快照和接收资格。[被动物件](../../crates/game/src/passive_object/exorcist_field.rs)管理身份、子件、碰撞和销毁。预警子件继续独立核验。 |

[PlayerCharacter](../../crates/game/src/jobs/player.rs)保留角色与共享状态。沿 [load](../../crates/game/src/jobs/player/load.rs)、[skill_install](../../crates/game/src/jobs/player/skill_install.rs)、[shortcut](../../crates/game/src/jobs/player/shortcut.rs)、[update](../../crates/game/src/jobs/player/update.rs)、[state](../../crates/game/src/jobs/player/state.rs)、[notifications](../../crates/game/src/jobs/player/notifications.rs)、[grabs](../../crates/game/src/jobs/player/grabs.rs) 和 [room](../../crates/game/src/jobs/player/room.rs) 可以分别追踪装载、安装、输入、更新、状态、通知、抓取和换房。[通用投掷](../../crates/game/src/jobs/common/throwing.rs)集中处理库存、请求、确认、重复冷却、投掷精通和收包。

## 共用能力与行为检查

- **续按**　街头风暴 77、死亡毒雾 64、千莲怒放 67、旋转扫把 98 由当前动作提供续按窗口。窗口内快捷栏使用 InputOnly，保留首发的冷却、材料和命令资格。见[触控输入测试](../../crates/client/src/touch_pad/tests/repeat_skill_test.rs)。受身蹲伏和意念驱动复用 ChargeInput 的键组匹配与末键复查，保留入队失败、重插和换房清理时点。突进取消复用可用性上下文和基础键开关。
- **拒收**　[施法动作解析](../../crates/game/src/character/casting.rs)在提交前检查准备与出手所用动作。远端零级初始星弹可以合法播放，召唤仍要求已学技能和修正后的动作值。[拒收测试](../../crates/game/src/jobs/mage/casting_test.rs)核对旧施法、读条、计时、命中停顿、位置、输出和附层。
- **附层**　预载复用 EffectAnimation::cached。[临时槽](../../crates/game/src/jobs/player/state_layers.rs)记录动作归属，撤销时调用 removeLayerAnimation。只有连续空尾槽可以弹出，中间槽保留原下标，后续临时动作优先复用。这样 C4 结束时不会移动散弹枪等后装入的缓存。中间空槽可保留已脱挂的动画直到复用或角色销毁。
- **物件与控制席**　[状态接收](../../crates/game/src/passive_object/peer/state.rs)按实例选出处理函数并核实参数，执行时复用选择结果。缺少引爆延迟的 C4 不能落入通用空参数路径。组队的加农炮、反坦克炮爆炸、弹药专家和 X-1 压缩量子炮使用[同一所有者查询](../../crates/client/src/dungeon/party.rs)，仍检查活动 APC 和控制席。墓碑雨通过 learning::load 获取技能表，沿用怪物自身的数据来源。
- **同号通知**　[74 号回归](../../crates/client/src/dungeon/equipment/tests/skill_effect_74_test.rs)通过 DungeonScene::receive 提交真实队员的忏悔之锤和不动明王阵通知，分别核对施法、身份、长度、重复通知及最终受体。再用 20609 与 406 的 AIC，在两个接收房间逐一重放同一控制席的 2Eh、05h 和 1Ah，仅一组在交付效果前先收退场通知。退场后仍能按控制席查到 APC，但八字节忏悔要求施放者在场，明王阵在离开施法动作后不再接受速度与拘束通知。

### C4 补装的触发条件

[技能安装](../../crates/game/src/jobs/player/skill_install.rs)按学习表中的编号装入缺失实例，然后用穿戴与临时来源重算等级。[枪手装载](../../crates/game/src/jobs/gunner/resources.rs)按散弹枪实例是否存在决定是否首次装入四层缓存，男枪还可从黑玫瑰特种战队分支装入。已有实例的等级变化不会重复创建这四层。

[角色详情与技能通知](../../crates/client/src/active_character.rs)可以带入新的学习表。[队友耐久变化](../../crates/client/src/dungeon/party.rs)重用当前详情，[APC 换装](../../crates/game/src/dungeon/battle/apc/items.rs)重用已学列表。单独改变耐久或装备等级修正没有引入新的技能编号。[男女枪回归](../../crates/game/src/jobs/gunner/spitfire/c4_layers_test.rs)主动安排了投掷前和投掷中首次补装，并再次投掷以核对槽位复用。正常实战中是否会恰好在投掷中首次收到该学习表仍未证实。

## 测试与工具

所有 Rust 用例和专用夹具使用 `*_test.rs`。生产文件只保留条件登记、测试构建需要的字段和在原事件时点调用记录器的代码。跨职业测试使用[纯模块索引](../../tests/skill_architecture/jobs/mod.rs)。[战斗测试入口](../../crates/game/src/dungeon/battle/peer/peer_test.rs)保留 peer::tests，角色候选、[基础房间](../../crates/client/src/dungeon/room_fixture_test.rs)和[游戏档案](../../crates/game/src/archive_test.rs)使用单独夹具。原有集成测试通过 Cargo 显式指定新文件路径。

游戏测试中原有 459 处同路径开档和另外 48 处等价写法改用 `crate::test_archive()`。该函数统一选择平台路径，每次仍取得独立档案。专测非默认来源、密钥和错误的用例保留其输入。

动作与受击命令在 [diagnostics](../../crates/client/src/diagnostics/) 中。开发构建及显式 probe 构建仍可运行，常规 packaged 构建不挂接这两个入口。

[公共源码索引](../../tools/skill_sources.py)从 crate、模块声明和 include! 追踪编译条件，向[全局函数](globals.md)与[成员方法](members.md)提供统一的调用范围。测试模块前后、单条语句、结构字段、工具和平台条件分别校验。历史程序按冻结的源码、注入位置和摘要复核。当前源码由[第九阶段检查](../../tests/skill_architecture/phase9.py)检查命名、目录、挂载和目标。运行方式见[回归说明](../../tests/skill_architecture/README.md)。


## 拆分时重新核实的夹具

开工版和迁移版使用同一批数据与输入，逐项复现了下列旧失败。修正只涉及测试及说明。

| 用例 | 依据与校验 |
|---|---|
| [装备混乱](../../crates/game/src/dungeon/battle/peer/battle_summons_test.rs) | 20h 的发送对象是怪物，目标可以是角色。[转发夹具](../../crates/game/src/dungeon/battle/peer/battle_contacts_test.rs)逐次比对发送席当前选敌、完整身份、控制席和接收结果。原样本在 3008 毫秒退至 X=415，与 X=621 的目标分离。测试改用同位置的种子 20，8352 毫秒实际命中。仍验证受击时的混乱、错席、重复报告、首击归属和死亡贡献。 |
| [绿都震击](../../crates/game/src/dungeon/battle/peer/tests/grozni/natural_test.rs) | 保留实际施放、事件树、冷却、震击和原物件 8026 的校验。[随机抽样次序](../pvf-script/fortress-grozni.md)复核后采用独立的正反样本。 |
| [怪物 MP 伤害](../../crates/game/src/dungeon/battle/peer/battle_monster_test.rs) | 4C1D5B 的延迟分支遵循 [reports_hit_damage](../../crates/game/src/attack.rs)。以同种子的普通攻击核实伤害量，分别检查两种吸取配置的 MP 延迟扣减记录、归属、最终 HP 和 MP，且不发即时 HP 伤害报告。 |
| [已挂载音效](../../crates/client/src/audio/audio_test.rs) | 原版和运行包 S_BOXER_LOOP 均指向 sounds/char/priest/effect/sboxer.wav。原文件 46 字节，SHA-256 为 `48f304b4730189540fb9a2b9c8d05d6aba5e55b1375efbd9e2ef28ed544a9743`。核对单声道 16 位、恰好一帧、数字静音及零循环延迟。保留 COKE_BUTTON 的独立检查和其余样本的非静音要求。 |
| [洛兰步行](../../crates/client/src/dungeon/benchmark_room_test.rs) | 保留选敌前待机、重复更新和两轮主体动画，加入巡游检查时点与同格断言。按[追击模式的实际速度](../pvf-script/ai-act.md)对照 854×480 画面中的 IMG 索引和脚底投影。 |
| [树精丛林机关](../../crates/client/src/dungeon/combat/jungle_device_test.rs) | 从受体控制席的 13h 核对机关子物件和目标身份。按[独立击杀的结算时点](../pvf-script/jungle-map.md)分别检查爆炸 1070 的即时 14h 和地火 40006 的延迟扣血。三种机关均通过客户端命令 42、频道通知 38 和客户端开门检查。 |

## 回归结果

| 范围 | 结果 |
|---|---|
| 工作区测试 | 比较 17 个目标的完整名称，原有 3,208 项均保留，新增 7 项。首跑 3,163 项通过，6 项失败，46 项按原标记忽略。六项在开工版逐一复现。修正夹具后按完整名称复测相关项，合计 3,169 项通过，46 项忽略，无遗留失败。最终程序另将六项旧失败与七项新增用例一起复核，全部通过。 |
| 结构与构建 | 六职业、测试隔离、模块挂接与调用清单检查通过。六类错放样本均被拦截。所有目标和特性、Rust 文档测试、macOS packaged 编译及实际依赖检查通过。 |
| 原版资料与输入 | 34 项 Python 回归通过。涵盖源码归属、鬼剑士、女枪炮师、波动眼、乱射与枪舞及状态表现，包含实际调用 Rust 和离屏绘制的入口。 |
| 固定回放 | 280 条轨迹共 18,634 帧，724 条声音、5,178 条绘制、2,061 条消息和 772 张 854×480 宽屏图均与开工版一致。 |
| APC 双席 | 4 个主要场景与 7 个共用场景逐一执行 66 条组合输入和 3 条起跑距离对照，共 759 条。两席生命、预期技能顺序及注销均通过。未跑此次范围外的全表及双塔穷举。 |
| 本机双端 | 自由时序 15 组第一次有效记录中 13 组直接通过。G 系与白虎补录通过。蓄念炮与落花掌在不同地图的物件销毁与回站立顺序不同，两次录制分别对照两份同地图历史记录，均通过。5 组实战取得有效命中，共 14 次实际扣血，含 3 次跨席结算。 |
| 双端固定采样 | 4 组、2,008 个席位帧与 152 条事件通过动作及事件检查。对第八阶段主记录 28/32 张图相同。其余 4 张属于蓄念炮控制席，与同随机调用序列的第七、八阶段历史样本一致。 |

详细日志和逐项汇总保存在本机 `artifacts/skill-architecture/phase9/verification.md`。双端记录包含登录超时重试、首次膝撞未接触的还原及主样本差异。未做手机、Windows、公网或原版客户端现场验收。
