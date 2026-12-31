# 女漫游的共用射击、转职授予和皮甲专精

核对版本为 Citris-60，地址是仓库 PE32 的虚拟地址，列号从零开始。固定 EXE、原始 PVF、项目 PVF 的散列及 job 5 的注册路径与学习上限见[本职清单](evidence/at_ranger.json)，原生射击的地址范围及男枪列表见[共用射击](gunner-ranger.md)。项目与原档的 PVF 整包不相同，校验使用本次涉及文件的实际正文。

## 职业和模式

`character/gunner/atgunner.chr` 的初始技能含 185 皮甲精通 1。服务器 `quest/career.rs::change_career` 走实际 CHR 和技能表。职业 5 的转职 1 取 CHR 的 `[growtype 2]`。其中 `[skill]` 给 181 三级，22、23、55、7、12、27、56 各一级，`[awakening skill]` 给 94 一级。此清单只记录授予，导师等级限制和战斗有效等级仍由各自入口处理。

`skill/atgunnerskill.lst` 与 `skill/gunnerskill.lst` 独立解析。11、20、22、23、24、55、60 的两份 SKL 逐字节一致。5 的地下城冷却两端点在女枪均为 7200 毫秒，男枪均为 8000 毫秒。32 只有五处文本标识不同，女枪使用 triple_clutch2，男枪使用 triple_clutch。两份 5 与两份 32 各自除上述差异以外逐字节一致。11 的女枪普通转职上限依次为 0、10、5、5、5，跨职还要核对偷学资格。技能使用者按自身职业与模式装载，再经装备、临时等级及技能修正链读取。下表的常量来自原指令，各列的值从运行时 SKL 取得。

| 技能 | 实际处理与女枪检查点 |
|---|---|
| 爆头一击 5、回头一击 20 | 721E05、721ED4 的 28 [1,5] 和 [1,20] 经 `ranger::request`。20 匹配自己的按键和允许位，`use_index` 将消耗和冷却查询落在 5。717018 首次准备转身一次，5 的等级列 1 给准备倍率。677567…67768C 在本次弹体追加 5 的等级列 0 攻击、2 十分位暴击和 3 贯穿。转身时按 20 的等级列 0 缩放 5 的攻击百分比。 |
| 快速拔枪 11、强制 - 爆头一击 24 | 722141 以 28 [0,11] 进入普通射击。716EB1 把 11 的等级列 0 加到当前枪械的整数拔枪速率。女枪首末发用自己的动作附层。71723F 保留续发和取消，6FD66F、6FD69D 均查询 24，分别控制 20 和 5。两组取消关系只由共用职业表登记一次。 |
| 左轮精通 22、快速填装 23 | 705710 取 ETC，706660 合并当前 EQU，女枪读取 gunner.sd 的女枪倍率。702E90 只在后延迟用 22 的等级列 0 做百分比减项，702FB0 用 23 的等级列 0 作收招速率百分比加项。两者都经 `revolver_column` 核对实际枪种和有效等级。67913E 让 22 的等级列 1 在弹体创建时追加到贯穿。换装不改已发射的弹体。 |
| 三重控制 32 | 702420 对应状态 19 中刺踢的允许位。70E911、677890 依次读 32 的等级列 0 和 1，影响上旋踢接刺踢再接浮空弹。与 35 共用上旋踢入口，先查询 7。参见[共用踢技](gunner-melee.md)和[音速劫击](at_ranger_sonic.md)。 |
| 漫游枪手皮甲专精 55 | 5BC2C0 排除破损件，5BCD60 的部位权重依槽 11…15 为 0.30、0.20、0.25、0.15、0.10，品级加上强化等级整除三后加权。4E24F0 从 55、61、185 取首个已学技能。5BE160 的攻速用静态列 0 千分位，暴击用静态列 1 十分位，力量由静态列 4 乘总权重再加列 5 的十分之一乘加权品级。实际装备与提示都经[装备精通](mastery.md)。 |
| 死亡左轮 60 | 719FD0、7288E6…728AD2 在成功施放后读取等级列 0 毫秒及 1 百分比并缓存。6FF1D0 → 6FDBD0 在命中时核对当前武器及实际来源。只有左轮，且为枪手弹、22254 或本体复仇反击状态时应用。命中端 `AttackerDamageProperties::from_attack_source` 重新判断旧弹是否适用。 |

`gunner_job!` 为 CNGunner 与 CNAtGunner 建立同一组取消关系。`gunner::enable_male` 和 `at_gunner::enable` 各调用一次 `gunner::enable_common`，后者包含 `enable_shooting`、`at_ranger_dance::enable`、`ranger_rapid::enable`，分别负责普通射击、9 和 15、72 的允许条件。10、26、51 由两职业入口分别调用 `ranger_hawk::enable` 一次。35 的命中开窗位于上旋踢接触回调。女枪 94 和 100 的入口在 `at_gunner`，分别见[隐匿切割](at_ranger_cut.md)和[双枪极舞刃](at_ranger.md)。

控制席、15h 发射和受体判定沿用[射击与命中](gunner-shot.md)和[共用射击](gunner-ranger.md)。这里没有为女枪复制对象、抽样或控制端结算。复仇反击和双鹰回旋的女枪手位、声音与生成包另见[女漫游动作](at_ranger_sonic.md)。

## 漫游枪手与沾血蔷薇的偷学分支

以下数字为 Citris-60 脚本的核对样本，运行时按职业 5 从 `skill/atgunnerskill.lst` 注册。逐项比对了原包和项目包中女枪、男枪各自的 2、11、27、40、42、88 正文。两包内同一路径内容一致。原始上限、适用转职、学习费用、前置及散列见[女枪原表](evidence/at_launcher_roster.tsv)。分类随转职变化，表中「本职」和「偷学」的归属要按当前角色重新判定。

`skill/learning.rs::teacher_limit` 和 `steal_limit` 依 98B768…98B794 分流。职业 5 的 1 和 0x11 都从普通上限下标 1 取偷学上限。阿尔伯特 NPC 27 的女枪名单是 2、11、40、42。其中 11 在漫游走本职导师，2、40、42 才经 `crates/server/src/learning.rs::buy_skill` 核验任务 355 和 `npc/albert.npc`。四项原标签均为 `[steel learning skill] 1 50 200 4`。98A2FE、98A938 对应 `student_level`，偷学时额外加 4 级。91D180、D15FF4、C5C294 对应 `price`，使用单精度 0.01 参与 200% 运算再截断。学习费用不参与伤害换算。参见[导师与指令](at_mechanic_learning.md)和[服务器与原指令证据](evidence/at_launcher_roster.json)。

| ID 与女枪原名 | 脚本文件 | 漫游来源 | 首级要求与间隔 | 上限 | 每级 SP |
|---|---|---|---|---|---|
| 2 冰冻弹 | freezebullet.skl | 偷学 | 24，每 2 级 | 10 | 59 |
| 11 快速拔枪 | fastshoot.skl | 本职 | 20，每 3 级 | 10 | 20 |
| 27 RX-78追击者 | robotrx78.skl | 通用，转职授予 1 级 | 5，每 2 级 | 20 | 25 |
| 40 反坦克炮 | steyrheavyrifle.skl | 偷学 | 24，每 2 级 | 10 | 59 |
| 42 危机追击者 | rx78ofcrisis.skl | 偷学，要求 27 五级 | 24，每 3 级 | 5 | 29 |

强制 - 反坦克炮 88 的成长上限为 0、0、1、0、0，适用转职为 2。共用表登记 40 对应 88，漫游偷学 40 不授予 88。下文 S 表示当前场景静态列，L 表示当前技能等级列。`CNRDSkill::attack_percent` 与 `fixed_damage` 通过 562760 对应实现处理决斗场登记和伤害换算，普通时间、概率、数量按各自的脚本入口读取。

### 2 冰冻弹

- 原档的常规数据直接在顶层，另有 `[pvp]`。女枪一级常规 L0…5 为 21、23、50、36、1000、9，决斗场为 11、23、50、15、1000、8，基础冷却分别为 19000 和 13000 毫秒。男枪对应弹数 20 和 10，冷却 18000 和 12000 毫秒，决斗场 L3、L5 也不同。
- 726A19 → 状态 10 → 719BBA…719F6A、5D1540 对应 `jobs/gunner/common/ammo/mod.rs` 的发动、施放、`from_skill` 和 `apply`。1、2、30 共用弹匣。施放成功按施法者 2 的 L0 加有效 49 的 L0 装填，缓存 L1、L2、L4 以及 5D16A0、5D1730 取出的 L3 减 100 和 L5。70C5E5…70C636 在退出时处理冷却。完成的装填随角色换房。
- 6797D0…679B13、677D3B…678160 对应 `AmmoResources::install`。每个实际弹体扣一次，随后再取余量和加成。最后一发仍有冰属性和子物件。冰冻取第一个空异常槽写类型 1，有余量时取 L1 等级、L2 乘 0.1 的概率，677F8E 把 L4 毫秒写在首槽。枪口变化由 728EE0 选择，穿刺和命中历史归该弹体。
- 679C74、679CE5…679D3B → 676CD0 对应 `passive_object/silver.rs`。非 STUCK 接触才登记附加攻击，种类 0、1 追加 L5。控制席创建 42003，数据含 18 字节 CNTemporaryHitData、武器攻击标志和有符号 WORD。接收侧 `receive_bullet_contact` 匹配源弹、目标及接触后消费记录。详见[共用弹药](gunner-spitfire.md)与[女枪弹药](at_spitfire.md)。

### 40 反坦克炮

- 状态 26 的 `Heavy::enter` 取 L2 拔枪时间。70F648 选 FG_STEYR，70F68E…70F70A 的女枪枪口为 (±146,0,57)，男枪为 (±170,0,65)。`jobs/gunner/launcher/steyr/mod.rs` 读取 Steyr.ptl，用横速与寿命取射程，4E43F0 按 S0、S1 限角。控制席以 4FA610 创建 22203 并在 70F79D 请求状态 30 后坐。接收席核验运动块和当次发射资格。
- 67B4B3…67B53D 对应 `Heavy::damage`，无所有者的 S2 选择直接攻击百分比列，固定部分取 L0。67AF96 保存发射时等级及 S4、S5、S6。女枪的 S3…6 为 100、0、230、3，男枪为 150、1000、0、1，分别对应爆炸直径、首爆延迟、后续间隔及次数。两种模式的伤害列另取各自等级表。
- 67BF50…67C1E9 对应 `PassiveObject::launcher_contact`，首次有效受体在 STUCK 分支前绑定，停止直射并换动作。67B7FE…67B84F → 67B020 对应 `passive_object/launcher.rs`。按发射等级读 L4 和 L1，在引爆时查询当前倍率及命中修正，67B3D8…67B40E → 4FA3A0 按来源创建女枪 22262 或男枪 22218。接收 `receive_steyr_explosion` 复核 36 字节资料和剩余次数，末次回收源弹。详见[女枪重火器](at_launcher_roster.md)及[共用物件](gunner-launcher.md)。

### 42 危机追击者与前置 27

- 女枪 42 常规与决斗场的 L1 各 20 行全部为零，一级 L0 分别为 10 和 5。冷却端点分别为 3000、150 与 8000、400 毫秒。男枪一级常规 L0、L1 为 1、50，不能把男枪主动追加概率用于女枪。72312D 的 `prepare_robot` 仅在主动设置 27 时检查 42 的 L1 千分比，保留有效列修正。
- 70979E…70996C 经 `jobs/player.rs` 到 `PlayerCharacter::crisis_hit`。控制席在有伤害的受击、两个技能均有效且无待发记录时，以 42 的 L0 百分比抽取并调用 42 自己的技能消耗和冷却。接收席从 19h 使用通知进入 `crisis_used`，不再抽取初速和方向。该分支与主动 27 的待发资料分开，受击后不再做主动双召判定。
- 27 的 L0 决定召唤等级，`jobs/gunner/mechanic/robots/mod.rs::Robot::snapshot` 以 L1、L3 取百分比和固伤，L2 取寿命，S1 取缩放。女枪 S1 为 110，普通冷却 2800 毫秒，男枪为 105、2500 毫秒。709860…7098E9 的初速、方向由控制席在 16h 携带。接收端按来源、模板 60002 与动作 1 匹配待发记录，后续为 `dungeon/battle/summon.rs` 和 `rx78.rs`。详见[共用机械](gunner-mechanic.md)、[女枪召唤](at_mechanic.md)和[追击者](gunner-ordnance.md)。

## 验证范围

- `jobs/at_gunner/ranger/dual_blade/dual_blade_test.rs::at_ranger_twin_learning` 在职业 5、成长 0x11 核对阿尔伯特名单和 2、11、40、42 的实际导师分流。`crates/game/tests/at_mechanic_learning_test.rs` 另检查女枪 1 和 0x11 的 42 首级要求及上限。表中 SP 是按原表与价格函数复核的每级费用，此两项断言没有执行全部跨职购买交易。
- `jobs/gunner/ranger/skills/skills_test.rs::at_ranger_stolen_skills` 在女漫游实装一级和二级 2、40，通过实际按键先施放冰冻弹，再发回头一击，最后发动反坦克炮。它检查装填、实际属性弹、状态 26 和 22203。受体实际冰冻、42003 的伤害及 22262 三次引爆不在该断言内。
- `jobs/gunner/launcher/heavy/tests/at_launcher_roster_test.rs::at_launcher_roster_steyr` 以职业 5、转职 2 另测 22203 和 22262 的完整收发。实装 40 一级，双席注入同一接触框，检查原始三次爆炸和修改 S4…6 后两次爆炸的时刻，拒绝错误席位、重复包和男枪的 22218。与转职 1 共用相同对象入口，未在这个用例中发送真实怪物的 13h 命中。
- `jobs/gunner/launcher/heavy/tests/launcher_cross_test.rs::at_ranger_cross_crisis` 在女漫游一级、五级 42 和五级 27 下，修改已解码的触发概率、召唤等级和寿命。控制席及接收席通过 19h 核对待发资料，并检查无伤害、零概率、接收方自行受击和冷却期间均无重复请求。测试止于交付 16h 之前，未覆盖跨设备收包、召唤物 AI 或最终爆炸伤害。
- `tests/test_at_ranger_shared.py` 核对原始及运行目录脚本和 CHR 赋值。它读取 Rust 实际穿戴结果，执行原版 5BCD60、5BC2C0、4E24F0、5BE160，比较女枪只学 55 及 55、61、185 同时存在时的单件、五件和损坏混穿六组结果。另要求 `noirpera_apc_triple_clutch` 实际执行，确认职业 5 走 3、7、47。
- `jobs/gunner/ranger/sonic/at_ranger_shared_test.rs` 通过实际设备绑定分别测试 11 接 5、11 接 20 在已学和未学 24 时的状态提交与消耗。改变解码后 22 和 23 的等级列，按两档攻速遍历五枪再换回左轮。另在 60 一级和四级修改时间与增幅，施放后换房、发射 5，并从同一发旧弹读取换枪后的贯穿和暴击倍率，最后核对到期。
- `tests/test_gunner_ranger.py` 的原生输入、转身、左轮和暴击来源探针只在调用边界代入角色及技能条件。真机 GPU 绘制、触摸手感、跨设备联机延迟及完整原版帧对照均不在这些测试范围。

左轮精通火光由 `EffectClip::start` 创建并推进首帧，`Gunner::revolver_flash` 在同一时刻通过 `CNRDAnimation::change_speed` 对应 ADE170 写入角色当前速度。该入口也用于移动射击。装入 22 后实际发射 5 的回归会核对已进入首帧的火光，并继续检查命中来源和后续换装，能检出把已开播实例误交给初始变速接口的问题。

## 受击同帧的追加回归

`crates/game/src/dungeon/battle/peer/tests/at_ranger_crisis_test.rs` 的 `at_ranger_crisis_summon` 继续检查 42 的 19h 到 16h。两套战斗表互换队长和队员，各使用职业 5 转职 1，以一级和五级的 42 在本次实例修改 L0 为 100，分别修改五级 27 的 L0、L2。两次受击和两次召唤处理均在同一逻辑帧执行。经 `HitCharacter::receive_hit_appendages`、`crisis_hit`、`apply_notifications`、`resolve_monster_summons`、`resolve_gunner_robot` 和 `NUDPCore` 的实际可靠收发后，观察者只收到一次使用、一次创建。校验 60002 的等级、来源、动作 1 和八字节抛射数据，拒绝错误水平轴以及同一个 16h 重放。两侧只有一个该来源的实例，寿命变化落实到 `rx78_tint` 的 1500 毫秒边界。在 `artifacts/at_ranger/all-current.log` 与 `game-1324-hawk.log` 通过。另由 `gunner_ordnance_rx78_peer` 复核正常施放 27 的 22214、粒子和对象回收。不能把主动 27 的爆炸断言记作另一次受击实战。

## 女漫游跨职命中和双鹰回程

共用代码的测试按 `job=5`、`growth=1` 装配角色，女枪运行时没有使用男枪技能。三项均见 `artifacts/at_ranger/freeze.log`，同男枪的五个回归一起运行。测试采用两张战斗表，独立进程组队的范围另见[验收](at_ranger_acceptance.md)。

* `gunner_ammo.rs::at_ranger_ice_room_contact` 调用同一个 `room_contact`，观察端怪物位置与控制席相差 7 个世界坐标单位。原弹道、普通碰撞、42003、追加碰撞和销毁依次通过 15、13、15、13、17。篡改碰撞位置不能通过接收。控制席报告两笔有效伤害，观察端不独立扣血，最后双方均不保留 42003。
* 同一用例还在一级 2 的测试实例将 L1、L2、L4 分别置为 53、1000、1349。L2 是千分比。命中后从受体的状态表确认冻结，按 `dungeon/combat.rs` 的发送方式取唯一的 `states.outgoing`，编码后再以 `ActiveStatusPacket` 解码 0Eh。受体的另一份副本此前没有冻结，拒绝错误席位、接受正确控制者后安装 Freeze，且没有再次发出异常。未改变运行时技能表或抗性算法。
* `launcher_heavy.rs::at_ranger_steyr_monster` 从快捷键施放三级 40，双方互换角色控制者，对真实怪物产生 22203 直击和 22262 的三次伤害。引爆次数按本人的 40 静态列 6 校验。逐包重投 13 并确认拒绝，只有怪物控制者产生伤害报告，累计值与扣除生命值一致。原先女枪炮师的接触框用例另用于验证 PvP、时刻与改表。
* `ranger_hawk.rs::at_ranger_hawk_party_hits` 用双方本人的 51，队员施放时在测试实例修改静态列 11。真实怪物与投枪前两期交框后移到出手原点，直到枪回程才再次命中。双方核对命中历史、物件状态、13、14、17、受击控制权，以及退场后的延迟命中被拒绝。
