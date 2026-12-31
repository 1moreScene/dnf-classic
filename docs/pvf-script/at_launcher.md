# 女枪炮师与重炮掌控者

本页使用 job 5、grow type 2。学习、穿戴、技能栏和动作分别走已有的入口，同号技能由角色索引选择 SKL。

| 范围 | 实际调用与资料 |
| --- | --- |
| 本职及跨职业 | [原表逐行核对](evidence/at_launcher_roster.tsv)、[强制、精通、拔击、火焰、反坦克炮、加农炮](at_launcher_roster.md) |
| 39、41、62、71、93 | [激光炮、蓄电激光炮、潜能爆发、X-1 压缩量子炮、超温重火器](at_launcher_overheat.md)与 [男女重火器](gunner-launcher-laser.md) |
| 45、75 | [量子爆弹及 FM-92 mk2榴弹](at_launcher_grenade.md)与 [共用母弹、子弹、预警](gunner-launcher-bomb.md) |
| 12、13、14、16、25 | [格林、火焰、BBQ 的判交与受体](gunner-heavy.md)和[女枪转职前](at-gunner.md) |
| 97 | 本页。对象的创建、状态、命中、通知和回收共用 [被动对象](objects.md)及 [PTL](ptl.md) |

## 远古粒子炮 97

[固定映像与原档检查](evidence/at_launcher.json)由 `tools/at_launcher_evidence.py` 生成。raw-exe/DNF.exe SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。整包 PVF 与项目不同，按实际引用比对 CHR、SD、SKL、OBJ、ANI、PTL 和 ATK 的原始字节。地址均为此 EXE 虚拟地址。

- 70294F、72828B…728319 在站立或跑动查询 97，经 +78C 消费一次并请求职业状态 44 [0]。715DB7 取子状态，停两轴，速度来源 3、速率 1000，+3B0 取 ATGunner.chr 额外 64。4A8E70 仅放行控制方。技能 97 的普通上限全零，第二转职第 4 列上限 20，要求 39 和 75 各 5 级。指令和材料走公共输入、学习与使用。
- 715E58…715FE8 的 562570 逐列读静态数据，4D9B00 按场景、实学等级和角色修正换算固定伤害，三个值分别乘 705590(97) 再截断。71A878 表没有 97。6FF240 读取潜能爆发的命中修正。4FA8F0 将 X 偏移 −50 按朝向换成绝对坐标。4FA3A0 的 15h 以 L0 作创建参数。附加区按原顺序写 S0 毫秒 WORD、S1 次数 BYTE、S2 连按上限 BYTE、S3×0.01 浮点、L1 和 L2 两个 DWORD。命中修正非零时再写其相反数浮点。
- 610710 分派 22270，603F70 → 49C040，虚表 D867B4。65D3E0 写额外攻击 0，+374 → 65E0E0 读 16/20 字节，B2FA40(S0/S1,S1−1,0,0)，+8A4 上限，+8AC 龙族倍率，额外攻击 1、2，46F2F0 将可选命中修正加到四份 ATK。65E3C7 写主人 +3CBC，+238 → 65D6E0(2) 建四个 Pole。+194 → 65CB30 逐帧推进。除初始 2 外，控制端的 +2A0 经 05 同步。
- 2 经过 160 毫秒进入 3，65DA2C 装配 Body1…5、八份 SubBody、碎石及烟尘。65D4B0 用 DBE638 和 DBE678 逐帧改 IMAGE POS。Body3 到帧 6 切 HitAppear 和基础 ATK，播完进入 4。65DC5D 换额外攻击 0。SubBody 帧 11 切 HitSub，13 重开历史并重播，结束后进 5。65CA30 检查子阶段至少 2、非 STUCK、类型 11h 和无类别 24，5AC9A0 只以 Gunner.sd 的 at y velocity 向炮体 Y 牵引。
- 728369 在炮体 4 请求 44 [1]，缺少对象等到 3000 毫秒才回站立。715FFC 改额外 65、保存三轴、移到炮体后 62 上 50，显式零重力及 Z 速度，7A6A00 增加类别 24。702C07、72842B 只在炮体 5 接受普通攻击或 97 再次匹配。65B7D0 依 BC7400 在 0 到 3 插值并截断，档位变化经 4F8E50 发物件身份的 1Ah，附加区长零。65E500 分派到四根 Pole，3 另经 65C3A0 换满蓄攻击。普通和满蓄共享同一个判交主体和周期。
- 65DCB7 进入 5。MainFire1 结束后切 HitMain，B2FAA0 首次检查建立时间基准，每次最多清一次历史。65D133 在达到 S1−1 且距最后计划时刻满 200 毫秒后请求 6。65C950、65C9A0 只在 5 且类别含 10 时在前后回调间应用龙族倍率。65D5B3…65D62F 经 4BA080 对槽 58…65、70…73、82、90 写 2，57 写 3。54A6C0 → BBC420 仅展开绘制。65BD10 小束与 65C3A0 满蓄附层不额外生成攻击。
- 65D374 在主人不再是 44 时转 6。65DF7B 以 B2FA40(80,3,1,1) 分三组启动四种爆炸 PTL，65D2BD 的动画放大为 1.2。65D325 满 500 毫秒由控制方发 1Ah 类型 0 后注销，65E500 创建独立消失层。70B6E6 清除引用，728484 转 6 [1,0,100]。70CDCE 移除类别 24，+C0 → 4A6770 以当前坐标、保存的原点、200、0、3 调用。200 是平面搜索上限，当前位置可通行时保留高度，交由 CNRDMap::release_position。70CE5E 经 4DB890 回镜头的另一个 200 才是毫秒。镜头 X 由 6FF8B1 → 65B860 求值。未发现授予此技能额外无敌的指令，角色受击类型由 ANI 决定。
- 一般创建、攻击与回收收包分别见 944CEE、944433、9459A1，通知 945CFC。源码包内 PeerRelayServer.cs 第 441 行转发原帧，技能命中由对象控制方发起，目标控制方处理伤害，详见[被动对象](objects.md)及[神枪手](gunner.md)。以下列出隔离执行的边界，其余地址为静态证据。

### 创建、阶段与接收

`jobs/at_gunner/launcher/ancient_trigger/mod.rs` 的 `AncientTrigger::spawn` 及接收席共用 `ObjectWorld::spawn_skill_stationary_with`。发射者将三轴分别转换为有符号 16 位并保持世界朝向，越界即返回错误。对象表用创建者登记身份，只由控制席发布 Additional。接收侧先检查职业、技能、状态、来源、控制席网络域、方向与身份，再交给 `Parameters::decode` 检查附加区完整性和有效值。额外动作 64 和 65 属于角色，阶段 2 至 6 属于 22270。不能把两组 05 互换。

| 原路径 | Rust 消费者及约束 |
| --- | --- |
| 4FA3A0 → 944CEE | `DungeonScene::receive_inner` 按定点物件索引、来源及队伍座位分派。APC 先经 `permits_apc_creation` 和 `remote_apc`，核对创建限制及当前控制者 |
| 05 | `combat/peer.rs`、`ObjectWorld::receive_object_state`、`PassiveObject::ancient_state`。登记首态后只能顺序推进，失去来源可提前到 6，空附加区外的重放不能重开判交 |
| 4F8E50 → 945CFC | 身份取物件自身。相同长度的空附加区 0 也见于 23047，2 还可来自 G 系列。以活实例、网络号、物件号、席位和当前阶段分流。接收者不自行连按或再次发布 |
| 944433 | 受击端经既有 13h 命中协议和权属表结算。龙族修正只包围一名受体的解析，在回调结束后恢复基值。第二轮小束只为实际命中的活动受体记录 Y 位移，命中失败、固定对象不登记，阶段 6 解除 |
| 9459A1 | 先发 1Ah 0，再发 17h。独立消散动画和图形型粒子经已有场景更新，炮体的判交不随碎片保留。死亡、中断、跨房清除乘炮限制，换房还走 `place_in_scene` 重新登记场景 |

原表 `[dungeon]` 的 S0…3 为时长、次数、连按上限和龙族百分比。`[pvp]` 提供另表 L0…2 及初始冷却，未另写的静态列按 `SkillDataTables::from_document` 的场景分支解析。`install_pvp_skills` 从 ETC 读取均衡表，`fixed_damage` 在结算前取已登记等级。材料、耐久、联赛禁用和等级条件继续由技能与装备的公共入口解释。首次施放消耗与登炮后连按分离，触屏沿用同一技能可用性及快捷键。

### 原指令样本与画面

- `tools/at_launcher_evidence.py` 只取同版客户端和本地服务器。向 65B7D0 提供身份和外部通知边界，在 B2FA40、B2FA60、B2FAA0 上执行三个计时样本。原表连按第 7、14、20 次分别发 1、2、3，首束从 400 毫秒起算，之后清历史 15 次。另以不同 S0、S1、S2 检查阈值、非整除间隔和单次分支。
- 对 65B860 只替换坐标、方向及计时查询。左右 16 组结果表明，起手偏移 50，展开 150 毫秒时为 150，随后到 250，满蓄为 400。65BB49…65BBF6 还要求物件主人等于本地角色。96、97 号背景交给 `ActorView` 的 `ScreenPlacement::Point`，保留脚本逻辑锚点，其他附层取世界位置。
- 对 65D4D7…65D59D 仅替换 AD8030 的帧地址查询，逐根逐帧取偏移。65BEA0…65BEF1 叠加当帧 IMAGE POS 和炮管位移。两排小束共享一个判交体，65BD6C、65C050 的 320 毫秒淡出作用到图层透明度和纵向倍率。旋转与翻转仍由动画实例处理。
- 65C950、65C9A0 以 16 组状态和受体类别检查对 4AE1F0、5151A0 的调用参数。该样本在乘除函数入口记录 +3F0、+8AC，未执行游戏的数值存储。受体带类别 24 仍可拥有类别 10，牵引和龙族修正分别判定。
- `aicharacter.lst` 202 项中有 8 份 job 5，查 `[quick skill]` 和 `[skill]` 未见 97。25619、25620、25621 装有 75，25621 还装有 45。`at_launcher_apc_delivery` 在真实控制席上替换测试用角色以验证 97 的协议边界，未向原表新增会施放觉醒的 APC。

## 共用路径与回归

| 技能或对象 | 正式入口和消费者 | 样本 |
| --- | --- | --- |
| 17、74、88、89 和既有 16、25 | `gunner_job!` 依据技能实例刷新指令与快捷键允许位，起手沿用一次消耗。17 同时允许 13 和 36 | `at_launcher_roster_cancel`、`at_launcher_roster_cannon_cancel`、`at_launcher_laser_cancel` |
| 21、44、52、92、173 | `SkillCollection::recalculate_levels` 先取装备加级，再处理 44 和 21 的目标表。52 处理手炮拔枪和物理倍率，重甲优先 92 | `at_launcher_roster_learning`、`at_launcher_roster_mastery`、`at_launcher_roster_weapon_mastery`、`tests/test_mastery.py` |
| 2、11、42、27 | `heavy/tests/launcher_cross.rs` 将 job 5 与成长 2 送入正式装弹、手炮射击和受击召唤。2 与 11 共用子弹，42 收到 19h 后从 27 取等级和时长 | `at_launcher_cross_ice_fast_shoot` 与 `at_launcher_cross_crisis` 分别测 1、5 级、替换等级列、两席、发射及拒绝重复 |
| 12、13、14、34、36、40 | `jobs/gunner/launcher/heavy/mod.rs`、`launcher_steyr.rs` 与 `passive_object/launcher.rs`。主弹、受体、贯穿、命中历史、爆炸和音画各用自己的调用点。BBQ 的抓取与释放仍走受体路径，93 仅影响其枪弹 | `gunner_heavy_female_bbq_peer`、`gunner_heavy_female_flame_hold`、`at_launcher_roster_draw`、`at_launcher_roster_focus`、`at_launcher_roster_steyr` |
| 39、41、62、71、93 | `launcher_laser.rs` 与 `character/charge.rs` 处理发动键组和计时。71 用 `accepts_extruder_state` 在对象实例上检查 05 的状态和 7 或 8 项参数。93 的攻击和磨损各自取数 | `at_launcher_laser_command_and_peer`、`at_launcher_extruder_charge_and_peer`、`at_launcher_laser_party`、`at_launcher_overheat_panel` |
| 73、74 | `shooting/launcher_cannon.rs` 只允许手炮且走末发动作，按蓄力档登记枪口层。22238 接触与 22239 爆炸分别发 13h。满蓄 ATK 只有爆炸实际扣血 | `at_launcher_roster_cannon`、`gunner_launcher_cannon_monster`、`gunner_launcher_heavy_party` 核对来源、伤害合计、观察者不回送 |
| 45、75 | 两个职业共用 `launcher_bomb.rs` 和物件工厂。45 使用 48012 与 22206，75 使用 22260 与 22261。创建按来源控制席分派，不能将 PTL 当作另一次攻击 | `at_launcher_grenade_party`、`at_launcher_grenade_apc`、`at_launcher_bomb_contacts`、`at_launcher_bomb_touch` |
| 97 | 角色、物件、13h 受击控制、登炮与离炮，以及背景和局部重绘，见前文 | `seats_and_skill_columns`、`pvp_damage_and_sub_pull`、`interrupted_or_room_change`、`at_launcher_controller_and_target`、`at_launcher_apc_delivery`、`at_launcher_party_render`、`at_launcher_touch_repeat` |

空附加区的 1Ah 已按 22270、G 系列、重力装置或其他活实例分派后，错席、重复、注销后的消息直接拒收。双刀附加区有自己的宽度，不能将空区读作双刀。曾由 APC 重放触发错误，现对 0…3 分别验证注销后到达，并跑 `witch_gravity_rooms`、`ghost_apc_party_delivery`。测试的原装备房时钟从已安装动作的时间继续，保留负时间检查。

`ActorView::prepare` 在一次角色装配内用 `AppearanceScripts` 共用 CHR 与已解析的 LAY。动作仍保留独立帧钟，离开装配即释放解析表。原 CPU 栈记录见 `artifacts/at_launcher/sample.log`。用 `at_launcher_actor_script_batch` 将同角色单次读取和成组装配的等待、普攻、登炮动作逐层比较，不跨人物或换装缓存状态。

## 真实客户端与离屏取样

本轮取样固定 1701 份 Rust 文件的摘要，见 `artifacts/at_launcher/snap-source.json`。并行期间的图包和清单固定方法见 `artifacts/at_launcher/PIN.md`。校验时 `Assets::mount` 和动画包路径检查均开启。生成顺序为 `gunner-launcher`、`at_launcher`。在 `dnf-client` 下重查 333 份脚本、65 份增量 IMG、32 项声音入口、24 份增量 WAV。共享资源不重复打包。

`tests/test_at_launcher_party.py` 使用本机三个进程，隔离的临时频道和 SQLite。客户端 SHA-256 为 `c7c133efdda1440e72d385a6a219265ff10c46451ac4a5c4a4d2dbbeec2b0c26`，服务端开发构建为 `0750ddbd271141dfcc2d9c16d60d2f7650f04de4a869eb624999a2f9263f5f80`。房内使用手炮 32257，测试建角直接安装技能，学习条件另由技能表和导师回归覆盖。两端都有相同网络号的对象和各自的角色时钟，以下时间按回放的 20 毫秒步长记录。

| 会话 | 施放端与操作 | 结果 |
| --- | --- | --- |
| session-y35yac0s | 队员依序施放 97、75、39、36、40、73 | 两席记录的 97 状态 4 内，两只怪物由 44 降到 0。40 未命中。注销 15 次，20 张图 |
| session-n6reg200 | 队长依序施放 40、97、75、39、36、73 | 40 首击命中，双方见三个 22262，97 随后命中另一只怪。注销 18 次，22 张图 |
| session-_zlsqbky | 队员使用移动端技能环施放 97、39、75 | 97 一次起手与 20 次追加，39 同帧接收摇杆和技能触点并达到满蓄，75 见母弹和八枚子弹，松开及取消后无锁定触点。注销 11 次，14 张图 |

15 次施放均以实际扣费帧比较 19h 上报与本机 MP。角色和观察席回到站立，最后均无存活攻击物件。触控使用 `--touch-pad`，`stream_inputs` 的 `touches` 逐项走 `touch::replay`，只读的 `inspect_touch_pad` 返回同帧控件。方向和选招坐标取上一帧的真实环位置，未向本次触控会话注入角色按键。另以 2400×1080 和 2868×1320 输入测试 1067、1043 列反算，后者预留 38 列。97 的主炮期开着冷却仍可按，离炮恢复冷却门。

本房怪物在直击或小束阶段死亡，不能从该次 HP 记录推断每一束主炮和每个爆炸的伤害。多段历史、龙族乘数、重发去重与受击权属另由 Rust 双席和可变 SKL 输入检查。45、62、71 和 APC 的收发属于同进程独立角色回放。未实测跨设备网络、物理触屏、手机 GPU 帧率、听感或原窗口逐像素一致性。

### 验收文件和复现

最新[回放记录](evidence/at_launcher_replay.json)使用同一批技能、资源与二进制。下表是本批实际执行数。Python 会再调用部分 Rust 用例，因此两类数字不相加。

| 日志，均在 `artifacts/at_launcher/` | 实测 |
| --- | --- |
| `snap-build.log`、`snap-binary.log` | 离线锁定依赖编译两份测试程序和实际 dnf-client |
| `game-snap.log` | 90 项通过。涵盖女枪、男女共用的重火器和射击、跨职、伤害责任、MP 与强制分支 |
| `client-snap.log` | 28 项通过。覆盖真实动作、声音登记、面板封印、触点、两席、APC 与重力装置同号回归 |
| `python-snap.log` | 15 项通过。包含原指令隔离样本、原表、资源、两席和动作用例 |
| `snap-party.log` | 三项双客户端通过。15 次技能、44 次物件注销、56 张宽屏截图 |
| `snap-resources.log` | 脚本及增量包复核通过，隔离工作区清单与重封资源共 1098 份 SHA-256 相符 |

`snap-frames/` 有 450 张 854×480 和 32 张 1067×480 图。12、13、36、40、73 共 164 张，39、41、62、71、93 共 149 张，45、75 动作 82 张和触控 23 张，97 双端 64 张。97 的程序内取样以每个朝向、席位与画幅的八帧为一组。包含首次资源使用的单次软件重绘在本机并行任务下峰值约 191 毫秒。此数据来自未优化的测试程序，未据此判断手机帧率。两轮早期触控样本的下方控件有局部像素差异，最新回放已经使用共用技能环布局，局部与完整重绘在同一帧逐像素验证。

重跑时使用空的留帧目录。以下环境变量仅用于复用本机这批产物，重新编译后改为对应的程序路径。桌面游戏场景统一经 `Canvas::desktop()`，另用 `Canvas::mobile()` 测宽屏。下面的汇总命令从已存在的本批留帧与日志读取。新实测请将三个目录替换为新日志列出的会话。

```sh
export RUST_MIN_STACK=33554432
export DNF_AT_LAUNCHER_GAME_TEST="$PWD/artifacts/at_launcher/game-snap"
export DNF_AT_LAUNCHER_CLIENT_TEST="$PWD/artifacts/at_launcher/client-snap"
PYTHONPATH=tools:tests .venv/bin/python -m unittest -v test_at_launcher test_at_launcher_grenade test_at_launcher_overheat test_at_launcher_roster
.venv/bin/python tools/at_launcher_resources.py --check
export DNF_TEST_CLIENT="$PWD/target/at_launcher/debug/dnf-client"
export DNF_TEST_SERVER="$PWD/artifacts/at_mechanic/recheck/out/dnf-server-devopt"
DNF_TEST_PEER_TIMEOUT=90 .venv/bin/python tests/test_at_launcher_party.py -v
.venv/bin/python tools/at_launcher_replay.py artifacts/at_launcher/snap-frames \
  artifacts/at_launcher_roster/party/session-y35yac0s \
  artifacts/at_launcher_roster/party/session-n6reg200 \
  artifacts/at_launcher_roster/party/session-_zlsqbky
```

测试用服务端开启开发调试断言以允许独立的临时 SQLite，未连接正式数据库。隔离测试时按文件摘要固定源码，后续其他会话仍可能更新同仓文件。全量 Rust 文件摘要清单自身 SHA-256 为 `1097b42e702390d7b9329ee75d59e95e797bb462d891d327174673d4056682d6`。

## 双席与触控回放的时钟

[联合复核](at-gunner-review.md)在相同程序的两个进程中重放，首次出现 64 张远古粒子炮场景和 4 张触控帧的跨次差异。地图和人物使用的取时入口不同。进房前通过测试专用的 Assets::reset_replay_particles 重置地图随机流和毫秒来源。手炮触控回放中人物与场景共用测试时钟及随机流。组队回放保留各席自己的角色随机流，在人物初始化时指定同一测试时钟，覆盖 22270 消失时的 fireexplosionparticle PTL。只固定地图时仍有八张消失阶段帧不一致。

修订后，两个全新进程各运行 17 项，比较 318 张宽屏输出。97 的 64 张、重火器触控 39 张、女漫游触控与组队 35 张、移动射击与多重爆头 180 张，文件名和 SHA-256 逐一相同。以上针对回放的可重复性。正常游戏仍使用系统毫秒时间。
