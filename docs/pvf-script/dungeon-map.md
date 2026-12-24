# 地下城 MAP

`Map::parse` 读城镇和地下城共用的 [MAP 场景字段](town-map-tile.md)，将下面的记录存入 `Map.dungeon`。依据 Citris-60 的 `0x8EE0E0…0x8EFCA0`、`0x8EDBA0` 和本地 PVF 声明。[原始范围摘要](../resources/evidence/dungeon-exe.json) 与[进图流程](../resources/dungeon-entry.md)可以交叉复查。字符串均指反引号内的值。以下列为列表的段均读取同名闭合标签。

## 地图和通道

| 标签 | 读取顺序 |
| --- | --- |
| `[dungeon]` | 地下城编号列表，见 `0x8EE3D9`。同目录不代表同一地下城 |
| `[type]` | 类型字符串，保存在 `Map.kind`。地下城存在 `[normal]`、`[boss]`、`[dummy]` 等，见 `0x8EE439` |
| `[greed]` | 字符串，按 [DGN 字形表](dgn.md) 解成二元组，见 `0x8EE4B1`。按 `sample/mapsample.map` 的说明分别保留形状和入口。字符数必须为偶数 |
| `[elemental property]` | 一个字符串 |
| `[pathgate pos]` | 左、右、上、下四对坐标，`0x8EEA76` 写入 `+0x110` 起的区域 |
| `[dungeon start area]` | X、Y、宽、高，`0x8EEAC5` 写入 `+0x130` 起的区域。只提供矩形，未生成随机落点 |
| `[map loading image path]` | 路径字符串，见 `0x8EF723` |

`[background animation]` 的层内位置由 `0x8EE833` 与 `[below]` 比较。其余值进入上层分支，登记文件中同时存在 `[upper]` 和 `upper` 的拼写。

## 怪物、AI 角色和被动对象

| 标签 | 读取顺序 |
| --- | --- |
| `[monster]`、`[monster condition]` | 两份独立列表，记录共用 `0x8EF853`。先读八个整数，依次为编号、自动等级、等级、X、Y、Z、随机掉落、指定掉落。再读复制类型字符串 `[fixed]`、`[half]` 或 `[ratio]`，最后读怪物类型。保留原始 Z，建房时按 [CNAIMonster 入场规则](mob.md#地图怪物入场)解释标记。 |
| `[monster team]` | 每个普通摆放行的阵营，参考服将阵营 100 纳入清房检查。附加条件行按原摆放序号加载，见[副本战斗](../resources/dungeon-battle.md) |
| `[monster specific AI]` | 字符串开头的列表，`[normal]` 不带值，`[zone defence]` 跟一对坐标，`[roaming]` 跟计数和相应数量的坐标对，见 `0x8EED27` |
| `[champion]` | 一个整数，与 DGN 同名标签的四个整数分别处理 |
| `[special passive object]` | 对象列表。每个对象含编号、X、Y、Z、内容计数和相应数量的内容，见 `0x8EEE72` |
| `[monster spawn pos]` | 计数和相应数量的 X、Y、概率，见 `0x8EF08C` |
| `[ai character]` | 角色列表。每项含编号、X、Y、Z、队伍字符串、怪物类型以及两个整数，见 `0x8EF41B` |
| `[apc random point]` | 一个整数 |
| `[event monster position]` | 三整数一组的列表，见 `0x8EF677` |
| `[item]` | 未登记样例仅有空段。当前版本未找到独立的非空 MAP 物品段读取分支，非空时报告错误 |

怪物类型由 `0x8EF532`、`0x8EF9A7` 读取。`[normal]` 和 `[boss]` 只含类型字符串，`[champion]` 和 `[super champion]` 还需计数和相应数量的属性字符串，计数可以为零。属性原值保留。8EB5F0 以 E97DD0 和 FED0D0 匹配属性，未识别的值不加入编号表。精英按表内顺序筛选，空表使用房间随机序列。见[头顶姓名和精英属性](../resources/monster-health.md#精英属性)和[28 项战斗处理](champion-combat.md)。旧样例反引号错误导致[词法清单](generated/types/map.md)将部分属性值识别成独立标签。

特殊被动对象的内容按字符串分派。`[monster]`、`[item]`、`[trap]`、`[quest]` 各跟五个整数。`[hellparty]` 逐组三个整数读至带反引号的 `[/hellparty]`，见 `0x8EDBA0`。这些字符串与外层标签分开处理。

## 特殊模式

| 标签 | 读取顺序 |
| --- | --- |
| `[chaos zone]` | `0x8EF113` 起读取四个整数、队伍字符串、两组各带计数的五整数记录和末尾一个整数，重复至下一个标签。当前归档中缺少可供核验的非空实例 |
| `[chaos phase time]`、`[chaos phase max]`、`[chaos phase fp]`、`[chaos gate bonus fp]` | 各一个整数 |
| `[auto revive interval]`、`[chaos gate index]`、`[chaos final gate index]` | 各一个整数 |

## 核对

运行 `target/debug/pvf-tool map dnf-client/Script.pvf map/lorien/s2.map` 查看起始房间。`map/map.lst` 登记 1,355 个编号，其中 1,354 个 MAP 文件全部可读。编号 50000 的值为非文件文本，扫描结果单列于 `non_files`。

归档 1,908 份 MAP 中有 1,890 份解析通过。以下 18 份未登记文件保留诊断。

- 14 份使用当前语言表之外的图形字符。
- `map/amon/hell_amonhigh.map` 和 `map/amon/hell_amonlow.map` 在内容数量为零的特殊对象后仍写入地狱派对内容。
- `map/mapsample.map` 含样例选择词 `or`，`sample/mapsample.map` 有反引号词法错误。

登记检验只覆盖声明解析。[普通地下城场景检查](../resources/dungeon-maps.md)另外验证迷宫、首图和相邻通道。洛兰另有逐图核对 TIL、场景 ANI、怪物声明和通道的自动化测试。
