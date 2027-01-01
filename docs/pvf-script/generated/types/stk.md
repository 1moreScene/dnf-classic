# .stk 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：4069；解密后总字节数：2135752；带词法诊断文件：0。

本表的附魔释义限于[怪物卡片、徽章和附魔配方](../../enchant.md)。冷却字段的解析、判定、维持和绘制见[物品与技能使用反馈](../../../resources/use-feedback.md)。其他标签的统计不代表已实现对应行为。

内容分类 `text_lexed`：4069 个文件。示例：

- stackable/event/goldcard/sharpeye_kiri_real.stk
- stackable/recipe/nrcp_tra_rudechantre.stk
- stackable/emblem/platinum/emblem_platinumftskill1.stk

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/avatar jewel target type] | 511 | 511 | stackable/emblem/platinum/emblem_platinumftskill1.stk:27 | 词法识别；语义待验证 |
| [/avatar] | 181 | 73 | stackable/event/unlimited/gift_unlimitedsupportsm.stk:36 | 结束 [booster info] 中本次装扮组。 |
| [/booster info] | 215 | 215 | stackable/emblem/booster/emblem_boosteryellow3.stk:764 | 结束全部礼包奖励组。缺失时禁止开启。 |
| [/cera] | 178 | 78 | stackable/event/unlimited/gift_unlimitedsupportsm.stk:66 | 结束 [booster info] 中本次商城物品组。 |
| [/consume item] | 8 | 8 | stackable/chaotictrump_michelle.stk:45 | 词法识别；语义待验证 |
| [/creature] | 15 | 13 | stackable/cash/limit/limitpackage_creature1.stk:92 | 结束 [booster info] 中本次宠物组。 |
| [/emblem] | 6 | 1 | stackable/cash/box_dreamfighteremblem.stk:50 | 结束 [booster info] 中本次徽章组。 |
| [/enchant] | 603 | 603 | stackable/emblem/platinum/emblem_platinumftskill1.stk:47 | 结束卡片或徽章的属性段。 |
| [/equipment] | 28 | 28 | stackable/cash/package_challenger2008sm.stk:49 | 结束 [booster info] 中本次装备组。 |
| [/etc] | 133 | 90 | stackable/event/dnfradio/box_radio2ndaniiversary.stk:42 | 结束 [booster info] 中本次其他物品组。 |
| [/if] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:42 | 结束附魔条件。 |
| [/int data] | 1433 | 1433 | stackable/recipe/nrcp_tra_rudechantre.stk:47 | 结束当前物品的整数资料。 |
| [/package data] | 590 | 590 | stackable/10148001/10148559.stk:22 | 结束 [package data] 的奖励列表。 |
| [/skill levelup] | 109 | 109 | stackable/emblem/platinum/emblem_platinumftskill1.stk:46 | 结束附魔属性中的技能等级声明。 |
| [/special avatar] | 64 | 19 | stackable/cash/wildavatar_cat.stk:188 | 结束 [booster info] 中本次特殊装扮组。 |
| [/stackable] | 84 | 32 | stackable/emblem/booster/emblem_boosteryellow3.stk:67 | 结束 [booster info] 中本次可堆叠物品组。 |
| [/stat change] | 97 | 97 | stackable/event/goldcard/sharpeye_kiri_real.stk:37 | 结束本物品的属性变化序列。 |
| [/string data] | 1200 | 1200 | stackable/recipe/nrcp_tra_rudechantre.stk:50 | 结束当前物品的字符串资料。 |
| [/suitable job] | 446 | 446 | stackable/10148001/10148559.stk:25 | 词法识别；语义待验证 |
| [/then] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:54 | 结束附魔条件效果。 |
| [/usable job] | 4068 | 4068 | stackable/event/goldcard/sharpeye_kiri_real.stk:15 | 结束可用职业列表。 |
| [HP MAX] | 40 | 40 | stackable/emblem/green/brightemblem2_greenhpmax2.stk:34 | 在 [enchant] 段中沿共用属性入口处理HP 上限。 |
| [HP drain] | 1 | 1 | sample/stackablesample-monster_card.stk:121 | 词法识别；语义待验证 |
| [HP regen speed] | 13 | 13 | stackable/emblem/yellow/glitteremblem_yellowhpregen.stk:29 | 在 [enchant] 段中沿共用属性入口处理HP 恢复速度。 |
| [MP MAX] | 38 | 38 | stackable/emblem/multi/dreamemblem_dualstrmpmax.stk:35 | 在 [enchant] 段中沿共用属性入口处理MP 上限。 |
| [MP drain] | 1 | 1 | sample/stackablesample-monster_card.stk:122 | 词法识别；语义待验证 |
| [MP regen speed rate] | 2 | 2 | stackable/emblem/multi/emblem_redyellow.stk:30 | 词法识别；语义待验证 |
| [MP regen speed] | 13 | 13 | stackable/emblem/yellow/glitteremblem_yellowmpregen.stk:29 | 在 [enchant] 段中沿共用属性入口处理MP 恢复速度。 |
| [active status recovery] | 46 | 46 | stackable/ptn_nbantidote.stk:36 | 异常名、可解除的最高等级、myself 或 party。指定异常的 -1 跳过等级比较。all 遍历全部活动槽，按各槽最高等级判断。 |
| [active status] | 1 | 1 | sample/stackablesample-monster_card.stk:92 | 词法识别；语义待验证 |
| [all activestatus resistance] | 6 | 6 | stackable/emblem/multi/brightemblem2_multiallstatusresist.stk:37 | 词法识别；语义待验证 |
| [all elemental resistance] | 7 | 7 | stackable/emblem/multi/splemblem_multialleleresist.stk:32 | 在 [enchant] 段中沿共用属性入口处理所有属性抗性。 |
| [applying range] | 2 | 2 | sample/stackablesample.stk:55 | 词法识别；语义待验证 |
| [attach type] | 4013 | 4013 | stackable/event/goldcard/sharpeye_kiri_real.stk:9 | 附着类型。材料和任务物品出现 [free]、[trade]、[trade delete]，控制交易限制说明和图标边框。 |
| [attack speed] | 32 | 32 | stackable/emblem/yellow/glitteremblem_yellowatkspeed2.stk:29 | 在 [enchant] 段中沿共用属性入口处理攻击速度。 |
| [attack success] | 3 | 3 | stackable/emblem/platinum/emblem_platinumatk1.stk:40 | 白金徽章监听成功命中。 |
| [avatar jewel target type] | 511 | 511 | stackable/emblem/platinum/emblem_platinumftskill1.stk:25 | 词法识别；语义待验证 |
| [avatar package preview info] | 88 | 88 | stackable/cash/package_08christmasft1.stk:36 | 商城礼包 127 号预览窗的 IMG 路径和帧号。8D9AF0 读取，9EBCD0 在商品图标悬停时加载。见[商城结算](../../cash-shop.md)。 |
| [avatar] | 181 | 73 | stackable/event/unlimited/gift_unlimitedsupportsm.stk:29 | [booster info] 内为装扮组（类型 0）。每行数量后另读一个 16 位值和一个 8 位值。本版固定装扮的第二列为零，第一列按 EQU 交叉核对为期限天数，见[开包证据](../../../resources/booster.md)。 |
| [bleeding resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:71 | 词法识别；语义待验证 |
| [blind resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:65 | 词法识别；语义待验证 |
| [booster info] | 219 | 219 | stackable/emblem/booster/emblem_boosteryellow3.stk:25 | [礼包奖励组](../../../resources/booster.md)。保持原组顺序，同名组各自抽取。组首为抽取次数，每行依次为物品编号、权重、数量。装扮另读两个字段。 |
| [buff] | 5 | 5 | stackable/professional/potion/ptn_superarmor.stk:37 | 增益名、持续毫秒和目标。7103 的 superarmor 作用于使用者，和各项能力共用起点、分别到期。1142、2600022 可只声明 superarmor，独立时长分别为 600000、60000 毫秒，复用同一增益实例接口。 |
| [cash] | 5 | 5 | stackable/cash/river_lethe.stk:29 | 词法识别；语义待验证 |
| [cast speed] | 32 | 32 | stackable/emblem/multi/splendidemblem_dualcastspeedmovespeed.stk:34 | 在 [enchant] 段中沿共用属性入口处理施放速度。 |
| [casting] | 3 | 3 | stackable/emblem/platinum/emblem_platinumcast1.stk:40 | 白金徽章监听施放事件。 |
| [cera] | 178 | 78 | stackable/event/unlimited/gift_unlimitedsupportsm.stk:61 | [booster info] 内为商城物品组（类型 2）。按组内各行权重累加，发放方式还需核对奖励编号。 |
| [confuse resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:72 | 词法识别；语义待验证 |
| [consume item] | 8 | 8 | stackable/chaotictrump_michelle.stk:40 | 主动使用额外扣除的物品编号、数量，可连续多对。无限消耗品保留本体，库存不足时整件拒绝。 |
| [cool time] | 490 | 490 | stackable/event/goldcard/sharpeye_kiri_real.stk:26 | 使用冷却的毫秒数，缺省为零。通知 185 恢复时与剩余毫秒取较大值作为绘制总时长。[disguise] 的零值在参考服按 10 秒登记。 |
| [cooltime group] | 265 | 265 | stackable/plant_lamihwaleaf.stk:35 | 组号。缺省或 -1 按物品编号独立计时，其余按组共用时长和截止时间。 |
| [cooltime maintenance] | 25 | 25 | stackable/event/burning/item_burningtest.stk:39 | 三个整数随冷却记录保存。484CF0 的原因 1、2 分别按第一、第二位保留，原因 4 全清。第三位用途未证实。 |
| [cooltime] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:38 | 白金徽章的条件冷却毫秒数，按实际孔位分别计时。 |
| [creation rate] | 313 | 313 | stackable/recipe/nrcp_belt_felon_incubi.stk:9 | 生成池权重，配方同时参与堆叠物品和配方类别。 见[副本掉落](../../../resources/dungeon-loot.md)。 |
| [creature minimum level] | 3 | 3 | stackable/cash/creature/creature_food.stk:20 | 宠物道具要求的最低宠物等级。饲料 24、改名卡 25、权限书 26 与当前出战宠物等级比较。 |
| [creature] | 15 | 13 | stackable/cash/limit/limitpackage_creature1.stk:27 | [booster info] 内为宠物组（类型 3）。按组内各行权重累加，抽中的宠物蛋逐件发入空间 7 的 0～139 槽，见[开包证据](../../../resources/booster.md)。 |
| [critical hit] | 1 | 1 | sample/stackablesample-monster_card.stk:114 | 词法识别；语义待验证 |
| [curse resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:64 | 词法识别；语义待验证 |
| [dark attack] | 4 | 4 | stackable/monstercard/mcard_humpri.stk:46 | 在 [enchant] 段中增加暗属性强化。 |
| [dark resistance] | 2 | 2 | sample/stackablesample-monster_card.stk:56 | 在 [enchant] 段中增加暗属性抗性。 |
| [deadlystrike resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:70 | 词法识别；语义待验证 |
| [deelement resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:69 | 词法识别；语义待验证 |
| [disable] | 3 | 3 | stackable/event/burning/item_burning.stk:50 | 无参数，清除模板 +24C 的可用标志。即使模板尚未到期也不能使用，物品图标叠加红色遮罩。 |
| [duration] | 4 | 4 | stackable/emblem/platinum/emblem_platinumcast1.stk:46 | 白金徽章的临时属性持续毫秒数。 |
| [effect maintenance] | 32 | 32 | stackable/professional/potion/nostrum_intermana.stk:35 | 依次读取四个维持标志至 +7C 至 +7F。经验药均为 1 1 1 0，第三位决定是否保存增益剩余时间。第四位用途未证实。 |
| [elemental property] | 3 | 3 | sample/stackablesample-monster_card.stk:91 | 卡片附加的攻击元素，按攻击信息的武器适用条件安装。 |
| [emblem] | 6 | 1 | stackable/cash/box_dreamfighteremblem.stk:33 | [booster info] 内为徽章组（类型 8）。按组内各行权重累加，发放方式还需核对奖励编号。 |
| [enchant] | 605 | 604 | stackable/emblem/platinum/emblem_platinumftskill1.stk:30 | 怪物卡片及徽章的属性段，共用 EQU 属性和条件解析，按装备实例及实际孔位安装。 |
| [equipment magical attack] | 5 | 5 | stackable/monstercard/mcard_gashengrigun.stk:46 | 在 [enchant] 段中沿共用属性入口处理装备魔法攻击力，按共用装备算法取首项。 |
| [equipment magical defense] | 15 | 15 | stackable/emblem/blue/brightemblem2_bluemagicaldefense2.stk:34 | 在 [enchant] 段中沿共用属性入口处理装备魔法防御力。 |
| [equipment physical attack] | 5 | 5 | stackable/monstercard/mcard_bitbusty.stk:46 | 在 [enchant] 段中沿共用属性入口处理装备物理攻击力，按共用装备算法取首项。 |
| [equipment physical defense] | 15 | 15 | stackable/emblem/blue/glitteremblem_bluephysicaldefense.stk:29 | 词法识别；语义待验证 |
| [equipment] | 28 | 28 | stackable/cash/package_challenger2008sm.stk:44 | [booster info] 内为装备组（类型 4）。按组内各行权重累加，发放方式还需核对奖励编号。 |
| [etc] | 133 | 90 | stackable/event/dnfradio/box_radio2ndaniiversary.stk:31 | [booster info] 内为其他物品组（类型 6）。按组内各行权重累加，发放方式还需核对奖励编号。 |
| [except status recovery] | 9 | 9 | stackable/ptn_nbmindcontrolrecovery.stk:36 | 特殊状态、地下城基准等级上限、目标。silence 为 1，mindcontrol 为 2，disease 为 3。前两类以 47F080 的等级判断及受体控制权为准，-1 不限等级。47F115 跳过类型 3。 |
| [exp bonus rate] | 16 | 16 | stackable/event/burning/item_burningtest.stk:46 | 个人地下城通关基础经验的额外倍率，1 表示额外获得一份。时长取 [stat change duration] 的毫秒值。 |
| [expiration date] | 59 | 59 | stackable/event/season2/s2_dnf2.stk:31 | 绝对截止时间，单位为 Unix 秒。材料按此限制发放、拾取和持有，堆叠数量不变为剩余秒数。 |
| [explain] | 1251 | 1251 | stackable/temp/cubu_blue2.stk:3 | 物品说明正文，优先于简略和详细说明。 |
| [field image] | 2607 | 2607 | stackable/recipe/nrcp_tra_rudechantre.stk:21 | 地面物品的 IMG 路径及帧号。 |
| [finish point price] | 13 | 13 | stackable/fp/scmedicine_wisdom.stk:27 | 胜点价格。非零时使用胜点图标标记，说明不显示金币回收价。 |
| [fire attack] | 4 | 4 | stackable/monstercard/mcard_bentinck.stk:46 | 在 [enchant] 段中增加火属性强化。 |
| [fire resistance] | 4 | 4 | stackable/monstercard/mcard_holloweye.stk:46 | 在 [enchant] 段中增加火属性抗性。 |
| [flavor text] | 566 | 566 | stackable/event/goldcard/sharpeye_kiri_real.stk:5 | 物品说明末尾的附加文字。 |
| [fort damage rate] | 1 | 1 | sample/stackablesample-monster_card.stk:118 | 词法识别；语义待验证 |
| [freeze resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:61 | 词法识别；语义待验证 |
| [grade] | 4066 | 4066 | stackable/event/goldcard/sharpeye_kiri_real.stk:7 | 脚本等级，独立于最低使用等级和稀有度。 |
| [guild power war point] | 3 | 3 | stackable/book_expguild1.stk:28 | 物品店购买所需公会势力战点数。8D9D1B 读取，9A8198 累加报价，9A8488 校验余额。本版博肯出售的经验书 1200 要求 500 点。见[公会窗口](../../guild-ui.md)。 |
| [hit recovery] | 31 | 31 | stackable/emblem/multi/glitteringemblem_dualhitrecoveryhitrate2.stk:32 | 在 [enchant] 段中增加硬直。 |
| [hold resistance] | 2 | 2 | sample/stackablesample-monster_card.stk:73 | 在 [enchant] 段中沿共用属性入口处理束缚抗性。 |
| [hp recovery] | 76 | 76 | stackable/susia_beer.stk:37 | HP 恢复。加法给定总量，百分比在使用时取 HP 上限乘比例并截断。后两项为持续毫秒和目标。按累计整数差交付。 |
| [human damage rate] | 1 | 1 | sample/stackablesample-monster_card.stk:117 | 词法识别；语义待验证 |
| [icon mark] | 291 | 291 | stackable/emblem/multi/dreamemblem_dualstrmpmax.stk:19 | 物品图标额外标记的 IMG 路径及帧号，在附着类型边框后绘制。 |
| [icon] | 4068 | 4068 | stackable/event/goldcard/sharpeye_kiri_real.stk:20 | 背包与快捷栏图标的 IMG 路径及帧号。 |
| [if] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:37 | 附魔段中的条件开始，与随后 [then] 配对。 |
| [ignore defense] | 1 | 1 | sample/stackablesample-monster_card.stk:116 | 词法识别；语义待验证 |
| [int data] | 1433 | 1433 | stackable/recipe/nrcp_tra_rudechantre.stk:31 | [普通设计图与 NPC 生产](../../npc.md)按材料、产物、技能依次读取数量及编号、用量对。材料零号累计金币，普通格式末尾可有零，副职业和附魔另行解析。附魔配方按顺序读取材料、产物、技能的计数与编号数量对，末尾可带整数标志。本版 97 张怪物卡片各保留两个有序整数。参考服购物券优先取首列面额，当前八种券均未写此项。[投掷与放置](../../fighter-brawler.md#双重投掷的频道和同伴校验)依次为 OBJ 编号、等级、准备时长、出手时长、速度来源和速度百分数。58B605 读取第五项，零为扣除武器的攻速，一为施放速度。原表 46 个手抛和 5 个放置均用零。副职业制作允许末尾标志 1、2，必须在 EXJ 中登记。[legacy] 依次为默认物品和若干物品、权重对。[upgradable legacy] 为默认物品、数量和若干物品、权重、数量三元组。[吃点心](../../creature-snack.md)读取 7323、7324 的同一结构，88F8E7 按小于或等于累计权重选择。7575、2600011 读取成功界限、资源类别、恢复百分数、损失百分数、恢复毫秒，见[消耗品使用](../../consumable-uses.md)。[disguise] 的两个整数依次为目标编号、持续秒数。[feed] 的三个整数依次为技能蓄积时间修正的持续秒数、时间变化百分比、饱食度回复点数。本版 24 为 300、−20、30。 |
| [inventory limit] | 15 | 15 | stackable/emblem/multi/brightemblem2_multiinventory.stk:37 | 负重上限修正（克）。须经对应属性消费者生效，持有物品本身不增加上限。 |
| [item group name] | 328 | 328 | stackable/plant_lamihwaleaf.stk:29 | 物品组名字符串，保留脚本原值，不参与分栏。 |
| [jump power] | 17 | 17 | stackable/emblem/blue/brightemblem2_bluejumppower.stk:34 | 在 [enchant] 段中沿共用属性入口处理跳跃力。 |
| [lift up] | 1 | 1 | sample/stackablesample-monster_card.stk:113 | 词法识别；语义待验证 |
| [light attack] | 4 | 4 | stackable/monstercard/mcard_spiderboss.stk:46 | 在 [enchant] 段中增加光属性强化。 |
| [light resistance] | 2 | 2 | stackable/monstercard/mcard_mirkius.stk:44 | 在 [enchant] 段中增加光属性抗性。 |
| [lightning resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:66 | 词法识别；语义待验证 |
| [linking quest index] | 1 | 1 | stackable/book_ancientst.stk:33 | 词法识别；语义待验证 |
| [magical absolute damage] | 1 | 1 | sample/stackablesample-monster_card.stk:50 | 词法识别；语义待验证 |
| [magical absolute defense] | 1 | 1 | sample/stackablesample-monster_card.stk:52 | 词法识别；语义待验证 |
| [magical attack] | 164 | 164 | stackable/emblem/platinum/emblem_platinumftskill1.stk:35 | 在 [enchant] 段中沿共用属性入口处理智力。 |
| [magical critical hit] | 23 | 23 | stackable/emblem/green/splemblem_greenmagicalcri.stk:29 | 在 [enchant] 段中沿共用属性入口处理魔法暴击率。 |
| [magical damage reduce] | 1 | 1 | sample/stackablesample-monster_card.stk:51 | 词法识别；语义待验证 |
| [magical defense] | 133 | 133 | stackable/emblem/platinum/emblem_platinumftskill1.stk:37 | 在 [enchant] 段中沿共用属性入口处理精神。 |
| [medal] | 6 | 6 | stackable/food_orstraw.stk:33 | 词法识别；语义待验证 |
| [minimum level] | 3845 | 3845 | stackable/event/goldcard/sharpeye_kiri_real.stk:16 | 最低使用等级，不限制背包持有。4C760D 的使用资格检查对 [recipe] 跳过等级限制。 |
| [monster damage rate] | 1 | 1 | sample/stackablesample-monster_card.stk:119 | 词法识别；语义待验证 |
| [monster summons] | 27 | 27 | stackable/event/common/capsule_limitserimalion.stk:38 | MOB 编号、等级下限、等级上限、持续毫秒及第五个整数。两端均为 -1 时跟随使用者等级。第五列用途未证实。 |
| [move speed] | 40 | 40 | stackable/emblem/multi/splendidemblem_dualcastspeedmovespeed.stk:32 | 在 [enchant] 段中沿共用属性入口处理移动速度。 |
| [move wav] | 4028 | 4028 | stackable/event/goldcard/sharpeye_kiri_real.stk:28 | 换格成功时查询的音效名。按原音效表查找。 |
| [mp recovery] | 68 | 68 | stackable/plant_lamihwaleaf.stk:39 | MP 恢复。加法给定总量，百分比在使用时取 MP 上限乘比例并截断。后两项为持续毫秒和目标。与 HP 分开计时。 |
| [my status] | 9 | 9 | stackable/food_shellfish.stk:51 | 使用者自身的异常名、触发概率、持续毫秒、等级及状态参数。47F55F 取余 100，严格小于概率时由 47F687 请求。自身指定解除分支提前返回。 |
| [name2] | 3504 | 3504 | stackable/event/goldcard/sharpeye_kiri_real.stk:3 | 物品副名，存在有效文本时排在主名下方。 |
| [name] | 4068 | 4068 | stackable/event/goldcard/sharpeye_kiri_real.stk:1 | 物品名。直接文本或语言表引用，按注册编号分别保存。 |
| [need material] | 48 | 48 | stackable/event/girls/box_heartfulsh.stk:30 | 兑换所需物品编号及数量。保留原值，不能据此追加 [consume item] 的使用扣料。 |
| [npc gift disallowance] | 683 | 683 | stackable/10148001/10148559.stk:26 | 词法识别；语义待验证 |
| [packagable] | 1 | 1 | sample/stackablesample.stk:3 | 词法识别；语义待验证 |
| [package data] | 590 | 590 | stackable/10148001/10148559.stk:12 | [cera package] 内按物品编号、数量成对声明奖励，子礼包递归展开。见[商城结算](../../cash-shop.md)。 |
| [party cooltime] | 1 | 1 | sample/stackablesample.stk:39 | 允许同队其他成员的已成立使用结果启动本机冷却。本版本仅样例声明。 |
| [physical absolute damage] | 1 | 1 | sample/stackablesample-monster_card.stk:47 | 词法识别；语义待验证 |
| [physical absolute defense] | 1 | 1 | sample/stackablesample-monster_card.stk:49 | 词法识别；语义待验证 |
| [physical attack] | 164 | 164 | stackable/emblem/platinum/emblem_platinumftskill1.stk:31 | 在 [enchant] 段中沿共用属性入口处理力量。 |
| [physical critical hit] | 23 | 23 | stackable/emblem/green/brightemblem_greenphysicalcri2.stk:38 | 在 [enchant] 段中沿共用属性入口处理物理暴击率。 |
| [physical damage reduce] | 1 | 1 | sample/stackablesample-monster_card.stk:48 | 词法识别；语义待验证 |
| [physical defense] | 133 | 133 | stackable/emblem/platinum/emblem_platinumftskill1.stk:33 | 在 [enchant] 段中沿共用属性入口处理体力。 |
| [piercing resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:76 | 词法识别；语义待验证 |
| [poison resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:62 | 词法识别；语义待验证 |
| [price] | 1795 | 1795 | stackable/recipe/nrcp_tra_rudechantre.stk:27 | 物品单价，未声明有效 [value] 时作为回收价计算的基数。 |
| [probability] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:48 | 白金徽章触发概率，由控制端按百分数抽取。 |
| [push aside] | 1 | 1 | sample/stackablesample-monster_card.stk:112 | 词法识别；语义待验证 |
| [rarity] | 3931 | 3931 | stackable/event/goldcard/sharpeye_kiri_real.stk:11 | 物品稀有度，参与名称颜色选择。 |
| [restore] | 2 | 2 | stackable/emblem/platinum/emblem_platinumcast2.stk:52 | 白金徽章的 HP 或 MP、单位、总量和持续毫秒数，按累计差值恢复。 |
| [rigidity] | 4 | 4 | stackable/monstercard/mcard_headlessknight.stk:46 | 在 [enchant] 段中增加僵直度。 |
| [room list move speed rate] | 3 | 3 | stackable/emblem/platinum/emblem_platinumadventurer.stk:46 | 词法识别；语义待验证 |
| [shared effect] | 2 | 2 | stackable/event/childrenday/firecracker_fivecolored.stk:34 | 词法识别；语义待验证 |
| [skill data up] | 1 | 1 | sample/stackablesample-monster_card.stk:102 | 词法识别；语义待验证 |
| [skill levelup] | 109 | 109 | stackable/emblem/platinum/emblem_platinumftskill1.stk:39 | 附魔段按职业和技能编号增加运行等级。 |
| [sleep resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:68 | 词法识别；语义待验证 |
| [slow resistance] | 2 | 2 | sample/stackablesample-monster_card.stk:60 | 在 [enchant] 段中沿共用属性入口处理减速抗性。 |
| [special avatar] | 64 | 19 | stackable/cash/wildavatar_cat.stk:111 | [booster info] 内为特殊装扮组（类型 1）。每行数量后另读一个 16 位值和一个 8 位值。 |
| [stack limit] | 931 | 931 | stackable/event/goldcard/sharpeye_kiri_real.stk:18 | 显式声明时限制同编号物品的随身总数和单格数量。缺省仅限单格 1000000。单格达到上限时切换数量数字组。 |
| [stackable type] | 4068 | 4068 | stackable/event/goldcard/sharpeye_kiri_real.stk:23 | 原类型字符串和独立整数参数。材料为 1，副职业材料为 2，任务物品为 8。[booster] 为 15，[booster random] 为 16，均进入背包开包分支。[etc] 为 11，[cera booster] 为 14。参数不参与分栏，也不表示 SP 或属性增量。见[材料和任务物品](../../materials.md)。47D840、58A490 将 [legacy] 和 [upgradable legacy] 分别交给窗口 51 和 106。[stackable legacy] 未进入这两个分支。[disguise] 为 21，工厂创建 CNDisguiseStackable，限城镇使用。见[城镇变身](../../disguise.md)。[creature] 为 9，[feed] 为 10，均存入空间 7 的 189～237 槽。25 走改名，26 按试用位走[宠物权限书](../../creature-permanent.md)。 |
| [stackable] | 84 | 32 | stackable/emblem/booster/emblem_boosteryellow3.stk:26 | [booster info] 内为可堆叠物品组（类型 5）。按组内各行权重累加，发放方式还需核对奖励编号。 |
| [stat change duration] | 114 | 114 | stackable/event/goldcard/sharpeye_kiri_real.stk:38 | 持续毫秒及目标，myself 为使用者，party 为同队角色。经验加成也取此处时长。 |
| [stat change] | 97 | 97 | stackable/event/goldcard/sharpeye_kiri_real.stk:30 | 按连续三列读取运算符、整数、属性名。加号为定值，其他符号走比例标志。先查能力表，再查异常抗性表。 |
| [stat] | 4 | 4 | stackable/emblem/platinum/emblem_platinumcast1.stk:50 | 白金徽章的临时属性、运算符和数值，不加入常驻属性。 |
| [stone resistance] | 2 | 2 | stackable/monstercard/mcard_stonemaster.stk:44 | 在 [enchant] 段中沿共用属性入口处理石化抗性。 |
| [string data] | 1200 | 1200 | stackable/recipe/nrcp_tra_rudechantre.stk:48 | 怪物卡片首项为图像资料，后接装备类型及标志。配方首项的 [enchant] 字符串表示附魔类。[disguise] 的首项为 npc 或 monster，分别查 npc.lst 或 monster.lst。 |
| [stuck resistance] | 32 | 32 | stackable/emblem/green/brightemblem2_greendodging2.stk:34 | 在 [enchant] 段中沿共用属性入口处理回避率。 |
| [stuck] | 36 | 36 | stackable/emblem/multi/splendidemblem_dualatkspeedhitrate.stk:34 | 在 [enchant] 段中沿共用属性入口处理攻击信息的命中修正。 |
| [stun resistance] | 1 | 1 | sample/stackablesample-monster_card.stk:63 | 词法识别；语义待验证 |
| [sub type] | 254 | 254 | stackable/professional/puppet/volcairo_burninghand.stk:31 | 副职业材料的怪物卡片子类型为 1。 |
| [suitable job] | 446 | 446 | stackable/10148001/10148559.stk:23 | 词法识别；语义待验证 |
| [summon apc] | 32 | 32 | stackable/professional/puppet/volcairo_burninghand.stk:39 | 连续五个整数至 +1E0 至 +1F0，依次为 APC 编号、等级下限、等级上限、持续毫秒和未证实用途的第五列。两端均为 -1 时跟随使用者。 |
| [summon npc] | 1 | 1 | stackable/professional/puppet/delilah.stk:39 | 由 NPC.LST 解析的场地 NPC 编号，控制端通过同伴消息 39h 创建。 |
| [target] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:44 | 白金徽章效果的目标选择。 |
| [then] | 6 | 6 | stackable/emblem/platinum/emblem_platinumcast1.stk:43 | 附魔段中条件成立后的效果序列。 |
| [usable job] | 4068 | 4068 | stackable/event/goldcard/sharpeye_kiri_real.stk:13 | 可用职业列表。[all] 开启六个职业标记，其余按职业登记名开启。角色职业不符时，物品图标叠加红色遮罩。 |
| [usable period] | 86 | 86 | stackable/emblem/green/brightemblem_greenmpmax2.stk:35 | 使用期限天数。经验药和[疲劳恢复剂](../../fatigue-potions.md)自获得时刻起算，并受实例和模板的绝对截止时间约束。 |
| [use item emoticon index] | 2 | 2 | stackable/event/girls/girls_footstep.stk:37 | 使用道具的表情索引。8D9DCF 读入，4815F6 写入物品实例，显示与联机处理待核。 |
| [use wav] | 19 | 19 | stackable/stone_int.stk:35 | 使用时播放的声音标签。城镇提交命令 32 前，经验书、SP 书、属性石分别播放 EXPERIENCE_UP_ITEM、SP_UP_ITEM、ABILITY_UP_ITEM。 |
| [value] | 88 | 88 | stackable/recipe/nrcp_crystallization_distoredmagicalpower.stk:27 | 单件价值，声明为 -1 时回退到 [price]，零值保留。 |
| [water attack] | 4 | 4 | stackable/monstercard/mcard_queenrosi.stk:46 | 在 [enchant] 段中增加冰属性强化。 |
| [water resistance] | 2 | 2 | sample/stackablesample-monster_card.stk:55 | 在 [enchant] 段中增加冰属性抗性。 |
| [weight] | 1945 | 1945 | stackable/recipe/nrcp_tra_rudechantre.stk:11 | 单件重量（克）。主背包与宠物栏的实际堆叠数量乘以该值计入负重。 |
| [쿨타입 그룹] | 1 | 1 | sample/stackablesample.stk:38 | 词法识别；语义待验证 |
