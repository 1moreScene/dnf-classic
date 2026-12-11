# .sd 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：13；解密后总字节数：14006；带词法诊断文件：0。

以下仅记录实际出现的标签拼写、出现次数、涉及文件数和位置。参数格式与客户端行为尚待验证，不代表已实现该脚本类型的语义解析器。

内容分类 `empty`：1 个文件。示例：

- data/test.sd

内容分类 `text_lexed`：12 个文件。示例：

- data/skill/fighter.sd
- data/ui/mouseregister.sd
- data/skill/priest.sd

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/float] | 7 | 7 | data/skill/fighter.sd:30 | 词法识别；语义待验证 |
| [/int] | 12 | 12 | data/skill/fighter.sd:28 | 词法识别；语义待验证 |
| [/string] | 5 | 5 | data/skill/fighter.sd:32 | 词法识别；语义待验证 |
| [float] | 7 | 7 | data/skill/fighter.sd:29 | 词法识别；语义待验证 |
| [int] | 12 | 12 | data/skill/fighter.sd:1 | 词法识别；语义待验证 |
| [string] | 5 | 5 | data/skill/fighter.sd:31 | 词法识别；语义待验证 |
