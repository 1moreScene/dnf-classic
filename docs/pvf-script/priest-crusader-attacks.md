# 圣骑士攻击技能

## 版本和范围

只使用本地 Citris-60。PE32 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，项目 50325 归档 `dnf-client/Script.pvf` 的 SHA-256 为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`。下列地址均为虚拟地址，十六进制。S 和 L 分别指 CNRDSkill 的静态列和有效等级列，从 0 开始。F 是经固定伤害换算的等级列，P 是经百分比换算的等级列。实际代码使用当前地下城或决斗场表，再经 562450 的技能修正链。具体报文的附加区长度使用十进制字节数。

### 职业和技能学习入口

`skill/priestskill.lst` 与 `skill/priest/` 下的原脚本共同给出技能名、成长组、学习条件和命令。以下技能的职业上限只在圣骑士列非零。43 的转职赠送、导师、任务、等级和 SP 统一走[职业学习流程](priest-learning.md)。技能本身不添加赠送、职业过滤或道具扣除。

|ID 与原名|SKL|起始等级|脚本前置|动作入口|
|---|---|---:|---|---|
|27 圣光沁盾|deflectwall.skl|30|43 级别 5|767859 → 76788C，状态 39|
|28 圣光球|flashglobe.skl|35|43 级别 5，97 级别 1|FE8650 → 7671BC，状态 10|
|43 纯白之刃|bladeofpurewhite.skl|18|无|767F4E → 76F60E，状态 36|
|44 强制 - 纯白之刃|cancelbladeofpurewhite.skl|26|43 级别 5|75C68C 起的允许表及普攻取消|
|73 胜利之矛|spearofvictory.skl|20|无|76982C，状态 40|
|74 忏悔之锤|hammerofcontrition.skl|40|97 级别 8，73 级别 5，27 级别 5|769B1D → 770979，状态 41|
|81 正义审判|judgement.skl|45|97 级别 10，73 级别 10，28 级别 5|FE8650 → 7671CF，状态 10|

状态 10 复用 `jobs/priest/common/cast/mod.rs` 的施法排序、`character/casting.rs` 的投掷对 2 和速率来源 4。职业动作使用 `jobs/priest/crusader/attacks/mod.rs`。按键匹配、技能消费、冷却、物品、状态队列与公共取消表分别经过 56B360、+78C、+2A0 所在的通用路径。28、74、81 的 3037 需求由各自 SKL 声明并走 5636D0。无 44 时普攻不能以 43 取消。其他五项没有对应的强制表入口。

### 武器和取值时机

`character/priest/priest.chr` 的 `[weapon skill info]` 每行依次为物理 MP、物理冷却、魔法 MP、魔法冷却。5631F0、563460 使用当前武器表后再处理指令优惠、装备和附加修正。只在 43、73 的 `[weapon effect type]` 看到 `[magical]`，因此这两项读后两列。其余本页技能不读武器倍率。下表只记录原文件，代码由 `PlayerCharacter::install_weapon_tables` 读取，`change_weapon` 会重新安装。空装备的默认武器和角色 13 插地离手分别由装备系统与意念驱动维护，不能把空槽和离手一律解释为武器编号 5。

|武器|魔法 MP / 冷却|CHR 出手和命中音|CHR 命中类型|
|---|---|---|---|
|十字架|0.95 / 0.95|R_CROSS、R_CROSS_HIT|blow|
|念珠|1.15 / 1.05|ROSANY_01、R_ROSANY_HIT|blow|
|图腾|0.90 / 0.95|R_TOTEM、R_TOTEM_HIT|blow|
|镰刀|1 / 1|R_SCYTHE、R_SCYTHE_HIT|cut|
|战斧|0.85 / 0.90|R_AXE、R_AXE_HIT|cut|

这些名称属于 CHR 的通用命中和武器音选择。技能动作本身在 76F678、7703B8、770528、770979 和 774D12 使用原施放速率、各自的 ANI 和 ATK，技能的独立声效另行加载。75C3BE 的离手限制没有列出这六项。未在此链发现按武器子类切换技能动作、霸体、无敌或强制许可的入口。EQU 的攻速、施放、基础物魔攻击、精通和装备技能等级沿用已有属性系统。43 的攻击和动作参数在入态时读取。74 的身体攻击和冲击波分别在入态和第 11 帧读取。27 第 3 帧、28 和 81 出手、73 投掷第 1 帧取物件参数。技能物件保存生成瞬间的参数，换装时不会重写先前发出的 15h。攻击来源属性和技能附加区按各自的原入口取值。

## 状态和物件

构造共用 61592D → 61ADFC 表、4FA8F0 生成路径和 944CEE 接收路径。以下 15h 的初始化数据由 `attacks/creation.rs` 生成，物件类在 `passive_object/factory.rs` 选择，`passive_object/crusader_attacks.rs` 负责独立的动作、附层、PTL、命中和退场。图像和受击框都取实际 ANI 时钟，600F60 的全屏效果交给 `actor_view.rs` 的既有图层和宽屏视口。证据没有为六项追加无敌窗口。对强制投掷、抓取与霸体分别按下列入口处理。

联机控制权、怪物归属和 Citris60-Server-src-20261206 的 PartyRun、PartyRegistry 文件版本见[组队战斗](../resources/party-combat.md)。24004、24005、24022、24026 从各自虚表的 +194 更新入口 6A7320、6A8BA0、6B20E0、6AC9F0 分别进入 6A7784、6A8DC6、6B2179、6ACBDF 的 +170(0) 申请回收。24023 走通用 `[on end of animation]`，4AAB91…4AABB5 检查主动画结束，4AAD47 调相同的 +170(0)。五种物件的 +170 均为 4ABA40。4ABA62 调用 4A5DD0，4A5DDD…4A5DF1 核对 +16C 与 10DC134 的控制者之后才发出 17h。接收端动画到期要保留已登记的物件，等待 9459A1 通知注销。这里复用 `native_controls` 和 `request_native_removal`，不修改另一路强制注销的 +170(1)。

### 27 圣光沁盾

* 7703B8 以 CHR 额外动作 35 的前三帧时长和当前施法时间设置速率。7641CA 在第 3 帧从身前 100 生成 24004。6159B7 → 5F8B00，虚表 D6B904，6A6F50 安装。参数为 L0 耐久，附加区 18 字节依次为五个 WORD 的 S0、S1/2、S2/2、S3、S4，以及两个 DWORD 的 L1、F2。
* 6A7A25、6A6DB0 进入状态 2 并启动 Wall1，地面槽 6 的两个偏移为 (-78,40) 与 (78,-40)，按时间渐显。第 1 帧挂上 1～5，层号 -1～-5。6A70C0 的存活与敌对检查、6A6CF0 的 Y、Z 和斜面范围、6A7130 → 5AC9A0 的附加、6A7687 的逐受体跟随共同控制推移。面向方向为 d 时，脚点到墙的距离是 d × (目标 X − 墙 X) + 2 × (目标 Y − 墙 Y)。6A733F…6A7514 在目标落到墙后时停止移动，否则按 S0 前进。6A716D 取 S4 作为 X 轴推移速度，受体 Y 不变。共用 ContactPulls 和 5AC180 的逐像素地图通行。
* 实际耐久走玩家护盾命中与 4AC520、4AAA00 的七项状态 1。重复状态不会重复扣血。6A6C27、6A7518 和 6A78C5 依次对应受击、耗尽或到时、状态 3 的消散，槽 8～13 播放退场，附加 DeflectWall.ptl。DW_OPEN、DW_MOVE_LOOP、DW_DEFENCE、DW_OUT 对应开盾、前进、受击、结束。

### 28 圣光球

* 777DBA…777F49 取 S0 出手时长，从身前 60、高 60 生成 24005。6159F1 → 5F8C60，虚表 D6BC9C。参数为 F0，附加区 24 字节依次为 WORD S1、DWORD L2、DWORD F1、WORD S2/2、单精度 S3 × 0.1、单精度 L3、DWORD L4。
* 6A8630、6A89C3、6A8BA0 以 BeforeDodge、BeforeNormal、Floor 显示起手并在第 2 帧启动 FlashGlobe.ptl，S1 决定重置命中间隔。经过 L2 进入状态 3，使用第二个 ATK，时钟切到 AfterDodge、AfterNormal 和 Delay。第 3 帧执行 6A89F0…6A8B23。按敌对关系、半径和面向筛选，横坐标相同不限制朝向。
* +424 的眩晕使用概率、等级、时长三项。6A8A4C 的受体控制权检查及 +424、+428、+42C 分开处理。物件回收前由 `collect_native_target_commands` 收集实际受体请求。角色世界在 `resolve_player_status_attempts` 只提取 +424 的尝试，APC 经 `resolve_apc_target_commands` 汇入 `dispatch_native_commands`。角色使用 try_active_status，怪物复用 install_hit_statuses 的等级差、抗性与概率。控制席成功后送 0Eh，接收端不再抽签。PR_FGLOVE、HW_GET、FG_OUT、FG_EXREADY、FG_EXPLOSION 随阶段触发。

### 43 纯白之刃与 44 强制 - 纯白之刃

76F62C…76F790 取 CHR 额外动作 26、ATK 23。1 + L1 / 100 为速度系数，P3 − 100 写入攻击加成，F0 × 100 / P3 写固定项，(100 + L2) / 100 写入 +3BC。76F7C0 挂 Blade。75F7E7 成功命中时按受体半高依次显示 Hit2、Hit1，取同一次旋转与缩放，不额外产生攻击。75F820 只在 +404 给出站立硬直状态 3 时读取攻击方 +368(3) 经 46FD20 的僵直度、ATK +188、+178、+118。75F894 的 +540 复用 4C9960 的恢复力换算，不写回受体状态。75FA57…75FA96 只在计算时长大于 Hit2 原总时长时，延长 Hit2 的第 1 帧（从 0 起算）。75FAA3 → 521B70 把两层都挂在原受体；其余情形仍在命中时位置播出。动作声由 R_PR_ATK_01 与 R_WHITESWORD 提供。44 只参与职业取消表。

### 73 胜利之矛

* 76982C…7699DA 使用发动键组和状态时钟。状态 40 的 [0] 用 CHR 36，提早松手进入 [2,0]，持续按住进入 [1]。S0 决定到达满蓄的时刻，S1 只延长持有，出手 [2,百分比] 用 CHR 37。绑定、指令和触摸共用 ChargeInput、ChargeTime。WSPEAR_GET、WSPEAR_THROW、WSPEAR_THROW_BIG 和 R_SQUARESWDC_HIT 分别对应蓄力、普通出手、满蓄出手和满蓄命中。
* 7643F7…76455C 从身前 70、高 110 生成 24022。615D93 → 602E00，虚表 D83BDC。运动取 SpearOfVictory.ptl 的速度、俯角、[stop]。穿刺数量是 S2 或满蓄的 S3。11 字节附加区为 BYTE 百分比、有符号 WORD 攻击加成、DWORD 归一化固定攻击、DWORD S4 或满蓄的 S5。43F720 → BC7400 分别插值 P0/P2 与 F1/F3，再沿用 43 的百分比和固定攻击换算。
* 24022 的 15h 先核对角色或 APC 控制席、第二来源为空及 PTL 存在，再按多轴运动解码。接收者检查状态 40、投掷阶段、对象号、技能参数和原 PTL，不按通用直线运动解码。6B23B0 在满蓄时换槽 0。6B21E0 非 STUCK 命中消耗穿刺次数。6B221F…6B2352 从受体是否可命中、存活、阵营和防御反应筛选，按高度、20 度切线和原随机偏移装配技能号 0 的 1Ah。6B2520 → 6B2620 → 648810 → 5B9200 以物件为来源，5E2550、5E2590、5E26B0 将绑定受体交给共用的状态 9 约束、脚点和地图通行。Y 不变，Z 只往下降，X 超出 160 脱离。6B20E0 落地禁攻，普通和满蓄使用槽 1、2 的不同落地附层。

### 74 忏悔之锤

* 770979 使用 CHR 额外动作 38、ATK 29 和 F0，挂 Hammer1、Hammer2、Effect、Spark、Shock1、Shock2。76456E 在第 11 帧向前 290 生成参数 F1 的 24023，无附加数据。615DCD → 602EE0，虚表 D83F74。Floor.ani 按 OBJ 的 `[on end of animation]` 回收。HammerOfContrition.ptl、HammerOfContritionDisappear.ptl 和 Disappear.ani 的图形与命中相互独立。
* 75EC23…75ED9E 在身体攻击实际命中后使用 L2 的千分比和 L3 的持续时间。两者按地狱 S3、特殊编号 +630 的 S1、领主 422DC0 的 S2、精英 4A9920 的 S0、类别 18 的 S4 选择同一修正。控制席经技能 74 的 1Ah 传受体身份和时长。76127E → 77B440，虚表 DE48A4 的 +4C 对应 77B540。4FB700 → 4FF2C0 的敌对附加将同队和 200～204 视为敌人，不直接改队号。77B590 调整 Buff1 第 3 帧和两份 Buff2 的时钟。受体查敌、受击方攻击许可以及派生物件的友敌 ATK 开关共同读取敌对附加。来源独立持有受体关系，超时或换房撤销。

### 81 正义审判

* 778208 从 `data/skill/priest.sd` 的 `jdg x offset` 取横向偏移，生成 24026，参数为 F0，14 字节依次为 WORD S0、S1、S2 和 DWORD F1、F2。615E7B → 6033C0，虚表 D84ACC。75CBA1…75CC03 仅在 +2CF8 为 0、技能为 81、+2CF0 已进入 1 时打开 +2330。76AD3F 查询 +2308 的跳跃取消，76AD51…76AD8F 查询物件状态 4、5，物件未登记时才等待角色时钟 1000 毫秒。766597…76BBE0 在引导期间设置并释放霸体。施放层使用 Cast1～4、JUDGMENT_GET 和 PR_JUDGMENT。
* 6AC530 共 63 槽。0、1 的 Hit、ExpHit 承担攻击，6AD102…6AD1D8 的各自翻转通过 4BA080 对应动画实例设置，法阵按 S0 × 0.0025 缩放。6AD2B0 的状态 2 挂地面槽 2～8。6AC9F0 等待法阵完成再转 3，6ACAD1 按 S1 重置命中。6ACB42 和 6AC840 在各阶段更换 9～14 及破碎粒子。
* 6AD383…6AD4F5 索引 DC85E0、DC8640、DC8680 的 8 组轨迹。6ABF90、6AC270、6ACC40、6ADF50 控制星体、光剑和落地层，Sword3 通过双轴翻转显示。6AC270…6AC322 用 49DE20、49DE50、51BE50 投影。+1D0 为真且起点在目标左侧时以星体横坐标为左边，右侧反向。其余轨迹以上方星体的屏幕纵坐标为顶边，底边都取落点。549050 缺省边界来自实际视口，`WorldClip` 只约束这一条光剑的主体。6ACB25 进入 4 的参数为引导经过时长，提前终止可从状态 2 直接报 0。6AD53C、6AD7B7 挂天使和风。6AD96A 经 BC7400 从 F1 到 F2 按时长与 S2 插值。6ACBA5 等天使第 17 帧转 5，挂 39～62，换 ExpHit 与第二 ATK，执行震动、闪光、JudgementGlass.ptl，并在末层结束回收。

## 本地资源和验证

`tools/priest_crusader_attack_resources.py --build` 沿 CHR、OBJ、ANI、ATK、PTL 和独立动画引用展开 146 份脚本，复用共用图集后增量为 46 个 IMG、41 个音效标签。增量包由 `crusader-attacks-resources.json` 的 6 个图像包和 `crusader-attacks-audio.json` 的 2 个音效包组成。共用素材由原挂载列表提供。没有把脚本解包到运行目录。

`.venv/bin/python -B tests/test_priest_crusader_attacks.py` 执行 4 项本地检查。隔离执行原 7641FF、777E25、778208 的打包，76F67E、76F6DC 的攻速和攻击，764411 的插值、穿刺量和 11 字节，以及 7645BA 的冲击参数。外部技能读取、分类和攻击字段存储由测试桩提供，其余运算和组包由原指令执行。地下城和决斗场使用各自原等级行，矛另测 0、1、19、50、90、99、100。检查增量包 SHA-256、目录数及全部输出 IMG 与来源的字节一致性。

本轮测试记录在 `artifacts/priest-parallel/attacks/`。各项验证的对象如下。

|命令或筛选名|已验证的路径|结果|
|---|---|---|
|`.venv/bin/python -B tests/test_priest_crusader_attacks.py`|原 SKL、x86 参数、资源字节和目录|4 项通过，`python-final.log`|
|`cargo test --offline --locked -p dnf-game --lib crusader_attack`|六主动释放，43 和 44 普攻取消及硬直延长，27 受击与推移，28 朝向与范围，73 快捷键、指令、松键、满蓄、停顿和 1Ah 拘束，74 敌对附加，81 跳跃提前中止，换房与两模式换武器|9 项通过，`nine.log`|
|`dnf-game --lib` 的 `passive_object::`、`crusader_attack`、`noirpera_destroy_peer`、`summon_death_and_destroy`、`priest_awakening_peer_sequence`|通用 +170(0) 接入后的物件、同房和组队回归。此批在加入 73 的独立指令测试前运行|147 项通过，`regress.log`|
|`priest_crusader_attack_udp`|两个洛兰房间实例，均装入实际角色快照。五种武器和空手共六次触控释放。环回 UDP 套接字经 NUDPCore 重发、确认和去重。检查角色 05h、五种物件的 15h、阶段和 17h 回收，另验证 24022 的错误角度、错误施法者、第二来源和错误蓄力值|通过，`final-client.log`|
|`priest_crusader_attack_render`|六主动的 `Canvas::desktop()` 854×480 右向与 1067×480 触控左向。按阶段比较保留画布与完整重绘、移除特效后的可见像素差，经过正式技能环和取消输入|通过，`final-client.log`|

客户端两项使用 `RUST_MIN_STACK=33554432 cargo test --offline --locked -p dnf-client --lib priest_crusader_attack -- --test-threads=1` 对应的测试程序。队伍测试的 1Ah 实际受体通知、怪物霸体与抓取资格、跨进程或跨机实战均不在该 UDP 用例内。1Ah 两端受体、5E2590 的跟随和注销分别由游戏库的进程内回放覆盖。离屏测试只验证本项目绘制一致性，不能替代物理手机与原版听感验收。

尚未用原版运行画面逐像素比对纯白 Hit2 的跟随时间或正义审判光剑的个别边缘。仍需核对忏悔对全部特殊 AI 与玩家对战组合的覆盖、联机重排和掉线恢复。未将这些内容列作已验证的原版行为。
