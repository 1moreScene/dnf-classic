# 女枪炮师的量子爆弹（45）与 FM-92 mk2榴弹（75）

## 来源与复核边界

| 样本 | SHA-256 |
|---|---|
| Citris-60，`raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Citris-60，原 `Script.pvf` | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| 项目宽屏 `dnf-client/Script.pvf` | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| `Citris60-Server-src-20261206.zip` 内 `src/Citris60.Server/Net/PeerRelayServer.cs` | `d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13` |

[学习条件](evidence/at_launcher_roster.tsv)与[指令运行记录](evidence/at_launcher_grenade.json)分别来自职业登记表和本机可执行映像。记录保留两份职业表、各自两份 SKL、PTL、OBJ 和动画条目的指纹。普通角色取 60 级，按 `skill/atgunnerskill.lst`、`skill/gunnerskill.lst` 分开解析。`S` 表示 `[static data]` 的零起始列，`L` 表示当前等级在 `[level info]` 的零起始列。测例数值只用于比对。

[取样器](../../tools/at_launcher_grenade_evidence.py) 在 Unicorn 中运行选定原指令。它给出虚函数对象、两份 PTL 模板和当前技能列，准星目标使用默认坐标，角色坐标为 (300,300,0)，动画速率为 1000，705590 返回 1，6FF240 返回 0。决斗场两列伤害通过同版 562760 及普通频道平衡参数计算。705590 的实际增益与开关另见[超温重火器证据](evidence/at_launcher_overheat.json)。没有模拟完整 Windows 场景、原版网络会话或声音设备。宽屏回放核对项目绘制器的完整绘制与局部重画，不能据此断言原版逐像素一致。

## 45 量子爆弹

- 女枪手 job 5、growtype 2，40 级起，升级间隔 2，35 SP，前置激光炮 39 级别 5。指令为上、下、技能键。两份 `uraniumbomb.skl` 在此版本逐字节一致。技能仍按当前职业读取。
- 723556 至 723696 判断地面发动资格，准备 S2 和施放 S0 为毫秒，动作传入 `[0,0,45,S2,S0,1,3,3]`。4E8AED 按第六项读取 CHR 的 `[throw motion 2-1]`、`[throw motion 2-2]`，女枪分别为 `ATAnimation/Command1.ani` 和 `ATAnimation/Command2.ani`。后续 `[1]` 需当前施法仍匹配 45。717C2A 检查技能和阶段，717C53 依据 +2414 选择女枪 `R_FG_BIGBOMB`，男枪 `R_GN_URANIUM`。717C78 检查控制权，717C87 至 717D3A 从 S4、S5 乘当前动作速率后除 1000，S3 沿朝向偏移，4F0D40 建准星。副本和决斗场的准备时间、两轴速度分别读本模式。
- 717D52 至 717DD2 再检查本人和阶段，4E48A0 选点。717DEB 至 717E98 写 7 字节附加区，依次为方向字节、L6 弹体固定伤害、经 705590 的 L0 爆炸固定伤害、L5 尺度，后三项为小端 WORD。两列伤害经 4D9B00 至 562760 的类别 0，L5 经 562690。717EEF 经 +2D0 调用预警，S1 为落弹高度，预警 48012 的模式为 12，速度为 200。附加区位于 24 字节预警头后。
- 6CBEB9 在预警结束后创建 22206，6865E0 初始化 `CNUraniumBomb`，68660A 至 6866CF 对弹体攻击取创建时增益。6866E4 至 6867B9 读 OBJ 的 `[int data]` 前五列为初始竖向速度、竖向加速度、横向速度、横向加速度、横向位移，余四列为两次震屏的强度和时长。686C39 触地归零，ETC 0 的 `Middle_Exp.ani` 结束后才切换到 `Cloud_Dodge.ani` 和 ETC 0 的爆炸 ATK，并重置原命中历史。
- 686934 至 686B88 取创建等级的 L1 至 L4，依次为感电概率乘 0.1、异常等级、时长和参数值。L5 乘 0.0025 同步缩放动画和攻击框。686AE7 调用 4BA080 给 ETC 2 写翻转类型 1，主体、附层仍使用同一攻击实例。技能 45 不在超温重火器的七项修正表。结算依据 `UraniumBomb.atk` 和 `UraniumBombExp.atk` 两次攻击装配，附层不产生额外伤害。

## 75 FM-92 mk2榴弹

- 女枪手 job 5、growtype 2，35 级起，升级间隔 2，35 SP，前置 12 和 40 各 5 级。指令为后、下、前、技能键。72260D 进入状态 26 的 `[75,0]`，722635 和 722661 比较实际时钟，申请 `[75,1]` 并结束。70F310 和 70F4B1 使用本职业 CHR 的 ETC 21、22。主体速度取原动画时长、S0 减 100 以及攻速，起手阶段比较的是完整 S0，出手阶段持续 S1。70615B 从武器目录取女枪 ATUpOnce 1A、1B、2A、2B，两层沿用角色逐帧延迟和层序 3000、−1，拔击范围走 706CF0 的女枪帧。
- 70F9BC 女枪语音为 `FG_LANCER`。71D53E 在 S0 减 70 首次到达时挂 `Shoot1.ani`。71D5A1 调用 +104 的第七参为 0，保留末帧直到切换动作。70FA4B、70FA6F 的两层射击动画此参数为 1，播完卸下。三次末参都是 1，通过 `Layers::inherit_speed` 在不重置当前帧的前提下同步主体速度。71D570 和 70F9ED 至 70FA27 取偏移 (2,11)，先作用于炮口附层及 `Shoot2Dodge`、`Shoot2Normal`，再在 70FB9B 至 70FBE8 改变物件原点。角色处于 (300,300,0) 时，左右发射坐标分别为 (177,299,152)、(423,299,152)。`character/gunner/particle/subweapon/stinger.ptl` 决定初始飞行。朝向镜像由运动块和绘制器处理。
- 70FA9A 读 L0 百分比，70FAB5 读 L1 固伤，原 4D9B00 分别传 13、0。70FABA 以整数 `L1 × 100 / L0` 为创建参数。70FAC8 调用 705590，只有百分比参与增幅。70FAF0 至 70FB77 编排小端 `i16(修正百分比 − 100), i16(L2 浮空), u8(S4 枚数), u16(S2 最早分离毫秒), u16(S3 最晚分离毫秒)`。6FF240 的命中修正非零才附加其负值的单精度数。原始女枪 1 级副本为 L0=80、L1=774、L2=200，创建参数 967，数量 8。男枪同级的创建参数为 968，数量 4。程序从各自 SKL 实时读取。
- 70FC1D 和 683F56 走 4FA610 的运动对象创建。610710 的实测跳转为 614677 到 600730（22260）、6146B3 到 600820（22261），原构造器第三参数均为 1。男枪 6141BD、6141F9 分别调相同构造器，编号为 22240、22241，第三参数为 0。公共工厂走 `CNStinger`、`CNStingerSub`，按每个 OBJ 读取自身动画及攻击资料。
- 683B6D 至 683BA9 由控制者比较 S2、S3 和 6FFA00 的原技能状态及发动键组。快捷栏、指令和触屏共用绑定。物件出生单独计时，松键或人物离开射击动作后最早 S2 分离，按住最迟 S3。683170 进入物件状态 3 并播放 ETC 1，683C13 等此附层结束，移除飞行附层，再切 ETC 2。683C4B 至 683D96 在分离坐标播放 `StingerDisjoint.ptl`、`MainDisjointEffect2.ani` 及分离音。683850 至 683AF6 的三层烟迹由绘制阶段 `draw_stinger_footprint` 提交。烟迹和这些画面粒子均无命中对象。
- 683D9C 至 683F94 只让控制席按 S4 的快照创建子弹。创建参数为从零开始的序号 i，附加区为固定伤害 DWORD、百分比修正、浮空及可选命中修正。683E3F 选女枪 `ATStingerSub.ptl`，683E8A 取整步长 `q = 360 / S4`，水平角为 `90 + q / 3 + i × q`。683EDF 至 683F24 在原运动块上交替修正。偶数枚首段 X 速度减 140，重力减 `70 × (i / 2)`。奇数枚首段 X 速度加 20，重力减 `70 × (i / 2 + 4)`。男枪 683F29 重力减 `150 × i`。每枚用原始 PTL 重新计算。93D260 的 200 毫秒取样以 (500,300,200) 为分离原点，记录了两职业、两朝向的全部 24 条轨迹。
- 683430 子弹触地申请状态 3，6832E0 将 `ATExpDodge.ani` 置为唯一攻击主体，移除飞行层，附加 ETC 1、3、4 的普通及地面动画。攻击来自 `ATStinger.atk` 与当前主体的帧框。6837D0 令序号 0 播放下落音，6833B8 在女枪序号为 4 的倍数时播放爆炸音，男枪为 2 的倍数。每枚子弹各有一份命中历史，飞行、分离和地面附层均不复制命中。母弹分离后的结束条件见 683FB5，子弹爆炸后按动画结束销毁。

## 通知与验证

`crates/game/src/jobs/gunner/launcher/bomb/mod.rs` 持有角色阶段和发射快照。`crates/game/src/passive_object/launcher_bomb.rs` 持有物件状态、攻击和附层。运动使用 [PTL](ptl.md) 的公共轨迹，图形粒子与战斗对象各由自己的生命周期推进。[OBJ](objects.md) 的类派发、状态和命中入口继续生效。

1. 4FD040 发 05h 状态，4FA3A0 和 4FA610 发 15h 定点或运动对象。944CEE 至 94500B 进行接收和登记。客户端 `dungeon/party.rs` 先核对全房身份占用、角色和发送席，再到 `PlayerCharacter::receive_launcher_bomb`。接收席核对角色、编号、权限、发射参数及轨迹。量子爆弹后继走 `receive_source_warning_child`，子弹按已分离母弹及序号去重。重复的 15h 不获得第二个对象。
2. 4FED50、4FA010、4FAF50 顺次检查控制、历史、帧框和 13h 通知。`actor_hit::attempt_player_hit` 走共同的判交与命中分派。4A5DD0 发 17h，9459A1 接收销毁。物件离场与换房分别撤销登记和出手资格。原 `PeerRelayServer.cs` 第 403 至 455 行核对已登记连接及目标，492 行发送不透明 NUDP 帧，未见在中继中再次计算这两项技能。
3. `tests/test_at_launcher_grenade.py` 重新执行 45、75 各 24 组发射、16 组分离门、两套工厂分派和已安装 NPK 核对。Rust 游戏测试在 `jobs/gunner/launcher/heavy/tests/at_launcher_grenade_test.rs`，覆盖技能列变更、快捷键、完整指令、中断、施法换房、两席轮流创建和接收、错误发送席及重复通知。
4. `touch_pad/ring/at_launcher_grenade.rs` 由触点事件、技能环及第二输入设备驱动真实角色。`action_test/gunner/at_launcher_grenade.rs` 使用 `Canvas::desktop()` 的 854×480、手炮和左右两向，按实际状态取起手、飞行、爆炸和退场帧。命中测试把真实站立角色受击框与当前攻击框对齐，再通过 13h 编码和判重。这里的触点与双席均为本地自动化，未在手机或跨机器队伍实测。

## 触控与队伍的时序

- 角色准备时，45 的速率参数为 3。4E8C7C 只为 4 启用普通施法进度，45 由控制席的准星显示目标，接收席不建准星。触控独立键和轮盘点按只发一次发动键。75 的触点可在拔枪时开始按住，进度从母弹创建时起按 S3 计时，S2 之前松手仍等到 S2。命中停顿只延后角色动作，不回拨在途物件。技能环及 HUD 复用 `PlayerCharacter::skill_hold`，此处的环形显示是项目的手机交互，原版指令只证实分离与按键判定。
- 真实副本用例在 `crates/client/src/dungeon/at_launcher/at_launcher_grenade_test.rs`。手炮 32257 为 EQU 子类型 3。控制席和观察席分别更新，先处理人物状态，再提交同一时刻的创建与物件状态，再发销毁。重复创建先核对全房身份。22260、22261 与男枪 22240、22241 只分派运动包。48012 仅剥出 31 字节并以 22206 开头的定点预警。其他职业的预警继续沿原来的直接来源和附加区分派。6CBEB9 的 22206 使用带单位比例的 `WarningChild::Additional`，只能消费当前施法者此前登记的预警一次。
- `aicharacter/aicharacter.lst` 的 25619、25620、25621 分别对应 `_weresist/gunner/lancer`、`lancer_engineer`、`lancer_leader`。三者 `ai/action.ai` 的技能 75 可用时返回 `lancer`，对应 `key/a.key`。快捷栏第 0 格均为 75 一级，按住时间依次为 30、30、500 毫秒。25621 的第 2 格是 45 一级，`ai/bomb.ai` 先检查 45 可用，再通过随机分支返回 `bomb`，`key/d.key` 按住 50 毫秒。25620 的 D 是工程兵按键流，不能因此当作 45。三份 AIC、动作、KEY 的哈希及路径见指令记录的 `entries` 与 `apcs`。
- 4FA410、4FA680 检查直接创建者。25619、25621 的 `[limit passiveobject]` 为空，25620 只列 22219。APC 发送时沿 `Battle::create_apc_objects`、`collect_peer` 发布，观察席先核对 `permits_apc_creation`、`remote_apc`，再交给实际枪炮师的 05h 发射快照或已登记预警。角色与 APC 的身份独立，控制席相同不允许互相替代。测试直接选择原始 KEY 的技能按键记录，用 `Controller::press` 处理按住时间，未模拟选择敌人、随机抽中动作和转身前的移动。

## 消息校验与判重

- 控制者在 75 的出手和 45 的选点结束时完成创建，观察席在收到对应角色的 05h 时读取一次 SKL、装备和增益，分别存入 `awaiting_main`、`awaiting_warning`。15h 到达时不重新取值。角色 04h 运动独立传输，05h 的状态 26 参数 [75, 1] 不携带炮口坐标。
- 75 的母弹起点取控制席 15h 的 X、Y、Z。70FBC2、70FBCF、70FBE8 写入三轴，70FC1D 调 4FA610，93D012…93D028 写三个 DWORD。944F0D 调 93CDB0，93CDBB…93CDD5 连读三项，944F1F 调 521F20，在 521FF4…522026 逐轴设定物件位置。`receive_bomb` 只在校验用的运动副本上换入收到的起点，允许角色运动插值与发射时刻存在位置差。其余 PTL 字段（含方向、初速、重力）、固定基数和附加区仍按发射快照逐项匹配。男女枪共用接收入口，见[刺弹炮的发射与接收](gunner-launcher-bomb.md)。
- `DungeonScene::receive` 先查对象号是否已被角色、APC、召唤物或其他物件占用。15h 的来源须是发送人对应角色或该人控制的 APC，物件域必须匹配其队伍席位，第二归属为空。预警须为 48012 模式 12、地面坐标、目标编号 22206。瞄准位置仅由控制者决定，仍须在预警的外层与内层一致。任一检查失败不消费出手资格。成功后取走快照。
- 子弹必须属于已进入分离状态的同类母弹，序号位于 S4 规定范围且未收过，附加区对应母弹创建瞬间。第一枚以发送端分离点为准，后继各枚必须从同一点开始，运动按本职业 PTL 和序号重建校验。量子爆弹子 15h 先于父 17h，`receive_source_warning_child` 以未消费预警的来源、席位、OBJ、等级、坐标、方向和附加区比对。预警撤销、提前销毁或已被消费均拒绝。接收端不再发布同一个对象，也不从渲染层复制伤害。
- 副本测试在正常消息前先分别替换控制席、创建者和附加区，逐条期望拒绝，确认原始消息仍能被接收。再按原始编号及另一个未占用编号各重放一次，分别检查房间查重和本次施放凭据已消费。控制席转发顺序为角色通知、`publish_creations`、`take_messages`、`publish_removals`，提前发出 17h 会撤销预警并导致子 15h 被拒绝。

## 增量资源

`tools/gunner_launcher_resources.py --build` 生成共用部分，随后运行 `tools/at_launcher_resources.py` 和 `tools/at_launcher_resources.py --check`。后者在临时目录重建，按原包目录和正文、已安装清单及 Rust NPK 读取器核对。发布前只在 `artifacts/gunner-parallel.lock` 内重读去重依赖和替换本组文件，依赖发生变化时释放锁重新计算。源码只扫描提供的 Citris-60 客户端。不复制完整 NPK，也不拆出 PVF 条目。

本职清单 `dnf-client/at_launcher-resources.json` 与 `dnf-client/at_launcher-audio.json` 包含本次核对的 333 份脚本摘要、65 份增量 IMG、32 个声音入口和 24 份增量 WAV。已扣除共用图包、时装清单及其他声音包的同名样本。清单还覆盖 40 的 22262、62 的临时穿戴、97 的 22270 及 `AncientTriggerDestroy.ptl`。65D641 清零 ESI，65D662 取 ESI 加一，65D685 与 4 比较，对应 `FireExplosionParticle1.ptl` 至 `FireExplosionParticle4.ptl`。图包和音频由角色、动作回放、战斗和正式音效库入口挂载。39 两份 `LaserRifleFullCharge` ANI 引用 `Character/Swordman/Effect/HardAttackFullCharge.img`，枪手动作回放和战斗加载已有的 `ghost-resources.json`，避免再封一份 IMG。

## 本地实测记录

- `python -m unittest discover -s tests -p test_at_launcher_grenade.py -v` 两项均通过。检验同版指令输出、四份 APC 施放路径、原档和项目条目摘要、增量 NPK 正文与共享声音。另跑 `tools/at_launcher_resources.py --check`，重建结果逐字节一致。
- 游戏的 `launch_from_skill`、`stinger_peer`、`stinger_snapshot_and_interrupt`、`stinger_hud_clock`、`uranium_command_abort`、`uranium_peer` 六项分批通过。最初的同机转发测试未同步指令输入引起的位移，并在 22206 出生前注销预警。按实际协议补发角色运动和修正发送次序后复测通过，未放宽接收校验。男枪 `gunner_launcher_bomb` 六项回归通过。
- 客户端 `at_launcher_bomb_contacts` 在同一真实受击框验证两次 45 和八次 75 命中，控制权限、历史与 13h 身份校验通过。`at_launcher_render_45` 在 854×480 手炮回放中左右各输出 22 帧，均在 641 毫秒见 48012、1241 毫秒见 22206、2421 毫秒见大爆炸攻击框、3821 毫秒确认清场。该时刻是本次装备、技能等级与 20 毫秒更新步长的采样，不是技能配置。最新一轮回放与命中测试共三项，日志为 `artifacts/at_launcher_grenade/client7.log`，帧目录为 `artifacts/at_launcher_grenade/replay`。
- `at_launcher_render_75` 左右各输出 19 帧，401 毫秒首次见 22260、1101 毫秒见 8 枚 22261、1681 毫秒见子弹爆炸攻击框、2841 毫秒确认清场。`python tools/at_launcher_grenade_frames.py artifacts/at_launcher_grenade/replay` 复查两技能 82 张 854×480 PNG、双向阶段图像差异、身份与数量、起手和清场顺序，输出记录为 `artifacts/at_launcher_grenade/replay.json`。
- `stinger_mobile_release`、`uranium_mobile_tap` 均通过。75 独立键和技能环分别在母弹出现后 40 毫秒松手、270 毫秒取消和 700 毫秒松手，本次测试的实际分离间隔为 100、270 和 600 毫秒。45 两种触控各只发出一个 48012 和一个 22206。首批客户端五项实测见 `artifacts/at_launcher_grenade/client1.log`。
- `at_launcher_grenade_party`、`at_launcher_grenade_apc` 两项均通过，见 `artifacts/at_launcher_grenade/client4.log`。两席轮流控制玩家，APC 另按原始 AIC 跑三次榴弹和一次量子爆弹。每份 15h 均验证错误席位、错误创建者、附加区篡改、原号重发和换号重发，再逐时钟比对位置、物件状态与退场。未优化调试构建最初在同时构造双份副本时测试栈溢出，复跑时使用 `RUST_MIN_STACK=33554432`。当前测试源码通过 `delivery` 单独分配测试线程栈。
- `at_launcher_bomb_touch` 双向触控回放通过，见 `artifacts/at_launcher_grenade/client8.log`。首轮调试时首帧没有同步技能环，后续通过 `Pad::prepare`、`Rings::sync` 和 `Pad::sync_context` 在正式绘制前加载槽位。还发现刚刚跨过长按阈值尚未交付发动键时，右向拔枪图与准备图重复。改为实际发动并绘制拔枪后再抬手。左右共 23 帧逐帧检查局部重绘与完整绘制的像素一致性。45 由第二触点移动准星，75 右向提前松手、左向持有至分离，左向 `75-left-charging.png` 同时显示母弹、手炮、技能环与 50% 进度。使用 `python tools/at_launcher_grenade_frames.py artifacts/at_launcher_grenade/pad2 --touch` 检查所有阶段的尺寸与图像差异，见 `artifacts/at_launcher_grenade/pad2.json`。本组正式动作与触控回放合计 105 张宽屏图像。
- 重跑时将 `DNF_AT_LAUNCHER_FRAMES` 指向新的空目录，避免覆盖已有帧。动作测试直接写该目录。触控测试在其下创建 `touch`，检查时传根目录及 `--touch`。本组按阶段使用同工作区分批编译的测试程序复测，未在真实手机或多机组队上验收。
