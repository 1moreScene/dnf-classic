# WDM 与地下城选择读取的 DGN 字段

依据本地 Citris-60 的 `Script.pvf` 和 `raw-exe/DNF.exe`。固定映像摘要、分派表和取证区间见[记录](../resources/evidence/town-area-exe.json)，渲染与验证范围见[城镇区域、门和地下城选择](../resources/town-areas.md)。

`0x44DF05` 读取 `worldmap/worldmap.lst`，`0x92179F` 所在读取链解释 WDM。`Town::area` 取得 `[dungeon gate]` 的参数，`WorldMap::load` 以首个编号查找原始脚本，保留主表顺序和重复记录。当前登记表共有 15 个脚本，覆盖下表全部标签。

| WDM 标签 | 参数和读取方式 |
| --- | --- |
| `[name]` | 一项原文或字符串表引用。当前脚本引用表 15 |
| `[map image]` | 反引号内的 IMG 路径和整数帧号 |
| `[dungeon]` | 每组两个整数，依次为地下城编号和任务编号。`-1` 表示该记录无任务条件，以 `[/dungeon]` 结束 |
| `[hell dungeon]` | 一个整数。保留未声明与显式值的差别 |
| `[hell quest]` | 整数任务编号列表，以 `[/hell quest]` 结束 |
| `[item condition]` | 每组两个整数，物品编号与数量，以 `[/item condition]` 结束 |

`WorldMap::parse` 对不成对记录、未知标签、闭合错误以及缺失名称、底图或地下城列表报错。当前有 58 组记录、57 个不同的地下城。`GranFloris2.wdm` 的地下城 9 有两条条件，任务分别是 116 和 4。原记录全部保留，可见列表按满足条件的先后顺序对编号去重。普通可见条件认可进行中或已完成的任务。深渊资格另查全队的已完成任务，详见[深渊选图](hellparty.md)。

## DGN 的选图字段

`dungeon/dungeon.lst` 按编号定位脚本。`Dungeon::parse` 从 [DungeonScript](dgn.md) 解析结果中取出下列字段。选图阶段只使用展示和准入信息，迷宫和房间由[进图流程](../resources/dungeon-entry.md)读取。

| 标签 | 正文及消费者 |
| --- | --- |
| `[name]`、`[explain]` | 原文或字符串引用，介绍使用 `Strings/dungeon.txt`。`0x8AB6C9` 读取说明，`0x495F4B` 复制到运行对象 `+0x80` |
| `[worldmap info]` | 两组整数坐标和反引号包围的 IMG 路径。`0x8AB7B2` 读取，`0xB22DF0` 和 `0xB22F50` 分别使用常态与选中矩形 |
| `[minimum required level]` | 一个整数，`0x495F6B` 写入运行对象 `+0xA4`，供选图入口判断 |
| `[basis level]` | 一个整数。`0x495F98` 处理运行对象 `+0xB8`，供推荐范围计算 |
| `[required item]` | 三个整数，编号、数量、消耗标记。无物品时省略提示。当前涉及的五个材料名从 `stackable/stackable.lst` 对应 STK 的 `[name]` 和表 13 获取，使用原词条 `0x835/0x836`。只显示条件 |
| `[recommended level]` | 两个整数。`0x8AB862` 读取，`0x495FFC` 和 `0x496002` 写入运行对象。下限为正时覆盖推荐范围 |
| `[death tower map indexes]` | 个数，随后每层为序号和地图编号。`0x8ACEDD` 读取，`0x496538` 构造楼层容器。非空时在显式推荐等级之前采用 1 至 60 |

`0x9F5E90` 从基础等级计算推荐范围。等级不超过 2 时下限取本级，3 至 4 时减 1，更高时减 2。上限为本级加 1。推荐范围和准入等级分别处理。

可运行 `target/debug/pvf-tool wdm dnf-client/Script.pvf worldmap/GranFloris1.wdm` 查看声明。
