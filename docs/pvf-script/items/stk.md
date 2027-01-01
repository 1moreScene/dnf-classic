# STK 可堆叠物品脚本标签

由 `tools/item_script_research.py` 从来源 PVF 重建。版本、边界和计数规则见 [调研说明](README.md)。

正文 5726 份，注册正文 5690 份；标签原拼写 172 个（包含结束标签）。

下列参数是下一标签之前的观测词法形状，不是已经验证的参数语法。同名标签可出现在基础属性、套装、附魔、条件等不同作用域；表格没有将其合并为常驻效果。

| 原标签 | 中文含义与边界 | 含义证据 | 次数 / 文件 | 最常见直接参数 | 首例 | EXE 指令定位 |
| --- | --- | --- | ---: | --- | --- | --- |
| [/avatar jewel target type] | 结束 [avatar jewel target type] 段；徽章孔位类型列表；原函数将 A/B/C/D/S 映射到 1/2/4/8/16 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 511 / 511 | 无直接参数 | stackable/emblem/blue/brightemblem2_bluehitrate.stk:30 | 本次区间无同名直接引用 |
| [/avatar] | 结束标记；对应开始项的含义待证 | 待证 | 181 / 73 | 无直接参数 | stackable/cash/booster_adventureratgn.stk:32 | 本次区间无同名直接引用 |
| [/booster info] | 结束标记；对应开始项的含义待证 | 待证 | 215 / 215 | 无直接参数 | stackable/cash/booster_adventureratgn.stk:75 | stackable:0x8d9023 |
| [/cera] | 结束标记；对应开始项的含义待证 | 待证 | 178 / 78 | 无直接参数 | stackable/cash/booster_adventureratgn.stk:62 | 本次区间无同名直接引用 |
| [/consume item] | 结束标记；对应开始项的含义待证 | 待证 | 8 / 8 | 无直接参数 | stackable/chaotictrump_apophis.stk:37 | 本次区间无同名直接引用 |
| [/creature] | 结束 [creature] 段；在 [booster info] 内为宠物奖励组。按组内权重选择物品，宠物蛋以未孵化的单件 EQU 发放 来源：docs/resources/booster.md；docs/pvf-script/creature-inventory.md | 词法结束标记；开始项：8D85E8、8D8FF3..8D91BC、STK 160 | 15 / 13 | 无直接参数 | stackable/cash/christmas_inboosterft.stk:42 | 本次区间无同名直接引用 |
| [/emblem] | 结束标记；对应开始项的含义待证 | 待证 | 6 / 1 | 无直接参数 | stackable/cash/box_dreamfighteremblem.stk:50 | 本次区间无同名直接引用 |
| [/enchant] | 结束 [enchant] 段；附魔属性段；8D9ADF 调用公共 8D3360，与 EQU 属性读取复用；持有不直接成为常驻属性 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 603 / 603 | 无直接参数 | sample/stackablesample-monster_card.stk:128 | 本次区间无同名直接引用 |
| [/equipment] | 结束标记；对应开始项的含义待证 | 待证 | 28 / 28 | 无直接参数 | stackable/cash/booster_dreamfighterblood.stk:31 | 本次区间无同名直接引用 |
| [/etc] | 结束标记；对应开始项的含义待证 | 待证 | 133 / 90 | 无直接参数 | stackable/10014001/10014791.stk:28 | 本次区间无同名直接引用 |
| [/if] | 结束 [if] 段；条件段，后接 then；既有读取未证明条件调度执行 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 6 / 6 | 无直接参数 | stackable/emblem/platinum/emblem_platinumatk1.stk:42 | equipment_ability:0x8d363b |
| [/int data] | 结束 [int data] 段；有序整数向量，各类型布局不同。[feed] 的三个整数依次为技能蓄积时间修正的持续秒数、时间变化百分比、饱食度回复点数。本版 24 为 300、−20、30。 来源：docs/pvf-script/creature.md；docs/pvf-script/items/parameter-layouts.md | 词法结束标记；开始项：CreatureRules.ReadCreatureFeedRule、stackable/cash/creature/creature_food.stk | 3090 / 3090 | 无直接参数 | sample/stackablesample-legacy.stk:27 | 本次区间无同名直接引用 |
| [/package data] | 结束 [package data] 段；普通/商城礼包资料，旧样例为物品编号、数量对；其他礼包子段独立核验 来源：PVF:sample/stackablesample.stk | 词法结束标记；开始项：原 STK 样例注释；当前支持须另核 | 590 / 590 | 无直接参数 | sample/stackablesample.stk:61 | 本次区间无同名直接引用 |
| [/skill levelup] | 结束 [skill levelup] 段；职业、技能编号、等级变化量三元组；既有消费对本职业或公共已学技能追加生效等级 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 109 / 109 | 无直接参数 | sample/stackablesample-monster_card.stk:127 | 本次区间无同名直接引用 |
| [/special avatar] | 结束标记；对应开始项的含义待证 | 待证 | 64 / 19 | 无直接参数 | stackable/cash/luckybag_fighter.stk:320 | 本次区间无同名直接引用 |
| [/stackable] | 结束标记；对应开始项的含义待证 | 待证 | 84 / 32 | 无直接参数 | stackable/emblem/booster/emblem_booster.stk:39 | 本次区间无同名直接引用 |
| [/stat change] | 结束 [stat change] 段；使用效果变化列表：运算符、数值、属性名，与 EQU 同名条件字段分开核验 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 词法结束标记；开始项：已有字段和说明消费者证据 | 97 / 97 | 无直接参数 | sample/stackablesample.stk:71 | 本次区间无同名直接引用 |
| [/string data] | 结束 [string data] 段；供具体代码读取的有序字符串资料；路径/声音/类型等须追各消费者 来源：PVF:sample/equipmentsample.equ | 词法结束标记；开始项：原 EQU 样例注释；当前支持须另核 | 2857 / 2857 | 无直接参数 | sample/stackablesample-monster_card.stk:28 | 本次区间无同名直接引用 |
| [/suitable job] | 结束标记；对应开始项的含义待证 | 待证 | 446 / 446 | 无直接参数 | stackable/10000001/10000760.stk:25 | 本次区间无同名直接引用 |
| [/then] | 结束 [then] 段；条件满足后的效果段，不能将其中属性当作常驻效果 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 6 / 6 | 无直接参数 | stackable/emblem/platinum/emblem_platinumatk1.stk:54 | equipment_ability:0x8d418c |
| [/usable job] | 结束 [usable job] 段；允许使用/穿戴的职业列表；反引号职业名是参数 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 词法结束标记；开始项：已有装扮读取及有限消费者证据 | 5725 / 5725 | 无直接参数 | sample/stackablesample-legacy.stk:9 | 本次区间无同名直接引用 |
| [HP MAX] | HP 上限变化值；基础、附魔、套装等作用域分别处理 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 40 / 40 | 整数×1 | sample/stackablesample-monster_card.stk:37 | equipment_ability:0x8d3395、equipment_ability:0x8d33a9 |
| [HP drain] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:121 | equipment_ability:0x8d7812 |
| [HP regen speed] | HP 恢复速度字段；每分钟显示量需应用原系数 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 13 / 13 | 整数×1 | sample/stackablesample-monster_card.stk:80 | equipment_ability:0x8d5fda |
| [MP MAX] | MP 上限变化值；基础、附魔、套装等作用域分别处理 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 38 / 38 | 整数×1 | sample/stackablesample-monster_card.stk:38 | equipment_ability:0x8d344d、equipment_ability:0x8d345e |
| [MP drain] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:122 | equipment_ability:0x8d7841 |
| [MP regen speed rate] | MP 恢复倍率；属性安装按百分单位，独立于千分速度值 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:82 | equipment_ability:0x8d6046 |
| [MP regen speed] | MP 恢复速度字段；每分钟显示量需应用原系数 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 13 / 13 | 整数×1 | sample/stackablesample-monster_card.stk:81 | equipment_ability:0x8d6010 |
| [active status recovery] | 解除异常的状态名、可恢复等级、目标；解除生命周期另核 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 46 / 46 | 反引号×1，整数×1，反引号×1 | stackable/event/chuseok/songpyon_rainbow.stk:35 | stackable:0x8d932a |
| [active status] | 旧样例为攻击附加状态名、概率、强度；不能据此限制本版全部参数 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 反引号×1，浮点×1，整数×1 | sample/stackablesample-monster_card.stk:92 | equipment_ability:0x8d477a、equipment_ability:0x8d6235 |
| [all activestatus resistance] | 全部异常状态抗性变化值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 6 / 6 | 整数×1 | sample/stackablesample-monster_card.stk:74 | equipment_ability:0x8d5e60 |
| [all elemental resistance] | 全部元素属性抗性变化值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 7 / 7 | 整数×1 | sample/stackablesample-monster_card.stk:58 | equipment_ability:0x8d5ba2 |
| [applying range] | 旧投掷样例注明圆形半径，像素，并明确不专用于投掷物 来源：PVF:sample/stackablesample-throwitem.stk | 原投掷样例注释；当前支持须另核 | 2 / 2 | 整数×1 | sample/stackablesample-throwitem.stk:19 | stackable:0x8d8d53 |
| [attach type] | 附着类型字符串；free、trade、trade delete、sealing 等分别保留，完整交易生命周期另核 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5670 / 5670 | 反引号×1 | sample/stackablesample-monster_card.stk:8 | stackable:0x8d820a |
| [attack speed] | 攻击速度变化值；属性安装以千分单位处理 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 32 / 32 | 整数×1 | sample/stackablesample-monster_card.stk:84 | equipment_ability:0x8d611e |
| [attack success] | 条件的攻击成功参数；事件调度及概率单位待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 3 / 3 | 整数×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:40 | equipment_ability:0x8d3af3 |
| [avatar jewel target type] | 徽章孔位类型列表；原函数将 A/B/C/D/S 映射到 1/2/4/8/16 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 511 / 511 | 反引号×1 | stackable/emblem/blue/brightemblem2_bluehitrate.stk:28 | stackable:0x8d9bce |
| [avatar package preview info] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 88 / 88 | 反引号×1，整数×1 | stackable/cash/limitpackage_29avataratgn1.stk:42 | stackable:0x8d9af3 |
| [avatar] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 181 / 73 | 整数×6 | stackable/cash/booster_adventureratgn.stk:25 | 本次区间无同名直接引用 |
| [bleeding resistance] | 出血异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:71 | equipment_ability:0x8d5e2a |
| [blind resistance] | 失明异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:65 | equipment_ability:0x8d5ce6 |
| [booster info] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 219 / 219 | 无直接参数 | stackable/cash/booster_adventureratgn.stk:24 | stackable:0x8d8ff3 |
| [buff] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 5 / 5 | 反引号×1，整数×1，反引号×1 | stackable/event/coke/drink_hiringlight.stk:33 | equipment_ability:0x8d4ab3、stackable:0x8d9745 |
| [cash] | 样例注明现金价格；完整商城定价与交易待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 5 / 5 | 整数×1 | sample/stackablesample.stk:32 | stackable:0x8d8bf3 |
| [cast speed] | 施放速度变化值；属性安装以千分单位处理 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 32 / 32 | 整数×1 | sample/stackablesample-monster_card.stk:85 | equipment_ability:0x8d6154 |
| [casting] | 条件的施放参数；技能事件调度待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 3 / 3 | 整数×1 | stackable/emblem/platinum/emblem_platinumcast1.stk:40 | equipment_ability:0x8d36eb |
| [cera] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 178 / 78 | 整数×4 | stackable/cash/booster_adventureratgn.stk:57 | 本次区间无同名直接引用 |
| [confuse resistance] | 混乱异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:72 | equipment_ability:0x8d5f02 |
| [consume item] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 8 / 8 | 整数×2 | stackable/chaotictrump_apophis.stk:34 | equipment_ability:0x8d41a9、stackable:0x8d9b28 |
| [cool time] | 旧注释称使用后阻止主动技能/消耗品的毫秒时间，仅 waste/throw 有效；本版消费另核 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 490 / 490 | 整数×1 | sample/stackablesample.stk:37 | stackable:0x8d892a |
| [cooltime group] | 冷却组字段，EXE 8D895C 分支写 STK +70；组传播机制另核 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 265 / 265 | 整数×1 | stackable/animal_tangashorn.stk:37 | stackable:0x8d895c |
| [cooltime maintenance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 25 / 25 | 整数×3 | stackable/chaotictrump_decyang.stk:34 | stackable:0x8d89b9 |
| [cooltime] | 条件触发冷却参数，独立于物品 cool time；计时与结算待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 6 / 6 | 整数×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:38 | equipment_ability:0x8d3654 |
| [creation rate] | 样例注明生成比例；不能当成最终掉落概率，归一化规则待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 313 / 313 | 整数×1 | sample/stackablesample-legacy.stk:5 | stackable:0x8d82a3 |
| [creature minimum level] | 宠物道具要求的最低宠物等级。饲料与当前出战宠物等级比较。 来源：docs/pvf-script/creature.md | 8D8DE1、CreatureRules.ReadCreatureFeedRule | 3 / 3 | 整数×1 | stackable/cash/creature/creature_food.stk:20 | stackable:0x8d8de1 |
| [creature] | 在 [booster info] 内为宠物奖励组。按组内权重选择物品，宠物蛋以未孵化的单件 EQU 发放 来源：docs/resources/booster.md；docs/pvf-script/creature-inventory.md | 8D85E8、8D8FF3..8D91BC、STK 160 | 15 / 13 | 整数×16 | stackable/cash/christmas_inboosterft.stk:25 | stackable:0x8d85e8 |
| [critical hit] | 旧样例注明暴击概率增量，不能自动替换为物理/魔法暴击两项 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:114 | 本次区间无同名直接引用 |
| [curse resistance] | 诅咒异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:64 | equipment_ability:0x8d5cb0 |
| [dark attack] | 暗属性强化 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | stackable/monstercard/mcard_eviledge.stk:46 | equipment_ability:0x8d7c70 |
| [dark resistance] | 暗属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:56 | equipment_ability:0x8d5b36 |
| [deadlystrike resistance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:70 | 本次区间无同名直接引用 |
| [deelement resistance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:69 | 本次区间无同名直接引用 |
| [disable] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 3 / 3 | 无直接参数 | stackable/event/burning/item_burning.stk:50 | stackable:0x8d9d93 |
| [duration] | 效果持续时间；旧样例以 30000 表示 30 秒，不能推广所有同名字段 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 4 / 4 | 整数×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:46 | equipment_ability:0x8d430e |
| [effect maintenance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 32 / 32 | 整数×4 | stackable/event/burning/item_burning.stk:34 | stackable:0x8d8a00 |
| [elemental property] | 攻击元素属性枚举；独立于属性强化数值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3 / 3 | 反引号×1 | sample/stackablesample-monster_card.stk:91 | equipment_ability:0x8d61f6 |
| [emblem] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 6 / 1 | 整数×16 | stackable/cash/box_dreamfighteremblem.stk:33 | 本次区间无同名直接引用 |
| [enchant] | 附魔属性段；8D9ADF 调用公共 8D3360，与 EQU 属性读取复用；持有不直接成为常驻属性 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 605 / 604 | 无直接参数 | sample/stackablesample-monster_card.stk:35 | stackable:0x8d9a47 |
| [equipment magical attack] | 装备魔法攻击；保留原两项参数，实例变化顺序见属性证据 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5 / 5 | 整数×2 | sample/stackablesample-monster_card.stk:45 | equipment_ability:0x8d58ce |
| [equipment magical defense] | 装备魔法防御；保留原两项参数及所属作用域 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 15 / 15 | 整数×2 | sample/stackablesample-monster_card.stk:46 | equipment_ability:0x8d592a |
| [equipment physical attack] | 装备物理攻击；保留原两项参数，实例变化顺序见属性证据 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5 / 5 | 整数×2 | sample/stackablesample-monster_card.stk:43 | equipment_ability:0x8d5816 |
| [equipment physical defense] | 装备物理防御；保留原两项参数及所属作用域 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 15 / 15 | 整数×2 | sample/stackablesample-monster_card.stk:44 | equipment_ability:0x8d5872 |
| [equipment] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 28 / 28 | 整数×16 | stackable/cash/booster_dreamfighterblood.stk:23 | 本次区间无同名直接引用 |
| [etc] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 133 / 90 | 整数×4 | stackable/10014001/10014791.stk:24 | stackable:0x8d8646 |
| [except status recovery] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 9 / 9 | 反引号×1，整数×1，反引号×1 | stackable/ptn_cmdiseaserecovery.stk:36 | stackable:0x8d93ca |
| [exp bonus rate] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 16 / 16 | 整数×1 | stackable/event/burning/item_burning.stk:48 | stackable:0x8d8a92 |
| [expiration date] | 绝对截止日期字段；与使用期限共同参与剩余时间查询 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 59 / 59 | 整数×1 | stackable/cash/bell_letheunlimited.stk:35 | stackable:0x8d8e9d |
| [explain] | 直接物品说明；与简要/详细说明有独立的显示选择关系 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1251 / 1251 | 文本引用×1 | sample/stackablesample-legacy.stk:2 | stackable:0x8d8177、stackable:0x8d8188 |
| [field image] | 落地图像路径与帧号；完整落地渲染消费者另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 4264 / 4264 | 反引号×1，整数×1 | sample/stackablesample-legacy.stk:15 | stackable:0x8d8af7 |
| [finish point price] | FP 价格；非零影响金币售价显示和可售性检查 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 13 / 13 | 整数×1 | sample/stackablesample.stk:35 | stackable:0x8d8b78 |
| [fire attack] | 火属性强化，独立于攻击元素属性 elemental property 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | stackable/monstercard/mcard_bentinck.stk:46 | equipment_ability:0x8d7c04 |
| [fire resistance] | 火属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | sample/stackablesample-monster_card.stk:54 | equipment_ability:0x8d5aca |
| [flavor text] | 附加叙述文本，独立于功能说明 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 566 / 566 | 文本引用×1 | sample/stackablesample-monster_card.stk:5 | stackable:0x8d81ac、stackable:0x8d81bd |
| [fort damage rate] | 旧样例注明破坏比例，百分比；fort 分类及消费者待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:118 | equipment_ability:0x8d77a6 |
| [freeze resistance] | 冰冻异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:61 | equipment_ability:0x8d5c0e |
| [grade] | 脚本等级；强化使用此值，不能等同于 minimum level、rarity 或实例最上级/最下级品级 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 5723 / 5723 | 整数×1 | sample/stackablesample-legacy.stk:4 | stackable:0x8d81e4 |
| [guild power war point] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 3 / 3 | 整数×1 | stackable/book_expguild1.stk:28 | stackable:0x8d9d1b |
| [hit recovery] | 硬直恢复字段；item aura 的原词条分发另有差异，不能只按英文统一显示 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 31 / 31 | 整数×1 | sample/stackablesample-monster_card.stk:86 | equipment_ability:0x8d618a |
| [hold resistance] | 束缚异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:73 | equipment_ability:0x8d5f38 |
| [hp recovery] | HP 恢复方式、量、时间、目标；EXE 8D91BC 已定位，持续恢复调度另核 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 76 / 76 | 反引号×1，整数×2，反引号×1 | stackable/apple_gold.stk:37 | stackable:0x8d91bc |
| [human damage rate] | 旧样例注明 human 类目标伤害比例，百分比；分类与叠加待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:117 | equipment_ability:0x8d7770 |
| [icon mark] | 图标标记路径与帧号；覆盖绘制行为另核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 291 / 291 | 反引号×1，整数×1 | stackable/cash/box_dreamfighteremblem.stk:21 | stackable:0x8d8e33 |
| [icon] | 图标 IMG 相对路径与帧号 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5725 / 5725 | 反引号×1，整数×1 | sample/stackablesample-legacy.stk:14 | stackable:0x8d8ac2 |
| [if] | 条件段，后接 then；既有读取未证明条件调度执行 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 6 / 6 | 无直接参数 | stackable/emblem/platinum/emblem_platinumatk1.stk:37 | equipment_ability:0x8d35a3 |
| [ignore defense] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:116 | equipment_ability:0x8d7741 |
| [int data] | 有序整数向量，各类型布局不同。[feed] 的三个整数依次为技能蓄积时间修正的持续秒数、时间变化百分比、饱食度回复点数。本版 24 为 300、−20、30。 来源：docs/pvf-script/creature.md；docs/pvf-script/items/parameter-layouts.md | CreatureRules.ReadCreatureFeedRule、stackable/cash/creature/creature_food.stk | 3090 / 3090 | 整数×17 | sample/stackablesample-legacy.stk:19 | stackable:0x8d8c91 |
| [inventory limit] | 负重上限变化值；说明从克换算千克 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 15 / 15 | 整数×1 | sample/stackablesample-monster_card.stk:79 | equipment_ability:0x8d5fa4 |
| [item group name] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 328 / 328 | 反引号×1 | stackable/animal_tangashorn.stk:31 | stackable:0x8d9c56 |
| [jump power] | 跳跃力变化值；原数值按所属作用域保存 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 17 / 17 | 整数×1 | sample/stackablesample-monster_card.stk:87 | equipment_ability:0x8d61c0 |
| [lift up] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:113 | equipment_ability:0x8d7669 |
| [light attack] | 光属性强化 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | stackable/monstercard/mcard_basilisk.stk:46 | equipment_ability:0x8d7ca6 |
| [light resistance] | 光属性抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:57 | equipment_ability:0x8d5b6c |
| [lightning resistance] | 感电异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:66 | equipment_ability:0x8d5d1c |
| [linking quest index] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | stackable/book_ancientst.stk:33 | stackable:0x8d8bcd |
| [magical absolute damage] | 旧样例注明魔法绝对伤害；完整战斗公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:50 | equipment_ability:0x8d5a28 |
| [magical absolute defense] | 旧样例注明魔法绝对防御，百分比；完整公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:52 | equipment_ability:0x8d5a94 |
| [magical attack] | 角色智力；与装备魔法攻击 equipment magical attack 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 164 / 164 | 整数×1 | sample/stackablesample-monster_card.stk:41 | equipment_ability:0x8d353d |
| [magical critical hit] | 魔法暴击字段；显示与计算单位沿既有消费者 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 23 / 23 | 浮点×1 | stackable/emblem/green/brightemblem2_greenmagicalcri.stk:34 | equipment_ability:0x8d76d5 |
| [magical damage reduce] | 旧样例注明魔法伤害修正；减算、比例与作用阶段待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:51 | equipment_ability:0x8d5a5e |
| [magical defense] | 角色精神；与装备魔法防御 equipment magical defense 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 133 / 133 | 整数×1 | sample/stackablesample-monster_card.stk:42 | equipment_ability:0x8d3570 |
| [medal] | 样例注明奖章价格；币种及兑换待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 6 / 6 | 整数×1 | sample/stackablesample.stk:33 | stackable:0x8d8c19 |
| [minimum level] | 角色使用或穿戴要求的最低等级，独立于 grade 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3845 / 3845 | 整数×1 | sample/stackablesample-legacy.stk:10 | stackable:0x8d8904 |
| [monster damage rate] | 旧样例注明对无 armor category 怪物的攻击比例；本版分类和默认值待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:119 | equipment_ability:0x8d77dc |
| [monster summons] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 27 / 27 | 整数×5 | stackable/chaotictrump_apophis.stk:38 | stackable:0x8d995e |
| [move speed] | 装备/STK 的角色移动速度属性，千分单位；CRE/PET 同名字段为独立结构 来源：docs/pvf-script/equipment-stats.md；docs/pvf-script/evidence/equipment-stats-exe.json | 已有装备属性计算证据 | 40 / 40 | 整数×1 | sample/stackablesample-monster_card.stk:83 | equipment_ability:0x8d607c |
| [move wav] | 物品移动声音标签；既有装扮移动会查询声音资源，不是直接音频路径 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 5685 / 5685 | 反引号×1 | sample/stackablesample-legacy.stk:17 | stackable:0x8d8c3f |
| [mp recovery] | MP 恢复方式、量、时间、目标，独立于常驻 MP 恢复速度 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 68 / 68 | 反引号×1，整数×2，反引号×1 | stackable/ade_managm.stk:31 | stackable:0x8d9273 |
| [my status] | 使用后状态名、概率及状态专用参数，不能统一为固定三元组 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 9 / 9 | 反引号×1，整数×3 | stackable/cheese_spunder.stk:46 | stackable:0x8d946a |
| [name2] | 副名称；与主名称分开保存 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5161 / 5161 | 文本引用×1 | sample/stackablesample.stk:6 | stackable:0x8d8142、stackable:0x8d8153 |
| [name] | 主名称；反引号文本或 &lt;表号::键&gt; 引用，内部键不能直接当最终界面文字 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5725 / 5725 | 文本引用×1 | sample/stackablesample-legacy.stk:1 | stackable:0x8d8102、stackable:0x8d8113 |
| [need material] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 48 / 48 | 整数×2 | stackable/10014001/10014791.stk:21 | stackable:0x8d8b9e |
| [npc gift disallowance] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 683 / 683 | 整数×1 | stackable/10000001/10000760.stk:26 | stackable:0x8d9cde |
| [packagable] | 样例注明是否允许包裹寄送，0 不允许；本版支持和默认值待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample.stk:3 | stackable:0x8d8db1 |
| [package data] | 普通/商城礼包资料，旧样例为物品编号、数量对；其他礼包子段独立核验 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 590 / 590 | 整数×18 | sample/stackablesample.stk:59 | stackable:0x8d8ed2 |
| [party cooltime] | 旧注释称 1 应用队伍冷却；组队计时和协议待核 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample.stk:39 | stackable:0x8d898e |
| [physical absolute damage] | 旧样例注明物理绝对伤害；完整战斗公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:47 | equipment_ability:0x8d5986 |
| [physical absolute defense] | 旧样例注明物理绝对防御，百分比；完整公式另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 浮点×1 | sample/stackablesample-monster_card.stk:49 | equipment_ability:0x8d59f2 |
| [physical attack] | 角色力量；与装备物理攻击 equipment physical attack 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 164 / 164 | 整数×1 | sample/stackablesample-monster_card.stk:39 | equipment_ability:0x8d34d7 |
| [physical critical hit] | 物理暴击字段；显示与计算单位沿既有消费者 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 23 / 23 | 浮点×1 | stackable/emblem/green/brightemblem2_greenphysicalcri.stk:34 | equipment_ability:0x8d769f |
| [physical damage reduce] | 旧样例注明物理伤害修正；减算、比例与作用阶段待核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:48 | equipment_ability:0x8d59bc |
| [physical defense] | 角色体力；与装备物理防御 equipment physical defense 分开 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 133 / 133 | 整数×1 | sample/stackablesample-monster_card.stk:40 | equipment_ability:0x8d350a |
| [piercing resistance] | piercing 抵抗字段；中文词条及机制须按对应消费者核验 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:76 | equipment_ability:0x8d5e96 |
| [poison resistance] | 中毒异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:62 | equipment_ability:0x8d5c44 |
| [price] | 单件价格；value 缺失时参与价值回退，不能直接当最终出售价格 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3452 / 3452 | 整数×1 | sample/stackablesample-monster_card.stk:19 | stackable:0x8d8b2c |
| [probability] | 效果概率参数；分母、随机时机与结算端未核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 6 / 6 | 整数×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:48 | equipment_ability:0x8d4567 |
| [push aside] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:112 | equipment_ability:0x8d7633 |
| [rarity] | 稀有度编号；旧样例列出 0～4，不能据此限制当前版本全部取值 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 5588 / 5588 | 整数×1 | sample/stackablesample.stk:16 | stackable:0x8d82c9 |
| [restore] | 条件恢复效果的属性、运算符、数值、间隔；恢复调度待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 2 / 2 | 反引号×2，整数×2 | stackable/emblem/platinum/emblem_platinumatk2.stk:52 | equipment_ability:0x8d5353 |
| [rigidity] | 原样例注明硬直度；与 hit recovery 分开，完整战斗消费另核 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 4 / 4 | 整数×1 | stackable/monstercard/mcard_captainshured.stk:46 | equipment_ability:0x8d7bce |
| [room list move speed rate] | 城镇移动速度倍率；说明消费者乘 100，独立于战斗移动速度 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3 / 3 | 浮点×1 | sample/stackablesample-monster_card.stk:88 | equipment_ability:0x8d7b62 |
| [shared effect] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | stackable/event/childrenday/firecracker_fivecolored.stk:34 | stackable:0x8d8a55 |
| [skill data up] | 七项记录为职业、技能编号、模式、资料来源、下标、运算符及数值；查询时按23部位依次消费本件与附加资料，不覆盖SKL注册表。静态、等级和消耗物品保留下标，其余来源使用零；套装查询门独立于常驻属性生效标志 来源：docs/pvf-script/equipment-sets.md；docs/pvf-script/evidence/equipment-sets-exe.json | 已有普通套装实例、常驻属性及技能资料消费证据；条件和对象机制另核 | 1 / 1 | 反引号×1，整数×1，反引号×1，整数×3 | sample/stackablesample-monster_card.stk:102 | equipment_ability:0x8d760d |
| [skill levelup] | 职业、技能编号、等级变化量三元组；既有消费对本职业或公共已学技能追加生效等级 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 109 / 109 | 反引号×1，整数×2 | sample/stackablesample-monster_card.stk:124 | equipment_ability:0x8d5623、equipment_ability:0x8d7870 |
| [sleep resistance] | 睡眠异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:68 | equipment_ability:0x8d5d88 |
| [slow resistance] | 减速异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:60 | equipment_ability:0x8d5bd8 |
| [special avatar] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 64 / 19 | 整数×6 | stackable/cash/luckybag_fighter.stk:248 | 本次区间无同名直接引用 |
| [stack limit] | 堆叠/持有数量上限字段；各空间及交易校验沿对应消费者 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 931 / 931 | 整数×1 | stackable/ade_managm.stk:16 | stackable:0x8d8d88 |
| [stackable type] | 类型字符串与价格表参数；本次 EXE 已提取 25 个类型编号，副职业材料/徽章为独立类型 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 5725 / 5725 | 反引号×1，整数×1 | sample/stackablesample-legacy.stk:12 | stackable:0x8d8427 |
| [stackable] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 84 / 32 | 整数×46 | stackable/emblem/booster/emblem_booster.stk:25 | 本次区间无同名直接引用 |
| [stat change duration] | 属性变化持续时间及目标，旧样例 60000 myself 表示自身 60 秒 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 114 / 114 | 整数×1，反引号×1 | sample/stackablesample.stk:72 | stackable:0x8d98e0 |
| [stat change] | 使用效果变化列表：运算符、数值、属性名，与 EQU 同名条件字段分开核验 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 97 / 97 | 反引号×1，整数×1，反引号×1 | sample/stackablesample.stk:65 | equipment_ability:0x8d3b5a、stackable:0x8d97e5 |
| [stat] | 条件效果的属性名、运算符、数值；完整执行待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 4 / 4 | 反引号×2，整数×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:50 | equipment_ability:0x8d4e22 |
| [stone resistance] | 石化异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:67 | equipment_ability:0x8d5d52 |
| [string data] | 供具体代码读取的有序字符串资料；路径/声音/类型等须追各消费者 来源：PVF:sample/equipmentsample.equ | 原 EQU 样例注释；当前支持须另核 | 2857 / 2857 | 反引号×1 | sample/stackablesample-monster_card.stk:23 | stackable:0x8d8cf9 |
| [stuck resistance] | 回避字段，既有显示以千分值输入；独立于 stuck 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 32 / 32 | 整数×1 | sample/stackablesample-monster_card.stk:77 | equipment_ability:0x8d5ecc |
| [stuck] | Miss 方向的命中相关字段；原显示存在方向变号规则 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 36 / 36 | 浮点×1 | sample/stackablesample-monster_card.stk:115 | equipment_ability:0x8d770b |
| [stun resistance] | 眩晕异常抗性 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 1 / 1 | 整数×1 | sample/stackablesample-monster_card.stk:63 | equipment_ability:0x8d5c7a |
| [sub type] | STK 子类型，怪物卡片旧样例用 1；其他主类型的意义分别核验 来源：PVF:sample/stackablesample-monster_card.stk | 原怪物卡片样例注释；当前支持须另核 | 254 / 254 | 整数×1 | sample/stackablesample-monster_card.stk:18 | stackable:0x8d88db |
| [suitable job] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 446 / 446 | 反引号×1 | stackable/10000001/10000760.stk:23 | stackable:0x8d8398 |
| [summon apc] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 32 / 32 | 整数×5 | stackable/chaotictrump_decyang.stk:44 | equipment_ability:0x8d52d4、stackable:0x8d99be |
| [summon npc] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 整数×1 | stackable/professional/puppet/delilah.stk:39 | stackable:0x8d9a1e |
| [target] | 效果目标字符串；原值保留，实际目标选择待核 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 6 / 6 | 反引号×1 | stackable/emblem/platinum/emblem_platinumatk1.stk:44 | equipment_ability:0x8d423d |
| [then] | 条件满足后的效果段，不能将其中属性当作常驻效果 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 6 / 6 | 无直接参数 | stackable/emblem/platinum/emblem_platinumatk1.stk:43 | equipment_ability:0x8d412d |
| [usable job] | 允许使用/穿戴的职业列表；反引号职业名是参数 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 5725 / 5725 | 反引号×1 | sample/stackablesample-legacy.stk:7 | stackable:0x8d8321 |
| [usable period] | 使用期限天数；客户端查询不能证明服务端起算和清理策略 来源：docs/pvf-script/equipment.md；docs/pvf-script/evidence/equipment-exe.json | 已有装扮读取及有限消费者证据 | 86 / 86 | 整数×1 | stackable/cash/bell_lethe.stk:28 | stackable:0x8d8e68 |
| [use item emoticon index] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 2 / 2 | 整数×1 | stackable/event/girls/girls_footstep.stk:37 | stackable:0x8d9db1 |
| [use wav] | 使用声音标签，完整播放触发待核 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 19 / 19 | 反引号×1 | sample/stackablesample.stk:43 | stackable:0x8d8c68 |
| [value] | 单件价值；出售时再应用倍率及装备耐久折价等规则 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 88 / 88 | 整数×1 | sample/stackablesample.stk:34 | stackable:0x8d8b52 |
| [water attack] | 冰属性强化；保留原 water attack 拼写 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 4 / 4 | 整数×1 | stackable/monstercard/mcard_labina.stk:46 | equipment_ability:0x8d7c3a |
| [water resistance] | 冰属性抗性，保留原 water resistance 拼写 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 2 / 2 | 整数×1 | sample/stackablesample-monster_card.stk:55 | equipment_ability:0x8d5b00 |
| [weight] | 单件重量。已有消费者按克换算 kg；旧样例称 10g，与消费证据冲突，不能照抄 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 3602 / 3602 | 整数×1 | sample/stackablesample-legacy.stk:6 | stackable:0x8d82ef |
| [쿨타입 그룹] | 旧样例韩文冷却组拼写；本次区间无同名引用，不自动作为 cooltime group 别名 来源：PVF:sample/stackablesample.stk | 原 STK 样例注释；当前支持须另核 | 1 / 1 | 整数×1 | sample/stackablesample.stk:38 | 本次区间无同名直接引用 |

## 反引号内的方括号字符串

以下是参数值，不能当成标签。上下文只表示最近的前置标签，不代替嵌套语法或运行时解释。

| 前置标签 | 原参数值 | 次数 / 文件 | 位置 |
| --- | --- | ---: | --- |
| [active status] | [curse] | 1 / 1 | sample/stackablesample-monster_card.stk:92 |
| [attach type] | [free] | 2106 / 2106 | sample/stackablesample-monster_card.stk:8 |
| [attach type] | [trade delete] | 6 / 6 | stackable/coin.stk:23 |
| [attach type] | [trade] | 3558 / 3558 | stackable/10000001/10000760.stk:3 |
| [avatar jewel target type] | [A socket] | 146 / 146 | stackable/emblem/multi/brightemblem2_multialleleresist.stk:29 |
| [avatar jewel target type] | [B socket] | 134 / 134 | stackable/emblem/multi/brightemblem2_multialleleresist.stk:30 |
| [avatar jewel target type] | [C socket] | 155 / 154 | stackable/emblem/green/brightemblem2_greendodging.stk:29 |
| [avatar jewel target type] | [D socket] | 134 / 134 | stackable/emblem/blue/brightemblem2_bluehitrate.stk:29 |
| [avatar jewel target type] | [S socket] | 109 / 109 | stackable/emblem/platinum/emblem2_platinumadventurer.stk:29 |
| [elemental property] | [dark element] | 1 / 1 | sample/stackablesample-monster_card.stk:91 |
| [elemental property] | [fire element] | 1 / 1 | stackable/monstercard/mcard_vinoshu.stk:45 |
| [elemental property] | [light element] | 1 / 1 | stackable/monstercard/mcard_sieghart.stk:45 |
| [skill data up] | [fighter] | 1 / 1 | sample/stackablesample-monster_card.stk:102 |
| [skill data up] | [static] | 1 / 1 | sample/stackablesample-monster_card.stk:102 |
| [skill levelup] | [at gunner] | 31 / 27 | stackable/emblem/platinum/emblem2_platinumgn.stk:46 |
| [skill levelup] | [fighter] | 24 / 20 | sample/stackablesample-monster_card.stk:126 |
| [skill levelup] | [gunner] | 22 / 18 | stackable/emblem/platinum/emblem2_platinumgn.stk:43 |
| [skill levelup] | [mage] | 28 / 24 | stackable/emblem/platinum/emblem2_platinummg.stk:43 |
| [skill levelup] | [priest] | 22 / 19 | stackable/emblem/platinum/emblem2_platinumpr.stk:43 |
| [skill levelup] | [swordman] | 29 / 25 | sample/stackablesample-monster_card.stk:125 |
| [stackable type] | [avatar jewel] | 511 / 511 | stackable/emblem/blue/brightemblem2_bluehitrate.stk:26 |
| [stackable type] | [booster random] | 2 / 2 | stackable/cash/luckybag_09.stk:22 |
| [stackable type] | [booster] | 135 / 135 | stackable/10014001/10014791.stk:20 |
| [stackable type] | [cera booster] | 84 / 84 | stackable/cash/booster_adventureratgn.stk:20 |
| [stackable type] | [cera package] | 589 / 589 | stackable/10000001/10000760.stk:10 |
| [stackable type] | [creature] | 2 / 2 | stackable/cash/creature/creature_mainauthor.stk:29 |
| [stackable type] | [disguise] | 18 / 18 | stackable/event/childrenday/costume_weddinggoblin.stk:24 |
| [stackable type] | [etc] | 105 / 105 | stackable/book_exp1.stk:29 |
| [stackable type] | [expert town potion] | 4 / 4 | stackable/professional/potion/ptn_instantmovement.stk:29 |
| [stackable type] | [feed] | 1 / 1 | stackable/cash/creature/creature_food.stk:29 |
| [stackable type] | [global effect] | 3 / 3 | stackable/event/vendingmachine/fortuneaura_growth.stk:26 |
| [stackable type] | [legacy] | 82 / 82 | sample/stackablesample-legacy.stk:12 |
| [stackable type] | [material expert job] | 142 / 142 | stackable/material/solvent_magicpower.stk:27 |
| [stackable type] | [material] | 382 / 382 | sample/stackablesample-monster_card.stk:17 |
| [stackable type] | [pandora box] | 1 / 1 | sample/stackablesample-pandora.stk:12 |
| [stackable type] | [quest receive] | 1 / 1 | stackable/book_ancientst.stk:29 |
| [stackable type] | [quest] | 397 / 397 | stackable/extention/test_gift_kagon.stk:25 |
| [stackable type] | [recipe] | 2684 / 2684 | sample/stackablesample-recipe.stk:12 |
| [stackable type] | [set] | 6 / 6 | stackable/throw/mine_goblin.stk:29 |
| [stackable type] | [stackable legacy] | 4 / 4 | sample/stackablesample-stackable_legacy.stk:12 |
| [stackable type] | [throw] | 47 / 47 | sample/stackablesample-throwitem.stk:12 |
| [stackable type] | [unlimited etc] | 2 / 2 | stackable/cash/bell_letheunlimited.stk:29 |
| [stackable type] | [unlimited waste] | 13 / 13 | stackable/cash/owl_unlimited.stk:25 |
| [stackable type] | [upgradable legacy] | 136 / 136 | stackable/ect/event/event_uplegacy_a06.stk:32 |
| [stackable type] | [waste] | 374 / 374 | sample/stackablesample.stk:26 |
| [string data] | [amulet] | 28 / 28 | stackable/monstercard/mcard_basilisk.stk:37 |
| [string data] | [chemistry] | 28 / 28 | stackable/recipe/rcp_antiblind.stk:45 |
| [string data] | [coat] | 20 / 20 | stackable/monstercard/mcard_bitbusty.stk:38 |
| [string data] | [craftmanship] | 1767 / 1767 | sample/stackablesample-recipe.stk:44 |
| [string data] | [enchant] | 129 / 129 | stackable/professional/recipe/rcp_mcard_akaru.stk:44 |
| [string data] | [foil] | 8 / 8 | sample/stackablesample-monster_card.stk:26 |
| [string data] | [machinary] | 99 / 99 | stackable/recipe/nrcp_auto_2choro10.equ:49 |
| [string data] | [pants] | 23 / 23 | stackable/monstercard/mcard_bitbusty.stk:39 |
| [string data] | [ring] | 22 / 22 | stackable/monstercard/mcard_basilisk.stk:39 |
| [string data] | [shoes] | 23 / 23 | stackable/monstercard/mcard_bantuamazones.stk:37 |
| [string data] | [shoulder] | 22 / 22 | stackable/monstercard/mcard_berhik.stk:37 |
| [string data] | [unlimited challenge] | 6 / 6 | sample/stackablesample-monster_card.stk:27 |
| [string data] | [waist] | 22 / 22 | stackable/monstercard/mcard_akaru.stk:37 |
| [string data] | [weapon] | 27 / 27 | sample/stackablesample-monster_card.stk:25 |
| [string data] | [weaving] | 667 / 667 | stackable/event/valentine/rcp_valentine.stk:55 |
| [string data] | [wrist] | 22 / 22 | stackable/monstercard/mcard_basilisk.stk:38 |
| [suitable job] | [at gunner] | 71 / 71 | stackable/10000001/10000763.stk:24 |
| [suitable job] | [fighter] | 75 / 75 | stackable/10000001/10000772.stk:24 |
| [suitable job] | [gunner] | 75 / 75 | stackable/10000001/10000769.stk:24 |
| [suitable job] | [mage] | 76 / 76 | stackable/10000001/10000760.stk:24 |
| [suitable job] | [priest] | 51 / 51 | stackable/10000001/10000766.stk:24 |
| [suitable job] | [swordman] | 76 / 76 | stackable/10000001/10000775.stk:24 |
| [usable job] | [all] | 5674 / 5674 | sample/stackablesample-legacy.stk:8 |
| [usable job] | [fighter] | 12 / 12 | stackable/quest/scroll_champion.stk:14 |
| [usable job] | [gunner] | 12 / 12 | stackable/quest/scroll_blaster.stk:14 |
| [usable job] | [mage] | 11 / 11 | stackable/quest/scroll_archmage.stk:14 |
| [usable job] | [priest] | 4 / 4 | stackable/quest/scroll_avenger.stk:14 |
| [usable job] | [swordman] | 12 / 12 | stackable/quest/scroll_asura.stk:14 |
