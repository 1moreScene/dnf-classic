# 第七阶段补查　冰墙粒子、G 系和冰墙观察帧

在本机两席的这两组输入下，**72 与 75 次抽取、G 系的 25 与 21 次变化、冰墙的 6 与 7 次变化均可在开工版和最终版分别复现**。改变登录先后或真实数据报的交付时点就能切换结果。没有发现第七阶段改变这些技能的创建、参数、发射次序或接收判定。原自由时序比较仍保留失败，详见[第七阶段验收](phase7.md)。

## 1　冰墙场次的零时刻

记录中的 0 是测试驱动写入的时刻。它覆盖登录、走过街道、换区、进入首房和双方第一次一起返回 Ready。冰墙在 400 毫秒按键，1400 毫秒才提交本体。

使用同一份开工版程序、同一份最终版程序各做两次，独立隔离 MySQL、频道和回环端口。只改变观察席客户端启动的实际间隔。两份登录事件文件的 SHA-256 各自固定，双方进图后仍按相同输入每次推进 40 毫秒，沿用原 flush 交付条件。

| 观察席启动间隔 | 开工版 | 最终版 | 观察席实际收到的队友区域 | 之后的抽取 |
| --- | ---: | ---: | --- | ---: |
| 0 毫秒 | 75 | 75 | 城镇 1 的区域 0、区域 2 | 各 56 |
| 2400 毫秒 | 72 | 72 | 城镇 1 的区域 2 | 各 56 |

这两个间隔是本轮输入，不能当作可见性阈值。决定因素是区域内是否安装了队友的实例，以及该实例是否在待机时经过外观更新。

- [TownScene::receive 和 install_user](../../crates/client/src/town/presence.rs#L211) 处理 USER_AREA 或 AREA_USERS，按当前城镇、区域、身份产生或移除可见玩家。两席同时启动的两场，观察席在区域 0 收到队友的 USER_AREA。延后启动的两场，在区域 2 首次从 AREA_USERS 看见队友。
- [CharacterFlow::update_page](../../crates/client/src/characters.rs#L5491) 经 [TownScene::advance_particles](../../crates/client/src/town.rs#L850) 遍历可见者，交给 [Effects::load 和 advance](../../crates/client/src/appearance/career.rs#L179)。职业与转职为 (3, 1) 的队友加载 `character/mage/effect/particle/elementalmaster.ptl`。移动清掉时钟，待机首次绑定时才创建。
- 同时启动时，区域 0 的场景时钟为 6000，队友脚底为 (785, 158, 0)。第 55 次抽取出自 [ParticleScene::emitter](../../crates/game/src/particle_scene.rs#L1070) → [Emitter::scene](../../crates/game/src/particle.rs#L103)，设置倍率刷新周期。初始发射额度为 1。随后 `emit_attached → emit_following → emit_directed → Emitter::advance_into` 执行 [sample → offset](../../crates/game/src/particle.rs#L352)，区域宽度为 [25, 0, 0]，只有 X 轴抽取一次。最后按 [randomize 选素材](../../crates/game/src/particle.rs#L292)，即使只有一项 ElementalMaster.ani 也会抽取。这三次都经过 `ParticleRandom::next_value → next_time_random`。延后启动时没有这次调用。

| 实际抽取来源 | 同时启动 | 延后启动 |
| --- | ---: | ---: |
| 区域 0 的 rayground.ptl、rays.ptl 六个发射器 | 6 | 6 |
| 初次地图推进，六批各八次 | 48 | 48 |
| 区域 0 队友元素师首次发射 | 3 | 0 |
| 区域 2 的地图发射器及队友外观 | 6 + 3 | 6 + 3 |
| 首房地图发射器及队友外观 | 6 + 3 | 6 + 3 |

地图入口为 [MapScene::load_in_scene](../../crates/client/src/town.rs#L320) → `emit_map_object → CreateParticle → emit_at_position`，再由 `advance → advance_instances → Generator::advance` 取样。地下城经 [DungeonScene::update](../../crates/client/src/dungeon.rs#L1116) → [advance_career](../../crates/client/src/actor_view.rs#L554) 使用相同的外观消费者。施放席四场均为 85 + 85 次。

**随机状态的边界**　双方首次 Ready 后，[独立轨迹夹具 prepare](../../tests/skill_architecture/phase6/controlled/trajectory_test.rs#L24) 在 40 毫秒把该共享流的种子设回 87654321。下次实际抽取发生在 240 毫秒。四场观察席之后的 56 次与原 `flush-before` 和 `result/flush-after` 的时点、调用源、输入种子、时钟增量、输出种子和结果逐条相同。这个重置来自夹具，不能推到未注入的程序。

自由启动也见到 77 和 78 次。带栈的两场 77 在区域 0 的首次发射后又从同一外观取了两次。78 的场次没有逐次栈，保留原值。另有 `city-after-2400` 在 520 毫秒才消费技能使用，480 毫秒队友仍待机，多取一次位置和素材，正时刻共 58 次。这些场次没有计入上述四场等值结论。

## 2　观察端为什么会合并两次变化

下文时刻均为双方首次 Ready 后的逻辑毫秒，只有标记为后台时钟的值使用真实经过时间。历史 A 为 `net-before`，历史 B 为 `result/net-after`。两次原场地图种子不同，冰墙出生点也不同。交叉复现统一用 A 的合法首房、出生、地图种子、怪物轨迹和控制席。先用探针核实真实提交，再让原封存控制构建在两套交付时序下各跑两组。代理只暂存原始 UDP 数据报，每方向按原顺序转发，保留客户端原有聚合与重传。时序 A 和 B 根据历史跃迁设计，场内不读期望输出，也不向客户端写入角色或物件状态。

1. [collect_objects](../../crates/client/src/dungeon/party.rs#L309) → [publish_creations 和 publish_from](../../crates/game/src/passive_object/peer/publication.rs#L127) → [submit_frame](../../crates/client/src/dungeon/dispatch.rs#L65) → [Request::Peer](../../crates/client/src/characters.rs#L5387)。开工版在 `combat/peer.rs` 第 98、99 行调用相同的 `publish_g_shot` 和 `publish_wall_piece`。本轮追踪的 14 场、608 条职业提交中，按组核对两版的提交帧和操作码顺序一致。
2. [Network::start](../../crates/client/src/characters.rs#L423) 以 `Instant::elapsed` 取后台时钟。每轮轮询后通过 `channel_poll_interval` 和 `recv_timeout` 等待请求。 [PeerNetwork::broadcast](../../crates/protocol/src/peer_network.rs#L560) → [NUDPCore::send](../../crates/protocol/src/nudp.rs#L234) 将可靠消息追加到当前聚合。除容量触发外，[update](../../crates/protocol/src/nudp.rs#L369) 要求距离上次刷新**严格大于 60 毫秒**才调用 `NudpPeer::flush`。空批也能更新刷新基准。40 毫秒的逻辑帧没有锁定后台刷新相位。
3. 接收端 [poll_inbox](../../crates/protocol/src/peer_network.rs#L795) → `NUDPCore::receive → drain_phases → Response::Peer`。主线程 [try_iter().collect()](../../crates/client/src/characters.rs#L4373) 取一次快照，[合并相邻的 Peer 响应](../../crates/client/src/characters.rs#L5097)，`PeerInbox::ordered` 按阶段和席位稳定排列，经 `DungeonScene::receive → receive_inner` 消费，随后才采样。即使两个可靠序号不同，两次变化也可能落入同一张快照。

### 冰墙

[Storm::cast](../../crates/game/src/jobs/mage/elementalist/storm/mod.rs#L331) 经 `Spells::stationary` 创建 23021。在本轮输入下，1400 毫秒提交施放者 05h 和本体 15h。[advance_with_source](../../crates/game/src/passive_object.rs#L4473) 下一轮调用 [update_wall_children](../../crates/game/src/passive_object/mage/storm/wall.rs#L182)，仅控制席补齐五块。1440 毫秒 `publish_wall_piece` 用本体的网络身份作为五个 23022 的 owner。观察端经 [stationary_spell_object](../../crates/client/src/dungeon/party.rs#L1794) → `receive_mage_stationary_body` → [receive_stationary_body](../../crates/game/src/jobs/mage/objects.rs#L247)。本体读 20 字节附加区，碎片读空附加区，`receive_wall_piece` 检查席位、活动父件、位置、朝向和槽位。两版五条创建均接受。

| 历史记录 | 代理见到的可靠序号 | 1480 毫秒观察帧 | 1520 毫秒观察帧 | 状态、动作和物件变化记录数，含初始帧 |
| --- | --- | --- | --- | ---: |
| A | 1440 毫秒同为 14 | 本体和五块 | 本体和五块 | 6 |
| B | 1400 毫秒为 26，1480 毫秒为 27 | 只有本体 | 本体和五块 | 7 |

自由探针旧版 `free-before` 的本体和碎片分别使用序号 12、13。1440 毫秒主线程取到 0 条响应，之后后台才发布本体。1480 毫秒快照取到两条响应，六个创建一起接受。新版 `free-after` 的两批提交在序号 13 内，后台时钟从上次 3971 走到 4015 时未刷新，到 4043 才刷新，仍在 1480 毫秒一起消费。这两次新采集说明了分包同帧和同包同帧两种路径。

五个碎片的创建和注销另核对完整双标识、相对出生点的位置及剩余正文。部分迟到的 17h 到达时对应物件已退出，接收返回 false，记录在 `chains`。不可把全部注销都算作新移除。

### G-1 科罗纳

[GSeries::advance](../../crates/game/src/jobs/gunner/mechanic/gseries/objects.rs#L495) 在控制席调用 `g_command(3, [0])`，经 `bullet → skill_motion` 创建 22248。[publish_g_shot](../../crates/game/src/passive_object/mechanic_gseries.rs#L231) 先发布 22247 的发射命令再发布弹体。观察端从 [receive_moving_skill](../../crates/game/src/jobs/player/creation.rs#L34) → `receive_gseries_moving` → [receive_moving](../../crates/game/src/jobs/gunner/mechanic/gseries/packet.rs#L406)，校验管理者的 `g_shot_pending`、席位和完整运动参数，创建后清掉待发状态。上一发经 `g_explode` 解开 PTL，控制席 [advance_g_bullet](../../crates/game/src/passive_object/mechanic_gseries.rs#L388) 在爆炸动画结束后销毁。17h 指向上一发，接收方经 [物件分派](../../crates/client/src/dungeon/party.rs#L2506) 和 [receive_instance](../../crates/game/src/passive_object/peer/receive.rs#L8) 按真实身份注销。

本次管理者在 1040 毫秒提交。第一发在 1240 毫秒，此后每 600 毫秒一发，共 15 发。第二发起，上一发的注销比新弹创建晚一个 40 毫秒逻辑帧。下表以新弹的提交时刻标识这 14 对事件。

| 原场 | 新弹创建和上一弹注销实际使用相同可靠序号的时刻 | 观察席可见双弹的次数 | 变化记录数 |
| --- | --- | ---: | ---: |
| A | 4240、7840、8440、9640 | 10 | 25 |
| B | 1840、2440、4240、6040、7840、9640 | 8 | 21 |

前五条记录为初始、起手、管理者出现、首弹出现和回到站立。之后每次观察到两发并存，就会多记一次增加和一次恢复。A 的第 2 发与第 1 发注销分别在序号 17、18，B 二者同在序号 21。新采集的 `free-after` 在 1840、1880 毫秒先后提交，后台上次刷新为 4714，4732 和 4761 都未刷新，到 4780 才一起发出，观察端 1920 毫秒同帧消费。交叉试验 `B2-after` 用序号 20、21 也能在 1920 毫秒同帧消费，两个接收结果都为 true。

### 原断言与末帧

原驱动 [party.session](../../tests/skill_architecture/drivers/party.py#L119) 在收到 10000 毫秒两席的输出后直接退出，末帧没有下一次帧间等待。G 系此时还会提交最后一发子弹的 05h，正文为 `00f01200030000`。在 `free-before` 中，后台轮询差值为 15379 − 15300 = 79 毫秒，已经刷新。同期 `free-after` 为 16516 − 16489 = 27 毫秒，采集结束时仍在队列。两端提交相同。以下均按原比较器计数，未剔除末帧。

| 场次 | 开工版 / 最终版 G 系事件数 | 原严格结果 |
| --- | --- | --- |
| free，带栈自由采集 | 64 / 63 | 失败，观察序列也不同 |
| A2、A3 | 各 63 / 63 | 通过 |
| B2 | 64 / 63 | 失败 |
| B3 | 63 / 64 | 失败 |
| B4，同一对封存程序原样再跑 | 64 / 63 | 失败 |
| tail，带探针，末帧继续转发 | 64 / 64 | 通过 |
| window，封存程序，末帧继续转发 | 64 / 64 | 通过 |

A2、B2 以探针定位动作与物件。A3、B3 再用原封存的控制构建，按两个方向分别控制整包交付，包含 kind 1 的 0Dh。A3、B3 的两版、两组、两席共 2008 对逻辑帧，控制席和对应历史场的观察席逐帧相同，含 MP。B3 仍有上表的末条事件差异。B4 反向出现相同差异。tail 和 window 在第二席输出最后一帧后再等待 140 毫秒、放行原包、等待 60 毫秒，没有补输入或加游戏帧。两组都额外要求恰好一条指定末帧 05h，代理结束时没有待发包。与原场不同的事件总数按原值保留。

## 3　复核范围与资料

本机资料根目录为 `artifacts/skill-architecture/phase7/origin/`。开工清单的 SHA-256 为 `c2e718d4afe603f3306ae5beb899f115a3a807dbbe71af7dbd5de159dc34572a`，含第六阶段未提交的工作树。最终版取 `result/final/source`。两版源码与原封存摘要核对，前后检查一致。实验使用本机原测试资源，未修改生产代码、原比较器或历史验收资料。

- `evidence.json` 的 `random` 记录可见者和每次抽取，`chains` 逐条联接从提交到接收的记录，`replay` 保留同包关系、五个子件和逐帧差异，`strict` 索引原比较输出。原始数据见各场 `session.json`、`*-inputs/trace-*.tsv`、`draws-*.tsv` 和代理 JSON。探针仅在独立副本生效，见 `probe/`、`town/` 的 `inputs.diff` 和 `program.json`。
- [观测点](../../tests/skill_architecture/phase7_origin.py)、[城镇可见者](../../tests/skill_architecture/phase7_origin_town.py)、[登录交叉](../../tests/skill_architecture/phase7_origin_cross.py)、[双向交付](../../tests/skill_architecture/phase7_origin_replay.py)、[末帧对照](../../tests/skill_architecture/phase7_origin_window.py) 分开驱动。复核已有证据可在仓库根目录执行 `python tests/skill_architecture/phase7_origin_check.py`。该检查验证诊断资料的完整性。原逐场比较使用 `phase7_compare.py`，严格失败继续报告失败。
- 42 场都保留正式两端与独立服务进程记录，每场 8 张 854×480 画面。该数字包含探索场次，未作 42 场全通过或画面逐像素一致的声明。`mysql.json` 核对端口 3308 上本轮 42 个临时库均无残留库、授权和连接。
- 首轮 A、B 的四场冰墙在代理放行检查失败。其原因是首次代理在帧间只放行一次，晚于放行到达的包会积到下一轮。A2、B2 让已放行的帧对后到数据继续执行相同规则，仍逐包断言交付帧。另存的 `after-city-cmp` 自由时序冰墙为 6 对 7，仍失败。`free-cmp` 是 G 场采集完毕前触发的文件缺失，完整比较见 `free-ready-cmp`。早期构建路径错误及未完成构建的启动日志也保留。
- 历史场只有代理、包和帧记录，没有各线程的内部时钟，不能为旧场补造精确轮询时间。报告中的后台值均来自本轮复现。实验说明两套现象在重构前已经可以发生，不证明任意调度下的耗时分布相同，也不覆盖公网、真机或未注入程序的全局随机状态。
