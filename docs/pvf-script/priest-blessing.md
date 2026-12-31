# 圣职者的武器祝福、天使祝福、愈合与净化

依据为本地 Citris-60 的 `raw-exe/DNF.exe`（PE32，SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）、`dnf-client/Script.pvf`（50325，SHA-256 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`）及同版 [PeerRelayServer.cs](../../references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs)。代码地址均为 VA，偏移、虚表和类别用十六进制。S、L 分别是从 0 开始的静态列、等级列。能力行编号和头顶图号用十进制。

## 施放与受体

`skill/priestskill.lst` 索引 `skill/priest/*.skl`。下表上限按未转职、圣骑士、蓝拳圣使、驱魔师排列。第四转职列不参与开放判定。上限是学习限制，施放时按已学、装备与附加得到的有效等级读当前模式数据。

|技能|文件|上限|释放时读取|
|---|---|---|---|
|7 武器祝福|striking.skl|10、20、10、10|L0 时长、L1 武器物理攻击、L2 命中修正，S2 体力分母|
|51 缓慢愈合|slowheal.skl|20、20、20、20|L0 时长、L1 基础恢复量、S2 体力分母|
|52 净化|cure.skl|10、10、10、10|L0 每个受体的名额、L1 异常等级上限、S2 异常表长度、S3 起的有序表|
|53 天使祝福|bless.skl|10、20、10、10|L0 时长、L1…L4 四项能力、S2 和 S3 两个精神分母|
|55 快速愈合|fastheal.skl|0、20、0、0|51 达到 10 级才可学习。与 51 共用释放路径，独立取本技能数据|

`76704A → 7671A9、7671BC` 使用技能本身的施法时间与 S1 出手时长。个人施法用 S0/2 设置选择距离，52 在出手时按 S0/2 逐人筛选。共用 [Casting](../../crates/game/src/character/casting.rs) 处理阶段。`774D12 → 4D16D0` 后进入 `775568`，从 +2CFC 取技能，反查实际技能实例与有效等级，+2CF0 的出手阶段才交付，个人目标为 +2D28。准备被中断不会安装附加。51、55 的 SKL 关闭了自动冷却和自动扣次，`778FA7、778FB7` 在出手阶段提交。实际入口见 [PriestCast](../../crates/game/src/jobs/priest/common/cast/mod.rs)。

[prepare](../../crates/game/src/jobs/priest/crusader/blessing/mod.rs) 从施法者的 `CNRDSkill` 读取 `static_data` 和 `level_data`，包括技能修正链、装备栏、当前附加等。受体可为其他职业。祝福数值按施放时的快照和受体登记确定。愈合另在首次更新取实际受体的场景倍率。受体换装时重新寻找当前武器层。图像的原始 ANI 只从施法者的职业资料载入，受体独立推进时钟。跨房保留附加，副本首次初始化和决斗重置时 `enter_equipment → clear_object_effects` 清理旧实例及对应 2、5 模式的恢复，保留动画模板。其他装备及非本技能的延时变化不在这项清理内。

[状态通知](../../crates/protocol/src/peer.rs) 05 传施放阶段，个人指定队员另传角色号。各端通过已有队伍身份派发给实际受体。控制端负责受体 HP 和异常变更，其他端只消费 0C、0E 并推进表现。中继 `PeerRelayServer.cs` 的接收循环按已有会话转发正文，未另造技能广播。个人技能与 52 的角色处理未见新建独立攻击 OBJ、抓取、霸体或无敌的调用。

## 属性修正与图标

* `562690 → 562450` 先应用来源修正。`562716…56274D` 检查类别 13 和等级相同的直返条件，否则先按 `44A0D0` 的施法者倍率乘列值、保存单精度分子，再除受体登记倍率，经 `C5C294` 向零截断。两个角色可不相同，见 [scale_between](../../crates/game/src/skill/equalization.rs)。7、53 的 L1 用类别 0。决斗场模式 4 下，53 的 L2…L4 和愈合的 L1 都传 13，其余场景各自传 5、4、6 和 2。
* `4E1900` 在分母非零时调用四维取值 `4C43D0、4C4440、4F3110、4F3180`，以单精度保存 1 加对应四维与分母的比。分母为零时倍率为 1。只有愈合传入 `data/skill/priest.sd` 的 `heal random range`，`4E19A3…4E19EB` 先将跨度乘 0.005，分别保存两端，`92B830(0) % 100 → BC7400` 在 0 至 99 间插值。乘四维倍率和基础量之后再截断。
* `4770B0、4F5920 → 5B5FC0 → 578F40` 挂接属性表，`FD63D8` 中类别 1Eh、29h 的容量均为一。同类覆盖与驱散按实例顺序处理。两个 CNChangeStatus 的 +40 是空回调 `9A00B0`，不把当前受体死亡当作驱散。`5B6005…5B60C5 → A42BD0` 在本机受体登记下栏，按实际行值符号选取，重复图标合并。外来附加不绑定受体职业的同号技能。
* 53 的 `777A3E → 75D390` 取受体，`75D43B、75D451` 分流读列。`75D570、75D595` 用精神分别修正前两列。`75D5B4、75D5C9、75D5DE、75D5F3` 依次写入 31、1、3、2，零值也保留。`75D609` 挂 29h，`75D614` 播放 `BLESS_GET`。不登记头顶图。下栏帧 02h、03h、04h 的来源见[受体登记证据](../resources/status-original-priest-bless.md)。

## 武器祝福与实际攻击

`7756DC → 775716` 读 L1，`775725 → 775736` 取 S2、体力，写能力 4。`7757C6` 挂类别 1Eh，可驱散，头顶 41，下栏 01h，受体音效 `STRIKING_GET`。`7757F9` 读 L2，取负后乘 0.1，`775810 → 77BFF0` 创建 CNStriking（DE4B24），`775838` 关联第一项。该项不独立登记图标和驱散名额。+8 的 `5E3710 → 46F370` 追加到本次 ATK +108 的 STUCK，不写角色面板命中，也不检查 ATK +1C 的武器伤害开关。

`4C5BD0` 的直接调用点有四处。[CNStriking](../../crates/game/src/character/equipment_attack.rs) 在安装攻击时只加一次。到期和换装不回改已发射的攻击副本。后续读取见 [hit_dispatch](../../crates/game/src/combat/hit_dispatch.rs) 与[控制端战斗](../../crates/game/src/dungeon/battle.rs)。

|调用点|消费者|
|---|---|
|4BEC1E|[角色攻击](../../crates/game/src/character/runtime_resources.rs) 先复制声明，补职业、武器和穿戴资料，再遍历附加|
|644558|D78DAC +1A4 → 6444D0，[CNHundredSwordHit](../../crates/game/src/jobs/swordman/weapon_master/hundred/mod.rs)。643EF0 重开命中窗口继续用原攻击|
|646338|D74FEC +1A4 → 6462B0，[CNIllusionSlashMelee](../../crates/game/src/jobs/swordman/weapon_master/illusion/mod.rs)。20037 的 CNIllusionSlashWave 在 D75384 +1A4 指向 4FD250，只复制本身 ATK|
|677B18|D60034 +1A4 → 6774F0，[CNGunnerBullet](../../crates/game/src/jobs/gunner/common/shooting/mod.rs)。男女枪共用安装和收包路径|

`5E3681` 初始化 [CNChangeWeaponColor](../../crates/game/src/character/change_weapon_color.rs)。`5E3830 → 5B6790 → 5B6640` 取当前主体和第九槽，+44C(9) 缺省时 111h 角色再取 +638(9)。此项不限制武器子类型。十字架、念珠、图腾、镰刀、战斧和卸下武器后的原默认装备均读取当前层。意念驱动离手时第九槽不可见，不把武器色画到主体上。归还的透明度使用独立通道，见[意念驱动](../resources/status-audit-gunner-priest.md)。`5B684A → 4A2510` 按每 250 毫秒半周期往返于 ARGB 6400FFFF、DC00FFFF，+98 即 `5B65F0 → AD7F30`，图形效果 2，单色开关置位。

`5E36B3` 载入 Striking/Buff1…3.ani，`5E3730、5E37A0` 在前景画前两层于半高，第三层于受体锚点。`5E3830…5E3928` 以 Buff1 第 4、5 帧设置主体图形效果 5，RGB 009BFF，透明度 100。第 6 至 9 帧用第 6 帧起点计算衰减。5E383B 先写武器色，5E38EA、5E3913 再遍历主体及 +134 子层。AD7F30 每层只持有一处 +12C，闪光帧的蓝色覆盖该帧的青色，闪光结束后武器色仍按原起点推进。共用[受体时钟](../../crates/game/src/jobs/priest/crusader/blessing/visual.rs)和[角色绘制](../../crates/client/src/actor_view.rs)，不修改共享 ANI。51、52、53、55 的受体分支未发现相同的第九槽着色或武器条件。

## 治疗和净化

* 51、55 经 `777805、777819 → 778C1F → 778DB5`。选定目标后 `778DFE → 5D5BF0 → 562690` 读 L1，`778E03…778E34` 读 SD 和 S2 并用体力修正，`778E6B、778E7B → 472690` 用 L0 创建 CNChangeHp。经 `778ED7、778F0C → 5AEB50` 写 +90 模式 5、2，`778F41` 挂接受体。均无新增能力图标。`778E59、5AEBC0` 写 +80，`5AEC84…5AED06` 在首次更新正恢复量时，以受体为参数取场景列 2。普通场景 44ABC0，模式 4 为 44AB70。4AE1F0 回写单精度乘积，5AEECB 在插值前截断。与 25、26 共用 [Restore::attached_recovery](../../crates/game/src/character/equipment_effects.rs) 和[受体倍率](../../crates/game/src/character/runtime_regeneration.rs)，见[圣骑士群体效果](priest-crusader.md)。`5AEEC6…5AEF65` 对累计恢复量作差，[Restore](../../crates/game/src/character/equipment_effects.rs) 在[控制端](../../crates/game/src/character/hit.rs) 经 +40C 请求 HP。正值进入 [4BE060](../../crates/game/src/character/hp.rs) 的累计同步，首次有效变更后超过一秒才由 [4CBD70](../../crates/game/src/character/runtime.rs) 发送受体身份、当前 HP 和差值。`943C57…943C5D` 接收 0C 时直接写入，并重置未交付的合并请求。非控制端保存累计量，切换控制时不追补。死亡停止恢复。
* `5AF477…5AF54D` 加载 PriestSlowHeal1…3.ani。`5AE88D…5AE959` 前两层在前景，`5AEA69` 第三层在后景。第一层取受体锚点，另两层贴地。三层自首帧起以 FF000000 掩码写透明度 255，最后 300 毫秒淡出，受体播放 `SLOWHEAL_GET`。`5AEB7E → 5AF676 → 5AE965` 的 FastHeal.ani 从屏幕纵坐标减去 0.6f 倍身高，5AE9A7 在相减后才截断。屏幕纵坐标 340、身高 100 时落点为 279。播放 `FASTHEAL_GET`。`5AEF71…5AEF86` 仅模式 1、4 有道具恢复的粒子分支。
* 52 经 `777912 → 75D0B0` 遍历 111h、+1D0 同队、+400 为零的范围受体。`75D1F5` 只跳过距离大于半径的对象。`75D2BD → 482750(18,2)` 选择 [CNRemoveActiveStatus](../../crates/game/src/character/recovery.rs) 模式 2。`75D2E2…75D33E` 按 S2、S3 起的顺序检查槽中最高等级，超过 L1 的槽不占 L0 名额。`5BAD95…5BADDA` 在首次更新复查选中槽是否仍有异常，+428 的第三个参数为实际受体自己。控制端 [request_active_status](../../crates/game/src/character/active_status.rs) 申请等级和持续时间为零的 0E，远端不重发。已消失的槽不改选其他异常。
* `5BAF63、5BAF9E` 载入 PriestCure1、2.ani，`5BACA8` 第一层在后景，`5BAC78` 第二层在前景，`5BAE02` 检查第一层结束，播放 `CURE_GET`。没有可消除的异常时仍播放。`5BADDE…5BAE22` 的模式 1 才使用解药的 RemoveActiveStatus.ptl。
* `75D24C…75D295` 另有控制端处理绑定该受体的 51327，虚表 D98B34、RTTI FDD470 指向 CNAppendagedRuneGhost，+198 为 43ED20，+170 为 4ABA40。此对象和普通异常槽的生命周期独立，不能将 51327 加入 S3 表。同版放置物与 1086 的进入条件见[组队与净化](priest-common.md#组队与净化)。尚未确认开放关卡中实际生成该物件的入口，独立工厂和销毁路径未接入。

## APC 查询有效附加

* 51 和 55 的 `778F41` 取 D1FE4C，52 的 `75D34F` 取 D20634。调用 +50 时先压施法者、再压受体。`578F40 → 579065` 取受体 +3E8 列表，`579077` 写 +4 为受体，`579095` 写 +38 为施法者，`5790B7` 调 +64(1)。CNChangeMp 的 D1FEEC 也使用这组接口。
* `75BDC0 → 75BDDE…75BE74` 在角色有效时按 +4 查本人的附加。`75BE6A` 调 +68，以上三个虚表均取 `4712B0` 的 +50 有效位。`5AF2BF` 在累计恢复结束后撤下模式 5。模式 2 经 `5AF2D8` 等待 +B0 动画结束，`5AF2F1` 调 +64(0)。`5BAE0E` 在净化第一层结束时调 +64(0)，不依赖可解除的异常数量。
* [APC 判定](../../crates/game/src/dungeon/battle/apc.rs) 的 `[check skill on]` 22 从[本人有效附加](../../crates/game/src/character/runtime/skill_on.rs)取值，含外来祝福和仍有效的愈合、净化。`[check party buff on]` 走 579AD0 的独立类别表，51、52、55 不新增类别。详细映射见 [AI 与动作](ai-act.md) 和[圣骑士保护附加](priest-protection.md)。

## 自动化范围

* [隔离指令](../../tests/test_priest_blessing.py) 用 Unicorn 执行 4E1900、5B684A、5E3830、AD7F30、5AE985、5AEC84、5AEE66、75D2E2、5BAD95 和 75BDC0，复核四维、100 个波动取值、武器闪光顺序、愈合坐标、首次更新时受体取值顺序、51 和 55 的地下城各级恢复差额、ATK 修改位置、异常次序、+428 参数与真实虚表的 APC 查询。外部字段访问器、时钟、随机数、挂接与设备使用受控替身。5AEF09 处只替换累计量的字段写入，+38 传入标记值检查 +40C 实参顺序，不据此推断原字段中的身份。三份已有证据见 [个人附加](../../tests/test_status_original_priest_bless.py)、[恢复与场地](../../tests/test_status_original_priest_field.py)、[武器归还](../../tests/test_status_audit_gunner_priest.py)。
* [受体回归](../../crates/game/src/jobs/priest/crusader/blessing/blessing_test.rs) 读取项目 PVF，检查修正链、类别覆盖、驱散、模式差异、五武器与缺省、收发归属、换房与清理。[地下城离屏](../../crates/client/src/dungeon/priest_blessing_render_test.rs) 使用 854×480 桌面及 20∶9 移动宽屏，检查受体附层顺序、同帧撤色的像素差与局部重绘。使用 35001、35300、35600、35900、36200 和原职业缺省，保持同一附加并更换当前武器，逐次检查主体区域的裁剪及染色。详见各命令的实际运行结果。
* 这些检查不覆盖原客户端完整实机逐帧对照、异机网络时延、手机硬件以及多种武器染色并存时所有写入先后组合。

```sh
.venv/bin/python -B tests/test_priest_blessing.py -v
cargo test --offline --locked -p dnf-game --lib priest_blessing
cargo test --offline --locked -p dnf-client --lib priest_blessing_render
```
