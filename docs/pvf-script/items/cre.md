# CRE 宠物脚本标签

由 `tools/item_script_research.py` 从来源 PVF 重建。版本、边界和计数规则见 [调研说明](README.md)。

正文 42 份，注册正文 40 份；标签原拼写 88 个（包含结束标签）。

下列参数是下一标签之前的观测词法形状，不是已经验证的参数语法。同名标签可出现在基础属性、套装、附魔、条件等不同作用域；表格没有将其合并为常驻效果。

| 原标签 | 中文含义与边界 | 含义证据 | 次数 / 文件 | 最常见直接参数 | 首例 | EXE 指令定位 |
| --- | --- | --- | ---: | --- | --- | --- |
| [/artifact slot] | 结束 [artifact slot] 段；允许的宠物装备颜色列表 red/blue/green，独立于徽章孔位颜色 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 26 / 26 | 无直接参数 | creature/amy/amy.cre:33 | 本次区间无同名直接引用 |
| [/attack info] | 结束 [attack info] 段；代码使用的 ATK 路径列表，样例依次普通/终结技能，逐种消费另核 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 39 / 39 | 无直接参数 | creature/amy/amy.cre:57 | 本次区间无同名直接引用 |
| [/damage] | 结束 [damage] 段；CreatureCommon 有序伤害整数表；公共 DamageRules 已消费，宠物完整生命周期未实现 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 词法结束标记；开始项：已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 无直接参数 | creature/common/creaturecommon.cre:38 | 本次区间无同名直接引用 |
| [/etc motion] | 结束 [etc motion] 段；代码按下标使用的附加动作列表，顺序不可重排 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 30 / 30 | 无直接参数 | creature/balam/balam.cre:62 | 本次区间无同名直接引用 |
| [/int data] | 结束 [int data] 段；宠物种类代码使用的有序整数，每种布局追对应消费者 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 41 / 41 | 无直接参数 | creature/amy/amy.cre:83 | 本次区间无同名直接引用 |
| [/mana] | 结束 [mana] 段；CreatureCommon 有序 MP 整数表；逐项公式未核，不补造字段名 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 词法结束标记；开始项：已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 无直接参数 | creature/common/creaturecommon.cre:43 | 本次区间无同名直接引用 |
| [/over skill level values] | 结束 [over skill level values] 段；终结技能说明数值的最低/最高值对，可有多对 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 词法结束标记；开始项：已有字段和说明消费者证据 | 23 / 23 | 无直接参数 | creature/amy/amy.cre:77 | 本次区间无同名直接引用 |
| [/piercing] | 结束 [piercing] 段；普通/终结技能的穿透值及 UI 显示标记；旧注释称不显示不受 artifact 加成，当前执行另核 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 25 / 25 | 无直接参数 | creature/amy/amy.cre:63 | 本次区间无同名直接引用 |
| [/skill level values] | 结束 [skill level values] 段；普通技能说明数值的最低/最高值对，可为空；不代表伤害执行已验证 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 词法结束标记；开始项：已有字段和说明消费者证据 | 15 / 15 | 无直接参数 | creature/belz/belz.cre:102 | 本次区间无同名直接引用 |
| [/skill string index] | 结束 [skill string index] 段；旧样例四个语言编号：技能名/说明、终结技能名/说明，不自动等同 skill string 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 1 / 1 | 无直接参数 | creature/creaturesample.cre:88 | 本次区间无同名直接引用 |
| [/skill string] | 结束 [skill string] 段；技能名称及说明，每两项一对；本版说明读取允许 0、2、4 项 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 词法结束标记；开始项：已有字段和说明消费者证据 | 38 / 38 | 无直接参数 | creature/amy/amy.cre:73 | 本次区间无同名直接引用 |
| [/string data] | 结束 [string data] 段；宠物代码使用的有序字符串资料 来源：PVF:creature/creaturesample.cre | 词法结束标记；开始项：原 CRE 样例注释；当前支持须另核 | 41 / 41 | 无直接参数 | creature/amy/amy.cre:86 | 本次区间无同名直接引用 |
| [MAX fill point] | 饱食度上限的单个整数；实际钳制和生命周期未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:9 | creature_common:0x902ff5、creature_common:0x903006 |
| [additional animation] | 附加动画的状态类型、层号、ANI 文件名，具体挂接/销毁另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 24 / 6 | 反引号×1，整数×1，反引号×1 | creature/creaturesample.cre:55 | creature:0x9026dd |
| [ambient in main game] | 地下城 ambient 两整数；具体范围和行为未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×2 | creature/common/creaturecommon.cre:24 | creature_common:0x903149 |
| [ambient in pvp] | PVP ambient 两整数；具体范围和行为未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×2 | creature/common/creaturecommon.cre:27 | creature_common:0x90317a |
| [ambient in room list] | 城镇 ambient 两整数；不能仅按英文推断是声音或空闲动作 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×2 | creature/common/creaturecommon.cre:21 | creature_common:0x903118 |
| [artifact slot] | 允许的宠物装备颜色列表 red/blue/green，独立于徽章孔位颜色 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 26 / 26 | 反引号×2 | creature/amy/amy.cre:32 | creature:0x902108 |
| [attack constant] | CreatureCommon 的单个 f32 攻击参数；完整公式尚未核验 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 浮点×1 | creature/common/creaturecommon.cre:1 | creature_common:0x902e79、creature_common:0x902ea3 |
| [attack info] | 代码使用的 ATK 路径列表，样例依次普通/终结技能，逐种消费另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 39 / 39 | 反引号×2 | creature/amy/amy.cre:54 | creature:0x902957 |
| [basic motion] | 基本动作 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 反引号×1 | creature/amy/amy.cre:40 | creature:0x902380 |
| [basic over effect] | 基本动作上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 17 / 17 | 反引号×1 | creature/belz/belz.cre:54 | creature:0x9025be |
| [basic under effect] | 基本动作下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 7 / 7 | 反引号×1 | creature/charp/charp.cre:56 | creature:0x90249f |
| [damage] | CreatureCommon 有序伤害整数表；公共 DamageRules 已消费，宠物完整生命周期未实现 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×7 | creature/common/creaturecommon.cre:30 | creature_common:0x9031ab |
| [default particle] | 常驻附加粒子路径，实际生成销毁链另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | creature/creaturesample.cre:57 | creature:0x9027e2 |
| [direction correct] | 是否面向当前移动方向；旧样例默认 1，本版缺省仍须另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:14 | creature:0x901fca |
| [dying delay] | 死亡/消失延迟相关单个整数；适用状态未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:19 | creature_common:0x9030f1 |
| [etc motion] | 代码按下标使用的附加动作列表，顺序不可重排 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 30 / 30 | 反引号×4 | creature/balam/balam.cre:60 | creature:0x902901 |
| [evolution creature id] | 进化后的 CRE 种类编号，旧注释 0 不进化，独立于 EQU 编号 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:89 | creature:0x902c88 |
| [evolution delay] | 进化延迟相关单个整数；单位与生命周期未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:17 | creature_common:0x9030ca |
| [evolution fade in delay] | 进化淡入相关单个整数；单位与时序消费者未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:13 | creature_common:0x90307c |
| [evolution fade out delay] | 进化淡出相关单个整数；单位与时序消费者未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:15 | creature_common:0x9030a3 |
| [evolution level] | 允许进化的宠物等级 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 28 / 28 | 整数×1 | creature/amy/amy.cre:91 | creature:0x902cb2 |
| [evolution quest] | 是否需要进化任务，旧注释 0 否/1 是；实际任务链另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:87 | creature:0x902c5b |
| [fill point to eat feed] | 进食相关饱食度的单个整数；阈值/增量/自动喂食关系未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:11 | creature_common:0x903037、creature_common:0x903048 |
| [floating height] | 悬浮高度；旧注释称 0 地面型，大于等于 1 为悬浮型 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:6 | creature:0x901ed4、creature:0x901ee5 |
| [gravity] | 重力参数；旧注释称默认 1500，本版缺省行为须另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:22 | creature:0x90203f |
| [int data] | 宠物种类代码使用的有序整数，每种布局追对应消费者 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×2 | creature/amy/amy.cre:78 | creature:0x902b85 |
| [layer] | 绘制层枚举，close/normal/bottom/closeback/middleback/distantback 等 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 反引号×1 | creature/amy/amy.cre:8 | creature:0x901f09、creature:0x901f1a |
| [learn overskill level] | 学会终结技能的宠物等级 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 38 / 38 | 整数×1 | creature/amy/amy.cre:34 | creature:0x902237 |
| [mana] | CreatureCommon 有序 MP 整数表；逐项公式未核，不补造字段名 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×3 | creature/common/creaturecommon.cre:39 | creature_common:0x903253 |
| [max level] | 宠物最高等级 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 41 / 41 | 整数×1 | creature/amy/amy.cre:28 | creature:0x9020b1 |
| [move speed] | 五项速度：X 基本/斜向、Y 基本/斜向、Z，独立于装备千分速度属性 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×5 | creature/amy/amy.cre:16 | creature:0x901ff5 |
| [name] | 宠物种类名称，本版多为文本引用 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 文本引用×1 | creature/amy/amy.cre:1 | creature:0x901e19、creature:0x901e43 |
| [over skill MP] | 终结技能 MP 消耗参数 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 38 / 38 | 整数×1 | creature/amy/amy.cre:38 | creature:0x90228e |
| [over skill level values] | 终结技能说明数值的最低/最高值对，可有多对 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 23 / 23 | 整数×4 | creature/amy/amy.cre:74 | creature:0x902a85 |
| [over skill motion] | 终结技能动作 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 38 / 38 | 反引号×1 | creature/amy/amy.cre:44 | creature:0x902424 |
| [over skill over effect] | 终结技能上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 14 / 14 | 反引号×1 | creature/belzebe/belzebe.cre:58 | creature:0x902662 |
| [over skill recovery time] | 终结技能蓄积时间参数 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 39 / 39 | 整数×1 | creature/amy/amy.cre:12 | creature:0x901f8e、creature:0x901f9f |
| [over skill type] | 终结技能 active/passive 类型 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 17 / 17 | 反引号×1 | creature/amy/amy.cre:66 | creature:0x90231f |
| [over skill under effect] | 终结技能下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 5 / 5 | 反引号×1 | creature/creaturesample.cre:43 | creature:0x902543 |
| [parent max level] | 可对宠物产生影响的角色等级上限；等级影响公式待核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:30 | creature:0x9020db |
| [permission level] | 允许使用宠物的角色最低等级，独立于宠物自身等级 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:26 | creature:0x90208b |
| [piercing] | 普通/终结技能的穿透值及 UI 显示标记；旧注释称不显示不受 artifact 加成，当前执行另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 25 / 25 | 整数×4 | creature/amy/amy.cre:58 | creature:0x902b05 |
| [response delay] | CreatureCommon 的单个整数回应延迟参数；计时消费者未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:3 | creature_common:0x902ef3、creature_common:0x902f04 |
| [response motion] | 回应动作 ANI 路径，旧注释描述为鸣叫动作 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 反引号×1 | creature/amy/amy.cre:46 | creature:0x90244d |
| [response over effect] | 回应动作上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 15 / 15 | 反引号×1 | creature/belz/belz.cre:62 | creature:0x90268b |
| [response sound tag] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 39 / 39 | 反引号×1 | creature/amy/amy.cre:48 | creature:0x90280b |
| [response under effect] | 回应动作下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 5 / 5 | 反引号×1 | creature/creaturesample.cre:44 | creature:0x90256c |
| [revision x] | 宠物物品栏显示 X 坐标修正 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 33 / 33 | 整数×1 | creature/amy/amy.cre:50 | creature:0x9028af |
| [revision y] | 宠物物品栏显示 Y 坐标修正 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 33 / 33 | 整数×1 | creature/amy/amy.cre:52 | creature:0x9028d8 |
| [run motion] | 奔跑动作 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 36 / 36 | 反引号×1 | creature/balam/balam.cre:46 | creature:0x9023d2 |
| [run over effect] | 奔跑动作上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 4 / 4 | 反引号×1 | creature/belz/belz.cre:58 | creature:0x902610 |
| [run sound tag] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 7 / 7 | 反引号×1 | creature/earth_goblin/earth_goblin.cre:54 | creature:0x902886 |
| [run under effect] | 奔跑动作下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 1 / 1 | 反引号×1 | creature/creaturesample.cre:41 | creature:0x9024f1 |
| [second per fill point charge] | 饱食度恢复时间的单个整数；计时条件与公式未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:7 | creature_common:0x902f84、creature_common:0x902f95 |
| [second per fill point spend] | 饱食度消耗时间的单个整数；计时条件与公式未核 来源：docs/pvf-script/etcparameter-creaturecommon.md；docs/resources/evidence/character-runtime-exe.json | 已有 CreatureCommon 声明结构证据；生命周期另核 | 1 / 1 | 整数×1 | creature/common/creaturecommon.cre:5 | creature_common:0x902f29、creature_common:0x902f3a |
| [skill MP] | 普通宠物技能 MP 消耗参数 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 40 / 40 | 整数×1 | creature/amy/amy.cre:36 | creature:0x902261 |
| [skill level values] | 普通技能说明数值的最低/最高值对，可为空；不代表伤害执行已验证 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 15 / 15 | 整数×4 | creature/belz/belz.cre:95 | creature:0x902a09 |
| [skill motion] | 普通技能动作 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 39 / 39 | 反引号×1 | creature/amy/amy.cre:42 | creature:0x9023fb |
| [skill over effect] | 普通技能上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 14 / 14 | 反引号×1 | creature/belz/belz.cre:60 | creature:0x902639 |
| [skill recovery time] | 普通技能攻击后恢复到可攻击状态的等待时间，充能时序另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×1 | creature/amy/amy.cre:10 | creature:0x901f52、creature:0x901f63 |
| [skill string index] | 旧样例四个语言编号：技能名/说明、终结技能名/说明，不自动等同 skill string 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 1 / 1 | 整数×4 | creature/creaturesample.cre:83 | 本次区间无同名直接引用 |
| [skill string] | 技能名称及说明，每两项一对；本版说明读取允许 0、2、4 项 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 38 / 38 | 文本引用×4 | creature/amy/amy.cre:68 | creature:0x9029b3 |
| [skill type] | 普通技能 active/passive 类型；旧注释称缺失为 active，本版缺省另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 17 / 17 | 反引号×1 | creature/amy/amy.cre:64 | creature:0x9022be |
| [skill under effect] | 普通技能下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 4 / 4 | 反引号×1 | creature/creaturesample.cre:42 | creature:0x90251a |
| [special motion] | 特殊动作 ANI 路径，触发状态另核 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 2 / 2 | 反引号×1 | creature/belz/belz.cre:52 | creature:0x902476 |
| [special over effect] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 1 / 1 | 反引号×1 | creature/belz/belz.cre:64 | creature:0x9026b4 |
| [special over motion] | 旧注释称特殊动作上层效果，拼写为 over motion，不能自动改成 effect 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 1 / 1 | 反引号×1 | creature/creaturesample.cre:53 | 本次区间无同名直接引用 |
| [special under motion] | 旧注释称特殊动作下层效果，拼写为 under motion，不能自动改成 effect 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 1 / 1 | 反引号×1 | creature/creaturesample.cre:45 | 本次区间无同名直接引用 |
| [start level] | 宠物起始等级 来源：docs/pvf-script/item-info.md；docs/resources/item-hover.md | 已有字段和说明消费者证据 | 41 / 41 | 整数×1 | creature/amy/amy.cre:24 | creature:0x902065 |
| [string data] | 宠物代码使用的有序字符串资料 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 反引号×1 | creature/amy/amy.cre:84 | creature:0x902c05 |
| [walk motion] | 步行动作 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 36 / 36 | 反引号×1 | creature/balam/balam.cre:44 | creature:0x9023a9 |
| [walk over effect] | 步行动作上层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 4 / 4 | 反引号×1 | creature/belz/belz.cre:56 | creature:0x9025e7 |
| [walk sound tag] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 7 / 7 | 反引号×1 | creature/earth_goblin/earth_goblin.cre:52 | creature:0x90285d |
| [walk under effect] | 步行动作下层效果 ANI 路径 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 1 / 1 | 反引号×1 | creature/creaturesample.cre:40 | creature:0x9024c8 |
| [width] | X、Y 两轴宽度，像素，原注释明确顺序 来源：PVF:creature/creaturesample.cre | 原 CRE 样例注释；当前支持须另核 | 41 / 41 | 整数×2 | creature/amy/amy.cre:3 | creature:0x901e94、creature:0x901ea5 |
| [wing sound tag] | 待证：当前只有脚本实例及静态定位，未确认字段含义 | 待证 | 9 / 9 | 反引号×1 | creature/belzebe/belzebe.cre:64 | creature:0x902834 |

## 反引号内的方括号字符串

以下是参数值，不能当成标签。上下文只表示最近的前置标签，不代替嵌套语法或运行时解释。

| 前置标签 | 原参数值 | 次数 / 文件 | 位置 |
| --- | --- | ---: | --- |
| [additional animation] | [basic] | 6 / 6 | creature/creaturesample.cre:55 |
| [additional animation] | [over skill] | 3 / 3 | creature/haagenti/haagenti.cre:64 |
| [additional animation] | [response] | 5 / 5 | creature/dragon/blue.cre:55 |
| [additional animation] | [run] | 2 / 2 | creature/dragon/blue.cre:63 |
| [additional animation] | [skill] | 6 / 4 | creature/dragon/blue.cre:47 |
| [additional animation] | [walk] | 2 / 2 | creature/dragon/blue.cre:59 |
| [layer] | [bottom] | 1 / 1 | creature/creaturesample.cre:7 |
| [layer] | [normal] | 40 / 40 | creature/amy/amy.cre:9 |
| [over skill type] | [active] | 2 / 2 | creature/haagenti/haagenti.cre:92 |
| [over skill type] | [passive] | 15 / 15 | creature/amy/amy.cre:67 |
| [skill type] | [active] | 13 / 13 | creature/belz/belz.cre:86 |
| [skill type] | [passive] | 4 / 4 | creature/amy/amy.cre:65 |
