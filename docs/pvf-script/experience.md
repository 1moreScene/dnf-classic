# ExpTable.tbl 和 [sp table]

[解析器](../../crates/pvf/src/experience.rs)沿用已有脚本文本解码和词法检查。[原指令与参考服务端摘要](../resources/evidence/experience-exe.json)对应当前 Citris 版本。

## character/exptable.tbl

本表无标签，按空白分隔十进制整数。第一项是到达 2 级所需累计经验，后续每项对应下一个等级。一级的起点为零，不占表项。每项按 32 位无符号数解释，须非零并严格递增。Citris 后段负数是有符号十进制表示，按同一 32 位位型读取。

`44DE2F` 传入 `ExpTable.tbl`，`8FE0F0..8FE12B` 从 `114C908` 开始写入 98 个双字。固定版本 PVF 有 99 项，解析器校验完整文件，角色等级上限按服务端取 60。前 3 项为 1000、2653、5543，第 59 项是 211790101。第 60 项供满级区间计算使用，不开放 61 级。

## [sp table] 和 [/sp table]

参考服务端 `GameServices.cs` 优先读 `etc/sptable.etc`。本版本的 PVF 缺少此文件，故使用随服务端编译的 [config/sp_table.etc](../../config/sp_table.etc)。该配置来自本地 Citris60-Server，与游戏素材分开。保留来源文件及注释以便逐字节核对。发放时机按本项目的[升级规则](../resources/experience.md)执行。

起止标签各自独占一行，区段内每行两列，分别是所达等级和该级 SP 数量。等级从 1 连续递增，第一级必须为 0 点。点数以无符号 16 位整数读取。支持空行和 `//` 行注释。解析全部行，要求覆盖 60 级，不重复读表或按等级推导未声明的点数。
