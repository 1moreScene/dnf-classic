# 物品专用资料与旧样例边界

本文整理原 PVF 作者注释，原文、行号与条目哈希见 [samples.md](samples.md)。只说明作者表达的布局，不宣称当前 EXE 仍接收全部旧样例，也不据此实现生成、交易或技能特判。

## 设计图

`sample/stackablesample-recipe.stk` 的 `[int data]` 注释按下列顺序说明：

| 顺序 | 样例作者说明 |
| --- | --- |
| 第一整数 N | 所需物品种类数 |
| 随后 N 对 | 物品编号、数量 |
| 下一整数 M | 产出物品种类数 |
| 随后 M 对 | 物品编号、数量 |
| 下一整数 S | 所需技能种类数；样例称按技能编号检查，不依职业 |
| 随后 S 对 | 技能编号、最低等级 |
| 可选末项 | 必要等级/资格，样例称 0 全部、1 premium，省略为 0 |

`[string data]` 注释列出大小写敏感的 `[craftmanship]`、`[weaving]`、`[machinary]`、`[chemistry]`，保留原始拼写，不改为拼写校正后的英文。**这份旧样例不能证明当前副职业体系仍使用同一技能表或资格规则。** 本版全部 2,679 个注册设计图的实际资料留在原归档，位置和摘要已收录；下一步须追设计图与副职业代码消费者。

## 投掷物

`sample/stackablesample-throwitem.stk` 的 `[int data]` 作者注释：

| 零基位置 | 作者说明 |
| --- | --- |
| 0 | 生成的被动对象编号 |
| 1 | 创建被动对象时传入的参数 |
| 2 | 发射前延迟 |
| 3 | 发射后延迟 |
| 4 | 使用的速度种类，0 攻击速度、1 施放速度 |
| 5 | 基本速度倍率，百分比；样例公式为所选速度乘倍率再除 100 |

`[string data]` 依次是用于指定对象路径的 PTL 绝对虚拟路径、投掷声音标签。`[applying range]` 注释明确表示圆形作用半径，像素，并注明它不是专用于投掷物的标签。

对象工厂、传入参数如何消费、动作时序、发射中心、所有权、实际 ATK、生命周期、控制端和联机结算未由这份样例证明。

## 随机物品

| 样例与主类型 | int data 作者说明 |
| --- | --- |
| `sample/stackablesample-legacy.stk`；`[legacy]` | 首项为无结果时的默认物品；后续每项是编号、概率，注释称十万分率（0.001%） |
| `sample/stackablesample-stackable_legacy.stk`；`[stackable legacy]` | 默认物品编号、数量；后续编号、概率、数量三项。注释称装备始终一个，但仍必须保留数量参数 |
| `sample/stackablesample-pandora.stk`；`[pandora box]` | 默认物品编号；后续编号、概率、数量三项。该主类型没有命中本次 EXE 的 25 个 STK 类型分支 |

这些注释不能替代本版真实概率分母、抽样次数、空结果、保底、稀有度或服务器发放策略。`booster info`、`cera package` 等资料不能自动套用上述布局。

## 宠物装备、蛋、胶囊与饲料

`sample/creaturesample.equ` 的 `[equipment type]` 为 `[creature]`。作者注明 `[sub type]` 的 0 为宠物、1 为蛋、2 为胶囊；`[hatch item id]` 是孵化生成的宠物装备编号。`[creature species]` 通过 `creature/creature.lst` 查询 CRE，两个编号空间分开。

同一份旧样例的 `[int data]` 混合展示两种用途：前几行说明胶囊产出的蛋编号和相对权重，后几行说明饱食满时增益持续秒数、技能充能时间百分比、使用饲料的饱食度增量。**不能把整段直接拼成所有宠物 EQU 的统一结构。** 必须先根据原类型和消费者确认何时采用哪种布局。

宠物装备的三颜色是 `red`、`blue`、`green`；装扮徽章孔型则是 A/B/C/D/S，对应原掩码 1/2/4/8/16。两套类型不能混用。

当前注册的蛋按 EQU `[output index]` 找同种的本体。STK 24 的 `[stackable type]` 为 `[feed]`，其 `[int data]` 的 300、−20、30 分别是有效秒数、技能蓄积时间变化百分比、饱食度回复量。字段来源及胶囊边界见[宠物物品与装备](../creature-inventory.md)。

## 共用标签与旧样例冲突

| 字段 | 原证据与处理边界 |
| --- | --- |
| `[weight]` | 旧 EQU/STK 样例称单位 10g；既有说明消费者证据按克转 kg，二者冲突，不能直接沿旧注释实现 |
| `[physical attack]` 等四项 | 当前装备消费者对应力量、体力、智力、精神；装备攻防使用另外四个 equipment 前缀字段，不能按英文直译成同一属性 |
| `[move speed]` | 装备/STK 是角色属性；CRE/PET 旧注释是五项轴向速度，不能共用一个单整数解析规则 |
| `[쿨타입 그룹]` | 旧 STK 样例韩文拼写，本次原指令区间无同名直接引用；当前正文常用 `[cooltime group]`，没有自动建立别名 |
| `[creature experience amount]` | 旧宠物 EQU 样例拼写；当前正文为 `[creature experience amount rate]`，分别保留 |
| `[skill string index]` | 旧 CRE 样例是四个语言编号；本版常用 `[skill string]` 文本对，不能相互替换 |
| `[special under motion]`、`[special over motion]` | 原 CRE 样例用 motion 结尾并注释为效果；实际正文还出现 `[special over effect]`，不能静默修正拼写 |
| `[name2]`、`[buff motion]` 的旧样例引号 | 原 EQU/STK 示例包含看似畸形的反引号/单引号；原文保留，词法统计遵守实际字符串边界，未补造作者可能想写的标签 |
| `[int data]`、`[string data]` | 原注释明确供具体代码使用，顺序重要；不添加跨物品类型的统一位置含义 |

完整字符串引用、参数值和原样例注释可以帮助定位机制，不能单独证明当前支持、缺省值、单位或执行公式。
