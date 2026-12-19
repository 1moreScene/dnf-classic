# .lst 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：50；解密后总字节数：2455102；带词法诊断文件：0。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `empty`：1 个文件。示例：

- equipment/character/gunner/at_avatar/belt/전직의서 eqip/stackable/stackable.lst

内容分类 `text_lexed`：49 个文件。示例：

- worldmap/worldmap.jpn.lst
- creature/script/creature.lst
- skill/gunnerskill.lst

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/epic_index] | 106 | 1 | quest/epicquest.lst:17 | 结束本章任务编号列表。 |
| [/episode] | 106 | 1 | quest/epicquest.lst:20 | 结束当前章节。 |
| [complete_text] | 106 | 1 | quest/epicquest.lst:18 | 整章任务完成后，事件页打开的章节故事文本。 |
| [epic_index] | 106 | 1 | quest/epicquest.lst:6 | 按手册顺序排列的任务编号。章节进度从第一项起计数。 |
| [episode] | 106 | 1 | quest/epicquest.lst:1 | 新章节，后接等级下限和上限。上限为零时标题仅显示下限。 |
| [episode_name] | 106 | 1 | quest/epicquest.lst:4 | 章节标题文本，保留语言表引用。 |
