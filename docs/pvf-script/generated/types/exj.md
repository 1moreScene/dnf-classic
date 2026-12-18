# .exj 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：4；解密后总字节数：7945；带词法诊断文件：0。

四个副职业共用 EXJ 读取入口。参见[公共技能](../../../resources/common-skills.md)与[附魔师](../../enchant.md)。

内容分类 `text_lexed`：4 个文件。示例：

- character/expertjob/alchemist.exj
- character/expertjob/doll_controller.exj
- character/expertjob/disjointer.exj

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/additional result] | 1 | 1 | character/expertjob/disjointer.exj:150 | 结束 [additional result] 段。 |
| [/big win result] | 1 | 1 | character/expertjob/disjointer.exj:176 | 结束 [big win result] 段。 |
| [/clear quests] | 4 | 4 | character/expertjob/alchemist.exj:4 | 结束 [clear quests] 段。 |
| [/compound rate] | 3 | 3 | character/expertjob/alchemist.exj:55 | 结束 [compound rate] 段。 |
| [/disjoint result] | 1 | 1 | character/expertjob/disjointer.exj:514 | 结束 [disjoint result] 段。 |
| [/endurance repair cost] | 1 | 1 | character/expertjob/disjointer.exj:65 | 结束 [endurance repair cost] 段。 |
| [/expertness exp] | 4 | 4 | character/expertjob/alchemist.exj:33 | 结束 [expertness exp] 段。 |
| [/giveup cost] | 4 | 4 | character/expertjob/alchemist.exj:10 | 结束 [giveup cost] 段。 |
| [/items] | 3 | 3 | character/expertjob/alchemist.exj:205 | 结束 [items] 段。 |
| [/potion info] | 1 | 1 | character/expertjob/alchemist.exj:215 | 结束 [potion info] 段。 |
| [/skill] | 4 | 4 | character/expertjob/alchemist.exj:209 | 结束 [skill] 段。 |
| [/upgrade cost] | 1 | 1 | character/expertjob/disjointer.exj:49 | 结束 [upgrade cost] 段。 |
| [additional const] | 1 | 1 | character/expertjob/disjointer.exj:75 | 分解追加产物的常数，按原整数保存。 |
| [additional result] | 1 | 1 | character/expertjob/disjointer.exj:80 | 追加产物表。每行是组号、物品编号和权重。 |
| [base const] | 1 | 1 | character/expertjob/disjointer.exj:73 | 分解基本产物的常数，按原整数保存。 |
| [big win result] | 1 | 1 | character/expertjob/disjointer.exj:151 | 大成功产物表。每行是组号、物品编号和权重。 |
| [clear quests] | 4 | 4 | character/expertjob/alchemist.exj:1 | 放弃本副职业时删除完成记录的任务编号序列。 |
| [compound rate] | 3 | 3 | character/expertjob/alchemist.exj:34 | 按配方等级减熟练等级查上界，第二列为成功率百分数。参考服制作成功后在后两列之间取经验增量。 |
| [disjoint result] | 1 | 1 | character/expertjob/disjointer.exj:177 | 按机器等级和装备稀有度读取基础产物编号、浮点系数、追加组、大成功组、大成功百分数和追加浮点系数。分解师商店结算仍待核对。 |
| [endurance initial value] | 1 | 1 | character/expertjob/disjointer.exj:71 | 初次成为分解师时的机器耐久。 |
| [endurance reduce] | 1 | 1 | character/expertjob/disjointer.exj:68 | 两个整数，保留分解机耐久扣减参数。 |
| [endurance repair cost] | 1 | 1 | character/expertjob/disjointer.exj:50 | 按机器等级顺序保存全修金币和耐久上限。修理按剩余耐久比例扣减费用。 |
| [expertness exp] | 4 | 4 | character/expertjob/alchemist.exj:11 | 每行是经验上界、整数和文本。取首个大于等于当前经验的上界，超过末档仍为最高级。 |
| [gain exp] | 1 | 1 | character/expertjob/disjointer.exj:77 | 分解获得经验的两个整数参数。 |
| [giveup cost] | 4 | 4 | character/expertjob/alchemist.exj:5 | 按已放弃次数从零开始查金币，次数保留到最后一档。 |
| [items] | 3 | 3 | character/expertjob/alchemist.exj:56 | 每行四个整数，依次保存序号、配方编号、对应物品编号和配方等级。制作类不参与装备附魔。 |
| [limit disjoint gold] | 1 | 1 | character/expertjob/disjointer.exj:66 | 分解商店价格上限。 |
| [potion info] | 1 | 1 | character/expertjob/alchemist.exj:210 | 炼金术师药剂表，每条为物品编号和整数参数。未确认第二列的消费方式。 |
| [skill] | 4 | 4 | character/expertjob/alchemist.exj:206 | 副职业技能编号和等级的二元组。 |
| [upgrade cost] | 1 | 1 | character/expertjob/disjointer.exj:34 | 目标机器等级和所需金币，等级不能超过熟练等级。 |
