# .shp 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：43；解密后总字节数：22379；带词法诊断文件：0。

标签统计保留归档中的原拼写。脚本结构、实际消费者与待验证范围见[场地 NPC、物品店与装备修理](../../npc.md)。

内容分类 `text_lexed`：43 个文件。示例：

- itemshop/tokenshop.shp
- itemshop/emblem.shp
- itemshop/equipmentshop10.shp

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/sell item] | 43 | 43 | itemshop/tokenshop.shp:28 | 结束 [sell item] 段。 |
| [NPC] | 43 | 43 | itemshop/tokenshop.shp:1 | 店主的 npc.lst 编号。 |
| [message] | 43 | 43 | itemshop/tokenshop.shp:29 | 商店话语文本引用或字面值。 |
| [only buy] | 1 | 1 | sample/itemshopsample.shp:7 | 样例中 1 限制为仅能购买，0 允许买卖。 |
| [sell item] | 43 | 43 | itemshop/tokenshop.shp:5 | 按原顺序排列的商品编号，-1 占一个空格。 |
| [type] | 43 | 43 | itemshop/tokenshop.shp:3 | 商店类型。[weapon shop] 提供单件及全部修理，样例另列 [etc shop] 和 [disjoint shop]。 |
