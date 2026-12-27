# ActiveStatusTable_ex.etc

原客户端 `0044DFAE` 装载 `etc/activestatustable_ex.etc`，读取分派在 `008B2D30..008B3160`。项目使用 `dnf_pvf::active_status::ActiveStatusTable::load` 直接读取 Script.pvf 中的条目。`parse` 以固定宽度遍历十种标签，重复项用最后一项覆盖，缺项、截断和未知标签报错。表的等级上限和感电周期必须为正。

| 标签 | 正文 | 读取与使用 |
|---|---|---|
| `[active status max level]` | 1 个整数 | 等级插值上端，当前归档为 150 |
| `[active status duration]` | 18 个整数 | 下表中固定时长的秒数 |
| `[active status power 1]` | 18 对浮点数 | 首级与上限级的第一组值，部分状态用作秒数 |
| `[active status power 2]` | 18 对浮点数 | 第二组首尾值，经同一插值接口读取 |
| `[active status etc parameters]` | 每种状态 4 对浮点数，共 18 组 | 先按状态取行，再逐参数在两个端点间插值 |
| `[active status level rate]` | 1 个整数 | 8B3078 乘 D15FF4 的单精度 0.01，再按单精度保存相对等级差系数 |
| `[active status level absolute rate]` | 1 个整数 | 8B30B1 同样换算绝对等级差系数，两条分支都在 8B314B 写回 |
| `[lightning time per number]` | 1 个整数 | 感电命中次数计算所用的毫秒间隔 |
| `[active status user to user damage rate]` | 1 个浮点数 | 角色来源对角色的持续伤害倍率 |
| `[dead tower active status user to user damage rate]` | 1 个浮点数 | 单独保留，当前没有死亡之塔运行环境 |

## 状态编号与默认参数

`00FECD90` 是脚本名称表。`0092AF70` 在等级 1 和上限之间按等级差线性插值，区间外取端点。`00938670` 的时长分派取固定表或第一组值，秒转换为毫秒。`009388C0` 及 `00938F70` 产生下表中的公共参数。技能或 [ATK](atk.md) 提供的实际参数独立保存，ATK 不因存在公共表而自动补齐缺项。

| 编号 | 脚本 | 中文 | 默认时长 | 专有整数个数 |
|---|---|---|---|---|
| 0 | `[slow]` | 减速 | 固定 | 2 |
| 1 | `[freeze]` | 冰冻 | 插值 | 0 |
| 2 | `[poison]` | 中毒 | 固定 | 1 |
| 3 | `[stun]` | 眩晕 | 插值 | 0 |
| 4 | `[curse]` | 诅咒 | 固定 | 4 |
| 5 | `[blind]` | 失明 | 插值 | 2 |
| 6 | `[lightning]` | 感电 | 固定 | 1 |
| 7 | `[stone]` | 石化 | 插值 | 1 |
| 8 | `[sleep]` | 睡眠 | 插值 | 0 |
| 9 | `[burn]` | 灼伤 | 固定 | 4 |
| 10 | `[weapon break]` | 破武器 | 插值 | 1 |
| 11 | `[bleeding]` | 出血 | 固定 | 1 |
| 12 | `[haste]` | 加速 | 固定 | 2 |
| 13 | `[bless]` | 祝福 | 固定 | 4 |
| 14 | `[element]` | 元素 | 无 | 0 |
| 15 | `[confuse]` | 混乱 | 插值 | 1 |
| 16 | `[hold]` | 束缚 | 插值 | 0 |
| 17 | `[armor break]` | 破甲 | 插值 | 1 |
| 18 | `[none]` | 空槽 | 不占表行 | 不适用 |

灼伤的第 3、4 参数默认是队伍过滤开关 1 和范围攻击间隔 3000 毫秒。混乱默认参数为 1。`[weakness]` 有独立的 ATK 读取分支，不能当作 `[element]` 的别名。耐久消耗的触发率取 `etc/etcparameter.etc` 的 `[durability decrease rate]`，依次对应普通武器、非武器和神枪手武器。

[运行时入口、收发路径、效果验证与限制](../resources/active-status.md)。
