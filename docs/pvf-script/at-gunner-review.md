# 女神枪手转职和觉醒联合复核

## 版本和范围

以本地 Citris-60 的职业 5 为准。Script.pvf 的 SHA-256 为 5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230，raw-exe/DNF.exe 为 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a。项目归档包含宽屏修改。对比使用 skill/skilllist.lst 的职业路径、skill/atgunnerskill.lst、原 Strings/skill.txt 和每份 SKL 的原始字节。[登记表](evidence/at_launcher_roster.tsv) 的 group 是枪炮师视角，跨职业判断使用适用职业、普通上限、二次转职上限和偷学列。

|转职|本职项数|觉醒被动|觉醒主动|证据|
|---|---:|---|---|---|
|漫游枪手|16|94 隐匿切割|100 双枪极舞刃|[沾血蔷薇](at_ranger.md)、[触控与组队](at_ranger_touch.md)|
|枪炮师|18|93 超温重火器|97 远古粒子炮|[重炮掌控者](at_launcher.md)、[技能及前置](at_launcher_roster.md)|
|机械师|13|95 G系扩张|96 改装 : G-0战争领主|[机械之心](at_mechanic.md)、[机械空投与拦截机工厂](at_mechanic_air.md)|
|弹药专家|16|99 弹药强化|98 EMP磁暴|[战争女神](at_spitfire.md)、[装填和支援](at_spitfire_catalog.md)|

120 项包括 63 项转职、8 项觉醒、44 项未转职列有上限、3 项其他精通或生产（173、183、187），另有 172、174 两项原表上限全零。阿尔伯特的 2、11、40、42 按本职与跨职区分，同一个技能只算一次。47 项技能有前置，共 62 对编号和等级。未发现未登记的前置或重复编号。两职业的 [learning_tests](../../crates/game/src/jobs/gunner/learning_tests.rs) 复用一套表驱动测试，分别检查原档、各成长的导师与偷学上限、每对前置刚好满足与单独低一级。

[前置学习路径](../../tests/test_at_gunner_paths.py)另从同版 CHR、凯丽、赛丽亚和阿尔伯特的原表出发。按四个转职分别展开到无前置项，逐项验证父技能能从授予或学习达到所需等级，拒绝循环。计算以 60 级、无契约、已开放偷学为条件，逐条判定资格，不假设可同时付清所有技能的 SP。

|觉醒主动|直接前置|间接前置（含职业授予）|
|---|---|---|
|100 双枪极舞刃|6 钉刺射 5 级、32 三重控制 1 级、35 音速劫击 5 级|3 上旋踢、7 刺踢、47 浮空弹各 5 级|
|97 远古粒子炮|39 激光炮、75 FM-92 mk2榴弹各 5 级|12 M-137格林机枪、40 反坦克炮各 5 级|
|96 改装 : G-0战争领主|81 改装 : G-3捕食者 7 级|80 改装 : G-2旋雷者 5 级、79 G-1科罗纳 3 级|
|98 EMP磁暴|57 G-35L感电手雷 5 级|30 银弹 5 级、56 G-14手雷 1 级|

## 共同消费者

- [普通枪弹](gunner-ammo.md)按武器、装备、技能及弹种建立每发物件。贯穿在 [PassiveObject](../../crates/game/src/passive_object.rs) 依受体抗性抽样，出手者决定停止，成功命中回调和注销顺序由同一物件维护。抓取用 [钉刺射](at-gunner-spriggan.md) 与 [重火器](gunner-heavy.md) 的申请、绑定、跟随和放开路径。动作 DAMAGE TYPE、附加对象、主动的设置与撤销共同决定霸体和无敌。
- [定点物件工厂](../../crates/game/src/passive_object/lifecycle.rs) 由 spawn_skill_stationary 与带初始化回调的 spawn_skill_stationary_with 共用登记、初始附加区、控制席发布和接收席身份。父对象派生、第二归属和订有固定落点的物件仍由实际创建者校验。移动物件从 PTL 和 15h 构造 ParticleMotion。04h 同步角色运动、05h 切换动作，两者均不能替代 15h 载明的发射坐标。
- 944F66…944FC0 的 [定点校验](../../crates/protocol/src/peer/combat.rs) 和 944F0D → 93CDB0 → 521F20 的 [运动校验](../../crates/protocol/src/peer/passive.rs) 各自保留可以复算的字段。手雷、75 母弹和 53 的 22209、22258 复用运动校验。98 复用定点校验。身份去重、权限、动作阶段和次数由各自调用者检查。参见 [FM-92](at_launcher_grenade.md)、[光子爆弹](at_spitfire_photon.md)、[雷击和受体控制](at_spitfire_emp.md)、[本机和网络派发](at_spitfire_dispatch.md)。
- [蓄力](../../crates/game/src/character/charge.rs) 负责发动键组、松开、角色时钟、插值及进度。技能从本职业 SKL、SD、实际装备和当前战斗场景取得参数。93 的目标表是 EXE 中的七个编号，枪口、动作号、对象编号及协议字段长度与 SKL 的等级和静态列分开复核。
- 703500 的走射方向取物理速度，15、64、100 共用 [change_pose](../../crates/game/src/jobs/gunner/ranger_rapid/walk.rs)。观察席消费 04h，纵移与换手保留步态，100 同时管理枪身和身体线条。6FE687 的 10h 为十进制 16。G-0 经 4F1C63、66A0DE、470BD0 和 66D167 区分目标，人物与 APC 使用 S3，普通且不带对应类别的怪物使用 S2。伪装 S1 是直径。
- [批量资源准备](../../tools/common_skill_resources.py) 在已有公共依赖后先生成共用重火器包，再生成女枪炮师增量。[重建回归](../../tests/test_at_launcher_rebuild.py) 移除两组清单与 NPK 后在临时目录重包并核对正文。原包中 DIFFUSION_GUN_EX 对应的 diffugun_ex.wav 缺失，POWER_UP 原始键带尾空格而调用不带。遵循原查找，未另选近似声音。

- 后续复查见 [混合消息和贯穿注销的原版回放](at_gunner_dispatch_origins.md)、[项目收件与双客户端样本](at_spitfire_dispatch.md#项目中的收件入口)、[两处音效的注册与播放链](at_gunner_sound_review.md)。

## 验证边界

回归区分隔离原指令、Rust 同进程多席、独立临时频道、宽屏离屏绘制和模拟触控。原始登记一致只说明输入相同。独立客户端共用一台机器，触控为宽屏逻辑和像素检查。未用手机硬件测帧率与手感，未以原客户端窗口逐帧比对全部技能，未做异地公网、断线转移全集或完整实战决斗场验收。
