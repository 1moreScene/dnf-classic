# 第四阶段  状态回调、对象生命周期和事件分发

## 核对范围

以 [0627 原表](0627-rust.tsv) 的 B 编号为键，按 [成员与回调](members.md) 的签名、受体和分支逐行核对。实施清单放在本地 artifacts/skill-architecture/phase4/tasks.tsv，构建与回放证据见同目录 verification.md。参考名保留大小写、原拼写及动态后缀，仅去 sq_。职业静态分派使用相应后缀，60 的代码没有脚本宿主。各层的 Rust 返回值描述实际消费关系，不能据此推导 0627 整数返回的含义。

## 状态与输入

- B1、B8、B78、B82、B84、B85、B144。快捷键与指令沿用角色采样、许可和原技能使用链。成功、拒绝、无匹配按原分支区分。职业输入只借本帧按键与资源，不再读取第二份技能状态。StateRequestQueue 保留仲裁、发送位和原号确认。05h 本席与接收端进入 PlayerCharacter::receive_state。
- B79、B122、B134、B97。先做职业段号和参数检查，随后挂起旧停顿，退出、安排行为、执行进入后处理并确认。相同状态号也要检查重入参数。上挑保留普通攻击子状态。枪手 28 的技能实参及习得等级现在在撤旧动作前一次验证，进入时仅替换实际动作，确认保留原请求。动作被拒绝不得撤旧附层。合法重入仍走职业方法。职业实现见 jobs/{swordman,fighter,mage,gunner}/callbacks.rs。
- B130、B132、B120。PlayerCharacter::update 保持公共时钟和职业调用位置，按原条件分派 onProc_%s，控制席额外处理输入及生成。实际动作结束由 process_completion 和各职业续段条件决定。盖波加跨过第四帧时仅控制端创建拳。开关随动作退出，拳由 ObjectWorld 单独推进。
- B51。leave_room_objects 在原分支位置撤旧动作，需回站立的分支共用 stand_on_room_exit 清排队和接收。C4 保留可带入下房的剩余库存与原截止时间，撤本房的附着目标及通知。副本退出另走完整重置。

[原请求和确认](../../crates/game/src/character/state_requests.rs)使用角色唯一的待发项。单机与本席按 apply_local_notifications 的顺序先处理技能使用，再交状态。接收端不会重走按键或使用扣费。finish_state 先执行原技能准备、法师进入后与扫把刷新、格斗家 onAfterSetState_Fighter，再 acknowledge 原状态、CurrentAnimationProc 和读条。GetObjectTime 取角色起点后的相对时间，镜头、冷却和 ObjectWorld 使用其原绝对采样，不能把两种时间直接互换。

## 物件与附加状态

| B 编号 | 入口和职责 | 中断、延迟及回收 |
|---|---|---|
| B112、B155、B162 | [枪手职业接收](../../crates/game/src/jobs/gunner/callbacks.rs)在原席位检查后选择 15h 工厂。盖波加和 C4 沿用技能的 receive、ObjectWorld 的 spawn_registered 及双标识。 | 工厂未识别才继续下一项。已识别的错误阶段或重复包直接返回拒绝。物件的创建与旁观其他物件创建是两个职责。 |
| B157、B160、B163 | [物件自身](../../crates/game/src/passive_object/lifecycle.rs)沿用 pending_frames、ProcAnimation 和 IsEnd。依次交付经过的帧、首次结束、Tick，再进入运动和派生类。 | ACT 换动作或销毁就停止旧动作。同步跳帧重复命中同一目标帧时留至下次推进。不能把经过普通帧当作 B158 关键帧标志。 |
| B50、B118、B147、B156 | 4A5DD0 → 9459A1。receive_registered_removal 和 receive_forced_removal 共用 remove_peer_object。保留普通蛋池处理及强制授权、撤发布记录、禁止回送的差异。 | 双标识且仍存活才接受。自身 destroy_with_request 与旁观 notify_removals 分开。观察席 PTL 到期可先停图形，保留 17h 到达前的接收身份。 |
| B51、B72、B73、B141 | ObjectWorld::retire_objects 先通知移除，处理后继和油瓶，再在一趟遍历中解除念珠并保存末动作。 | 预警先结算。收集输出、同帧生灭的投掷和召唤，preserve_creation_sources 后移出旧实例，最后以退场坐标、朝向与创建控制席生成末动作。换房另走保留规则，不能逐个模拟命中销毁。 |
| B68、B169、B174、B175、B179、B180、B181、B183 | [Appendages](../../crates/game/src/action/appendage.rs)沿用 AppendageInfo 和 Modifier。受体死亡清空关系，Pull、Disease 各自推进。 | 5BBED0 牵引需要活来源。来源仍在时 AF359F 允许到期帧完成最后一次位移。属性项有独立期限，过门只解除不应保留的来源关系。常驻、计时与表现附层分开。原名 onVaildTimeEnd 保留。 |

创建来源、攻击所有者、控制席和接收目标分别保存在原对象与报文中，不能从房间 Vec 下标反推。参考 [同版物件生命周期](../pvf-script/passive-lifecycle.md) 及 [过房](../pvf-script/passive-room.md)。既有实现使用房间快照，未证明同一帧内每一次向量插删与原版完全同序。

## 事件与同名调用

- B43–B47、B93、B95、B104、B105、B107–B109、B116、B150–B153。13h 经 [receive_hit](../../crates/game/src/combat/hit_receive.rs) 先写种子、查双方碰撞对象和碰撞归属。按 264h、270h、268h、274h、26Ch、278h 分派，共享同一个可修改的接触框，STUCK 照常交付，异常在首个错误处停止。再查受体活动性，交效果容器。攻击角色归属按原次序再次查找后才交付效果、结束及清除修正。角色、怪物和物件沿用各自的 hit_callback。回调阶段相同不构成再派发一次的理由。
- B44 和 B105 的 onAttack_%s 都有四个参数。前者是角色入口，读取整数。后者是状态入口，忽略结果。B104 是 CNAvenger 的三参版本。onBeforeDamage_%s 的 B47 只传角色，B108 传 CNAvenger、碰撞对象和接触框，B109 才传角色、碰撞对象、接触框和布尔。B152 与 B153 的第一参数也不同。60 的 HitCallback 只描述已有时点，Rust 错误传播不模拟脚本整数返回。
- B48、B110、B154。[1Ah 角色通知](../../crates/game/src/jobs/player/skill_effect.rs)用 SkillEffectPacket::decode_data 一次读取完整长度。空载荷、单字节、双字节及原七类四字节通知只定位一次发送席角色或尚未退场的 APC。None 仅表示包型未识别，Some(false) 明确拒绝，Some(true) 已接收。错误或拒绝均不得再向另一受体派发。变长目标表、物件自身和其余专用包仍按原优先级处理。C4 由 onChangeSkillEffect_C4Remote 核对观察席、身份和准备段，单次取走本席通知。
- B123、B127、B158、B176、B178。角色进入帧、帧标志、附加状态父对象及来源各按原消费者判断。附层退出不重启主体时钟。B136、B159 的 [TimedEvents](../../crates/game/src/object_events.rs)先取出当批已到期项，再按原顺序交付。防御事件及阿多尔分别核对自己的存活和登记。重入和清理测试只证明现有 Rust 队列行为，未补按编号停止等未知语义。

## 保留项

- B37（007FACF0）只见整数参数。60 的 4AA360 父对象、6BE920 接触及 4FA3A0 创建能解释来源和具体攻击资料，未找到通用技能转换判定。参见[弹药对象](../pvf-script/gunner-ammo.md)。
- B40（00679A8A）未证实骑乘对象关系。街霸 [Mount](../pvf-script/fighter-brawler-grab.md) 的 6EA391…6EA737 是抓取续拳，另见[天界与城镇变身核查](../pvf-script/disguise.md)。
- B83（0067A43B）未定位收回觉醒技能的触发点。[转职及重置](../../crates/server/src/quest/career.rs)保留各自规则，不据此推导觉醒回收。B236（00906C03）也没有指定技能退款依据。5956A0 → 5958A5 → 596BDE 和 Citris60-Server 的 LETHE_RESET_SKILL 属于[洗点道具](../pvf-script/consumable-uses.md)。B234、B235 的购买即使同签名也保留两个调用地址。
- 72 个 CNAvenger 受体与 8 个脚本宿主专属调用按原登记逐行保留。B98–B103 各有独立分支。未据这些调用增加脚本运行时、返回占位值或全局注册表。窗口、绘制、商店等其他职责详见原表。主表的“角色耦合”标签仍标识尚需公共角色协调的路径，不能据此认定职业方法没有真实消费者。

## 1Ah 的四字节角色分支

[协议正文](../../crates/protocol/src/peer/combat.rs)保存双标识、技能号和实际长度。B48 与 B110 的本版对照走同一条真实交付链。发送端各自保留原编码，角色接收只按原技能定义路由。状态的数值、物件的工厂编号和技能表的编号各有不同用途。

| 所属定义 | 发送与接收 | 四字节实际消费者 |
|---|---|---|
| [launcher_cannon::ID](../../crates/game/src/jobs/gunner/shooting/launcher_cannon.rs) | take_cannon_release → receive_cannon_release | 发射时刻，检查武器动作、拔枪时长和是否已松键 |
| [spitfire_napalm::NAPALM](../../crates/game/src/jobs/gunner/shooting/spitfire_napalm.rs) | take_napalm_release → receive_napalm_release | 男女弹药各自的蓄力释放时刻，已释放不得重复 |
| [ranger_awakening::DESPERADO](../../crates/game/src/jobs/gunner/ranger_awakening.rs) | take_desperado_speed → receive_desperado_speed | 单精度倍率，核对阶段与有限值 |
| [monk::MACHINE_GUN_JAB](../../crates/game/src/jobs/priest/monk/input.rs) | take_machine_jab → receive_machine_jab | 蓝拳刺拳猛击第一段的单精度频率，与枪手尼尔狙击同号 |
| [broom::BLACK_MANTLE](../../crates/game/src/jobs/mage/witch/broom.rs) | take_broom_effects → receive_mantle | 暗影斗篷的目标双标识，交给扫把原捕获检查 |
| [striker_combo::BEAT](../../crates/game/src/jobs/fighter/striker_combo/peer.rs) | take_random_kick → receive_random_kick | 两个 WORD 分别为速度和次数，按技能列核界 |
| [teana::TEANA](../../crates/game/src/jobs/mage/battle_mage/teana/combat.rs) | take_teana_effects → receive_bellatrix_swing | 挥击的目标双标识，要求变身与对应动作 |

门控也使用同一批定义。枪手 28 的两个开火技能从 shooting 引出原有标识，54 和 98 从 launcher_satellite::LASER、at_spitfire::EMP 判断当前实例。在场分支用 robots::RX78、AMMUNITION、GRENADE_SKILLS、机械指令、空投、战术技能和 G 系列的自身定义。RX78 的技能号与斗志之歌的机器人模板号分开。魔法师空中输入读取 GetSkill 和 isSealFunction，IsCommandEnable 代表当前状态的允许位，不能代替指令封印。

### 地狱烈炎和光子爆弹

B48、B110 的技能变更与 B112、B155、B162 的创建、物件参数分别消费一次。按[地狱烈炎](../pvf-script/gunner-spitfire-napalm.md)与[光子爆弹](../pvf-script/at_spitfire_photon.md)的本机证据，7164E8…71654B 取武器拔枪时间和剩余读条的较大值。724DF6…724ED7 发 1Ah 的四字节松手时刻，708E9F 收取该值。控制席在 71B232…71B4FB 按同一个蓄力时长写出威力、爆炸直径和区域直径，女枪另外写入三个眩晕字段。观察席沿 944F0D → 93CDB0 读取带实际枪口坐标及附加区的 15h。弹体 22209、22258 与落地爆炸 22210、22259 各有独立标识。

本机改前双端复现过这样的失败。发送方先后进入 28 和 8，观察席两次收包间隔多出一帧，用观察席的读条剩余量复算会拒绝控制席的合法 15h。即使 1Ah 和 15h 在同一个聚合包里也会发生。原版报文未携带前两个状态之间的实际间隔。

项目的[发射与接收](../../crates/game/src/jobs/gunner/shooting/spitfire_napalm.rs)共用 ChargeTime::resolve、修正后的技能列及 matches_creation。先验原包。仅三项插值字段不符时，按本次总读条、武器拔枪时间和已收到的松手时刻求允许区间，三个 WORD 必须由同一个毫秒值同时给出。其余列、PTL、职业、席位、身份和重复检查保持原约束。已播放枪口光时只保存这一次发射的校验资料，收到物件后取走。上述区间验证属于项目的接收约束。未证实 60 原件会做相同的反向校验，也不能从量化后的三个 WORD 唯一还原发射端时钟。

## 清单怎样验收

[只读检查](../../tests/skill_architecture/phase4.py)按 B 编号核对，不能默认为“局部”。本地 acceptance.tsv 保留 241 行。按原有 70 行局部对照复核后的分界如下。

- B4 的枪手装载和 B173 的受击附加分派已有本批改动。B105、B107 从原复用类移入实改，职业在 +264 和 +268 执行自身动作。蓝拳 STUCK 时仍按原顺序考虑追击和飓风，格斗家仍调整距离。B171 的残影原已交给所属对象。
- 40 项已有实际路径。包括职业动作与攻击表、起跳段、动作声音、生命魔力与异常请求、方向与暴击、物件同步命中、生命赋值和光环进出。具体方法及证据在对应 B 行，这一类未逐项新增行为试验。
- 6 项仍有公共协调。B62、B63、B73 的副本和地图入口负责确定房间与重置时点。B71 的职业推进依赖角色更新中的实际位置。B80、B81 的 CHR 动作帧和资源初始化与职业构造相连。现有消费者已接入，不能把装载、过房、重置、退出副本合并成单次通知。后续涉及这些顺序的职业迁移仍要核对各自的保留条件。
- 22 项仅有局部语义。B2、B13、B22、B23、B167 缺投掷字段或免疫倍率同义证据。B38、B46、B47、B91 的命中门控或返回不能从同步通知推导。B64、B139、B141、B142 没有确认通用遍历和返回合并。B86、B89、B148 未证实动态特效或镜头覆盖。B127、B158、B176、B178 不能由经过帧数推断回调次数或布尔结果。B161、B172 未证实通用物件重置与全体附加通知。这些项目保留原消费者，不增加未经证实的入口。
- 另有 4 项缺同版触发证据，110 项在阶段外。其余按本次实改与定向复用记录。上述分类没有发现已知受体和触发条件均已确定、却尚未交付给现有消费者的独立阶段内事件。对不能确认的 0627 机制仍保留逐项缺口。
