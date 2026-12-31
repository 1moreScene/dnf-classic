# 核心类与成员方法迁移清单

[逐条明细](members.tsv) · [登记与签名](0627-rust.tsv) · [全局入口](globals.md) · [版本和指纹](README.md#来源与复查)

以原 A 编号逐行对照 58 类、883 次直接成员登记。类行单独保留，无直接方法也收录。父链只记录 0627 脚本关系，不用于推导 Citris-60 的对象布局或虚表。构造、字段及 B 组回调留在主表。运行 `.venv/bin/python -B tools/skill_members.py --check` 校验清单，去掉参数可再生成。原始登记表存在时额外比对类别、原名、调用点、传入地址和编号集合。

## 证据与状态

- 先按受体、参数个数、类型、分支和返回读取区分语义。空分支列表示原登记没有另列条件，不能解释为无条件执行。A275、A276 同为一参，实例与整数须分别核查。A612 至 A614 的隐含技能来源不同。A944 与 A954、A955 去掉 sq_ 后同名，只有后两项是同目标重复登记。
- 60 原生函数对应可定位同版入口。公共读取函数、局部读写、同名 RTTI 与主虚表各自只证明所见范围。相关证据须继续追消费者，版本差异按 60 行为处理。未定位和文本线索均不支持直接实现。证据地址、调用点、来源和复用边界逐行保留。
- Rust 定位来自主表。调用候选由唯一函数名和业务文本检索给出，仍需核对受体、分支及真实用途。只在逐项审查中登记已核业务调用。未填不代表没有调用。脚本适配保留类型化数据和实际业务语义，后期职业不搬入 60。公共入口、同名全局和候选调用均不计作已迁移。
- 逐项审查列出调用或实际字段读取。检查器复查所记文本是否仍在，等价性由原版证据、调用链和前后对照验证。全局同名只作提示，语义不同或无同名时按实际消费者另记。

## Rust 的职责

1. CNRDSkill 拥有学习等级、穿戴结算、生效等级、两种封印、允许位、优惠及冷却。SkillCollection 按技能号持有唯一实例并协调关联技能。管理器维护槽号到技能号的引用及本帧输入，借用角色检查器。技能声明和通知只提供输入。
2. CNRDAnimation 保存实例时钟、帧和附层。AnimationClip 共享资源，AnimationFrame 描述帧。CNTimer 处理使能、启动、挂起、经过量和到期，IntervalTimer 保管周期与次数。对象、状态和动画各用原有时钟，避免混用停顿来源。
3. CNRDObject 的身份、坐标与控制席随 CharacterRuntime、Monster、PassiveObject 或场景对象保存。ObjectWorld 与 Battle 组合管理各自对象。用枚举区分既有对象及目标种类，按操作借用能力，不建平行对象树。
4. IRDCollisionObject 对应 CollisionBox、AttackInfo 与命中环境 trait。IRDActiveObject 由角色和怪物各自组合生命、动作和异常状态。被动对象保留独立碰撞、生成和销毁规则，不强制取得活动对象全部字段。
5. IRDCharacter 的公共执行顺序留在 CharacterRuntime。职业策略沿用 CharacterJob 与 Profession 枚举，具体动作、怪物、APC 和物件各自持有数据。IRDSQRCharacter 和 CNAvenger 的登记不直接生成为 PlayerCharacter 方法。
6. IRDAppendage 的实例、来源、期限、替换、退出跟随受体的 Appendages。效果变体和光环成员由现有类型管理。回调按实际触发点、同步返回及控制权逐条接入，保留命中顺序。界面、资源和协议分别由原模块持有。

## 技能实例与管理器

[实例](../../crates/game/src/skill.rs) · [槽与学习表](../../crates/game/src/skill/manager.rs) · [输入](../../crates/game/src/skill/input.rs) · [指令](../../crates/game/src/skill/commands.rs) · [独立测试](../../crates/game/src/skill/members_test.rs)

- A178、A187 的归属通过角色字段和调用期借用表达。SkillInputCollection 是 CNRDSkillManager 的原类型名。首次按 CHR 分槽，详情仅补分类页，通知 19 校验后整表重排。A185 仅在移出学习表时停用并保留句柄。首次安装在临时检查器中注册，提交前核对新旧句柄。坏句柄直接报错，避免部分更新。
- A180、A181 先核对最先出现的槽位，指令优先。普通栏、扩展栏、触控和待触发仍按原顺序处理。A251 只在允许位变化时同步实际指令，A1146 不清锁存。重学必须重新同步。A242、A243、A246 的功能封印、指令封印分别读写。
- A248 只实现 60 的学习、装备、被动和临时等级重算。A245 和 A250 从真实所有者取修正，检查和扣费分别求值。A1247 开场读独立表。接收技能使用时，普通起算和负一锁定共用关联技能顺序，前者共用时间，后者逐项取时钟。A244 仅用于训练场重置，保留负一及到期动画时钟。
- 未证实的三项 A183、A186、A247 暂不实现。A240 保留职业与角色分派，A249 不假设脚本环境或全局玩家。逐项状态“已接入”只指所列 60 路径。对照依据见[原版快捷栏](../resources/skill-quickslot.md)、[学习和装备等级](../resources/avatar-skill-level.md)、[角色动作](../resources/character-actions.md)与[验证记录](../../artifacts/skill-architecture/members/verification.md)。

## 版本和脚本宿主

- [60 圣职者学习依据](../pvf-script/priest-learning.md)可核对 CHR 第五组、NPC 45 和 65 的 SKL。QST 没有给予第四转职的路径，七种可达身份的等级上限也未开放 65。A809 脚本父类只能证明 0627 登记关系。没有给 60 增设职业、角色分派、技能或动作表。
- [复核程序](../../tools/skill_member_adapters.py)对 A810 至 A986 的 177 条分别提取传入地址、签名、分支和返回。116 条与 IRDSQRCharacter 各有一个同目标同签名登记，4 条各有两个，2 条在同一目标处分出布尔和字节签名。55 条没有同目标，按动作、速度、参数、被动修正和脚本宿主等分别记依据。A954、A955 的去前缀重名提示和 A944 的独立目标保留。共同地址不授予 60 业务实现资格。
- 78 条脚本适配逐条保留类型。A413 至 A423 的读写和 A679 至 A684 的临时缓冲不等于游戏报文。[状态参数](../../crates/protocol/src/peer.rs)保留独立字宽和长度校验，[移动被动对象](../../crates/protocol/src/peer/passive.rs)分直线与完整运动数据。A425 至 A466 的向量、引用、计时与静态槽不共享角色对象列表位置。脚本字符串分派与 60 具名回调分列。

## 其他层的收拢范围

- 当前帧有三个不同消费者。A255 在未选帧时才推进，A257 只取实例索引，A1015 读角色动作快照。A262 管动画暂停，A1059 管对象停顿。A284 直接选帧，A1046 定位帧时刻。A258 的布尔与 A259 的闭区间均不套用整段折速查询。
- A275 在 60 的 6FD8D0、ADB0B0 解除已选实例，是否销毁取决于节点所有权。A276 对应另一个函数 ADB150。4B4441 至 4B446F 给多套动作传同一层号。节点 +8 是有符号层号，命中后解除父指针，按照 +C 判断是否释放，随后继续移除同号节点。清单据此单列 A276 的新地址，主表仍能追溯原先的实例线索。
- A110、A111、A133、A134 共用 StateRequestQueue。05h 在提交成功后标记已发，确认前仍能读取。A112 和 A113 没有可证实的独立立即发送包装。A164、A165、A167 共用 MpState 与实际的 MpEnvironment，控制端请求和接收赋值保持不同的门。
- A572、A573、A581 至 A584 只处理 State 的可见、启用与布局坐标。取消输入、模态范围和视窗归属仍由 Scene 处理。坐标不使用世界对象的 A1018 和 A1019。
- CNTimer 复用[恢复时钟](../resources/character-regeneration.md)和 4DB130 失败反馈。用 [.venv/bin/python -B tests/skill_architecture/timer_evidence.py](../../tests/skill_architecture/timer_evidence.py) 复跑 [66 条原版计时样本](timer-samples.json)，原计时逻辑只替换外部时钟。
- 动画的 Proc 共用回拨检查与切帧，动作端收集进入帧，纯表现端不附加动作事件。IntervalTimer 首次检查才建基准，迟到时每次至多推进一个周期。原版 B2FA40、B2FA60、B2FA70、B2FAA0 的 [96 组操作](../pvf-script/evidence/interval-timer.json)与切帧测试独立复查。
- A805 使用[虎袭的事件计时器](../../crates/game/src/jobs/priest/common/smasher/mod.rs)。[76DF43 至 76DF88](../pvf-script/priest-physical.md#虎袭与身体碰撞)先排除被抓者，再以 S2 除 S3 的整数商设置间隔，后续次数上限为 S3 减一。7624C4 以当前状态时间检查一次，迟帧也不会重复清空命中历史。
- ObjectFlags 只借用调用现场的掩码值。伤害、方向、暴击和敌我保留本体与属性来源的选择。MapScene 的地面反投影复用既有滚动率、镜头及宽屏偏移。A101、A107 的统一登记次序尚未落实。
- HitHistory 持有普通命中和重复时钟，CollisionHitHistories 先解析攻击者最终归属。AttackInfo 的替换只用于 85852B，装备追加和 ATK 声明仍按原有顺序装填。A1101 与 A1206 接入两个不同的命中字段。
- HpState 区分当前值和死亡位。Master 管理换主复查和控制状态，Monster 管理同步重置与发布。PassiveObject 分别提供接收状态、直接父对象。职业的取消表及连按频率使用原有消费者。
- ACT 能力变化把期限、来源和过房判断收回到 Modifier。常驻项与定时项有不同的退出条件。尚未确认可通用移植的脚本有效位、暂停入口和计时器对象。
- 13h 接收以 942550、944648 和 [HitCallback](../../crates/game/src/combat/hit_receive.rs) 为准。攻击前、命中、命中后分别先攻击者再受体，共用一个可改写的接触框。STUCK 保留六次通知。目标和角色附加效果随后处理，角色归属仍执行第二次查询。实际消费者在 [角色受击](../../crates/game/src/combat/character_hit.rs)、[怪物受击](../../crates/game/src/dungeon/battle/hit.rs) 和 [物件受击](../../crates/game/src/dungeon/battle/object_hit.rs)。[物件的攻击修正](../../crates/game/src/passive_object/contact.rs)只响应攻击方前置和后置。角色使用类型位，怪物提供类别表。状态、角色与物件的脚本返回另见下表。
- “沿用”表示已审查现有业务消费者。“已接入”限表内列出的 60 路径。“局部”只覆盖特定受体或分支。执行记录及未验证范围见[各批对照](../../artifacts/skill-architecture/members/verification.md)。

## 审查进度

在仓库根目录运行 `.venv/bin/python -B tools/skill_members.py --check` 核对原登记、调用文本和输出。运行 `.venv/bin/python -B tests/skill_architecture/members.py` 复查技能。分别追加 `--animation`、`--combat`、`--active`、`--events`、`--state`、`--timers` 可复查其余六组。用 `--source` 指向含原资源链接的独立工作树，以其 Cargo.lock 和源码离线构建。驱动按源码工作树选择可执行程序并记录摘要。

已复核 883 条。后期职业与脚本适配共 255 条，单列版本和受体依据，不计作业务迁移。其他 628 条中包含全部 54 条原生函数对应、局部读写对应和公共读取函数。复核计数包括局部实现、缺失入口和未定位项。各项按下表判定。

共用请求 2 条，分类页 1 条，后期职业 177 条，局部 149 条，已接入 145 条，未定位 159 条，构造期 16 条，沿用 110 条，测试覆盖 1 条，版本差异 1 条，缺对应入口 22 条，缺对应字段 13 条，脚本适配 78 条，角色借用 2 条，角色分派 2 条，角色持有 4 条，训练场 1 条。

## 登记类

| 登记 | 脚本类 | 直接父类 | 直接方法登记 | 分工 | Rust 参照 |
|---|---|---|---:|---|---|
| [A1](index.html#A1) | CNSkillLoad | — | 9 | 角色、怪物与被动对象 | CNSkillLoad、consume、cooldown |
| [A11](index.html#A11) | CNSkillLoadManager | — | 3 | 角色、怪物与被动对象 | SkillEffects、consume、cooldown |
| [A15](index.html#A15) | AppendageInfo | — | 2 | 附加效果 | AppendageInfo、Appendage、Appendages |
| [A23](index.html#A23) | KeyFrame | — | 1 | 动画与计时 | AnimationFrame、Animation、SpriteStyle |
| [A25](index.html#A25) | CNTimer | — | 9 | 动画与计时 | CNTimer |
| [A35](index.html#A35) | EventTimer | — | 15 | 动画与计时 | IntervalTimer、setParameter、resetInstant |
| [A51](index.html#A51) | CNRDObject | — | 46 | 对象与管理器 | CharacterRuntime、PassiveObject、Monster |
| [A98](index.html#A98) | CNRDItemObject | CNRDObject | 0 | 对象与管理器 | Loot、begin_pickup、walkable_area |
| [A99](index.html#A99) | CNRDVirtualCharacter | CNRDObject | 0 | 对象与管理器 | CNRDVirtualCharacter、advance_remote |
| [A100](index.html#A100) | CNRDObjectManager | — | 7 | 对象与管理器 | ObjectWorld、Battle、RoomCombat |
| [A108](index.html#A108) | IRDCollisionObject | CNRDObject | 29 | 碰撞与攻击 | CollisionBox、HitEnvironment、HitReceiveEnvironment |
| [A138](index.html#A138) | IRDActiveObject | IRDCollisionObject | 35 | 活动对象 | CharacterRuntime、Monster、ActiveStatuses |
| [A174](index.html#A174) | IRDMonster | IRDActiveObject | 2 | 角色、怪物与被动对象 | Monster、MonsterDisplay |
| [A177](index.html#A177) | CNRDSkillManager | — | 10 | 技能实例与管理器 | CNRDSkillManager、install_levels、SkillCollection |
| [A188](index.html#A188) | IRDCharacter | IRDActiveObject | 50 | 角色、怪物与被动对象 | PlayerCharacter、CharacterRuntime、CharacterJob |
| [A239](index.html#A239) | CNRDSkill | — | 12 | 技能实例与管理器 | CNRDSkill、SkillCollection、set_learned_level |
| [A252](index.html#A252) | CNLuaAppendage | — | 0 | 附加效果 | Appendage |
| [A253](index.html#A253) | CNRDAnimation | — | 46 | 动画与计时 | CNRDAnimation、AnimationClip、from_animation |
| [A300](index.html#A300) | ParticleInfo | — | 0 | 对象与管理器 | Generator、Particle、ParticleScene |
| [A306](index.html#A306) | CNRDParticleCreater | — | 2 | 对象与管理器 | MotionEmitter、Generator、Particle |
| [A309](index.html#A309) | CNRDObjectParticleCreater | CNRDParticleCreater | 1 | 对象与管理器 | MotionEmitter、Generator、Particle |
| [A311](index.html#A311) | CNRDPassiveObject | IRDCollisionObject | 7 | 角色、怪物与被动对象 | PassiveObject、request_action、ObjectDefinition |
| [A319](index.html#A319) | CNRDLuaPassiveObject | — | 0 | 角色、怪物与被动对象 | PassiveObject |
| [A320](index.html#A320) | CNRDPooledObject | CNRDObject | 0 | 对象与管理器 | WorldAnimation、CreateDrawOnlyObject、referenced |
| [A321](index.html#A321) | BoundingBox | — | 4 | 碰撞与攻击 | CollisionBox、from_bounds、in_world |
| [A330](index.html#A330) | AttackInfo | — | 3 | 碰撞与攻击 | AttackInfo、DamageCalculationInput |
| [A345](index.html#A345) | ObjectAniLayer | — | 0 | 动画与计时 | EffectAnimation、PlayerEffects、AttachedAnimation |
| [A346](index.html#A346) | IRDAppendage | — | 9 | 附加效果 | Appendage、Appendages、Append |
| [A356](index.html#A356) | CNChangeStatus | IRDAppendage | 2 | 附加效果 | ChangeStatus、Appendage、Append |
| [A359](index.html#A359) | CNHpMaxUp | IRDAppendage | 0 | 附加效果 | CharacterAttributes、Appendage |
| [A360](index.html#A360) | CNSimpleChangeStatus | CNChangeStatus | 4 | 附加效果 | ChangeStatus、Appendage、Append |
| [A365](index.html#A365) | CNAttractionForceAura | IRDAppendage | 0 | 附加效果 | ContactPulls、PullField、Pull |
| [A366](index.html#A366) | CNRDAuraMaster | IRDAppendage | 0 | 附加效果 | CNAuraChangeStatusMaster、advance_selected、reset_members |
| [A367](index.html#A367) | CNChangeHp | IRDAppendage | 0 | 附加效果 | ChangeHpEffect、assign_hp |
| [A368](index.html#A368) | CNAuraMasterAttract | CNRDAuraMaster | 1 | 附加效果 | ContactPulls、PullField、Pull |
| [A370](index.html#A370) | CNSquirrelAuraMaster | CNRDAuraMaster | 0 | 附加效果 | CNAuraChangeStatusMaster |
| [A371](index.html#A371) | CNFlashScreen | CNRDObject | 1 | 对象与管理器 | FlashScreen、sample |
| [A373](index.html#A373) | CNATSpiralNen | — | 0 | 角色、怪物与被动对象 | 待定位 |
| [A374](index.html#A374) | IntVector | — | 0 | 脚本容器、物品与界面 | StateRequest、encode_state_arguments |
| [A375](index.html#A375) | CNAimPointMark | CNRDObject | 0 | 对象与管理器 | Sniping |
| [A376](index.html#A376) | IRDItem | — | 0 | 脚本容器、物品与界面 | SkillItemStack、find_item、PlayerSkillEnvironment |
| [A377](index.html#A377) | CNRDDungeon | — | 0 | 对象与管理器 | Room、DungeonEntry、DungeonLayout |
| [A378](index.html#A378) | IImage | — | 0 | 脚本容器、物品与界面 | Sprite、sprite_image、sprite |
| [A379](index.html#A379) | CNImagePackEx | — | 1 | 脚本容器、物品与界面 | Sprite、sprite_image、sprite |
| [A381](index.html#A381) | CNRDMap | — | 1 | 对象与管理器 | CNRDMap、DungeonScene |
| [A383](index.html#A383) | CNRDStage | — | 3 | 对象与管理器 | Room、DungeonEntry、DungeonLayout |
| [A387](index.html#A387) | IRDAICharacter | IRDCharacter | 7 | 角色、怪物与被动对象 | Apc、from_summon_in_mode、identity |
| [A395](index.html#A395) | AttackInfoPacket | — | 0 | 碰撞与攻击 | AttackInfo、HitPacket |
| [A412](index.html#A412) | stBinaryData | — | 11 | 脚本容器、物品与界面 | Reader、take、StationaryObjectPacket |
| [A424](index.html#A424) | CSQCommonVarlist | — | 42 | 脚本容器、物品与界面 | 待定位 |
| [A467](index.html#A467) | CNSquirrelPassiveObject | CNRDPassiveObject | 15 | 角色、怪物与被动对象 | PassiveObject |
| [A485](index.html#A485) | CNSquirrelAppendage | IRDAppendage | 38 | 附加效果 | Appendage |
| [A525](index.html#A525) | CNOcularSpectrum | IRDAppendage | 1 | 附加效果 | Afterimage、CNDrawTail、Spectrum |
| [A527](index.html#A527) | IMouse | — | 31 | 脚本容器、物品与界面 | mouse、right_mouse、EventKind |
| [A559](index.html#A559) | IControl | — | 26 | 脚本容器、物品与界面 | Scene、ControlId、find |
| [A586](index.html#A586) | IRDSQRCharacter | IRDCharacter | 214 | 角色、怪物与被动对象 | PlayerCharacter、CharacterRuntime、CharacterJob |
| [A802](index.html#A802) | CNPriest | IRDCharacter | 6 | 角色、怪物与被动对象 | PriestState、BasicJob、Smasher |
| [A809](index.html#A809) | CNAvenger | CNPriest | 177 | 角色、怪物与被动对象 | 待定位 |

## 回调与事件分发

主表的 241 个 B 调用点与成员登记分开。按第一实参分出 72 个 CNAvenger 调用，另有 8 个脚本遍历或注册调用。余下 161 个按 60 现有业务入口对照，含 4 个缺同版触发依据的调用。点击编号可查签名、分支、返回读取与 Rust 位置。有对应阶段只说明能追到具体消费者，不证明 60 有同样的脚本调用或返回约定。

| 受体或阶段 | 调用点 | 60 入口与边界 |
|---|---|---|
| 请求、退出和进入 | [B1](index.html#B1) [B79](index.html#B79) [B97](index.html#B97) [B122](index.html#B122) [B134](index.html#B134) | StateRequestQueue 保留待发与已发。05h 经 receive_state_entry 分派。B1、B79 读取整数，B134 和 B97 分别在进入和进入后，B122 处理旧状态退出。未共用一个返回值。 |
| 投掷 | [B2](index.html#B2) [B35](index.html#B35) [B36](index.html#B36) | Casting 分开蓄气、发射及两段时长。动作选择不证明 changeTrhowState 的布尔返回。 |
| 物品 | [B3](index.html#B3) [B21](index.html#B21) [B41](index.html#B41) | 拾取目标、拾取动作、道具可用性分开检查。Loot 的位置和阻挡检查不能代替物品使用条件。 |
| 装载 | [B4](index.html#B4) [B61](index.html#B61) [B80](index.html#B80) [B81](index.html#B81) | load_job_in_mode、load_skill_instances 和 jump_frames 对应职业、实例与动作资源。未见通用的脚本创建及效果索引初始化顺序。 |
| 绘制 | [B5](index.html#B5) [B67](index.html#B67) [B166](index.html#B166) [B168](index.html#B168) [B182](index.html#B182) | ActorView、FollowingEffect 与 draw_attachment 依照现有层次消费。角色准备与附层绘制的整数返回、附加实例的可绘制判断分别保留。 |
| 职业界面及外观 | [B6](index.html#B6) [B7](index.html#B7) [B240](index.html#B240) [B241](index.html#B241) | 职业 HUD 和 AppearanceMotion 分属界面与外观。虚拟人物的六个实参不包含技能角色受体，未接入角色更新。 |
| 输入和发动 | [B8](index.html#B8) [B78](index.html#B78) [B144](index.html#B144) [B146](index.html#B146) | flushCommandEnable 在重建允许位前执行。取消权限、指令封印、匹配与 checkExecutableSkill 分开，匹配可记录优惠。沿用上挑、盖波加之拳、C4 和近战各职业分派。 |
| 选择与安装动作 | [B9](index.html#B9) [B12](index.html#B12) [B14](index.html#B14) [B15](index.html#B15) [B16](index.html#B16) [B20](index.html#B20) [B24](index.html#B24) [B25](index.html#B25) [B30](index.html#B30) [B31](index.html#B31) [B32](index.html#B32) [B33](index.html#B33) [B34](index.html#B34) [B77](index.html#B77) | A727 至 A745 由 CHR、ActionMotion 和职业组号选择。setCurrentAnimation 安装后才使用当前边界，未见脚本覆盖全部动作。 |
| 连段、冲刺和跳跃 | [B10](index.html#B10) [B11](index.html#B11) [B18](index.html#B18) [B27](index.html#B27) [B28](index.html#B28) [B29](index.html#B29) [B69](index.html#B69) | A750 至 A752 对照连段窗口、表长和滑动停止帧。跳跃上升、下降、落地分段读 JumpFrames。帧号与折速后时长分开。 |
| 免疫与倍率 | [B13](index.html#B13) [B22](index.html#B22) [B23](index.html#B23) [B167](index.html#B167) | DefenseContext 和 DamageRules 对照防御和倍率。模块浮点值、角色免疫类型与整数倍率、附加效果整数倍率未证明可相互替换。 |
| 安装攻击资料 | [B17](index.html#B17) [B19](index.html#B19) [B26](index.html#B26) | 普通攻击按段，跳跃和冲刺按动作安装 ATK。保留安装顺序和装备修正，不从脚本返回共享的可写引用。 |
| 缺同版触发依据 | [B37](index.html#B37) [B40](index.html#B40) [B83](index.html#B83) [B236](index.html#B236) | 未定位 B37 攻击转换、B40 骑乘、B83 觉醒技能回收、B236 指定技能退款的同版条件和通知。转职重置 SP 未借用退款签名。 |
| 状态和碰撞条件 | [B38](index.html#B38) [B39](index.html#B39) [B89](index.html#B89) [B91](index.html#B91) [B125](index.html#B125) | 破招、后跳、镜头基点、强制命中及碰撞许可各有独立消费者。attempt_hit 仍检查双方条件，不以单个布尔开关跳过结算。 |
| 窗口和鼠标 | [B42](index.html#B42) [B49](index.html#B49) [B52](index.html#B52) [B53](index.html#B53) [B54](index.html#B54) [B55](index.html#B55) [B56](index.html#B56) [B57](index.html#B57) [B58](index.html#B58) [B59](index.html#B59) [B128](index.html#B128) | 窗口焦点、弹窗开闭与鼠标分派由 Scene 等处理。带坐标的角色事件、无参按键边沿、状态右键与持续按住不互换。 |
| 攻击者三阶段 | [B43](index.html#B43) [B44](index.html#B44) [B45](index.html#B45) [B93](index.html#B93) [B105](index.html#B105) [B107](index.html#B107) | 13h 的 AttackerBefore、Attacker、AttackerAfter 分别对应 B45、B44、B43 的时点。状态 B107、B105、B93 无返回，角色三项读取整数。没有把时点一致当作返回语义一致。 |
| 受击与攻击被动 | [B46](index.html#B46) [B47](index.html#B47) [B95](index.html#B95) [B109](index.html#B109) [B116](index.html#B116) | TargetBefore、Target、TargetAfter 对照 B109、B116、B95。B47 仅传角色，B46 另查攻击被动且取布尔。接触框和 STUCK 仍由实际通知决定。 |
| 效果消息 | [B48](index.html#B48) [B110](index.html#B110) [B154](index.html#B154) | SkillEffectPacket 在角色、状态和物件按实际载荷解码。C4 的目标选择、接收与提前到达处理不能推广到任意 stBinaryData。 |
| 创建和销毁 | [B50](index.html#B50) [B112](index.html#B112) [B118](index.html#B118) [B147](index.html#B147) [B155](index.html#B155) [B156](index.html#B156) | spawn_registered 及 collect_objects 处理登记和回收。其他对象销毁通知区别于物件自身的 destroy_po，房间切换另查保留条件。 |
| 房间和副本 | [B51](index.html#B51) [B62](index.html#B62) [B63](index.html#B63) [B72](index.html#B72) [B73](index.html#B73) [B141](index.html#B141) [B180](index.html#B180) | leave_room_objects、clear_object_effects 及职业过房规则分别处理。B73 读取整数，B141 遍历已登记状态且无返回，B180 是附加状态自身的入图时点。 |
| 学习 | [B60](index.html#B60) [B234](index.html#B234) [B235](index.html#B235) | SkillShop 和 prepare_with_allowance 区分预览与实际交易。B234、B235 同签名但从 006D291C、00906DA0 分别调用。 |
| 技能使用 | [B64](index.html#B64) [B84](index.html#B84) [B85](index.html#B85) [B139](index.html#B139) | try_use_skill 与 receive_skill_use 分开发动和接收。B85、B84 前后各取布尔。B64 被动通知与 B139 遍历状态均无返回，未证实遍历次序。 |
| 声音 | [B65](index.html#B65) [B66](index.html#B66) | 冲刺攻击与移动分别按原有播放时点和停止组处理。未用播放句柄推定 B65 整数结果。 |
| 附加状态生命周期 | [B68](index.html#B68) [B169](index.html#B169) [B174](index.html#B174) [B175](index.html#B175) [B179](index.html#B179) [B181](index.html#B181) [B183](index.html#B183) | Appendages 和 Modifier 分开建立、推进、来源销毁、有效期结束和实际移除。B181 保留原名 onVaildTimeEnd。未给常驻项虚构计时器。 |
| 逐帧、结束和控制端 | [B70](index.html#B70) [B71](index.html#B71) [B120](index.html#B120) [B130](index.html#B130) [B132](index.html#B132) | 角色与物件分别推进。onProc_GaebolgPunch 和 onProcCon_GaebolgPunch 保留控制权差异。近战动作结束按职业查表。未以逐帧回调模拟被动技能的布尔返回。 |
| 生命、魔力和异常 | [B74](index.html#B74) [B75](index.html#B75) [B76](index.html#B76) | HpState、MpState 与 ActiveStatusPacket 区分控制端请求、远端接收和状态安装。请求是否发出不等同于最终赋值。 |
| 冷却 | [B82](index.html#B82) [B142](index.html#B142) | 开场、技能使用、负一锁定各有时钟规则。B82 角色与 B142 遍历状态参数相近，未发现 60 对每个状态调用并合并整数结果的依据。 |
| 命中特效、方向和暴击 | [B86](index.html#B86) [B87](index.html#B87) [B114](index.html#B114) [B148](index.html#B148) [B149](index.html#B149) | HitEffect、HitDirectionContext 和 CriticalHitContext 依次对照各自消费者。状态和物件有不同来源，不支持据此改写动态文件名。 |
| 脚本遍历 | [B98](index.html#B98) [B99](index.html#B99) [B100](index.html#B100) [B101](index.html#B101) [B102](index.html#B102) [B103](index.html#B103) | callBackAllObject 第三个实参依次为默认、21h、11h、111h、01h、211h。六个受体分支及布尔返回只作脚本依据，不改变 60 场景遍历顺序。 |
| 进入帧与标志 | [B123](index.html#B123) [B127](index.html#B127) [B158](index.html#B158) [B176](index.html#B176) [B178](index.html#B178) | B123 是整数帧号通知。A664、A665 对应实例 +164 的标志缓存，不能从进入帧推导 B127、B158、B176、B178 的布尔结果。父对象与来源对象分开。 |
| 定时事件 | [B136](index.html#B136) [B159](index.html#B159) | B48AA0、B48940 对照 TimedEvents 的入队和按序交付。状态与物件各管回调内容。按编号停止、重入及布尔返回未全部证实。 |
| 被动对象命中 | [B150](index.html#B150) [B151](index.html#B151) [B152](index.html#B152) [B153](index.html#B153) | B150、B151 均传 CNSquirrelPassiveObject，分别按固定名与模板查找。B152 传 CNRDPassiveObject，B153 传脚本派生对象。四项均读整数。60 的 contact_modifiers 只在攻击前后执行，命中中段的独立拳仍按目标控制权分派。 |
| 被动对象动作 | [B157](index.html#B157) [B160](index.html#B160) [B161](index.html#B161) [B162](index.html#B162) [B163](index.html#B163) | 创建参数由具体包和工厂读取。advance_on_map、request_action 与 install_motion 分开处理推进、结束和换动作。重置和脚本数据缓冲未合并。 |
| 脚本注册 | [B164](index.html#B164) [B165](index.html#B165) | CNSquirrelAppendage 固定名 AddEffect 与 AddFunctionName 只作绑定依据，未建立全局字符串分派表。 |
| 附加状态通知 | [B170](index.html#B170) [B171](index.html#B171) [B172](index.html#B172) [B173](index.html#B173) [B177](index.html#B177) | 攻击、受击分别沿 body_attack_appendages、receive_hit_appendages 追踪。B170 对照应用伤害，B177 对照赋值。B172 仅见实际状态变更消费者，未证实所有附加项遍历。 |
| 光环 | [B184](index.html#B184) [B185](index.html#B185) [B186](index.html#B186) | CNAuraChangeStatusMaster 分开判断范围与成员进出。advance_selected 和 reset_members 维护已有成员，不重复发送启用。 |
| 准星 | [B237](index.html#B237) [B238](index.html#B238) [B239](index.html#B239) | 4F6022、4F0D40、882020 对照职业基础动作、控制端构造和逐轴移动许可。未假设脚本可以取回动画或覆盖判定。 |
| 后期职业 | [B88](index.html#B88) [B90](index.html#B90) [B92](index.html#B92) [B94](index.html#B94) [B96](index.html#B96) [B104](index.html#B104) [B106](index.html#B106) [B108](index.html#B108) [B111](index.html#B111) [B113](index.html#B113) [B115](index.html#B115) [B117](index.html#B117) [B119](index.html#B119) [B121](index.html#B121) [B124](index.html#B124) [B126](index.html#B126) [B129](index.html#B129) [B131](index.html#B131) [B133](index.html#B133) [B135](index.html#B135) [B137](index.html#B137) [B138](index.html#B138) [B140](index.html#B140) [B143](index.html#B143) [B145](index.html#B145) [B187](index.html#B187) [B188](index.html#B188) [B189](index.html#B189) [B190](index.html#B190) [B191](index.html#B191) [B192](index.html#B192) [B193](index.html#B193) [B194](index.html#B194) [B195](index.html#B195) [B196](index.html#B196) [B197](index.html#B197) [B198](index.html#B198) [B199](index.html#B199) [B200](index.html#B200) [B201](index.html#B201) [B202](index.html#B202) [B203](index.html#B203) [B204](index.html#B204) [B205](index.html#B205) [B206](index.html#B206) [B207](index.html#B207) [B208](index.html#B208) [B209](index.html#B209) [B210](index.html#B210) [B211](index.html#B211) [B212](index.html#B212) [B213](index.html#B213) [B214](index.html#B214) [B215](index.html#B215) [B216](index.html#B216) [B217](index.html#B217) [B218](index.html#B218) [B219](index.html#B219) [B220](index.html#B220) [B221](index.html#B221) [B222](index.html#B222) [B223](index.html#B223) [B224](index.html#B224) [B225](index.html#B225) [B226](index.html#B226) [B227](index.html#B227) [B228](index.html#B228) [B229](index.html#B229) [B230](index.html#B230) [B231](index.html#B231) [B232](index.html#B232) [B233](index.html#B233) | 前 25 个为状态等入口，B187 至 B233 为职业回调。60 未开放该受体，不能用 IRDSQRCharacter 的同名回调填充。B217、B232 还缺骑乘和觉醒回收的对应触发。 |

## 逐项审查

| 登记 | 成员 | 判定 | 业务调用或复核入口 | 全局关系 | 范围及缺口 |
|---|---|---|---|---|---|
| [A2](index.html#A2) | `CNSkillLoad.use` | 局部 | game/src/jobs/gunner/common/ordnance/mod.rs → consume | 另用 GetIntData | 71818A 准备段只扣一枚，归零才走职业冷却，S5 或 S7 决定下次时刻。未证实任意数量参数。 |
| [A3](index.html#A3) | `CNSkillLoad.increaseLoadCount` | 未定位 | — | 区别 A12 | 70C641 以 S0 覆盖余量，不证明增加及布尔分支。C4 数量与期限独立。 |
| [A4](index.html#A4) | `CNSkillLoad.decreaseLoadCount` | 已接入 | game/src/jobs/gunner/common/ordnance/mod.rs → decreaseLoadCount | 无 | 71818A 手雷正常投掷扣一发，末发由动作启动冷却。708BC0 男女 C4 在 throw 换动作时扣一枚，末枚仍可附着。没有推断批扣和布尔参数。 |
| [A5](index.html#A5) | `CNSkillLoad.isCooling` | 已接入 | game/src/jobs/gunner/shortcut.rs → isCooling | 区别技能冷却 | 70376C 空仓不等，703792 以有符号角色时差比较。按键和动作同用该门，到期可投。 |
| [A6](index.html#A6) | `CNSkillLoad.setStartCool` | 已接入 | game/src/jobs/gunner/common/ordnance/mod.rs → setStartCool | 共用 GetObjectTime | 地投 S5、空投 S7，71A908 首次落地只在 S11 为正时覆盖该槽。期限按 i32 回绕。 |
| [A7](index.html#A7) | `CNSkillLoad.getEndCoolTime` | 已接入 | game/src/jobs/gunner/common/ordnance/mod.rs → getEndCoolTime | 共用 DrawSkillCustomUIOnlyRemainCount | 551420 与 704FC0 取同槽期限，图标提交当前减期限。 |
| [A8](index.html#A8) | `CNSkillLoad.getCurrentCoolTime` | 未定位 | — | 区别 A7 | 当前与下一次时差用作图标高亮，尚未定位脚本所指的已用或剩余时间。 |
| [A9](index.html#A9) | `CNSkillLoad.getInconIndex` | 沿用 | game/src/jobs/gunner/common/ordnance/mod.rs → DrawSkillCustomUIOnlyRemainCount | 同名保留 Incon 拼写 | 704FC0 三个槽按 0、4、2 提交图标，过滤空槽后只压缩显示位置。不在实例重复存放静态编号。 |
| [A10](index.html#A10) | `CNSkillLoad.getRemainLoadNumber` | 已接入 | game/src/jobs/gunner/shortcut.rs → getRemainLoadNumber | 无 | 728FD0 手雷按 56 至 58 分槽，空仓与有弹决定装填消耗，空投还需本跳剩余量。男女 C4 的 stock、throw、onProc_C4Remote 和 gauge 读取同一装配余量，S1 期限单独判断。 |
| [A12](index.html#A12) | `CNSkillLoadManager.addSkillLoad` | 局部 | game/src/jobs/gunner/common/ordnance/mod.rs → reload | 共用 GetIntData | 70C641 只在正常退回站立时替换余量。交由已有技能槽持有，打断落雷并启动冷却。未推定四参通用管理器。 |
| [A13](index.html#A13) | `CNSkillLoadManager.getSkillLoad` | 已接入 | game/src/jobs/gunner/shortcut.rs → getSkillLoad | 区别 GetSkill | 6FDB30 按技能号查库存，错误编号不借用其他槽。技能静态数据和 C4 物件仍独立。 |
| [A14](index.html#A14) | `CNSkillLoadManager.reset` | 局部 | game/src/jobs/gunner/common/ordnance/mod.rs → reset_grenades | 无 | 7012EB 至 7013D8 换房保留装填，死亡或整场离开清仓。区分这两条路径，不实现未知无参复位。 |
| [A16](index.html#A16) | `AppendageInfo.getValidTime` | 已接入 | game/src/action/appendage.rs → getValidTime | 无 | 578EAD 同一挂接起点和期限用于能力变化、牵引、地狱治疗。零不自动到期，疾病最后一帧另有伤害结算。 |
| [A17](index.html#A17) | `AppendageInfo.setValidTime` | 构造期 | game/src/action/appendage.rs → AppendageInfo::new | 无 | 5B017D 写入期限，现有 ACT 只在挂接创建时装入。临时改变持续时间的重计规则未定位。 |
| [A24](index.html#A24) | `KeyFrame.GetGraphicEffect` | 局部 | — | 区别 A270 | AD5DC3 取帧 +24，随后 AD8140 使用实例当前缓存 +90。渲染帧效果和游戏逻辑帧已分离，未找到需读 KeyFrame 指针的消费者。 |
| [A26](index.html#A26) | `CNTimer.Start` | 已接入 | game/src/character/player_skill_environment.rs → timer.Start | A196 失败反馈 | BC3BF0 先检查使能和启动。4106C0 依据初始经过量计算相对偏移，挂起时更新冻结值。 |
| [A27](index.html#A27) | `CNTimer.Reset` | 已接入 | game/src/character/player_skill_environment.rs → timer.Reset | 无 | BC3C70 只清启动与挂起。不会自动使能，也不清上次期限。 |
| [A28](index.html#A28) | `CNTimer.IsEnable` | 已接入 | game/src/character/player_skill_environment.rs → timer.IsEnable | A196 | BC3B60 单独读取使能，AI 与已经生效的反馈均不重启。 |
| [A29](index.html#A29) | `CNTimer.SetEnable` | 已接入 | game/src/character/player_skill_environment.rs → timer.SetEnable | A196 | BC3CB0 只改使能，不暂停或清启动。反馈到期先归零再禁用。 |
| [A30](index.html#A30) | `CNTimer.IsStart` | 已接入 | game/src/timer.rs → IsStart | 无 | BC3B70 读取启动位。已禁用时仍能观察之前是否启动。 |
| [A31](index.html#A31) | `CNTimer.IsTime` | 已接入 | game/src/character/player_skill_environment.rs → timer.IsTime | A196 | 4467F0 以有符号经过量大于等于期限为到期。未启用返回的零仍参与比较。 |
| [A32](index.html#A32) | `CNTimer.Suspend` | 已接入 | game/src/character/regeneration.rs → timer.Suspend | A1059 完全暂停 | BC3DC0 重复挂起保留原值，恢复经 BC3E40。角色部分停顿仍累计恢复时钟。 |
| [A33](index.html#A33) | `CNTimer.IsSuspend` | 已接入 | game/src/timer.rs → IsSuspend | A1059 | BC3B80 读取独立挂起标志。未启动时也可挂起，此后 Start 写初始经过量。 |
| [A34](index.html#A34) | `CNTimer.Get` | 已接入 | game/src/character/regeneration.rs → timer.Get | A1159，区别 A1335 | BC3B90 未启动或禁用返回零，挂起返回冻结值，运行时有符号回绕。恢复用 +80，通知仍用 +20。 |
| [A36](index.html#A36) | `EventTimer.setParameter` | 已接入 | game/src/jobs/priest/common/physical/mod.rs → timer.setParameter | 无 | B2FA40 原顺序重配四项，保留起点与触发次数。构造与重配分开。 |
| [A37](index.html#A37) | `EventTimer.setEventTerm` | 已接入 | game/src/interval_timer.rs → setEventTerm | 无 | B2FA49 更新间隔。生效基准仍是原上次触发时刻。 |
| [A38](index.html#A38) | `EventTimer.setEventOnStart` | 已接入 | game/src/interval_timer.rs → setEventOnStart | 无 | B2FA57 只影响下次 start，运行中不提前触发。 |
| [A39](index.html#A39) | `EventTimer.setEventMaxCount` | 已接入 | game/src/interval_timer.rs → setEventMaxCount | 无 | B2FA4E、70EF3E 不清次数，负一无限，零次不触发。 |
| [A40](index.html#A40) | `EventTimer.setRelaxedCheck` | 已接入 | game/src/interval_timer.rs → setRelaxedCheck | 无 | B2FA54 更新 +8，不改变本次基准。60 真值按本次时刻建立下一轮。 |
| [A41](index.html#A41) | `EventTimer.reset` | 沿用 | game/src/jobs/priest/common/physical/mod.rs → timer.reset | 无 | 只重置启动位和触发次数。 |
| [A42](index.html#A42) | `EventTimer.resetInstant` | 已接入 | game/src/jobs/priest/common/physical/mod.rs → timer.resetInstant | 无 | B2FA70 显式建立基准，首发标志决定是否提前一个周期，同时清次数。 |
| [A43](index.html#A43) | `EventTimer.isOnEvent` | 已接入 | game/src/jobs/gunner/ranger/awakening/mod.rs → timer.isOnEvent | 无 | B2FAA0 使用传入时钟，每次检查至多触发一次。调用者决定计数消费。 |
| [A44](index.html#A44) | `EventTimer.getEventTerm` | 已接入 | game/src/interval_timer.rs → getEventTerm | 无 | B2FADE 读取原间隔，零间隔也保留。 |
| [A45](index.html#A45) | `EventTimer.getEventMaxCount` | 已接入 | game/src/jobs/priest/common/physical/mod.rs → timer.getEventMaxCount | 无 | B2FACE 保留负一无限。调用者终段比较与 isEnd 并非总是同义。 |
| [A46](index.html#A46) | `EventTimer.isRelaxedCheck` | 已接入 | game/src/interval_timer.rs → isRelaxedCheck | 无 | B2FAE7 迟帧更新基准时，真用检查时刻，假用原计划点。 |
| [A47](index.html#A47) | `EventTimer.isEnd` | 已接入 | game/src/jobs/gunner/ranger/dance/mod.rs → timer.isEnd | 无 | 次数比较保留负一无限。只替换判据一致的两个动作。 |
| [A48](index.html#A48) | `EventTimer.getLastEventTime` | 已接入 | game/src/passive_object/sword_rain.rs → getLastEventTime | 无 | B2FADB 剑雨读取最后基准，初始未启用返回空，不混用对象当前时钟。 |
| [A49](index.html#A49) | `EventTimer.getNextEventTime` | 已接入 | game/src/interval_timer.rs → getNextEventTime | 无 | 签名以 Option 区分未启动。仅在启动后取计划时刻，保留回绕。 |
| [A50](index.html#A50) | `EventTimer.isEnable` | 已接入 | game/src/interval_timer.rs → isEnable | 无 | 表示已建立基准，含零上限，不代表仍能触发。 |
| [A52](index.html#A52) | `CNRDObject.isMyControlObject` | 已接入 | game/src/global/object.rs → actor.isMyControlObject | A1026 | 4A8E70 角色读取已解析的控制归属。4BB110 怪物控制者、4A9980 被动物上级追溯仍由各持有者解析，不能按本地显示角色号代替。 |
| [A53](index.html#A53) | `CNRDObject.getXPos` | 沿用 | game/src/dungeon/battle.rs → GetXPos | A1018 共用 ObjectPosition | 角色和被动对象各自取实际轴坐标。 |
| [A54](index.html#A54) | `CNRDObject.getYPos` | 沿用 | game/src/dungeon/battle.rs → GetYPos | A1019 共用 ObjectPosition | 受击表现使用受体纵坐标，非地图投影值。 |
| [A55](index.html#A55) | `CNRDObject.getZPos` | 沿用 | game/src/passive_object.rs → GetZPos | A1020 共用 ObjectPosition | 落地分支取当前离地高度，避免误读角色身高。 |
| [A56](index.html#A56) | `CNRDObject.getDirection` | 沿用 | game/src/jobs/player/revival.rs → GetDirection | A1016 角色 | 仅复核从当前角色资源读取朝向。 |
| [A57](index.html#A57) | `CNRDObject.setDirection` | 缺对应入口 | — | 区别 A1053 | 4A5D70、522220 先查暂停、附属与控制门，比较方向后写 +E8。现有 synchronization_needed 仅有写入和初始化。未定位将该标志同步到移动包的业务读取，不替换 +0C8 直接转向。 |
| [A58](index.html#A58) | `CNRDObject.setCurrentDirection` | 沿用 | game/src/character/runtime.rs → SetCurrentDirection | A1053 | 直接设置角色朝向，保留运动方向和暂停限制，区别 A57。 |
| [A59](index.html#A59) | `CNRDObject.setValid` | 局部 | game/src/passive_object.rs → SendDestroyPacketPassiveObject | A1073 销毁请求 | 销毁带有注销副作用和重入保护，不能简化为任意对象有效位赋值。 |
| [A60](index.html#A60) | `CNRDObject.isValid` | 局部 | game/src/global/object.rs → o.dead | A1211 查找观察 dead | 筛选在场物件同时排除死亡对象，未证明原有效位等于死亡位取反。 |
| [A61](index.html#A61) | `CNRDObject.getCurrentAnimation` | 已接入 | game/src/global/animation.rs → player.getCurrentAnimation | A1012 | 角色按主体动作键借用唯一实例。空选择保持空值，未将 +11C 的 ACT 委托混入角色。 |
| [A62](index.html#A62) | `CNRDObject.getCustomAnimation` | 已接入 | game/src/passive_object/eruption.rs → getCustomAnimation | 区别 A297 | 4088B0 与 64786A 查声明表第二项的时钟，和绘制层号无关。当前按声明下标和同一实例持有的剪辑定位，附层重排不改变槽位。 |
| [A63](index.html#A63) | `CNRDObject.removeLayerAnimation` | 局部 | game/src/jobs/gunner/launcher/heavy/mod.rs → removeLayerAnimation | 区别 A275 | 4A7C50 从对象维护的附层移除实例。已有角色缓存解除实例，基础对象 +108 与动画 +134 的列表寿命未证明相同。 |
| [A64](index.html#A64) | `CNRDObject.setCustomRotate` | 局部 | game/src/global/animation.rs → player.set_rotation | A1050 | 4A5EC0 先读对象 +1A8，关闭时使用原初值。现有角色只改当前实例旋转，未补永久对象槽。 |
| [A65](index.html#A65) | `CNRDObject.getObjectHeight` | 沿用 | game/src/jobs/swordman/asura/marks/mod.rs → GetObjectHeight | A1051 角色 | 取已缓存身高，非 Z 值或碰撞盒高度。 |
| [A66](index.html#A66) | `CNRDObject.setObjectHeight` | 已接入 | game/src/character/motion_player.rs → setObjectHeight | A1051 读取 | 4086F0 直接写 +15C。7560A5、755F0B 使高度失效后，当前角色按 4CBDCB 至 4CBE42 的待机路径从预先测得的首帧重取身高与半宽。未推定任意复合 ACT 的测量。 |
| [A67](index.html#A67) | `CNRDObject.setDrawLayer` | 局部 | game/src/global/animation.rs → object.set_map_layer | A1219 | 4083A0 取对象的层记录。WorldAnimation 已用具名地图层，未推定任意对象的层重排和越界处理。 |
| [A68](index.html#A68) | `CNRDObject.playSound` | 局部 | game/src/character/runtime_resources.rs → self.play | 区别 A82、A83 | 4A5F60 到 BEA100 按位置及组提交。已处理角色标签，后四个整数和混音器参数映射未全部证实。 |
| [A69](index.html#A69) | `CNRDObject.stopSound` | 沿用 | game/src/character/character_entry.rs → environment.stop_sound_group | 无 | 4A5FC0 到 BE94A0 停止本对象指定分组，动作退出沿用现有声音命令。 |
| [A70](index.html#A70) | `CNRDObject.setCurrentAnimation` | 局部 | game/src/global/animation.rs → player.setCurrentAnimation | A1089 先按额外动作号查键 | 动作库校验键再应用换装替代。未支持外来实例指针，重启和判定更新仍由原动作入口负责。 |
| [A71](index.html#A71) | `CNRDObject.getObjectManager` | 缺对应入口 | — | 区别 A101、A107 | +60 返回已登记的 +D4。当前按所在房间借用场景，多个物件表共享快照，缺少可从任何实例反查的全场管理器。 |
| [A72](index.html#A72) | `CNRDObject.setCustomRotate` | 局部 | game/src/global/animation.rs → player.set_rotation | 同 A64 | 相同 bool、float 再登记，仍缺对象角度跨动作留存和恢复的完整消费链。 |
| [A73](index.html#A73) | `CNRDObject.isApplyCustomRotate` | 缺对应字段 | — | 区别 A289 | 408850 对 +1A8 绝对值作容差比较，不能只读当前动画的旋转角替代。 |
| [A74](index.html#A74) | `CNRDObject.getCustomRotateAngle` | 缺对应字段 | — | 区别 GetAnifRotateAngle | 4087D0 直接取对象 +1A8。帧素材角度和动画实例旋转都可能独立变化。 |
| [A75](index.html#A75) | `CNRDObject.sendDestroyPacket` | 局部 | game/src/global/projectile.rs → destroy_with_request | A1073 | 4A5DD0 检查控制席、防重和强制参数。17h 的主动请求与回送区分，现有 request 标志不证明等于脚本强制参数。 |
| [A76](index.html#A76) | `CNRDObject.getObjectTimer` | 局部 | game/src/global/object.rs → actor.elapsed_ms | 区别 A1335 | 4BACF0 的对象 +50 计时与当前角色通知时钟不同。只借现有经过时间，不暴露可变计时器。 |
| [A77](index.html#A77) | `CNRDObject.isCurrentAnimationIndex` | 未定位 | — | 区别 A62 | 动作快照没有基础对象自定义动画表中指针的身份映射，不能按角色动作号判等。 |
| [A78](index.html#A78) | `CNRDObject.getDefaultAnimation` | 缺对应字段 | — | 区别 A61 | 408470 取 +EC，4A8309 分开释放缺省及自定义动画，不能用当前动画或第一动作代替。 |
| [A79](index.html#A79) | `CNRDObject.isCurrentAnimationDefault` | 未定位 | — | 区别 A78 | 缺默认实例身份，状态零和当前动画等于默认动画的判据不同。 |
| [A80](index.html#A80) | `CNRDObject.findNearLinearMovableXPos` | 未定位 | — | 区别 A1126 | 线性查通行点的五个整参和搜索次序、返回 X 的失败值未定位。 |
| [A81](index.html#A81) | `CNRDObject.findNearLinearMovableYPos` | 未定位 | — | 区别 A80 | 没有证据表明 Y 是另一次搜索还是取上次命中点，未复用不确定的搜索结果。 |
| [A82](index.html#A82) | `CNRDObject.PlaySound` | 沿用 | game/src/character/runtime_resources.rs → self.play | 区别 A68 | 单标签提交已由当前角色的资源环境完成，保留 PlaySound 首字母，未把五参调用折叠到这里。 |
| [A83](index.html#A83) | `CNRDObject.PlaySound` | 局部 | game/src/character/runtime_resources.rs → self.play | 区别 A82 | 有组号的重载需要默认位置及余下参数，角色声音组已存在，未推定整参各标志意义。 |
| [A84](index.html#A84) | `CNRDObject.getDistance` | 已接入 | game/src/action/appendage.rs → getDistance | A1214、A1229 | 408580 取双方 XY，4A6CE0 统一处理纵深开关与截断，疾病传播用候选快照。目标缺失交由筛选层处理，Z 不参与。 |
| [A85](index.html#A85) | `CNRDObject.getAngle` | 缺对应入口 | — | 区别 Atan2 | 4085D0 与 4A60D0 包含纵轴修正、弧度到角度和余数步骤。不能用一次 atan2 代替五参约定。 |
| [A86](index.html#A86) | `CNRDObject.getAngle` | 缺对应入口 | — | 区别 A85 | 对象重载还需取另一受体的 XY 和空目标规则。未把欧氏距离替作角度。 |
| [A87](index.html#A87) | `CNRDObject.getAngleDistanceXPos` | 沿用 | game/src/jobs/gunner/mechanic/gseries/objects.rs → GetAngleDistanceXPos | A1199 | 4A6AD0 到 BD2E80 余弦投影，保留先截断再按方向增减。全局坐标算法为已有业务入口。 |
| [A88](index.html#A88) | `CNRDObject.getAngleDistanceYPos` | 局部 | — | 区别 A87 | 4A6B00 末参控制纵深倍率和整除 100，现有 SinTable 只提供正弦值，没有相同参数约定的已核调用。 |
| [A89](index.html#A89) | `CNRDObject.getXDistance` | 已接入 | game/src/passive_object/exorcist_field/hyunmoo.rs → getXDistance | 共用 A1018 的 ObjectPosition | 408520 对 +98 坐标作 32 位回绕差及绝对值。目标缺失先退出，最小整数保留位模式。 |
| [A90](index.html#A90) | `CNRDObject.getYDistance` | 已接入 | game/src/passive_object/exorcist_field/hyunmoo.rs → getYDistance | 共用 A1019 的 ObjectPosition | 408550 对 +9C 坐标单独求差。纵轴范围与横轴范围依次判定，不含高度。 |
| [A91](index.html#A91) | `CNRDObject.getState` | 已接入 | game/src/global/object.rs → action.getState | A1010 | 7A6DF0 活动对象读已进入状态，43EDF0 被动对象保留独立的可空字节，二者不混用队列。 |
| [A92](index.html#A92) | `CNRDObject.isObjectType` | 已接入 | game/src/combat/critical.rs → isObjectType | 无 | A96 同目标。暴击分别查来源和目标全部标志位。 |
| [A93](index.html#A93) | `CNRDObject.addCustomAnimation` | 局部 | game/src/passive_object/factory.rs → addCustomAnimation | 同 A62 | 408920 按声明次序追加，OutRageFloor 等沿用自己的节点实例，不另存第二份时钟。尚未覆盖任意运行时新增自定义声明。 |
| [A94](index.html#A94) | `CNRDObject.setCustomOutline` | 局部 | — | 无 | 4A7055 至 4A7231 读开关和颜色做八向轮廓。绘制路径存在不能证明四参运行时写入和恢复。 |
| [A95](index.html#A95) | `CNRDObject.setObjectVisiblity` | 未定位 | — | 区别 A572 | 对象显隐、失效、控件可见性作用域不同，保留原拼写 Visiblity。 |
| [A96](index.html#A96) | `CNRDObject.isObjectType` | 已接入 | game/src/combat/damage.rs → isObjectType | 无 | A92 同目标。区分属性来源与本体，掩码不当网络身份。 |
| [A97](index.html#A97) | `CNRDObject.setCurrentPos` | 局部 | — | 区别 A638 | 4A5D00、521C40 依次写三轴。现有传送和强制定位还更新速度、落地或同步，未泛化为同一入口。 |
| [A101](index.html#A101) | `CNRDObjectManager.getCollisionObjectNumber` | 缺对应字段 | — | 区别 A1123 | 4AB137 统计管理器 +90 至 +94。WorldScene 可追加已退休来源，ObjectWorld 仅被动对象，均不能代表世界 +8C 登记容器。 |
| [A102](index.html#A102) | `CNRDObjectManager.getFieldXPos` | 局部 | client/src/town.rs → getFieldXPos | 正向 GetScreenXPos | 普通层点击撤销缩放后减横向投影原点。其余层未作全量验证。 |
| [A103](index.html#A103) | `CNRDObjectManager.getFieldYPos` | 局部 | client/src/town.rs → getFieldYPos | 正向 GetScreenYPos | 按指定高度求投影原点，已接地面点击，未扩展到任意高度选取。 |
| [A104](index.html#A104) | `CNRDObjectManager.getFieldZPos` | 缺对应入口 | — | 区别 A102、A103 | 51BF20 由地面 Y 与屏幕纵坐标反取高度。当前 MapScene 点击已知地面 Z 为零，未定位需要反算高度的业务，保留正投影和地面反解。 |
| [A105](index.html#A105) | `CNRDObjectManager.isValidGetItemPos` | 未定位 | — | 无 | 地图通行、掉落归属和拾取距离分开。未确认鼠标坐标到有效拾取位置的全部过滤。 |
| [A106](index.html#A106) | `CNRDObjectManager.getMeetItemObject` | 未定位 | — | 区别 A105 | 掉落重叠顺序和场景 +90 对象表次序未统一，不能直接用第一个掉落实例。 |
| [A107](index.html#A107) | `CNRDObjectManager.getCollisionObject` | 缺对应字段 | — | 同 A101、区别 A1211 | 4AB164 经 405400 按 +90 表顺序取对象。尚缺与 51F090 一致的全场登记次序，网络身份与临时场景快照都不是原登记下标。 |
| [A109](index.html#A109) | `IRDCollisionObject.resetHitObjectList` | 沿用 | game/src/passive_object.rs → history.reset_for_attack | 区别 A1107 写记录 | 安装攻击时清空普通历史和重复时钟。 |
| [A110](index.html#A110) | `IRDCollisionObject.flushSetStatePacket` | 已接入 | game/src/combat/peer.rs → flushSetStatePacket | 接 A1011、A1307 | 4FD040 仅提交未发请求。编码或提交失败保留重试，成功标记后按原顺序本地处理和确认 05h。 |
| [A111](index.html#A111) | `IRDCollisionObject.addSetStatePacket` | 局部 | game/src/global/state.rs → queue.addSetStatePacket | A1307 直接调用，A1011 活动对象 | 控制、强制、优先级和死亡请求保护共用 4FC5B0。没有搬入脚本字符串参数。 |
| [A112](index.html#A112) | `IRDCollisionObject.sendStateOnlyPacket` | 共用请求 | game/src/global/state.rs → addSetStatePacket | A1011、A1307 | 空向量可经同一队列发送，未发现独立的只传状态立即发送协议。保留控制与优先级。 |
| [A113](index.html#A113) | `IRDCollisionObject.sendStatePacket` | 共用请求 | game/src/combat/peer.rs → flushSetStatePacket | A1011、A1307 | 单整数仍装入向量，经 05h 统一处理。未证实二参快捷封装的默认优先级或附带语义。 |
| [A114](index.html#A114) | `IRDCollisionObject.isEnemy` | 沿用 | game/src/combat/relation.rs → is_enemy | 无 | 按来源、目标和模式判定，保持附加回调次序。 |
| [A115](index.html#A115) | `IRDCollisionObject.setMapFollowParent` | 未定位 | — | 区别 A318 | 设置跟随目标与创建父对象不同，缺原版解挂及目标失效后的处理。 |
| [A116](index.html#A116) | `IRDCollisionObject.setMapFollowType` | 未定位 | — | 区别 A115 | 跟随方式与当前悬挂、图层切换和动画跟踪不一一对应，未引入未证实枚举。 |
| [A117](index.html#A117) | `IRDCollisionObject.setMaster` | 局部 | game/src/dungeon/battle/control.rs → self.control.setMaster | 区别 A388 | 4F9120 写控制者。已有怪物换主时序与 APC 接管，未把创建来源或直接父物件写成通用控制者。 |
| [A118](index.html#A118) | `IRDCollisionObject.isExistTimeEvent` | 未定位 | — | 无 | 现有 B48AA0、B48940 延迟队列可以重复同命令，没有按脚本事件号查询的身份定义。 |
| [A119](index.html#A119) | `IRDCollisionObject.setTimeEvent` | 未定位 | — | 区别 IntervalTimer | 编号、间隔、次数和布尔分支缺同版消费者，不能以一次性延迟或重复计时器替代。 |
| [A120](index.html#A120) | `IRDCollisionObject.stopTimeEvent` | 未定位 | — | 区别 A121 | 相同命令多次入队，未证实停止指定编号后保留哪些同号项。 |
| [A121](index.html#A121) | `IRDCollisionObject.removeAllTimeEvent` | 局部 | — | 无 | 房间销毁时的 drain_all 还要交付清理回调，未证实原脚本清空是否执行它们。 |
| [A122](index.html#A122) | `IRDCollisionObject.setEnableDamageBox` | 已接入 | game/src/jobs/fighter/brawler/grab/mod.rs → setEnableDamageBox | 区别 A123 | 43E4A0 和 7A7030 写受击门。ACT、角色防御事件、抓取与复活沿用同一实例，RESET 不写。暂停和悬挂保护另查。 |
| [A123](index.html#A123) | `IRDCollisionObject.setEnableAttackBox` | 已接入 | game/src/passive_object.rs → setEnableAttackBox | 区别 A122 | 43E480 写攻击门，ACT、雷和子弹控制不改受击门、命中历史或存活。角色连招也分开切换两个开关，部分职业仍直接赋值。 |
| [A124](index.html#A124) | `IRDCollisionObject.getMyPassiveObject` | 局部 | game/src/jobs/at_gunner/launcher/ancient_trigger/mod.rs → GetPassiveObjectByState | A1211 和 A1223 | 75BA10 筛选派生类型、状态和直接所有者。现有按拥有者和模板过滤后查状态，未覆盖全场遍历次序及脚本两个整数的所有组合。 |
| [A125](index.html#A125) | `IRDCollisionObject.getMyPassiveObjectCount` | 局部 | game/src/jobs/fighter/nen_master/aura/mod.rs → GetPassiveObject | A1223 | 念气环按直接所有者及模板数存活实例，未核对脚本整数是否为同一模板域。 |
| [A126](index.html#A126) | `IRDCollisionObject.getMyPassiveObjectRandom` | 未定位 | — | 区别 A125 | 随机选择的来源、区间以及是否消耗战斗随机流未证实，不自行抽签。 |
| [A127](index.html#A127) | `IRDCollisionObject.getVar` | 脚本适配 | — | 无对应 VM 入口 | 无参取默认表，字符串取命名表。对象和附加各自持有强类型状态，未建立 VM 表。 |
| [A128](index.html#A128) | `IRDCollisionObject.getVar` | 脚本适配 | — | 无对应 VM 入口 | 无参取默认表，字符串取命名表。对象和附加各自持有强类型状态，未建立 VM 表。 |
| [A129](index.html#A129) | `IRDCollisionObject.isOverPos` | 未定位 | — | 无 | 点在地图内、点在足迹内和对象占位不同，缺具体测试对象及边界约定。 |
| [A130](index.html#A130) | `IRDCollisionObject.isInDamagableState` | 局部 | game/src/dungeon/battle/hit.rs → has_damage_box | 区别 A1078 | 4F91C0、7A6FB0 的框与受击类别只是门之一。攻击者相关防御、保护与回包仍由接触路径判断。 |
| [A131](index.html#A131) | `IRDCollisionObject.isMissileObject` | 局部 | — | 区别 A132 | 4F8D30 需类型 21h 且取粒子信息，不能由被动物件类型、攻击是否远程或有飞行轨迹直接推断。 |
| [A132](index.html#A132) | `IRDCollisionObject.isMeleeAttack` | 已接入 | game/src/jobs/swordman/common/guard/mod.rs → isMeleeAttack | 共用 A96 | 43E3D0 基础槽查询实际攻击者类型。冰墙 69FDC0 和自动格挡 785135 共用，未把属性来源或距离作为近战条件。 |
| [A133](index.html#A133) | `IRDCollisionObject.setEnableChangeState` | 测试覆盖 | — | 无 | 43E450 设置 +480 已进入队列。command_probe、pvp_protection_probe 和独立测试验证关闭门不丢未确认请求。无常规运行时写入者。 |
| [A134](index.html#A134) | `IRDCollisionObject.getSendState` | 已接入 | game/src/character/active_status/action.rs → getSendState | 区别 A1010 | 43E460 读取 +484，已发未确认也可见。当前动作和未发请求是两种独立查询。 |
| [A135](index.html#A135) | `IRDCollisionObject.getCollisionObjectIndex` | 局部 | — | 区别 A315、A316 | 5114E7 到 43E3A0 读碰撞模板 +1D8，未证实与被动对象创建参数 +874 始终相同。网络对象号也另存。 |
| [A136](index.html#A136) | `IRDCollisionObject.getTeam` | 局部 | game/src/dungeon/battle.rs → combat_team | 区别 A642 | 43E3F0 读 +47C。现有实际战斗队伍还可能被决斗组覆盖，未把最终关系当单字段返回。 |
| [A137](index.html#A137) | `IRDCollisionObject.addHitObject` | 已接入 | game/src/combat/hit_history.rs → addHitObject | A1107 单次写入 | 经攻击者最终归属，另存目标直接归属与本体。空目标不写。 |
| [A139](index.html#A139) | `IRDActiveObject.getState` | 已接入 | game/src/global/object.rs → action.getState | A1010 | 7A6DF0 读状态，不接触准备中的请求。A142 共用同一状态持有者。 |
| [A140](index.html#A140) | `IRDActiveObject.isMovablePos` | 沿用 | game/src/world.rs → IsMovablePosCollisionObject | A1200 | 4BF0C0、4F81E0 和 4905E0 共用对象阻挡及地图足迹，双坐标查询还依赖实际高度和当前障碍物。 |
| [A141](index.html#A141) | `IRDActiveObject.isMovablePos` | 缺对应入口 | — | 区别 A140 | 单整参的隐含轴、方向或距离未证实，不能将缺参补零后调用双坐标版本。 |
| [A142](index.html#A142) | `IRDActiveObject.getState` | 已接入 | game/src/global/object.rs → action.getState | A1010 | 第二次 getState 登记单独保留。4BAB60 比较当前值，实际角色入口与 A139 相同。 |
| [A143](index.html#A143) | `IRDActiveObject.getDustParticleType` | 未定位 | — | 无 | 移动和落地粒子输入方式不同，未定位脚本整数对应材质还是动作类型。 |
| [A144](index.html#A144) | `IRDActiveObject.getCustomAni` | 沿用 | game/src/jobs/swordman/common/vane/mod.rs → GetCustomAni | A1014 | 4E4A80 与 4BF5E0 取角色额外动作。现有返回角色自有动作键，未借基础对象 +F4 表。 |
| [A145](index.html#A145) | `IRDActiveObject.isCurrentCutomAniIndex` | 未定位 | — | 区别 A144 | 当前动作键含动作类别和索引，未证实复合层、临时替换情况下只比较整数。保留 Cutom 原拼写。 |
| [A146](index.html#A146) | `IRDActiveObject.GetSquirrelAppendage` | 未定位 | — | 无 | 按脚本名称取附加实例缺同版命名空间和引用期限，不能以 ACT 来源号代替。 |
| [A147](index.html#A147) | `IRDActiveObject.IsSquirrelAppendage` | 未定位 | — | 区别 A146 | 缺按名称检查的原生分支，不把角色拥有任意活动附加当作指定脚本存在。 |
| [A148](index.html#A148) | `IRDActiveObject.getAttackIndex` | 已接入 | game/src/jobs/player.rs → getAttackIndex | 无 | 7A6E10 读状态 8 普攻段号，角色动作表、职业取消和动作选择共享当前已进入的段号，子弹和怪物分开审查。 |
| [A149](index.html#A149) | `IRDActiveObject.setAxisMoveDirection` | 已接入 | game/src/character/movement_control.rs → setAxisMoveDirection | 区别 A1053 | 4C8C80 分轴计算直斜速度，强制与控制端写入门保留。批量方向更新另过 4C8DE0。 |
| [A150](index.html#A150) | `IRDActiveObject.getDownUpFrame` | 已接入 | game/src/character/damage.rs → getDownUpFrame | 无 | 4CC6ED 共享 DamageFrames 的浮空保持帧，怪物和角色仍从各自动作数据装入。 |
| [A151](index.html#A151) | `IRDActiveObject.getDownDownFrame` | 已接入 | game/src/dungeon/battle/reaction.rs → getDownDownFrame | 无 | 4CC6FE 取浮空段末帧，保留和上升帧相等或缺值的判断。 |
| [A152](index.html#A152) | `IRDActiveObject.getDownBounceUpFrame` | 已接入 | game/src/dungeon/battle/grab.rs → getDownBounceUpFrame | 无 | 4CCA05 反弹起帧供落地和抓取切换，未将落地末帧混入。 |
| [A153](index.html#A153) | `IRDActiveObject.getDownLieFrame` | 已接入 | game/src/character/damage.rs → getDownLieFrame | 无 | 4CAD17、4CAD9E 躺地恢复起帧，受击入口和怪物阶段边界共用。 |
| [A154](index.html#A154) | `IRDActiveObject.getJumpUpStartFrame` | 已接入 | game/src/global/state.rs → getJumpUpStartFrame | A1162 | 角色生命周期从本职业 JumpFrames 读取起跳起帧。 |
| [A155](index.html#A155) | `IRDActiveObject.getJumpDownStartFrame` | 已接入 | game/src/global/state.rs → getJumpDownStartFrame | A1163 | 角色生命周期与空中攻击从本职业取下落起帧。 |
| [A156](index.html#A156) | `IRDActiveObject.getJumpLandStartFrame` | 已接入 | game/src/global/state.rs → getJumpLandStartFrame | A1164 | 落地与空中动作的上界共用同一声明。取起帧本身不减一。 |
| [A157](index.html#A157) | `IRDActiveObject.getDownState` | 已接入 | game/src/global/state.rs → action.getDownState | A1060 | 7A6FA0 只读当前受击阶段，与活动对象外层状态值和当前帧分开。 |
| [A158](index.html#A158) | `IRDActiveObject.getHp` | 已接入 | game/src/character/runtime.rs → hp.getHp | 无 | 角色当前值，保留未初始化负一，怪物仍由各自受体持有。 |
| [A159](index.html#A159) | `IRDActiveObject.isDead` | 已接入 | game/src/character/runtime.rs → hp.isDead | 无 | 角色独立死亡位。请求、更新和复活不按 HP 反推死亡。 |
| [A160](index.html#A160) | `IRDActiveObject.setHp` | 沿用 | game/src/character/runtime.rs → hp.assign | 无 | 基础赋值先求减少量再钳制，职业与效果预处理留在上层。 |
| [A161](index.html#A161) | `IRDActiveObject.getHpMax` | 沿用 | game/src/character/hp.rs → environment.maximum_hp | 无 | 从当前受体读取最大生命值。钳制需要时第二次求值。 |
| [A162](index.html#A162) | `IRDActiveObject.setMaster` | 局部 | game/src/dungeon/battle/control.rs → control.setMaster | 无 | 这里只核对怪物控制席，不把创建者、攻击归属、AI 目标或队伍合并。 |
| [A163](index.html#A163) | `IRDActiveObject.getCurrentSkillIndex` | 已接入 | game/src/character/equipment_effects.rs → getCurrentSkillIndex | 区别 A614、A616 | 4E9DCB 经 4BBCA0 写 +22B4，4619E8 至 461AA9 装备条件据此取技能，保留无技能的负一和各职业清理时点。施法阶段与当前普攻段号分别处理。 |
| [A164](index.html#A164) | `IRDActiveObject.sendSetMpPacket` | 已接入 | game/src/character/runtime_regeneration.rs → sendSetMpPacket | 接 A588 | 4BEC30 用控制、死亡、保护和上限门，立即或延迟同步 0D。接收端 4BF320 不重复执行请求门。 |
| [A165](index.html#A165) | `IRDActiveObject.getMp` | 已接入 | game/src/character/skill_use.rs → getMp | A699 使用当前值 | 保留接收值原位模式。技能预检、实扣与通知共用同一实例。 |
| [A166](index.html#A166) | `IRDActiveObject.isStay` | 已接入 | game/src/character/runtime.rs → isStay | 无 | 4CC25C 先判状态零再查等待位，行走和其他状态都不当成待机。换房与元素师刷新共用。 |
| [A167](index.html#A167) | `IRDActiveObject.getMpMax` | 已接入 | game/src/combat/mp.rs → getMpMax | A588 的上限门 | 角色与怪物按实际环境读取。超过上限时保留第二次访问。 |
| [A168](index.html#A168) | `IRDActiveObject.isBoss` | 沿用 | game/src/combat/target_kind.rs → is_boss | A1268 共用 | 领主含 APC。具名怪物按模板另查。 |
| [A169](index.html#A169) | `IRDActiveObject.isSuperChampion` | 沿用 | game/src/combat/target_kind.rs → is_super_champion | 无 | 只判超级精英，含 APC。 |
| [A170](index.html#A170) | `IRDActiveObject.isCommonChampion` | 沿用 | game/src/combat/target_kind.rs → is_common_champion | 无 | 只判普通精英，含 APC。 |
| [A171](index.html#A171) | `IRDActiveObject.isChampion` | 沿用 | game/src/combat/target_kind.rs → is_champion | 无 | 两档精英的并集。怪物本体属性装填另查。 |
| [A172](index.html#A172) | `IRDActiveObject.isGhostMode` | 未定位 | — | 无 | 观战、无敌、穿透、死亡各有独立规则，未定位幽灵模式统一位。 |
| [A173](index.html#A173) | `IRDActiveObject.getStateTimer` | 局部 | game/src/jobs/priest/common/smasher/mod.rs → GetStateTimer | 同 A597、区别 A1335 | 虎袭冲刺读取状态已过时间。A173 的返回受体未作独立计时器指针暴露。 |
| [A175](index.html#A175) | `IRDMonster.setMaster` | 已接入 | game/src/dungeon/battle/control.rs → control.setMaster | 无 | 换主推迟复查，仅变化时清警戒与方向并重启同步，06 发送仍在场景层。 |
| [A176](index.html#A176) | `IRDMonster.changeAI_MoveSpecificPos_WithAStar` | 未定位 | — | 区别 A382 | 怪物路径控制已有目标选择和通行测试，未定位该脚本移动请求的路点寿命、结束条件及控制权切换。 |
| [A178](index.html#A178) | `CNRDSkillManager.setCommandChecker` | 角色借用 | game/src/character/skill_control.rs → match_skill | A1314 登记，A1144 匹配 | 运行时传同一个检查器，无裸指针重绑。 |
| [A179](index.html#A179) | `CNRDSkillManager.setSkill` | 已接入 | game/src/skill/slots.rs → setSkill | A1096 按编号解析 | 通知 19 只装槽号和编号，详情另装学习等级。 |
| [A180](index.html#A180) | `CNRDSkillManager.getSlotNumber` | 已接入 | game/src/skill/input.rs → getSlotNumber | 无 | 按原顺序找到首个引用，重复项不得越过首项。 |
| [A181](index.html#A181) | `CNRDSkillManager.getQuickSlotNumber` | 已接入 | game/src/skill/input.rs → getQuickSlotNumber | A1336 物理键采样 | 按编号取两排的键序号，输入还须核对首槽。扩展槽用 216 至 221，未推定后期返回编码。 |
| [A182](index.html#A182) | `CNRDSkillManager.getEmptySlot` | 分类页 | game/src/skill/slots.rs → getEmptySlot | 无 | 只确认分类页的首空位，不推导无参全局搜索。 |
| [A183](index.html#A183) | `CNRDSkillManager.getSlotindex` | 未定位 | — | 无 | 未证实 getSlotindex 的参数方向和返回约定，不能当作 getSlotNumber。 |
| [A184](index.html#A184) | `CNRDSkillManager.getSkill` | 已接入 | game/src/jobs/player/context.rs → getSkill | 区别 A1096 技能号 | 按槽取得同一实例。空槽或缺失引用不参与候选，封印写入另校验错号。 |
| [A185](index.html#A185) | `CNRDSkillManager.reset` | 局部 | game/src/skill/manager.rs → detach_commands | A1314 初次登记 | 洗点停用并保留可复用句柄，换位不注销。未证实附加表等价。 |
| [A186](index.html#A186) | `CNRDSkillManager.updateSkillTree` | 未定位 | — | 区别 A1161 确认学习 | 通知 19 为单树，未证实后期技能树刷新。 |
| [A187](index.html#A187) | `CNRDSkillManager.setParent` | 角色持有 | game/src/character/runtime.rs → install_levels | A1096 以所属角色取表 | 不跨角色回退，不在管理器缓存自引用。 |
| [A189](index.html#A189) | `IRDCharacter.setSkillSubState` | 未定位 | — | 区别 A231 | 已知状态 10 有专属阶段，不能作为任意职业的技能子状态。未新增共享整数。 |
| [A190](index.html#A190) | `IRDCharacter.setSkillCommandEnable` | 已接入 | game/src/character/skill_availability.rs → setSkillCommandEnable | A1146 由 A251 调用 | 按编号查实例，必需项缺失报错，可选项缺失跳过。 |
| [A191](index.html#A191) | `IRDCharacter.setShowEquipmentLayer` | 局部 | game/src/jobs/priest/monk/will_driver/mod.rs → setCarryWeapon | 区别 A232 | 75E2C9、75E202 武器层卸下和还原。当前第九槽保留 ANI 与层索引，不推导任意装备层开关。 |
| [A192](index.html#A192) | `IRDCharacter.getThrowIndex` | 已接入 | game/src/character/runtime.rs → cast.getThrowIndex | 无 | 7A8030 保存本次状态 10 的编号，普通施法是技能，物品放置或投掷另行解释。空状态沿用调用方原缺省值。 |
| [A193](index.html#A193) | `IRDCharacter.getThrowState` | 已接入 | game/src/character/runtime.rs → cast.getThrowState | 无 | 7A8040 准备、出手和选目标各有分支，保留当前已进入的枚举。未知阶段不提交。 |
| [A194](index.html#A194) | `IRDCharacter.getThrowChargeTime` | 已接入 | game/src/jobs/fighter/nen_master/attack/mod.rs → getThrowChargeTime | 区别 GetCastTime | 4E8B49 已换算的准备时长，负一保留手动控制，控制端负责切阶段。 |
| [A195](index.html#A195) | `IRDCharacter.getThrowShootTime` | 已接入 | game/src/jobs/priest/monk/apparition/mod.rs → getThrowShootTime | 无 | 4E8B64 出手时长独立，不能按选目标的阶段号索引时长数组。 |
| [A196](index.html#A196) | `IRDCharacter.startCantUseSkillWarning` | 已接入 | game/src/character/skill_use.rs → startCantUseSkillWarning | 无 | 4DB130 跳过 AI 和已启动的失败反馈，下一次更新才计算偏移。 |
| [A197](index.html#A197) | `IRDCharacter.isMessage` | 未定位 | — | 无 | 对话、系统提示和战斗消息没有同一脚本受体的检测条件。 |
| [A198](index.html#A198) | `IRDCharacter.isInBattle` | 局部 | — | 无 | 已进入房间、允许战斗与正在动作不同，未证实脚本战斗门的起止时间。 |
| [A199](index.html#A199) | `IRDCharacter.getWeaponSubType` | 已接入 | client/src/actor_view.rs → getWeaponSubType | 无 | 4DCBD0 从角色当前武器枚举读取原生码。装备加成的同名旧查询仍有独立语义。 |
| [A200](index.html#A200) | `IRDCharacter.isDownSkillLastKey` | 已接入 | game/src/jobs/gunner/spitfire/c4/mod.rs → isDownSkillLastKey | 区别输入匹配 | B47150 取本次发动键组，空组为假，按当前绑定和快捷键检查全部键，失配不重新扣费或更换指令。 |
| [A201](index.html#A201) | `IRDCharacter.startRapidInput` | 沿用 | game/src/jobs/gunner/ranger/awakening/mod.rs → repeat.reset | A1335 角色时钟 | 清队列并记起点，重复阶段不重置。 |
| [A202](index.html#A202) | `IRDCharacter.addRapidInput` | 沿用 | game/src/jobs/gunner/ranger/awakening/mod.rs → repeat.press | A1335 角色时钟 | 实际按下和重新匹配才入队。 |
| [A203](index.html#A203) | `IRDCharacter.getRapidInputFrequency` | 沿用 | game/src/jobs/gunner/ranger/awakening/mod.rs → repeat.rate | A1335 角色时钟 | 严格移除一秒之前的记录，动作倍率由消费者处理。 |
| [A204](index.html#A204) | `IRDCharacter.getOverItemObject` | 未定位 | — | 区别 A106 | 未证实当前指针覆盖物与角色可拾取物相同，未引入全局悬停物。 |
| [A205](index.html#A205) | `IRDCharacter.procGetItem` | 未定位 | — | 区别 A204 | 拾取涉及所有权、状态和服务端回执，缺原角色过程的切入阶段。保留现有动作流程。 |
| [A206](index.html#A206) | `IRDCharacter.setTeam` | 局部 | game/src/dungeon/battle.rs → combat_team | 区别 A136 | 43E3E0 写本体队伍，不是修改最终敌我关系或覆盖决斗组。沿用实际阵营持有者。 |
| [A207](index.html#A207) | `IRDCharacter.getCommandChecker` | 角色借用 | game/src/character/skill_control.rs → match_skill | A1144 匹配 | 角色持有检查器，调用期借用，未引入重绑接口。 |
| [A208](index.html#A208) | `IRDCharacter.initCommandChecker` | 局部 | game/src/character/runtime.rs → initCommandChecker | A1314 另装技能 | 4E8140 固定分支保留攻击、跳跃、双击方向及通用键登记顺序。未证实后期布尔参数含义。 |
| [A209](index.html#A209) | `IRDCharacter.setCommandChecker` | 角色持有 | game/src/character/runtime.rs → initCommandChecker | 区别 A1314 | 4CD5A0 的角色检查器由 Rust 角色持有，初始化和技能装配借用同一实例。没有运行中裸指针重绑。 |
| [A210](index.html#A210) | `IRDCharacter.getSkillManager` | 角色持有 | game/src/character/runtime.rs → skill_input.install_levels | 区别 A1096 | 持有成员取代指针读取，无额外管理器实例。 |
| [A211](index.html#A211) | `IRDCharacter.getCurrentSkillTree` | 未定位 | — | 无 | 单角色技能表没有同版多套树切换编号，不能以装备栏或成长职业代替。 |
| [A212](index.html#A212) | `IRDCharacter.flushCommandEnable` | 已接入 | game/src/character/skill_availability.rs → flushCommandEnable | A1167 清技能允许 | 控制者先关闭技能与基本动作，再按阶段与职业开放。宠物键分开。 |
| [A213](index.html#A213) | `IRDCharacter.setItemManager` | 未定位 | — | 区别 A214 | 物品消耗由角色环境借用，未见可替换整套物品管理器的同版生命周期。 |
| [A214](index.html#A214) | `IRDCharacter.getItemManager` | 未定位 | — | 无 | 物品栈和装备是角色上下文的一部分，返回一个可写的全局管理器缺依据。 |
| [A215](index.html#A215) | `IRDCharacter.getSkill` | 局部 | game/src/character/skill_availability.rs → GetSkill | A1096 查现有表 | 空位延迟创建由装表阶段另行处理，区别 A184 按槽读取。 |
| [A216](index.html#A216) | `IRDCharacter.addSkill` | 局部 | game/src/character/runtime.rs → install_levels | A1314 指令登记 | 只核实学习通知按需装入，未提供任意空位脚本建实例。 |
| [A217](index.html#A217) | `IRDCharacter.flushSkillParameter` | 沿用 | game/src/jobs/player/skill_install.rs → skills.recalculate_levels | A1049 读生效等级 | 重算学习、装备、被动和临时等级。没有把技能槽号用作技能号。 |
| [A218](index.html#A218) | `IRDCharacter.flushPassiveSkills` | 局部 | game/src/jobs/player/skill_install.rs → recalculate_levels | 无 | 4E3E10 先查当前等级再分派职业。既有装备刷新和被动重算分阶段执行，不能把只重算等级当作完整刷新。 |
| [A219](index.html#A219) | `IRDCharacter.isExcutableState` | 角色分派 | game/src/character/runtime.rs → availability.refresh | 区别 A1167 | 按状态分派职业开启表。没有把 A240 判作同一签名单项查询。 |
| [A220](index.html#A220) | `IRDCharacter.isInActiveSkillBlockedMap` | 未定位 | — | 无 | 地图限制和决斗规则的来源各异，未定位仅禁止主动技能的场景谓词。 |
| [A221](index.html#A221) | `IRDCharacter.setSkillMpRate` | 未定位 | — | 区别 A222 | 元素精通按职业表改实例消耗倍率，未证实任意脚本写入的合并和复位顺序。 |
| [A222](index.html#A222) | `IRDCharacter.getSkillMpRate` | 局部 | — | 区别 getSpendMp | 实际 MP 计算合并装备、被动和模式，最终消耗与可读取的单个倍率字段不同。 |
| [A223](index.html#A223) | `IRDCharacter.getThrowElement` | 未定位 | — | 区别 A225 | 施法目标和投掷物属性不同，未定位读元素字段的有效阶段。 |
| [A224](index.html#A224) | `IRDCharacter.setIsCustomSelectSkill` | 未定位 | — | 无 | 未证实自定义选择标志与施法选队员、目标指示或技能面板的关系。 |
| [A225](index.html#A225) | `IRDCharacter.setThrowElement` | 未定位 | — | 区别 A223 | 缺运行时投掷属性覆盖及应用顺序，不将角色攻击属性写入该槽。 |
| [A226](index.html#A226) | `IRDCharacter.getBuffSkillIndex` | 局部 | — | 区别 A192 | 4EE464 与 4E940B 的状态 14 另带实际技能号。状态 10 施法编号不能代替状态 14 的增益槽。 |
| [A227](index.html#A227) | `IRDCharacter.setThrowObjectXDistance` | 未定位 | — | 无 | 未定位投掷对象的 X 距离覆盖期，不能替代 PTL 的初始速度。 |
| [A228](index.html#A228) | `IRDCharacter.setThrowObjectZDistance` | 未定位 | — | 区别 A227 | 未证实 Z 距离对应目标高度、起始偏移还是最大高度。 |
| [A229](index.html#A229) | `IRDCharacter.setThrowObjectFrameIndex` | 未定位 | — | 区别 A230 | 出手帧的运行时覆盖和 ANI 声音或对象事件不是同一份信息。 |
| [A230](index.html#A230) | `IRDCharacter.setThrowObjectAnimationIndex` | 未定位 | — | 无 | 未证实投掷动画号的动作表范围，未将它假定为角色额外动作号。 |
| [A231](index.html#A231) | `IRDCharacter.getSkillSubState` | 未定位 | — | 区别 A189 | 通用技能子状态的来源、缺值和重置时机未证实，保留现有职业枚举。 |
| [A232](index.html#A232) | `IRDCharacter.setCarryWeapon` | 已接入 | game/src/jobs/priest/monk/will_driver/mod.rs → setCarryWeapon | 无 | 75E0D2 放置前确认持械，个人属性和场地光环分别处理。放置、恢复和整场清理共用唯一动作状态，换房只清输入和层。 |
| [A233](index.html#A233) | `IRDCharacter.isCarryWeapon` | 已接入 | client/src/actor_view.rs → isCarryWeapon | 无 | 75A92A 持械时才显示武器。75BE84 的技能生效检测和可用性快照读反值，AI、动作与外观不再分别维护。 |
| [A234](index.html#A234) | `IRDCharacter.applyBasicAttackUp` | 未定位 | — | 无 | 普攻加成可能与武器、被动和当前攻击副本相关，未证实该整数语义和重复调用顺序。 |
| [A235](index.html#A235) | `IRDCharacter.isOverSkillLevel` | 局部 | game/src/jobs/priest/monk/mod.rs → GetSkillLevel | 区别导师上限 | 7579A0、774FCC 将生效等级与静态门槛比较。职业各条件不同，未将其解释为学习时超上限。 |
| [A236](index.html#A236) | `IRDCharacter.endSkillCoolTime` | 已接入 | game/src/jobs/fighter/striker/status/mod.rs → endSkillCoolTime | 区别 A1247 | 4DB590 控制者才执行 561F10 及关联锁定。负一通知由接收端直达技能表，训练场归零单独处理。 |
| [A237](index.html#A237) | `IRDCharacter.addSkillLevelAppendage` | 未定位 | — | 区别 A248 | 临时技能等级调整已有来源与还原路径，未定位三参附加的来源、等级和寿命约定。 |
| [A238](index.html#A238) | `IRDCharacter.isSkillClassType` | 已接入 | game/src/jobs/mage/elementalist/skills/mod.rs → isSkillClassType | 无 | 72DA60 和 72DAA2 比较 +70，6D9240 念气分支与元素精通共用实例分类。缺列不借技能面板的默认分类。 |
| [A240](index.html#A240) | `CNRDSkill.isExcutableState` | 角色分派 | game/src/character/runtime.rs → refresh | 区别 A1167 全体允许 | 当前状态与职业取消阶段决定，未证实技能独立查询。 |
| [A241](index.html#A241) | `CNRDSkill.isInCoolTime` | 已接入 | game/src/character/player_skill_environment.rs → isInCoolTime | 区别 A1247 开场 | 负一恒冷却，其他时长比较绝对结束时间。 |
| [A242](index.html#A242) | `CNRDSkill.setSealActiveFunction` | 已接入 | game/src/skill/commands.rs → setSealActiveFunction | 无 | 只在 [seal enable] 允许时改变功能位。 |
| [A243](index.html#A243) | `CNRDSkill.isSealActiveFunction` | 已接入 | game/src/skill/commands.rs → isSealActiveFunction | 无 | 功能封印在 +338，不能替代指令封印。 |
| [A244](index.html#A244) | `CNRDSkill.resetCurrentCoolTime` | 训练场 | client/src/dungeon/training.rs → resetCurrentCoolTime | 区别 A1247 开场 | 训练场只清正剩余时间。负一锁定另走 561F10。 |
| [A245](index.html#A245) | `CNRDSkill.getSpendMp` | 已接入 | game/src/character/player_skill_environment.rs → getSpendMp | 无 | 余额检查和扣除两次求值，保留临时折扣与截断。 |
| [A246](index.html#A246) | `CNRDSkill.isSealFunction` | 已接入 | game/src/skill/commands.rs → isSealFunction | A1144 指令匹配 | 核对 60 的 +330，指令封印仍允许快捷键。 |
| [A247](index.html#A247) | `CNRDSkill.getFeatureSkill` | 未定位 | — | 无 | 无同版特性技能关联证据，不以学习前置或关联冷却替代。 |
| [A248](index.html#A248) | `CNRDSkill.setLevel` | 已接入 | game/src/skill.rs → setLevel | A1049 只读生效值 | 60 分开保存学习值、穿戴结果及生效值，拒套 0627 等级记录。 |
| [A249](index.html#A249) | `CNRDSkill.getMySkill` | 局部 | game/src/skill/manager.rs → GetSkill | A1096 显式角色 | 只核对所属角色查询，不引入全局本机角色。 |
| [A250](index.html#A250) | `CNRDSkill.getCoolTime` | 已接入 | game/src/character/player_skill_environment.rs → getCoolTime | 区别 A1247 开场 | 计算时长，按武器、指令、所有者及属性顺序修正。 |
| [A251](index.html#A251) | `CNRDSkill.setCommandEnable` | 已接入 | game/src/character/skill_availability.rs → setCommandEnable | A1146 写实际记录 | 状态允许位与封印合取，保留锁存。 |
| [A254](index.html#A254) | `CNRDAnimation.GetFrameStartTime` | 已接入 | game/src/global/animation.rs → clock.GetFrameStartTime | A1040 | AD6F00 累加目标帧之前的延迟，乘百与除速分别截断。负索引归零，超过末尾取全段。 |
| [A255](index.html#A255) | `CNRDAnimation.GetCurrentFrame` | 已接入 | game/src/dungeon/battle/grab.rs → GetCurrentFrame | 区别 A1044 | 48F4A0 仅未选帧时调用 ADABE0。夹持和区域命中需要该行为。只读 current_frame 查询保持无副作用。 |
| [A256](index.html#A256) | `CNRDAnimation.addLayerAnimation` | 局部 | game/src/jobs/gunner/launcher/laser/mod.rs → AddLayerAnimation | A1312 | 武器层由 ADE670 回卷并继承速度，列表顺序和所有权分别在角色缓存及附层列表处理。未确认任意布尔组合。 |
| [A257](index.html#A257) | `CNRDAnimation.GetCurrentFrameIndex` | 已接入 | game/src/global/animation.rs → clock.GetCurrentFrameIndex | A1044，区别 A1015 | 实例索引未选时空，动作快照为负一。此读取不执行 Proc。 |
| [A258](index.html#A258) | `CNRDAnimation.getDelaySum` | 局部 | game/src/global/animation.rs → scaled_duration_ms | A1038 | 60 AD8630、AD8720 覆盖整段声明和折速时长。0627 10866F0 的真分支从当前帧开始，不能解释成是否折速。 |
| [A259](index.html#A259) | `CNRDAnimation.getDelaySum` | 缺对应入口 | — | 区别 A1038、A1040 | 0627 1085750 累加含终帧区间。AD6F00 的前缀及 AD8630 的整段循环均不能直接替代，未证实相同受体和越界约定。 |
| [A260](index.html#A260) | `CNRDAnimation.setImageRate` | 已接入 | game/src/jobs/gunner/ranger/hawk/mod.rs → setImageRate | 无 | AD7B20 同步帧图像横纵系数，当前实现把倍率保存在实例供所有帧绘制读取，负横轴保留，命中框不变。 |
| [A261](index.html#A261) | `CNRDAnimation.resizeAbsolute` | 局部 | game/src/animation.rs → resizeAbsolute | 无 | ADDC40 按当前与目标值调整框。动作在原始数据上等比重算，未证实非等比的所有框舍入。 |
| [A262](index.html#A262) | `CNRDAnimation.SetPause` | 已接入 | game/src/global/animation.rs → clock.SetPause | A1061，区别 A1059 | ADAF80 先推进后变暂停，恢复时保留循环与时钟。对象停顿另走状态层。 |
| [A263](index.html#A263) | `CNRDAnimation.IsPause` | 已接入 | game/src/global/animation.rs → clock.IsPause | A1062 | 只查询动画实例暂停标志。对象部分停顿与完全停顿不混入。 |
| [A264](index.html#A264) | `CNRDAnimation.setRGBA` | 局部 | — | 区别屏幕闪光 | AD79D0 按掩码写 RGBA 并递归子层，单独颜色或透明度缺少相同的合成与传播规则。 |
| [A265](index.html#A265) | `CNRDAnimation.isLoop` | 已接入 | game/src/animation.rs → isLoop | 无 | 实例取共享片段循环标志，保留帧内局部循环。 |
| [A266](index.html#A266) | `CNRDAnimation.Proc` | 已接入 | game/src/animation.rs → Proc | A1043 到 advance | 显示与动作共用时钟检查和切帧，动作另外收集事件。 |
| [A267](index.html#A267) | `CNRDAnimation.setEnd` | 已接入 | game/src/animation.rs → setEnd | 区别 A1071 | ADE024 空 ACT 和实例结束共用标志。直接写结束位不会回卷或重新选帧。 |
| [A268](index.html#A268) | `CNRDAnimation.IsEnd` | 已接入 | game/src/global/animation.rs → clock.IsEnd | A1071 | 读取播放结束位。保留末帧的在场附层仍能绘制。 |
| [A269](index.html#A269) | `CNRDAnimation.setImageRateFromOriginalOnlyChild` | 缺对应入口 | — | 区别 A260 | 只改子层且取原倍率，角色缓存和自有附层不同，未找到同版恢复来源与遍历范围。 |
| [A270](index.html#A270) | `CNRDAnimation.setCurrentEffect` | 未定位 | — | 区别 A24 | 绘制器读已有帧效果，不能证明任意运行时效果参数能传播到附层。 |
| [A271](index.html#A271) | `CNRDAnimation.setCurrentEffectNoChild` | 未定位 | — | 区别 A270 | 仅改主层效果的变更时机未证实，不能从绘制路径反推写入协议。 |
| [A272](index.html#A272) | `CNRDAnimation.setImageRateFromOriginal` | 缺对应入口 | — | 区别 A261 | 按原始图像倍率不必改框，不能以等比动作调整替代。 |
| [A273](index.html#A273) | `CNRDAnimation.setCustomClipArea` | 缺对应入口 | — | 无 | 屏幕裁剪无每实例持续区间和子层继承信息，未接入渲染器的通用裁剪栈。 |
| [A274](index.html#A274) | `CNRDAnimation.getAnimationOwner` | 未定位 | — | 无 | 共享片段不拥有游戏对象，活动实例的属主种类和有效期未证实。 |
| [A275](index.html#A275) | `CNRDAnimation.removeLayerAnimation` | 已接入 | game/src/jobs/gunner/launcher/heavy/mod.rs → removeLayerAnimation | 区别 A1056 | 6FD8D0 → ADB0B0 以节点 +10 实例匹配。角色缓存只解除该实例，保留时钟和同号邻层。销毁由拥有者负责。 |
| [A276](index.html#A276) | `CNRDAnimation.removeLayerAnimation` | 已接入 | game/src/passive_object/kalla.rs → removeLayerAnimation | 区别 A1056 | ADB150 和 4B4441 比较节点 +8 的有符号层号，连续同号全移除。拥有型附层保留其余顺序。不是数组下标。 |
| [A277](index.html#A277) | `CNRDAnimation.setRangeLoopCount` | 局部 | — | 区别 A278 | ADAB10 证实局部循环递减和重新装入，未证实带布尔的外部强制写入语义。 |
| [A278](index.html#A278) | `CNRDAnimation.getRangeLoopCount` | 已接入 | game/src/animation.rs → getRangeLoopCount | 无 | ADAB10 局部循环读剩余次数，保留未装入负一，不与整段循环布尔合并。 |
| [A279](index.html#A279) | `CNRDAnimation.setLoop` | 局部 | — | 区别 A265 | ADB651 在加载阶段写全局循环位。dungeon/battle.rs 在创建前改片段，未证实播放中改写的回卷规则。 |
| [A280](index.html#A280) | `CNRDAnimation.getLastAlsObject` | 未定位 | — | 无 | ALS 附层和最后创建对象不是同一受体，未找到保存最近对象的原始槽位和销毁处理。 |
| [A281](index.html#A281) | `CNRDAnimation.getCurrentTime` | 沿用 | game/src/animation.rs → elapsed_time | A1039 动画经过时间 | 取动画时钟，暂停和恢复不读取墙钟。 |
| [A282](index.html#A282) | `CNRDAnimation.getDelayBySpeedRate` | 已接入 | game/src/animation.rs → getDelayBySpeedRate | 无 | 切帧按速度换算有符号延迟，保留逐帧截断与反向播放。 |
| [A283](index.html#A283) | `CNRDAnimation.applyBoundingBoxRate` | 局部 | game/src/dungeon/battle.rs → scale_boxes | 无 | 动作预处理会同时缩放攻受框，缺播放中按倍率应用的具体坐标系和复位依据。 |
| [A284](index.html#A284) | `CNRDAnimation.setCurrentFrame` | 已接入 | game/src/global/animation.rs → clock.setCurrentFrame | A1045，区别 A1046 | ADA280 选帧，同帧不重发。按时刻定位另重建已过时间。 |
| [A285](index.html#A285) | `CNRDAnimation.setCurrentFrameWithChildLayer` | 缺对应入口 | — | 区别 A284 | 切当前帧、按时刻定位和独立附层推进各自存在，未证实子层短于主层时的行为。 |
| [A286](index.html#A286) | `CNRDAnimation.setSpeedRate` | 已接入 | game/src/jobs/player.rs → setSpeedRate | 区别 A1061 | ADE170 运行中换速按旧新比例换算。初装速度另走 set_speed，附层仅在挂接时继承。 |
| [A287](index.html#A287) | `CNRDAnimation.setEffectLayer` | 缺对应入口 | — | 区别地图图层 | AD7F30 按参数在 +12C 创建或释放特效层。地图排序和普通附层无法证明相同的创建参数及寿命。 |
| [A288](index.html#A288) | `CNRDAnimation.setFrameDelay` | 局部 | game/src/passive_object/spitfire_napalm.rs → setFrameDelay | 共用 SetFrameDelayTime | 698A98 写首帧，4DBD90 按共同帧数同步。先校验再分离共享片段，未推定脚本布尔等于复制所有层。 |
| [A289](index.html#A289) | `CNRDAnimation.setCurrentRotate` | 局部 | game/src/global/animation.rs → setCurrentRotate | SetfRotateAngle 和 AddfRotateAngle | AD7AA0 处理角差和附层传播。当前只合并单实例弧度写入，未移植附层差量阈值。 |
| [A290](index.html#A290) | `CNRDAnimation.setNeverApplyAnotherPlayersEffectAlphaRate` | 未定位 | — | 区别 A291 | 缺永久忽略其他玩家特效透明度的实例标志及原版覆盖顺序。 |
| [A291](index.html#A291) | `CNRDAnimation.setIsApplyAnotherPlayersEffectAlphaRate` | 未定位 | — | 区别 A290 | 未证实临时参与其他玩家透明度合成的时机。一般 alpha 写入无玩家关系。 |
| [A292](index.html#A292) | `CNRDAnimation.resize` | 局部 | game/src/dungeon/battle.rs → scale_boxes | 区别 A261 | ADDAC0 对现有值相乘。已有片段预处理，缺实例连续相乘及图像和框同步约束。 |
| [A293](index.html#A293) | `CNRDAnimation.resizeWithChild` | 局部 | game/src/dungeon/battle.rs → set_action_size | 区别 A292 | 5ABAD0 到 AE377F、AE3793 和 ADDC40 包含子层。现有动作只调整持有的实例，未覆盖任意嵌套。 |
| [A294](index.html#A294) | `CNRDAnimation.isBoolArray` | 未定位 | — | 无 | 未证实布尔数组存储、索引范围与加载时机，不能以帧事件位代替。 |
| [A295](index.html#A295) | `CNRDAnimation.setBoolArray` | 未定位 | — | 区别 A294 | 缺布尔数组写后消费者及越界处理，不新增镜像标志。 |
| [A296](index.html#A296) | `CNRDAnimation.setAttackBoundingBoxSizeRate` | 缺对应入口 | — | 区别 A283 | 攻击框专用倍率不等同于双向框同时缩放或直接换框，未证实恢复和累积行为。 |
| [A297](index.html#A297) | `CNRDAnimation.getLayerAnimation` | 已接入 | game/src/passive_object/mage/dark.rs → getLayerAnimation | 区别 A1057 | AD6FA0 按有符号层号返回首个节点的实例，未命中为空。全局按列表位置读取。 |
| [A298](index.html#A298) | `CNRDAnimation.setAutoLayerWorkAnimationAddSizeRate` | 未定位 | — | 无 | 缺自动附层新增时继承的倍率来源与生效范围，未套用所有子层变换。 |
| [A299](index.html#A299) | `CNRDAnimation.getRealImageSize` | 局部 | game/src/animation/bounds.rs → GetAniRealImageSize | A1054 | AD61F0 按裁剪、偏移、缩放和翻转求边距。复用现有像素范围，未证实脚本可空帧的默认值和布尔各分支。 |
| [A307](index.html#A307) | `CNRDParticleCreater.getParticleInfo` | 局部 | game/src/particle_scene.rs → getParticleInfo | 区别 A1344 | 450D20 返回当前发射器参数块。相机原点和范围读取已有实例，资源解析和可写原始指针不等价。 |
| [A308](index.html#A308) | `CNRDParticleCreater.SetPos` | 已接入 | game/src/global/particle.rs → emitter.SetPos | A1067 | 450D40 三轴覆盖下批发射原点，不改变已生成粒子。继续由粒子场景维护已发射实例。 |
| [A310](index.html#A310) | `CNRDObjectParticleCreater.Restart` | 局部 | game/src/global/particle.rs → emitter.Restart | A1069 | 456910 重启发射时钟，已有粒子保留。当前以绝对时刻初始化，0627 任意起始偏移未证实。底层 Emitter 的 restart 不是动作发射器。 |
| [A312](index.html#A312) | `CNRDPassiveObject.getState` | 已接入 | game/src/passive_object/grenade.rs → getState | A1211，区别 A1010 角色 | 只取接收状态，未收到保持空值，不能由当前动作推导。 |
| [A313](index.html#A313) | `CNRDPassiveObject.setState` | 局部 | game/src/passive_object/lifecycle.rs → receive_action_state | 区别 A1307 | 942C54 → 4AA9E0 接收后分派状态，额外参数由具体物件在进入前消费。未统一脚本的两个布尔开关。 |
| [A314](index.html#A314) | `CNRDPassiveObject.getTopCharacter` | 缺对应入口 | — | 区别 A1210 和 A318 | 4AA393 在创建时保存所属角色。当前 owner 是场景归属，master 是直接来源，不能对怪物、地图及间接来源通用。 |
| [A315](index.html#A315) | `CNRDPassiveObject.getPassiveObjectIndex` | 缺对应字段 | — | 区别 A1211 | D11AD4 +3C 取 4ADF78 写入的 +874 请求号。只有 definition.index 的实例无法区分请求号和另选模板。 |
| [A316](index.html#A316) | `CNRDPassiveObject.getObjectIndex` | 缺对应字段 | — | 区别 A1211 | D68964 同槽也取 +874。怪物 DF48A4 同槽读 +1D8，不能从其实现推断请求号，保留两条登记。 |
| [A317](index.html#A317) | `CNRDPassiveObject.getDefaultAttackInfo` | 已接入 | game/src/passive_object.rs → getDefaultAttackInfo | A1116 | 4AC2FA 读定义默认攻击，4AC303 安装本次副本。ACT 默认表优先，额外攻击查表和运行时倍率分开。 |
| [A318](index.html#A318) | `CNRDPassiveObject.getParent` | 已接入 | game/src/passive_object/room_follow.rs → getParent | A1211 经所属物件筛选 | 只取当前直接父对象，过房重绑后不返回旧父。 |
| [A326](index.html#A326) | `BoundingBox.isZero` | 未定位 | — | 无 | 碰撞求交有退化边界，无法判断脚本零框检验比较尺寸还是六分量。 |
| [A327](index.html#A327) | `BoundingBox.getCenterXPos` | 沿用 | game/src/collision.rs → GetCenterXPos | A1212 | 4FF050 已核对 X 轴单精度半宽和截断，保留已有中心计算。未证明脚本所有浮点输入约定。 |
| [A328](index.html#A328) | `BoundingBox.getCenterYPos` | 局部 | game/src/collision.rs → axis_center | 无 | 现有 Y 轴由同一中心计算取得，尚无独立 Y 读取原址，未把命中点的纵深替代为几何中心。 |
| [A329](index.html#A329) | `BoundingBox.getCenterZPos` | 沿用 | game/src/collision.rs → GetCenterZPos | A1213 | 4FF0B0 取 Z 轴高度中心，由 CollisionBox 共享半长和截断，未证实脚本受体布局。 |
| [A331](index.html#A331) | `AttackInfo.setAttackType` | 已接入 | game/src/global/attack.rs → setAttackType | A1174 | 只改当前攻击类型，保留元素、武器和受击反应字段。 |
| [A332](index.html#A332) | `AttackInfo.isValidElement` | 已接入 | game/src/combat/character_damage.rs → isValidElement | 无 | 472480、936650 区分四有效属性和无属性，按当前攻击逐项查。 |
| [A334](index.html#A334) | `AttackInfo.setElement` | 已接入 | game/src/dungeon/battle/vilmark.rs → setElement | 无 | 85852B 替换元素集合，装备额外元素继续保留并集。 |
| [A347](index.html#A347) | `IRDAppendage.setValid` | 局部 | game/src/action/appendage.rs → expired | 无 | 能力变化在管理器更新时移除，无额外失效位，不模拟手工失效。 |
| [A348](index.html#A348) | `IRDAppendage.isValid` | 局部 | game/src/action/appendage.rs → remaining | 无 | 仅核对换房与状态栏的期限判断，不能视作任意附加有效位。 |
| [A349](index.html#A349) | `IRDAppendage.setPause` | 缺对应入口 | — | 区别动画暂停 | 578E30 先比较实例 +51 再切换 +8 计时器。当前 ACT 由受体时刻推进，无独立请求方，不能用统一暂停覆盖所有效果。 |
| [A350](index.html#A350) | `IRDAppendage.isPause` | 缺对应字段 | — | 区别 A349 | 4712C0 只查询 +51。未见独立实例暂停标志的 Rust 业务读取，未拿角色完全暂停充当该位。 |
| [A351](index.html#A351) | `IRDAppendage.getParent` | 角色持有 | game/src/character/runtime.rs → appendages.Append | A996 受体 | 容器由挂接受体持有，来源单独保存在实例中，不能互换。 |
| [A352](index.html#A352) | `IRDAppendage.getSource` | 局部 | game/src/action/appendage.rs → getSource | A1341 按来源精确撤销 | 仅核对 ACT 能力变化。非角色来源换房清引用，定时效果继续。 |
| [A353](index.html#A353) | `IRDAppendage.getAppendageInfo` | 局部 | game/src/action/appendage.rs → AppendageInfo::new | 无 | 4A2350 返回实例 +4 配置。现有组合仅存计时相关数据，不导出可写指针或推定完整配置结构。 |
| [A354](index.html#A354) | `IRDAppendage.setAppendCauseSkill` | 未定位 | — | 区别 A352 | ACT 来源 Key 和技能来源四参不同，没有职业号、技能号、等级与槽顺序的同版依据。 |
| [A355](index.html#A355) | `IRDAppendage.getTimer` | 局部 | game/src/action/appendage.rs → elapsed | 区别 A1335 | 按实例起点求经过时间，未暴露脚本计时器对象或独立暂停。 |
| [A357](index.html#A357) | `CNChangeStatus.clearParameter` | 局部 | game/src/action/appendage.rs → set_classified_change | 区别 RemoveChangeStatus | 477210 清参数表，现有空列表会卸来源和类别对应的投影，没有独立可变的挂接前实例。 |
| [A358](index.html#A358) | `CNChangeStatus.addParameter` | 局部 | game/src/action/appendage.rs → set_classified_change | 无 | 5B3D30 追加能力、百分号、数值三元组。ACT 和原生投影整表装入，不把替换等同追加。 |
| [A361](index.html#A361) | `CNSimpleChangeStatus.Append` | 局部 | game/src/character/runtime.rs → appendages.Append | 区别 A362 | 5B5FC0 到 578F40 挂接受体。ACT 以来源标识和受体容器分离，没有证实双对象缺省参数。 |
| [A362](index.html#A362) | `CNSimpleChangeStatus.Append` | 局部 | game/src/character/runtime.rs → appendages.Append | 区别 A361 | 已有来源与受体以及显式配置的期限，未证明额外整数究竟为类别还是时长。 |
| [A363](index.html#A363) | `CNSimpleChangeStatus.Append` | 局部 | game/src/action/appendage.rs → set_classified_change | 区别 A362 | 已分类别保留原生属性来源，未证实两个整数和可空父附加的释放、图标与替换顺序。 |
| [A364](index.html#A364) | `CNSimpleChangeStatus.AddChangeStatus` | 局部 | game/src/action/appendage.rs → set_classified_change | 区别 A358 | 5B3D30 是共同属性行写入。现有结构复用 ChangeStatus，未证明独立简单实例的构建顺序。 |
| [A369](index.html#A369) | `CNAuraMasterAttract.setAttractionInfo` | 未定位 | — | 区别普通牵引 | ACT Pull 按速度、锚点和通行判断，未定位光环四参语义、目标取得和刷新顺序。 |
| [A372](index.html#A372) | `CNFlashScreen.fadeOut` | 已接入 | game/src/jobs/player.rs → fadeOut | 区别 A1130、A1131 | 652870 尚未进入第三段才跳到消退，重复通知不延长，强制注销分支仍在容器处理。 |
| [A380](index.html#A380) | `CNImagePackEx.GetImage` | 局部 | client/src/assets.rs → image.resolve | 无 | 复用 IMG 帧查找和引用解析，超界错误由资源调用者处理。 |
| [A382](index.html#A382) | `CNRDMap.recalcAStarAttributesByMovableObject` | 未定位 | — | 无 | 通行网格刷新不证明按特定可移动被动对象、布尔更新 A* 属性的时机，暂不引入第二份网格。 |
| [A384](index.html#A384) | `CNRDStage.getCurrentMapXPos` | 未定位 | — | 区别 GetMapIndex | 房间资源号不是地下城布局横坐标。未证实分支、传送和出入口的坐标基准。 |
| [A385](index.html#A385) | `CNRDStage.getCurrentMapYPos` | 未定位 | — | 区别 A384 | 地图资源号与布局纵坐标分离，未定位楼层切换时选取当前格的原版读取。 |
| [A386](index.html#A386) | `CNRDStage.getMainControl` | 未定位 | — | 无 | 客户端场景和控件持有关系未证明关卡主控件的存活范围，未在游戏层引入界面引用。 |
| [A388](index.html#A388) | `IRDAICharacter.setSummonMaster` | 构造期 | game/src/dungeon/battle/summon.rs → from_summon_in_mode | 区别 A389 | 9452B6、4CDF00 召唤保存来源与创建时间，DF1044、DF389C 的 +378 与控制席 +344 不同。未支持任意时机换召唤者。 |
| [A389](index.html#A389) | `IRDAICharacter.setMaster` | 已接入 | game/src/dungeon/battle/control.rs → a.setMaster | 区别 A388 | DF1044、DF389C 先比较控制者。换主清理旧运动、键盘、未发消息和反应，不改生命与来源。项目席位映射不代表原版完整虚表布局。 |
| [A390](index.html#A390) | `IRDAICharacter.setMaster` | 已接入 | game/src/dungeon/battle/summon.rs → a.setMaster | 同 A389 | 重复登记单列。召唤传入实际发送席，和地图安装使用同一换主入口，重复交接不清空已有输入。 |
| [A391](index.html#A391) | `IRDAICharacter.setAICharacterIndex` | 构造期 | game/src/global/object.rs → from_scripts_in_mode | 无 | 7A2940 初始化时按模板装载。保留 MapMonster 中的索引，未找到存活中重设模板的消费者。 |
| [A392](index.html#A392) | `IRDAICharacter.isAICharacter` | 局部 | — | 区别 A1270 | 原 DF1044、DF389C 查 +3118 非零，A1270 查角色 AI 修正器。不能把二者当成同一个助手或保证掉落查询完全相同。 |
| [A393](index.html#A393) | `IRDAICharacter.getAICharacterIndex` | 已接入 | game/src/dungeon/battle/ai.rs → getAICharacterIndex | 无 | 438C40 取模板号供场景快照和深渊派对。网络对象号、玩家号和模板号各自保留。 |
| [A394](index.html#A394) | `IRDAICharacter.setMapOriginalAICharacter` | 缺对应字段 | — | 无 | 494FFA 在地图 APC 设置 +3188。无召唤记录还可能是其他创建来源，不能由 summoned.is_none 直接反推。 |
| [A413](index.html#A413) | `stBinaryData.getSize` | 脚本适配 | — | 无对应 VM 入口 | 脚本游标长度无独立消费者。报文长度由具体协议编码后计算。 |
| [A414](index.html#A414) | `stBinaryData.writeBool` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。 |
| [A415](index.html#A415) | `stBinaryData.writeByte` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。 |
| [A416](index.html#A416) | `stBinaryData.writeWord` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。 |
| [A417](index.html#A417) | `stBinaryData.writeDword` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。 |
| [A418](index.html#A418) | `stBinaryData.writeFloat` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲追加值。60 的写入宽度由协议逐字段定义，不引入跨技能共享游标。 |
| [A419](index.html#A419) | `stBinaryData.readBool` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。 |
| [A420](index.html#A420) | `stBinaryData.readByte` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。 |
| [A421](index.html#A421) | `stBinaryData.readWord` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。 |
| [A422](index.html#A422) | `stBinaryData.readDword` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。 |
| [A423](index.html#A423) | `stBinaryData.readFloat` | 脚本适配 | — | 无对应 VM 入口 | 脚本缓冲读值。60 在具体包的解码器中检查余量与截断，未推断 VM 越界返回。 |
| [A425](index.html#A425) | `CSQCommonVarlist.get_vector` | 脚本适配 | — | 无对应 VM 入口 | 整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。 |
| [A426](index.html#A426) | `CSQCommonVarlist.clear_vector` | 脚本适配 | — | 无对应 VM 入口 | 整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。 |
| [A427](index.html#A427) | `CSQCommonVarlist.push_vector` | 脚本适配 | — | 无对应 VM 入口 | 整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。 |
| [A428](index.html#A428) | `CSQCommonVarlist.set_vector` | 脚本适配 | — | 无对应 VM 入口 | 整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。 |
| [A429](index.html#A429) | `CSQCommonVarlist.size_vector` | 脚本适配 | — | 无对应 VM 入口 | 整数向量的下标、追加及清空属于脚本实例。05h 的参数由每个请求单独持有。 |
| [A430](index.html#A430) | `CSQCommonVarlist.get_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A431](index.html#A431) | `CSQCommonVarlist.set_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A432](index.html#A432) | `CSQCommonVarlist.clear_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A433](index.html#A433) | `CSQCommonVarlist.push_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A434](index.html#A434) | `CSQCommonVarlist.is_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A435](index.html#A435) | `CSQCommonVarlist.get_obj_vector_index` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A436](index.html#A436) | `CSQCommonVarlist.remove_obj_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A437](index.html#A437) | `CSQCommonVarlist.get_ani_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画向量不等同于动作缓存、附层号和可销毁附层列表。 |
| [A438](index.html#A438) | `CSQCommonVarlist.set_ani_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画向量不等同于动作缓存、附层号和可销毁附层列表。 |
| [A439](index.html#A439) | `CSQCommonVarlist.clear_ani_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画向量不等同于动作缓存、附层号和可销毁附层列表。 |
| [A440](index.html#A440) | `CSQCommonVarlist.push_ani_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画向量不等同于动作缓存、附层号和可销毁附层列表。 |
| [A441](index.html#A441) | `CSQCommonVarlist.get_timer_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本计时向量与单个 CNTimer 的时间推进为不同职责。 |
| [A442](index.html#A442) | `CSQCommonVarlist.clear_timer_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本计时向量与单个 CNTimer 的时间推进为不同职责。 |
| [A443](index.html#A443) | `CSQCommonVarlist.push_timer_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本计时向量与单个 CNTimer 的时间推进为不同职责。 |
| [A444](index.html#A444) | `CSQCommonVarlist.GetAnimationMap` | 脚本适配 | — | 无对应 VM 入口 | 命名动画及粒子缓存没有同版的按键复用和释放约定。 |
| [A445](index.html#A445) | `CSQCommonVarlist.GetparticleCreaterMap` | 脚本适配 | — | 无对应 VM 入口 | 命名动画及粒子缓存没有同版的按键复用和释放约定。 |
| [A446](index.html#A446) | `CSQCommonVarlist.get_obj_vector_size` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象向量涉及身份、次序与移除，不能用世界容器位置代替引用。 |
| [A447](index.html#A447) | `CSQCommonVarlist.GetAppendageMap` | 脚本适配 | — | 无对应 VM 入口 | 附加命名表的存活性不由来源 Key 或能力类别决定。 |
| [A448](index.html#A448) | `CSQCommonVarlist.PushAppendageMap` | 脚本适配 | — | 无对应 VM 入口 | 附加命名表的存活性不由来源 Key 或能力类别决定。 |
| [A449](index.html#A449) | `CSQCommonVarlist.get_ct_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本 ct 向量的所有权未定位，不用 IntervalTimer 的事件队列替代。 |
| [A450](index.html#A450) | `CSQCommonVarlist.clear_ct_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本 ct 向量的所有权未定位，不用 IntervalTimer 的事件队列替代。 |
| [A451](index.html#A451) | `CSQCommonVarlist.push_ct_vector` | 脚本适配 | — | 无对应 VM 入口 | 脚本 ct 向量的所有权未定位，不用 IntervalTimer 的事件队列替代。 |
| [A452](index.html#A452) | `CSQCommonVarlist.setBool` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A453](index.html#A453) | `CSQCommonVarlist.setInt` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A454](index.html#A454) | `CSQCommonVarlist.setFloat` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A455](index.html#A455) | `CSQCommonVarlist.setObject` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象槽可按碰撞、活动类型读取，不能将 Rust 对象标识当指针。 |
| [A456](index.html#A456) | `CSQCommonVarlist.setAppendage` | 脚本适配 | — | 无对应 VM 入口 | 脚本附加引用未见与来源卸载和换房相同的引用保活规则。 |
| [A457](index.html#A457) | `CSQCommonVarlist.getAppendage` | 脚本适配 | — | 无对应 VM 入口 | 脚本附加引用未见与来源卸载和换房相同的引用保活规则。 |
| [A458](index.html#A458) | `CSQCommonVarlist.getBool` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A459](index.html#A459) | `CSQCommonVarlist.getInt` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A460](index.html#A460) | `CSQCommonVarlist.getFloat` | 脚本适配 | — | 无对应 VM 入口 | 脚本布尔、整数和浮点槽分别检查读写签名。Rust 直接持有具名字段。 |
| [A461](index.html#A461) | `CSQCommonVarlist.getObject` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象槽可按碰撞、活动类型读取，不能将 Rust 对象标识当指针。 |
| [A462](index.html#A462) | `CSQCommonVarlist.getCollision` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象槽可按碰撞、活动类型读取，不能将 Rust 对象标识当指针。 |
| [A463](index.html#A463) | `CSQCommonVarlist.getActive` | 脚本适配 | — | 无对应 VM 入口 | 脚本对象槽可按碰撞、活动类型读取，不能将 Rust 对象标识当指针。 |
| [A464](index.html#A464) | `CSQCommonVarlist.setAnimation` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画指针独立于 Rust 共享片段和可变播放实例。 |
| [A465](index.html#A465) | `CSQCommonVarlist.getAnimation` | 脚本适配 | — | 无对应 VM 入口 | 脚本动画指针独立于 Rust 共享片段和可变播放实例。 |
| [A466](index.html#A466) | `CSQCommonVarlist.deletePointer` | 脚本适配 | — | 无对应 VM 入口 | 脚本裸指针释放不等于移除已发射粒子，所有者离场由持有容器处理。 |
| [A469](index.html#A469) | `CNSquirrelPassiveObject.setShake` | 局部 | game/src/passive_object.rs → SetMyShake | A1124、A1125 | ACT 的 Shake 交场景 CameraShake。未证实可指定任意目标的脚本重载及空受体分支。 |
| [A470](index.html#A470) | `CNSquirrelPassiveObject.isMyControlObject` | 已接入 | game/src/dungeon/battle/object_hit.rs → isMyControlObject | A1026 的被动对象受体 | 4A9980 上级控制归属由创建与场景更新解析。命中、接收过滤沿用单一 remote 和独立控制覆盖，不用创建者身份推断。 |
| [A471](index.html#A471) | `CNSquirrelPassiveObject.covercreateFlash` | 未定位 | — | 区别 A1130、A1131 | 未找到对应 cover 的渲染层、混色及遮挡次序，不能按持续时间参数映射普通闪屏。 |
| [A472](index.html#A472) | `CNSquirrelPassiveObject.getCreator` | 沿用 | game/src/passive_object/lifecycle.rs → getParent | 同 A318 | 43ED20 返回 +528 直接创建来源。销毁后继、父位置和 ACT 快照使用同一标识，重绑后取当前父，不增加 getCreator 别名。 |
| [A473](index.html#A473) | `CNSquirrelPassiveObject.SetMoveParticleTime` | 缺对应入口 | — | 区别 A1052 | 93D288 读取取样块寿命，未找到同版本实例中途写入及重算结束时刻的消费者。速度端点是另一个字段。 |
| [A474](index.html#A474) | `CNSquirrelPassiveObject.SetMoveParticle` | 局部 | game/src/passive_object/at_ranger.rs → install_particle_motion | 区别 A1052 | 521F20 安装取样块。现有实例接收已解析运动和经过时间，未证实两个浮点输入的取样方式及联机编码。 |
| [A475](index.html#A475) | `CNSquirrelPassiveObject.RemoveMoveParticle` | 未定位 | — | 区别 A1077 | 运动块不是已发射的图形粒子。尚无清空运动时保留速度、重力或位置的同版证据。 |
| [A476](index.html#A476) | `CNSquirrelPassiveObject.AddObjectParticleCreater` | 局部 | game/src/passive_object/swordman_wave.rs → AddParticleObject | A1074、A1068 | 加载资源与实例持有的发射器分开，现有业务登记已建好的发射器，未证实按脚本字符串加载时的目录与缓存。 |
| [A477](index.html#A477) | `CNSquirrelPassiveObject.SetObjectParticleTime` | 局部 | game/src/passive_object/map_native.rs → RestartParticle | A1069 | 456910 重启计时并保存中心。现有物件重启用当前时刻，未接通非零发射偏移。 |
| [A478](index.html#A478) | `CNSquirrelPassiveObject.SetObjectParticlePos` | 沿用 | game/src/passive_object/exorcist_field/baekho.rs → SetCNRDObjectParticlePos | A1067 | 450D40 修改选定发射器的创建中心，不移动已生成实例。发射器由白虎流持有。 |
| [A479](index.html#A479) | `CNSquirrelPassiveObject.GetParentSkillSubState` | 未定位 | — | 区别 A480 | 未证实父对象非角色或技能子状态不存在时的返回值，父动作不能代用。 |
| [A480](index.html#A480) | `CNSquirrelPassiveObject.GetParentState` | 局部 | game/src/passive_object/lifecycle.rs → getParent | 区别 A480 与 A318 | 677A6E 另取父动作和普攻索引。ACT 快照能解析直接父标识，未统一导出父动作快照，不能借本机角色替代。 |
| [A481](index.html#A481) | `CNSquirrelPassiveObject.SetMaxHitCounterPerObject` | 未定位 | — | 区别 A109、A137 | 每个受击者的上限与清除已有接触历史不同，未证实运行时改上限是否清除已有计数。 |
| [A482](index.html#A482) | `CNSquirrelPassiveObject.FindFirstTarget` | 未定位 | — | 区别 A483 | 未证实四参数的搜索范围、候选排序和首次迭代保存位置，不能直接用最近目标。 |
| [A483](index.html#A483) | `CNSquirrelPassiveObject.FindNextTarget` | 未定位 | — | 区别 A482 | 活动对象和两个整数构成续查，缺少起点失效及跨帧迭代规则。 |
| [A486](index.html#A486) | `CNSquirrelAppendage.AddFunctionName` | 脚本适配 | — | 回调 B 表 | 脚本函数字符串配对注册。当前按受体分派有类型的效果，无动态函数名注册表。 |
| [A487](index.html#A487) | `CNSquirrelAppendage.AddEffectFront` | 未定位 | — | 区别 A488、A992 | 前层路径、实例寿命和受体绘制次序未定位。不能自动并入动作图层。 |
| [A488](index.html#A488) | `CNSquirrelAppendage.AddEffectBack` | 未定位 | — | 区别 A487、A992 | 后层相对身体的位置与效果节点销毁时机未定位。 |
| [A489](index.html#A489) | `CNSquirrelAppendage.AddChangeStatus` | 局部 | game/src/action/appendage.rs → AppendageInfo::new | A1176、A358 | 5B5FC0 应用已配置的属性行。已有 ACT 分支按来源、期限和变更表建立实例，没有脚本字符串键到 CNChangeStatus 的缓存。 |
| [A490](index.html#A490) | `CNSquirrelAppendage.getChangeStatus` | 未定位 | — | 区别 A489 | 当前按来源及属性行撤销，不能按脚本传入的字符串找回同一实例。 |
| [A491](index.html#A491) | `CNSquirrelAppendage.SetValidTime` | 构造期 | game/src/action/appendage.rs → AppendageInfo::new | 同 A17 的期限 | 5B017D、578EAD 记录和读取配置的持续时间。未证实运行中重写是否重启计时器。 |
| [A492](index.html#A492) | `CNSquirrelAppendage.setState` | 未定位 | — | 区别 A110 | 附加对象自身的状态和可选整型向量尚无对应状态机，不能走角色 05h。 |
| [A493](index.html#A493) | `CNSquirrelAppendage.isEnd` | 未定位 | — | 区别 A347 | 计时到期与结束回调顺序未证明等价，不能只以剩余时间为零判断。 |
| [A494](index.html#A494) | `CNSquirrelAppendage.GetAppendage` | 未定位 | — | 区别 A495 | 脚本路径查找并返回实例，当前 ACT 容器按来源和效果类型组织，未证实路径缓存的归属。 |
| [A495](index.html#A495) | `CNSquirrelAppendage.IsAppendAppendage` | 未定位 | — | 区别 A494 | 是否已按路径挂接与容器是否非空不同。不能用任何附加存在替代。 |
| [A496](index.html#A496) | `CNSquirrelAppendage.AppendAppendage` | 局部 | game/src/character/runtime.rs → appendages.Append | 共用 A498 挂接步骤 | 578F40 向受体挂接并另存来源，未覆盖字符串查找、类别和两个布尔参数决定的创建或复用。 |
| [A497](index.html#A497) | `CNSquirrelAppendage.RemoveAppendage` | 局部 | game/src/action/appendage.rs → RemoveChangeStatus | 区别 A496 | 579650、579D00 撤销挂接后缓存可保留。现有移除按来源和属性匹配，未提供按路径卸载缓存。 |
| [A498](index.html#A498) | `CNSquirrelAppendage.Append` | 已接入 | game/src/dungeon/battle/act.rs → appendages.Append | A361、A496 共享挂接 | 578F40、57A020 的类型化挂接由受体 Appendages 承接，来源与当前起点独立，怪物和角色共用。保留 ACT 各效果的替换条件。 |
| [A499](index.html#A499) | `CNSquirrelAppendage.Append` | 局部 | game/src/character/runtime.rs → appendages.Append | 区别 A498 | 四参多一个布尔量，未确认其对挂接或已有实例的影响。共用普通挂接，不给扩展参数虚构默认值。 |
| [A500](index.html#A500) | `CNSquirrelAppendage.AddChangeStatusAppendageID` | 未定位 | — | 区别 A489、A510 | 未查到数值 ID 对应的属性附加登记表和类别选择，不能用技能号作键。 |
| [A501](index.html#A501) | `CNSquirrelAppendage.DeleteEffectFront` | 未定位 | — | 区别 A487 | 缺少前层效果的实例列表，不能清空当前动作全部附层。 |
| [A502](index.html#A502) | `CNSquirrelAppendage.DeleteEffectBack` | 未定位 | — | 区别 A488 | 缺少后层效果的实例列表，不能同时移除前层。 |
| [A503](index.html#A503) | `CNSquirrelAppendage.DeleteAppendages` | 未定位 | — | 区别 A497 | 没有脚本附加拥有的子实例集合，受体换房和销毁的清理范围都不同。 |
| [A504](index.html#A504) | `CNSquirrelAppendage.GetFrontAnimation` | 未定位 | — | 区别 A487 | 未确认前层按创建序还是优先级查询及越界返回，不能借动作层编号。 |
| [A505](index.html#A505) | `CNSquirrelAppendage.GetBackAnimation` | 未定位 | — | 区别 A488 | 后层动画的排列和空值读取未定位，不能借前层索引。 |
| [A506](index.html#A506) | `CNSquirrelAppendage.SetSkillIndex` | 未定位 | — | 区别 A354 | 附加脚本写入的技能索引未证明等于触发原因或来源技能，未增加镜像字段。 |
| [A507](index.html#A507) | `CNSquirrelAppendage.GetSkillIndex` | 未定位 | — | 区别 A506 | 读取同一脚本字段的生命周期与无技能时返回值未证实。 |
| [A508](index.html#A508) | `CNSquirrelAppendage.getVar` | 脚本适配 | — | 区别 A509 | 无参取得实例默认的 CSQCommonVarlist。现有 ACT 附加使用各自类型化字段，不暴露通用变量表。 |
| [A509](index.html#A509) | `CNSquirrelAppendage.getVar` | 脚本适配 | — | 区别 A508 | 一参按字符串选择命名变量表。未将其与默认表或技能变量混同。 |
| [A510](index.html#A510) | `CNSquirrelAppendage.AppendAppendageID` | 未定位 | — | 区别 A498、A499 | 按 ID 挂接有独立整数和布尔参数，未证实同版查找以及重复 ID 的覆盖规则。 |
| [A511](index.html#A511) | `CNSquirrelAppendage.AddAuraMaster` | 未定位 | — | 区别 A518 | 未证实脚本键与同版光环主实例、作用范围和收回条件的对应关系。 |
| [A512](index.html#A512) | `CNSquirrelAppendage.getAuraMaster` | 未定位 | — | 区别 A511 | 没有按脚本键查询光环主实例的生命周期证据，按职业查询有效范围不能返回该对象。 |
| [A513](index.html#A513) | `CNSquirrelAppendage.GetSourceChrTarget` | 未定位 | — | 区别 A352 | 来源对象与来源角色当前选定的目标不同，切换目标后的读取时点未定位。 |
| [A514](index.html#A514) | `CNSquirrelAppendage.AddCNChangeHp` | 局部 | — | 区别 A587 | 472690、5AEEC6、5AEF65 已证实按 burn 负值、期限和累计差额请求 HP。缺少任意脚本键创建 CNChangeHp 的对应流程。 |
| [A515](index.html#A515) | `CNSquirrelAppendage.GetCNChangeHp` | 未定位 | — | 区别 A514 | 周期 HP 变化按来源保存，未定位字符串查找和重复键时返回哪个实例。 |
| [A516](index.html#A516) | `CNSquirrelAppendage.setBuffIconImage` | 未定位 | — | 区别 A517 | 现有状态栏消费受体效果图标，未证实按单个整数修改附加图标的图集选择规则。 |
| [A517](index.html#A517) | `CNSquirrelAppendage.setEnableIsBuff` | 未定位 | — | 区别 A516 | 增益分类是否影响驱散、显示或保存均缺同版写入链，不能只改图标。 |
| [A518](index.html#A518) | `CNSquirrelAppendage.AddSquirrelAuraMaster` | 脚本适配 | — | 区别 A511 | 创建带脚本回调的光环主实例。未证实与同版原生光环的参数和传播顺序相同。 |
| [A519](index.html#A519) | `CNSquirrelAppendage.getSquirrelAuraMaster` | 脚本适配 | — | 区别 A512 | 按键取脚本光环实例，当前没有脚本对象表或可返回的脚本实例。 |
| [A520](index.html#A520) | `CNSquirrelAppendage.AddHpMaxUp` | 未定位 | — | 区别 A521 | 同版已有 HP 上限属性修正，未定位专用 CNHpMaxUp 类、重复挂接与当前 HP 换算规则。 |
| [A521](index.html#A521) | `CNSquirrelAppendage.getHpMaxUp` | 未定位 | — | 区别 A520 | 无字符串到 CNHpMaxUp 实例映射。当前上限数值不足以返回专用附加实例。 |
| [A522](index.html#A522) | `CNSquirrelAppendage.GetOcularSpectrum` | 未定位 | — | 区别 A1332 | 5B9FF0 配置残影参数。角色持有实例未证明可按字符串返回同一对象。 |
| [A523](index.html#A523) | `CNSquirrelAppendage.AddOcularSpectrum` | 局部 | game/src/jobs/at_gunner/ranger/dual_blade/mod.rs → SetParameterOcularSpectrum | A1332 | 663070 创建帧快照，取样和绘制使用独立时钟，未证实按脚本键新建、复用和附加的条件。 |
| [A526](index.html#A526) | `CNOcularSpectrum.endCreateSpectrum` | 已接入 | game/src/jobs/player/state.rs → endCreateSpectrum | A1332 配置 | 5BA0E0 写入 +F5，5BA5A3 跳过取样。5BA120 同时检查停止位和存活样本数。停采不销毁旧帧，角色切换、散打、女漫游和蒂亚娜共用。 |
| [A528](index.html#A528) | `IMouse.GetLButton` | 局部 | client/src/input.rs → self.defer_button | 区别 A547 | 12907CC 为左键事件码，现有入口按消息传 down，未保留独立事件码槽。 |
| [A529](index.html#A529) | `IMouse.GetRButton` | 局部 | client/src/window.rs → right_mouse | 区别 A551 | 12907D0 为右键按下和释放事件。按消息派发，不能把右键捕获当事件码读取。 |
| [A530](index.html#A530) | `IMouse.GetXPos` | 沿用 | client/src/input.rs → self.hit_record_at | 区别 A581 | 12907C4 为逻辑指针 X。已从当前坐标命中，控件自身 X 不是指针 X。 |
| [A531](index.html#A531) | `IMouse.GetYPos` | 沿用 | client/src/input.rs → self.hit_record_at | 区别 A582 | 12907C8 为逻辑指针 Y。越窗时无坐标，不能回退为控件位置。 |
| [A532](index.html#A532) | `IMouse.SetXPos` | 缺对应入口 | — | 区别 A535 | 原单轴定位同时涉及系统指针和逻辑坐标，当前没有主动移动系统指针的消费者。 |
| [A533](index.html#A533) | `IMouse.SetYPos` | 缺对应入口 | — | 区别 A535 | 纵向系统定位不能由本地命中坐标赋值替代。 |
| [A534](index.html#A534) | `IMouse.SetPosOffset` | 局部 | client/src/window.rs → pointer_move | 无 | BCF650 有单独偏移，现有窗口换算宽屏逻辑坐标后派发，未证实独立运行时偏移写入。 |
| [A535](index.html#A535) | `IMouse.SetPosBasedOnGameWindow` | 沿用 | client/src/window.rs → pointer_move | 无 | BCF100 两轴同时写逻辑指针。现有更新还驱动拖动与编辑，保留越窗 None 处理。 |
| [A536](index.html#A536) | `IMouse.SetLButton` | 局部 | client/src/input.rs → self.mouse | 区别 A528 | 按下和释放沿区分处理。无任意整数写事件码的消费者。 |
| [A537](index.html#A537) | `IMouse.SetRButton` | 局部 | client/src/input.rs → self.right_mouse | 区别 A529 | 窗口和等待队列共用右键派发，无独立写任意码路径。 |
| [A538](index.html#A538) | `IMouse.Proc` | 局部 | client/src/window.rs → pointer_move | 无 | 原轮询设备及窗口消息，现由平台事件进入 Scene，未新增独立设备采集。 |
| [A539](index.html#A539) | `IMouse.SetPos` | 缺对应入口 | — | 区别 A535 | 原版系统光标重定位会回写逻辑坐标，未找到需要改变系统位置的 60 业务分支。 |
| [A540](index.html#A540) | `IMouse.LockMouseClick` | 沿用 | client/src/input.rs → queue_button | 无 | 94E0F4 到 BCF86E 等待时暂存左右键，沿用当前光标动作门，失焦清空。 |
| [A541](index.html#A541) | `IMouse.ReleaseMouseClick` | 沿用 | client/src/controls.rs → resume_buttons | 无 | 94E130 到 BCF950 新控件完成登记后用当前位置按入队次序派发，不把操作发给旧窗口。 |
| [A542](index.html#A542) | `IMouse.SetMouseWheelUp` | 局部 | client/src/window.rs → wheel | 无 | 平台增量直接送滚动区域，无向上一次性待消费位。 |
| [A543](index.html#A543) | `IMouse.SetMouseWheelDown` | 局部 | client/src/window.rs → wheel | 无 | 平台负增量直达滚动区域，不另行保持向下待消费位。 |
| [A544](index.html#A544) | `IMouse.SetMouseWheelDelta` | 局部 | client/src/window.rs → wheel | 无 | 12907F8 保存原始有符号高字，当前传逻辑滚动行数，未当成原始增量。 |
| [A545](index.html#A545) | `IMouse.SetMouseTask` | 未定位 | — | 无 | 未定位 60 任务编号和切换规则，不映射光标样式枚举。 |
| [A546](index.html#A546) | `IMouse.SetEnable` | 未定位 | — | 区别 A573 | 焦点和控件禁用均不能证明存在可独立关闭整个鼠标的开关。 |
| [A547](index.html#A547) | `IMouse.IsLBDown` | 已接入 | client/src/cursor.rs → self.IsLBDown | 区别 A567 | BCF6ED、BCF7BA 持续左键状态用于手形帧和可见性，独立于命中与排队事件。 |
| [A548](index.html#A548) | `IMouse.IsLBUp` | 局部 | — | 区别 A568 | 同一持续状态清零不等于单次释放，未见需独立轮询抬起状态的消费者。 |
| [A549](index.html#A549) | `IMouse.isButtonDownEvent` | 局部 | client/src/input.rs → self.defer_button | 区别 A547 | 12907DC 在消息开始清零，左右按下置位。直接消息派发无需再查一帧共享位。 |
| [A550](index.html#A550) | `IMouse.isButtonUpEvent` | 未定位 | — | 区别 A549 | 释放命中独立，未证实任意键释放的聚合事件寿命。 |
| [A551](index.html#A551) | `IMouse.IsRBDown` | 已接入 | client/src/cursor.rs → self.IsRBDown | 区别 A569 | BCF723、BCF84D 右键持续按住参与空闲时钟，右键释放捕获另由窗口处理。 |
| [A552](index.html#A552) | `IMouse.IsRBUp` | 局部 | — | 区别 A570 | 右键持续位清零未提供一次性事件，不增加与按住位重复的抬起位。 |
| [A553](index.html#A553) | `IMouse.IsUseDirectInputMouse` | 版本差异 | — | 无 | BCF654 在 DirectInput 与窗口消息间切换。当前跨平台事件层不提供 60 的 DirectInput 模式。 |
| [A554](index.html#A554) | `IMouse.IsWheelUp` | 局部 | client/src/window.rs → wheel | 区别 A542 | 原版读取并清除向上标志，当前在同一次消息内分派并消费行数。 |
| [A555](index.html#A555) | `IMouse.IsWheelDown` | 局部 | client/src/window.rs → wheel | 区别 A543 | 原版读取并清除向下标志，当前窗口没有对未消费消息作第二次轮询。 |
| [A556](index.html#A556) | `IMouse.GetEnable` | 未定位 | — | 区别 A546 | 未找到与控件禁用独立的全局鼠标可用状态读取者。 |
| [A557](index.html#A557) | `IMouse.GetMouseWheelDelta` | 缺对应字段 | — | 区别 A544 | 滚动行数不保留窗口原始有符号高字，未证实需要再次读取该值。 |
| [A558](index.html#A558) | `IMouse.GetMouseTask` | 未定位 | — | 区别 A545 | 鼠标任务与现有光标动作的枚举和回读关系未证实。 |
| [A560](index.html#A560) | `IControl.IsExist` | 局部 | — | 无 | 原 +60 检查指定子控件指针。Scene 稳定编号有效性检查不证明直接父子关系。 |
| [A561](index.html#A561) | `IControl.IsClick` | 局部 | client/src/input.rs → self.hit_record | 区别 A568 | 107F0A0 左键释放命中由按下捕获和释放时复核决定，现有消息分派不缓存全局点击编号。 |
| [A562](index.html#A562) | `IControl.IsDoubleClick` | 未定位 | — | 无 | 未证实双击的对象、时间和空间容差，不将两次点击拼接。 |
| [A563](index.html#A563) | `IControl.IsRClick` | 局部 | client/src/input.rs → self.right_mouse | 区别 A570 | 107F0A4 右键释放命中另有捕获门，原版视频控件按下即消费，不能统一到释放。 |
| [A564](index.html#A564) | `IControl.IsOver` | 已接入 | client/src/controls.rs → owner.IsOver | 无 | 107F0A8 当前命中编号。顶层命中按逆绘制顺序、存活、可见、启用与模态共同决定。数字控件和物品拖放只需匹配宿主编号。 |
| [A565](index.html#A565) | `IControl.IsOverAbsolutely` | 未定位 | — | 区别 A564 | 未证实是否忽略遮挡、父窗口或禁用，不能绕过现有模态门。 |
| [A566](index.html#A566) | `IControl.IsOverOrClick` | 局部 | client/src/input.rs → self.hit_record | 区别 A561、A563、A564 | 原版依次核对可用、悬停、左右释放编号，当前事件模式未保留两个全局释放槽。 |
| [A567](index.html#A567) | `IControl.IsLBDown` | 局部 | client/src/input.rs → self.hit_record | 区别 A547 | BC9480 左键按下同时检查控件命中与启用，光标持续按住不能替代。 |
| [A568](index.html#A568) | `IControl.IsLBUp` | 局部 | client/src/input.rs → self.hit_record | 区别 A548 | BC94B0 读 107F0B0，当前释放路径还检查捕获的组成部分。未推定与点击等价。 |
| [A569](index.html#A569) | `IControl.IsRBDown` | 局部 | client/src/input.rs → self.right_mouse | 区别 A551 | BC94D0 控件命中且右键按下，和指针持续状态分开处理。 |
| [A570](index.html#A570) | `IControl.IsRBUp` | 局部 | client/src/input.rs → self.right_mouse | 区别 A552 | BC94F0 启用并匹配右键释放，现有捕获还受模态和拖放影响。 |
| [A571](index.html#A571) | `IControl.IsDragable` | 未定位 | — | 区别 A576 | 可拖动资格和正在捕获是两种状态，未定位原版通用资格位。 |
| [A572](index.html#A572) | `IControl.IsVisible` | 已接入 | client/src/input.rs → IsVisible | A1294 写入 | BC9966 控件可见位与窗口、模态、存活分别判断。 |
| [A573](index.html#A573) | `IControl.IsEnable` | 已接入 | client/src/control_windows.rs → IsEnable | A1293 写入 | BC9970 命中时读正向启用，序列化仍用原 disabled。 |
| [A574](index.html#A574) | `IControl.IsHighlight` | 未定位 | — | 无 | 绘制悬停样式、选择和高亮分别由控件负责，未证实统一高亮位。 |
| [A575](index.html#A575) | `IControl.IsFocus` | 未定位 | — | 无 | 现有焦点含编辑器输入管理，未证实普通控件同一虚槽。 |
| [A576](index.html#A576) | `IControl.IsDrag` | 已接入 | client/src/scene.rs → IsDrag | 无 | 107F0AC 捕获编号只比较当前拖动者，移出仍保持，禁用或销毁目标时撤销。范围限目前的控件拖动。 |
| [A577](index.html#A577) | `IControl.IsDrop` | 未定位 | — | 区别 A576 | 释放拖动不代表物品提交成功，缺统一放下事件的作用域和消费者。 |
| [A578](index.html#A578) | `IControl.IsEditFocus` | 未定位 | — | 无 | 编辑焦点与输入法预编辑状态不同，不用是否正在组字代替。 |
| [A579](index.html#A579) | `IControl.IsWindowFocus` | 未定位 | — | 无 | 宿主操作系统窗口焦点不等于游戏内弹窗焦点，未推定通用焦点判断。 |
| [A580](index.html#A580) | `IControl.IsAutoMouseCheckReset` | 缺对应字段 | — | 无 | +40 控制自动重置命中和点击编号。现有命中按当前场景求值，未保存相同的持久点击编号。 |
| [A581](index.html#A581) | `IControl.SetVisible` | 已接入 | client/src/scene.rs → SetVisible | A1294 | 场景先处理页签和取消输入，再写 +10 的可见语义。 |
| [A582](index.html#A582) | `IControl.SetEnable` | 已接入 | client/src/scene.rs → SetEnable | A1293 | 场景禁用时先取消输入，BC9520 的正向布尔映射到单一禁用字段。 |
| [A583](index.html#A583) | `IControl.GetXPos` | 已接入 | client/src/input.rs → GetXPos | 区别 A1018 | BC99C8 取控件布局横坐标后叠加滚动区域偏移，不使用世界坐标。 |
| [A584](index.html#A584) | `IControl.GetYPos` | 已接入 | client/src/input.rs → GetYPos | 区别 A1019 | BC99D4 纵向滚动命中和控件可见门共用场景实例。 |
| [A585](index.html#A585) | `IControl.IsParentDrager` | 局部 | — | 无 | +68 和 +6C 涉及父控件坐标换算。现有窗口标题拖动和滚动条捕获分离，缺统一父控件标志。 |
| [A587](index.html#A587) | `IRDSQRCharacter.SendSetHpPacket` | 局部 | game/src/character/runtime.rs → request_hp | 关联 A160 | 4BE060 控制端请求保留保护和死亡门。脚本第三参数攻击来源不能由二参环境入口推定。 |
| [A588](index.html#A588) | `IRDSQRCharacter.SendSetMpPacket` | 沿用 | game/src/dungeon/battle/mp.rs → sendSetMpPacket | 共用 A164 | 角色、怪物与召唤物沿用 4BEC30 的立即或延迟请求，接收严格分离。 |
| [A589](index.html#A589) | `IRDSQRCharacter.IsGrabable` | 沿用 | game/src/dungeon/battle/attack_motion/attached.rs → IsGrabable | A1078 | +30C 先解析攻击者，再查受击者状态、冻结和防御。实参和控制权由命中环境提供，不能将可受击当可抓取。 |
| [A590](index.html#A590) | `IRDSQRCharacter.IsHoldable` | 沿用 | game/src/combat/character_hit.rs → IsHoldable | A1079 | +310 的受击检查与 +30C 抓取门独立，保留调用者需要时连续检查的顺序。 |
| [A591](index.html#A591) | `IRDSQRCharacter.GetColObjGroup` | 沿用 | game/src/global/network.rs → GetGroup | 同 A1117，经 A1239 组合 | +40 取网络域。协议和场景以域、实例组成的一对标识查找，首项不能借 +B4 类型标志替代。 |
| [A592](index.html#A592) | `IRDSQRCharacter.GetColObjId` | 未定位 | — | 参照 A1118、区别 A591 | 同一双标识第二项确实参与网络查找，尚未定位脚本取值函数及空对象返回，不能用被动对象资源号替代。 |
| [A593](index.html#A593) | `IRDSQRCharacter.GetSendState` | 沿用 | game/src/character/active_status/action.rs → getSendState | 共用 A134 | 返回待发或已发待确认状态；无请求用 Option，未推断 VM 空值。 |
| [A594](index.html#A594) | `IRDSQRCharacter.GetVectorData` | 脚本适配 | — | 无对应 VM 入口 | 脚本整数向量与已复制的状态参数分离，未证实跨次调用共用的临时表。 |
| [A595](index.html#A595) | `IRDSQRCharacter.SetCurrentAttackBackForce` | 沿用 | game/src/jobs/mage/common/melee/mod.rs → SetCurrentAttacknBackForce | A1097 | ATK 击退力由等级列写入。对象实际位移由受击方结算。 |
| [A596](index.html#A596) | `IRDSQRCharacter.SetCurrentAttackUpForce` | 沿用 | game/src/jobs/basic.rs → SetCurrentAttacknUpForce | A1098 | 浮空力字段不等于受体按重量换算后的起跳速度。 |
| [A597](index.html#A597) | `IRDSQRCharacter.GetStateTimer` | 已接入 | game/src/character/casting.rs → GetStateTimer | 同 A173、区别 A1335 | 4ED45F、BC3B90 取状态起点以来的毫秒差，按对象当前时间回绕计算，命中停顿只移动一次起点。APC 另传场景时钟的比较仍按原值。 |
| [A598](index.html#A598) | `IRDSQRCharacter.ResetStateTimer` | 已接入 | game/src/character/action_entry.rs → ResetStateTimer | 同 A597 | BC3C70、BC3BF0 重新起算。动作入口保持 reset_state_timer 条件，施法恢复分支使用同一实现，没有新增独立计时器。 |
| [A599](index.html#A599) | `IRDSQRCharacter.CreateParticleObject` | 沿用 | game/src/character/action_effects.rs → CreateParticleCreater | A1074 | 图形资源按 PTL 路径读取，动作实例有独立发射器。原生创建步骤分开表达，不将资源引用当成实例时钟。 |
| [A600](index.html#A600) | `IRDSQRCharacter.SetParticleSetPos` | 沿用 | game/src/particle_scene.rs → SetCNRDObjectParticlePos | A1067、A478 | 450D40 取已选实例重写三轴中心，不重置累计量和已发射粒子。 |
| [A601](index.html#A601) | `IRDSQRCharacter.SetParticleRestart` | 沿用 | game/src/global/particle.rs → emitter.Restart | A1069、A477 | 456910 重新起算并保存当前中心，实例时钟与模板分离。这里没有额外时间参数。 |
| [A602](index.html#A602) | `IRDSQRCharacter.SetParticleAddObject` | 局部 | game/src/jobs/gunner/spitfire/bullet/mod.rs → AddParticleObject | A1068 | 动作已登记发射器。+5C 还负责按当次时钟取样，不能把登记本身视作一次发射。 |
| [A603](index.html#A603) | `IRDSQRCharacter.CreateAddObjectParticle` | 局部 | game/src/particle_scene.rs → CreateParticle | A1076 | 复用现有图形实例的取样、创建与提交，未证明脚本按所传发射器是否还要绑定跟随。 |
| [A604](index.html#A604) | `IRDSQRCharacter.SafeDelete` | 脚本适配 | — | 无对应 VM 入口 | 脚本裸指针释放不等于移除已发射粒子，所有者离场由持有容器处理。 |
| [A605](index.html#A605) | `IRDSQRCharacter.GetLayerCurrentAnimation` | 局部 | game/src/passive_object/mage/dark.rs → getLayerAnimation | 相关 A297 | 已知按优先级查询附层的规则。物件列表有消费者，角色当前主体的 +134 子层表未完整映射。 |
| [A606](index.html#A606) | `IRDSQRCharacter.GetLayerAnimation` | 局部 | game/src/passive_object/mage/dark.rs → getLayerAnimation | 区别 A605 | 显式传入动画后才在该实例的层表比较优先级。现有独立节点查询不能替代所有 CNRDAnimation 的子表。 |
| [A607](index.html#A607) | `IRDSQRCharacter.GetLayerAnimationInfo` | 未定位 | — | 区别 A606 | 没有验证返回 ObjectAniLayer 的节点所有权、借用期限及父动画换帧后的有效性。 |
| [A608](index.html#A608) | `IRDSQRCharacter.DrawShadowLayerAnimationInfo` | 未定位 | — | 区别 A609 | 按层记录绘制投影的遮罩、相对位置及绘制通道未定位。 |
| [A609](index.html#A609) | `IRDSQRCharacter.DrawCurrentAnimationFrameShadow` | 未定位 | — | 区别 A608 | 当前动画帧的投影与普通帧绘制不同。ANI 阴影字段只证明资源属性。 |
| [A610](index.html#A610) | `IRDSQRCharacter.SetDrawLayerShadow` | 未定位 | — | 区别 A608 | 未证实开关作用于整个角色、当前动作还是其单层缓存。 |
| [A611](index.html#A611) | `IRDSQRCharacter.GetSkillLevel` | 沿用 | game/src/jobs/swordman/callbacks.rs → GetSkillLevel | A1049 | 按编号读生效等级，缺失为零。学习等级由学习与洗点路径独立读取。 |
| [A612](index.html#A612) | `IRDSQRCharacter.GetLevelData` | 局部 | game/src/global/skill.rs → skill.level_data | A1096、A1047 | 显式技能号、列号和等级。只核实实际数据读取，未加入脚本重载。 |
| [A613](index.html#A613) | `IRDSQRCharacter.GetLevelData` | 局部 | game/src/skill.rs → GetLevelData | A1047、A1049 | 两参路径缺省技能等级由实际技能提供，保留穿戴和临时修正。 |
| [A614](index.html#A614) | `IRDSQRCharacter.GetLevelData` | 缺对应入口 | — | 区别 A1047 和 A163 | 0627 BA9DE7 与 BA9E0F 读取 +36B0，同版 42AC40 也读此字段，再按技能实例读等级。60 的 +22B4 仅证实装备等消费者，未找到同版单列隐式求值入口，保留显式技能与等级。 |
| [A615](index.html#A615) | `IRDSQRCharacter.GetIntData` | 局部 | game/src/character/skill_availability.rs → GetIntData | A1096、A1048 | 显式技能号和静态列，保留原所有者是否参与修正。 |
| [A616](index.html#A616) | `IRDSQRCharacter.GetIntData` | 缺对应入口 | — | 区别 A1048 和 A163 | 0627 BA9C76 读 +36B0，再经 +804 查技能并交 908510 读取静态列。60 对应 562570 已有显式技能，未证实可借 +22B4 省略该参数。 |
| [A617](index.html#A617) | `IRDSQRCharacter.SetAnimationSpeedRate` | 局部 | game/src/character/runtime_resources.rs → change_speed | 区别 A661 | 角色动作速度由属性计算并通知在场附层。未将脚本传入实例直接等同角色当前主体。 |
| [A618](index.html#A618) | `IRDSQRCharacter.GetAutoLayerWorkAnimation` | 未定位 | — | 区别 A606 | 现有按层号选择与字符串自动工作层无等价关系，缺少装载和重用规则。 |
| [A619](index.html#A619) | `IRDSQRCharacter.SetApplyConversionSkill` | 未定位 | — | 区别 A620 | 未证实适用的转换技能、攻击资料类型及还原时机。未向 60 增设伤害转换。 |
| [A620](index.html#A620) | `IRDSQRCharacter.SetCurrentAttackInfo` | 局部 | game/src/character/runtime_resources.rs → SetCurrentAttackInfo | A1090、区别 A1091 | 4FD250 安装副本并重置命中历史。现有动作先解析选择，再安装 ATK，单整数不一定是自定义下标。 |
| [A621](index.html#A621) | `IRDSQRCharacter.SetCurrentAttackBonusRate` | 沿用 | game/src/jobs/basic.rs → SetCurrentAttackBonusRate | A1083 | 写当前攻击的已换算倍率，不再次减去基础值。 |
| [A622](index.html#A622) | `IRDSQRCharacter.SetAttackBonusRateByLevelData` | 局部 | game/src/jobs/basic.rs → GetAttackBonusRate | A1095 取列，A1083 写入 | 实际技能提供技能实例、列和修正环境。未补造单参隐含当前技能。 |
| [A623](index.html#A623) | `IRDSQRCharacter.SetPowerByLevelData` | 未定位 | — | 区别 A624 | 只见单参数和整数返回，未定位等级列、技能归属与是否同时写当前 ATK。 |
| [A624](index.html#A624) | `IRDSQRCharacter.SetCurrentAttackPower` | 局部 | game/src/jobs/basic.rs → SetCurrentAttackPower | A1084 | 60 写入浮点攻击力。未依据后期整数签名改变现有精度。 |
| [A625](index.html#A625) | `IRDSQRCharacter.GetSkillAttackBonusRate` | 未定位 | — | 区别 A1095 | 二整数缺少倍率和等级来源，不能将返回值直接套用全局技能实例、等级、浮点修正的三参接口。 |
| [A626](index.html#A626) | `IRDSQRCharacter.SetStaticMoveInfo` | 已接入 | game/src/character/action_entry.rs → SetStaticMoveInfo | 同 A149 的逐轴应用 | 4C9040 依序安装单轴直斜速度、键控、加速度及反向停止位。加速度非零时关闭键控，并按原方向立即生效。 |
| [A627](index.html#A627) | `IRDSQRCharacter.SetStaticMoveInfo` | 局部 | game/src/character/movement_control.rs → SetStaticMoveInfo | 共用 A626 | 四参入口少加速度和反向停止位。现有步行按职业实参填结构，未为未知脚本场景假定缺省参数。 |
| [A628](index.html#A628) | `IRDSQRCharacter.SetStaticSpeedInfo` | 已接入 | game/src/character/action_entry.rs → SetStaticSpeedInfo | 同 4C8F20 | 两个来源、两种固定倍率与两个浮点修正分别安装，移动速率和动画速度各自更新。保留零来源采用固定倍率。 |
| [A629](index.html#A629) | `IRDSQRCharacter.SetMoveDirection` | 沿用 | game/src/jobs/basic.rs → set_directions | 共用 A149 | 二维方向先经 7A7DD0 和 4C8DE0，再处理输入方向及单轴。不是朝向赋值。 |
| [A630](index.html#A630) | `IRDSQRCharacter.SetZAccel` | 已接入 | game/src/character/action_entry.rs → SetZAccel | 区别 A632 | 4C9380 以显式值或重力模式选择加速度，受控制席写入门限制，重新请求纵轴剩余时间。未改纵向初速。 |
| [A631](index.html#A631) | `IRDSQRCharacter.StopMove` | 已接入 | game/src/character/action_entry.rs → StopMove | 共用 A626、A628、A629 | 4E9202 开始依次清两轴、重置倍率、停方向。拾取共用该顺序。坐姿在其间另设纵速，保留分步操作。 |
| [A632](index.html#A632) | `IRDSQRCharacter.ZStop` | 已接入 | game/src/jobs/gunner/common/ordnance/mod.rs → ZStop | 共用 A630、SetZVelocity | 空投手雷等五处先设显式零重力再走控制端的零纵速。无控制门的直接赋值及另给初速的技能保留原路径。 |
| [A633](index.html#A633) | `IRDSQRCharacter.SetCurrentAnimation` | 局部 | game/src/global/animation.rs → setCurrentAnimation | A1089 | 已定位额外动作按号选择。后期整数是否覆盖基础和其他动作表未证实。 |
| [A634](index.html#A634) | `IRDSQRCharacter.IsCurrentAnimationIndex` | 未定位 | — | 区别 A633 | 已知实例有动作类型和组号，未证实整数在换装、变身及覆盖后按哪个表比较。 |
| [A635](index.html#A635) | `IRDSQRCharacter.CreateCNRDAnimation` | 局部 | game/src/jobs/player.rs → CreateAnimation | A1119 | 从已解析的原生动画片段创建独立时钟，路径和缓存由资源端持有。未搬入 VM 寿命。 |
| [A636](index.html#A636) | `IRDSQRCharacter.CreateCNRDPooledObject` | 局部 | game/src/jobs/common.rs → CreatePooledObject | A1120 | 场景复用独立动画时钟和对象生命周期。布尔参数的持有约定及转交后脚本引用未定位。 |
| [A637](index.html#A637) | `IRDSQRCharacter.AddObject` | 沿用 | game/src/dungeon/battle/act.rs → AddObject | A1122 | 已完成构造的实例交给所在场景。物件、场景效果的持有者分别登记，不复制进角色技能列表。 |
| [A638](index.html#A638) | `IRDSQRCharacter.SetCurrentPos` | 沿用 | game/src/character/runtime.rs → SetCurrentPos | A1033 | +8C 依次写三轴。显式受体由调用者解析并借用同一个运动控制器。 |
| [A639](index.html#A639) | `IRDSQRCharacter.GetSkillScriptDataInt` | 沿用 | game/src/jobs/priest/crusader/attacks/mod.rs → int | 区别 A1048 | 从 priest.sd 文档按 jdg x offset 字符串读取整数，白虎等读取各自的键。沿用 SD 解析器，不把它当作 SKL 静态列。 |
| [A640](index.html#A640) | `IRDSQRCharacter.GetDistancePos` | 沿用 | game/src/passive_object.rs → GetDistancePos | A1021 | 按调用方传入的朝向在横向起点增减距离，和两点间距离无关。 |
| [A641](index.html#A641) | `IRDSQRCharacter.GetPos` | 沿用 | game/src/global/object.rs → axis_position | A1018、A1019、A1020 | +94 的轴号由三个公共位置查询给出。角色、物件保留各自位置来源，未导出非法轴号读取。 |
| [A642](index.html#A642) | `IRDSQRCharacter.GetTeam` | 局部 | game/src/dungeon/battle.rs → combat_team | 同 A136 | 43E3F0 为基础队伍字段。战斗消费者可再叠加控制或决斗组，未把最终敌我判断当作唯一原始值。 |
| [A643](index.html#A643) | `IRDSQRCharacter.GetDelaySum` | 沿用 | game/src/jobs/gunner/mechanic/robots/mod.rs → GetDelaySum | A1012 取当前主体，A1038 取时长 | 当前动作查不到时沿调用方空值处理，不自动切换到任意独立 ANI。 |
| [A644](index.html#A644) | `IRDSQRCharacter.SetSoundTagCreatureCommand` | 未定位 | — | 区别 A645 | 未证实宠物指令的声音对象和加载路径，不能把普通技能的提示声音复用为此标签。 |
| [A645](index.html#A645) | `IRDSQRCharacter.SetSoundTagLackMp` | 构造期 | game/src/character/skill_use.rs → signal_mp_or_item_failure | 关联 A196 | +688 在 MP 不足时读取职业提示。角色声音配置按职业装入，未见运行期重写标签的业务路径。 |
| [A646](index.html#A646) | `IRDSQRCharacter.SetSoundTagCoolTime` | 构造期 | game/src/character/skill_use.rs → signal_cool_time_failure | 关联 A196 | +68C 冷却拒绝调用独立提示，保留与 MP 不足、背包不足的分支和去重时机。 |
| [A647](index.html#A647) | `IRDSQRCharacter.SetSoundTagDie` | 未定位 | — | 区别 A646 | 职业动作表已有死亡声音，未定位同版运行时标签重写与重复触发的关系。 |
| [A648](index.html#A648) | `IRDSQRCharacter.SetSoundTagBackStepStart` | 未定位 | — | 区别 A647 | 后跳起手和落地声音应分别核实，未证实单字符串安装何时参与动作分派。 |
| [A649](index.html#A649) | `IRDSQRCharacter.SetSoundTagThrowItem` | 未定位 | — | 区别 A702 | 物品投掷声音可能由道具或动作提供，未找到该标签的替换优先级和恢复时点。 |
| [A650](index.html#A650) | `IRDSQRCharacter.GetDirection` | 沿用 | game/src/jobs/player/revival.rs → GetDirection | A1016 | 角色资源读当前朝向，不从移动轴或按键推断。 |
| [A651](index.html#A651) | `IRDSQRCharacter.GetObjectDirection` | 沿用 | game/src/character/action_effects/frame_afterimages.rs → GetDirection | A1016 | 读取取样时对象朝向，动态方向与动画翻转分别保存，未改控制端运动方向。 |
| [A652](index.html#A652) | `IRDSQRCharacter.GetState` | 沿用 | game/src/character/casting.rs → GetState | A1010 | 活动状态已有同版 7A6DF0，保留全局大写 GetState 与原生成员小写 getState 的区别，无另一个脚本对象的状态槽。 |
| [A653](index.html#A653) | `IRDSQRCharacter.IsEnterSkill` | 沿用 | game/src/character/skill_control.rs → match_skill | 关联 A1144 | 56B360 指令或快捷匹配保留方向与优惠，实际使用和消耗另行处理。 |
| [A654](index.html#A654) | `IRDSQRCharacter.IsEnterSkillLastKeyUnits` | 局部 | game/src/character/charge.rs → match_skill | 区别 A200 | 56B360 取技能输入结果同时填入实际发动键组，保留指令末组与快捷键绑定。A654 的整数返回不能由布尔匹配结果推定。 |
| [A655](index.html#A655) | `IRDSQRCharacter.IsUseSkill` | 局部 | game/src/character/skill_control.rs → usage.try_use_skill | 无 | 使用有扣费和提交副作用。不同职业覆盖、选项及后期受体不合并。 |
| [A656](index.html#A656) | `IRDSQRCharacter.AddSetStatePacket` | 局部 | game/src/global/state.rs → addSetStatePacket | A1011、A1307 | 显式向量、优先级和控制权由具体调用方传入，未推定隐含参数。 |
| [A657](index.html#A657) | `IRDSQRCharacter.GetDelaySumAnimation` | 沿用 | game/src/jobs/gunner/spitfire/squad/black_rose.rs → GetDelaySum | A1038 | 显式传入在场层时钟，使用当前速度的整段时长。 |
| [A658](index.html#A658) | `IRDSQRCharacter.GetCurrentFrameIndex` | 沿用 | game/src/global/animation.rs → clock.GetCurrentFrameIndex | A1044 | 显式实例未选帧保持空值，区别角色快照。 |
| [A659](index.html#A659) | `IRDSQRCharacter.GetCurrentFrameIndex` | 沿用 | game/src/jobs/basic.rs → GetCurrentFrameIndex | A1015 | 无显式动画时读取角色当前主体快照。快照缺帧为负一。 |
| [A660](index.html#A660) | `IRDSQRCharacter.GetCurrentFrameTime` | 局部 | game/src/jobs/fighter/brawler/strikes/target.rs → frame_elapsed_ms | 区别 A1039 | 4D9A80 时钟与帧起点的差用于当前帧经过量。未确认独立原生差值函数。 |
| [A661](index.html#A661) | `IRDSQRCharacter.SetSpeedRate` | 沿用 | game/src/jobs/player.rs → setSpeedRate | 共用 A286 | 传入独立动画的实时换速，保留原进度，区别 A617 角色速率更新。 |
| [A662](index.html#A662) | `IRDSQRCharacter.SetCurrentTimeByFrame` | 沿用 | game/src/dungeon/battle/grab.rs → SetAnimationCurrentTimeByFrame | A1046 | 按帧计算时刻后再按调用方需求推进，区别 A1045 直接选帧。 |
| [A663](index.html#A663) | `IRDSQRCharacter.IsEnd` | 沿用 | game/src/jobs/player.rs → IsEnd | A1071 | 查实例结束位后另查 detach_on_finish，结束不必然撤下。 |
| [A664](index.html#A664) | `IRDSQRCharacter.IsKeyFrameFlag` | 缺对应字段 | — | 区别 A665 | AD85DD 至 AD861B 处理跨过的帧及缓存，跳过 FFFFh 并保存有效标志。现有 ANI 帧只保存资源字段，未发现读取实例 +164 的业务消费者。 |
| [A665](index.html#A665) | `IRDSQRCharacter.ClearKeyFrameFlag` | 缺对应字段 | — | 区别 A664 | AD9D7D、ADA80A 清的是可变标志缓存，不应改共享 ANI 帧声明或清空所有过帧事件。 |
| [A666](index.html#A666) | `IRDSQRCharacter.Rewind` | 沿用 | game/src/jobs/player.rs → Rewind | A1346 | 缓存附层按角色当前时钟重启，未将同帧重新绘制当作重启。 |
| [A667](index.html#A667) | `IRDSQRCharacter.GetCustomAni` | 沿用 | game/src/character/runtime_resources.rs → GetCustomAni | A1014 | +3B0 按自定义动作序号取 Extra 主体。缺失资源返回空，读取不重启或替换当前动画。 |
| [A668](index.html#A668) | `IRDSQRCharacter.GetCurrentAni` | 沿用 | game/src/jobs/gunner/mechanic/robots/mod.rs → GetCurrentAnimation | A1012 | 借用当前角色主时钟，未生成脚本代理或第二份进度。 |
| [A669](index.html#A669) | `IRDSQRCharacter.GetUniformVelocity` | 沿用 | game/src/jobs/mage/elementalist/storm/mod.rs → GetUniformVelocity | A1035 | 先将起止值转单精度，进度、时长沿用原单位，调用方决定整数输出的截断时机。 |
| [A670](index.html#A670) | `IRDSQRCharacter.FindLastMovablePos` | 未定位 | — | 区别 A1036 | 当前已有地图与碰撞体参与的可达点搜索，三整数和标量返回的坐标轴及失败约定未证实。 |
| [A671](index.html#A671) | `IRDSQRCharacter.GetAccel` | 沿用 | game/src/jobs/at_gunner/mechanic/g0/mod.rs → GetAccel | A1037 | 第五项决定加减速采样方向，实际作用是插值，不是直接写物理加速度。 |
| [A672](index.html#A672) | `IRDSQRCharacter.IntVectClear` | 脚本适配 | — | 无对应 VM 入口 | 脚本整数向量与已复制的状态参数分离，未证实跨次调用共用的临时表。 |
| [A673](index.html#A673) | `IRDSQRCharacter.IntVectPush` | 脚本适配 | — | 无对应 VM 入口 | 脚本整数向量与已复制的状态参数分离，未证实跨次调用共用的临时表。 |
| [A674](index.html#A674) | `IRDSQRCharacter.IsMyControlObject` | 沿用 | game/src/character/casting.rs → IsMyControlObject | A1026 | 4A8E70 已解析的控制权参与施法推进，原角色层直接使用既有大写全局入口。 |
| [A675](index.html#A675) | `IRDSQRCharacter.SetfindNearMovablePos` | 局部 | game/src/character/runtime.rs → FindLastMovablePos | A1036 | 按轴搜索受地图和场景物件限制。不能把五参数调用强行映射成固定方向和步长。 |
| [A676](index.html#A676) | `IRDSQRCharacter.SetfindNearLinearMovablePos` | 未定位 | — | 区别 A1126、A1127 | 五参无返回的直线搜索未找到保存终点的实例字段。不能以通用就近移动的返回值代用。 |
| [A677](index.html#A677) | `IRDSQRCharacter.GetFrameStartTime` | 沿用 | game/src/global/animation.rs → clock.GetFrameStartTime | A1040 | 显式动画和帧号依 A254 两次截断，区别当前播放时间。 |
| [A678](index.html#A678) | `IRDSQRCharacter.GetCurrentTime` | 沿用 | game/src/global/animation.rs → clock.elapsed_time | A1039 | 实例已过时长考虑停顿，区别 A660 帧内时间。 |
| [A679](index.html#A679) | `IRDSQRCharacter.StartWrite` | 脚本适配 | — | 无对应 VM 入口 | 71ABAC 读取附加区长度。当前由每个类型的包从空缓冲开始，无脚本 StartWrite。 |
| [A680](index.html#A680) | `IRDSQRCharacter.WriteBool` | 脚本适配 | — | 无对应 VM 入口 | 5E0940 规范化布尔写单字节，仅核对具体协议字段，未移植 VM 写游标。 |
| [A681](index.html#A681) | `IRDSQRCharacter.WriteFloat` | 脚本适配 | — | 无对应 VM 入口 | 附加区保留单精度位模式，不从整数列的值推断通用浮点写入。 |
| [A682](index.html#A682) | `IRDSQRCharacter.WriteWord` | 脚本适配 | — | 无对应 VM 入口 | 6E5E23 至 6E5EBB 写排除数量和身份字，不能统一拓宽至状态参数的双字。 |
| [A683](index.html#A683) | `IRDSQRCharacter.WriteByte` | 脚本适配 | — | 无对应 VM 入口 | 66BB36 前的锁定数据分次写低字节，不等同于连续布尔。 |
| [A684](index.html#A684) | `IRDSQRCharacter.WriteDword` | 脚本适配 | — | 无对应 VM 入口 | 1Ah、15h 的双字内容由对象和装备字段确定，不暴露通用任意包构造器。 |
| [A685](index.html#A685) | `IRDSQRCharacter.SendCreatePassiveObjectPacket` | 局部 | game/src/jobs/at_gunner/launcher/ancient_trigger/mod.rs → SendCreatePassiveObjectPacket | A1063、区别 A1343 | +2CC 经控制端创建。现有入口区分定点与运动包，方向保持原规则，未从五整数推断全部运动字段。 |
| [A686](index.html#A686) | `IRDSQRCharacter.GetOppositeDirection` | 沿用 | game/src/character/damage.rs → GetOppositeDirection | A1017 | 按既有方向枚举反向，保留停步语义。 |
| [A687](index.html#A687) | `IRDSQRCharacter.CreateFlash` | 未定位 | — | 区别 A1130 | 闪屏计时已有实现，未定位五整数对应的颜色顺序、混合模式和返回实例所有权。 |
| [A688](index.html#A688) | `IRDSQRCharacter.GetRGB` | 未定位 | — | 区别 A988 | 数量相同无法确定 RGB 通道排列、输入截断和高位约定。 |
| [A689](index.html#A689) | `IRDSQRCharacter.ShakeScreen` | 局部 | game/src/passive_object.rs → SetMyShake | A1125 | 已有振幅与持续时间的本地镜头。单参数的等级到振幅、持续时间映射未定位。 |
| [A690](index.html#A690) | `IRDSQRCharacter.SetShake` | 沿用 | game/src/jobs/fighter/striker/strongest/mod.rs → SetShake | A1124 | 对象位置、振幅和时长进入所在场景的震动队列，命中框与坐标不变。 |
| [A691](index.html#A691) | `IRDSQRCharacter.CoverCreateFlash` | 未定位 | — | 区别 A471、A692 | Cover 与 Bottom 分别登记。缺少覆盖层次、混色及释放顺序依据。 |
| [A692](index.html#A692) | `IRDSQRCharacter.BottomCreateFlash` | 未定位 | — | 区别 A691 | 尚未确认底层闪屏相对地图、角色和受击特效的绘制顺序。 |
| [A693](index.html#A693) | `IRDSQRCharacter.GetInputDirection` | 沿用 | game/src/character/movement_control.rs → input_direction | 区别 A1016 | 水平与竖直轴来自按键历史与混乱处理，不以朝向替代。 |
| [A694](index.html#A694) | `IRDSQRCharacter.SetDirection` | 缺对应入口 | — | 同 A57 | +0C4 主动设置方向包含控制权、暂停检查和同步变化记录。当前直接写入的 +0C8 无法替代这条链。 |
| [A695](index.html#A695) | `IRDSQRCharacter.SetCurrentDirection` | 沿用 | game/src/character/runtime.rs → SetCurrentDirection | 同 A58、A1053 | +0C8 只接受两种朝向并受暂停限制，未附加主动同步请求。 |
| [A696](index.html#A696) | `IRDSQRCharacter.GetMyObject` | 未定位 | — | 区别 A763 | 返回 CNRDObject 的对象指针与本机身份判断不同，缺少可空值和控制者切换的证据。 |
| [A697](index.html#A697) | `IRDSQRCharacter.SetCurrentAllPos` | 沿用 | game/src/character/runtime.rs → SetCurrentPos | A1033 | 当前角色三轴按原顺序写入，区别 A638 的显式目标。 |
| [A698](index.html#A698) | `IRDSQRCharacter.SetCurrentMyPos` | 沿用 | game/src/character/runtime.rs → setCurrentAxisPos | A1034 | 指定轴和值，只触及本体运动控制器的一个分量，不覆盖其他轴。 |
| [A699](index.html#A699) | `IRDSQRCharacter.IsinEnoughMp` | 局部 | game/src/character/skill_use.rs → mp_cost | 关联 A165、A245 | 4EE9E0 使用已修正消耗与当前 MP。可用性预检不提前触发完整使用的扣费和失败反馈。 |
| [A700](index.html#A700) | `IRDSQRCharacter.GetSkillSubState` | 未定位 | — | 区别 A701 | 各职业用独立技能阶段，未定位通用整数与当前技能、状态参数的映射。 |
| [A701](index.html#A701) | `IRDSQRCharacter.SetSkillSubState` | 未定位 | — | 区别 A700 | 修改职业子状态可能改变发送时机，未见可脱离职业动作写入的通用字段。 |
| [A702](index.html#A702) | `IRDSQRCharacter.SetCurrentAnimationThrow` | 沿用 | game/src/character/casting.rs → setCurrentAnimation | 同 A727 取表 | 准备阶段先选择 ThrowPrepare 和 cast.motion，再安装主体并清攻击。物品姿态的 Waiting 分支保留。 |
| [A703](index.html#A703) | `IRDSQRCharacter.SetCurrentAnimationShoot` | 沿用 | game/src/character/casting.rs → setCurrentAnimation | 同 A728 取表 | 出手段进入后选择 ThrowRelease，同一请求的手势下标不变，不能沿用准备动画。 |
| [A704](index.html#A704) | `IRDSQRCharacter.CreateAppenage` | 未定位 | — | 区别 A496 | 原名 CreateAppenage 无参数。缺少实例具体类型和归属，不创建空的 IRDAppendage。 |
| [A705](index.html#A705) | `IRDSQRCharacter.IsAppendageValid` | 局部 | game/src/action/appendage.rs → remaining | 同 A348 | +68 读取的是存活位。已有 ACT 期限和受体容器筛选，不能作为任意失效标志的返回。 |
| [A706](index.html#A706) | `IRDSQRCharacter.SetAppendageValid` | 局部 | game/src/action/appendage.rs → expired | 同 A347 | +64 在到期时清位，当前统一管理器清除超时项。手动重新设有效的规则未定位。 |
| [A707](index.html#A707) | `IRDSQRCharacter.SetSuperArmorUntilTime` | 沿用 | game/src/jobs/priest/exorcist/mastery/mod.rs → SetCustomDamageType | A1022 | 76209B 读取状态经过时间，等于阈值仍有效，超过阈值只撤本段设置的霸体。装备来源独立。 |
| [A708](index.html#A708) | `IRDSQRCharacter.AddAimPointMark` | 局部 | game/src/jobs/gunner/launcher/satellite/mod.rs → AddAimPointMark | 共用 4F0D40 | 60 实参为起点两轴、两轴速度与半径，限本机控制。四参脚本签名没有证明哪一项可省略。 |
| [A709](index.html#A709) | `IRDSQRCharacter.SetAimPointMarkPosition` | 构造期 | game/src/jobs/gunner/launcher/bomb/mod.rs → AddAimPointMark | 区别 A708 | 4F0DBE 仅对照创建时 AddAimPointMark 按 [x, y] 初始化两个 MotionAxis，移动后保留亚像素。未证实脚本再次定位现有准星时的速度和边界处理。 |
| [A710](index.html#A710) | `IRDSQRCharacter.GetAimPosX` | 沿用 | game/src/jobs/gunner/launcher/bomb/mod.rs → aim_point | 与 A711 一起读取 | 4E48A0 一次取两轴。卫星、量子爆弹和天雷优先取 APC 存活目标，其次为有效准星，最后用调用方坐标。X 与 Y 同源。 |
| [A711](index.html#A711) | `IRDSQRCharacter.GetAimPosY` | 沿用 | game/src/jobs/mage/elementalist/storm/mod.rs → aim_point | 与 A710 一起读取 | 取同一次选择的 Y，未二次读取或提前撤销准星。已有明确 APC 分支且不允许回退本机准星的技能保留原路径。 |
| [A712](index.html#A712) | `IRDSQRCharacter.RemoveAimPointMark` | 已接入 | game/src/jobs/gunner/launcher/bomb/mod.rs → RemoveAimPointMark | 与 A710、A711 分离 | 4E47E0、882280 立即停止选点，消失动作仍由后帧推进，重复请求不再重启。中断与取完坐标都可撤销。 |
| [A713](index.html#A713) | `IRDSQRCharacter.AddAttractAimPointMark` | 未定位 | — | 区别 A708 | Attract 独立登记，不能用普通移动准星推断吸引目标和半径控制。 |
| [A714](index.html#A714) | `IRDSQRCharacter.SetAttractAimPointMarkPosition` | 未定位 | — | 区别 A709 | 未定位吸引准星的坐标空间和重新定位时的目标归属。 |
| [A715](index.html#A715) | `IRDSQRCharacter.GetAttractAimPosX` | 未定位 | — | 区别 A710 | 吸引分支的 X 未证明与普通准星共用目标优先级。 |
| [A716](index.html#A716) | `IRDSQRCharacter.GetAttractAimPosY` | 未定位 | — | 区别 A711 | 吸引分支的 Y 及默认坐标可能受目标状态影响，未证实取点对象。 |
| [A717](index.html#A717) | `IRDSQRCharacter.RemoveAttractAimPointMark` | 未定位 | — | 区别 A712 | 吸引准星撤销是否也要解除吸附目标及附加效果未定位。 |
| [A718](index.html#A718) | `IRDSQRCharacter.SetAttractAimInfo` | 未定位 | — | 区别 A713 | 缺少四整数对作用范围、速度或目标筛选规则的同版读写链。 |
| [A719](index.html#A719) | `IRDSQRCharacter.GetActiveObject` | 脚本适配 | — | 无对应 VM 入口 | 脚本按整数取活动对象未定位该整数的身份域，不能以网络编号或列表位置替代。 |
| [A720](index.html#A720) | `IRDSQRCharacter.GetGrabActiveObject` | 局部 | game/src/jobs/priest/common/smasher/mod.rs → self.target | 同 A803 | 虎袭确认后按目标身份读取并在注销时释放。未推广到任意职业抓取对象。 |
| [A721](index.html#A721) | `IRDSQRCharacter.GetPassiveObject` | 局部 | game/src/jobs/at_gunner/launcher/ancient_trigger/mod.rs → GetPassiveObjectByState | A1211、A1223 | 75BA10 筛选状态和直接来源。现有技能在已选物件上检查状态，全场 +90 的次序与派生类型查找未统一。 |
| [A722](index.html#A722) | `IRDSQRCharacter.SetSuperArmor` | 局部 | game/src/jobs/swordman/common/upper_slash/mod.rs → set_super_armor | A1022 | +2FC 设置当前动作霸体，保留原伤害和硬直分支。整数是否对应附加类别或时限未定位。 |
| [A723](index.html#A723) | `IRDSQRCharacter.RemoveSuperArmor` | 局部 | game/src/jobs/priest/exorcist/mastery/mod.rs → clear_armor | A1022 | 上挑和驱魔按动作撤回自身覆盖，5BBA50 装备解除独立处理。未证实任意指定整数的移除范围。 |
| [A724](index.html#A724) | `IRDSQRCharacter.SetXScrollStart` | 未定位 | — | 区别 A771 | 未证实开始横向滚动时的原点、锁定对象与时钟选择。 |
| [A725](index.html#A725) | `IRDSQRCharacter.SetXScrollStop` | 未定位 | — | 区别 A724 | 横向停止的单个参数是否影响插值回正未定位。 |
| [A726](index.html#A726) | `IRDSQRCharacter.SetXScroll` | 未定位 | — | 区别 A724、A725 | 四参滚动不等同于指定三轴镜头目标，不能套用三参数设置。 |
| [A727](index.html#A727) | `IRDSQRCharacter.GetThrowChargeAni` | 沿用 | game/src/character/casting.rs → body_motion | 同 A702 | +604 以投掷组号取准备主体，CHR 有四组独立声明。由现有类型化动作表统一读取。 |
| [A728](index.html#A728) | `IRDSQRCharacter.GetThrowShootAni` | 沿用 | game/src/character/casting.rs → body_motion | 同 A703 | +608 以同一组号取出手主体，未用准备动画的后半段代替。 |
| [A729](index.html#A729) | `IRDSQRCharacter.GetDashAni` | 沿用 | game/src/character/character_entry.rs → body_motion | 区别 A731 | +60C 对应 Dash，奔跑时选动作。进入冲刺攻击另取 +610。 |
| [A730](index.html#A730) | `IRDSQRCharacter.GetRestAni` | 沿用 | game/src/character/character_entry.rs → scene_waiting_body_motion | 区别 A735 | +600 对应 Rest，站立分支按场景及可用性选择，与 Waiting 实例分开。 |
| [A731](index.html#A731) | `IRDSQRCharacter.GetDashAttackAni` | 沿用 | game/src/character/character_entry.rs → body_motion | 重复 A743 | 状态 12 以 DashAttack 选主体，攻击资料和减速帧分别安装。该登记与 A743 共用 +610。 |
| [A732](index.html#A732) | `IRDSQRCharacter.GetGetItemAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 区别 A733 | 拾取选择 GetItem。随后停止移动与选择主体分别执行。 |
| [A733](index.html#A733) | `IRDSQRCharacter.GetBuffAni` | 沿用 | game/src/jobs/common.rs → body_motion | 区别 A732 | 通用增益选择 Buff，坐姿分支读取 Sitting。使用相同表不合并两个实例。 |
| [A734](index.html#A734) | `IRDSQRCharacter.GetAttackAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 同槽 A744、A745 | +3AC 按普攻段号读取 NormalAttack，保留职业动作覆盖。大小写不同的三条登记不重复加载。 |
| [A735](index.html#A735) | `IRDSQRCharacter.GetStayAni` | 局部 | game/src/character/action_entry.rs → body_motion | 区别 A730 | 当前角色可选 Waiting，缺失复合实例时保持空值。未覆盖任意 ACT 备用主体的 +1B94 查找。 |
| [A736](index.html#A736) | `IRDSQRCharacter.GetMoveAni` | 沿用 | game/src/character/ground_motion.rs → body_motion | 区别 A729 | 移动前检查 Moving 主体和复合动作是否可用，行走与奔跑分别取表。 |
| [A737](index.html#A737) | `IRDSQRCharacter.GetSitAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 区别 A733 | 坐姿动作选 Sitting，并独立处理复合动作和动作重置。 |
| [A738](index.html#A738) | `IRDSQRCharacter.GetDamageAni` | 沿用 | game/src/character/damage.rs → body_motion | 区别 A739 | 受击参数决定 Damage1、Damage2，两种资源各含独立主体实例。 |
| [A739](index.html#A739) | `IRDSQRCharacter.GetDownAni` | 局部 | game/src/character/damage.rs → body_motion | 区别 A738 | 倒地进入 DamageDown。缺失时 +1BA8 的通用 ACT 备用读取未接入当前角色。 |
| [A740](index.html#A740) | `IRDSQRCharacter.GetOverturnAni` | 局部 | game/src/character/grab.rs → motions.body_motion | 区别 A739 | 抓取恢复依次尝试 Overturn、受击和倒地。尚未证明当前 CHR 回退与原版 +1BAC 读取通用 ACT 的顺序相同。 |
| [A741](index.html#A741) | `IRDSQRCharacter.GetJumpAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 共用 A747 至 A749 | 跳跃选 Jump，职业提供的上升、下落和落地帧独立读取。 |
| [A742](index.html#A742) | `IRDSQRCharacter.GetJumpAttackAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 区别 A807 | 状态 7 切 JumpAttack，ATK 和武器附层另选。未推定圣职者小写方法。 |
| [A743](index.html#A743) | `IRDSQRCharacter.GetDashAttackAni` | 沿用 | game/src/character/character_entry.rs → body_motion | 重复 A731 | 同一 +610 奔跑攻击选择，保留两个登记及同一业务实现。 |
| [A744](index.html#A744) | `IRDSQRCharacter.getAttackAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 重复 A745，参照 A734 | 同一目标 5AC7B0 按 int 段号取主体。大小写区分脚本名，Rust 只留一套 NormalAttack 选择。 |
| [A745](index.html#A745) | `IRDSQRCharacter.getAttackAni` | 沿用 | game/src/character/action_entry.rs → body_motion | 重复 A744，参照 A734 | 同目标同参数同返回的第二次登记，未追加第二次安装。 |
| [A746](index.html#A746) | `IRDSQRCharacter.GetJumpAttackInfo` | 未定位 | — | 区别 A742 | 现有 AttackSelection::Jump 选择的是 ATK，未定位脚本对象返回的共享与复制边界。 |
| [A747](index.html#A747) | `IRDSQRCharacter.GetJumpUpStartFrame` | 沿用 | game/src/character/lifecycle.rs → GetJumpUpStartFrame | A1162 | 与 A154 使用同一职业的起跳起帧。 |
| [A748](index.html#A748) | `IRDSQRCharacter.GetJumpDownStartFrame` | 沿用 | game/src/character/lifecycle.rs → GetJumpDownStartFrame | A1163 | 与 A155 共用下落起帧。 |
| [A749](index.html#A749) | `IRDSQRCharacter.GetJumpLandStartFrame` | 沿用 | game/src/character/action_entry.rs → GetJumpLandStartFrame | A1164 | 与 A156 共用落地起帧，调用者另判断空中动作末帧。 |
| [A750](index.html#A750) | `IRDSQRCharacter.GetAttackCancelStartFrameSize` | 已接入 | game/src/jobs/priest/monk/basic_attack/mod.rs → GetAttackCancelStartFrameSize | 共用 A751 | 77EA80 统计的是可衔接窗口数。蓝拳最后一击段号等于该数仍可进入。 |
| [A751](index.html#A751) | `IRDSQRCharacter.GetAttackCancelStartFrame` | 已接入 | game/src/jobs/player/update.rs → GetAttackCancelStartFrame | 共用 A750 | 781950 先确定武器、职业、变身和普攻分支的切片，负段号和末段不提供下一次起帧。 |
| [A752](index.html#A752) | `IRDSQRCharacter.GetDashAttackSlideStopFrame` | 已接入 | game/src/jobs/gunner/common/slide/mod.rs → GetDashAttackSlideStopFrame | 时间交 GetFrameStartTime | 7A7ED0 只取当前职业或变身装入的帧号。公共入口、滑铲和圣职者按各自动画速度求时长。 |
| [A753](index.html#A753) | `IRDSQRCharacter.setAttackXVelocity` | 未定位 | — | 区别 A754 | 普通攻击已有两套水平参数，未证实此写入对应松键还是前进组以及覆盖期限。 |
| [A754](index.html#A754) | `IRDSQRCharacter.setAttackXAccel` | 未定位 | — | 区别 A753 | 加速度必须与速度取同组，未知脚本更新是否立即作用于当前运动。 |
| [A755](index.html#A755) | `IRDSQRCharacter.setAttackXVelocityFast` | 未定位 | — | 区别 A753 | Fast 未证实等同前进输入，未强行绑定 attack_forward_motion。 |
| [A756](index.html#A756) | `IRDSQRCharacter.setAttackXAccelFast` | 未定位 | — | 区别 A754、A755 | 未确认加速组切换与重新应用当前轴的时点。 |
| [A757](index.html#A757) | `IRDSQRCharacter.GetDefaultAttackInfo` | 未定位 | — | 区别 A1116 | 角色按普攻段选 ATK，不能沿用被动对象默认 ATK 的归属和空值约定。 |
| [A758](index.html#A758) | `IRDSQRCharacter.GetDashAttackInfo` | 未定位 | — | 区别 A731 | AttackSelection::Dash 已选择冲刺攻击资料。未证实脚本返回值是模板还是当前副本。 |
| [A759](index.html#A759) | `IRDSQRCharacter.SetEnableCancelSkill` | 沿用 | game/src/jobs/basic.rs → set_common_cancel | 区别 A1167 | 职业取消许可仍受阶段与输入窗口影响，不能以全部指令开关替代。 |
| [A760](index.html#A760) | `IRDSQRCharacter.GetSkillPower` | 未定位 | — | 区别 A1186 | 两个整数未定位技能等级、列与伤害加成的来源，不能混用固定值和百分比入口。 |
| [A761](index.html#A761) | `IRDSQRCharacter.GetSkillPowerWithAttackBonusRate` | 未定位 | — | 区别 A760、A1095 | 缺少攻击倍率和技能值的合并公式、舍入时点和读取对象，未预先叠加。 |
| [A762](index.html#A762) | `IRDSQRCharacter.IsEnableBackStepState` | 沿用 | game/src/jobs/player/update.rs → process_back_step | 无 | 7A8050 三种允许状态仅为后跳判定的一层，保留控制、停顿和指令门。 |
| [A763](index.html#A763) | `IRDSQRCharacter.IsMyCharacter` | 沿用 | game/src/dungeon/battle/summoner_support.rs → IsMyCharacter | A1326 | 5B6005 比较本机角色身份，区分由本机控制的 APC、召唤物或远端角色。 |
| [A764](index.html#A764) | `IRDSQRCharacter.AddPassiveSkillAttackBonusRate` | 未定位 | — | 区别 A765 | 未找到技能号到被动倍率的动态追加表以及同号多次追加的叠加规则。 |
| [A765](index.html#A765) | `IRDSQRCharacter.RemovePassiveSkillAttackBonusRate` | 未定位 | — | 区别 A764 | 单整数撤销的范围与来源不明，不能清空现有职业修正链。 |
| [A766](index.html#A766) | `IRDSQRCharacter.SetAttackPowerWithPassive` | 未定位 | — | 区别 A767、A1084 | 五参设置还需证明写入模板还是当前副本、触发哪些重算以及是否清除历史。 |
| [A767](index.html#A767) | `IRDSQRCharacter.GetPowerWithPassive` | 局部 | game/src/skill.rs → GetPowerWithPassive | A1186 | 已使用实际精通的固定伤害修正。两个已求值参数不能反推五项脚本输入的取表规则。 |
| [A768](index.html#A768) | `IRDSQRCharacter.GetBonusRateWithPassive` | 局部 | game/src/jobs/basic.rs → GetBonusRateWithPassive | A1185 | 共用百分比修正和舍入规则。脚本四参中隐含的技能和被动来源按业务显式选择。 |
| [A769](index.html#A769) | `IRDSQRCharacter.GetPassiveAttackRate` | 未定位 | — | 区别 A768 | 浮点返回的倍率单位、无被动时的基准值与整数百分比处理未证实。 |
| [A770](index.html#A770) | `IRDSQRCharacter.IsCommandEnable` | 已接入 | game/src/skill/input.rs → IsCommandEnable | 同 A251、保留 A1146 | 56B360 先按技能号定位记录，再查本动作允许位。实际指令启用仍结合指令封印。状态读不改锁存，基本键由原 set_basic_enabled 处理。 |
| [A771](index.html#A771) | `IRDSQRCharacter.SetCameraScrollPosition` | 局部 | game/src/jobs/player.rs → camera.position | 区别 A724 至 A726 | 4DB760、4DB890 有指定镜头和逐轴回到角色的路径。现有技能选目标并经 Return 插值，不假定通用三整数均是世界坐标。 |
| [A772](index.html#A772) | `IRDSQRCharacter.SetDownUpFrame` | 构造期 | game/src/character/damage.rs → getDownUpFrame | 同 A150 读取 | 7840EF 至 78422F 依次初始化 DamageFrames，第一项为上升保持帧。未发现运行时重写需求。 |
| [A773](index.html#A773) | `IRDSQRCharacter.SetDownDownFrame` | 构造期 | game/src/character/damage.rs → getDownDownFrame | 同 A151 读取 | 第二项为下落段末帧。允许与上升帧相同，仍分列存储。 |
| [A774](index.html#A774) | `IRDSQRCharacter.SetDownBounceUpFrame` | 构造期 | game/src/character/damage.rs → getDownBounceUpFrame | 同 A152 读取 | 第三项为着地反弹起帧，与下落保持帧独立。 |
| [A775](index.html#A775) | `IRDSQRCharacter.SetDownBounceDownFrame` | 构造期 | game/src/character/runtime.rs → DamageRuntime::load | 区别 A774 | 第四项 landing_end 在角色创建时随结构传入，着地段读取。无运行期脚本写入消费者。 |
| [A776](index.html#A776) | `IRDSQRCharacter.SetDownLieFrame` | 构造期 | game/src/character/damage.rs → getDownLieFrame | 同 A153 读取 | 第五项决定躺地恢复起帧，未用上一段末帧代替。 |
| [A777](index.html#A777) | `IRDSQRCharacter.JumpUpStartFrame` | 构造期 | game/src/character/lifecycle.rs → GetJumpUpStartFrame | A1162 读取 | 78423D 只证明构造期装入起跳起帧，未见运行时独立改写。按职业声明取值。 |
| [A778](index.html#A778) | `IRDSQRCharacter.JumpDownStartFrame` | 构造期 | game/src/character/lifecycle.rs → GetJumpDownStartFrame | A1163 读取 | 784243 只证明构造期装入下落起帧。未另设可写副本。 |
| [A779](index.html#A779) | `IRDSQRCharacter.JumpLandStartFrame` | 构造期 | game/src/character/action_entry.rs → GetJumpLandStartFrame | A1164 读取 | 78424D 只证明构造期装入落地起帧。未据此提供任意运行时写入。 |
| [A780](index.html#A780) | `IRDSQRCharacter.AddAttackCancelStartFrame` | 构造期 | game/src/jobs/swordman/mod.rs → GetAttackCancelStartFrame | 共用 A750、A751 | 784284 至 7842E8 依次追加 5、4。当前普通连段表仅在初始化写入，借用固定切片，不为追加两个常量建立可变容器。 |
| [A781](index.html#A781) | `IRDSQRCharacter.AddStateLayerAnimation` | 局部 | game/src/jobs/gunner/launcher/laser/mod.rs → AddLayerAnimation | A1312 | 保留角色动作附层在切换时解除。状态键和两个整数在通用脚本重载的含义未完全定位。 |
| [A782](index.html#A782) | `IRDSQRCharacter.setCustomHitEffectFileName` | 未定位 | — | 区别 A781 | 未证实覆盖自定义命中特效文件的路径解析、命中选择和复原时机，不能据字符串补画。 |
| [A783](index.html#A783) | `IRDSQRCharacter.AddSkillLoad` | 局部 | game/src/jobs/gunner/common/ordnance/mod.rs → reload | 同 A12 | 70C641 正常装填完成时读取静态列并更新对应库存，打断另走冷却。脚本四参的一般映射未证实。 |
| [A784](index.html#A784) | `IRDSQRCharacter.RemoveSkillLoad` | 未定位 | — | 区别 A14 | 未定位单技能移除的生命周期，不能把死亡或离场重置整仓当单项撤销。 |
| [A785](index.html#A785) | `IRDSQRCharacter.GetSkillLoad` | 沿用 | game/src/jobs/gunner/shortcut.rs → getSkillLoad | 同 A13 | 728FD0 以技能编号取手雷库存。复用既有小写入口，保留脚本大写登记。 |
| [A786](index.html#A786) | `IRDSQRCharacter.startSkillCoolTime` | 局部 | game/src/jobs/player/notifications.rs → start_cool_time | 区别 A1247 开场冷却 | 4DB550、5635D0 以等级和可选覆盖计算冷却。现有通知处理保留各职业已有覆盖，未添加默认脚本参数。 |
| [A787](index.html#A787) | `IRDSQRCharacter.ChangeThrowState` | 局部 | game/src/character/casting.rs → AddSetStatePacketActiveObject | A1011 | 状态 10 准备到期由控制席排队出手，接收席按通知推进。未确认可指定任意角色的两个参数。 |
| [A788](index.html#A788) | `IRDSQRCharacter.PlayMoveSound` | 未定位 | — | 区别 A68 | 行走循环依赖地面材质和动作入口。未证实无参调用重播、切换或停止的条件。 |
| [A789](index.html#A789) | `IRDSQRCharacter.ProcDash` | 未定位 | — | 区别 A729 | 当前跑步入口、运动和输入逐帧处理由不同阶段执行，未定位此无参调用涵盖的阶段。 |
| [A790](index.html#A790) | `IRDSQRCharacter.LoadEffectAnis` | 未定位 | — | 区别 A791 | 按整数加载效果集合的目录、索引来源、缓存与预载阶段未定位。 |
| [A791](index.html#A791) | `IRDSQRCharacter.LoadSkillEffectAni` | 未定位 | — | 区别 A790 | 单个技能路径的解析与缓存键没有原生对应，不能机械使用全局 ANI 目录。 |
| [A792](index.html#A792) | `IRDSQRCharacter.isEnableBasicAttack` | 未定位 | — | 区别 A770 | 基础攻击可受基本指令、职业强制和动作限制，未定位专有总开关及其生命周期。 |
| [A793](index.html#A793) | `IRDSQRCharacter.setEnableBasicAttack` | 未定位 | — | 区别 A792、A1146 | 写入基本攻击总开关的副作用未证实，不能覆盖按键组和状态允许表。 |
| [A794](index.html#A794) | `IRDSQRCharacter.callBackAllObject` | 脚本适配 | — | 无对应 VM 入口 | 脚本遍历回调的二参、三参分别保留。未证实遍历中新增删除的顺序。 |
| [A795](index.html#A795) | `IRDSQRCharacter.callBackAllObject` | 脚本适配 | — | 无对应 VM 入口 | 脚本遍历回调的二参、三参分别保留。未证实遍历中新增删除的顺序。 |
| [A796](index.html#A796) | `IRDSQRCharacter.pushScriptFiles` | 脚本适配 | — | 无对应 VM 入口 | 脚本文件、状态、被动对象和附加的注册需脚本宿主。60 原生业务按类别直接分派。 |
| [A797](index.html#A797) | `IRDSQRCharacter.pushState` | 脚本适配 | — | 无对应 VM 入口 | 脚本文件、状态、被动对象和附加的注册需脚本宿主。60 原生业务按类别直接分派。 |
| [A798](index.html#A798) | `IRDSQRCharacter.pushPassiveObj` | 脚本适配 | — | 无对应 VM 入口 | 脚本文件、状态、被动对象和附加的注册需脚本宿主。60 原生业务按类别直接分派。 |
| [A799](index.html#A799) | `IRDSQRCharacter.getStaticVar` | 脚本适配 | — | 无对应 VM 入口 | 脚本静态表的作用域与角色技能实例不同，不引入进程级可变状态。 |
| [A800](index.html#A800) | `IRDSQRCharacter.pushAppendage` | 脚本适配 | — | 无对应 VM 入口 | 脚本文件、状态、被动对象和附加的注册需脚本宿主。60 原生业务按类别直接分派。 |
| [A803](index.html#A803) | `CNPriest.getGrabActiveObject` | 沿用 | game/src/jobs/priest/common/smasher/mod.rs → self.target | 无 | 仅限虎袭。跟随先核实抓取阶段和目标身份，注销时清空。 |
| [A804](index.html#A804) | `CNPriest.setGrabActiveObject` | 沿用 | game/src/jobs/player.rs → s.contact | 无 | 抓取接触传入组合标识，确认后记录。不能推广到其它职业。 |
| [A805](index.html#A805) | `CNPriest.getSmasherEventTimer` | 已接入 | game/src/jobs/priest/common/smasher/mod.rs → self.hit_timer.isOnEvent | 同 A36、A43 | 76DF76 至 76DF88 配置并启动 +345C。7624B2 取状态时钟，7624C4 检查后重置命中并重新排除被抓者。60 实例由 Smasher 持有，未暴露可任意改写的脚本指针。 |
| [A806](index.html#A806) | `CNPriest.getSmasherState` | 沿用 | game/src/jobs/priest/common/smasher/mod.rs → self.phase | 无 | Phase 区分尝试、确认、冲刺和抛出，只有确认或冲刺可跟随。 |
| [A807](index.html#A807) | `CNPriest.getJumpAttackAni` | 未定位 | — | 区别 A742 | 圣职者小写 getJumpAttackAni 未定位派生改写。基础动作表存在跳攻资源，不能证明专有对象的返回和缺省规则。 |
| [A808](index.html#A808) | `CNPriest.getSmasherDashTime` | 沿用 | game/src/jobs/priest/common/smasher/mod.rs → self.data[DASH_DURATION] | A1048 | 开始时读取静态列，冲刺期限和按键提前抛出各有判断。 |
| [A810](index.html#A810) | `CNAvenger.isGrabable` | 后期职业 | — | 不推定全局等价 | 0627 与 A589 同目标同签名。60 未证实此职业受体。 |
| [A811](index.html#A811) | `CNAvenger.isHoldable` | 后期职业 | — | 不推定全局等价 | 0627 与 A590 同目标同签名。60 未证实此职业受体。 |
| [A812](index.html#A812) | `CNAvenger.getColObjGroup` | 后期职业 | — | 不推定全局等价 | 0627 与 A591 同目标同签名。60 未证实此职业受体。 |
| [A813](index.html#A813) | `CNAvenger.getColObjId` | 后期职业 | — | 不推定全局等价 | 0627 与 A592 同目标同签名。60 未证实此职业受体。 |
| [A814](index.html#A814) | `CNAvenger.getSendState` | 后期职业 | — | 不推定全局等价 | 0627 与 A593 同目标同签名。60 未证实此职业受体。 |
| [A815](index.html#A815) | `CNAvenger.getVectorData` | 后期职业 | — | 不推定全局等价 | 0627 与 A594 同目标同签名。60 未证实此职业受体。 |
| [A816](index.html#A816) | `CNAvenger.setCurrentAttackBackForce` | 后期职业 | — | 不推定全局等价 | 0627 与 A595 同目标同签名。60 未证实此职业受体。 |
| [A817](index.html#A817) | `CNAvenger.setCurrentAttackUpForce` | 后期职业 | — | 不推定全局等价 | 0627 与 A596 同目标同签名。60 未证实此职业受体。 |
| [A818](index.html#A818) | `CNAvenger.getStateTimer` | 后期职业 | — | 不推定全局等价 | 0627 与 A597 同目标同签名。60 未证实此职业受体。 |
| [A819](index.html#A819) | `CNAvenger.resetStateTimer` | 后期职业 | — | 不推定全局等价 | 0627 与 A598 同目标同签名。60 未证实此职业受体。 |
| [A820](index.html#A820) | `CNAvenger.createParticleObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A599 同目标同签名。60 未证实此职业受体。 |
| [A821](index.html#A821) | `CNAvenger.setParticleSetPos` | 后期职业 | — | 不推定全局等价 | 0627 与 A600 同目标同签名。60 未证实此职业受体。 |
| [A822](index.html#A822) | `CNAvenger.setParticleRestart` | 后期职业 | — | 不推定全局等价 | 0627 与 A601 同目标同签名。60 未证实此职业受体。 |
| [A823](index.html#A823) | `CNAvenger.setParticleAddObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A602 同目标同签名。60 未证实此职业受体。 |
| [A824](index.html#A824) | `CNAvenger.createAddObjectParticle` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。发射器创建目标不同，不能从 60 的 PTL 解析推导该角色的实例所有权。60 未证实此职业受体。 |
| [A825](index.html#A825) | `CNAvenger.SAFE_DELETE` | 后期职业 | — | 不推定全局等价 | 0627 与 A604 同目标同签名。60 未证实此职业受体。 |
| [A826](index.html#A826) | `CNAvenger.getLayerCurrentAnimation` | 后期职业 | — | 不推定全局等价 | 0627 与 A605 同目标同签名。60 未证实此职业受体。 |
| [A827](index.html#A827) | `CNAvenger.getLayerAnimation` | 后期职业 | — | 不推定全局等价 | 0627 与 A606 同目标同签名。60 未证实此职业受体。 |
| [A828](index.html#A828) | `CNAvenger.getLayerAnimationInfo` | 后期职业 | — | 不推定全局等价 | 0627 与 A607 同目标同签名。60 未证实此职业受体。 |
| [A829](index.html#A829) | `CNAvenger.drawShadowLayerAnimationInfo` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。影子层与当前帧绘制未见该职业投影规则。60 未证实此职业受体。 |
| [A830](index.html#A830) | `CNAvenger.drawCurrentAnimationFrameShadow` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。影子层与当前帧绘制未见该职业投影规则。60 未证实此职业受体。 |
| [A831](index.html#A831) | `CNAvenger.setDrawLayerShadow` | 后期职业 | — | 不推定全局等价 | 0627 与 A610 同目标同签名。60 未证实此职业受体。 |
| [A832](index.html#A832) | `CNAvenger.getSkillLevel` | 后期职业 | — | 不推定全局等价 | 0627 与 A611 同目标同签名。60 未证实此职业受体。 |
| [A833](index.html#A833) | `CNAvenger.getLevelData` | 后期职业 | — | A1047 只提供等级列 | 与 A612 同目标，名称大小写和受体不同，60 未确认复仇者。 |
| [A834](index.html#A834) | `CNAvenger.getLevelData` | 后期职业 | — | 区别 A1047 | 与 A614 同目标，不补造两参版本或当前技能。 |
| [A835](index.html#A835) | `CNAvenger.getIntData` | 后期职业 | — | A1048 只提供静态列 | 与 A615 同目标，显式技能号并不证明 60 存在该职业。 |
| [A836](index.html#A836) | `CNAvenger.getIntData` | 后期职业 | — | 区别 A1048 | 与 A616 同目标，后期受体与隐含技能来源均不移植。 |
| [A837](index.html#A837) | `CNAvenger.setAnimationSpeedRate` | 后期职业 | — | 不推定全局等价 | 0627 与 A617、A661 同目标同签名。60 未证实此职业受体。 |
| [A838](index.html#A838) | `CNAvenger.getAutoLayerWorkAnimation` | 后期职业 | — | 不推定全局等价 | 0627 与 A618 同目标同签名。60 未证实此职业受体。 |
| [A839](index.html#A839) | `CNAvenger.setCurrentAttackInfo` | 后期职业 | — | 不推定全局等价 | 0627 与 A620 同目标同签名。60 未证实此职业受体。 |
| [A840](index.html#A840) | `CNAvenger.setCurrentAttackBonusRate` | 后期职业 | — | 不推定全局等价 | 0627 与 A621 同目标同签名。60 未证实此职业受体。 |
| [A841](index.html#A841) | `CNAvenger.setAttackBonusRateByLevelData` | 后期职业 | — | 不推定全局等价 | 0627 与 A622 同目标同签名。60 未证实此职业受体。 |
| [A842](index.html#A842) | `CNAvenger.setPowerByLevelData` | 后期职业 | — | 不推定全局等价 | 0627 与 A623 同目标同签名。60 未证实此职业受体。 |
| [A843](index.html#A843) | `CNAvenger.setCurrentAttackPower` | 后期职业 | — | 不推定全局等价 | 0627 与 A624 同目标同签名。60 未证实此职业受体。 |
| [A844](index.html#A844) | `CNAvenger.getSkillAttackBonusRate` | 后期职业 | — | 不推定全局等价 | 0627 与 A625 同目标同签名。60 未证实此职业受体。 |
| [A845](index.html#A845) | `CNAvenger.setStaticMoveInfo` | 后期职业 | — | 不推定全局等价 | 0627 与 A626 同目标同签名。60 未证实此职业受体。 |
| [A846](index.html#A846) | `CNAvenger.setStaticMoveInfo` | 后期职业 | — | 不推定全局等价 | 0627 与 A627 同目标同签名。60 未证实此职业受体。 |
| [A847](index.html#A847) | `CNAvenger.setStaticSpeedInfo` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。速度信息和停止请求各有独立入口，未见该职业状态门。60 未证实此职业受体。 |
| [A848](index.html#A848) | `CNAvenger.setMoveDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A629 同目标同签名。60 未证实此职业受体。 |
| [A849](index.html#A849) | `CNAvenger.setZAccel` | 后期职业 | — | 不推定全局等价 | 0627 与 A630 同目标同签名。60 未证实此职业受体。 |
| [A850](index.html#A850) | `CNAvenger.stopMove` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。速度信息和停止请求各有独立入口，未见该职业状态门。60 未证实此职业受体。 |
| [A851](index.html#A851) | `CNAvenger.ZStop` | 后期职业 | — | 不推定全局等价 | 0627 与 A632 同目标同签名。60 未证实此职业受体。 |
| [A852](index.html#A852) | `CNAvenger.setCurrentAnimation` | 后期职业 | — | 不推定全局等价 | 0627 与 A633 同目标同签名。60 未证实此职业受体。 |
| [A853](index.html#A853) | `CNAvenger.isCurrentAnimationIndex` | 后期职业 | — | 不推定全局等价 | 0627 与 A634 同目标同签名。60 未证实此职业受体。 |
| [A854](index.html#A854) | `CNAvenger.createCNRDAnimation` | 后期职业 | — | 不推定全局等价 | 0627 与 A635 同目标同签名。60 未证实此职业受体。 |
| [A855](index.html#A855) | `CNAvenger.createCNRDPooledObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A636 同目标同签名。60 未证实此职业受体。 |
| [A856](index.html#A856) | `CNAvenger.AddObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A637 同目标同签名。60 未证实此职业受体。 |
| [A857](index.html#A857) | `CNAvenger.setCurrentPos` | 后期职业 | — | 不推定全局等价 | 0627 与 A638 同目标同签名。60 未证实此职业受体。 |
| [A858](index.html#A858) | `CNAvenger.getSkillScriptDataInt` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。技能脚本数据不能从静态列直接推导索引。60 未证实此职业受体。 |
| [A859](index.html#A859) | `CNAvenger.getDistancePos` | 后期职业 | — | 不推定全局等价 | 0627 与 A640 同目标同签名。60 未证实此职业受体。 |
| [A860](index.html#A860) | `CNAvenger.getPos` | 后期职业 | — | 不推定全局等价 | 0627 与 A641 同目标同签名。60 未证实此职业受体。 |
| [A861](index.html#A861) | `CNAvenger.getDelaySum` | 后期职业 | — | 不推定全局等价 | 0627 与 A643 同目标同签名。60 未证实此职业受体。 |
| [A862](index.html#A862) | `CNAvenger.m_getDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A650 同目标同签名。60 未证实此职业受体。 |
| [A863](index.html#A863) | `CNAvenger.getObjectDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A651 同目标同签名。60 未证实此职业受体。 |
| [A864](index.html#A864) | `CNAvenger.GetSTATE` | 后期职业 | — | 不推定全局等价 | 0627 与 A652 同目标同签名。60 未证实此职业受体。 |
| [A865](index.html#A865) | `CNAvenger.IsEnterSkill` | 后期职业 | — | 不推定全局等价 | 0627 与 A653 同目标同签名。60 未证实此职业受体。 |
| [A866](index.html#A866) | `CNAvenger.IsUseSkill` | 后期职业 | — | 无 | 与 A655 同目标。60 通用流程有提交副作用，未确认复仇者分派。 |
| [A867](index.html#A867) | `CNAvenger.addSetStatePacket` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。状态参数和发送时机不直接套用角色 05h。60 未证实此职业受体。 |
| [A868](index.html#A868) | `CNAvenger.ani_getDelaySum` | 后期职业 | — | 不推定全局等价 | 0627 与 A657 同目标同签名。60 未证实此职业受体。 |
| [A869](index.html#A869) | `CNAvenger.ani_GetCurrentFrameIndex` | 后期职业 | — | 不推定全局等价 | 0627 与 A658 同目标同签名。60 未证实此职业受体。 |
| [A870](index.html#A870) | `CNAvenger.ani_GetCurrentFrameIndex` | 后期职业 | — | 不推定全局等价 | 0627 与 A659 同目标同签名。60 未证实此职业受体。 |
| [A871](index.html#A871) | `CNAvenger.ani_getCurrentFrameTime` | 后期职业 | — | 不推定全局等价 | 0627 与 A660 同目标同签名。60 未证实此职业受体。 |
| [A872](index.html#A872) | `CNAvenger.ani_setSpeedRate` | 后期职业 | — | 不推定全局等价 | 0627 与 A617、A661 同目标同签名。60 未证实此职业受体。 |
| [A873](index.html#A873) | `CNAvenger.ani_SetCurrentTimeByFrame` | 后期职业 | — | 不推定全局等价 | 0627 与 A662 同目标同签名。60 未证实此职业受体。 |
| [A874](index.html#A874) | `CNAvenger.ani_IsEnd` | 后期职业 | — | 不推定全局等价 | 0627 与 A663 同目标同签名。60 未证实此职业受体。 |
| [A875](index.html#A875) | `CNAvenger.ani_isKeyFrameFlag` | 后期职业 | — | 不推定全局等价 | 0627 与 A664 同目标同签名。60 未证实此职业受体。 |
| [A876](index.html#A876) | `CNAvenger.ani_clearKeyFrameFlag` | 后期职业 | — | 不推定全局等价 | 0627 与 A665 同目标同签名。60 未证实此职业受体。 |
| [A877](index.html#A877) | `CNAvenger.ani_rewind` | 后期职业 | — | 不推定全局等价 | 0627 与 A666 同目标同签名。60 未证实此职业受体。 |
| [A878](index.html#A878) | `CNAvenger.getCustomAni` | 后期职业 | — | 不推定全局等价 | 0627 与 A667 同目标同签名。60 未证实此职业受体。 |
| [A879](index.html#A879) | `CNAvenger.getCurrentAni` | 后期职业 | — | 不推定全局等价 | 0627 与 A668 同目标同签名。60 未证实此职业受体。 |
| [A880](index.html#A880) | `CNAvenger.GetUniformVelocity` | 后期职业 | — | 不推定全局等价 | 0627 与 A669 同目标同签名。60 未证实此职业受体。 |
| [A881](index.html#A881) | `CNAvenger.findLastMovablePos` | 后期职业 | — | 不推定全局等价 | 0627 与 A670 同目标同签名。60 未证实此职业受体。 |
| [A882](index.html#A882) | `CNAvenger.GetAccel` | 后期职业 | — | 不推定全局等价 | 0627 与 A671 同目标同签名。60 未证实此职业受体。 |
| [A883](index.html#A883) | `CNAvenger.IntVectClear` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本临时整数向量与状态请求所持参数分离。60 未证实此职业受体。 |
| [A884](index.html#A884) | `CNAvenger.IntVectPush` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本临时整数向量与状态请求所持参数分离。60 未证实此职业受体。 |
| [A885](index.html#A885) | `CNAvenger.isMyControlObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A674 同目标同签名。60 未证实此职业受体。 |
| [A886](index.html#A886) | `CNAvenger.setfindNearMovablePos` | 后期职业 | — | 不推定全局等价 | 0627 与 A675 同目标同签名。60 未证实此职业受体。 |
| [A887](index.html#A887) | `CNAvenger.ani_GetFrameStartTime` | 后期职业 | — | 不推定全局等价 | 0627 与 A677 同目标同签名。60 未证实此职业受体。 |
| [A888](index.html#A888) | `CNAvenger.ani_GetCurrentTime` | 后期职业 | — | 不推定全局等价 | 0627 与 A678 同目标同签名。60 未证实此职业受体。 |
| [A889](index.html#A889) | `CNAvenger.binaryData_startWrite` | 后期职业 | — | 不推定全局等价 | 0627 与 A679 同目标同签名。60 未证实此职业受体。 |
| [A890](index.html#A890) | `CNAvenger.binaryData_writeBool` | 后期职业 | — | 不推定全局等价 | 0627 与 A680 同目标同签名。另有同目标异签名 A683。60 未证实此职业受体。 |
| [A891](index.html#A891) | `CNAvenger.binaryData_writeFloat` | 后期职业 | — | 不推定全局等价 | 0627 与 A681 同目标同签名。60 未证实此职业受体。 |
| [A892](index.html#A892) | `CNAvenger.binaryData_writeWord` | 后期职业 | — | 不推定全局等价 | 0627 与 A682 同目标同签名。60 未证实此职业受体。 |
| [A893](index.html#A893) | `CNAvenger.binaryData_writeByte` | 后期职业 | — | 不推定全局等价 | 0627 与 A683 同目标同签名。另有同目标异签名 A680。60 未证实此职业受体。 |
| [A894](index.html#A894) | `CNAvenger.binaryData_writeDword` | 后期职业 | — | 不推定全局等价 | 0627 与 A684 同目标同签名。60 未证实此职业受体。 |
| [A895](index.html#A895) | `CNAvenger.p00_sendCreatePassiveObjectPacket` | 后期职业 | — | 不推定全局等价 | 0627 与 A685 同目标同签名。60 未证实此职业受体。 |
| [A896](index.html#A896) | `CNAvenger.getOppositeDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A686 同目标同签名。60 未证实此职业受体。 |
| [A897](index.html#A897) | `CNAvenger.createFlash` | 后期职业 | — | 不推定全局等价 | 0627 与 A687 同目标同签名。60 未证实此职业受体。 |
| [A898](index.html#A898) | `CNAvenger.getRGB` | 后期职业 | — | 不推定全局等价 | 0627 与 A688 同目标同签名。60 未证实此职业受体。 |
| [A899](index.html#A899) | `CNAvenger.shakeScreen` | 后期职业 | — | 不推定全局等价 | 0627 与 A689 同目标同签名。60 未证实此职业受体。 |
| [A900](index.html#A900) | `CNAvenger.setShake` | 后期职业 | — | 不推定全局等价 | 0627 与 A690 同目标同签名。60 未证实此职业受体。 |
| [A901](index.html#A901) | `CNAvenger.covercreateFlash` | 后期职业 | — | 不推定全局等价 | 0627 与 A691 同目标同签名。60 未证实此职业受体。 |
| [A902](index.html#A902) | `CNAvenger.bottomcreateFlash` | 后期职业 | — | 不推定全局等价 | 0627 与 A692 同目标同签名。60 未证实此职业受体。 |
| [A903](index.html#A903) | `CNAvenger.getInputDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A693 同目标同签名。60 未证实此职业受体。 |
| [A904](index.html#A904) | `CNAvenger.setDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A694 同目标同签名。60 未证实此职业受体。 |
| [A905](index.html#A905) | `CNAvenger.setCurrentDirection` | 后期职业 | — | 不推定全局等价 | 0627 与 A695 同目标同签名。60 未证实此职业受体。 |
| [A906](index.html#A906) | `CNAvenger.getMyObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A696 同目标同签名。60 未证实此职业受体。 |
| [A907](index.html#A907) | `CNAvenger.setCurrentAllPos` | 后期职业 | — | 不推定全局等价 | 0627 与 A697 同目标同签名。60 未证实此职业受体。 |
| [A908](index.html#A908) | `CNAvenger.setCurrentMyPos` | 后期职业 | — | 不推定全局等价 | 0627 与 A698 同目标同签名。60 未证实此职业受体。 |
| [A909](index.html#A909) | `CNAvenger.IsinEnoughMp` | 后期职业 | — | 不推定全局等价 | 0627 与 A699 同目标同签名。60 未证实此职业受体。 |
| [A910](index.html#A910) | `CNAvenger.getSkillSubState` | 后期职业 | — | 不推定全局等价 | 0627 与 A700 同目标同签名。60 未证实此职业受体。 |
| [A911](index.html#A911) | `CNAvenger.setSkillSubState` | 后期职业 | — | 不推定全局等价 | 0627 与 A701 同目标同签名。60 未证实此职业受体。 |
| [A912](index.html#A912) | `CNAvenger.setCurrentAnimationThrow` | 后期职业 | — | 不推定全局等价 | 0627 与 A702 同目标同签名。60 未证实此职业受体。 |
| [A913](index.html#A913) | `CNAvenger.setCurrentAnimationShoot` | 后期职业 | — | 不推定全局等价 | 0627 与 A703 同目标同签名。60 未证实此职业受体。 |
| [A914](index.html#A914) | `CNAvenger.createAppenage` | 后期职业 | — | 不推定全局等价 | 0627 与 A704 同目标同签名。60 未证实此职业受体。 |
| [A915](index.html#A915) | `CNAvenger.isAppendageValid` | 后期职业 | — | 不推定全局等价 | 0627 与 A705 同目标同签名。60 未证实此职业受体。 |
| [A916](index.html#A916) | `CNAvenger.setAppendageValid` | 后期职业 | — | 不推定全局等价 | 0627 与 A706 同目标同签名。60 未证实此职业受体。 |
| [A917](index.html#A917) | `CNAvenger.setSuperArmorUntilTime` | 后期职业 | — | 不推定全局等价 | 0627 与 A707 同目标同签名。60 未证实此职业受体。 |
| [A918](index.html#A918) | `CNAvenger.addAimPointMark` | 后期职业 | — | 不推定全局等价 | 0627 与 A708 同目标同签名。60 未证实此职业受体。 |
| [A919](index.html#A919) | `CNAvenger.setAimPointMarkPosition` | 后期职业 | — | 不推定全局等价 | 0627 与 A709 同目标同签名。60 未证实此职业受体。 |
| [A920](index.html#A920) | `CNAvenger.getAimPosX` | 后期职业 | — | 不推定全局等价 | 0627 与 A710 同目标同签名。60 未证实此职业受体。 |
| [A921](index.html#A921) | `CNAvenger.getAimPosY` | 后期职业 | — | 不推定全局等价 | 0627 与 A711 同目标同签名。60 未证实此职业受体。 |
| [A922](index.html#A922) | `CNAvenger.removeAimPointMark` | 后期职业 | — | 不推定全局等价 | 0627 与 A712 同目标同签名。60 未证实此职业受体。 |
| [A923](index.html#A923) | `CNAvenger.addAttractAimPointMark` | 后期职业 | — | 不推定全局等价 | 0627 与 A713 同目标同签名。60 未证实此职业受体。 |
| [A924](index.html#A924) | `CNAvenger.setAttractAimPointMarkPosition` | 后期职业 | — | 不推定全局等价 | 0627 与 A714 同目标同签名。60 未证实此职业受体。 |
| [A925](index.html#A925) | `CNAvenger.getAttractAimPosX` | 后期职业 | — | 不推定全局等价 | 0627 与 A715 同目标同签名。60 未证实此职业受体。 |
| [A926](index.html#A926) | `CNAvenger.getAttractAimPosY` | 后期职业 | — | 不推定全局等价 | 0627 与 A716 同目标同签名。60 未证实此职业受体。 |
| [A927](index.html#A927) | `CNAvenger.removeAttractAimPointMark` | 后期职业 | — | 不推定全局等价 | 0627 与 A717 同目标同签名。60 未证实此职业受体。 |
| [A928](index.html#A928) | `CNAvenger.setAttractAimInfo` | 后期职业 | — | 不推定全局等价 | 0627 与 A718 同目标同签名。60 未证实此职业受体。 |
| [A929](index.html#A929) | `CNAvenger.getActiveObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A719 同目标同签名。60 未证实此职业受体。 |
| [A930](index.html#A930) | `CNAvenger.getGrabActiveObject` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。抓取目标引用没有该职业确认与释放链。60 未证实此职业受体。 |
| [A931](index.html#A931) | `CNAvenger.GetPassiveObject` | 后期职业 | — | 不推定全局等价 | 0627 与 A721 同目标同签名。60 未证实此职业受体。 |
| [A932](index.html#A932) | `CNAvenger.setSuperArmor` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。霸体设置、撤销不能直接套用普通动作属性。60 未证实此职业受体。 |
| [A933](index.html#A933) | `CNAvenger.removeSuperArmor` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。霸体设置、撤销不能直接套用普通动作属性。60 未证实此职业受体。 |
| [A934](index.html#A934) | `CNAvenger.setXScrollStart` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。相机滚动、终止与定位缺该职业触发流程。60 未证实此职业受体。 |
| [A935](index.html#A935) | `CNAvenger.setXScrollStop` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。相机滚动、终止与定位缺该职业触发流程。60 未证实此职业受体。 |
| [A936](index.html#A936) | `CNAvenger.setXScroll` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。相机滚动、终止与定位缺该职业触发流程。60 未证实此职业受体。 |
| [A937](index.html#A937) | `CNAvenger.getThrowChargeAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A938](index.html#A938) | `CNAvenger.getThrowShootAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A939](index.html#A939) | `CNAvenger.getDashAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A940](index.html#A940) | `CNAvenger.getRestAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A941](index.html#A941) | `CNAvenger.getDashAttackAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A942](index.html#A942) | `CNAvenger.getGetItemAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A943](index.html#A943) | `CNAvenger.getBuffAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A944](index.html#A944) | `CNAvenger.getAttackAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A945](index.html#A945) | `CNAvenger.getStayAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A946](index.html#A946) | `CNAvenger.getMoveAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A947](index.html#A947) | `CNAvenger.getSitAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A948](index.html#A948) | `CNAvenger.getDamageAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A949](index.html#A949) | `CNAvenger.getDownAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A950](index.html#A950) | `CNAvenger.getOverturnAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A951](index.html#A951) | `CNAvenger.getJumpAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A952](index.html#A952) | `CNAvenger.getJumpAttackAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A953](index.html#A953) | `CNAvenger.getDashAttackAni` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。动作索引依赖该职业的 CHR 和动作表，不能借普通圣职者动作补齐。60 未证实此职业受体。 |
| [A954](index.html#A954) | `CNAvenger.getAttackAni` | 后期职业 | — | 不推定全局等价 | 0627 与 A744、A745 同目标同签名。60 未证实此职业受体。 |
| [A955](index.html#A955) | `CNAvenger.getAttackAni` | 后期职业 | — | 不推定全局等价 | 0627 与 A744、A745 同目标同签名。60 未证实此职业受体。 |
| [A956](index.html#A956) | `CNAvenger.getJumpAttackInfo` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃和默认攻击信息的来源、附加索引不通用。60 未证实此职业受体。 |
| [A957](index.html#A957) | `CNAvenger.getJumpUpStartFrame` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A958](index.html#A958) | `CNAvenger.getJumpDownStartFrame` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A959](index.html#A959) | `CNAvenger.getJumpLandStartFrame` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A960](index.html#A960) | `CNAvenger.getAttackCancelStartFrameSize` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A961](index.html#A961) | `CNAvenger.getAttackCancelStartFrame` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A962](index.html#A962) | `CNAvenger.getDashAttackSlideStopFrame` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃、取消窗口和滑行帧均需该职业动作配置。60 未证实此职业受体。 |
| [A963](index.html#A963) | `CNAvenger.setAttackXVelocity` | 后期职业 | — | 不推定全局等价 | 0627 与 A753 同目标同签名。60 未证实此职业受体。 |
| [A964](index.html#A964) | `CNAvenger.setAttackXAccel` | 后期职业 | — | 不推定全局等价 | 0627 与 A754 同目标同签名。60 未证实此职业受体。 |
| [A965](index.html#A965) | `CNAvenger.setAttackXVelocityFast` | 后期职业 | — | 不推定全局等价 | 0627 与 A755 同目标同签名。60 未证实此职业受体。 |
| [A966](index.html#A966) | `CNAvenger.setAttackXAccelFast` | 后期职业 | — | 不推定全局等价 | 0627 与 A756 同目标同签名。60 未证实此职业受体。 |
| [A967](index.html#A967) | `CNAvenger.getDefaultAttackInfo` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。跳跃和默认攻击信息的来源、附加索引不通用。60 未证实此职业受体。 |
| [A968](index.html#A968) | `CNAvenger.SetEnableCancelSkill` | 后期职业 | — | 不推定全局等价 | 0627 与 A759 同目标同签名。60 未证实此职业受体。 |
| [A969](index.html#A969) | `CNAvenger.getSkillPower` | 后期职业 | — | 不推定全局等价 | 0627 与 A760 同目标同签名。60 未证实此职业受体。 |
| [A970](index.html#A970) | `CNAvenger.isEnableBackStepState` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。后跳状态与本角色身份检查没有该职业的有效受体。60 未证实此职业受体。 |
| [A971](index.html#A971) | `CNAvenger.isMyCharacter` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。后跳状态与本角色身份检查没有该职业的有效受体。60 未证实此职业受体。 |
| [A972](index.html#A972) | `CNAvenger.addPassiveSkillAttackBonusRate` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A973](index.html#A973) | `CNAvenger.removePassiveSkillAttackBonusRate` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A974](index.html#A974) | `CNAvenger.setAttackPowerWithPassive` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A975](index.html#A975) | `CNAvenger.getPowerWithPassive` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A976](index.html#A976) | `CNAvenger.getBonusRateWithPassive` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A977](index.html#A977) | `CNAvenger.getPassiveAttackRate` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。被动攻击、加成与倍率缺该职业参数读取、结算和清理链。60 未证实此职业受体。 |
| [A978](index.html#A978) | `CNAvenger.IsCommandEnable` | 后期职业 | — | 不推定全局等价 | 0627 与 A770 同目标同签名。60 未证实此职业受体。 |
| [A979](index.html#A979) | `CNAvenger.SetCameraScrollPosition` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。相机滚动、终止与定位缺该职业触发流程。60 未证实此职业受体。 |
| [A980](index.html#A980) | `CNAvenger.getVar` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本变量区分缺省、命名和静态所有权，未见 60 该职业实例。60 未证实此职业受体。 |
| [A981](index.html#A981) | `CNAvenger.getVar` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本变量区分缺省、命名和静态所有权，未见 60 该职业实例。60 未证实此职业受体。 |
| [A982](index.html#A982) | `CNAvenger.pushScriptFiles` | 后期职业 | — | 不推定全局等价 | 0627 与 A796 同目标同签名。60 未证实此职业受体。 |
| [A983](index.html#A983) | `CNAvenger.pushState` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本状态、被动对象与附加登记表缺该职业加载分派。60 未证实此职业受体。 |
| [A984](index.html#A984) | `CNAvenger.pushPassiveObj` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本状态、被动对象与附加登记表缺该职业加载分派。60 未证实此职业受体。 |
| [A985](index.html#A985) | `CNAvenger.getStaticVar` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本变量区分缺省、命名和静态所有权，未见 60 该职业实例。60 未证实此职业受体。 |
| [A986](index.html#A986) | `CNAvenger.pushAppendage` | 后期职业 | — | 不推定全局等价 | IRDSQRCharacter 未登记同目标。脚本状态、被动对象与附加登记表缺该职业加载分派。60 未证实此职业受体。 |
