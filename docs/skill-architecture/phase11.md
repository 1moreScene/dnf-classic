# 第十一阶段　技能分派、角色实例和公共能力

本轮逐项处理[第十阶段后复审](../../artifacts/skill-architecture/review-after-phase10/README.md)中的差异和重复。对照提交为 `532c412942da1f77cf40a6077e1c0d7caa981328`。原版数据与本项目的运行时布局分开核验。

|来源|SHA-256|
|---|---|
|Citris-60 的 `raw-exe/DNF.exe`| `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
|同版 `dnf-client/Script.pvf`| `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |

## 角色为何分成两套

职业号和动作表解决不同问题。职业号 0 是鬼剑士，与其余五个职业一样用于 CHR、职业表和技能修正。鬼剑士在 `784232…784426` 初始化跳跃与普通连段，`77EA80` 读取连段转换数，`781950` 按武器选取 `DEA088` 和 `DEA0E8` 的记录。[鬼剑士代码](../../crates/game/src/jobs/swordman/mod.rs)继续按这些记录处理上挑、里鬼剑术与普通攻击。其他职业共用的 [BasicJob](../../crates/game/src/jobs/basic.rs) 只选择起手动作和对应的公共处理。这些原版证据不规定 Rust 的类型或内存布局。

旧的 `BasicJob::native_code()` 只能转换五种共用动作的职业。在 [APC](../../crates/game/src/dungeon/battle/apc.rs)、[精灵王](../../crates/game/src/dungeon/battle/summoner.rs)、[被动精通](../../crates/game/src/jobs/passives.rs)等处，仅判断身份也会依赖动作表。本阶段已删除该转换。已有角色使用 `Profession::native_code()` 取得身份，按职业号判断或装载指定 SKL 时直接引用[六个职业号](../../crates/pvf/src/job.rs)。静态表只描述动作选择，鬼剑士仍使用自己的连段。

旧版 [PlayerCharacter](../../crates/game/src/jobs/player.rs) 除了记录职业，还为格斗家、枪手、魔法师分别保留可空的主体字段。这使角色可能声明为格斗家却没有格斗实例，也让其他职业为三个主体预留空间。现在 [Profession](../../crates/game/src/jobs/player/profession.rs) 有六个分支，每个分支直接约束可持有的主体。两个枪手分支共用射击实现，仍分别选取各自的职业号和资源。圣职者的动作由原有的 `priest::Actions` 保存。枪手与圣职者的动作容器、公共附加对象及场景物件依然有独立的存续条件。

- [装载](../../crates/game/src/jobs/player/load.rs)按武器子类型构建对应的主体。格斗家在追加近战层后确定范围，枪手在追加职业附层前确定范围。首次装载只有已确定的职业才申请对应主体的堆空间。
- [技能安装](../../crates/game/src/jobs/player/skill_install.rs)以实例取得职业号。角色、技能环境和修正链不一致时，在修改技能前拒绝安装。技能号 81 在枪手和圣职者上分别验证。
- [状态切换](../../crates/game/src/jobs/player/state.rs)和[逐帧处理](../../crates/game/src/jobs/player/update.rs)直接借用当前分支的实例。雷龙退出必须取得格斗家本体，在龙头创建前中断且两次收到站立时只交还一次。
- [属性查询](../../crates/game/src/character/attributes.rs)读取已是小写的标签时借用原字符串。外部大小写混合时仍按 ASCII 转换。读写共用同一入口，HP、MP、恢复速度和状态修正仍在原时点重新计算。

## 运行时测量

在同一台 Apple Silicon Mac 上，使用 rustc 1.100.1、同一份 PVF 和同一段[分配计数代码](../../tests/skill_architecture/phase11/layout.py)。六职业均为 60 级、转职 0、武器列 0。预热后单线程各测两轮，比较 `update(0)`、`update(16)` 的空输入。两轮数据一致，技能数量与附层数量逐职业一致，销毁后净留存均为 0。

`PlayerCharacter` 本体从 34,680 字节降至 20,808 字节。下表把本体和角色销毁时实际释放的堆字节相加。新建格斗家、枪手和魔法师主体的一次申请已计入。这里没有计入系统分配器管理开销、共享 PVF 或图形资源，也未测量帧率。

|职业|旧版合计字节|新版合计字节|每名角色节省字节|首帧申请次数|第二帧申请次数|
|---|---:|---:|---:|---:|---:|
|鬼剑士|505,057|491,177|13,880|6 → 1|5 → 0|
|格斗家|1,142,635|1,133,491|9,144|5 → 1|4 → 0|
|男神枪手|918,798|911,294|7,504|5 → 1|4 → 0|
|魔法师|186,412|178,516|7,896|6 → 1|5 → 0|
|圣职者|227,913|212,841|15,072|5 → 1|4 → 0|
|女神枪手|909,519|902,015|7,504|5 → 1|4 → 0|

只调整职业主体时，第二帧仍发生 4 或 5 次申请。随后复用小写属性名才消除了这些申请。技能发动、受击、召唤和换房有其他分配路径，不能用这两帧推断战斗全程零分配。

## 复审发现与处理

|复审项|处理和验证依据|
|---|---|
|1.1 决斗场范围目标|参战登记、敌我组号、存活和受击保护分别判断。挑衅的原指令回放保留保护中的有效对手，跳过观察席、离场和已死角色。见[范围与光环](phase11-scene.md)。|
|1.2 新施法被拒收|准备、提交、退出分开。校验失败保留原选择、蓄力、准星、停顿和引导。客户端拒收的事务边界属于项目实现。见[施法与退出](phase11-casting.md)。|
|2.1 破招装备|按原穿戴顺序重放本击临时能力、面板重算和清除。武器先写回，上衣与骨戒再取武器值。角色与怪物复用同一计算，物件保留自己的攻击资料。见[原指令及数值对照](phase11-equipment.md)。|
|2.2 预览技能的 MP|原版 `9DAB0E` 新建预览技能，`9D9977` 有所有者时经 `56328C → 566160` 按技能号读取角色实例，`9D9988` 保留比较基准。四系精通通过 `70B43C…70B502 → 72B3F0` 更新实例。[技能详情](../resources/skill-info.md)复用 `SkillMpRates` 和原消耗函数，精通 0 → 4 → 0 时样本回到 76。|
|2.3 缺失物件与 3 联机分派|1Ah 分开处理已认领、拒收和缺席，确认物件失效后不再回退至角色双刀解码。05h、15h、17h 共用已经验证的身份、归属和定长读取，变长及例外校验保留在对应消费者。见[联机分派](phase11-peer.md)。|
|4.1 职业与场景|职业安装和状态退出见上文。致死按男枪手的普通弹或反击来源判断，去掉主动觉醒实例门槛。APC 抓取只消费一次虎袭落地记录。[牵引和光环](../../crates/game/src/jobs/player/fields.rs)把各来源的启用条件与执行入口放在一起。|
|4.1 震屏|[公共震屏](../../crates/game/src/jobs/basic.rs)区分技能参数读取和按位置、朝向入队。调用者决定资料缺失时是否继续，维持原世界坐标。|
|4.2 职业表|[学习批次](../../crates/game/src/skill/learning.rs)按需打开一次职业表，客户端打开学习窗口与服务端转职赠送共用。各自保留跳过缺项或返回错误的语义。|
|4.2 附层与冷却|20 处相同的未挂接初值经 `EffectAnimation::cached`、`load` 或 `detached` 构造。15 处普通冷却使用 `CoolTimeRequest::standard`。保留显式覆盖、指定等级、控制席和实际入队时点。|
|4.2 受击与多目标|[BodyContact::hurt_at](../../crates/game/src/combat/body_contact.rs)统一判断受击或浮空，各受体保留原恢复条件。多目标处理一次建立本次名单所需的查询，保留收件顺序、重复项与失效对象的原有规则。|
|4.2 精灵王|[904 的工厂](../../crates/game/src/dungeon/battle/summoner.rs)读取技能 47 的原始第 9 列并检查缺列。已有持有人后再调用 `GetIntData`。测试区分 33955 的真实修正与额外注入的间隔变化。|
|4.3 枚举和附加效果|职业状态宏同时生成 `repr(i32)` 和原号往返，覆盖空号。[TimedEffect::new](../../crates/game/src/jobs/common.rs)仅共用无副作用的初值。顺序、驱散、死亡清除和覆盖仍由调用者决定。|
|4.4 已有公共入口|保留近战、蓄力时钟、伤害整数换算以及技能列读取的公共调用，职业层继续选择实际列和生效时点。|

## 编号和编辑器提示

[常量目录](../../crates/game/src/jobs/constants/mod.rs)分为职业号、六职业共同技能号和各职业表。相同技能号优先沿用共用声明，跨职业同号异义按所属表选取。每个声明正上方使用 `///` 和原中文名，文件级说明用 `//!`。协议定宽、状态、模板、列下标和测试输入各自保留原含义。独立的测试数值可以捕获常量误改。

第十一阶段初次检查登记了 6 个职业号和 499 个技能号，覆盖 1,148 个游戏业务区间。后续[编号复核](constants.md)补齐至 531 个技能声明。[编号检查](../../tests/skill_architecture/phase11/magic.py)现在按[第六阶段清单](phase6.tsv)逐项核对完整性，并覆盖游戏、客户端、服务端、协议和 PVF 的指定业务调用。

## 复跑

在仓库根目录使用同一份本地资源。临时源码、回放、实录和日志在 `artifacts/skill-architecture/phase11` 下，脚本不更改原客户端。

```sh
.venv/bin/python -B tests/skill_architecture/phase11.py original magic
.venv/bin/python -B tests/skill_architecture/phase11.py workspace replay frames recordings party
reports=$(mktemp -d)
.venv/bin/python -B tests/skill_architecture/phase11/layout.py before > "$reports/before.json"
.venv/bin/python -B tests/skill_architecture/phase11/layout.py after > "$reports/after.json"
.venv/bin/python -B tests/skill_architecture/phase11/layout.py compare "$reports/before.json" "$reports/after.json"
```

`workspace` 逐名检查本轮关键测试，`replay` 复核固定输入、像素、声音与消息。桌面使用 854×480。移动画布检查与本机双席、实机公网分别记录。[本机验证记录](../../artifacts/skill-architecture/phase11/verification.md)列出本轮实测和限制。
