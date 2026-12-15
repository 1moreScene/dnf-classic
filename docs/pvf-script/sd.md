# SD 脚本

本地 Citris-60 的 `Script.pvf` 含 13 个扩展名为 `.sd` 的条目。设置窗口读取 `data/ui/option_extend.sd`，该条目正文的 SHA-256 为 `330d789002c5ba627089cadd1d08b409439e5026f5bd07d19144933a17b4c785`。原客户端通过 `9292F0` 查询整数，`A1E5E0` 在创建控件时依次查询布局名称。

## 标签与数据

| 开始标签 | 结束标签 | 一条记录 |
| --- | --- | --- |
| `[int]` | `[/int]` | 反引号包围的名称，随后一个整数 |
| `[float]` | `[/float]` | 反引号包围的名称，随后一个有限单精度浮点数 |
| `[string]` | `[/string]` | 反引号包围的名称和反引号包围的字符串 |

名称可以包含空格和括号，例如 `window mode(full) x`。词法层负责原文本解码、注释和跨行空白。每段允许多对值，段落按文件次序读取。整数、浮点和字符串分别存放，保留名称大小写。相同类型内重名时项目保留最后一项，此处未与原程序构造重复键对照。段未闭合、未知段、缺值或类型错误会导致解析失败。

`dnf_pvf::sd::Document` 直接解析 `Archive::read` 的正文，读取坐标对时依次查找名称后的 ` x`、` y`。修改档案仍使用 `Archive::replace`，客户端不另存一份 SD。配置变更保存在账号和本地配置文件中，玩家操作不会写回 SD。

## 覆盖

- `data/ui/` 下的 `mouseregister.sd`、`newresult.sd`、`option.sd`、`option_screen.sd`、`option_extend.sd` 和 `jap replace/option.sd`。
- `data/skill/` 下的 `fighter.sd`、`priest.sd`、`mage.sd`、`gunner.sd` 和 `swordman.sd`。
- `data/extern.sd`、`data/test.sd`。

安装本地档案后执行 `cargo test -p dnf-pvf sd::tests` 核验上述文件及错误输入。各文件均能解析，只有设置页用到的字段在本次接入了新的运行时消费者。
