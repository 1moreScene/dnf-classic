# .qst 文件与文本标签

## quest.lst 的任务声明

本地 PVF 50325 的 quest/quest.lst 登记 2016 条，全部由 QuestDefinition::catalog 读取。下方归档词法统计还包含未登记文件和 sample/questsample.qst。任务声明可解析不表示每个目标、奖励及入口已经可用。参见[任务读取与结算证据](../../../resources/quest.md)。

| 声明 | 读取含义 |
| --- | --- |
| `[grade]` | normaly repeat、common unique、epic、achievement、daily 对应 0 至 4，保留原拼写 |
| `[name]`、`[depend message]`、`[condition message]`、`[solve message]` | 任务标题、委托、条件、完成文本，可为字面量或语言表引用 |
| `[first condition message]`、`[first int data]`、`[first exposed by npc]` | 独立的条件文本、目标整数表与 NPC 显示开关。915266、915BD6..915C25 写入单独的局部变量，未证实由首次交付次数选择。当前通用路径读取普通目标表 |
| `[substitutive names]`、`[dialog]` | 替换文字列表、可重复的七个整数及一个对话文本。对白七列触发语义未全部验证 |
| `[npc index]`、`[complete npc index]`、`[delete npc index]` | 发放人、完成时交付人、进行期间应隐藏的 NPC。交付人缺省或 −1 时使用发放人 |
| `[exposed by npc]`、`[event]`、`[cant giveup]` | NPC 可见、活动任务、禁止放弃 |
| `[effect after clear quest]` | 完成后影响标记，后续消费者未核完 |
| `[searching information]` | 9163FB 写入任务 +241，9893E0 对值为零的任务隐藏追踪复选框。未声明时允许追踪。 |
| `[job]`、`[grow type]`、`[target character]` | 旧职业、转职限制与可重复的职业、转职、觉醒三元组。−1 表示该项无限制 |
| `[level]`、`[PVP RANK]`、`[creature kind]`、`[creature level]` | 等级区间、决斗等级下限、宠物种类及等级 |
| `[job change quest]` | 9153A3..9153CA 写入任务 +88。转职、觉醒、宠物进化和副职业共用这个字段。5522E0 优先判定活动任务，非活动且值为 1 时进入转职分类 |
| `[grow number]` | 916414..916432 写入 +244。转职首项的视频序号从 0 起，缺省 −1 时不预览。文件号为当前职业号 × 4 加此值。与限制职业的 `[grow type]`、交付时奖励的转职编号分别读取。见[转职任务的视频预览](../../../resources/quest.md#转职任务的视频预览) |
| `[pre required quest]`、`[collision quest]`、`[relation quest]` | 前置组内全满足，组间任选一组。互斥项排除进行中或已完成任务。关联任务号独立保存 |
| `[type]`、`[sub type]`、`[int data]` | 七类目标见下表。没有子类型时保留缺省状态 |
| `[appear map]` | 地下城编号、第二列（本版有效声明均为 -1）、任务地图编号、出现概率。四列全为 -1 表示无规则。参考服将 0 至 99 的随机整数与末列作小于或等于比较，命中后替换一个未选为领主房的候选格。详见[任务迷宫](../../../resources/quest.md#任务迷宫难度和入场物品) |
| `[depend give item]` | 接取时补足的物品编号、数量对 |
| `[clear reward item]` | 地下城、难度、物品、试验次数、概率、持有上限 |
| `[monster reward item]`、`[enemy reward item]` | 在通关奖励六列前增加怪物编号，或增加敌人编号和敌人类型 |
| `[difficulty]`、`[gold multiple]` | questparameter.etc 中的经验权重名、金币百分比 |
| `[reward type]`、`[reward int data]` | 物品为编号数量对。转职、觉醒、地狱挑战、宠物进化、副职业各读一个整数。类型分别为 0、1、2、3、10、20 |
| `[reward selection int data]`、`[collision reward int data]` | 可选物品对。替代奖励先读任务号至 −1，再读 and 或 or 和物品对 |
| `[mail time]`、`[mail sender]`、`[mail title]`、`[mail contents]`、`[mail enclose]` | 邮件时间、发件人、标题、正文、附件物品对。附件在文件末尾可无关闭标签 |
| `[account quest]`、`[character quest]`、`[only payed account]`、`[required account var]` | Citris 活动文件中的账号、角色、付费标记与账号变量键值。这四项只验证数据形态 |

| 目标 | int data |
| --- | --- |
| `[seeking]` | 物品编号、数量对。编号 0 和 2 分别取金币和胜点 |
| `[condition under clear]` | 地下城、难度，按子类型追加秒数、受击数、技术百分比、操作百分比、队伍人数或评分。子类型 4 检查本次全队未复活，和子类型 6 一样无第三列 |
| `[hunt monster]`、`[hunt enemy]` | 地下城、难度、敌人编号、可选敌人类型、剩余数量。每组占进度字的九位 |
| `[clear map]` | 地图编号。子类型 0 另读护送 APC 模板编号，在目标地图核实存活数量 |
| `[meet npc]`、`[pvp rank]` | 拜访对象编号或要求的决斗等级 |

## 副职业任务的已验证字段

四份 EXJ 引用八个任务，专项证据见[六职业通用技能](../../../resources/common-skills.md)。

| 标签 | 读取和使用 |
| --- | --- |
| `[grade]`、`[difficulty]` | 这组任务使用 `[common unique]`，难度名从 questparameter.etc 查经验权重 |
| `[job change quest]` | 20 对应副职业转职 |
| `[npc index]`、`[complete npc index]` | 发放和交付 NPC 编号，交付为 -1 时沿用发放者 |
| `[exposed by npc]`、`[first exposed by npc]` | NPC 显示开关及首次显示标志，本组分别为 1 和 0 |
| `[job]`、`[grow type]`、`[sub type]`、`[level]` | 职业、转职和子类型限制，等级取闭区间两端 |
| `[pre required quest]`、`[collision quest]`、`[relation quest]` | 前置完成编号表、互斥编号表、相关任务编号 |
| `[type]`、`[int data]` | `[meet npc]` 后为目标 NPC，`[seeking]` 后为物品编号和数量对 |
| `[reward type]`、`[reward int data]`、`[reward selection int data]` | `[expert job]` 是副职业号，`[item]` 的零号对应金币，本组无可选分支 |
| `[gold multiple]` | 以任务最低等级查金币表后按百分比折算 |
| `[name]`、`[depend message]`、`[condition message]`、`[solve message]` | 任务名、委托、条件、完成文本。保留原字符串引用 |

## 原始标签索引

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2103；解密后总字节数：1476624；带词法诊断文件：0。

以下是全归档词法扫描的原始结果，表中支持范围仅描述扫描器。索引任务的字段读取情况见上表。

内容分类 `text_lexed`：2103 个文件。示例：

- quest/epic/1-6.qst
- quest/screamingcave(new)/cavef_01_02.qst
- quest/epic job/holyorder_7.qst

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/clear reward item] | 92 | 92 | quest/test/epic_list_test1.qst:21 | 词法识别；语义待验证 |
| [/collision quest] | 408 | 408 | quest/value/1-9-3(1).qst:23 | 词法识别；语义待验证 |
| [/collision reward int data] | 192 | 192 | quest/epic/skycastle4.qst:47 | 词法识别；语义待验证 |
| [/depend give item] | 96 | 96 | quest/cchange/as3.qst:31 | 词法识别；语义待验证 |
| [/dialog] | 39 | 35 | quest/skycastle(new)/epic3-2(8).qst:56 | 词法识别；语义待验证 |
| [/enemy reward item] | 96 | 96 | quest/tower/invitation-18.qst:30 | 词法识别；语义待验证 |
| [/exceptional grow type] | 1 | 1 | sample/questsample.qst:19 | 词法识别；语义待验证 |
| [/first int data] | 9 | 9 | quest/hell dungeon/hell_heaven2.qst:30 | 词法识别；语义待验证 |
| [/int data] | 2105 | 2103 | quest/epic/1-6.qst:25 | 词法识别；语义待验证 |
| [/light int data] | 1 | 1 | sample/questsample.qst:168 | 词法识别；语义待验证 |
| [/mail enclose] | 2 | 2 | quest/cartel/grozni01.qst:52 | 词法识别；语义待验证 |
| [/monster reward item] | 276 | 276 | quest/kagon/3-1-1_s.qst:50 | 词法识别；语义待验证 |
| [/pre required quest] | 1776 | 1575 | quest/epic/1-6.qst:18 | 词法识别；语义待验证 |
| [/reward int data] | 2103 | 2103 | quest/epic/1-6.qst:31 | 词法识别；语义待验证 |
| [/reward selection int data] | 2054 | 2054 | quest/epic/1-6.qst:33 | 词法识别；语义待验证 |
| [/substitutive names] | 22 | 22 | quest/gbl/gbl_lab5.qst:50 | 词法识别；语义待验证 |
| [/target character] | 33 | 33 | quest/kagon/rair_38_g.qst:16 | 词法识别；语义待验证 |
| [/think] | 4 | 1 | sample/questsample.qst:238 | 词法识别；语义待验证 |
| [0] | 1 | 1 | sample/questsample.qst:89 | 词法识别；语义待验证 |
| [1] | 1 | 1 | sample/questsample.qst:89 | 词法识别；语义待验证 |
| [2] | 1 | 1 | sample/questsample.qst:89 | 词法识别；语义待验证 |
| [PVP RANK] | 2 | 2 | quest/pvp/dan3.qst:19 | 词法识别；语义待验证 |
| [account quest] | 12 | 12 | quest/event/citris_open.qst:47 | 词法识别；语义待验证 |
| [appear map] | 76 | 76 | quest/epic/3-4(1).qst:46 | 任务房间声明，四列含义及有效值范围见上表 |
| [auto display] | 1 | 1 | sample/questsample.qst:89 | 词法识别；语义待验证 |
| [cant giveup] | 15 | 15 | quest/skycastle(new)/epic3-2(8).qst:19 | 词法识别；语义待验证 |
| [character quest] | 8 | 8 | quest/event/citris_60lv.qst:41 | 词法识别；语义待验证 |
| [check team] | 1 | 1 | sample/questsample.qst:233 | 词法识别；语义待验证 |
| [clear reward item] | 92 | 92 | quest/test/epic_list_test1.qst:20 | 词法识别；语义待验证 |
| [collision quest] | 408 | 408 | quest/value/1-9-3(1).qst:19 | 词法识别；语义待验证 |
| [collision reward int data] | 192 | 192 | quest/epic/skycastle4.qst:41 | 词法识别；语义待验证 |
| [complete npc index] | 2101 | 2101 | quest/epic/1-6.qst:5 | 词法识别；语义待验证 |
| [condition message] | 2100 | 2100 | quest/epic/1-6.qst:38 | 词法识别；语义待验证 |
| [creature kind] | 12 | 12 | quest/creature/evol_raum.qst:18 | 出战宠物对应 EQU 的 creature species。 |
| [creature level] | 12 | 12 | quest/creature/evol_raum.qst:20 | 接取、推进和交付时出战宠物的最低等级。 |
| [delete npc index] | 38 | 38 | quest/creature/evol_raum.qst:7 | 词法识别；语义待验证 |
| [depend give item] | 96 | 96 | quest/cchange/as3.qst:28 | 词法识别；语义待验证 |
| [depend message] | 2100 | 2100 | quest/epic/1-6.qst:36 | 词法识别；语义待验证 |
| [dialog] | 39 | 35 | quest/skycastle(new)/epic3-2(8).qst:47 | 词法识别；语义待验证 |
| [difficulty] | 1549 | 1549 | quest/screamingcave(new)/cavef_01_02.qst:3 | 词法识别；语义待验证 |
| [effect after clear quest] | 761 | 761 | quest/value/vilmark8-1.qst:19 | 词法识别；语义待验证 |
| [enemy reward item] | 96 | 96 | quest/tower/invitation-18.qst:21 | 词法识别；语义待验证 |
| [event text] | 1 | 1 | sample/questsample.qst:248 | 词法识别；语义待验证 |
| [event time] | 1 | 1 | sample/questsample.qst:245 | 词法识别；语义待验证 |
| [event] | 86 | 85 | quest/event/citris_open.qst:7 | 词法识别；语义待验证 |
| [exceptional grow type] | 1 | 1 | sample/questsample.qst:15 | 词法识别；语义待验证 |
| [exposed by npc] | 719 | 719 | quest/epic/1-6.qst:7 | 词法识别；语义待验证 |
| [first condition message] | 9 | 9 | quest/hell dungeon/hell_heaven2.qst:45 | 词法识别；语义待验证 |
| [first exposed by npc] | 12 | 12 | quest/expert job/archemist1.qst:13 | 词法识别；语义待验证 |
| [first int data] | 9 | 9 | quest/hell dungeon/hell_heaven2.qst:27 | 词法识别；语义待验证 |
| [first level] | 1 | 1 | sample/questsample.qst:173 | 词法识别；语义待验证 |
| [gold multiple] | 1471 | 1471 | quest/screamingcave(new)/cavef_01_02.qst:42 | 词法识别；语义待验证 |
| [grade] | 2103 | 2103 | quest/epic/1-6.qst:1 | 词法识别；语义待验证 |
| [grow number] | 23 | 23 | quest/cchange/as1.qst:52 | 职业内的转职预览序号，A76FFB..A77029 计算视频号和标题帧 |
| [grow type] | 2103 | 2103 | quest/epic/1-6.qst:11 | 词法识别；语义待验证 |
| [int data] | 2105 | 2103 | quest/epic/1-6.qst:23 | 词法识别；语义待验证 |
| [job change quest] | 281 | 281 | quest/epic job/holyorder_7.qst:5 | 任务分类标志，值为 1 且非活动任务时再检查转职预览条件 |
| [job] | 2099 | 2099 | quest/epic/1-6.qst:9 | 词法识别；语义待验证 |
| [level] | 2102 | 2102 | quest/epic/1-6.qst:13 | 词法识别；语义待验证 |
| [light condition message] | 1 | 1 | sample/questsample.qst:169 | 词法识别；语义待验证 |
| [light exposed by npc] | 1 | 1 | sample/questsample.qst:164 | 词法识别；语义待验证 |
| [light int data] | 1 | 1 | sample/questsample.qst:165 | 词法识别；语义待验证 |
| [light level] | 1 | 1 | sample/questsample.qst:163 | 词法识别；语义待验证 |
| [mail contents] | 6 | 6 | quest/dummy/mail_grozni_1.qst:35 | 任务邮件正文。 |
| [mail enclose] | 5 | 5 | quest/dummy/mail_grozni_1.qst:37 | 附件物品编号与数量。 |
| [mail sender] | 1 | 1 | sample/questsample.qst:198 | 任务邮件的发件人文本或语言表引用。 |
| [mail time] | 7 | 7 | quest/dummy/mail_grozni_1.qst:31 | 本版可接任务中的值 1 表示交付时寄信。 |
| [mail title] | 6 | 6 | quest/dummy/mail_grozni_1.qst:33 | 任务邮件标题。 |
| [map index] | 1 | 1 | sample/questsample.qst:231 | 词法识别；语义待验证 |
| [monster reward item] | 276 | 276 | quest/kagon/3-1-1_s.qst:21 | 词法识别；语义待验证 |
| [name] | 2097 | 2097 | quest/epic/1-6.qst:34 | 词法识别；语义待验证 |
| [npc index] | 2103 | 2103 | quest/epic/1-6.qst:3 | 词法识别；语义待验证 |
| [only payed account] | 6 | 6 | quest/event/citris_mage_avatar.qst:48 | 词法识别；语义待验证 |
| [pre required quest] | 1776 | 1575 | quest/epic/1-6.qst:16 | 词法识别；语义待验证 |
| [relation quest] | 293 | 293 | quest/chronicle/group10.qst:32 | 词法识别；语义待验证 |
| [required account var] | 2 | 2 | quest/event/citris_open.qst:48 | 词法识别；语义待验证 |
| [return] | 1 | 1 | sample/questsample.qst:237 | 词法识别；语义待验证 |
| [reward int data] | 2103 | 2103 | quest/epic/1-6.qst:28 | 词法识别；语义待验证 |
| [reward selection int data] | 2054 | 2054 | quest/epic/1-6.qst:32 | 词法识别；语义待验证 |
| [reward type] | 2081 | 2081 | quest/epic/1-6.qst:26 | 词法识别；语义待验证 |
| [searching information] | 9 | 9 | quest/epic/hon1.qst:9 | 是否允许追踪。为零时在进行中的任务中隐藏复选框。 |
| [set team] | 1 | 1 | sample/questsample.qst:235 | 词法识别；语义待验证 |
| [solve message] | 2100 | 2100 | quest/epic/1-6.qst:40 | 词法识别；语义待验证 |
| [sub type] | 2100 | 2098 | quest/epic/1-6.qst:21 | 词法识别；语义待验证 |
| [substitutive names] | 22 | 22 | quest/gbl/gbl_lab5.qst:48 | 词法识别；语义待验证 |
| [target character] | 33 | 33 | quest/kagon/rair_38_g.qst:9 | 词法识别；语义待验证 |
| [think] | 4 | 1 | sample/questsample.qst:229 | 词法识别；语义待验证 |
| [true] | 4 | 1 | sample/questsample.qst:230 | 词法识别；语义待验证 |
| [type] | 2105 | 2103 | quest/epic/1-6.qst:19 | 词法识别；语义待验证 |
