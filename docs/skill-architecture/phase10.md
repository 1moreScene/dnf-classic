# 第十阶段　技能入口、物件分派与公共能力复用

本阶段处理[第九阶段后复审](../../artifacts/skill-architecture/review-after-phase9/README.md)列出的六条执行路径、九处依赖和八组重复实现。逐项依据为当前的调用者、接收方和回归。保留原版已有的分支差异，以及 60 版尚未证实的边界。旧表的“角色耦合”统计按 0627 登记计数，同一个 Rust 入口可能对应多个条目。

原始映像为本地 Citris-60 `raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文使用原映像虚拟地址。[五组复核脚本](../../tests/skill_architecture/phase10/)共用仓库的 OriginalPhysics。隔离执行时只提供指定输入、时钟和依赖，未运行原版整场战斗。复现命令见[回归说明](../../tests/skill_architecture/README.md)。

## 六条执行路径

|复审项|原版证据与处理|回归覆盖|
|---|---|---|
|房间牵引|[76FC65、77289E](../../tests/skill_architecture/phase10/room.py) 调用 5AC4A0，5AC5A9、75EE7C、65CADE 进入 5AC9A0。[Battle](../../crates/game/src/dungeon/battle/equipment.rs) 统一筛选在场队员和 APC，[角色](../../crates/game/src/jobs/player.rs) 按范围实例、接触记录或炮体查询。无来源跳过快照，同帧共用目标。|[蓝拳房间](../../crates/client/src/dungeon/equipment/tests/monk_pull_test.rs)覆盖极速飓风拳 4、刺拳猛击 78、技巧精通 14 开关、两席与朝向、换房清理。神圣组合拳 75 和远古粒子炮 97 分别以 `contact_and_field_pulls`、`pvp_damage_and_sub_pull` 检查接触与位移，未对这两项重跑完整房间判交。|
|格挡与崩山击|[78C26C、78EB25 → 56B360，B47150](../../tests/skill_architecture/phase10/swordman.py) 要求非空原发动组全部按下。[request_held_skill](../../crates/game/src/jobs/swordman/techniques/input.rs) 只匹配一次，入队成功才保存 ChargeInput。手动格挡 1 保留最短时间，自动受击格挡独立，崩山击 65 继续读主体动画时间。|[发动与打断](../../crates/game/src/jobs/swordman/techniques/charge_test.rs)对照两排快捷栏、指令、换键、松开、保持、命中停顿、拒收与退出。鬼斩 5 与噬灵鬼斩 6 的发动关系由第六阶段清单复查。|
|末日风暴 63|[657BCB、657C1B、657CF8 → 5C37C0](../../tests/skill_architecture/phase10/objects.py) 由控制端发送。945D66 查对象，945D8B 调 +2B0，D673D4 的 658A90 按技能字段 2 读两个 WORD 和一个 BYTE，658B0A 与创建的 658BB4 都进入 6588A0。频道参考 [Citris60-Server 转发路径](../../references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs#L435)。[21017 接收](../../crates/game/src/passive_object/peer/receive.rs)按物件身份统一分派，保留创建许可与控制席校验。|[玩家与 APC 双席](../../crates/game/src/jobs/fighter/common/throw/tests/grappler_tests/storm_party_test.rs)检查 15h 首个目标、1Ah 追加、错席、短参数、重发和退场。APC 5309 在夹具中选择已登记的 KEY 5，未验证 AI 自然选招概率。|
|不动明王阵 74|79F0C1 创建 250 毫秒、无限次、不立即触发的计时器。78D20D 按检查时刻重新计时。[技能实现](../../crates/game/src/jobs/swordman/asura/wave_area/mod.rs)使用 IntervalTimer。74 和幻影剑舞 73 使用 RepeatInput，攻击优先，同帧最多一次。4E4970 统计后乘 1000，经 C5C294 截断。|原指令在 0、250、900、901 毫秒轮询，只在 250、900 触发。[调速通知](../../crates/game/src/jobs/swordman/asura/wave_area_test.rs)正常轨迹为 250、500、750、1000，迟帧轨迹为 250、900、1150。[连按](../../crates/game/src/jobs/swordman/weapon_master/illusion/repeat_test.rs)另查过期与时钟边界。|
|拒收与旧施法|[58B66A 至 58B754、4E8AED、4E937E、4E940B](../../tests/skill_architecture/phase10/entry.py)分别核对物品写入、使用、受身蹲伏、增益动作。[角色入态](../../crates/game/src/jobs/player/state.rs)先通过 BuffCaster::resolve、Casting::resolve_item 或职业校验取得准备结果，再暂停旧时钟和退出。|[准备态回归](../../crates/game/src/jobs/mage/casting_test.rs)核对异常请求后原技能、进度、动作、命中停顿与附层。原版 4E8BAC 和 4E8BC9 可取缺省速度 1000，项目已有的十项参数及正速度校验继续保留。拒收时保留旧状态属于项目处理规则。|
|念气波 12|[64E390](../../tests/skill_architecture/phase10/objects.py) 先调用 4AA9E0 写 +7F4，之后区分飞行 2、爆炸 3 与蓄念炮 4。64EA63 检查 2，64EAFC 经 +2A0 请求带 XYZ 的 3。[接收器](../../crates/game/src/passive_object/peer/state.rs)在通用受击之后由 21002 认领远端转换，避免错误空参进入通用动作。|[飞行与爆炸](../../crates/game/src/jobs/fighter/common/projectiles/character/character_test.rs)验证空参 0、2、3、4、错席、重复、左右朝向、延迟到 PTL 耗尽后再接收。原版基础层能够写入状态 0，未证实正常对局存在回站立的发送方。这里限定项目队友消息，保留地图动作和通用受击。|

## 九处职责调整

|调用方|合并后保留的边界|代表性检查|
|---|---|---|
|[圣职者体术](../../crates/game/src/jobs/priest/callbacks.rs)|按圣职者职业装载，持武器、等级与前冲追击独立校验。7686DE 至 768765 通过 5619D0、56B360 取技能，虎袭只负责自己的抓取与退出。|移除虎袭实例后检查体术，另跑虎袭冲刺命中和解除。|
|[格斗家退出](../../crates/game/src/jobs/fighter/callbacks.rs)|DF2044 的 +238 为 6EC9B0，旧状态 60 经 6F87B4 到 6EDAD0。职业确认后才解码雷龙，缺失本职业实例仍报告异常。|异职业同号、声音组 25、镜头返回和物件回收。|
|[走火入魔 33](../../crates/game/src/jobs/fighter/brawler/skills/mod.rs)|6D9240 先走通用用技，再按职业与技能检查。6D9B50 和 6D9BAE 也走 +78C。常规用技和蓄念炮共用回调与眩晕提交，保留提示消失时点。|走火入魔触发、蓄念炮控制席和观察席。|
|[房间拘束目标](../../crates/client/src/dungeon/equipment.rs)|核对安装场景、范围状态、献祭、恢复和状态尝试之间的读者，移除客户端依据跨职业裸号提前组装的 HoldTarget。由 Battle 安装活动目标。|房间内两位角色共享同一 Arc，离场清理另查。|
|[驱魔场地](../../crates/game/src/dungeon/battle/equipment.rs)|复用 ObjectWorld::needs_field_target_kinds，保留 6A2800 与 6AA850 对怪物和 APC 的分类。|压制符、落雷符、玄武、白虎和已死亡物件。|
|[魔力印记](../../crates/game/src/dungeon/battle/summoner_support.rs)|5D9BC6 至 5D9C8A 核对控制权、偏移和半高。复用活动目标与坐标求值，分别判断 PvP、主控和实际接触。|控制权和坐标，跨席印记与决斗场目标。|
|[毒蛇炮与空战机械](../../crates/game/src/dungeon/battle/mechanic.rs)|共用发射者、主控、存活、已移除身份、PTL 运动核对及创建。两类接收器仍限定各自机型、枪口、角度与自爆条件。|地面机械错席、重发，男女空战武器与导弹。|
|[物件尾迹](../../crates/game/src/passive_object/frame_afterimages.rs)|visit_tails 遍历地面回调和六类尾迹。客户端保留投影和绘制，各物件保留时钟、顺序、父位置、透明度与质量规则。|[左右朝向及三档质量](../../crates/game/src/passive_object/layers_test.rs)，另跑天启之珠、念气环绕、双鹰回旋、FM-92 刺弹炮相关物件和宽屏绘制。|
|[逐帧与换房](../../crates/game/src/jobs/player/update.rs)|法师移动、动作、粒子，枪手登炮、踏射与近战准备，格斗家骑乘、圣职者觉醒准备与退出移到相应职业。角色层保留跨职业先后顺序、命中停顿及[逐步重入站立](../../crates/game/src/jobs/player/room.rs)。|普通换房、登炮中断、战斗法师地形、骑乘、钉刺射和踏射。|

## 八组公共能力

1. [normalized_power](../../crates/game/src/skill.rs) 同时供技能与物件使用。突刺、魔法粉、抛沙、枪炮师物件、杰克爆弹和附加数据共用先乘后除的原运算，保留各分母、加算顺序、零和溢出处理。
2. 嗜魂封魔斩、血气分流、崩山裂地斩和公共投掷使用 [From<&StateRequest>](../../crates/game/src/character/action_entry.rs)。保留改写目标状态和保留原时钟的续段。
3. [魔法师状态](../../crates/game/src/jobs/mage/mod.rs) 用 job_state! 单表双向转换，20 到 45 中 38 为空位。CastingSkillValues 复用 GetCastTime。
4. [外观装载](../../crates/client/src/actor_view.rs)与[投掷动作](../../crates/game/src/character/casting.rs)使用 BodyMotion::declaration。保留 LAY 独立层优先、下标和动作组校验。
5. [EffectAnimation](../../crates/game/src/jobs/player.rs) 共用未挂接初值。装载、法师与重火器精通分别保留原文解析、缓存与首次推进时机。
6. [崩山击](../../crates/game/src/jobs/swordman/common/hop/mod.rs) 对照 7980F8 至 798135，以第 3 帧时刻 resetInstant，按第 5 帧与第 3 帧时间差除以总击数，最多触发总击数减一次。789E0A 至 789E26 每轮检查一次，保留末击切换。G-1 科罗纳的物件时钟独立。
7. [SkillDocuments](../../crates/game/src/skill/documents.rs) 在同一次角色、说明或频道请求内共享职业列表，按需解析并复用 SKL。前置技能和物品说明可只取原文，频道保留独立归档及缺项处理。无跨请求缓存。
8. [equipped_skills](../../crates/server/src/dungeon.rs) 共用装备修正链、学习等级和有效等级计算。金币核对仍按正数消耗，双重投掷仍按本职业规则检查触发。

## 死亡之塔材料

[原版详情与使用](../../tests/skill_architecture/phase10/tower.py)都从 5636D0 获取需求。9D9DB6 和 9D9DE7 用原号查库存和名称，4EED1F 却先调用 B081A0，再由 4EED34 查首堆。[武神强踢 71 回归](../../crates/client/src/game_ui/skill_info/tower_material_test.rs)在死亡之塔 11000 保留详情查询 3037、实际使用查询 6515。迷妄之塔 11001 都按 3037。检查到材料请求入队，频道材料事务另用桑德尔验证。

本轮运行记录见[验证结果](../../artifacts/skill-architecture/phase10/verification.md)。原版静态地址、隔离指令执行、项目 Rust 测试及已有双端实录分开记录。没有测量相同负载下的前后性能差值。
