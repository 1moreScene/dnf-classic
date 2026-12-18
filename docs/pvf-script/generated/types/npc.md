# .npc 文件与文本标签

## 副职业与公会的角色项

在 NPC 的 `[role]` 中，`[job change]` 后的数字指示副职业号。Sharan 为 1，Lorian 为 2，Rothon 为 3，Iris 为 4。Rothon 的 `[disjoint repair]`、`[disjoint upgrade]` 和 Birken 的 `[guild]` 均带整数 0，按角色项存在性开放相应菜单。

## 原始标签索引

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：76；解密后总字节数：291624；带词法诊断文件：0。

标签统计保留归档中的原拼写。脚本结构、实际消费者与待验证范围见[场地 NPC、物品店与装备修理](../../npc.md)。

内容分类 `text_lexed`：76 个文件。示例：

- npc/mintai.npc
- npc/gale.npc
- npc/birken.npc

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/1st favor dialog] | 38 | 38 | npc/mintai.npc:274 | 结束 [1st favor dialog] 段。 |
| [/balloon message] | 1 | 1 | npc/bqm.npc:27 | 结束 [balloon message] 段。 |
| [/change] | 38 | 38 | npc/mintai.npc:299 | 结束 [change] 段。 |
| [/dialog] | 191 | 45 | npc/mintai.npc:37 | 结束 [dialog] 段。 |
| [/favor] | 1368 | 38 | npc/mintai.npc:393 | 结束 [favor] 段。 |
| [/favor_dialog] | 1368 | 38 | npc/mintai.npc:61 | 结束 [favor_dialog] 段。 |
| [/favor_dialog_exception] | 76 | 38 | npc/mintai.npc:278 | 结束 [favor_dialog_exception] 段。 |
| [/favorable relationship] | 38 | 38 | npc/mintai.npc:784 | 结束 [favorable relationship] 段。 |
| [/gift item] | 38 | 38 | npc/mintai.npc:378 | 结束 [gift item] 段。 |
| [/int data] | 7 | 7 | npc/eventmessageboard.npc:21 | 结束 [int data] 段。 |
| [/item info] | 152 | 38 | npc/mintai.npc:437 | 结束 [item info] 段。 |
| [/key item] | 38 | 38 | npc/mintai.npc:303 | 结束 [key item] 段。 |
| [/mood] | 494 | 38 | npc/mintai.npc:304 | 结束 [mood] 段。 |
| [/prefer item group] | 38 | 38 | npc/mintai.npc:349 | 结束 [prefer item group] 段。 |
| [/prefer item] | 38 | 38 | npc/mintai.npc:311 | 结束 [prefer item] 段。 |
| [/reward item] | 38 | 38 | npc/mintai.npc:783 | 结束 [reward item] 段。 |
| [/role] | 70 | 70 | npc/mintai.npc:20 | 结束 [role] 段。 |
| [/skill] | 25 | 12 | npc/birken.npc:33 | 结束 [skill] 段。 |
| [/speech] | 10 | 7 | npc/kiri.npc:224 | 结束 [speech] 段。 |
| [/string data] | 7 | 7 | npc/eventmessageboard.npc:17 | 结束 [string data] 段。 |
| [/unprefer item group] | 38 | 38 | npc/mintai.npc:377 | 结束 [unprefer item group] 段。 |
| [/unprefer item] | 38 | 38 | npc/mintai.npc:351 | 结束 [unprefer item] 段。 |
| [1st favor dialog] | 38 | 38 | npc/mintai.npc:272 | 初次好感度对白引用。 |
| [balloon message] | 1 | 1 | npc/bqm.npc:24 | 气泡文字和整数参数，计时语义待验证。 |
| [big face] | 54 | 54 | npc/mintai.npc:4 | 大头像 IMG 路径与帧号。 |
| [change] | 38 | 38 | npc/mintai.npc:292 | 心情名与持续秒数，按列表循环。 |
| [chaos team] | 3 | 3 | npc/john.npc:21 | 阵营声明，保留脚本参数。 |
| [default favor] | 38 | 38 | npc/mintai.npc:284 | 初始好感度整数。 |
| [dialog day not continuously] | 38 | 38 | npc/mintai.npc:288 | 未连续对话的两个整数参数。 |
| [dialog] | 191 | 45 | npc/mintai.npc:29 | 序号、最低及最高等级、职业条件（本版为 −1）、虚弱条件、条件组合、对白引用和可选的完成任务编号列表。多项编号任一命中即可。换行及发言者切换见[对白窗口](../../../resources/dialog-window.md)。 |
| [favor level] | 152 | 38 | npc/mintai.npc:381 | 好感等级整数。 |
| [favor rate per mood] | 38 | 38 | npc/mintai.npc:306 | 好、普通、差三种心情下的正向好感度百分比。 |
| [favor] | 1368 | 38 | npc/mintai.npc:385 | 首项 up、keep 或 down，随后为物品编号、数量和权重。零编号保留空回礼权重。 |
| [favor_dialog] | 1368 | 38 | npc/mintai.npc:56 | 好感度等级减一、心情序号（好到差）、方向序号（增加、不变、减少）及台词引用。 |
| [favor_dialog_exception] | 76 | 38 | npc/mintai.npc:275 | 0 为未达到起送量，1 为已达每日上限，附对白引用。 |
| [favorable relationship] | 38 | 38 | npc/mintai.npc:283 | NPC 好感度、心情周期、赠礼偏好和回礼结算作用域。 |
| [field animation] | 76 | 76 | npc/mintai.npc:10 | 相对 NPC 文件的场地 ANI 路径。城镇、地图和召唤实例共用。 |
| [field name] | 65 | 65 | npc/mintai.npc:25 | 头顶名称的文本引用。个人金库的字面路径改作钻石金库 ANI。 |
| [field wav] | 67 | 67 | npc/mintai.npc:12 | 场地声音标签，允许空串。环境音触发条件待验证。 |
| [gift item] | 38 | 38 | npc/mintai.npc:305 | 赠礼配置作用域。 |
| [int data] | 7 | 7 | npc/eventmessageboard.npc:18 | 有序整数参数。 |
| [item info] | 152 | 38 | npc/mintai.npc:380 | 物品信息子段。 |
| [key item] | 38 | 38 | npc/mintai.npc:300 | 改变心情的物品编号及最低数量。 |
| [look around] | 51 | 51 | npc/mintai.npc:21 | 整数开关，样例缺省开启。实例当前按 MAP 朝向放置，自动转向条件待验证。 |
| [max gift per day] | 38 | 38 | npc/mintai.npc:286 | 每日赠礼次数上限。 |
| [mood] | 494 | 38 | npc/mintai.npc:291 | 外层为心情周期与关键物品，回礼表内按心情字符串分组。 |
| [name] | 66 | 66 | npc/mintai.npc:23 | 菜单或窗口使用的名称。金库按容量另取名称。 |
| [popup face] | 53 | 53 | npc/mintai.npc:7 | 操作菜单标题栏的头像 IMG 路径与帧号。 |
| [popup wav] | 65 | 65 | npc/mintai.npc:14 | 打开菜单及告别的两个声音标签。 |
| [prefer item group] | 38 | 38 | npc/mintai.npc:312 | 等级、物品组名、最低数量、正向增量。 |
| [prefer item] | 38 | 38 | npc/mintai.npc:310 | 等级、物品编号、最低数量、正向增量。 |
| [quest speech] | 45 | 45 | npc/mintai.npc:27 | 任务相关发言引用。 |
| [reward item] | 38 | 38 | npc/mintai.npc:379 | 回赠配置作用域。 |
| [role] | 70 | 70 | npc/mintai.npc:17 | 每组为角色名和整数参数。[sera shop] 按角色项是否存在开放[赛丽亚商城](../../cash-shop.md)，使用 etc/newcashshop.etc 的货号，与物品店编号分开。[item shop] 指向 itemshop.lst，[item storage] 0 表示个人金库。[product item] 引用 NPC 生产表，[disjoint item] 提供分解，[upgrade item] 与 [amplify item] 分别提供强化和增幅。[create guild agit] 和 [delete guild agit] 按职务及基地存在性选择。[power war] 参数 2、3 提供势力归属管理，2、4 与 3、5 分属两方。 |
| [skill] | 25 | 12 | npc/birken.npc:29 | 职业名后跟技能编号序列，允许空表。普通导师取本职业和 [common] 的可学技能，详见[技能学习](../../npc.md)。 |
| [small face] | 54 | 54 | npc/mintai.npc:1 | 小头像 IMG 路径与帧号。 |
| [speech] | 10 | 7 | npc/kiri.npc:213 | 样例给出发言编号、最低和最高等级、按钮标题、正文及可选后续发言编号列表。 |
| [string data] | 7 | 7 | npc/eventmessageboard.npc:13 | 有序文本参数，保留引用和字面值。 |
| [unprefer item group] | 38 | 38 | npc/mintai.npc:352 | 等级、物品组名、扣减值。 |
| [unprefer item] | 38 | 38 | npc/mintai.npc:350 | 等级、物品编号、扣减值。 |
