# .npc 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：76；解密后总字节数：291624；带词法诊断文件：0。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `text_lexed`：76 个文件。示例：

- npc/mintai.npc
- npc/gale.npc
- npc/birken.npc

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/1st favor dialog] | 38 | 38 | npc/mintai.npc:274 | 词法识别；语义待验证 |
| [/balloon message] | 1 | 1 | npc/bqm.npc:27 | 词法识别；语义待验证 |
| [/change] | 38 | 38 | npc/mintai.npc:299 | 词法识别；语义待验证 |
| [/dialog] | 191 | 45 | npc/mintai.npc:37 | 词法识别；语义待验证 |
| [/favor] | 1368 | 38 | npc/mintai.npc:393 | 词法识别；语义待验证 |
| [/favor_dialog] | 1368 | 38 | npc/mintai.npc:61 | 词法识别；语义待验证 |
| [/favor_dialog_exception] | 76 | 38 | npc/mintai.npc:278 | 词法识别；语义待验证 |
| [/favorable relationship] | 38 | 38 | npc/mintai.npc:784 | 词法识别；语义待验证 |
| [/gift item] | 38 | 38 | npc/mintai.npc:378 | 词法识别；语义待验证 |
| [/int data] | 7 | 7 | npc/eventmessageboard.npc:21 | 词法识别；语义待验证 |
| [/item info] | 152 | 38 | npc/mintai.npc:437 | 词法识别；语义待验证 |
| [/key item] | 38 | 38 | npc/mintai.npc:303 | 词法识别；语义待验证 |
| [/mood] | 494 | 38 | npc/mintai.npc:304 | 词法识别；语义待验证 |
| [/prefer item group] | 38 | 38 | npc/mintai.npc:349 | 词法识别；语义待验证 |
| [/prefer item] | 38 | 38 | npc/mintai.npc:311 | 词法识别；语义待验证 |
| [/reward item] | 38 | 38 | npc/mintai.npc:783 | 词法识别；语义待验证 |
| [/role] | 70 | 70 | npc/mintai.npc:20 | 词法识别；语义待验证 |
| [/skill] | 25 | 12 | npc/birken.npc:33 | 词法识别；语义待验证 |
| [/speech] | 10 | 7 | npc/kiri.npc:224 | 词法识别；语义待验证 |
| [/string data] | 7 | 7 | npc/eventmessageboard.npc:17 | 词法识别；语义待验证 |
| [/unprefer item group] | 38 | 38 | npc/mintai.npc:377 | 词法识别；语义待验证 |
| [/unprefer item] | 38 | 38 | npc/mintai.npc:351 | 词法识别；语义待验证 |
| [1st favor dialog] | 38 | 38 | npc/mintai.npc:272 | 词法识别；语义待验证 |
| [balloon message] | 1 | 1 | npc/bqm.npc:24 | 词法识别；语义待验证 |
| [big face] | 54 | 54 | npc/mintai.npc:4 | 词法识别；语义待验证 |
| [change] | 38 | 38 | npc/mintai.npc:292 | 词法识别；语义待验证 |
| [chaos team] | 3 | 3 | npc/john.npc:21 | 词法识别；语义待验证 |
| [default favor] | 38 | 38 | npc/mintai.npc:284 | 词法识别；语义待验证 |
| [dialog day not continuously] | 38 | 38 | npc/mintai.npc:288 | 词法识别；语义待验证 |
| [dialog] | 191 | 45 | npc/mintai.npc:29 | 词法识别；语义待验证 |
| [favor level] | 152 | 38 | npc/mintai.npc:381 | 词法识别；语义待验证 |
| [favor rate per mood] | 38 | 38 | npc/mintai.npc:306 | 词法识别；语义待验证 |
| [favor] | 1368 | 38 | npc/mintai.npc:385 | 词法识别；语义待验证 |
| [favor_dialog] | 1368 | 38 | npc/mintai.npc:56 | 词法识别；语义待验证 |
| [favor_dialog_exception] | 76 | 38 | npc/mintai.npc:275 | 词法识别；语义待验证 |
| [favorable relationship] | 38 | 38 | npc/mintai.npc:283 | 词法识别；语义待验证 |
| [field animation] | 76 | 76 | npc/mintai.npc:10 | NPC 场地动画，路径相对 NPC 脚本。由 8FA711 读取，场地对象按 ANI 原点绘制。 |
| [field name] | 65 | 65 | npc/mintai.npc:25 | 4A2FEF 读取场地名称。个人金库的该字段保存最高档 ANI 路径，显示名称取容量档位表。 |
| [field wav] | 67 | 67 | npc/mintai.npc:12 | 场地声音标签，8FA73A 读取至 +B8，独立于 [popup wav]。 |
| [gift item] | 38 | 38 | npc/mintai.npc:305 | 词法识别；语义待验证 |
| [int data] | 7 | 7 | npc/eventmessageboard.npc:18 | 词法识别；语义待验证 |
| [item info] | 152 | 38 | npc/mintai.npc:380 | 词法识别；语义待验证 |
| [key item] | 38 | 38 | npc/mintai.npc:300 | 词法识别；语义待验证 |
| [look around] | 51 | 51 | npc/mintai.npc:21 | 整数。个人金库从 MAP 指定方向显示，未验证其他角色的转向条件。 |
| [max gift per day] | 38 | 38 | npc/mintai.npc:286 | 词法识别；语义待验证 |
| [mood] | 494 | 38 | npc/mintai.npc:291 | 词法识别；语义待验证 |
| [name] | 66 | 66 | npc/mintai.npc:23 | NPC 名称引用。个人金库显示时由实际容量对应的名称覆盖。 |
| [popup face] | 53 | 53 | npc/mintai.npc:7 | 词法识别；语义待验证 |
| [popup wav] | 65 | 65 | npc/mintai.npc:14 | 词法识别；语义待验证 |
| [prefer item group] | 38 | 38 | npc/mintai.npc:312 | 词法识别；语义待验证 |
| [prefer item] | 38 | 38 | npc/mintai.npc:310 | 词法识别；语义待验证 |
| [quest speech] | 45 | 45 | npc/mintai.npc:27 | 词法识别；语义待验证 |
| [reward item] | 38 | 38 | npc/mintai.npc:379 | 词法识别；语义待验证 |
| [role] | 70 | 70 | npc/mintai.npc:17 | 角色声明段。8FA924 将 [item storage] 识别为个人金库，storage.npc 中随后的参数为 0。 |
| [skill] | 25 | 12 | npc/birken.npc:29 | 词法识别；语义待验证 |
| [small face] | 54 | 54 | npc/mintai.npc:1 | 词法识别；语义待验证 |
| [speech] | 10 | 7 | npc/kiri.npc:213 | 词法识别；语义待验证 |
| [string data] | 7 | 7 | npc/eventmessageboard.npc:13 | 词法识别；语义待验证 |
| [unprefer item group] | 38 | 38 | npc/mintai.npc:352 | 词法识别；语义待验证 |
| [unprefer item] | 38 | 38 | npc/mintai.npc:350 | 词法识别；语义待验证 |
