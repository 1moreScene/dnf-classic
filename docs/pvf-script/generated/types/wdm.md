# .wdm 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：16；解密后总字节数：3185；带词法诊断文件：0。

选图入口的实际读取范围见 [WDM 与地下城选择](../../wdm.md)。下表包含归档中未登记的文件。

内容分类 `text_lexed`：16 个文件。示例：

- worldmap/underfoot2.wdm
- worldmap/behemoth.wdm
- worldmap/aganzo.wdm

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/dungeon] | 16 | 16 | worldmap/underfoot2.wdm:13 | 结束地下城与可见任务条件列表。 |
| [/hell quest] | 11 | 11 | worldmap/underfoot2.wdm:20 | 结束深渊资格任务列表。 |
| [/item condition] | 11 | 11 | worldmap/underfoot2.wdm:24 | 结束深渊门票列表。 |
| [dungeon] | 16 | 16 | worldmap/underfoot2.wdm:4 | 按地下城编号、任务编号成对读取。-1 不限制任务，同一地下城的条件任一满足即可显示。 |
| [hell dungeon] | 11 | 11 | worldmap/underfoot2.wdm:16 | 值为 1 时允许本区域核验深渊资格。具体入口还须有可用的封印房。 |
| [hell quest] | 11 | 11 | worldmap/underfoot2.wdm:18 | 全队各成员均须完成列表内所有任务。通知 27 下发核验结果。 |
| [item condition] | 11 | 11 | worldmap/underfoot2.wdm:21 | 深渊挑战按成员消耗的物品编号和数量。与地下城自身的入场材料共同校验。 |
| [map image] | 15 | 15 | worldmap/underfoot2.wdm:1 | 选图底图的 IMG 路径和帧号。 |
| [name] | 16 | 16 | worldmap/underfoot2.wdm:14 | 世界地图名称，支持原文和字符串表引用。 |
