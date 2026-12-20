# EtcParameter.etc 与 CreatureCommon.cre

来源固定为本项目 `raw-exe/DNF.exe`（SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）和当前完整 `Script.pvf`。`44BCD1` 明确指定 `Etc/EtcParameter.etc`，并不装载 `EtcParameter1.etc`。`531C20 → 902DD0` 从 Creature 目录装载 `Common/creatureCommon.cre`。可复核指令与 REA 输出见 [公共角色证据](../resources/evidence/character-runtime-exe.json) 和 [REA 证据选集](../resources/evidence/character-runtime-rea.json)。

`crates/pvf/src/parameter.rs` 保留声明顺序、原标签大小写、原数值拼写、反引号文本和语言表引用。反引号中的 `[aura]` 是文本，不能误作结束前一声明的新标签。源文件中 `[/pvp hit recovery by damage motion time]` 的拼写与开标签不同，也按原文保留。未知标签明确诊断。

`EtcParameterDocument` 识别原入口的全部 54 个开标签及来源结束标签。除下述已核对消费者外，其它声明的数据完整保留，但尚未将声明读取宣称为其对应的运行时机制；武器强化和增幅的两张表及其绘制见[武器光晕](upgrade.md#武器光晕)。

| 声明组 | 全部原开标签 |
| --- | --- |
| 版本及连接资料 | `[nation code]`、`[script version]`、`[test channel server info]`、`[first channel server info]`、`[real channel server info]`、`[196 channel server info]`、`[devzone channel server info]` |
| 基础数值 | `[durability decrease rate]`、`[skill durability decrease rate]`、`[equipment weight constant]`、`[damage fomula constant]`、`[summoned monster status up rate]`、`[gunner dash attack speed revision]`、`[divine armor defense constant]`、`[hit recovery max]`、`[hit delay time max]`、`[hit delay time min]`、`[stand up invincible time]` |
| 均衡及 PvP | `[PVP equalization]`、`[PVP equalization for tournament]`、`[assault equalization]`、`[PVP slave hp equalization]`、`[PVP slave hp equalization for tournament]`、`[PVP skill damage equalization rate]`、`[PVP high skill initial cool time rate]`、`[active status user to user damage rate]`、`[pvp serial lose prevetion]`、`[assault extra revision]`、`[tournament mp rate]`、`[pvp defense bonus]`、`[pvp stuck bonus by damage motion time]`、`[pvp hit recovery bonus by damage motion time]`、`[pvp avatar cooltime]`、`[pvp title cooltime]` |
| 文字与效果 | `[tutorial message]`、`[prohibited name]`、`[upgrade effect]`、`[season2 upgrade effect]`、`[image download url]`、`[grow video download url]` |
| 怪物倍率 | `[light server monster move speed]`、`[light server monster attack speed]`、`[light server monster hitrecovery]`、`[light server monster hpmax]`、`[light server monster physical attack]`、`[light server monster physical defence]`、`[light server monster magical attack]`、`[light server monster magical defence]`、`[boss monster hpregen rate]` |
| 其它 | `[radio time]`、`[second radio time]`、`[radio day]`、`[first loading MAX]`、`[stat random variation]` |

`[damage fomula constant]` 的 `fomula` 是原拼写，共 19 个 f32；重复声明按顺序覆盖整组。`44C03F..44C22D` 的实际写入顺序如下，前十三项已经由公共伤害消费者读取，后六项完整保留于文档，尚不补造术语：

| 下标 | 原全局槽 | 已核对含义 |
| --- | --- | --- |
| 0 | `114F074` | 物理基础攻击的力量除数 |
| 1 | `114EFEC` | 力量平加除数 |
| 2 | `114F02C` | 物理防御的等级项系数 |
| 3 | `114F014` | 体力平减除数 |
| 4、5 | `114F04C`、`114F00C` | 物理伤害浮动的基础与等级系数 |
| 6 | `114F024` | 魔法基础攻击的智力除数 |
| 7 | `114F01C` | 智力平加除数 |
| 8 | `114F06C` | 魔法防御的等级项系数 |
| 9 | `114F054` | 精神平减除数 |
| 10、11 | `114F05C`、`114F084` | 魔法伤害浮动的基础与等级系数 |
| 12 | `114F094` | 元素抵抗计算基础值 |
| 13..18 | `114EFF4`、`114F044`、`114F07C`、`114F03C`、`114F064`、`114F08C` | 尚未接入消费者 |

`[stand up invincible time]` 由 `44C457…44C48B` 顺次读取普通和决斗场两个整数毫秒值。状态 4 转入坐姿或站立时，`4CA2D8…4CA31F` 在模式 4 选择第二项，关闭受击框并安排到期恢复。当前项目在决斗场角色启用，详见[决斗场受击保护](pvp-protection.md)。

`[pvp defense bonus]` 先读一个 f32 和两个整数，再读最多五组“整数阈值、f32 减伤率”。第一项供空中目标减伤。两项整数分别在 `4E97E5、4E979D` 等方向移动分支使用。`44D184..44D1E2` 超过五组后只继续读整数，不再按浮点对读取。读不到下一数值时返回零，当前槽先被写零，之后才检查成功标记。重复短表未覆盖的其它槽保留旧值。

`[pvp stuck bonus by damage motion time]` 和 `[pvp hit recovery bonus by damage motion time]` 分别由 `44D202..44D29E` 与 `44D2BC..44D358` 安装六个 f32：两个 damage motion 的共同权重、down 权重、overturn 权重、二次式倍率、时间单位和闲置复位时间。原静态构造 `CF7D10/CF7DE0` 将前五项置一、最后一项置零。重复声明整体覆盖六项，短声明读取失败的项写零。`combat/damage_motion.rs` 通过 `DamageMotionBonusRules` 实际读取并消费，累计、重置、取整和原机器码比较范围见 [公共伤害链](../resources/character-damage.md)。

`CreatureCommonDocument` 完整识别 `[attack constant]`（一个 f32）；`[response delay]`、`[second per fill point spend]`、`[second per fill point charge]`、`[MAX fill point]`、`[fill point to eat feed]`、`[evolution fade in delay]`、`[evolution fade out delay]`、`[evolution delay]`、`[dying delay]`（各一整数）；`[ambient in room list]`、`[ambient in main game]`、`[ambient in pvp]`（各两个整数）；`[damage]`、`[mana]`（整数表及原结束标签）。每个声明都保留在有序文档中。当前公共数值安装消费 `[damage]`，不表示宠物生命周期已经实现。

`combat/rules.rs` 从两份原文件建立 `DamageRules`。暴击倍率 1.5 来自 `CFB5A0` 静态构造；关闭浮动开关的初始零值来自 `CF7F60`；PvP 未写槽的零值来自 `CF7EB0 → 4F2FD0`。这些都是初始化状态，规则对象仍允许实际控制消费者修改，不能据此宣称没有后续间接写入。

Python 验证完整源文件的声明数量和顺序，并直接执行原两个参数安装块，比较十九项实际保护槽、重复覆盖、短表和五组之后的读取。词元由独立提供器输入；这不等于执行了原文件词法读取器或整个 54 分支运行时。
