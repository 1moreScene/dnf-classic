# 光子爆弹（女神枪手 53）

## 文件和入口

原程序、PVF 和服务器版本同 [弹药强化](at_spitfire_reinforcement.md)。下表为从本机 PVF 读出的 SHA-256，地址使用原程序虚拟地址，静态列 S 和等级列 L 从零开始。

|路径|SHA-256|
|---|---|
|skill/atgunner/napalmbomb.skl|c9b8ebc8df9c5026c078f4b25d79f543d1f4e147c1e552cfe203b128d4ff8f6e|
|character/gunner/effect/animation/atnapalmbombshoot.ani|84562446dcc93ee40ec9d593672e47e42b08ac4e7ca687612f19ae171dfa6d41|
|passiveobject/character/gunner/atnapalmbomb.obj|83d9a82482defc84fcddc2d61ac5bfb8d42ca1ed4cc9910785d069805eedb42d|
|passiveobject/character/gunner/atnapalmbombexplosion.obj|84ef0d5953cfeed5fd99b0662b73ff114af2145012eb1824471e90315eb809a9|
|passiveobject/character/gunner/particle/atnapalmbombareafirelight.ptl|58b83cf7dd370bd17e29e2120222546f8d76a139f2400680aadfd4d6bf328751|

女枪表要求 40 级、每两级提升一次、前置 57 五级、转职 4 学习上限 20、技能上限 30、每级 35 SP。指令为 LEFT、DOWN、RIGHT、SKILL，消耗 3037 两个。地下城和决斗场各有十列，决斗场另有起始冷却和施放时间。以一级为例，地下城与决斗场对应的 L0 为 720 和 360，L5 为 372 和 186，L6 为 10000 和 6000，L7 为 200 和 100。战斗从当前模式的技能实例取值。

7220A1 经地面使用入口和 05h 射击状态记录发动键组。71623C 按施放时间乘 1000 再除施放速度，7163C8 归一化拔枪动作，716505、716879 用剩余读条限制最早出手时间并取 S1 蓄满时间、S2 额外保持时间。7171FD 选女枪语音 FG_LIGHTSHOT，71BF27 使用 FG_CANNONBALL_GET 和 CANNONBALL_READY。4DFB40、4DFD50 处理蓄力附层。724E49 查询本次按键组，708E9F 用 1Ah 传四字节时刻，6FE6F0 涉及强制放枪。项目复用 character/charge.rs、枪械射击状态和命中停顿时钟。

## 出手时读取的全部列

71B162 将枪口效果指向 DDB9F8 的 ATNapalmBombShoot.ani。71B218…71B4FB 通过 +670、+6A0 取实际等级与技能。下面各列均传角色作为修正者。首三项分别按 43F720 从 100 插值至 S3、S4、S5，乘原值后除 100 取整。L0 另减 100。其余列不受蓄力比例影响。

|15h 附加区字节|读数|消费|
|---|---|---|
|0…1|L0，4D9B00 至 562760 种类 13|爆炸武器修正|
|2…3|L1|爆炸直径及弹体缩放分子|
|4…5|L2|区域直径，整除二得半径|
|6…9|L3、L4 各两字节|区域内两种速度的减益，按 0.1 换算，女枪原表为零仍读取|
|10…13|L5，伤害种类 0|持续区域固定魔法伤害|
|14…15|S0|攻击间隔毫秒|
|16…17|特别指定一级的 L1|飞行主体缩放分母|
|18…21|L7 乘 0.1，单精度浮点|区域眩晕概率|
|22…23|L8|眩晕等级|
|24…27|L9|眩晕时长毫秒|

71B400…71B474 根据 +2414 决定是否追加最后十字节，71B479…71B492 在 22209 和 22258 之间切换。L6 单独作为物件参数传持续毫秒。DDB978 的 Particle/NapalmBomb.ptl 给出速度、俯角和落地行为，71B4FB 调用 4FA610，71B50B 播放 NAPALM_SHOT。收端依 05h 与 1Ah 复原动作，校验控制域、物件、PTL 和附加区后只安装一次。

## 飞行、落地、独立爆炸与持续区

614598 在 61AC94 上按物件号减 56F1 索引。22258 走 6145D9、6145FB、5F6410，+898 为 1。67D090 安装上述数据。67D271…67D3AE 在三个异常槽寻找首个空值 18，写入眩晕 3。ATNapalmBomb.atk 是魔法光属性，SIZZLE_HIT。67D25F 缩放 Bullet.ani。空中不使用该攻击框结算区域伤害。

67DB30 落地时拆除弹道和主体，震屏参数为 4、400。67DB90、67DBE5 仅控制方以 22258 为父，按 +898 选择 22259，传中立方向、落点 X、Y、高度零、爆炸修正和两字节直径。22259 经 614615、61463B、5F6590，5EC8B0 安装伤害和 BOMB_05，5F6A30 按直径除 174 缩放 ExplosionDodge.ani 和负一层 Explosion.ani。ATNapalmBombExplosion.atk 为武器魔法光属性，命中声 BL_SHELL_HIT。只有这一物件命中时经 D668E4 的 +268 即 5F65F0 另读 99 的 L17、L22…25，创建感电 42006。持续区不重复该追加。

67DD65…67DE35 按区域半径除 225 缩放六个 ETC。落地先装 AreaAppear1、2（ETC 2、3）。67CE0E…67CEC8 检查 ETC 2 的 +168 结束标志 0x20，经 +108 卸下两层，再经 +104 安装 Area1、2（ETC 0、1）。67CEEA 调 AD8720 取得 ETC 4 的实际时长，以剩余时间决定何时换成 AreaDisappear1、2（ETC 4、5）。各阶段只保留本阶段的一对，其他附层保持独立。67DE42 播放 10000 组 BECK_CIRCLE_LOOP。

67DC69 根据显示档位从 DC22A0 读 0、10、20 次初始散点尝试。67D97C 使用 DC2410 的 AreaSpark.ani，67DA71 跳过男枪的第二层火苗。67D7B4 指向 DC2330 的 Particle/ATNapalmBombAreaFireLight.ptl，以 Spark1、Spark2 为候选，按 PTL 自身寿命、透明度、随机范围发射。67DEA3 在最后 1500 毫秒前使用独立间隔计时器。两次采样均按场地纵轴比例和 4A6CE0 的距离门约束。

67DE7E、578200、578430、67D640 管理区域成员及速度修正。67D4E0…67D57F 由控制端对当前受体脚下位置调用 4FAF50，标志为 1、1。观察席消费 13h。67DFD6 到期移除，17h 同步物件结束。角色中断时清理未发射的动作，已落地的物件独立计时。

## 动画实例与绘制

女枪枪口和 22258、22259 的 13 份 ANI 共 60 帧，二进制帧参数中均未发现 24 号字段 `[FLIP TYPE]`。71B1BA 创建枪口、67DA0D 创建电火花时调用 4BA680，再经 4A1690 构造实例。局部反汇编复核 4BA680…4BA6A1、4A1690…4A17E5、71B13C…71B528、5EC8B0…5EC947、5F6410…5F658F、5F6A30…5F6ACF、67CDF0…67D039、67D090…67D3FA、67D720…67E032，未见直接调用 4BA080。这个结论只覆盖列出的代码段。项目保留 ANI 实例、主体朝向、粒子方向、附层次序与缩放，沿用 [54A6C0 至 BBC420 的公共绘制器](ani.md#实例覆盖与绘制)。

## 复核范围

- `.venv/bin/python tests/test_at_spitfire_photon.py -v` 在隔离 CPU 执行 71B218…71B4FB、67D271 的读写，保留原 43F720、4D9B00 和缓冲区函数。注入逐列可辨的地下城和原决斗场七级数据与模拟虚方法，核对未蓄和满蓄、一级 L1、末尾三列、对象分发表、散点表和跳过已占用的状态槽。计时、技能等级查询、装备和 PTL 取回在外部模拟。
- `jobs/gunner/shooting/spitfire_napalm/tests/at_spitfire_photon.rs` 检查真实快捷键、指令、停顿、双端对象和 99 命中采样。`client/src/dungeon/at_spitfire_photon.rs` 用洛兰左右朝向回放检查宽屏画布、局部重绘和换房。桌面 854×480 快捷键点按，触控 1067×480 先取消再长按蓄满。飞行中取起始高度的一半，出现和常驻分别按 ETC 2、0 取样。独立爆炸 22259 已结束且常驻经过 L6 时长的一半时另采一帧，便于看清持续区。消失按 ETC 4 的首帧、ANI 一半、最后物件与粒子都移除三次复核。画面样本用于检验本项目的渲染与计时，不能替代对原版客户端的逐帧比对。
- 原程序的完整帧序、原版音画同步、真实设备上的触控与跨机网络时序尚未比对。

### 15h 的创建坐标

71B4FB 进入 4FA610，93D012…93D028 用三个 DWORD 写发射点。944F0D → 93CDB0 读三轴，944F1F → 521F20 在 521FF4…522026 应用。这一操作与角色的 04h 坐标同步分开。手雷、75 母弹、53 的 22209 和 22258 复用 [PassiveObjectPacket<ParticleMovement>::matches_creation](../../crates/protocol/src/peer/passive.rs)，按包内发射点建立 [initial_motion](../../crates/game/src/passive_object/moving.rs)。调用者检查有效出手、席位和未占用的物件编号。公共方法核对两组归属、模板、参数、运动方向、各轴运动、重力、旋转、寿命、落地规则、透明度和完整尾部。固定落点及子弹群中心的关联限制仍由各自调用者检查。

[错位回放](../../crates/game/src/jobs/gunner/shooting/spitfire_napalm/tests/at_spitfire_photon.rs) 在观察席改变 X、Y。两端方向相同，改变重力或眩晕字段的包应被拒绝，有效包只创建一次，首帧 PTL 使用来包的三轴。
