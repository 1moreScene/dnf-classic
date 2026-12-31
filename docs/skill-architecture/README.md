# 0627 Squirrel API 与 Citris-60 Rust 公共能力对照

[离线检索页](index.html) · [逐项对照表（TSV）](0627-rust.tsv) · [58 个类和 15 组角色分派职责](classes.md) · [引用源码指纹](sources.tsv) · [359 条全局函数迁移清单](globals.md) · [883 条成员方法迁移清单](members.md) · [第四阶段状态回调、对象与事件](phase4.md) · [第五阶段上挑、盖波加之拳和男女 C4](phase5.md) · [第六阶段职业迁移](phase6.md) · [逐技能清单](phase6.tsv) · [第七阶段公共层与职业职责](phase7.md) · [第七阶段生产调用](phase7.tsv) · [第八阶段技能公共能力与联机分派](phase8.md) · [第九阶段技能归属与测试隔离](phase9.md) · [第十阶段入口、物件分派与公共能力复用](phase10.md)

从 0627 EXE 的游戏登记和回调调用点出发，先按所属类、参数、返回读取和作用域区分接口，再到 60 版的原生证据和 Rust 源码中查找职责。所有条目都保留了原名与调用位置。建议先看 [48 条角色耦合记录的分组](classes.md#仍由角色层协调的职责)，再根据具体技能检查状态、对象和联机的实际消费者。

在项目目录中用浏览器直接打开 `index.html`。可输入多个关键词联合检索，如 `GetLevelData IRDSQRCharacter`、`C4 角色耦合`、`4FC5B0`，也可直接输入编号 `B105`。检索页可导出当前筛选的全部行。代码托管页面或编辑器不执行 HTML 脚本时，直接使用 TSV 和类索引。

## API 命名约定

**API 名字参考 0627 的设计，只去掉原版为 Squirrel 注册使用的 `sq_` 前缀。** 该前缀属于脚本接口。类名、其余拼写、大小写、下划线与动态后缀均保留。约定用于后续 Rust 公共能力设计。原始登记、补全源文件和脚本调用仍使用原名，现有 Rust 符号按源码如实列出。

| 0627 原名 | 参考 API 名 | 使用范围 |
|---|---|---|
| [sq_GetLevelData](index.html#A1047) | `GetLevelData` | 全局接口，显式接收角色 |
| [IRDSQRCharacter.sq_GetLevelData](index.html#A612) | `IRDSQRCharacter.GetLevelData` | 保留三个成员重载 |
| [CNAvenger.sq_getLevelData](index.html#A833) | `CNAvenger.getLevelData` | 保留小写 g，原表只有三参和一参 |
| [IRDSQRCharacter.sq_timer_](index.html#A801) | `IRDSQRCharacter.timer_` | 字段尾部下划线保留 |
| [sq_LoadSkillEffect_%s](index.html#B81) | `LoadSkillEffect_%s` | 保留回调名称模板 |
| [CNRDSkill.isInCoolTime](index.html#A241) | `CNRDSkill.isInCoolTime` | 没有前缀，原样保留 |

本次 775 条记录按此规则生成了不同于原名的参考名，包含 350 条全局函数、417 条成员方法、4 条字段和 4 条回调。**参考名不能作为唯一键**。按登记编号或回调路径定位，比较受体、签名、分支与返回读取后再决定能否共用。

例如 [A944](index.html#A944) 的 `CNAvenger.sq_getAttackAni(int)` 与 [A954](index.html#A954)、[A955](index.html#A955) 的 `CNAvenger.getAttackAni(int)` 均会得到 `CNAvenger.getAttackAni`。前者传入 `00BA8F40`，后两条传入 `005AC7B0`。只能认定后两条是同目标重复登记。三条都保留，避免覆盖不同目标。

## 全局函数迁移

[逐项清单](globals.md)按登记号列出原始分类、当前入口和直接调用位置。原表中的“公共入口”“分散实现”“局部参照”等分类记录开始迁移时的复用条件。已接入条目的 `Rust入口` 第一项指向当前同名函数，其余位置保留实现依据。脚本注册和 60 版原生证据分别查原表中的 `0627调用点` 和 `60证据范围`。

| 模块 | Rust 入口 | 调用约定 |
|---|---|---|
| 技能与输入 | [skill](../../crates/game/src/global/skill.rs)、[input](../../crates/game/src/global/input.rs) | `GetSkill` 从角色集合取出实例。显式传入列、等级和所有者修正链。借用已选中的技能时省去重复查表。分别处理物理按键、逻辑键历史与指令。 |
| 对象和状态 | [object](../../crates/game/src/global/object.rs)、[state](../../crates/game/src/global/state.rs) | 角色控制权、实际状态和等待提交的请求各有来源。强制请求保留死亡保护、优先级与确认顺序。怪物构造、ACT 与训练条件共用可抓取开关。 |
| 空间与运动 | [motion](../../crates/game/src/global/motion.rs) | 对象距离使用世界 XY。等比例标记、纵深修正、负数截断和整数回绕均保留。投影到屏幕的 Y−Z 先由原调用者计算。 |
| 动画和攻击 | [animation](../../crates/game/src/global/animation.rs)、[attack](../../crates/game/src/global/attack.rs) | 原实例负责时钟、帧事件和附层。主体、独立逻辑动画及纯表现动画分开推进。攻击配置作用于当前副本，换攻击时由原有安装流程清理历史。 |
| 异常和表现 | [status](../../crates/game/src/global/status.rs)、[effects](../../crates/game/src/global/effects.rs) | 现有 `IsSetActiveStatus` 会消费控制端随机数，成功后继续申请异常。禁止在其后重复发包。次数图标只生成显示记录，由原有 HUD 绘制。 |
| 对象生命周期与联机 | [projectile](../../crates/game/src/global/projectile.rs)、[network](../../crates/game/src/global/network.rs) | 登记前安装等级、直接创建者及网络绑定。13h 公共入口在控制方已确定命中资格及 STUCK 后构造正文。15h 定点创建沿用控制席和观察席各自的身份来源。收到 17h 后的销毁不回送。预警标记的完成事件决定子对象的创建时刻。 |
| 客户端 | [draw](../../crates/client/src/global/draw.rs)、[window](../../crates/client/src/global/window.rs) | 裁剪恢复前一层边界。窗口管理器持有句柄、焦点和延迟关闭队列。鼠标位置使用已经换算的逻辑坐标。学习预览通过后由 `requestBuySkill` 打开确认窗。 |
| 数值、粒子及副本 | [math](../../crates/game/src/global/math.rs)、[particle](../../crates/game/src/global/particle.rs)、[stage](../../crates/game/src/global/stage.rs) | 调用者保留随机流和精度，发射器、粒子及绑定对象分别计时，副本类别只读本版声明。 |
| 场景与结算 | [stage](../../crates/client/src/global/stage.rs) | 查询本机会话和已经打开的结算窗口。发牌和翻牌继续读取本版资格、归属以及关闭时钟。 |

[第二轮逐项核对](globals-review.md)覆盖原清单的 138 个未接入和 15 个待核实登记，分开列出 0627 入口、60 版证据及复用限制。后期独有、没有原调用和同版证据不足的项目保留说明，不创建占位实现。

### 适用范围

- A1023 仅借用受体的禁用位，ACT 在处理本帧其他字段时也能独立写入。抓取资格继续由目标按攻击类型检查。A1316 共用地图和召唤 APC 的创建流程，保留各自的席位绑定与主人解析。
- A1161 只覆盖 60 版已通过预览的单次学习。确认时重新核对技能、前置和 SP，仍由成功回包更新技能。未接入后期升降级和数量参数。
- 引用和返回值采用项目中已有的 Rust 类型。A1047、A1048 拆成选实例和读列两个步骤。A1185、A1186 只抽取当前已有的被动倍率合成步骤，技能类别和精通来源由原有职业代码选择。
- A1126 只接入方向零、步长三的释放落点查询，调用者负责写回。A1127 在 0627 的 5A3E27 传入方向负一、步长三，60 版仅复用等高搜索，写回和失败分支留在原调用处。A1101 和 A1205、A1206 已按两版解析及复制链对齐到 `[hit info]` 的整数和浮点列。A1209 的独立强制僵直字段仍未在 60 版确认。
- A1335 现有角色调用传入的是 `CharacterRuntime::elapsed_ms`，沿用本项目从角色创建起计时的语义。登记相关的对象 +50 计时器和角色 +20 的通知计时器在暂停期是否一致仍需核实。A1333 只覆盖当前模式静态整数列数。两项均保留原表中的证据边界。
- `GetGroup` 与 `GetUniqueId` 在组合网络身份时由 `GetObjectId` 调用。A1091 由独立物件示例调用，A1234 和 A1338 在边界测试中使用。清单中的调用示例用于定位源码，覆盖数量不表示一项 0627 登记的所有分支均已验证。

### 检查全局入口

```sh
.venv/bin/python -B tools/skill_globals.py --check --calls artifacts/skill-architecture/globals/calls.tsv
.venv/bin/python -B tools/skill_global_evidence.py --output artifacts/skill-architecture/round2/verified
.venv/bin/python -B tools/skill_capabilities.py --check --pe artifacts/squirrel60/0627/0627-static.pe
.venv/bin/python -B tests/skill_architecture/global_functions.py
.venv/bin/python -B tests/skill_architecture/melee_globals.py
.venv/bin/python -B tests/skill_architecture/run.py --base artifacts/skill-architecture/melee/baseline
```

可选的 `--calls` 按模块导出所有检出的直接调用，标出登记号、定义、文件、行号和同一行内的出现次序。定向测试检查角色、物件、输入、受击、窗口和宽屏裁剪。另加 `--inventory` 从历史清单取 109 条 BUFF 命令，由[独立测试](../../crates/game/src/jobs/common/status_test.rs)按职业读取 A770。原图标清单的项目进度仍保留审计当时的状态。当前测试分别检查满血、低血，以及意念驱动离手与收回后幻影化身的允许位，不由图标覆盖率推断指令开关。双端输入、逐帧比较和观察席采样规则见[回放说明](../../tests/skill_architecture/README.md)。

全局函数的 `///` 注释保留原登记号，紧接着用一句中文说明调用它能得到什么或改变什么。按需补充单位、缺省值、失败条件和副作用。例如 `GetSkillLevel` 要说明返回当前生效等级，`IsSetActiveStatus` 要说明判定通过后会申请并安排同步。原版地址、字段偏移和实现步骤放在对照表、核对文档或相关实现旁。

新增或移动公共入口后，依次运行 `tools/skill_globals.py --refresh` 和 `tools/skill_capabilities.py --refresh`。前者按登记名及源码定义更新首个入口和逐项清单，后者同步检索页、指纹和底层链接。

## 收录范围与判断口径

| 分类 | 记录 | 公共入口 | 分散实现 | 角色耦合 | 局部参照 | 待核实 | 脚本适配 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 全局函数 | 359 | 81 | 94 | 2 | 124 | 15 | 43 |
| 类 | 58 | 12 | 18 | 0 | 18 | 2 | 8 |
| 成员方法 | 883 | 207 | 211 | 11 | 326 | 32 | 96 |
| 回调路径 | 241 | 56 | 93 | 35 | 43 | 6 | 8 |
| **上述四类** | **1,541** | **356** | **416** | **48** | **511** | **55** | **155** |
| 构造入口 | 4 | 0 | 0 | 0 | 4 | 0 | 0 |
| 字段 | 32 | 5 | 0 | 0 | 24 | 1 | 2 |
| 全局变量 | 10 | 0 | 0 | 0 | 0 | 10 | 0 |
| VM 与标准库 | 147 | 0 | 0 | 0 | 0 | 0 | 147 |
| **全表** | **1,734** | **361** | **416** | **48** | **539** | **66** | **304** |

- **A1–A1346** 按 EXE 游戏登记调用点编号。共 1,314 个限定名，含 854 个成员方法名。继承取得的方法不在派生类重复展开。APID 全局变量保留原始初值，仅作版本对照。
- **B1–B241** 按实际查名和包装器调用路径编号。共 202 个名称或键，含 62 个固定名、122 个名称模板、18 个附加效果事件键。29 个名称有多条路径，其中 26 个在参数类型、个数或返回读取上有差异。动态名称中的 `%s` 表示运行时拼入的名称，不枚举全部脚本文件可能生成的字符串。
- **V1–V147** 为虚拟机基础库、委托、数学、字符串、文件、流及 blob 等登记。保留类型掩码与检查数原值，不将其转换成游戏接口的显式参数个数。内部类 [std_stream](index.html#V147) 无独立补全声明。编辑器类型别名、示例及语言关键字不计入游戏类。

这些是调用记录数。多个记录可以对应同一项 Rust 能力，同一个 Rust 操作也可能依赖多个消费者。**不能据此计算还原完成率。**

| Rust 对照 | 含义 | 后续操作 |
|---|---|---|
| 公共入口 | 已有可供该职责复用的入口或类型 | 复用既有实现，核对调用前提与边界 |
| 分散实现 | 不同对象或流程各自承担部分能力 | 对比公共部分，保留控制权、资源、受体和顺序差异 |
| 角色耦合 | 公共角色或跨层分派仍掌握具体职业规则 | 优先收回到职业、动作或效果实例，保留原调用时点 |
| 局部参照 | 找到相近消费者，只覆盖部分受体、参数或行为 | 先补同版数据流与反例，再决定能否共用 |
| 待核实 | 当前证据不足以确定对应入口 | 继续追踪。若给出代码链接，它仅指向复查起点 |
| 脚本适配 | 脚本容器、查名、类型转换、资源句柄或语言运行环境 | 保留需要的游戏语义，避免引入第二套运行时状态 |

`60原生核查` 与 `Rust对照` 是两列独立判断。A 表复用同版调查，含 41 次原生函数对应、15 次局部读写对应、11 次公共读取函数、29 次同名 RTTI 与主虚表、4 次仅同名类文本、735 次相关原生证据、5 次版本差异和 506 次未定位。相关证据可能来自同一组重载的公共路径，不能证明每个重载都存在。B 表按触发职责对照，不由回调名推断 60 有同名虚函数。个人整理的补全说明只用于查阅。原生行为以同版 EXE、实际调用点和数据流为准。

## 影响重构的接口差异

| 记录 | 观察结果 | Rust 使用原则 |
|---|---|---|
| [A612](index.html#A612)、[A613](index.html#A613)、[A614](index.html#A614)、[A1047](index.html#A1047) | 指定等级、取生效等级、隐含当前技能和显式角色是四种上下文 | 共用 [level_data](../../crates/game/src/skill.rs#L765)。一参形式应先证明当前技能来源，不能无条件取上次使用的技能 |
| [A275](index.html#A275)、[A276](index.html#A276) | 同一 `removeLayerAnimation` 均为一参，分别接受动画实例与整数 | 保留两种查找方式。解除挂接时核对缓存是否应继续存活 |
| [B44](index.html#B44)、[B104](index.html#B104)、[B105](index.html#B105) | `onAttack_%s` 的角色与普通状态形式同为四参，前者读取整数，后者丢弃返回值。复仇者状态传三参 | [六阶段接收](../../crates/game/src/combat/hit_receive.rs#L118)保持同步。按受体区分处理，不用默认 false 代替缺少的 STUCK |
| [B47](index.html#B47)、[B108](index.html#B108)、[B109](index.html#B109) | `onBeforeDamage_%s` 分别出现一、三、四参 | 将攻击来源和接触框放在确实拥有它们的作用域中 |
| [A111](index.html#A111)、[A656](index.html#A656)、[A1307](index.html#A1307) | 同属状态请求，数据参数、优先级、是否强制和调用对象不同 | [状态仲裁](../../crates/game/src/character/state_requests.rs#L31)与[发包和本机接收](../../crates/game/src/combat/peer.rs#L103)分开，按收到的原状态号确认 |
| [A36](index.html#A36)、[B135](index.html#B135)、[B159](index.html#B159) | 周期配置和到期回调职责不同 | [IntervalTimer](../../crates/game/src/interval_timer.rs#L4)保留首轮及迟帧策略，[TimedEvents](../../crates/game/src/object_events.rs)管理到期派发 |
| [A1138](index.html#A1138) | `HoldAndDelayDie` 接收九参。60 已有延迟死亡处理 | [DeferredDeath](../../crates/game/src/character/hp.rs#L29)与[受体生命请求](../../crates/game/src/dungeon/battle/resurrection.rs#L7)支持相应环节。控制、解附击退及朝向仍按各自调用链确认 |
| [A327](index.html#A327)–[A329](index.html#A329)、[A1213](index.html#A1213) | 0627 三个中心成员都指向 `010931E0`，实际读 X。全局 Z 中心另有入口 | 保持 60 [CollisionBox::center](../../crates/game/src/collision.rs#L11) 按三轴独立运算，不复制后期别名行为 |

另有五次登记在两版间已查到差异。控制权判断 [A52](index.html#A52) 和 [A1026](index.html#A1026) 要区分本机、上级对象与控制者。[A181](index.html#A181) 的扩展快捷槽从 60 版的 216–221 变为 0627 的 198–203。[A244](index.html#A244) 与 [A248](index.html#A248) 分别涉及冷却复位和技能等级写入。保留本版的时间、学习等级和生效等级语义。

## 三个试点的落点

三个试点的状态入口仍在原调度位置运行。Rust 用 0627 的回调名称模板标识职责，例如用 `onProc_GaebolgPunch` 对照 [B130](index.html#B130)。后缀取当前项目动作名，不推断 60 版存在同名脚本。原生技能读取、请求队列、动作时钟和 1Ah 编码沿用已存在的 Rust API，未引入脚本运行时或为重载另建一套读取接口。

| 试点 | 已有执行路径 | 复核要点 |
|---|---|---|
| 上挑 | [职业动作解释](../../crates/game/src/jobs/swordman/attack.rs#L152) → [上挑入口](../../crates/game/src/jobs/swordman/common/upper_slash/mod.rs#L115) → [更新与退出](../../crates/game/src/jobs/swordman/common/upper_slash/mod.rs#L81) | `NormalAttackSkill` 进入 `NormalAttack`，保留攻击子状态和原确认号。霸体、两份附层和命中停顿使用主体实际时钟。 |
| 盖波加之拳 | [职业预检](../../crates/game/src/jobs/gunner/callbacks.rs#L150) → [角色动作](../../crates/game/src/jobs/gunner/mechanic/gaebolg/mod.rs#L131) → [对象创建与接收](../../crates/game/src/jobs/gunner/mechanic/gaebolg/object.rs#L48) | 首次到达或越过帧号 4 由控制席生成 22228。打断只撤开关。[斗志之歌](../../crates/game/src/jobs/gunner/mechanic/fighting_spirit/mod.rs)独立计时并消费召唤资格。[同版证据](../pvf-script/gunner-mechanic-awakening.md#L26) |
| C4 远程炸弹 | [职业输入](../../crates/game/src/jobs/gunner/spitfire/mod.rs#L126) → [装配与投掷](../../crates/game/src/jobs/gunner/spitfire/c4/mod.rs#L209) → [接触与收包](../../crates/game/src/jobs/gunner/spitfire/c4/contact.rs) → [独立炸弹](../../crates/game/src/passive_object/spitfire_tactical/c4.rs) | [女弹药表现](../../crates/game/src/jobs/at_gunner/spitfire/c4/mod.rs)与男弹药共用投掷动作逻辑，各自使用本职业技能和动作资源。[库存与期限](../../crates/game/src/jobs/gunner/spitfire/c4/inventory.rs)归施法者。换房由 [B51](index.html#B51) 对应的 `onEndMap_C4Remote` 撤旧目标和待交付消息，仍有库存时保留期限。角色与怪物受体沿用同一命中阶段。[同版证据](../pvf-script/gunner-spitfire-tactical.md#L33) |

试点在[全局技能入口](../../crates/game/src/global/skill.rs)使用 [A1047](index.html#A1047) 的 `GetLevelData` 与 [A1048](index.html#A1048) 的 `GetIntData`。Rust 借用已选定的技能实例，显式传原列号、所需等级和所有者修正。没有用 [A612–616](index.html#A612) 的成员重载猜测当前技能。提交动作走 [A1011](index.html#A1011) 的 `AddSetStatePacketActiveObject`，强制请求仍由 [A1307](index.html#A1307) 的独立参数控制。

三个执行检查按 [B146](index.html#B146) 保留 `checkExecutableSkill_%s`，斗志之歌按 [B70](index.html#B70) 采用 `ProcPassiveSkill_FightingSpirit`。它们仍在各自原有的短路位置执行。快捷栏预判与 C4 实际使用共用续投消耗选项。职业预检在旧动作退出前拒绝盖波加重入，上挑退出普攻时释放本次实例，缺参重入保留原子状态。

[A628](index.html#A628) 的速度来源由 [RateSource](../../crates/game/src/character/movement_control.rs) 表示。盖波加和 C4 共用 [stationary_extra](../../crates/game/src/jobs/basic.rs#L164)，分别取施放和跳跃攻击速度。开关与投掷附层走 [AddStateLayerAnimation](../../crates/game/src/jobs/player.rs#L219)，对应 [A781](index.html#A781)。上挑须重用两份缓存，继续由本技能管理。

[A1242](index.html#A1242) 的 `SendChangeSkillEffectPacket` 保留来源双标识、技能号和显式待发槽。1Ah 空载荷和双字节数据由客户端核对席位与 APC 归属，再由[角色职业分派](../../crates/game/src/jobs/player/skill_effect.rs#L85)。同号的 C4 投掷和格斗家速度通知不能互换。其余长度仍有按号分派，[B48](index.html#B48) 和 [B110](index.html#B110) 因此保留角色耦合分类。

15h 在协议层检查模板、身份、第二归属和数据长度。盖波加与 C4 均走[定点物件登记](../../crates/game/src/passive_object/lifecycle.rs#L436)。盖波加由[独立物件](../../crates/game/src/passive_object/mechanic_gaebolg.rs#L227)核对是否浮空，受体控制席提交反应。C4 在攻击方同步回调取得[受体快照](../../crates/game/src/combat/target_kind.rs)，按本席受体坐标附着。斗志之歌由[召唤接收端](../../crates/game/src/dungeon/battle/mechanic_awakening.rs)独立核对 16h 资格。

[回放与双端复查](../../tests/skill_architecture/README.md)说明了旧版来源、固定输入、逐帧字段、实测范围与复跑方式。

## 第二批单段近战

[B146](index.html#B146) 的发动检查和 [B134](index.html#B134) 的状态进入由各职业处理。[公共角色](../../crates/game/src/jobs/player.rs)保留请求仲裁、动作时钟和确认顺序。主体结束时由职业返回结束方式，普通单段通过 `GetCurrentAnimation`、`IsEnd` 和 `IsMyControlObject` 请求站立。切出时撤下本次附层，保留独立时钟和持久层。[B130](index.html#B130) 仍标记为角色耦合，其他动作尚未全部迁移。

| 职业入口 | 60 版输入与状态 | 职业保留的选择 |
|---|---|---|
| [普通鬼斩](../../crates/game/src/jobs/swordman/common/hard_attack/mod.rs) | 5 → 20，两个零参数 | `GetSkillLevel` 核对技能 6，蓄力和追击沿用[原分支](../../crates/game/src/jobs/swordman/techniques/mod.rs)。额外动作 1、ATK 0，等级列 0、1。静态列 0 只缩放两份附层。[78C38D、7944C6](../resources/initial-skills.md) |
| [前踢](../../crates/game/src/jobs/fighter/common/single_kick/mod.rs) | 46 → 48，无参数 | 上勾拳未受理才匹配。额外动作 42、ATK 12，等级列 2、3。列 0、1 交给 `SetCurrentAttacknBackForce`、`SetCurrentAttacknUpForce`。只有控制席根据当前方向选择静态列，观察席沿用位置同步。[6EACA8、6F258D](../resources/initial-skills.md) |
| [瞬踢、刺踢](../../crates/game/src/jobs/gunner/common/fast_knee/mod.rs) | 两性各自的 7 → 23，无参数 | 额外动作 14、ATK 3，等级列 6、0。眩晕、命中特效和速度依次读 2、3、4、5、1。旧 Rust 还会重复读取列 0。本次按同版顺序取值，保留命中特效缩放与 STUCK 的区别。[7218DF、70E6B3](../pvf-script/gunner-melee.md) |

### 怎样复用全局函数

- [公共请求](../../crates/game/src/jobs/basic.rs)先做一次指令匹配与技能使用，成功后交给 [A1011](index.html#A1011) 的 `AddSetStatePacketActiveObject`。[近战动作](../../crates/game/src/jobs/melee.rs)复用 `begin_motion`，经 `setCurrentAnimationFromCutomIndex` 和 `install_attack_info` → `SetCurrentAttackInfo` 安装角色的本次攻击副本。随后 `GetSkill` 按编号取实例，`GetAttackBonusRate` 与 `GetPower` 读取修正后的原列，沿用 `set_skill_damage` 的整数换算和 `SetCurrentAttackBonusRate`、`SetCurrentAttackPower`。
- [枪手续招](../../crates/game/src/jobs/gunner/common/mod.rs)在回旋中先查踢击，再查劫击。仅有效命中后由控制席通过 `GetSkillLevel` 和允许表开放[劫击](../../crates/game/src/jobs/gunner/ranger/sonic/mod.rs)。三重控制 32 的列 0 与列 1 分别作用于踢击和[浮空弹](../../crates/game/src/jobs/gunner/common/shooting/mod.rs)，通过 `GetCurrentAttackBonusRate`、`GetBonusRateWithPassive`、`SetCurrentAttackBonusRate` 合成，保留已换算固伤。浮空弹收招通过 `GetSkill`、`GetIntData` 取本职业静态列 0。
- 残影复用 `SetParameterOcularSpectrum`。眩晕走 `SetChangeStatusIntoAttackInfoWithEtc`，保留 ATK 的异常类型和附加参数。`SetAttackInfoHitDelayRateDamager` 写入第 5 列换算得到的 `[hit info]` 浮点值，保留独立的 STUCK 概率字段。
- [技能允许表](../../crates/game/src/character/skill_availability.rs)借用实际技能集合与按键检查器，基本键及[技能指令](../../crates/game/src/skill/commands.rs)均由 `SetKeyxEnable` 写入允许位。多个快捷键同帧按下时只采样最靠前的槽，另用踢击快捷键与劫击指令同帧触发检查职业优先级。见[定向测试](../../crates/game/src/jobs/gunner/common/fast_knee/action_test.rs)和[全局调用检查](../../tests/skill_architecture/melee_globals.py)。

## 来源与复查

| 来源 | 版本或 SHA-256 |
|---|---|
| 0627 原件 `0627dumped_.exe`，取自原静态副本生成清单 | `61b62e61a4d0c01c4733b6d511c36f9453aafdee96ac732f123368032ca53d76` |
| 本次复核的 `0627-static.pe`，保留原虚拟地址 | `3f8f7f806e411ac7f26bfc1c2b52f26ec4df17e3a21ae44b38343151ac1159ad` |
| 本地 Citris-60 `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| Rust 与补全 | 基于 `9349a4cdc556b3012057fe5e0f0dda323dafd7fa` 及工作区的试点、单段近战和公共接口改动。见 [Rust 源文件与补全文件的实际指纹](sources.tsv) |

主表 A 组从既有登记表和校订签名生成，B 组从既有回调调用链生成，V 组从独立虚拟机表生成。地址均为原映像十六进制 VA。表中 `?` 表示包装器有空值路径，不代表可省略该参数。`返回读取` 对回调表示包装器实际读取的结果。`历史出处` 沿用原生调查定位，旧行号可能漂移。当前 Rust 入口另用 `源码路径:行号#符号` 标记。

本次对照还复核了 60 版原生调查中 680 个不同代码地址的映射与首条指令、381 处历史引用的文件及行号范围，以及两张角色主虚表的选定槽位。这项检查能发现错版、失效地址和越界引用。函数之间的职责对应仍需结合每行的证据范围判断。

从仓库根目录运行以下命令。第一条只读检查，第二条在保留分析副本时额外核对 0627 调用目标及 VM 表。

```sh
python3 tools/skill_capabilities.py --check
python3 tools/skill_capabilities.py --check --pe artifacts/squirrel60/0627/0627-static.pe
```

维护时先审阅源码差异，直接修改 `0627-rust.tsv` 中失效的路径、职责和证据边界，再运行 `python3 tools/skill_capabilities.py --refresh` 更新可唯一定位的行号、指纹、类索引和检索页。未定位或有歧义的新符号需要人工确认。校验工具不会重做原生逆向或证明游戏行为等价。游戏和离屏回放、双端验证由独立测试驱动执行。
