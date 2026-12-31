# 蓝拳圣使与神之手

## 取证范围

本机 Citris-60，PE32 基址 400000。下文地址为该版本的 VA，S、L 分别指 SKL 从零开始的静态列与有效等级列。原映像 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，完整校验以 [monk.json](evidence/monk.json) 的 exe、pvf、local 和 ranges 为准。该清单由 `tools/monk_resources.py --evidence` 读取本地原包与工程脚本逐个核对，还保留原名、路径、转职栏、前置、OBJ、CHR 动作和攻击槽位。

本机 Citris60-Server 的 `src/Citris60.Server/Handlers/Items/SkillHandlers.cs`（SHA-256 1c95e8935230cdfc3835c1961709dbf9d63eabe50060ced6c78fbd921d506d39）47、197 行分别处理购买和快捷栏调整。`Pvf/PvfScriptHelpers.cs`（4cd6a43dc16a71fb68499f3c067567d86833836c4b2a6ce57f8c16cd74acae45）78 行提供塔内材料替换。客户端按 [组队战斗](../resources/party-combat.md) 的控制权和场景同步处理 05、13、15、19、1A。频道买技能和角色 19 使用通知是不同的步骤。

## 角色和技能

* [职业路线](../resources/career.md) 的 857…859、5311…5317 分别是转职和觉醒任务链。原 CHR 的 growtype 3 对应成长值 2，进入时发 29、13、91、7、61、11、64 各一级，觉醒发 87 一级。90 的普通上限为零，觉醒另查 second growtype，前置 33 与 75 均为五级。1…60 级可学性、申购 SP 和导师见[圣职者学习表](priest-learning.md)。未改角色逐级发 SP 的项目规则。
* 61 直拳冲击和蓝拳专属 62 强制 - 直拳冲击见[圣职者近战](priest-physical.md)。8 的五级是 77 的前置，63 与 58 的一级是 37 前置，61 五级与 2 一级是 31 前置。普通攻击强制允许项配对为 32 强制 - 圣拳连击、46 强制 - 极速飓风拳、59 强制 - 俯冲、60 强制 - 摆动、79 强制 - 瞬拳、80 强制 - 刺拳猛击。46 的蓝拳列允许学习，但 45 号导师、其他导师和转职赠送未列出 46。保留已有等级的取消效果，未新增购买入口。职业状态与技能编号互相独立。
* 13 意念驱动、15 战环精通、17 组合精通、29 拳气的武器离手、五段基本攻击、跳攻和场地组队增益详见[意念驱动](monk-driver.md)。拳气的前冲和勾拳追击由近战共享实现。战环精通在额外动作 20、48、49 与 41…44 复用 7799D2 的攻击框扩大入口。91 蓝拳圣使轻甲专精复用角色防具精通 4E24F0、5BE160，轻甲先查 91 再查通用 172。
* 35 幻影化身、36 双重幻影、37 天谴飓风及 24007、24008、24025 见[幻影与飓风](monk-apparition.md)。87 干涸之泉和 90 泯灭神击的取消、冷却、时机、保护与镜头见[神之手](monk-awakening.md)。

## 动作分派和时序

DF389C 的 +680 进入 75C370。站立、跑动时 75C3BE 查 +333C。离手允许 2、3、4、31、35、75、76、77、78、90。30、37 不以离手为条件。原普通攻击取消、动作派生及干涸之泉的来源表分别判定。技能栏、触控和指令都经 56B360、+78C、+2A0 的输入与通知链。续按改动当前动作的阶段，不重复发 19、不重新扣材料。观察端 05 按同样的职业状态、实参和阶段重放，不依靠本地按键驱动。对应代码在 `jobs/priest/monk/{mod,input,motion,mastery,objects}.rs`。

762830、762AEF、7630B9、767EB5、7687F1、7689A2、764A6F 对 BC3B90 传入的是 +1E28。状态进入重置，故俯冲、摆动、祈祷后反击、出拳间隔使用当次状态的时钟。76A004 调用相同函数但传 +80，连按采样使用 RegenerationClock 的活动时间，完全暂停停表，部分命中停顿照常推进。连按事件由 6FB650、6FB680、4E4970 保存和统计最近一秒。测试先插地再输入，另有显式等待 4300 毫秒后才俯冲的回归。

|技能|状态|CHR 额外动作 / 攻击|原调用和取值|
|---|---|---|---|
|2 俯冲、3 摆动|21、22|2、3 / 无|756CE0、76CD4F 的 L0、L1 为两轴距离，L2 是减速时长，S0 叠加结束等待。纵向随方向输入，横向按朝向或反向。7629F7、762CB6 经 8803D0、880430 生成定帧残影。+4F8(1) 从 DF3D94 进入 4BAB70，按 160 毫秒间隔、Y+7 发射小粒子。|
|56 俯冲直拳、57 俯冲腹拳、58 俯冲翔拳|28|15、10、17 / 11、12、13|75AA30 按首参数选拳，S0、S1 设水平速度与加速度，L0 为物理倍率。57 的 L1 为硬直比例，L2…4 为眩晕概率、等级、时间。腹拳附层按第 2 帧出现，不依赖命中。58 的 L1 为浮空。|
|30 神圣反击|31|18、19 / 14|75DA40 逐击判正面、伤害及 STUCK。757410 以 L1 修正剩余伤害，自动反击参数 [1,0]。767E68 的自主触发等待实际读 30.L1 并折算攻速，参数 [1,1]。763077 另读 priest.sd 的 hc delay。手动倍率乘 14.L2，位移读 S4、S5，自动读 S0、S1，手动保护查 S3。75B45E 通过 6A83B0 对指定种族取 S2。|
|31 圣拳连击|32|20 / 15、16、17|763262 的 DE5E60 在第 4、9 帧换攻击并刷新命中史，L0…2 分段，L3 修正速度，末段硬直用 L4。已学对应强制时末拳可转 2、3。|
|33 破碎之锤|33|21 / 18|76ED0B 清旧等待。L0 主体，L2 浮空。75EA69 登记真实受体，75BAD0 在首次接触后的两秒内创建至多一枚 24006，L1 为固定攻击。|
|4 极速飓风拳|37|27、28 / 24、25|76F842…76FEB7 读 L0、L1，L2 控制循环上限，L3 直径，L4 牵引速度（76FC1C、76FC3B 两轴均取 L4，未将 L5 用作 Y 轴），S0 移动，S1 高度。763BC4 第 7 帧刷新命中史。768B72 从 SD 读取 hrl need input frequency，按重复输入率决定续段。|
|75 神圣组合拳|42|39 / 30、31、32|764845 的 DE5B8C 在第 6、12 帧换攻击。75EDAE 第一段牵引较大 Y、第二段牵引较小 Y，固定物件排除，终点取命中当时施放者 Y，速度取 hc y velocity。|
|76 圣拳锤击|43|40 / 33|771108 预存普通倍率 L0 与 S0 增幅倍率。75B4A0 只在受体状态 4 且高度不大于当次 S1 时切换本次副本。7649E1 第 2 帧派生 24024，固定伤害 L1 保持独立。|
|77 瞬拳|44|48、49 / 42、43|75CA71、769D90、7712DD 按 17.S1 决定追加段，第二击读 17.L0。75F3B7 按正面横距读取 77.S0、S2、S1，详见[击退和受击参数](chronicle-contacts.md)。|
|78 刺拳猛击|45|50、51、52 / 44、45、46|772741、772760 两个 B2FA40 计时器分别推进命中、采样。76A04B 的 1A 携带小端单精度频率，7614C8 用 43F720 在 S0…5 间计算次数、间隔与动作速率。接收不重启已命中的计时器。收拳和追加段读 S6…9 的移动参数，S10 为首段保护。追加上勾拳按 17.S2 及 17.L1。|

## 被动、物件和队伍

* 14 技巧精通由 7798D3 提交 kind 11 的 L0 移速。75C839、75C8CD、75CA19 依次检查派生允许项。S0 为刺拳吸附门槛，L3…5 和 S6 供 5AC4A0 使用。S1 为自主反击门槛，S2 为俯冲接破碎之锤，S3…5 为摆动接直拳、腹拳、翔拳。牵引范围和单次受体牵引共用 5AC180 的轴位移和地图阻挡。二者均不分配抓取身份。
* 16 追击精通的 75EEAD…75F20E 按 56、58、31 选 S0…2 门槛、S3…5 次数、L0…2 倍率、S6 延迟和 S7 反应。24025 与 24007 同用 5F9B60。30 的主体种族倍率由 `priest_category_attack` 消费，24008 单独由对象 +264 对受体读 37.S3，不继承发射者的主体种族倍率。
* 18 硬拳精通的 756F20、75A6E5 读取 S0…3 门槛、S4…9 对应的六个起始帧与 L0…5 时长，按身体时钟和速度折算左闭右开霸体窗口。61、57、33、75 分别取 L6…9 暴击率。42 急速闪避的 DE3D04、77977F、75BC00 按 11 个实际额外动作取 L0 和对应回避列，统一进 STUCK 判定。临时霸体仅改当前动作覆盖，未将霸体解释为无敌。
* 756E50 的 +23C、+538、+530、+534 对应状态 4、已反弹、首段、种类非 2/3。与 77D4A0 共用 `DamageRuntime::landed_after_bounce` 和 `character/landing.rs`。已经在首段反弹且仍离地的对象须先离开旧阶段。75BB55 的 4A8E70 限制控制者提交 15。24006 与 24024 均使用方向 4，5F9050、602F50 从物件创建参数设置固定伤害。24006 由 5F90B0 再挂一层。换房解除无效身份及动作，意念驱动本人的离手状态单独处理。
* 76F9B8 加载四个不同 Area%d 动画。76F9EF 经 4BA080 将第四个实例置 3，76FC80 以 L3 和各自原始直径缩放。附层在循环重入保留，76BF43 在真正离开状态 37 时销毁吸附、解除附层并停 18 组声音。原包音频表未登记 BIGPUNCH3_HIT，没有用自制声音填补。

### 技巧精通的常驻移速

* [穿脱与职业精通](mastery.md) 的 4E8584、4E87A5 先调角色 +678。圣职者 756CC0 转到 4F0E10，从已学等级恢复，遍历 23 个穿戴位置，并在 4F1594 将 +2A60 的动作临时项传给 4E2F70。4E858E、4E87AF 再调 +67C。4E3E10 过滤被动技能，4E3E3D 从 +670 取有效等级，4E3E47 向职业 +784 传技能号及该等级。779560 先调 4E6EA0，7798D3 检查技能号 14。
* 正等级时使用本人的 +39D4。没有实例就在 77990F 调 4F5920 构造 CNChangeStatus。779938 的 +9C 经 477210 → 473900 清空旧行，77995A 的 +6A0 取 14，779962 用 562690 读取本人的 `skill/priest/technicalmastery.skl` 有效等级 L0，包含当前装备和附加修正。77997B 的 +98 写入种类 11、百分比标志零、单精度数值。779995 的 +50 以同一角色为来源和受体，经 5B5FC0 → 578F40 挂接，期限与类别均为零，[5B6005 的图标条件](../resources/status-original-priest-bless.md) 不成立。等级非正时 7799AB 检查缓存，+68 → 4712B0 读取有效位，仍有效才经 77A16F → 579D00 注销。759E2A…759E51 负责销毁缓存。
* 5B0470 经跳表 5B1668 的第 11 项进入 5B0D9B，零标志走 5B0DCA。5B0DD4 乘 D161C0 的单精度千分之一，5B0DE4 先把增量写回单精度，46F2F0 再加到属性 +230，并再次按单精度保存。攻速与施放速度在 5B0D33、5B0DF4 写 +240、+250，三种速度的百分比路径使用 D15FF4，部分分支共用 5B1649 的写回。移动经 [4C8EB0 来源 1](../resources/character-speed-getters.md) → 4C94B0 取 +228 的基数，乘 +230 的倍率，C5C294 截断。两次写回影响整数结果，以测试基数 780、起始倍率 1.04、有效十二级为例，原指令得到 857，合并乘加会得到 858。
* [PlayerCharacter](../../crates/game/src/jobs/player.rs) 的 `refresh_priest_passives` 统一重建 14 和 54、97、98。技能与装备重装、临时等级增减和撤销、完整入场清理后都用当前有效等级重算。副本首房和决斗场由 `ActiveCharacter::enter_equipment` 清掉旧场景附加，再经 `StatusProjection::sync_actor_sources`、`on_attributes_changed` 和 `refresh_speeds` 提交实际速度。普通过门不重复清理。14 只覆盖本人的同一行，13 的个人三行和 24002 队伍场地仍各自管理。两端根据各自角色详情、技能表和装备计算，无需为 14 新增收发消息。
* 原版 [临时等级](equipment-conditions.md) 在 46EAC0 → 4E7980 追加，46EAC9、4E9A43 在安装、清除时分别调 +678。此处确认有效等级重算，未在这两条指令处见到紧随其后的 +67C。工程按技能变化重新投影，原客户端进场与临时等级变化的逐帧调度尚未实机核对。
* [Python 原指令回归](../../tests/test_monk_driver.py) 以同一缓存遍历副本和决斗场各 20 行，分别注入无修正和装备修正，捕获 +98、+50 实参，检查无效与有效附加的零级分支。按实际记录布局另跑 5B0470 至最终速度读取，未运行分配器、完整附加管理器和原版网络。Rust 的 technical_reenter、technical_levels、technical_speed_rounding 及[客户端入场用例](../../crates/client/src/dungeon/equipment/tests/monk_driver/technical_test.rs) 核对临时能力退出、洛兰双席、决斗场双方、技能改动、六种穿戴和重复入场。monk_driver_udp 和 monk_driver_render 另验离手、回收、触屏与两种宽屏。

### 技巧精通、独立减速和个人信息

同版 [monk.json](evidence/monk.json) 的 `order` 校验技巧精通 SKL、上衣 56617 的 EQU 和邪龙祭品 30396 的 OBJ。职业虚表 DF389C 的 +368、+36C、+3E8、+670、+6A0、+784 分别指向 7A6880、4CF6D0、7A69A0、4DE8E0、4F26A0、779560。4DE91C 检查本人 +268C 的技能指针，4DE932 读 +31C 的有效等级。

* 角色资料 4242C1 比较 EDI 与本机 10DC134，4242CC 保存不相等标志。42435C、424387 跳过本人的技能写入与该段刷新。其他角色在 424372 调 +66C、42438D 调 +678、424397 调 +67C。本机走 428B1A…428B34 和 428C15 的 SKILL_INFO，结束时 428C40、428C4E 调 +678、+67C。[导师学习](npc.md) 成功后 415D14、415D22、415D30 调同一组接口。[穿脱](../resources/avatar-skill-level.md) 另有 +678、+67C。4E4669 调 579F90 清场后，4E4689 调 +67C，4E4695 调 +36C(0)。这些入口不能由武器类别或副本首次扫描代替。
* 本机 Citris60-Server 的 `Rules/World/WorldAndPvpPackets.cs` 第 487、656 行分别组装技能编号和等级、带槽号的技能表，SHA-256 为 `5bc16b1be506533df6fd1cdde6076b81bb5c2b205ca15a73d4e4b5a5b806a944`。`Proto/Core/CitrisCompat.cs` 第 845、1064 行适配单树消息，SHA-256 为 `72fb2c65dfcb1940fc649f17df28e7d6289a3b16e3d42a6539e77812e0472ee3`。工程 [PlayerData::receive](../../crates/protocol/src/player.rs) 完整解析并校验 USERINFO 1，在已经持有本人 SKILL_INFO 的情况下让本机详情保持当前学习等级。先到的详情暂存，进城时由技能通知校正。队友沿用各自详情。购买回应通过 Learned::install 更新同一份资料。
* [邪龙祭品](drake.md) 的 30396 在 6C7F90…6C804C 经 4770B0 构造种类 11、标志零的独立行，和 779995 的 14 共走 5B5FC0 → 578F40。578F57 检查 +68 有效位，有绑定管理器时 578F66 经 579D00 先摘除。579DF9 调 +20，579E0D 顺移后续指针，579E24、579E2D 清除有效位与所属管理器。579E40 另处理失效项。579065 取受体 +3E8 的管理器，57906D 调 57A020 以实例指针查重。57A055 调 57A640，容量足时 57A66F 写末尾并推进尾指针，扩容也在原尾部插入。重新挂接旧缓存会改变位置，两次独立的减速可以并存。
* 4E3E63 调 +36C(2) → 4CF6D0 → 4BFF90，4BDF40 对参数 2 直接返回，4BFD60 在 4BFE59…4BFE68 经 4C4AA0 从 +1004 的组 2 复制到 +1574 的组 3。4BFE6D 取 +1B90，4BFE78 调 4C5C50。4C5C80 从下标零递增，4C5C97 跳过无效实例，4C5CAD 调 +0C 进入 5B0470。在基数 780、倍率 1、十级 14 后挂 30396 的例子，按单精度各步写回得到 1.0499999523162842、0.9999999403953552，4C8EB0(1) 读得 779。反过来先减后加得到 0.949999988079071、1，读得 780。
* [个人信息](../resources/personal-attributes.md) 在 A0A779、A0A78A 调 A07430。移动速度项 A087F3 取当前窗口角色的 +368(3)，读取 +230，先减 1 再乘 100。基准倍率为 1 的角色，四级 14 显示 +2.0%，穿上 56617 并选择第 24 号选项后有效五级显示 +2.5%，卸下恢复 +2.0%。[城镇行走](equipment-effects.md) 的 4B7071…4B7098 在普通房间分支取 10DC134 的 +368(3)，使用独立的 +388 加一，14 不改变该值。
* [LinkedChanges](../../crates/game/src/jobs/common/linked.rs) 与 TimedEffect 使用既有的挂接序号，各自按登记次序保留实例，CommonSkills::changes 按序归并并展开实例内的行。没有改动其他独立来源的分组规则。[StatusProjection](../../crates/game/src/character/equipment_effects/aura.rs) 将角色附加与上次扫描的队伍、装备场地分开保存。装入、升级和穿脱立即重建个人部分，更新场地时替换外部来源，整场重新进入时清除上一场地。13 离手加速与镰刀场地仍按各自生命周期处理。

三种抓取 1079、1097、1101 对应 `monster/peterthepiper` 下的 bigrat、biterat 和 cursedrat。7B0C15 的抓取分支按 MOB 的 `[hold attack]` 函数 1 取攻速与移速。用原始移速行和十级技巧精通的 L0 执行 578F40、4C5C50 及移速消费者，基数 780 时，先挂技巧再被抓为 428，重挂技巧后为 429。该差异来自单精度按序累加及最终截断。ACT、怪物常驻修改、技能常驻及限时实例共用受体挂接序号，重投影不改变顺序，解除后重新挂接才移至末尾。原指令数值试验见 `test_rat_hold_order`，实际怪物抓取和解绑见 `technical_hold_order`。原指令试验隔离属性管理器，没有运行原版完整战斗。

[原指令测试](../../tests/test_monk_order.py) 在已解码资料上隔离执行 4242C1、424354、415CFE、428C38 的分派，记录受体指针、写入的技能和等级、重算调用顺序。另运行 4E2F70、4E3E10、779560、562690 到管理器、属性复制和实际消费者，包含零级撤销。预建同一 +39D4 缓存，提供仅含 14 的技能注册表、有余量的管理器和空关联表。截取 +98 的三个实参写入预留行，隔离分配、无关许可、HP/MP、从属、时间、图形回调和 CRT 搬移。4B7071 取普通房间分支。未执行原客户端完整联网、界面或进程。Rust `edge_monk_order` 检查多来源、重挂、逐个到期、重入，`monk_drake_order_peer` 让蓝拳在 5424 击杀祭品，再切换观察席重放实际 15h 并检查归属和最终速度。`skill_info_local_and_peer` 检查通知先后、学习、归零、重复技能和截断负例。`edge_monk_town`、`edge_monk_avatar`、`monk_driver_udp` 检查本人、队员、城镇、首房、回城、离手与换装，实测手机和外网仍待验收。

## 武器与验证边界

`PlayerCharacter::install_weapon_tables` 按十字架、念珠、图腾、镰刀、战斧和默认件的实际子类型读取 CHR 武器攻击、命中及技能参数。切换装备时由 `change_weapon` 刷新。5631F0 的 MP 与冷却共用 SkillOwner、技能指令优惠和装备修正。4、31、33、56…58、75…78 的 SKL 标记 physical，分别取武器技能表前两列。2、3、13、30、35、37、87、90 未声明该标记，不追加物理武器的 MP、冷却乘数。武器自身属性、Buff 和精通仍由各自的属性结算生效。武器离手标志不替换成空装备槽。普通倍率、固定量及原始等级列分别调用 attack_percent、fixed_damage、level_data，避免错误套用决斗场换算。

`tests/test_monk.py` 校验脚本、映像散列、原帧表、计时器、两条着地检查的 150 组输入和 5ABE00 的方向换算，`tests/test_monk_driver.py` 与 `tests/test_monk_awakening.py` 校验武器及觉醒分支。Rust 的 monk 用例另测两端、受击和阶段。Python 隔离原指令、Rust 本地两端、离屏渲染不等同于外网组队或手机真机。播放顺序、旧版客户端逐像素差分、多设备实际延迟仍需独立验收。

### 交叉验证

* `cargo test --offline --locked -p dnf-protocol --test skill_details` 测试本人和队友的技能来源。`RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-game --lib -- edge_monk_order monk_drake_order_peer technical_` 与 `RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-client --lib -- --test-threads=1 monk_driver::technical:: monk_driver_udp` 分别检查能力顺序、实际远端消息、城镇和入场后的读数。原指令对照可单独运行 `PYTHONPATH=tests .venv/bin/python -m unittest -v test_monk_order`。

* `.venv/bin/python tools/monk_resources.py --evidence` 比对原 PVF 和项目归档的 239 个脚本，包含共用 DustMove、DustDownSmall、WaterBubbleSmall、SnowDownSmall 的相对 ANI。生成清单有 82 个 IMG 引用，其中 51 个需增量装包，其余从已挂载清单取。80h 活动时钟、动作时钟和攻击速度分开使用。
* `.venv/bin/python -m unittest discover -s tests -p 'test_monk*.py'` 验证原映像、SKL/CHR、动作表、原插值、命中和武器分支，以及各个增量包摘要和已登记的音效。原版战斗取证和自动化合计不包含实际启动原客户端。
* `cargo test --offline --locked -p dnf-game --lib -- monk force_target_categories priest_area_after_will_driver weapon_sub_type_transitions` 覆盖 13 的交叉技能、30 和 24008 的受体种类、91 轻甲穿戴与预览、命中回调和两席状态。另以 `mastery_actions_blunt_battle` 回归抽取受击名单后的 20059。
* `RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-client --lib -- --test-threads=1 monk_ status_icon_priest_weapon_return equipment_title_spectrum`。本机两个独立洛兰场景各持有一个角色及对方的观察实例，127.0.0.1 上两个 UDP 端点交换 NUDP 数据及确认并重复投递。13 插地、重插和回收，以及 13→78→4、13→35→37、13→90→8→61 四条路线都遍历空槽和 35001、35300、35600、35900、36200。35、37 和 90 的测试在收到库存请求时检查数量，模拟频道扣料成功后的库存。真实频道、跨网络抖动、移动端系统调度和原客户端画面与音效同步需另验。
* 离屏桌面使用 Canvas::desktop() 的 854×480，手机模拟使用 20:9 的 1067×480。设置 DNF_MONK_HURRICANE_FRAMES、DNF_MONK_AWAKENING_FRAMES、DNF_MONK_DRIVER_FRAMES 可输出对照帧。左右朝向对应两种画布，连续阶段逐像素比较保留帧和完整渲染。

* 本机 Apple M3 用 `DNF_TEST_GPU=1 RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-client --lib -- --test-threads=1 --nocapture monk_driver_render monk_awakening_render monk_hurricane_roll_render monk_apparition_render`。保留帧经 canvas/retained.rs 的 TestDevice::compare 读回 Metal 结果，逐像素对照软件渲染。与 `cargo build --offline --locked --target aarch64-apple-ios -p dnf-client --lib` 的编译验证分开。

### 按本地原名复查

下表的前置为 [SKL 条目](evidence/monk.json) 中的技能号和等级，未列基础等级、SP 和转职列。这些限制由[学习表](priest-learning.md)统一核对。测试在 [角色逻辑](../../crates/game/src/jobs/priest/monk/monk_test.rs)、[意念驱动](monk-driver.md)、[幻影与飓风](monk-apparition.md)、[觉醒](monk-awakening.md) 中分组。状态门槛还会随实际持武和精通变化。

|ID 和原名|前置或发放|实际接入和复核|
|---|---|---|
|2 俯冲|13 一级|离手移动、转向和派生。weave_keys_and_charge_once、monk_weave_touch|
|3 摆动|13 一级|反向移动、追加时机、跳跃取消。weapon_motion_and_derivation、monk_weave_touch|
|4 极速飓风拳|13 一级、31 五级|连按、范围吸附、收拳和层清理。hurricane_loop_and_links、monk_combo_udp、monk_hurricane_roll_render|
|13 意念驱动|转职赠送|24002、按住回收、普通攻击、队友范围与换装。monk_driver_udp、monk_driver_render|
|14 技巧精通|技能树|入场常驻移速、派生门槛、反击和吸附。technical_party_entry、technical_pvp_entry、technical_skill_and_weapon、weapon_motion_and_derivation、holy_counter_guard、contact_and_field_pulls|
|15 战环精通|技能树|职业攻击框和附层。monk_driver_mastery、monk_driver_render|
|16 追击精通|技能树|命中触发 24025。corkscrew_by_skill、monk_apparition_corkscrew_combo|
|17 组合精通|技能树|第五拳和 77、78 派生。monk_driver_combo、monk_additional_touch|
|18 硬拳精通|技能树|暴击与限时霸体。armor_and_parry|
|29 拳气|转职赠送|共享前冲和勾拳追击帧。dash_upper_extended_and_reset|
|30 神圣反击|技能树|防御、手动和自动反击、目标倍率。holy_counter_guard、force_target_categories|
|31 圣拳连击|2 一级、61 五级|三段换攻击、末拳接俯冲或摆动。combination_phases_and_cancel|
|32 强制 - 圣拳连击|31 五级|普通攻击中发动 31。normal_attack_cancels|
|33 破碎之锤|3 一级|命中与着地受体生成 24006。hammer_landing_and_room|
|35 幻影化身|2、3、78 各一级|幻影时差、状态与 24007。monk_apparition_udp、monk_apparition_render|
|36 双重幻影|35 五级|追加幻影与每段来源。original_values、monk_apparition_corkscrew_combo|
|37 天谴飓风|58、63 各一级|24008、PTL、追踪、类别倍率。hurricane_peers、monk_apparition_hurricane_categories|
|42 急速闪避|技能树|动作范围与 STUCK。armor_and_parry|
|46 强制 - 极速飓风拳|4 五级，未发现正常取得入口|已有技能等级时可从普通攻击发动 4。normal_attack_cancels|
|56 俯冲直拳|动作派生|持武、精通和输入判定。weapon_motion_and_derivation、monk_weave_touch|
|57 俯冲腹拳|动作派生|命中、硬拳和追击。armor_and_parry、corkscrew_by_skill、monk_weave_touch|
|58 俯冲翔拳|动作派生|浮空与左右派生。weapon_motion_and_derivation、monk_weave_touch|
|59 强制 - 俯冲|2 一级|普通攻击中发动 2。normal_attack_cancels|
|60 强制 - 摆动|3 一级|普通攻击中发动 3。normal_attack_cancels|
|75 神圣组合拳|31 五级|攻击切换、牵引。combination_phases_and_cancel、contact_and_field_pulls|
|76 圣拳锤击|技能树|倒地增幅和 24024。crush_contact_and_wave|
|77 瞬拳|8 五级|追加输入和第二击。monk_additional_touch|
|78 刺拳猛击|77 五级|连按采样、吸附、追加段和 1A。jab_peer_and_repeat、jab_party_notifications、monk_combo_udp|
|79 强制 - 瞬拳|77 五级|普通攻击中发动 77。normal_attack_cancels|
|80 强制 - 刺拳猛击|78 五级|普通攻击中发动 78。normal_attack_cancels|
|87 干涸之泉|觉醒赠送|指定动作互消、MP、冷却。dryout_mp、dryout_notifications、monk_dryout_touch|
|90 泯灭神击|觉醒后，33 和 75 各五级|四次输入判定、攻击、画面和声音。final_punch_contact、monk_awakening_udp、monk_awakening_render|
|91 蓝拳圣使轻甲专精|转职赠送|共享装备精通及预览。light_armor_mastery|

normal_attack_cancels 对每项配对分别用未学强制且武器离手、已学且持武、已学且离手三种角色按键，检查普通攻击是否转入相应状态，并检查 MP 只在允许时扣除。测试预置 46，未将该技能加入导师清单。
