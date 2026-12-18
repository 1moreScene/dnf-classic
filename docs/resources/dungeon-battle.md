# 普通地下城的怪物、过门与结算

双人通关洛兰的机制和验证见[组队战斗、经验与通关](party-combat.md)。单人已用正式客户端的离屏回放打通普通难度洛兰和洛兰深处。两图都通过[普通地图](dungeon-maps.md)的共用逻辑进入，没有按地下城编号分派战斗或通关。洛兰深处的测试角色在临时数据库设为最低入场等级 2。方向键移动和过门，默认 X 普攻和拾取，Z 施放职业指令技能。普通通关后可分别选择免费牌和黄金牌。免费牌超时优先本席空牌。翻牌后通过 [EPLP](dungeon-result.md) 再次挑战、选择其他地下城或返回城镇。

## 来源与证据范围

- 映像基址 `0x400000`。本地 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。本地 `dnf-client/Script.pvf` 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。可用 `python tools/dungeon_evidence.py --check` 重算[分派表和指令范围](evidence/dungeon-exe.json)。
- 本次静态核对的 REA 记录 `ev_2af89ac3a379e7e604f415cc3d4177b0da9ba3c40d9e81ee78da43719f199b0d` 只用于核对本地 EXE 身份。通知字段顺序来自同一文件的指令和下列参考服源码，未运行原版客户端。
- 联机控制端参考本机 Citris60-Server-src-20261206 的 `src/Citris60.Server`。下表是所读文件的 SHA-256。参考服实现、客户端静态分析和 Rust 联调分别作为证据。没有与运行中的原版客户端联机对照。

| 相对路径 | SHA-256 |
| --- | --- |
| Data/Dungeon/DungeonLoader.cs | `c6424e859232b2d423f8d49936ac0c63eb35137b105c700ac2957c23dca92b0e` |
| Handlers/Dungeon/DungeonRoomsHandler.cs | `620628696078ab8d048f4c127f1aab8c7ca79fc30675718f01d8b6aecab1f9d1` |
| Handlers/Dungeon/CombatHandler.cs | `6882bb99b602a27f74a5520c4b8cc529909ee621038ddd41d16738cf1266130c` |
| Handlers/Dungeon/MonsterExperienceHandler.cs | `1421b154ab3b954214f474086e5f63f3905de8076cada4277d280bf30e405409` |
| Data/Character/CharacterStore.Experience.cs | `f707874429191922dcad88dc019a723c61710af3d259a432a0f19323a6ccafcc` |
| Rules/World/ExperienceAndFatigueRules.cs | `ab5d4a161fdd32d5a37b6d9273ada33ae26570164c7494a37ab9043a83de967a` |
| Handlers/Dungeon/SettlementHandler.cs | `ee1aebefbfef89cddf3e456b0430700121075fa6be48a95c36b635cac434a15a` |
| Rules/Dungeon/DropAndLootRules.cs | `91473ca247bd6de6c69f36069d44dc36a3274d1b0154398c558d1a3e6e6f5dc0` |
| 服务端根目录 config/rank_system.etc | `44beca4757e17e39adfbaa32d5f38309c5ab7bb5efedebc324e4d7d36c2be057` |

## 生成与运行

[怪物等级、HP 与血条](monster-health.md)列出了通知、原版四张数表、精英和领主倍率、多人分支与实际渲染路径。怪物资源命令还生成 `dungeon-monster-hud.json`、两个 `monster_hud_*.npk`、`Strings/monster.txt` 和[怪物命中音](combat-audio.md#怪物命中音)。

1. `0x42A58E…0x42A6D5 → 0x404F60` 解码通知 29 的每行 11 字节。见[字段顺序](dungeon-entry.md)。`0x494520` 遍历实例，`0x49538C…0x495395 → 0x7C22C0` 传模板、等级、0、1。`0x495625 → 0x51F090` 写入摆放位置，`0x4957CF → 0x52D200` 继续初始化。客户端核对当前 MAP 的行号、模板和本房 UID 唯一性。
2. `DungeonLoader.cs` 第 181 至 277、653 至 750、857 至 921 行及 `Session/Core/SessionContracts.cs` 第 209 行给出摆放、复制、精英抽取和首个实例编号。常规行和条件行按原序号取回，固定、半数、按人数分别生成 1、人数除二向上取整、人数份。实例从 10000 递增。自动等级取 DGN 基准等级加 MAP 偏移。MAP 精英按行、DGN 精英按展开后的实例选取，排除指定编号区间和非敌方阵营。未复原精英词缀效果。按 `DungeonAndTowerPackets.cs` 第 300、313 行只把阵营 100 纳入清房与领主检查。MAP 5802、5803 的友方行仅播放待机。
3. `DungeonLoader.BuildBossHuntPlan`、`AppendBossHuntMonsters` 和 `DungeonRoomsHandler.cs` 第 155、478 行规定领主房的击杀限制。排除本局起点和领主格，在所有候选 MAP 都具有相应条件行的格子中逐次抽取。进入新房时只追加选中的目标，重访不会重复生成。地下城 35、37 使用这一条件，尚未联调这两个地下城全程。
4. `0x903DE0` 的 [MOB](../pvf-script/mob.md) 读取点包括 `0x9040B2` 能力、`0x9046D1` 视野、`0x90494D` 最近目标、`0x904AC9` 好战性、`0x904AFE` 攻击间隔、`0x9051EB` 攻击类型、`0x905447` 待机和 `0x905C8F` 投掷帧。表 `0xDF48A4` 对应 CNAIMonster，`0xDFCE74` 和 `0xDFC77C` 对应 CNGoblinGoblin 和 CNGoblinStoner。虚表槽 `+0x6DC → 0x500D20` 使用位置和实例编号初始化，经 `+0x618 → 0x5009D0` 区分普通与领主。两类哥布林的 `+0x6E4` 分别指向 `0x848590` 和 `0x8516C0`，另见 `0x7CF9B0 → 0x50B180`。这些入口不足以确定精确的决策权重。
5. 当前 Rust 行为由怪物控制端按最近存活敌对目标的距离激活，逐轴检查场景通行，向目标移动，在可及动作中轮换，攻击中固定朝向。可及范围由整段 ANI 的攻击框或 PTL 射程确定，实际命中按攻击帧检查。受击可以中断，死亡使用独立时钟淡出并移交显示效果。怪物 2 的投掷帧通过原 OBJ、PTL 生成独立实例。投掷、碰撞、命中历史和贯穿销毁共用被动对象执行器。[普通召唤物](party-combat.md#召唤来源与控制者)复用这套动作和碰撞，单独追溯攻击来源。绕障寻路、专用决策、部分 ACT 触发及具体召唤技能仍未接入。
6. 三维框求交后以对象编号去重，复用 `0x4F8B90` 方向、`0x4FBCE0 → 0x4A15D0` 接触点特效、`0x4C1660 → 0x4FD290 → 0x9373F0` 直接伤害及角色 HP 请求。见[公共命中接收](character-hit-receive.md)和[命中反馈](hit-feedback.md)。普通玩家和怪物的攻防输入共用基础字段。尚未完整接入延迟伤害、特殊浮空和倒地保护、异常状态、技能专用命中回调和原版全部打击反馈。

## 怪物位置校正

`DFCE74+17C → 506F50` 和 `DF48A4+17C → 7ACAC0 → 506F50` 进入公共逻辑。`506F79 → 4A8E70` 比较控制者和本地角色，`506FAB` 通过虚表 `+B8` 检查当前脚底。`506FBB…506FE4` 给 `+BC → 4A61A0` 传入上限 300、方向 5、步长 3。成功路径 `506FEE…507016` 保留原 Z，设置坐标并调用 `5228A0` 同步运动。失败分支指向 `D2B01C`。同版搜索只识别 −1、0、1，方向 5 经 `4A646A → 4A65EA → 4A6386` 失败。项目改用该函数的全方向分支，在本机接管可行走怪物时检查已叠加门图块的地图，合法点原样保留，无解时也保留原坐标。远端沿用 04，不另行选点。

山脊首房的右门 OBJ 604 在 (865,399) 叠加 RightDoor.til。第二只战士中心为 (759,374)，脚底宽 40、深 10。右侧碰到第 48 列的禁行格，向左一像素仍不可通行。按上述搜索得到 (747,374)。房间号、门编号和坐标仅用于回归测试。

## 霸体描边与 STUCK

怪物的受击反应和描边共同读取主体帧的伤害类型 1。角色与怪物共用 [4BAF30 和 4BC3A0 的主体描边](character-action-effects.md)，按对象时钟计算颜色与进入倍率。主体与 EQU 同步之后，在第一层之前画一次轮廓。状态附层、投掷物和地面物品不参与。

`4FB855 → 4FB9E6` 在防御类型不为 2 时调用目标虚表 `+328 → 4FE900`。接触框中心 X、Z 和目标 Y 在回调时确定。`4FE9A1` 读取 Guard/Spark.ani，跟随打击方向。`4FEA4F` 另建 Common/HitEffect/Animation/Stuck.ani，`4FEAC9` 将 Z 增加 30，文字不翻转。两者经 `ADE260` 和 `51F090` 生成和登记，分别播放 250 和 600 毫秒。复用命中回调与已有 13 的 STUCK 位，按目标接收结果显示，不再抽取伤害或命中随机数。客户端按各自的 ANI 时钟回收。火花复用 masteryguard-resources，文字由 [打包脚本](../../tools/pack_damage_number.py) 从同版 sprite_common_hiteffect.NPK 单独打包。

## 怪物受击与动作速度

原版地址与版本见本页开头。可复核[原映像区间和虚表](evidence/dungeon-exe.json)的 `monster_hit_reaction`，以及[原指令回放](../../tests/test_monster_reaction.py)。以下覆盖存活的普通怪物以及共用这套动作的召唤物。

1. 哥布林的受击入口经 `DFCE74+274 → 848530 → 50A220 → 50B15E → 4C1660`。命中暂停经 `4FB830`，`4C1E2B` 调用 `+404 → 4BE410` 检查反应类型和霸体。站立受击走状态 3，浮空或倒地走状态 4。`4C1EDB…4C1F16` 对已经处于 3 的对象用 1 减原序号，否则取随机数低位。`+398 → 4BB3E0` 按序号选择受击主体。怪物使用对应 ANI 或 ACT 的主体与 EQU 图层。只有一种受击主体时使用可用的一种。
2. `+238 → 849B90 → 50EF20 → 50F83C → 4CA0D0` 进入公共动作。状态 3 在 `4CA555` 调用 `+540 → 4C9960`，从参数、恢复值和 ETC 规则计算速度、加速度和时长，写入 `+1F74`。`50DEEA → 4CBD70 → 4CC623` 比较状态时钟 `+1E28` 与该时长，普通分支在到期时经 `4CCFF9` 请求状态 0。洛兰哥布林两份受击 ANI 各只有一帧，延迟 10000 毫秒。该帧仍保留受击框，继续被命中可以重新计算反应。1 级恢复值 500、100% 受击且无额外修正的样本中，原函数返回速度 400、加速度 −2666 和硬直 375 毫秒。命中暂停单独计算。
3. `904466…9045A6` 读取移动、攻击和恢复的等级端点，`927440/927573/9277D3` 插值。状态 0 经 `4CA1AF`、`+450 → 7A69D0` 和 `4C8C80` 应用直行和斜行的两轴参数。状态 8 在 `4CB892` 将两个来源都设为 2。`4C8F20 → 4C8EB0` 的来源 1 和 2 分别取 `4C94B0`、`4C4570`。动画倍率经 `4C9170 → ADE170` 消费。普通哥布林的移动值 300 对应水平直行约每秒 42.9 像素，攻击值 400 对应 40% 动画速度。投掷和近身判定仍按实际进入的攻击帧执行。状态 3、4 经 `4CA5AF`、`4CAC25` 恢复固定倍率。难度对两项属性分别做加法和乘法。普通哥布林直接使用 ANI，`501967 → 50B660` 控制检查时机，入场满 3000 毫秒才允许检查。浮动间隔、移动计时和目前的追击差异见 [AI 与 ACT 核对记录](../pvf-script/ai-act.md)。
4. `907018 → 514AD8` 安装 `[lie frame]`，`4CA65E…4CADCD` 选择浮空、着地、恢复阶段，`4CC670…4CCC39` 更新。恢复后 `4C9660` 检查控制权及起身动作，状态 1 播完经 `4CC5A7` 回到站立。PVF 的 `spider/slotor1` 引用缺失的 Sit.ani，按无坐姿处理。未声明阶段时，`55A11F` 可见初值为零。项目优先使用 MOB 声明。缺省时对照同版 monster/goblin/sample.mob 和 monster/newmonsters/bantu/wolfpatriarch/turmanbash.mob 的完整时序，只有起手延迟不同时还要逐项核对图像帧号。没有匹配项时保留零初值。这个对照方法属于项目修正，尚未证明 EXE 使用相同的推断。山脊战士的 BfAnimation/Down.ani 和后一份范例均使用图像 23 到 26，后三帧分别为 80、200、500 毫秒。范例声明为 `0 1 0 1 2`。按 `4CC670` 和 `4CCA05` 检查垂直速度，按 `4CAC91…4CADB6` 进入反弹及恢复。项目在物理阶段结束前限制 ANI 推进，避免提前触发后面阶段的声音和碰撞框。上升与下降分别取帧 0、1，反弹复用这两帧，最后触地才从帧 2 播到帧 3。
5. [怪物控制者](party-combat.md#房主与怪物控制者)通过 05 发送状态 3 的方向、倍率、序号、攻击类型、僵直度以及可选击退参数。状态 4 使用方向、阶段、种类、水平推力和浮空量。项目先安装受击状态，再用 04 校正坐标、速度、加速度及剩余时间，恢复与换主沿用同一对象。非控制端接收 13 的暂停和命中效果，等待控制端决定后继状态。状态 5 和频道死亡确认清除活动受击运动。未验证原版客户端混编通关。

`test_dungeon_battle.DungeonBattle.test_single_hit_recovery` 通过正常登录进入洛兰，首次受击后松键，连续采集同一 UID 的 60 帧。检查 HP 保持正值且不再变化、硬直内发生击退、随后重新行动，输出至 `artifacts/dungeon/monster-recovery.json`。游戏库的 `goblin_hit_recovery` 检查延迟边界与连击，`goblin_reaction_sync` 以两份真实房间实例和 NUDP 重复投递检查状态及参数。`goblin_takeover_during_hit` 在受击中重发基准并让原控制者离开，检查接管后仍按原来的截止时间恢复。四端 `test_party_combat.PartyCombat.test_monster_gauge` 核对同一 UID 的受击序号及后续行动，记录在 `artifacts/dungeon/monster-recovery-four.json`。

## 频道与结算

| 阶段 | 已追踪的入口 | 本次接入 |
| --- | --- | --- |
| 击杀 | `0x50B9ED…0x50BD65`、`0x4D25FB…0x4D291D`、`0x42C9DE` | 命令 42 携带怪物 UID、击杀者、四个四字节值、贡献行数、每行十字节及尾部。控制该怪物的客户端发包，频道核对本房报告者、击杀者身份和仍存活的 UID，确认一次，通知 38 携带掉落与标志。当前不填贡献表，未核实的计数保持零。 |
| 领主 | `0x4BB2F0…0x4BB359`、`0x4350A6` | 另收命令 127，核对角色、领主和 `0x936560` 槽表值。允许先确认或先死亡。仅领主坐标、领主检查、全部死亡同时成立才发一次通知 31。 |
| 开门 | `0x622650`、`0x491601 → 0x92ACD0`、`0x54F0A0 → 0x48FB40`、`0x54F2B2 → 0x92AD50` | 收齐 38 后按方向切换通道附件，模式 0 常驻、1 关闭、2 开启。左门矩形为 (x,y−53,120,106)，右门为 (x−120,y−53,120,106)，上下为 (x−70,y−20,140,40)。按向门的方向键才提交，避免回到旧房立即折返。 |
| 切图 | `0x54F701 → 0x48FE10`、`0x550E7F → 0x48F720 → 0x48F550`、`0x550EB0 → 0x549870` | 命令 48 由服务端核对相邻格、报送位置、存活和领主条件，成功后 29、40、30。用角色编号乘地图编号在对面门区搜索落点。角色生命、背包和地面物品保留，复用房间不再次发放经验。 |
| 拾取 | `0x4883AF…0x488512`、`0x42D4A5` | 按[地面物品与组队分配](dungeon-loot.md)抛落，状态 13 与选择窗口提交 46。频道按房间和 UID 领取一次，事务提交后更新 39 和 14。 |
| 评分 | `0x42AF89`、`0x42AFDC…0x42B15B`、`0x52C470`、`0x52CEBF…0x52D11A` | 按 28 字节提交 49，按参考服限定分数范围。客户端按席位累计连击、过量击杀、破招、背击与受击。全队共用队长提交的分数，见[评分](party-combat.md#评分和入账)。 |
| 发奖 | `0x42BB35`、`0x42BC8A`、`0xAA36E7…0xAA371F` | 34 发结果，37 同步经验，首次普通通关另有通知 5，35 发各自的经验分项和四席奖励。收到 35 后启动评分和翻牌，选牌用 74 领取金币与可选装备。黄金牌的实际扣费和奖励写入同一事务。 |
| 经验显示 | `0x440607`、`0xAA2A20`、`0xAA1662…0xAA1757`、`0xBB69F0`、`0xBB6F39` | 从 `data/ui/newresult.sd` 读取三组坐标，Result.img 的 139、173 帧显示背景及标题，151 至 160 显示数字，间隔 −4。画面合计通关基本经验、评级经验、装扮经验和适用频道经验，组队经验已计入基本经验，击杀经验另在聊天区显示。分阶段显示见下文。 |

经验使用参考服 `monster_reward_ref`、`A66BaseExperiencePenalty`、`CalculateCitrisBaseClearExp` 和 PVF 的 `etc/serverparameter.etc`。参考服 `CombatHandler.cs` 第 316 行、`GameServices.cs` 第 839、899 行和 `DropAndLootRules.cs` 的 `Chance` 使用地下城基准等级选择掉落概率区间，金币金额使用实际怪物等级。金币概率及区间取 `itemdropinfo_monseter.etc`、`itemdropinfo_common.etc`、`itemdropinfo_clearreward.etc`。普通表、独立表、指定表和世界掉落见[副本掉落](dungeon-loot.md)，通关奖励另按清场比例与品级抽取装备。PVF 缺少 `etc/ranksysteminfo.etc` 时按参考服读取随构建嵌入的 `config/rank_system.etc`。经验和通关记录在同一事务提交。重新选角按账号合并每张图的最高难度，城镇门查询该记录。普通通关解锁值为 1，其他难度仍未开放。

`0x42BCF7 → 0x42BCFE` 把通知 35 的第四个双字读入栈上 `-0x68C`，`0x42BD73` 读取频道项。与 `CitrisCompat.AdaptCitrisClearReward` 及 `DropAndLootRules.BuildClearReward` 对照后，装扮经验取正文偏移 13，频道经验取偏移 34。参考服 `SettlementHandler.cs` 第 326 行起检查穿戴空间 3 的 0 至 8 槽，排除空物品及过期装扮。本人或仍在队内的任一角色满足条件即可，单人 2%，多人 5%，只计算一次。`ExperienceAndFatigueRules.cs` 第 466 至 526 行对符合条件的装扮和频道分项各自设 1 点下限，满级由 `SettlementHandler` 排除。见[组队通知与事务](party-combat.md)。

**边界**　当前频道核验 42 和 127 的报告者是否拥有该地图怪物的控制权，实际命中和 HP 仍由控制端计算。组队已同步移动、动作、生命和击杀，组队击杀经验按存活状态逐人入账。怪物初始由房主控制，随后按[逐怪分配](party-combat.md#房主与怪物控制者)切换控制者。普通候选 MAP 中 31 张有 `[ai character]`，地下城 37 的 7027 至 7030 及 140 的 16009 由该表提供领主，已接入地图角色的击杀和领主校验。地下城 37 的自然刷怪、换装、换主和结算见[暗影迷宫回环验证](../pvf-script/ai-act.md#暗影迷宫回环验证)。地下城 140 尚未完成同等双端实战验证。任务、门票、特殊模式、破坏物品与正式退出流程另待接入。

## 怪物死亡与清房动作

地址以本页所列的 `raw-exe/DNF.exe` 为准。可逐段核对[原映像与脚本摘要](evidence/dungeon-exe.json)内的 `monster_die_effect`、`room_rest` 和[执行取样](evidence/monster-death.json)。这里覆盖普通显示模式和已接入的地下城怪物。

1. `9053D0…90540C` 读取 MOB 的 `[die effect]` 三个整数，`511B0B` 把 `+820/+824/+828` 复制到怪物的 `+2450/+2454/+2458`。`4BAE80 → 4BE55D` 的直接死亡分支按攻击的水平推力至少 150 或击退值为 1 选择方向参数 3、4。否则浮空量至少 400 传 5，其余传 2。`4CCBCB` 倒地恢复传 1，`4CBF49` 缺倒地动作传 2。`4C22DB → 50F483` 读状态 5 的首个参数，零跳过效果。当前按已支持的命中反应选择参数，未复原所有浮空、倒地恢复及特殊怪物死亡分支。
2. `50F5D3` 通过 `+244` 取最大 HP，`+44` 取实例号。两者相乘作为 `92B830` 种子，结果取余 101 后由 `BC7400` 在 100 至 250 毫秒间插值。`50E886…50E99A` 在最后 100 毫秒淡出，时间到经 `+67C → 50B870 → 50B970` 进入注销及控制端报告路径。哥布林、投掷哥布林和牛头兵的 Down.ani 均含两个 10000 毫秒长帧。原先依赖倒地动画播完才隐藏会让尸体停留约 20 秒。[死亡时钟](../../crates/game/src/dungeon/battle/death.rs)现在单独控制主体与装备层，保留频道确认和掉落所需的 UID、位置及归属。换主和双通道顺序见[组队战斗](party-combat.md)。
3. `50F6E0 → 51AE50 → 880E70` 创建独立显示对象，`51F090` 登记。`50F77F` 传入怪物位置，Z 加待机主体首帧高度的一半，按 `4CBE14 → AD61F0` 取图像裁剪、ANI 偏移和缩放。普通显示模式下第三个整数取反，位值 8、2、1、4 分别启用闪光、血迹、尸块和烟雾。`44EF81`、`880FF2` 装入公共资源，`881170` 推进时间。重量限制在 30000 至 170000 之间，线性插值得到发射宽度 50 至 150、尸块数 10 至 30、缩放 0.5 至 1、血迹数 8 至 20。
4. `8815B4…881748` 的初速、倾角、张角依次为参数 1、2 的 `400/0/100`，参数 3、4 的 `700/±70/40` 和参数 5 的 `800/0/10`。`8817B7…88191F` 用第二个整数索引 `Monster/Common/m%04d.img`，每块取 0 至 3 的一帧覆盖 ANI 的空图像引用。`88199E…881E74` 在 100 毫秒后于 Z=30 发烟。复用 PTL 和 ANI 的发射、重力、落地、旋转、透明度及生存期，尸块由 MonsterDiePiece.ptl 在 3000 毫秒后清理。各端本地选择图帧。未对照每一块的随机轨迹。低、中、高档使用 PTL 的显示比例，自动档沿用现有场景粒子档位。缺少声明、禁用尸块或没有正图号时不补造尸块，其他显示模式未核实。`test_death_images` 独立检查 `monster.lst` 中 656 个 MOB，430 个启用尸块。普通候选地图引用的 227 个模板中，155 个启用尸块，50 个禁用该位，22 个未声明 `[die effect]`。
5. `907CCA` 读取 CHR 的 `[rest motion]` 到 `+C10`，`4EADEA…4EAE65`、`4F1CB6` 关联角色 `+2490`，装备层见 `8DCB34`。`51C2F9…51C41F` 在没有敌对对象时清除世界 `+12C`，`51F2A0` 在敌人进入时恢复。`4ED0AE…4ED20E` 在站立且待机时比较 `+394` 的 Waiting 和 `+600` 的 Rest，仅当前动作匹配时通过 `+FC` 和 `AD9BC0(1)` 切换并复位一次。客户端按当前房间存活的敌对怪物判断，对自己和队友同时生效。友方召唤物不阻止休息，攻击、移动、受击及死亡不被打断。再次进入有敌人的房间恢复战斗待机。开门仍需频道确认。

## 复查

准备好城镇、角色、选项和动作素材后执行 `python tools/dungeon_resources.py`。已有地图时可单独执行 `python tools/monster_resources.py`。升级旧清单时追加 `--refresh-manifests`，只在打包内容相同时更新派生摘要。只从本机 Citris-60 选取 IMG，得到 `dnf-client/ImagePacks2/dungeon_monsters.npk` 和 `dnf-client/dungeon-monsters-resources.json`，本次包含 237 个 IMG、2754 个脚本摘要。同一命令还会从 `monster.lst` 收集声明 `[summon skill status up rate]` 的 18 个 MOB，按动作、装备和投掷对象追踪引用，排除已打包的 IMG，生成 `dnf-client/ImagePacks2/dungeon_summons.npk` 和 `dnf-client/dungeon-summons-resources.json`。该增量包包含 12 个 IMG 和 145 个脚本摘要。死亡效果另从 `sprite_monster_common.NPK` 选取 MOB 引用的 29 份尸块图集及闪光、血迹和烟雾图集，生成 `dnf-client/ImagePacks2/dungeon_deaths.npk` 和 `dnf-client/dungeon-deaths-resources.json`，共 32 个 IMG、438 个脚本摘要。派生资源不进 Git。

```powershell
cargo build --locked --offline --workspace
cargo test --locked --offline -p dnf-server dungeon::play
cargo build --locked --offline -p dnf-game --example dungeon_probe --example dungeon_catalog
cargo build --locked --offline -p dnf-client --example dungeon_maps_probe --example town_area_probe
python tools/dungeon_evidence.py --check
$env:PYTHONPATH='tests;tools'
python -X utf8 -m unittest -v test_monster_death test_party_combat test_dungeon_battle test_dungeon test_dungeon_maps test_dungeon_session test_entry_review
```

`test_monster_death` 在隔离的原映像中执行三组死亡计时与透明度、五组尸块参数，以及待机与休息的双向切换和无关动作保护。Rust 的 `native_death_samples` 使用相同数据核对延迟、粒子参数及回收。`death_effect_once` 和 `summon_death_and_destroy` 分别检查击杀确认前后的单次发射、召唤物击杀和主动注销的区别。`room_rest_all_jobs` 取六职业 CHR 检查休息切换。洛兰和洛兰深处的单人回放另检查淡出、哥布林和牛头兵的尸块图号、清房后 Rest 的连续帧、粒子到期与下个房间恢复待机。组队回放检查两端的尸块和队友待机。

`test_dungeon_maps` 检查 823 张候选 MAP 的普通与条件行装入，包含仅由 AI 角色组成、常规列表为空的房间。此项不验证 AI 有效性和通关。独立协议回放覆盖未清房、冒用击杀者、重复死亡、错误门区、折返、拾取、领主校验、重复结算和重复领奖。两次单人回放只以键盘和帧时间驱动战斗，用客户端输出的通行样本选择走位。临时 SQLite 库检查经验、金币和记录，返回选角后走向同一扇城镇门，检查只完成洛兰时仍显示教程 19，完成洛兰深处时实际进入城镇 2。再用独立连接重新选角验证通知 5。服务端测试覆盖 69 种布局的刷怪、讨伐目标、经验和金币表，还用内存数据库检查堆叠、满栏和重复拾取。回放和截图位于 `artifacts/dungeon`。

## 最后一击和通关窗口

本节沿用文首的原始 EXE、PVF 和参考服版本。[指令区段](evidence/dungeon-exe.json)中的 `boss_finale` 和 `dungeon_result` 另与本机 Citris-60 的 DNF.exe 逐段对过。安装版 SHA-256 为 `f76879c6bee75b29ca74807cb51e911b28abca5326a4d9c4f303801b7e532350`。两份映像的整文件哈希不同。本次原版窗口捕获未获得有效连续画面，以下时序取自代码，截图取自 Rust 客户端。

| 环节 | 原版地址和参考服入口 | 当前实现与验证边界 |
| --- | --- | --- |
| 触发 | `50729D / 4EF6DD → 4C3A30 → 4C3E3C…4C3F90` | 生命归零后由领主控制者经虚表 `+570` 提交 127。普通地图以类型 3 的敌方领主计数，最后一名死亡时只触发一次。普通 MAP 没有扩展到原程序的类型 8 和特殊模板分支。 |
| 最后一击 | `4C176D`、`4C3940 → ADE260 → 4A1690 → 51F090` | 保存最近接触框的前三轴，原程序从 `+226C` 取位置。使用 `common/commoneffect/animation/laststrikeforkillboss.ani` 和 `R_STAGE_FINALE`。主体、独立对象和召唤物攻击复用同一渲染入口。对端先收到 38 而无接触数据时，项目采用怪物位置。 |
| 慢动作 | `54AAC0(6000,30,…)`、`550471 → 549430…5495A6`、`43F720` | `timeGetTime` 差值小于 2100 毫秒用 5%，之后至 3850 毫秒用 30%，再用完整差值向 100% 插值，到 3920 毫秒恢复。Rust 按各段累计毫秒，角色、怪物、战斗物件、命中特效和粒子使用战斗时间。网络轮询和通关窗口继续使用实际时间。 |
| 清场 | `4350A6…43516A → 51D230(100) → 51D46B`、`CombatHandler.cs` 的领主检查和 `tickBossClear` | 127 的第二字节确认同房所有领主通过检查。各端只对自己控制的存活敌方地图对象发起死亡，保留装饰、已死对象与角色召唤物。普通死亡照常发 05、0C 和 42。参考服超时补结算的击杀者为 `ushort.MaxValue`，项目在清场期间也允许这些小怪的控制者用这个值报告无主死亡。即使 42 缺失，频道仍会在一秒后处理该房间的剩余敌人。重复 42 和多席唤醒都受同一房间存活表约束。 |
| 评分 | `42BB35`、`42BC8A…42C27F`、`AA10C0`、`AA18C0`、`52D23C…52D27A` | 34 和 35 分别提供结果和奖励。总分上限 140，操作及技巧各以 70 为进度条上限。评级章由 `52C470 → AA07D0` 的分档选择，采用提交 49 时的本地评分。经验金额使用通知 35，避免把组队奖励重复计入。 |
| 翻牌 | `AA2F70`、`AA3070`、`42C033`、`AA7A50`、`AA5F71 → AA36D0/AA3730`、`AA8398…AA844B` | 免费牌与黄金牌独立确定席位，头像、牌面、计时和结算后操作见[普通地下城结算](dungeon-result.md)。 |

运行 `python tools/monster_resources.py` 会按 ANI 的 IMG 引用、Reward.img 及 audio.xml 构建 `dungeon-finale-resources.json` 和 `dungeon-finale-audio.json` 对应的增量包。资源只在本地生成。可用 `python tools/dungeon_evidence.py --check`、`test_monster_control.MasterControl.test_installed_ranges` 和 `test_dungeon_maps.OrdinaryMaps.test_packages` 复查。

`test_dungeon_battle` 在洛兰点击第三张牌，在洛兰深处等待超时。另用 `test_final_boss_timeout` 留下领主房普通怪，核对提前、有效、迟到三种报告和空闲时的死亡、经验、通关顺序。Rust 的 `last_boss_sweep` 使用实际地图模板和召唤报文构造双领主房，区分被委派、未委派、友方及已死对象。窗口的 `competing_cards` 覆盖抢同一张、重复点击和计时回绕。

## 任务相关的房间与挑战状态

[复活币](quest.md#不使用复活币)的付款次数和整队复活次数按挑战保存，换房不归零。[护送](quest.md#护送)的地图友军保留运行编号，客户端在目标房间检查模板与存活状态，频道检查地图、清场和登记。房间清场还会为符合条件的[出战宠物](quest.md#出战宠物与进化)结算经验。
