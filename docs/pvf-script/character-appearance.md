# 角色外观与角色页面脚本

运行时从完整 `Script.pvf` 读取正文，复用容器校验和公共词法层，不保存提取条目目录。固定 EXE 地址、哈希、调用链与消费者见[角色页面证据](../resources/character-pages.md)。

## LAY

`LayerDocument` 对当前 PVF 的全部六个 `.lay` 文件完整解析；标签忽略 ASCII 大小写，路径保留正文。未知标签、重复声明、缺失动作参数、未闭合动作列表、多余参数均明确失败。来源列表中的空字符串占位保留，不当成缺失参数。

| 标签 | 参数 |
| --- | --- |
| `[LAYER]` | 一个有符号整数，文件内唯一 |
| `[waiting motion]`、`[move motion]`、`[sit motion]` | 一个反引号动作路径 |
| `[damage motion 1]`、`[damage motion 2]`、`[down motion]`、`[overturn motion]` | 一个反引号动作路径 |
| `[jump motion]`、`[jumpattack motion]`、`[rest motion]` | 一个反引号动作路径 |
| `[throw motion 1-1]`、`[throw motion 1-2]`、`[throw motion 2-1]`、`[throw motion 2-2]` | 一个反引号动作路径 |
| `[throw motion 3-1]`、`[throw motion 3-2]`、`[throw motion 4-1]`、`[throw motion 4-2]` | 一个反引号动作路径 |
| `[dash motion]`、`[dashattack motion]`、`[getitem motion]`、`[buff motion]`、`[back motion]` | 一个反引号动作路径 |
| `[attack motion]`、`[etc motion]` | 一个或多个反引号动作路径，分别以 `[/attack motion]`、`[/etc motion]` 结束 |

路径中 `%s` 由当前装备 `[layer variation]` 的层目录代入，并相对装备条目目录解析。全部动作声明被保留，选角页面只播放 `[rest motion]`。列表动作需要调用方指定动作索引；单动作消费者拒绝把列表隐式当成首项。

```text
cargo run -p dnf-tools --bin pvf-tool -- lay dnf-client/Script.pvf equipment/character/swordman.lay
```

## EQU、CHR 与编号清单

`EquipmentAppearance` 保留旧的外观投影接口和武器分职业读取。装扮已改用 [Equipment 注册表和装扮全文解析器](equipment.md)，包括透明装扮、无层声明、隐藏层及独立展开作用域。下表仅描述旧投影。

| 字段 | 当前语义 |
| --- | --- |
| EQU `[variation]` | 两个无符号变化参数，文件内唯一 |
| EQU `[layer variation]` | 有符号绘制优先级、反引号层目录、`<include>`、反引号 LAY 路径；允许重复层 |
| CHR `[rest motion]` | 由[完整 CHR 声明解析器](chr.md)读取，相对角色条目目录定位选角主体休息动作 ANI |
| `character/character.lst`、`equipment/equipment.lst`、`string.lst` | 完整的整数编号及反引号路径配对，拒绝缺失或重复编号 |

ANI 图像路径按顺序代入变化参数，支持来源使用的 `%d`、`%02d`、`%04d`，最多两个参数；未知格式明确失败。主体优先级 0，附加层按有符号优先级排序；如果装备层优先级为 0，则使用 LAY 的 `[LAYER]`。附加动画复制主体对应帧的时长，独立拥有播放状态和生命周期。此前验证基线是默认鬼剑士选角 Rest 九层。当前角色动作由选角、城镇和个人信息等共用，装扮资源范围及缺口见[装备与装扮](equipment.md)。该 PVF 的九层均为四帧、每帧 600ms，时长由 ANI 正文决定。CHR 解析 `0x907CCA`、预览装入 `0x4B3CA0` 和虚表 getter `0x408FF0` 将 `[rest motion]` 连到实际选角绘制；装备 LAY 的相同标签由 `0x8DCB34` 读取，证据与版本哈希见角色页面记录。

```text
cargo run -p dnf-tools --bin pvf-tool -- equipment-appearance dnf-client/Script.pvf equipment/character/swordman/avatar/hair/ahair_default.equ
```

## 职业介绍与命名限制 ETC

`etc/jobexplanation.etc` 完整读取重复的 `[job info]` 区块：职业编号、`<字符串表编号::键名>`、`[/job info]`。当前页面验证 `string.lst` 中表号指向 `etc/etc.kor.str`，再从本机原客户端中文 `Strings/etc.txt` 读取相同键，不把中文描述写入代码。

`etc/invalidname.etc` 和 `etc/slangname.etc` 的全部闭合列表标签如下：

| 标签 | 参数 |
| --- | --- |
| `[one byte range]`、`[two byte range]` | 起止码值成对的整数列表，拒绝反向区间 |
| `[one byte]`、`[two byte]` | 单个禁用码值的整数列表 |
| `[SLANG]` | 反引号词条列表 |
| `[one byte skip char]`、`[two byte skip char]` | 词条匹配前删除的字符码值列表 |

各标签以同名 `[/...]` 结束；未知、重复、未闭合和不完整参数明确失败。一字节值限定 0..255，双字节值按高字节在前组合。客户端与服务端共用解析与检查，当前中文线协议使用 GBK；词条同时匹配原始姓名及移除跳过字符后的姓名。原生匹配器大小写和区域行为仍未动态验证，当前使用区分大小写的字面子串检查。

Python 验证见 `tests/test_character_scripts.py` 和 `tests/test_characters.py`，涵盖全部六个 LAY、默认六件 EQU、异常脚本失败、真实姓名校验及角色流程。CHR 全部现行标签的声明解析、索引和数值保存另见 [CHR 角色档案](chr.md)；完整 EQU 其他标签与其他 ETC 文件仍需各自调研和实现。
