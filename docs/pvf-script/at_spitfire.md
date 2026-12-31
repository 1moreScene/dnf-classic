# 女神枪手的弹药专家与战争女神

本页按 Citris-60 1.1.0、job 5、第一转职 4、第一次觉醒核对。虚拟地址均在项目的 `raw-exe/DNF.exe`，基址 00400000，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。原客户端 Script.pvf 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。项目归档有宽屏地图修改。脚本正文与来源的逐项对照、凯丽与阿尔伯特入口、统一装备修正和职业分支见[学习和适用性](at_spitfire_catalog.md)及[逐项清单](evidence/at_spitfire_catalog.json)。S 和 L 表示从零起算的静态列与等级列。

## 角色、前置和战斗入口

角色使用 `character/gunner/atgunner.chr`、`skill/atgunnerskill.lst` 及此表指向的 SKL。技能装备、等级和竞技场替换由 PlayerCharacter 的技能安装、CNRDSkill 与 SkillModifierChain 共用。下表的前置只列 `[pre required skill]` 所指向的技能，等级、SP、适用条件和物品另由原表处理。

|ID 和原名|技能前置|共用实现和女枪差异|
|---|---|---|
|1 爆炎弹、2 冰冻弹、30 银弹、49 弹匣扩充|无|[弹药](gunner-spitfire.md)的 ammo::cast 按受益者安装数据。施放者 L0 与 49 L0 求和，普通装弹互斥。AmmoResources::install 在创建子弹时扣一次，射击者的枪型、武器和独立增益在此进入实际弹体。命中与地形后继不再装弹。|
|31 穿甲弹、38 硬直弹|无|各自的 L0 写修正，L1 计时。679915、677C40 在本发的增强阶段调用 add_piercing_power 并调整 ATK 的 hit_scale。命中历史、目标抵抗和停止抽样留在 resolve_piercing 及公共命中路径。|
|48 散弹枪、90 强制 - 散弹枪|90 需 48 Lv5|6FD898 的取消和 724086 的动作入口。Squad 装入额外动作 35，711762 选 ATBody.ani，另外三层和 CrossShot.ptl 共用。71EB8E…71EBBB 的 NEG、SBB、AND、ADD 令女枪 Z 为 94，男枪为 115，横向为 65。状态 31 经 6FE330 只按朝向翻转 X。出手记录位置、方向、攻击参数和 7 字节，22253 由 15h 只登记一次。男枪 70 的 learn 保留 job 2 限制。见[散弹枪](gunner-spitfire-squad.md)。|
|53 光子爆弹|57 Lv5|[蓄力和爆炸](gunner-spitfire-napalm.md)。7171F8…71720A 选 FG_LIGHTSHOT，71BF2F 蓄力音，71B16A 选 ATNapalmBombShoot.ani。71B479…71B492 据 +2414 令 56C1h 加 31h，女枪走 22258、22259。[光子爆弹](at_spitfire_photon.md)场内的眩晕和 99 追加的感电使用不同来源。|
|56 G-14手雷、57 G-35L感电手雷、58 G-18C冰冻手雷、87 强制 - 手雷|57 需 30 Lv5、56 Lv1，58 需 2 Lv5、56 Lv1，87 需 56 Lv5|[手雷](gunner-spitfire-grenades.md)。Ordnance 的独立库存、投掷间隔与 SkillEffects::air_grenades 同时服务按键、触屏、状态接收。仅空仓装填收费，本跳空投额数源于 56 S9/S10。|
|61 弹药专家皮甲专精|转职赠送|按实际穿戴部位、材质、等级及耐久走 EquipmentRules，学习和换装测试见 at_spitfire_catalog。|
|76 闪击地雷|56 Lv3|[Tactical](gunner-spitfire-tactical.md) 读取职业 SKL 与 gunner.sd。7182BA 使用 FG_FLASHMINE。22242、22243 由角色与母体分别登记。|
|77 C4远程炸弹|56 Lv5、1 Lv3|状态 39 准备、1Ah 切换动作和扣库存，c4_contact 按目标身份安装 22244。女枪走 ATAnimation、ATAttackInfo，718490 选 FG_C4_FIRE。+6AC 对应的角色余次与时钟由 c4_gauge 提供。|
|78 尼尔狙击|48 Lv5、77 Lv5|Tactical::process 接普通攻击、技能和原快捷键。71873C 选 FG_SNIPING，ATGunner.chr 第四组投掷动作由 Casting 装入。22245 按场景相机起点创建，摇杆经 input_directions 驱动同一准星。22246 用 spawn_skill_stationary_with 登记。600ED0…600F13 核对创建枪手 +2414 和 +87E 成功位，两席据创建者选择 R_FG_SNIPING_SUC 或 R_FG_SNIPING_FAIL。|
|82 弹药支援|转职赠送|7267DD、72699C、726B69 的队友选择检查封印，7029B3…702A4B 的空投只看等级、库存和本跳剩余次数。见[封印、接收和显示](at_spitfire_catalog.md)。|
|98 EMP磁暴|57 Lv5|普通五组全零，二次转职表中仅本职业第一次觉醒有效。见下文。|
|99 弹药强化|觉醒赠送|[四个命中回调](at_spitfire_reinforcement.md)共用 weapon_reinforce、record_reinforcement、shoot_gunner_contact 和 receive_reinforcement。676E50 的 1、675120 的 56 状态 4、6769D0 的 30、5F65F0 的 53 分别走原 22213、42004、42006、42006。按原程序状态号执行，火系为 9 灼伤，光系为 6 感电。|

偷学 11 快速拔枪、40 反坦克炮、42 危机追击者的教学上限来自阿尔伯特，实际攻击、重火器、召唤分别由枪手共用模块接收。6 钉刺射、14 BBQ 的抓取和释放由原抓取路径负责。98 的状态十没有走该抓取入口，也没有找到单独授予霸体或无敌的写入。尼尔出手的伤害类型覆盖在 Sniping::enter 设置，leave 清除。角色原动画帧、被击状态和技能自身的覆盖按原顺序生效。

## 共用入口和受体

- 1、2、30、31、38、49、82 的装填由 `jobs/gunner/common/ammo/mod.rs` 和 `ammo/spitfire.rs` 接受。普通攻击的拔枪和开火是两次 05h，观察席要在第二次之后处理本发 15h。装填增益在创建每颗弹时进入 `AmmoResources::install`。`PassiveObject::add_piercing_power` 仅修正贯穿值，`Battle::resolve_projectiles` 在每次有效接触调用 `resolve_piercing`。4AA713…4AA75E、4F97C0 将贯穿值减掉受体抵抗，再乘 100 与万分抽样严格比较。命中历史与手动直击资格由 `register_monster_contact` 等共用函数管理。详见[射击](gunner-shot.md)和[弹药命中](gunner-ammo.md)。
- 6 钉刺射、14 BBQ 的抓取沿用 `PlayerCharacter::grab_check`、`grab_contact_with_state`、`grab_frame`、`grab_pose`、`grab_release`。联机使用 `peer_grab_request`、`bind_peer_grab` 和 `bind_peer_grab_pose`。[枪手近战](gunner-melee.md)与[重火器](gunner-heavy.md)保留各自的命中和脱离条件。77 的 22244 只附着到受体，不将其转为被抓状态。78 在准备结束进入瞄准时调用 `set_damage_type_override(Some(1), now)`，离开时用 `None` 清除。98 及 99 的物件不覆盖施放者的受击类型。
- 48、76、77、78、98 在角色出手时通过 `ObjectWorld::spawn_skill_stationary` 和 `spawn_skill_stationary_with` 使用实际模板。78 的 22246 初始化还保存创建枪手性别，收到的弹数和装填间隔来自 22245 的参数与附加区。98 的 22279、22280、22281 由 `spawn_emp_child` 保存直接父对象，在 `bind_emp_publication` 取得父对象的实际网络号。参见[物件](objects.md)与[粒子](ptl.md)。
- `PlayerCharacter::leave_room_objects` 先取消施法、解除射击状态并登记跟随物件，随后 `place_in_room → place_in_scene → reset_with_followers` 清除未获准跟随的物件、重置粒子并绑定新场景。主动打断后和完整过图后的检查分开进行。

## EMP磁暴的输入和出手

1. 702974…702983 开放技能，728523…728662 检查状态 0 或 11，经 +760、56B360 匹配指令和快捷键，+78C、+670 检查使用和等级。562520 取施法时间，562570 取 S0，经状态 10 发出 `[0,0,98,casting_time,S0,1,4,4]`，优先级 1。出手是 `[1]`。女枪 Command1 与 Command2 由第二组投掷动作指定。原技能 1 级普通施法时间 800 毫秒、MP 360、3037 五枚、冷却 125 秒，决斗场开场冷却 90 秒。实际取值、攻速、指令优惠和消耗复用公共入口。
2. 7199D2…719A1A 只播放 FG_EMPSTORM。719A1D…719BA1 只在阶段 1 和 4A8E70 成立时创建。四次调用 4D9B00，末参均为 13。4D9B00 将 +1DC 的人物等级传给 562760 的两个等级形参，CNRDSkill::attack_percent 处理相同类别。整数经 FILD、FSTP 后用 5C42C0 写单精度，物件的固定伤害消费者不改变读取类别。
3. 附加区 0…15 为 L0、L1、L2、L3 四个 FLOAT，16…17 为 S6 WORD，18 为 S1 BYTE，19…20 为 S2 WORD，21…22 为 S7 WORD。S3 未出现在这段读取。4FA8F0 以 22278、参数 0、相对位置 S5、0、S4 和方向 4 调用。4FA927…4FA973 替换为角色实际朝向，4FAA21 交给 4FA3A0。接收端只核对该次出手，不能用下一次读条或任意玩家的 15h 替换。
4. 610710、664030、663910、66539D 后续状态、四个 OBJ、PTL、声音、翻转和网络父子身份详见[磁暴物件](at_spitfire_emp.md)。22279 创建调用的附加区长度为零。S7 控制受体附着持续期，不能据暂存区中计算过的两倍时长强行注销 22279。

## 受击控制和释放

664330 在 22278 命中活动对象且非 STUCK 时经 665940 附加 4Eh。5D3020 将最近触发时间设为 −1。5D30B0、5D30FF 与 5D3070 在受体前景绘制 `effect_emp_lightning.ani`，5D3140 释放。角色和怪物共用 ActiveStatuses 的独立附着集合，母弹与雷击物件持有同一次关联，受体使用弱引用，同一发只解码一次 ANI，每个目标有独立时钟。

5D3170 的 +24 回调检查 STUCK、CNEmpLightningHit 的 RTTI、来源 +2C(21h) 和模板 46002。非被动物件、雷击自身和 46002 不触发。最近时间加 S2 大于当前附着经过时间时退出。其余先更新时间，再由 4A8E70 所判定的受击控制席经 4FAF50 发起 22279 对该受体的直击。接触点在受体 X、Y、Z 加半身高，末两参为 0、1。两端都累计次数，到 S1 时 +64(0) 结束。

客户端由受体控制席在附加回调提交直击。接触跟随原物件和目标双标识，在本机收件时核销一次。原 13h 来自本机链时，是否同轮处理取决于剩余节点数。来自网络时，追加的本机消息在下一轮处理。受体、控制权或实例失效时丢弃请求，换房重建收件链。两席分别结算和观察，不能用普通物件命中历史挡掉后续雷击。详见[混合消息派发与双席取证](at_spitfire_dispatch.md)。

`Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs` 第 399…458 行处理对等会话身份与转发。05h 传状态、15h 传创建、13h 传命中、17h 传注销，服务端转发不代替目标控制者的伤害计算。客户端 `dungeon/party.rs` 的接收与 `Battle::receive_area_hit` 分开核对消息发送者和技能所有者。

### 同帧顺序

`apply_notifications` 内的 `apply_state_notification` 先提交施法出手 05h，719A1D 的进入回调才生成 22278。随后 `ObjectWorld::publish_creations` 提交 22278、22279。对这两个物件应用“末发移到退出之前”的顺序会使观察端先收到 15h，因缺少本次出手而拒收。接收验证仍要求出手、席位、方向、归属、参数及附加数据均匹配。944F66…944FC0 从 15h 读三轴，观察席 04h 中的角色位置可以落后。母弹沿用 StationaryObjectPacket::matches_creation 校验并以实收位置登记，22279 仍需能找到本次已登记的 22278。施法与创建顺序的 Rust 测试将 05h 和 15h 送入同一条真实输出队列。网络回归使用独立客户端，跟踪 19h、05h、15h 和 17h。

## 可复查入口

- `PYTHONPATH=tests:tools .venv/bin/python -m unittest -v test_at_spitfire test_at_spitfire_catalog test_at_spitfire_emp test_at_spitfire_hud test_at_spitfire_reinforcement test_at_spitfire_photon test_at_spitfire_support`。其中 test_at_spitfire.py 在隔离的原映像中执行 7199D2、4D9B00、4FA8F0 与 5D3170，替代外部数值查询、虚方法和最终工厂边界。竞技场源表与等级换算另由 Rust 验证。
- `.venv/bin/python tools/at_spitfire_resources.py --build`。只按所需脚本、附层和声音标签重包，复用枪手公共包。角色动态换装占位符由实际穿戴解析。生成目录为 `dnf-client/ImagePacks2` 和 `dnf-client/SoundPacks`。
- `DNF_AT_SPITFIRE_REPLAY=1 .venv/bin/python tests/test_at_spitfire.py`。角色测试走实际输入、技能状态与创建包。受击测试使用两份 Battle，固定接触框、STUCK 和受体归属，实际分发 05h、15h、13h。离屏测试使用 854×480 桌面和 1067×480 移动端，另测技能环、摇杆和安全区。进程内收发不证明公网延迟、真机帧率或跨设备一致性。

### 82 支援后的地形爆炸

两端用同一目标号交接弹种，随后受援者向下射击。第五次快照的客户端在两席都能看到编号相同的属性弹。队员的母弹在 2680 毫秒创建，观察席在 3000 毫秒首次推进该弹。控制席于 2960 毫秒撞地，观察席 3200 毫秒时 Z 仍为 9。队长反向支援后的落点也存在同类时差。15h 与父弹 17h 可在一次收包中到达。对等转发不能确保观察席在收包前恰好推进到同一地形采样点。原记录见 `artifacts/at_spitfire/party/support5i.json`。

- 675F29 保存首次地形，6793DC…679410 交给 676E50。676E5F 检查次数，676E71 递增后 676E77 判控制权，676EBF 的空受体只发送爆炸尺寸的一个 WORD。受体命中另附加修正，强化还带灼伤。两种接触不能互相冒充。来源弹的读取、PTL、初始等级与 17h 见[共用弹药](gunner-spitfire.md)。
- 944E4A 从 15h 创建模板，944E8D 登记。定点分支 944F66…944FC0 通过 +50 取方向，三次 +54 读 X、Y、Z，+C8 设方向，三个 MOVSX 后经 +8C 写坐标。944FFA…94500B 按包长把附加区交给 +374。没有在这段把控制席的坐标替换为本机预测。93D453、4AAEF5 和 4AB360 的物件存活及注销归属沿用 ObjectWorld::receive_destroy。原版接收器在这段以外的异常包过滤尚未逐项证实。
- 观察席保留已经登记的爆炎弹到父弹 17h。若首次地形在 15h 前已采样，不再扣次，反之只在核准本次创建后扣次。出生坐标采用控制席发送值。接收端仍按所属枪弹、种类、方向、发射席、爆炸余次、尺寸、网络号去重。4 和 30 字节命中仍逐条核对目标接触记录。已消费的地形不可重播。独立客户端测试为 `tests/test_at_spitfire_party_support.py`。

[支援双端数据](evidence/at_spitfire_support_party.json) 的两组回放均经过独立临时频道和两份游戏进程。该表的 raw 项依次为发送人、席位、可靠序号、指令号和正文十六进制。views 项依次为受援者席位、本机或对方视角和状态变化。各帧记录毫秒、动作、存活物件、实际弹种及库存、属性弹网络身份。支援选择键的时间取决于当场 05h 的到达。因而每次回放的输入时刻和 ActorId 可以不同，引发效果的角色不可改变。

- 两个女枪互选。队长按右，队员按上。分别以 1 级和 2 级的爆炎弹装填，均学习 49 一级。各自受援时 `PlayerCharacter::loaded_bullets` 读取实际弹药附加，从 23 变为 22。两席都只记录一发属性弹。该读数仅供离屏检查，HUD 保留游戏本来的图标和库存显示。与 56、57、58 的手雷栏及 77 的余量栏分别处理。
- 第二场丢弃队员第一次 22213 的聚合包，第一次重传向接收端投递两遍。两份回放中观察席看到的 22213 均与本机有同一个网络号，退场后没有残留。防止重复创建、错误附加参数、S2 耗尽及提前到达由 `gunner_spitfire_terrain` 逐项断言。观察席的 PTL 落地先记录首次消耗，再进入原来的等待注销路径。自然到期不执行首次落地。
- `tests/test_at_spitfire.py` 的 `test_stationary_arrival` 隔离执行 944F66 至 945011，替换消息读取和对象虚方法，复核两个方向、负坐标及附加区。两席采用相同角色属性且接收端进度可以不同。公网上断线后重入、异常包拒绝和同帧其他技能的先后次序未逐一做原版实机对照。

### 82 重传与注销的复核

[支援进程回放](../../tests/test_at_spitfire_party_support.py)用相同等级和按键检查正常、首次地形创建丢失后重复重传、另行投递子体注销三种情形。自动化输入的毫秒步长与实际经过时间对齐。原先仅等 5 毫秒就推进 40 毫秒，有时母弹创建、子弹爆炸与父弹注销已经在同一可靠序号中，未能给观察席留下母弹画面。

丢包时还须区别“未创建”和“采样前已注销”。[NUDP](../../crates/protocol/src/nudp.rs)补齐序号后可以连续交付多条可靠消息。[receive_instance](../../crates/game/src/combat/peer.rs)只对同席、同身份且存活的物件执行 17h，并在成功后增加 received_removals。新的检查逐项比较原始 15h、17h 的两个网络号，核对观察席成功注销次数从 0 到 2、两席弹数各扣一次、所有物件退出。若自由重传一场的受影响观察席采不到子爆炸，还要求相邻采样之间这两个注销同时生效。另一场把后发的子体注销留到采到 22213 才放行，要求两端出现同一个 22213。测试仅控制本机回环数据报的投递，不延长物件寿命或更改游戏收件逻辑。

普通射击触发 EMP 的独立频道证据另见[下射](at_spitfire_emp.md#普通下射的独立频道回放)和[平射](at_spitfire_emp.md#平射和另一席下射的独立频道回放)。
