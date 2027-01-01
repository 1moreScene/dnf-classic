# .dat 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：4；解密后总字节数：3281497；带词法诊断文件：0。

本表记录归档原始标签和已验证的解析范围。赠礼和投币对应的协议与验证见[场地 NPC](../../npc.md)。

内容分类 `text_lexed`：4 个文件。示例：

- equipment/oldequipmentstatinfolist.dat
- `etc/iteminfo.dat` 为无标签的[拍卖行目录](../../../resources/auction-server.md)。8E9EA0 每行依次读物品编号、稀有度、六个职业标志、等级、两段反引号名称、分类编号。17917 行共 215004 个字段。
- skill/rdarkeyindex.dat

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/favorable npc list] | 1 | 1 | npc/common.dat:50 | 结束可赠礼 NPC 列表。 |
| [/npc favor exp] | 1 | 1 | npc/common.dat:10 | 结束好感度等级表。 |
| [favor system begin level] | 1 | 1 | npc/common.dat:53 | 开放赠礼的最低角色等级。 |
| [favor system begin quest] | 1 | 1 | npc/common.dat:51 | 赠礼前置任务编号，零表示无前置任务。 |
| [favorable npc list] | 1 | 1 | npc/common.dat:11 | 参与赠礼和心情同步的 NPC 编号列表。 |
| [max favor level npc] | 1 | 1 | npc/common.dat:55 | 同一角色可同时超过第三级上界的 NPC 数量上限。 |
| [npc favor exp] | 1 | 1 | npc/common.dat:1 | 好感度等级和本级上界成对出现，等于上界仍属于当前等级。 |
