# 普通地图的 MOB、装备图层与投掷对象

在 `monster/monster.lst` 中按模板编号查相对路径。`MonsterDocument` 复用 PVF 词法器，逐行记录标签、行号与参数，保留重复区段和闭合标签。反引号内的方括号仍属于值。全归档的 856 份脚本及标签频次见[词法清单](generated/types/mob.md)。普通地图引用 227 个编号。下表给出本次运行时读取的范围。未列入的声明保留在有序列表中，尚未实现全部语义。

| 声明 | 读取与消费者 |
| --- | --- |
| `[level]`、`[move speed]`、`[attack speed]` | 各取两个整数，按等级上下端点插值并截断。移动和普通攻击分别将结果作为状态 0 轴速和状态 8 动画的千分比倍率，普通受击、倒地重新使用固定原速。 |
| `[hit recovery]` | 两个整数按等级插值。由 `4C9960` 结合攻击方僵直度、受击倍率和 ETC 恢复规则决定状态 3 时长与击退。 |
| `[lie frame]` | 五个整数，依次为浮空保持、浮空结束、落地开始、落地结束和恢复开始帧。未声明时的同版时序比对和证据边界见[怪物受击与动作速度](../resources/dungeon-battle.md#怪物受击与动作速度)。 |
| `[weight]` | 按等级插值取重量。普通死亡效果在 30000 至 170000 之间按重量计算尸块数、发射区域、缩放及血迹和烟雾参数。 |
| `[die effect]` | 三个有符号整数。第一项参与原显示模式 2 的分支，普通模式不套用该条件。第二项为正时索引 `Monster/Common/m%04d.img`。第三项是禁用掩码，位值 1、2、4、8 分别禁用尸块、血迹、烟雾、闪光。缺项不生成替代素材。原读取点 `9053D0`，消费者见[怪物死亡与清房动作](../resources/dungeon-battle.md#怪物死亡与清房动作)。 |
| `[width]`、`[sight]`、`[attack delay]` | 平面足迹两个整数、视野一个整数、攻击间隔一个整数。无足迹时从待机受击框取宽深。视野缺项时允许激活，间隔缺项时按该攻击 ANI 时长计算。这些缺省处理属于本项目。 |
| `[ability table]` | 整数，缺省 0。查表按此编号和通知等级进行。 |
| `[ability category]` | 到闭合标签为止，每组三个值为属性名、运算符、整数参数。按顺序处理 HP、四种基础攻防及四种装备攻防。`*` 乘参数与单精度 0.01 后截断，`+` 加上参数整除 100 的商。领主有 `[HP MAX BOSS]` 时取代 `[HP MAX]`。保留攻击速度、移动速度、硬直和 STUCK 的声明，未在这一步落实其战斗效果。 |
| `[category]` | 多个类别字符串。不死族影响最终 HP。分类图标由原表 EB9DD8 决定。 |
| `[common champion elemental property]` | 顺序登记元素，精英取选中元素对应的编号词条。 |
| `[name]`、`[face image]` | 名称为字面值或字符串表引用。头像为 IMG 路径和帧号，重复时使用最后的声明。 |
| `[waiting motion]`、`[move motion]`、`[damage motion 1]`、`[damage motion 2]`、`[down motion]`、`[sit motion]` | 相对声明文件解析 ANI。普通受击使用编号 0 或 1，连续受击时切换。浮空和着地使用倒地动作，恢复后有坐姿则播放到结束。死亡时按独立时钟淡出，倒地动画的长帧不延长遗体停留。 |
| `[attack motion]`、`[attack info]` | 保留空路径占位，以同一序号匹配 ANI 与 ATK。实际伤害取当前帧与受击框交集。 |
| `[waiting action]`、`[move action]`、`[damage action 1]`、`[damage action 2]`、`[down action]`、`[sit action]`、`[attack action]`、`[action list]` | 读取对应 ACT 的 `[BASE ANI]`。动作缺少主体时不伪造。没有执行全部条件、触发器或 AI 脚本。 |
| `[equipment]` | 相对于 equipment 目录的 EQU。相同动作名和序号的装备 ANI 按 `[LAYER]` 与主体合成，共用主体帧。 |
| `[throw attack]` | 反引号内按键取值。`[attack index]` 关联动作，`[throw frame]` 为发射帧，`[passive object index]` 查 OBJ，`[passive object filename]` 取 PTL。`[object type]` 为 0 时从 PVF 根目录读取，为 1 时相对 MOB。三个 `[passive object start … cood]` 给出发射偏移，水平偏移随朝向镜像。仅接入有存活时间的 PTL 分支。 |
| `[piercing resistance]` | 按怪物等级读取贯穿抗性。4AA706 由发射者判定贯穿，目标端不重复抽样。字段缺失时当前取零，未核实所有怪物的额外修正。 |
| `[item]` | 物品编号、概率成对，按 MAP 指定掉落次数投骰，按原顺序扣减概率。普通堆叠物品由 STK 取图、分类与堆叠上限。 |

原表 FECD7C 在 `monster/` 下依次登记 `monsterbaseparameter.tbl`、`summonmonsterbaseparameter.tbl`、`warroommonsterbaseparameter.tbl`、`chaosmonsterbaseparameter.tbl`。每行 11 个整数，依次是索引、物理攻击、物理防御、魔法攻击、魔法防御、HP、MP、装备物攻、装备物防、装备魔攻、装备魔防。普通地图以等级匹配索引。领主与精英在相同查表流程后应用专属倍率。详见[等级、HP 与血条](../resources/monster-health.md)。

版本、原始地址、生成和伤害过程见[普通地下城战斗](../resources/dungeon-battle.md)。

## 召唤属性

`9041F3` 将 `[summon skill status up rate]` 的十个浮点数按顺序存于 `+3F4…+43C`。依次对应物理攻击、物理防御、魔法攻击、魔法防御、HP 上限、MP 上限、装备物理攻击、装备物理防御、装备魔法攻击、装备魔法防御。`502F70` 先按 ETC 的 `[summoned monster status up rate]` 和有符号继承值计算四项，再以技能等级减一乘各项百分比。两次都先求 `(100 + 参数 × 倍率) / 100`，乘属性后向零截断。技能等级零跳过第二组。参见[组队战斗](../resources/party-combat.md#召唤来源与控制者)和[原指令验证](../../tests/test_summon.py)。
