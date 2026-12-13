# 六职业 Lv1 初始技能核查

2026-12-13 核查未转职新角色。**六职业共 58 条初始技能，首次入场和重进均未发现漏发或等级错误。每个职业仍各有一个主动技能无法施放。** 男女神枪手各有一条浮空弹，所以六条缺口涉及五个技能名。[技能快捷栏](skill-quickslot.md)在本次核查后已接通，防具精通和生产、分解效果尚未接通。

核查依据为本机 Citris-60 1.1.0 的 `Script.pvf`、`Strings/skill.txt` 和同版本 EXE 静态证据。项目侧使用基于 `53c3349`、含当时未提交改动的工作区构建。[逐项记录](evidence/initial-skills.json)保留原声明顺序、档案行号、技能路径、原指令、参考槽位、两次入场数据、按键回放及来源 SHA-256。

## 缺少施放逻辑的主动技能

下列技能均已学到 Lv1。指令按面向右记录，回放列是本项目客户端的实际表现。

| 职业编号及名称 | 技能编号及名称 | SKL 指令 | 回放结果 |
|---|---|---|---|
| 0 鬼剑士 | 5 鬼斩 | 按住 ↑ 再按 Z | 未出招，MP 保持 140，上挑未进入冷却 |
| 1 格斗家 | 46 前踢 | 按住 ↑ 再按 Z | 出了上勾拳，MP 从 120 降到 116 |
| 2 神枪手（男） | 47 浮空弹 | 按住 → 再按 Z | 出了膝撞，MP 从 160 降到 155 |
| 3 魔法师 | 11 魔法星弹 | `[command]` 为空 | 无指令可回放。参考服分配到第 0 槽，当时缺快捷栏输入，该技能的职业入口仍未接入 |
| 4 圣职者 | 8 虎袭 | →、↓、Z 依次输入 | 出了空斩打，MP 从 100 降到 95 |
| 5 神枪手（女） | 47 浮空弹 | 按住 → 再按 Z | 出了后撩踢，MP 从 170 降到 165 |

[PlayerCharacter::update](../../crates/game/src/jobs/player.rs) 先处理[公共后跳](../../crates/game/src/character/actions.rs)，随后仅查询[鬼剑士上挑](../../crates/game/src/jobs/swordman.rs)或[其余职业的 Z 技能](../../crates/game/src/jobs/basic.rs)。鬼剑士在站立和奔跑时开放了编号 5 的指令，缺少匹配后的使用和状态请求。其余五个职业在这两个状态只开放各自的 Z 技能和公共技能。副本的[角色更新](../../crates/client/src/dungeon.rs)也调用同一入口。

## 已接通的主动技能与强制技能

每个职业另有 **169 后跳** 和 **170 强制 - 后跳**，均为 Lv1。下表两项也均为 Lv1。右列列出按参考服创角规则推导的三个主动技能槽位，按 0、1、2 排列。槽位编号不代表键盘键位。

| 职业 | Z 技能 | 强制技能 | 参考服初始快捷栏 |
|---|---|---|---|
| 鬼剑士 | 46 上挑 | 48 强制 - 上挑 | 鬼斩、上挑、后跳 |
| 格斗家 | 5 上勾拳 | 23 强制 - 上勾拳 | 上勾拳、前踢、后跳 |
| 神枪手（男） | 4 膝撞 | 84 强制 - 膝撞 | 膝撞、浮空弹、后跳 |
| 魔法师 | 12 天击 | 34 强制 - 天击 | 魔法星弹、天击、后跳 |
| 圣职者 | 1 空斩打 | 6 强制 - 空斩打 | 空斩打、虎袭、后跳 |
| 神枪手（女） | 4 后撩踢 | 84 强制 - 后撩踢 | 后撩踢、浮空弹、后跳 |

六职业都能在站立和普通攻击期间施放 Z 技能、按住 ↓ 再按 C 后跳。Z 技能触发对应动作、扣 MP 并进入冷却，后跳进入状态 6、跳跃模式 1。[公共取消条件](../../crates/game/src/character/skill_availability.rs)读取 170 的等级，各职业分别读取表内强制技能的等级。回放检查了已学习时的动作切换，未穷举全部取消帧或验证最终伤害。

## 已持有、尚未查到效果实现的被动技能

这些技能共 28 条。表头数字为技能编号，单元格中的 Lv 为技能等级。两个神枪手的初始段都没有纺织。

| 职业 | 防具精通 | 181 精工 | 182 纺织 | 184 炼金 | 179 物品分解 |
|---|---|---|---|---|---|
| 鬼剑士 | 173 重甲精通 Lv1 | Lv2 | Lv2 | Lv1 | Lv7 |
| 格斗家 | 172 轻甲精通 Lv1 | Lv3 | Lv3 | Lv1 | Lv7 |
| 神枪手（男） | 185 皮甲精通 Lv1 | Lv2 | 无 | Lv1 | Lv7 |
| 魔法师 | 187 布甲精通 Lv1 | Lv3 | Lv3 | Lv2 | Lv7 |
| 圣职者 | 173 重甲精通 Lv1 | Lv1 | Lv1 | Lv1 | Lv7 |
| 神枪手（女） | 185 皮甲精通 Lv1 | Lv2 | 无 | Lv1 | Lv7 |

项目能保存并装载这些等级。在现有角色属性、装备、物品和服务端代码中，尚未找到按防具种类应用精通加成，或按上述技能等级执行精工、纺织、炼金和物品分解的流程。这里只确认初始持有和项目接入范围，原客户端的生效条件、入口及数值规则仍待核实。

## 数据来源与验证范围

- **初始持有**。按 `character/character.lst` 读取六份 CHR 的 `[initial value]` 下的 `[skill]` 编号和等级。按 `skill/skilllist.lst` 及职业 LST 找到 SKL，读取 `[type]`、`[command]` 和 `[name]`，表 12 的中文名取自原客户端 `Strings/skill.txt`。不按 `[required level]` 筛选，也不并入转职、觉醒、装备或公会技能。参考服职业表另列编号 6，但这份 PVF 的两个 LST 都只登记 0 至 5，且没有 `thief.chr` 或 `thiefskill.lst`。
- **同版本 EXE**。[CHR 指令记录](../pvf-script/evidence/chr-exe.txt)中 `0x9073A0–0x9073D3` 选择初始段，`0x907A25–0x907A89` 读取并保存成对整数。`python tools/chr_evidence.py --check` 重建核对了五个区间。[SKL 读取](../pvf-script/skl.md)入口为 `0x91D720`。公共允许表 `0x4DC850`、取消后跳 `0x4DAB60`、技能查询 `0x56B360` 及鬼剑士分派的 REA 记录编号见逐项记录的 `rea_character_runtime`，对应[原反编译记录](evidence/character-runtime-rea.json)。
- **参考服槽位**。本机完整 `Citris60-Server-src-20261206` 的 `Services/GameServices.cs` 第 1410 行调用 `Rules/World/CharacterGrowthAndSkills.cs` 的 `ParseInitialSkills`。它按 CHR 顺序将主动技能放入快捷栏，其他技能按 `[skill class]` 分配面板槽位。[创角及选角](../../references/Citris60-Server/src/Citris60.Server/Handlers/Core/CharacterHandlers.cs)使用这份清单，[保存树和槽位](../../references/Citris60-Server/src/Citris60.Server/Data/Character/CharacterStore.Records.cs)后，选角时在详情之后用通知 19 调用 [BuildSkillInfo](../../references/Citris60-Server/src/Citris60.Server/Rules/World/WorldAndPvpPackets.cs)。这三个仓内文件与完整参考服逐字节相同。表中槽位来自源码推导，未运行参考服或原客户端。
- **项目同步**。[Rust 服务端](../../crates/server/src/player_store.rs)在首次入场建立角色进度时落库，按编号排序下发 [USERINFO 子类型 1](../../crates/protocol/src/player.rs) 的技能编号和等级。[活动角色](../../crates/client/src/active_character.rs)据此安装技能。核查时没有对应的树、槽位同步和快捷键设置装载。[技能查询](../../crates/game/src/skill/input.rs)已有快捷键判断，[玩家输入环境](../../crates/game/src/character/player_skill_environment.rs)在该次核查时缺少实际绑定。后续版本通过通知 19 同步真实槽号，等级列表的编号排序不参与键位映射。
- **复核方法**。使用独立 Cargo 构建目录，通过 [Python PVF 读取器](../../tests/reference_pvf.py)和 [CHR 声明解析](../../tests/test_chr.py)取得预期值。[Python 协议测试](../../tests/test_characters.py)在回环地址和临时 SQLite 库创建六个角色，逐一选角、返回并重进。两轮各 58 条，数据库与详情通知中的编号、等级均与 CHR 相符。没有检查已有账号的历史存档。
- **动作回放**。用 [Replay 和 play](../../tests/test_job_actions.py) 驱动 `--action-test --deterministic --job`。共 29 组，含每职业的 `Z`、`Back`、`X-Z`、`X-Back`，以及五组有指令的 `Other`。每组重置后等 32 毫秒，普攻组按 X 后等 64 毫秒，后跳组按住 ↓ 16 毫秒再按 C。其余组合按住方向 32 毫秒再按 Z，虎袭依次点按 →、↓、Z，间隔各 32 毫秒。记录按键前后及 176 毫秒后的状态。这些结果仅覆盖本项目离屏回放，未验证原客户端实机表现或联机结算。
