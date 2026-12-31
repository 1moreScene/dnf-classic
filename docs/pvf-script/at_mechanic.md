# 女神枪手机械师与机械之心

取用户提供的 Citris-60。原 PE32 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，原 Script.pvf 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`，工作区 PVF 为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`。下文为静态指令和当前资源证据。表格中的 S、L 分别是静态列与本级列，从零开始。技能取 job 5 的 `skill/atgunnerskill.lst`，不得用 job 2 的同号 SKL 代替。

## 改装 : G-0战争领主 96

- 70293D 启用 96，726BF6…726CD6 在站立、跑动时先做 56B360，再检查 +3B04、+3B08、+3B0C 三个对象。都不在场时的本地提示取 2B03h，不执行 +78C。通过后请求状态 43，参数 [0]。DF2844 +238 → 70B9A0 的 71A28C 表项 → 71397A。停止两轴，7139D5 取 ATGunner.chr 额外动作 62 G0Cast，562520 取当前等级的施法时间，AD8630 的原长除以施法时间后交 +4BC 和 +57C。未见本技能另设抓取、霸体、无敌或子弹贯穿修正。
- 726D2A…726D76 以主动作结束位请求 [1]。713A63 取 63 G0LockOn，713AC9…713B74 将两张 LockOn 附在主体 1、2 层。713B7A…713BD9 在 4A8E70 后按三个旧形态分别请求 9、8、8。713BD9 的 +750(79,等级,0) 与技能说明的时点须分开核对。713C0D 用 S0 加 150 毫秒做超时点。70C92D…70C9AD 退出锁定时移除光标、解除镜头并撤两层。
- 726DC4…726F49 在状态计时达到 150 毫秒后创建 72AF10，光标在前方 150、Y 减 80、Z 为零，X 限制于地图宽度。DD61C4 +194 → 66C4B0 使用角色 +668 两轴方向。669210…6693AF 取 S5、6 为轴速，S7、8 为前后跨度，S9 为纵轴总宽。S2、3 是单目标两档上限，S1 为总上限，S4 是选中后的间隔。
- 726F6B…726F7A 按逻辑键 5 调 668CF0，松开重置时间和颜色。66B7D0…66BABD 扫描活动敌对受体、当前主体几何与 gunner.sd 的 `g0 lock on cursor x range`、`g0 lock on cursor y range` 做投影边界相交。66A0A0 优先检查地狱怪物、+630、3/8、人型护甲类别 18。66D140 返回个人剩余和总剩余的较小者，一次发足该次额度。优先已锁较少者，同数按 +240 比较。未找到时 66BB95 延 50 毫秒。66C560 对注销的目标清记录。
- 66BAE3…66BB5E 经 4F8E50 发 1Ah 的技能 96，正文为受体组合号 DWORD、特殊标记 BYTE、本次增加 BYTE、该档上限 BYTE。708CAE…708D79 经 51CCE0、729640 交 +50。726F7F…727027 查询结束输入、总锁满及超时，先回收光标，另等 200 毫秒。727056…727176 此时才取等级，S11 经 5E0940 存一字节，562760 的固定伤害 L1、2、3、4 经 5C42C0 各占四字节，L0 是 22269 的参数。4FA8F0 的无 PTL 分支用面向、偏移 (−110,0,60) 调 4FA3A0。72717C…7271CA 另按 S10 决定角色回站，不等母物件结束。
- 610710 实际工厂把 22269、22271、22272 分派至 601B60、601DE0、601EE0，虚表为 D8098C、D80D24、D810BC。三个 OBJ 都是原生类，无需构造 ACT。669550 取 BYTE n 配置 B2FA40(4500/n,n+1,0,1)，接收四个攻击值后通知 6FE130、进入 2。668D90 安装 Appear，66C5F4 看 5 的帧 28，66C85D 看同层结束转 3。668F6E 起在 500 毫秒启动机枪计时，66C8CB 首发进 668930，主判定取 ETC 0 和 G0Gatling.atk。每次非末轮 +1AC 清命中历史，末轮 668B50 停火。壳 PTL 与 29、30…37 只绘制，不能再判伤。66D052 在 7200 毫秒转 4，66D082 用 BC7430 在 1000 毫秒内上升 600 后 +170。
- 668F7E…669006 分别配置 12 轮导弹和 6 轮激光计时，不等于 S1 锁定次数。66CB46、66CD69 每轮各请求两个对象。66B2D2 在导弹轮 0、6，66BCFB 在激光轮 0 经 66A440 扫描同源有效标记，把每个目标组合号按 +7C 次数展开。导弹从末尾取，激光按 Y 选择。66B322、66BD42 均用 4A8E70 验控制权，66B584、66C048 经 +2B4 → 43EE00 取根角色，4FA3A0 发布定点 15h。参数为 L1 或 L3，正文是方向或序号 BYTE、L2 或 L4 DWORD、可选目标 DWORD。22271 走 66AA00 → 669B30 → 66A6C0，22272 走 66AD00 → 66C0F0 → 6698C0。目标存在时 66A949、669A85 在受体半高点调用 4FAF50(1,1)，再进状态 3 换爆炸 ANI 与周边攻击值。导弹在 Z 不大于 40 时选地爆。初始直击与主动画的周边判交是两个消费者。
- 共享链见 [OBJ](objects.md)、[PTL](ptl.md)、[召唤和手雷](gunner-ordnance.md)。4F8E50 → 945CFC 分派 1Ah，4FA3A0 → 94500B 交附加数据，942C54 处理 05，944433 处理 13，9459A1 处理 17。战斗以角色控制席产生请求、受体控制席修改生命，服务端只做中继。接收端额外验证属于项目约束。

以上地址不表示完成逐帧对照、原客户端实机或跨设备验收。实现与测试覆盖见下文。

## G-0 的人物与 APC 锁定档位

地图 APC 的 494FAF 和召唤 APC 的 94524C 均经 7A2940 → 7A29DB → 7AB040 进入角色工厂。女枪的 7A9770 → 7A8890 → 7A7830 → 4F2050 → 4F1A30 见[枪炮师](gunner-heavy.md)。原版 character/character.lst 所列六份 CHR 均未显式声明 `[category]`，成功装入 CHR 后 4F1C63…4F1CB1 会向 +1F8…+1FC 类别向量追加 12h，即 `[human armor]`。4F1C99 是有剩余容量时的写入，4F1CB1 是扩容路径。

66B8FF → 66D14F → 66A0A0 对非 211h 跳过地狱标记和 +630，仍在 66A0DE 比较 +2268 与 3、8，再由 66A0F2 → 470BD0 查 12h。66D167 按结果取 +1E8 或 +1EC，角色和 APC 使用 S3，普通且无人型护甲的怪物用 S2。66D19D…66D1AE 还要受 S1 的总余量限制。66BAFB 和 66BB19 重新调用同一判据，目标档位、次数和上限随 1Ah 发送，也影响标记大小和满锁出现时刻。

`tests/test_at_mechanic.py` 的 `test_at_mechanic_g0_character_limits` 隔离执行原版角色追加类别和单目标选列，替换类型查询虚表项，仅覆盖类别向量有容量的分支。`at_mechanic_g0_character_limits` 在 Rust 测试中改动 S1…3 并比较角色、APC 和普通目标，`at_mechanic_touch_transform` 核对角色通知和满锁层。这些测试不包含真实跨设备对局。

## 双方机器人、目标与输入

722D1B 依 DDACBC 依次查 27、28、29、63，703920 对当前来源计数。7113B7 的状态 29 读取本次动作的技能等级和放置点，711424、71146C 两个性别都用 60003、60004。71144F、711497、7114D1 从 +2414 选择 R_FG_CDOWN、FG_VIPER、FG_GFORCE。7114AD…7114CC 的模板是 EA72h 加上性别标记非零时的 17h。女枪 60041 指向 monster/gunner/robot/tempesterat.mob，速度 1000，动作目录 TempesterATAni，男枪 60018 使用各自的 MOB。7CFC76…7CFC99 在 +37C 筛选后还向原实例 +6A0、+670 查询 63。7CFCE2、7CFD3A、7CFD92、7CFDEA 以 562760 读取 L1…4。原模板的攻击动作、ETC 和技能入口随 16h 里真实编号装入。7CFFF0 的受击表也共用。女枪附加 ETC 15 的播放条件、两型炮口差异和冲刺交接见[空战机械](at_mechanic_air.md)。

722E98…723113 的 Ez-8 先走 CHR 34，发动键经 56B360 登记，起手后按 S0 限制蓄力，松开后通过 1Ah 的 WORD 经 708C36 恢复。723279 → 16h → 945597 先以当前角色确认召唤登记，再按该席和模板匹配待交付的快照，28 的 7CB2C3 取蓄力修正后的寿命，29 的 7C9E11 用武器槽和本职 SKL，63 的 7CFC76 取子弹、导弹、爆炸、自毁伤害。生成、AI 和攻击仍走共用 Battle::set_robot_skill、install_tempester、mechanic_air 与根角色所属的 OBJ 世界。换房和被打断分别走 Ordnance::reset 与 Control::leave。技能 42 的受击和 27 的主动设置必须分别匹配 action 和来源。

726F8D 查 +2308，4E831A 是跳跃键 6。原表文字提及技能键，但该处未见 56B360 再查 96，未据文字额外开放第二次扣费入口。66BA4C 同次选择比较的 +240 由 DF2844 指向 7A6D50，读 +1AE4 当前生命。22271 的 66A97C 将 Z≤40 写入状态 3 的参数，669B90 选择主 ETC 1 或 3，669BC5 附 ETC 2 或 4。22272 的 669AA6 状态 3 无参数。两者命中前以受体半高调用 4FAF50。

71799A…7179C3 的 43 施放声按 +2414 选 DD733C 的 FG_KAMO 或 DD7328 的 GN_LAUGH。7179DA 产生同队角色范围表，717FCF 的 50 另收同队怪物，接收资格仍由 7085C3 对应的角色和本次施法决定。46 走公共读条，728836…728878 按本次等级读 L1…4。实际机器人再查生效中的 46，失效后不能只看旧缓存。

本地 Citris60-Server-src-20261206.zip 的 SHA-256 为 3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d。Citris60.Server/Net/PeerRelayServer.cs 的 SHA-256 为 d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13。第 425…447 行必须已登记来源且目标在线，转发时复制帧，改前两字节，队列溢出可丢帧。此处不重算 05、13、15、16、17、1A 的目标、伤害、命令或动画，不能把接收端未收到的攻击补算到服务器。

708622…70866E 在坐标均非 FFFFh 时从 DD5EF0、DD5ED8 选择 FG_AIMBOMB、GN_FALLDOWN，在未指定落点时从 DD5EBC、DD5EAC 选择 FG_ROBOTFIRE、GN_FIRE。两条命令均走地面允许表、原发动键和同一套范围通知，50 在准备阶段受击也必须撤销选点。

669740 把导弹转向距离 +8C0 置零，本次核对的构造与发射路径未发现另写。669DD1…669F69 对小于 350 的横距设置 X、Z 转折，其余只对 Z 设置，Y 取线性插值。669F6F…66A06D 分别按两个投影段 atan2，将两角用 D4A974 的原单精度 6.28 修正；66A7F0…66A874 在两转折时刻的平均值前后分两次 BC7430，+14C → 4A5EC0 更新主体和附层。激光 66C401 另按序号求持续时长，66C429 的三轴转折时刻为 550、700、600。66AB09 和 66AE09 的水平随机半径分别为 60、100，取 +F0 高度后另加 30、70。两个对象都在本帧插值后重读目标位置供下一帧使用。

## 角色到战斗表的实际调用

| ID 与原名 | 角色及脚本 | 场景与控制权 |
| --- | --- | --- |
| 27 RX-78追击者、28 Ez-8自爆者、29 Ex-S毒蛇炮、42 危机追击者 | `jobs/gunner/common/ordnance/mod.rs`、`mechanic/robots.rs` 读本职业的四项设置技能。主动 27 的附加概率来自 42 的另一列，受击入口为 `PlayerCharacter::crisis_hit`。28 通过 `ChargeInput` 记发动键，松键形成 1A 和单次待交付快照 | 16 按来源和模板交给 `Battle::set_robot_skill`。60002、60003、60004 进入 `dungeon/battle/rx78.rs` 与 `mechanic.rs`。同一席的受击反应和主动召唤分开保存 |
| 43 伪装、50 机械引爆 | `mechanic/commands.rs` 在施法和出手分开读取，两种性别共用 `Commands::enter` 和 `receive_robot_command`。50 的瞄准沿用角色光标，1A 同步目标和落点 | `dungeon/battle/equipment.rs` 对 43 按友方角色投递持续期，对 50 再按召唤来源筛选。地面、空投和空中机体分别调用命令入口，观察者不再抽僚机散布 |
| 46 机械改良 | `runtime.common_skills` 记录技能效果与时钟。使用中间状态时由 `PlayerCharacter::robotics` 判定失效和死亡 | `dungeon/battle/equipment.rs` 按队伍和机器人模板计算，`set_robotics` 与 `robotics_graphics` 装入属性与对应 PTL。移动修正、生命百分比及力量、智力的单位不可互换 |
| 59 空投支援、63 空战机械 : 狂风、83 拦截机工厂 | `mechanic/air.rs` 与 `robots.rs` 共享 60041 和 60018 的模板选择。59、83 使用 `Air::create` 与 `receive_mechanic_air` | 22223、22255 与 22269、22271、22272 经 `ObjectWorld::spawn_skill_stationary_with` 安装同一类 15 附加数据，保留各类自己的初始化和控制席。后续逻辑见[空战机械](at_mechanic_air.md) |
| 79 G-1科罗纳、80 改装 : G-2旋雷者、81 改装 : G-3捕食者、95 G系扩张 | `mechanic/gseries.rs` 保存机体与时钟。女枪的 `GExtension` 读取变形次数上限与四列倍率，实际消费见[G 系改装](at_mechanic_gseries.md) | `can_start_g0` 与 `start_g0` 从现有管理物件取得资格，一次处理改装和旧件回收。子件不再建立计时器 |
| 91 机械师布甲专精、187 布甲精通、183 机械 | [学习和使用](at_mechanic_learning.md) 收录 CHR 赠送、专精优先级与 EQU 实测，列出 21 项共通技能和 2、11、40 的跨职条件 | 183 已核对生产技能要求的读取及注册配方，未发现使用 183 的可用配方。没有给机器人或工厂叠加生产等级 |
| 96 改装 : G-0战争领主 | `AtMechanic::process → enter → advance`。无在场机体时，726C4C 的 4DB750 反转 4CF280 的 +3118 判定，APC 不发提示。本地玩家按原 B2EB90 取 2B03h，复用系统消息类别 16、颜色 FF9BC8E6，不进入 +78C | `Target::intersects → Cursor::select → Marks::send` 及[锁定标记](at_mechanic_marks.md)。`Payload::read → Armament::spawn → Mother::advance → Child::spawn → Flight::advance` 衔接 05、15、17。非控制席从 `receive_skill_object` 入场，不自行发射子件 |

图像边界由角色和怪物两条实际资源路径供应。怪物取 `body_images.current`，角色与 APC 通过 `ActorView::measure_current_body` 复用绘制时的临时装备和独立动作，调用 `Frame::bounds`。缓存要求动作和帧号均相同，不能用水平半宽、攻击框或上一动作的裁剪范围替代。客户端只在本机光标准备或移动期间测量。空帧不作为锁定目标。

直击使用 `bind_single_contact → Monster::attacked_by → attacked_by_source`，回放由 `Battle::receive_hit` 分派。角色对角色则经 `direct_projectiles → attempt_player_hit → receive_attack_hit`。同一弹体从 2 转 3 才解除直击约束、清命中历史、换主动画和周边攻击列。母机机枪每个攻击周期独立重置。物件留在当前房间的处理是 `leave_room_objects → prepare_room_followers → place_in_scene → reset_with_followers`，过门准备时不能要求原物件容器已空。触控操作见[移动端回放](at_mechanic_touch.md)，原始素材、发射器、层级和音效见[资源与绘制](at_mechanic_resources.md)。

`tests/test_at_mechanic.py` 使用原始 x86 出手取列、字节流、机枪计时和激光序号。替换了外部读取器和时钟，不能以此声称真实武器修正链或所有伤害已在 Windows 客户端实测。Rust 角色测试分别改写技能实例中的 S0、S10、S11 和伤害列。网络分层验证中，`at_mechanic_g0_projectiles_peer` 从已经选好两次目标的母机开始，`at_mechanic_g0_damage_control` 从单一目标进入两个战斗表。`tests/test_at_mechanic_party.py` 另在独立临时数据库注册两个角色，以两个进程的本机和对方视图检查对象生命周期。测试实现本身不作为跑通的证明。

## 贯穿、受体和保护

- 普通枪弹沿用 [枪械和子弹](gunner.md)、[弹种](gunner-ammo.md)及[射击](gunner-shot.md)的资料。4AA713…4AA75E、4F97C0 的计算对应 `PassiveObject::stops_on_hit`。先用已创建弹体的贯穿力减当前受体抗性，由控制者在受击时抽样。怪物、角色和其它物件分别经过 `dungeon/battle/hit.rs`、`combat/character_hit.rs`、`dungeon/battle/object_hit.rs`，成功回调与销毁走 `complete_hit`。放大枪口、生成曳光或 PTL 均不登记额外攻击。G-0 导弹、激光的指定直击和爆炸使用各自动作的判定，不能按 79 的子弹贯穿或 2 的弹数结算。
- [6 钉刺射](at-gunner-spriggan.md)与 [14 BBQ](gunner-heavy.md)继续用 `PlayerCharacter::grab_check`、`grab_contact_with_state`、`bind_peer_grab`、`check_grab_target` 和 `grab_position`。前者的 70A4BD…70A563 确认绑定，71CC3E…71CD62 在第 0 段关闭受击框，70BCDC…70BDCE 恢复，离开 22 时由 `Punisher::leave` 用静态列 1 调用 `start_defense_event(DisableDamageBox,…)`。后者按状态 20 的确认进入 26，22217 的指定接触在 67B694…67B7EA 仅许可一次。体框、`GrabCheck::accepts`、`DefenseResponse::reaction_type`、装备和动作的霸体及 `CharacterRuntime::damage_box_active` 各自检查。没有给 96 加入全程无敌、霸体或抓取。
- 本职业可偷学的 2 冰冻弹、11 快速拔枪、40 反坦克炮分别参见 [弹药](at_spitfire_catalog.md)、[拔枪](at_ranger_shared.md)和[重火器](gunner-launcher.md)。`crates/game/tests/at_mechanic_cross_test.rs` 给 5 号职业、转职 3 安装手炮，每轮的施放和观察角色采用相同等级，分别用 1 级朝右和 5 级朝左，2 装填后分别按 11 和 40。两席对照 19h、05h、15h，改写后的冻结等级、概率、持续时间进入实际枪弹，11 的等级列改变动作倍率，40 的 S2 选择攻击列进入 22203。两席均检查了 22203 没有普通元素弹属性，错误席位和重复创建均被拒绝。

## 对象通知与复测

`combat/peer.rs::receive_instance` 在 05h 的空参数通用分派前，按同席网络号和活物件查 `PassiveObject::accepts_g0_state`。母机 22269 只接受无参 2→3→4，22271 只接受带一个落地位的 2→3，22272 只接受无参 2→3。只在通知有效时经 `receive_object_state` 交给 `g0_state`。本地走 `g0_request`，不会在观察席再次发布。销毁 17h 复用场景登记和 `receive_destroy`。

- `python tests/test_at_mechanic.py -v` 依次覆盖 x86 和 Rust 库、跨职攻击、59/63/83 快捷栏与指令、96 双阶段中断。也可令 `DNF_AT_MECHANIC_GAME_TEST` 指向同版 Rust 库测试文件，`DNF_AT_MECHANIC_TESTS` 指向含三个同名集成测试的目录。脚本逐项确认指定用例确实执行。
- `artifacts/at_mechanic/python-final.log` 保存 27 项 Python 校验，包括原版代码、脚本、网络中继和资源。共用路径另见 `common4.log`、`common-extra.log`。前者最初 46/47，原 63 导弹左右镜像断言在奇数横距失败。68453C 的世界坐标取整使中点有偏差，后续用 [原始坐标和角度](evidence/gunner-mechanic-air.json) 的 12 组 72 个采样值复核，见 `artifacts/at_mechanic_gseries/missile.log`。后者 15/15，包括女枪五武器、普通强制、起身、钉刺射、重火器和共用 G 系。
- `crates/game/tests/at_mechanic_interrupt_test.rs` 从实际快捷键进入 79、96，分别在施法和已锁定阶段切换受击、死亡和房间。检查角色状态、锁定层、视角及后续不会生成母机。没有将这些本机状态覆盖表述为所有网络断线场景均已验证。

## 本轮构建与回放条件

- 12:40 的 `artifacts/at_mechanic/game5` 记录本轮游戏库快照，直接复用本机 Cargo 已解析的 Rust 编译参数和依赖，测试二进制及源文件清单的 SHA-256 见 `artifacts/at_mechanic/verified.sha256`。`game5-final.log` 为 24/24，`critical.log` 为其中 4 项单独复核。包括把错席、多余参数、重复状态、重复销毁从 `PlayerCharacter::receive_object` 实际投递，检查 22271 的状态 3 可达。`extra5.log` 为共用导弹和男枪反坦克炮 2/2。`public.log` 另有三个独立程序各 1/1，使用同一版游戏源码链接。四席的 `at_mechanic_gseries_team` 是后续另行链接通过的用例，不计入 24 项。
- 12:23 的客户端代码与 12:40 游戏库在 `artifacts/at_mechanic/recheck` 链接。桌面、移动端所用的不同测试产物及增量改动见 [资源和回放](at_mechanic_resources.md)与[触控](at_mechanic_touch.md)。这一做法把其它会话的并发改动与已跑过的测试输入分开。这里没有整仓全量编译、所有回归或同一次发布构建的结论。
- 本地临时频道使用 `tests/test_party_combat.py` 的独立进程、回放流和数据库。两个客户端均为职业 5、成长值 13h 的 60 级女机械师，96 分别为 1 和 7 级。两个默认调度的试跑均在第 0 帧报账号请求超时，见 `party-timeout.log` 和 `party-teana.log`。后续把测试副本 `recheck/crates/testchannel/src/main.rs` 的 `serve` 线程调度设为 macOS `QOS_CLASS_USER_INTERACTIVE`，重链本机 Cargo release 的登录依赖。生产源文件、认证流程、客户端读写超时和战斗时钟不变。多项条件有变化，不能将超时归因于其中一项。Python 仅放宽了测试驱动等候回复和启动的时间。
- `party-22s.jsonl` 为第一次进入副本的记录。施放错开 960 毫秒，第 22 秒观察结束时第二台母机还在状态 4，尚有三道激光；第一台在 21120 毫秒离场。于是将回放时长改为 26 秒，保留双方对象清空、身份和阶段断言，并补查 60003 的实际控制者。临时账号只用于自动化，原存档未写入。

## 两个独立客户端同房

26 秒的回放使用 `tests/test_at_mechanic_party.py`。第一次延长时仍曾在登录超时，单独提高测试线程的调度等级不能保证通过。关闭开发断言的构建没有 SQLite 入口，按 `crates/server/src/main.rs` 的开发配置保留断言后继续。**最终通过的频道回到本项目未改动的服务端源码**，将服务端以 `-C opt-level=1 -C debug-assertions=yes` 编译，登录依赖为本地 release 构建，未使用线程调度改动。服务端源码清单见 `recheck/server.sha256`，三个测试进程为 30451、30714、30715，`party7.log` 记录 1/1 通过，用时 62.268 秒。

用本机已经构建的文件复放可执行以下命令。换用其它工作区构建时设置相应路径。

```sh
D="$PWD/artifacts/at_mechanic/recheck/out"
DNF_TEST_CLIENT="$D/dnf-client" DNF_TEST_SERVER="$D/dnf-server-devopt" \
RUST_MIN_STACK=16777216 .venv/bin/python tests/test_at_mechanic_party.py -v
```

[网络身份与分阶段实测](evidence/at_mechanic_party.tsv)由 `artifacts/at_mechanic/party7.jsonl` 的两份本机和两份观察视图导出。每次 40 毫秒。时间从双方都到达 Ready 起算，变更时才写一行，含网络调度和采样误差，不能当作 SKL 或 EXE 时限。每个施放者各有一个 22269 经过 2→3→4、24 枚 22271 与 12 道 22272 各经过 2→3，逐件比对网络号、对象号和退场。全部 74 个网络身份和阶段两侧相同，两个观察席各有 41 个移除通知，包含 G 系早先的物件。最后一次可见状态变化在 22600 毫秒，两侧已无这些机体、导弹或激光，继续到 26000 毫秒无残留。

| 角色 | 主体 22269 | 本机出现 / 转入 3 / 转入 4 / 回收（毫秒） | 观察席出现 / 转入 3 / 转入 4 / 回收（毫秒） |
| --- | --- | --- | --- |
| 队长 6 | 61440，5 | 10800 / 12920 / 20120 / 21120 | 10960 / 13040 / 20240 / 21240 |
| 队员 7 | 61441，5 | 11760 / 13880 / 21080 / 22080 | 11800 / 13960 / 21160 / 22280 |

28 各自按住、松开后，两个 60003 取来源 [273,6]、[273,7]，身份 [61440,19532]、[61441,58253]。控制分配完成时双方的控制者都是对应角色。50 分别在 16560、18160 毫秒按下，17600 毫秒双方只剩队员机体，19280 毫秒两端均为空。该组真实进程验证对象创建、状态、归属、指令和销毁。13h、14h 的伤害回送与去重另由双战斗表回放覆盖。没有在这一局强制命中同一怪物、注入丢包或断线，也没有将它当作异机、手机实机或 PvP 数据。
