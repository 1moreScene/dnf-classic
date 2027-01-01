# .skl 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：757；解密后总字节数：1273973；带词法诊断文件：0。

表中区分声明、按模式装载和实际消费。原程序地址、源文件警告及未接入的前置功能见 [SKL 技能声明](../../skl.md)。

内容分类 `text_lexed`：757 个文件。示例：

- skill/atgunner/statusup.skl
- skill/fighter/cancelbackstep.skl
- skill/swordman/hardattack.skl

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/command] | 399 | 399 | skill/swordman/hardattack.skl:40 | 结束 [command] 区段。 |
| [/consume item] | 167 | 163 | skill/gunner/nielsniping.skl:49 | 结束 [consume item] 区段。 |
| [/death tower] | 235 | 233 | skill/swordman/hardattack.skl:120 | 结束 [death tower] 区段。 |
| [/dungeon] | 233 | 233 | skill/swordman/hardattack.skl:116 | 结束 [dungeon] 区段。 |
| [/level info] | 867 | 515 | skill/atgunner/statusup.skl:128 | 结束 [level info] 区段。 |
| [/level property] | 515 | 514 | skill/atgunner/statusup.skl:145 | 结束 [level property] 区段。 |
| [/limit count] | 5 | 5 | skill/priest/fountainoflife.skl:86 | 结束 [limit count] 区段。 |
| [/pre required skill] | 436 | 436 | skill/fighter/cancelbackstep.skl:11 | 结束 [pre required skill] 区段。 |
| [/purchase cost] | 757 | 757 | skill/atgunner/statusup.skl:11 | 结束 [purchase cost] 区段。 |
| [/purchase gold] | 12 | 12 | skill/atgunner/statusup.skl:17 | 结束 [purchase gold] 区段。 |
| [/purchase gsp] | 12 | 12 | skill/atgunner/statusup.skl:14 | 结束 [purchase gsp] 区段。 |
| [/pvp] | 424 | 423 | skill/swordman/hardattack.skl:118 | 结束 [pvp] 区段。 |
| [/skill fitness growtype] | 757 | 757 | skill/atgunner/statusup.skl:40 | 结束 [skill fitness growtype] 区段。 |
| [/skill fitness second growtype] | 47 | 47 | skill/priest/dryout.skl:39 | 结束 [skill fitness second growtype] 区段。 |
| [/skill preloading image] | 293 | 293 | skill/fighter/dashafterdash.skl:340 | 结束 [skill preloading image] 区段。 |
| [/skill under cooltime effect] | 14 | 14 | skill/mage/chaserfire.skl:48 | 结束 [skill under cooltime effect] 区段。 |
| [/static data] | 674 | 574 | skill/fighter/cancelbackstep.skl:37 | 结束 [static data] 区段。 |
| [/warroom] | 233 | 233 | skill/swordman/hardattack.skl:122 | 结束 [warroom]。 |
| [auto cooltime apply] | 37 | 37 | skill/fighter/dashafterdash.skl:37 | 接收技能使用时，1 发起冷却，-1 写入持续时间 -1（持续冷却），其他值不执行这两种操作。 |
| [auto limit count reduce] | 4 | 4 | skill/priest/fountainoflife.skl:87 | 非零时按公共使用流程自动扣减技能次数。 |
| [basic explain] | 755 | 755 | skill/atgunner/statusup.skl:7 | 技能简要说明，保留语言表引用，详情窗口按需解析。 |
| [casting time] | 238 | 205 | skill/mage/sunburst.skl:38 | 首级和最高等级施法时间，单位毫秒。插值、截断后按来源 5 修正。 |
| [command key explain] | 384 | 383 | skill/swordman/hardattack.skl:41 | 详情窗口的操作指令说明。封印时使用原提示词条。 |
| [command] | 399 | 399 | skill/swordman/hardattack.skl:36 | 操作指令。逻辑键、按住条件、触发方式及间隔交给 CNCommandChecker。 |
| [consume MP] | 444 | 405 | skill/swordman/hardattack.skl:44 | 首级和最高等级的施放 MP 消耗，插值后应用技能、武器、指令及来源 3 修正。 |
| [consume item] | 167 | 163 | skill/gunner/nielsniping.skl:45 | 物品编号、首级与最高等级数量。本机按等级求值，跳过零需求，按主背包首个匹配槽校验，成功后通过命令 18 原因 2 提交。 |
| [cool time] | 547 | 379 | skill/swordman/hardattack.skl:47 | 首级和最高等级冷却毫秒数，公共冷却流程应用倍率、优惠及关联技能。 |
| [death tower] | 235 | 233 | skill/swordman/hardattack.skl:119 | 模式 10 的死亡之塔声明。 |
| [dungeon] | 233 | 233 | skill/swordman/hardattack.skl:43 | 模式 0、1、2、3、5、8 的地下城声明，其他模式也按原顺序读入作为回退。 |
| [durability decrease rate] | 352 | 352 | skill/swordman/hardattack.skl:27 | 技能使用通知的武器耐久消耗率。乘 ETC 技能系数后截断，按武器效果类型取 CHR 修正后再截断，以千分率抽样。 |
| [explain] | 757 | 757 | skill/atgunner/statusup.skl:5 | 详细说明文字或语言表引用，供技能详情窗口使用。 |
| [growtype fitness] | 1 | 1 | sample/skillsample.skl:28 | 五个转职适合度。旧样例只写四个，原文可查，拒绝按五项安装。 |
| [growtype maximum level] | 757 | 757 | skill/atgunner/statusup.skl:28 | 五个转职等级上限。高于技能最大等级的值会抬高公共表上限。 |
| [icon] | 757 | 757 | skill/atgunner/statusup.skl:41 | 普通与禁用图像路径及对应帧号，供技能图标使用。 |
| [league ban] | 19 | 19 | skill/atgunner/empstorm.skl:61 | 仅 1 表示禁止参加联赛，受技能可用性检查的联赛条件约束。 |
| [level info] | 869 | 515 | skill/atgunner/statusup.skl:46 | 列数后接逐级数值，装载时转为逐列索引。零列仅允许空表。武器精通用当前等级和职业对应列计算。 |
| [level property] | 515 | 514 | skill/atgunner/statusup.skl:129 | 等级区间、说明模板和参数三元组。先删除相交的旧等级说明，再追加新记录。 |
| [limit count] | 5 | 5 | skill/priest/fountainoflife.skl:55 | 逐级可用次数。非空短表重复末项至最大等级，读取时直接按等级索引。 |
| [maintain MP] | 3 | 3 | skill/swordman/dotarea.skl:36 | 持续 MP 的两个浮点端点。按级保留单精度，已实现读取和所有者修正，持续扣除由技能状态触发。 |
| [maximum level] | 757 | 757 | skill/atgunner/statusup.skl:26 | 技能最大等级。经转职上限校正后供插值、短表补齐、角色技能等级及预览使用。 |
| [name2] | 757 | 757 | skill/atgunner/statusup.skl:3 | 技能副名或语言表引用。 |
| [name] | 757 | 757 | skill/atgunner/statusup.skl:1 | 技能名称或语言表引用，供详情和物品技能引用使用。 |
| [pre required skill] | 436 | 436 | skill/fighter/cancelbackstep.skl:8 | 前置技能编号和所需等级的有序对。仅装载学习条件。 |
| [purchase cost] | 757 | 757 | skill/atgunner/statusup.skl:9 | 逐级购买 SP。短表重复末项，仅装载费用。 |
| [purchase gold] | 12 | 12 | skill/atgunner/statusup.skl:15 | 逐级购买金币。非空短表重复末项，仅装载费用。 |
| [purchase gsp] | 12 | 12 | skill/atgunner/statusup.skl:12 | 逐级购买 GSP。非空短表重复末项，仅装载费用。 |
| [pvp] | 424 | 423 | skill/swordman/hardattack.skl:117 | 模式 4、9 的决斗场声明。普通决斗场按声明顺序合并，另见[伤害列的换算](../../pvp-balance.md)。 |
| [required level range] | 511 | 511 | skill/atgunner/statusup.skl:20 | 学习所需角色等级间隔。仅装载学习条件。 |
| [required level] | 748 | 748 | skill/atgunner/statusup.skl:18 | 学习所需角色等级。仅装载学习条件。 |
| [seal enable] | 10 | 10 | skill/gunner/chargingsupply.skl:34 | 非零表示允许技能封印。仅装载，独立于操作指令封印。 |
| [second growtype fitness] | 1 | 1 | sample/skillsample.skl:38 | 五组、每组两个二次转职适合度。仅装载学习条件。 |
| [second growtype maximum level] | 47 | 47 | skill/priest/dryout.skl:24 | 五组、每组两个二次转职等级上限，不参与一次转职上限校正。 |
| [shake screen] | 92 | 92 | skill/fighter/dashafterdash.skl:41 | 5609F0读取画面震动强度和时长；时长实参−1使用声明值，再交548E20。CNRDSkill共用参数接口，具体职业状态保留原地图/本机触发门，爆头5见gunner-shot.md。 |
| [skill class] | 757 | 757 | skill/atgunner/statusup.skl:24 | 技能分类，参与技能面板槽位分配。 |
| [skill command advantage] | 183 | 183 | skill/gunner/nielsniping.skl:66 | 操作指令优惠，依次为冷却和 MP 的千分值。 |
| [skill fitness growtype] | 757 | 757 | skill/atgunner/statusup.skl:34 | 可学习该技能的转职编号列表。仅装载学习条件。 |
| [skill fitness second growtype] | 47 | 47 | skill/priest/dryout.skl:37 | 可学习该技能的二次转职编号列表。仅装载学习条件。 |
| [skill preloading image] | 293 | 293 | skill/fighter/dashafterdash.skl:339 | 按声明顺序追加预加载图像路径。尚未调度资源预加载。 |
| [skill under cooltime effect] | 14 | 14 | skill/mage/chaserfire.skl:47 | 一起开始计时或写入持续时间 -1 的技能编号列表，按原顺序处理。 |
| [start cool time] | 126 | 126 | skill/gunner/nielsniping.skl:204 | 开场冷却毫秒数的首尾端点。按级插值供详情读取，普通决斗场交战开始和本人复活时启动正值及关联冷却。 |
| [static data] | 674 | 574 | skill/fighter/cancelbackstep.skl:36 | 按零起始索引读取的静态整数表，供职业技能和说明参数使用。防具精通按职业和防具子类型选列，重甲和板甲另有未掌握时的惩罚列。 |
| [steel learning skill] | 17 | 17 | skill/fighter/dashpunch.skl:16 | 偷学技能的四个整数。第一项仅 1 启用，第二项保存于 +28C，第三项是 SP 百分比，第四项为额外所需等级。由导师类型、职业适合度、转职上限及 NPC 名单共同筛选。 |
| [type] | 757 | 757 | skill/atgunner/statusup.skl:22 | 主动或被动技能。影响面板槽位、使用流程及详情显示。 |
| [warroom] | 233 | 233 | skill/swordman/hardattack.skl:121 | 91D200 的场景 6、7 覆盖声明。战场使用模式 6，空段保留 [dungeon] 参数，技能伤害另按档位天平换算。 |
| [weapon effect type] | 147 | 147 | skill/swordman/hardattack.skl:29 | 选择无、物理或魔法武器的 MP 与冷却倍率。 |
