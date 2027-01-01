# .tlk 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2；解密后总字节数：4523；带词法诊断文件：0。

两份 TLK 共六段对话，由 `dnf_pvf::town::dungeon::Talk::parse` 读取。战场四段的触发与绘制见 [战场脚本](../../warroom-pvf.md)。混沌两段只验证了脚本读取。

内容分类 `text_lexed`：2 个文件。示例：

- dungeon/chaos/chaos_battletalk.tlk
- dungeon/warroom/warroombattletalk.tlk

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/commands] | 6 | 2 | dungeon/chaos/chaos_battletalk.tlk:47 | 关闭本段命令，六段均以 `[talk end]` 命令结束。 |
| [commands] | 6 | 2 | dungeon/chaos/chaos_battletalk.tlk:3 | A58185 起逐条读取命令编号、反引号内的命令名和对应参数。文件顺序是执行及绘图顺序。 |
| [talk name] | 6 | 2 | dungeon/chaos/chaos_battletalk.tlk:1 | A580D9 后读一个反引号字符串，A57640 按该名称选择对话并重置计时。 |

命令名和图片选项位于反引号内。下表顺序来自 60 版 `A581F0` 使用的 `1063010` 指针表。编号指 TLK 各行首列的有符号短整数。

| 命令 | 参数和作用 |
| --- | --- |
| `[talk start]`、`[talk end]` | 无参数。开始命令直接推进，结束命令关闭显示并停止计时。现有 TLK 只用后者。 |
| `[wait]` | 一个整数，等待毫秒数。等待时仍绘制先前启用的图片。 |
| `[left face appear]`、`[left face disappear]`、`[right face appear]`、`[right face disappear]` | 依次为帧号、IMG 路径和选项。以当前图片尺寸贴底，左右头像从相应画面边缘进出。现有脚本只有左侧。 |
| `[bg appear]`、`[bg disappear]` | 参数同头像，背景在固定位置淡入或淡出。头像和背景均持续 300 毫秒。空选项等到动作结束才推进，`[pass next command]` 当即推进。 |
| `[message show]` | 现有脚本均为 `[img]`、行号 0 或 1、帧号、IMG 路径。启用后当即推进。 |
| `[command disable]`、`[command enable]` | 一个命令编号。A57590 切换同编号命令的启用标志。现有 TLK 仅用停用命令关闭此前图层。 |
