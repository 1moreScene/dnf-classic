# DGN 地下城脚本

`dungeon/dungeon.lst` 把地下城编号映射到相对路径。`DungeonScript::load` 解析整份脚本，选图用的 `Dungeon::parse` 复用同一份声明。[WDM](wdm.md) 说明选图等级与文字消费者，[进图协议](../resources/dungeon-entry.md) 说明地图编号、通道对象与通知的关系。

基准为本地 Citris-60，原读取器位于 `0x8AB68C…0x8ADAC9`。文件摘要、地址和机器码区间见[取证记录](../resources/evidence/dungeon-exe.json)。下表中的字符串带反引号，文本也可以是字符串表引用。整数采用公共脚本整数转换，浮点保留单精度。标为列表、行或表的段以同名 `[/…]` 结束，明确标为计数的结构按个数读取。未知标签和不完整记录会报错。

## 基本声明

| 标签 | 读取顺序 |
| --- | --- |
| `[name]`、`[explain]` | 各一条文本 |
| `[entering title]`、`[minimap image]` | 各一个路径字符串 |
| `[cutscene image]` | 路径字符串、整数索引 |
| `[worldmap info]` | 两对坐标、IMG 路径，见 `0x8AB7B2` |
| `[minimum required level]`、`[basis level]` | 各一个整数，两项均需存在 |
| `[recommended level]` | 两个整数 |
| `[required item]` | 物品编号、数量、消耗标记 |
| `[experience increasing point]` | 一个浮点数 |
| `[champion]` | 四个整数，见 `0x8AB91E` |
| `[item]` | 每行两个整数，见 `0x8AB95A` |
| `[special passive object item]` | 每行两个整数、计数、对应数量的整数对，见 `0x8ABACF` |
| `[pathgate object]` | 十个对象编号。左右各按普通、首领、墙壁排列，上下各按普通、首领排列，见 `0x8ABBEF` |
| `[boss room entrance condition]` | 类型字符串和计数。`[hunt monster]` 每项三个整数，`[seeking]` 每项两个整数，见 `0x8ACC83` |
| `[event monster]`、`[event monster2]` | 每段先读两个整数，再循环读五整数行，见 `0x8AD0A8`、`0x8ACF69` |
| `[death tower map indexes]` | 计数、相应数量的楼层与地图编号对，随后校验闭合标签，见 `0x8ACEDD` |

## 迷宫

`0x8ABC8A` 每次遇到 `[maze info]` 新建一个迷宫，后续迷宫字段属于最近的一份。编号从零开始，迷宫本身没有闭合标签。当前登记脚本均声明迷宫或塔楼层。

| 标签 | 读取顺序 |
| --- | --- |
| `[maze info]` | 无参数，开始新迷宫 |
| `[size]` | 宽、高，见 `0x8ABF3D` |
| `[greed]` | 一个字符串，按行排列，忽略空格、回车、换行，见 `0x8ABF85` |
| `[map specification]`、`[boss map specification]` | 每段先读 X、Y，再读地图编号列表。两类分别保存，同类同坐标以后一次声明为准，见 `0x8AC0C1`、`0x8AC149` |
| `[start map]`、`[boss map]` | 起始房间与首领房间的坐标对列表，见 `0x8AC1CE`、`0x8AC245`。有 `[dummy appear count]` 时，频道从同一组首领候选中逐次抽取下一格，见[迷乱之村](hameln.md) |
| `[quest connection]` | 状态 `-1/0/1`、任务编号，仅状态 0 追加难度，见 `0x8ABD25` |
| `[clear condition]` | 子标签 `[destroy object]`、`[clear map]`、`[hunt monster]`、`[hunt apc]`、`[hunt boss]` 各跟两个整数，直到 `[/clear condition]`。物件的模板号与剩余数量见[堕落之殿](gbl.md) |
| `[escape hell]` | 一个整数 |
| `[seal door map index]`、`[seal door pos]` | 分别为地图编号和一对坐标，见 `0x8AC2F1`、`0x8AC31A` |

`etc/etcparameter.etc` 的 `[nation code]` 为 1。`0x44BD48`、`0x919694` 选择 `0x113EE20` 的表项，`0xCFA640` 以语言表 10000 至 10015 装载字形。此次 `dnf-client/native/ui-numbered-zh.str` 对应 A 至 P，按序转成 0 至 15。[MAP](dungeon-map.md) 共用此转换。

按 `y × width + x` 查询格子。脚本不允许坐标越界，保留 `Tutorial.dgn` 中 `3 × 2` 只声明 A 和首领 `(-1,-1)` 的情况。请求未声明的格子会报错，不补全空格。洛兰的字形为 `JE / LM / DG`。两种指定表按本次首领坐标分别读取，[普通地下城](../resources/dungeon-maps.md)记录了有歧义的声明和本项目候选规则。

## 特殊地下城参数

`[powerwar dungeon]`、`[dungeon type]`、`[revision table]`、`[gold card use]` 的入场条件、等级倍率和翻牌见[南部溪谷](power-dungeon.md)。

`[necessary party]` 和 `[dimension dungeon]` 的逐席检查、每日入场次数、组队事务与拒绝通知见[异界入场](../resources/dimension-dungeon.md)。

`0x8AC2C3…0x8ADAC9` 中的参数在 `DungeonScript.parameters` 保留原标签、出现顺序与数值类型。下表记录声明宽度，抗魔值见下节。

| 读取格式 | 标签 |
| --- | --- |
| 一个整数 | `[coin limit]`、`[hell dungeon]`、`[hell coin limit]`、`[ai character appear rate]`、`[warroom map index]`、`[monster spawn base interval]`、`[monster spawn random interval]` |
| 一个整数 | `[fatigue]`、`[fatigue result]`、`[max monster]`、`[player kc]`、`[spawn step max]`、`[join cost gold]`、`[gold drop prob]` |
| 一个整数 | `[common monster item drop prob]`、`[common champion item drop prob]`、`[super champion item drop prob]`、`[boss item drop prob]` |
| 一个整数 | `[common monster exp const]`、`[common champion exp const]`、`[super champion exp const]`、`[boss exp const]`、`[battle spawn time]` |
| 一个整数 | `[ancient dungeon]`、`[powerwar dungeon]`、`[necessary party]`、`[seal door appear rate]`、`[dummy appear count]`、`[tower item drop]`、`[tower max clear item num]`、`[gold card use]` |
| 一个浮点数 | `[kill count const]`、`[tower fp cubepiece]`、`[tower limit of stackable item]` |
| 一个字符串 | `[dungeon type]`、`[revision table]` |
| 两个整数 | `[dimension dungeon]` |
| 四个整数 | `[monster type spawn prob]`、`[monster type spawn cost]`、`[hit count]`、`[evil]`、`[evil rate]` |
| 四个浮点数 | `[monster type spawn interval rate]` |
| 两个浮点数 | `[tower high skill initial cool time]`、`[tower high skill initial cool time rate]` |
| 整数列表 | `[spawn common monster index]`、`[spawn common champion index]`、`[spawn super champion index]`、`[spawn boss index]`、`[spawn step resource pool]` |
| 整数列表 | `[common monster item drop list]`、`[common champion item drop list]`、`[super champion item drop list]`、`[boss item drop list]` |
| 两个整数和一个浮点数，随后每行三个浮点数 | `[tower recovery]` |
| 一个整数、一条文本、一个字符串 | `[tower dialog]` |
| 每行十三个浮点数 | `[tower equalization]`、`[tower apc equalization]`、`[tower monster equalization]` |
| 十三行，每行四个浮点数 | `[monster difficulty bonus]` |

## 抗魔值

Citris-60 的 `dungeon/dungeon.lst` 中，62 GoblinKingdom、63 ActiveSkyCastle、64 RanjerusDogs 均声明 `[evil] 80 130 180 230` 和 `[evil rate] 10 10 200 120`，其余 DGN 未使用这两个标签。

* `8AD641` 从 `[evil]` 读四个整数，按难度 0 至 3 写入脚本 +460，间距 8。地下城创建时 `495EF2 → 496990` 将它们复制到 +31C。`493670` 以当前难度判断要求是否非零，`4936A0` 读取指定难度的要求。
* `8AD684` 从 `[evil rate]` 依次读达成比例下界、属性倍率下限、达成比例上界、属性倍率上限。整数各乘 `D15FF4` 的单精度常数 0.01 并存为单精度，依次写 +480、+490、+488、+498。`496A2F…496B67` 依内存顺序复制到 +33C、+344、+34C、+354。
* `493700` 经角色虚表 +44C 遍历槽 0 至 18，非空项经虚表 +FC 取 +36C 的抗魔值并求和。`493800` 对难度 ≥4、空角色、角色虚表 +34 返回真或要求为零的情况返回 1。其余取合计除以要求的单精度比例 `r`。低于下界或高于上界直接用对应倍率限值。在区间内，`r < 1` 时取 `max(下限, r × 下限 / 下界)`，下界为零时斜率用 0.01。`r = 1` 时返回 1。`r > 1` 时取 `1 + (r - 1) × (上限 - 1) / (上界 - 1)`，结果先保底为 1，再受上限约束。
* `4E7E50…4E7FF4` 在属性更新时使用倍率。`9E8A36…9E8A47` 取同一倍率，减 1、乘 100 后向零取整。原表上限对应的单精度位为 `0x3F999999`，保留这种舍入会得到整数 19。

`tests/test_exorcism.py` 固定本地原映像 SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。在隔离 CPU 替换词元输入、字段存取与虚表对象，按观察到的偏移复制字段，执行原读表分支、装备合计和倍率指令。真实列与两组不对称或零值测试列共 148 个样本逐位对比 Rust。此测试不覆盖选图入场、联机同步或画面。

## 怪物 HP 与难度

`[basis level]` 决定 MAP 相对等级和血条长度的基准。`monster/monsterapcdifficultybonus.tbl` 先存怪物、APC 两组各 13 × 4 个浮点数，随后是 `[normal]`、`[expert]`、`[master]`、`[king]`，每行一个等级和 13 个浮点数。HP 使用第 5 项。DGN 的 `[monster difficulty bonus]` 存在时覆盖等级分表的对应项，全局倍率仍保留。详见[原地址及复核样本](../resources/monster-health.md)。

## 核对

运行 `target/debug/pvf-tool dgn dnf-client/Script.pvf dungeon/act1/lorien.dgn` 查看完整声明。`dungeon-verify` 在 78 份 DGN 中解析 76 份，登记的 64 份全部通过。未登记的 `dungeon/dungeonsample.dgn` 含无法转换为整数的世界地图参数，`sample/dungeonsample.dgn` 使用本版本语言表以外的图形。两项均保留路径和诊断。
