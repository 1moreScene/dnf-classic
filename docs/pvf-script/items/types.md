# 物品注册类型与编号

类型由正文标签和 EXE 类型表决定，不能按目录、编号范围或 .stk 扩展名推断。注册编号数和独立脚本数分别统计。

| 类型 | EXE 值 | 独立正文 | 注册正文 | 注册编号 | 含义与边界 |
| --- | ---: | ---: | ---: | ---: | --- |
| EQU [hat avatar] | 0 | 1668 | 1583 | 1583 | 帽子装扮 |
| EQU [hair avatar] | 1 | 1669 | 1572 | 1572 | 头发装扮 |
| EQU [face avatar] | 2 | 1388 | 1314 | 1314 | 脸部装扮 |
| EQU [coat avatar] | 3 | 1774 | 1703 | 1703 | 上衣装扮 |
| EQU [pants avatar] | 4 | 1719 | 1661 | 1661 | 下装装扮 |
| EQU [shoes avatar] | 5 | 1650 | 1599 | 1599 | 鞋装扮 |
| EQU [breast avatar] | 6 | 1427 | 1343 | 1343 | 胸部装扮 |
| EQU [waist avatar] | 7 | 1387 | 1316 | 1316 | 腰部装扮 |
| EQU [skin avatar] | 8 | 484 | 422 | 422 | 皮肤装扮 |
| EQU [weapon] | 9 | 3559 | 3488 | 3488 | 武器 |
| EQU [title name] | 10 | 203 | 201 | 201 | 称号 |
| EQU [coat] | 11 | 1202 | 1186 | 1186 | 上衣 |
| EQU [shoulder] | 12 | 1144 | 1130 | 1130 | 头肩 |
| EQU [pants] | 13 | 1195 | 1173 | 1173 | 下装 |
| EQU [shoes] | 14 | 1175 | 1147 | 1147 | 鞋 |
| EQU [waist] | 15 | 1112 | 1105 | 1105 | 腰带 |
| EQU [amulet] | 16 | 762 | 756 | 756 | 项链 |
| EQU [wrist] | 17 | 776 | 748 | 748 | 手镯 |
| EQU [ring] | 18 | 768 | 762 | 762 | 戒指 |
| EQU [creature] | 19 | 72 | 71 | 71 | EQU 为宠物/蛋/胶囊装备；STK 同名类型有独立用途，不能合并 |
| EQU [artifact red] | 20 | 27 | 27 | 27 | 红色宠物装备 |
| EQU [artifact blue] | 21 | 20 | 20 | 20 | 蓝色宠物装备 |
| EQU [artifact green] | 22 | 5 | 5 | 5 | 绿色宠物装备 |
| STK [waste] | 0 | 374 | 365 | 365 | 消耗品，效果由其他声明及专用资料决定 |
| STK [material] | 1 | 382 | 376 | 376 | 普通材料，怪物卡片也可用此类型加 sub type |
| STK [material expert job] | 2 | 142 | 142 | 142 | 副职业材料独立主类型，不按 professional 目录分类 |
| STK [recipe] | 3 | 2684 | 2679 | 2679 | 设计图，含 stackable.lst 注册的 .equ 后缀正文 |
| STK [throw] | 4 | 47 | 46 | 46 | 投掷物，专用资料布局见原投掷样例，完整机制另核 |
| STK [set] | 5 | 6 | 5 | 5 | 独立类型，实例包括地雷，布置/生命周期待证 |
| STK [legacy] | 6 | 82 | 81 | 81 | 旧样例随机物品类型，当前随机结算待证 |
| STK [stackable legacy] | 7 | 4 | 3 | 3 | 旧样例带数量的随机物品类型，资料宽度不同于 legacy |
| STK [quest] | 8 | 397 | 395 | 395 | 任务物品，接受/回收/提交机制待证 |
| STK [creature] | 9 | 2 | 2 | 2 | EQU 为宠物/蛋/胶囊装备；STK 同名类型有独立用途，不能合并 |
| STK [feed] | 10 | 1 | 1 | 1 | 宠物饲料，按 [int data] 恢复饱食度并限时改变技能蓄积时间 |
| STK [etc] | 11 | 105 | 103 | 103 | 独立 etc 类型，用途按具体资料，不泛化为材料或消耗品 |
| STK [upgradable legacy] | 12 | 136 | 136 | 136 | 独立随机物品类型，升级规则/结果结算待证 |
| STK [cera package] | 13 | 589 | 588 | 588 | 商城礼包，发放/期限/价格结算待证 |
| STK [cera booster] | 14 | 84 | 84 | 84 | 商城 booster，不能与普通 booster 无条件合并 |
| STK [booster] | 15 | 135 | 135 | 135 | [背包开包](../../resources/booster.md)，按 [booster info] 中每组独立抽取 |
| STK [booster random] | 16 | 2 | 2 | 2 | 与类型 15 共用客户端开包入口。按每组的全部候选检查能否发放，见[清单](boosters.tsv) |
| STK [unlimited waste] | 17 | 13 | 12 | 12 | 独立类型，不能仅按名称断言不消耗数量 |
| STK [quest receive] | 18 | 1 | 1 | 1 | 任务相关可使用物品，任务接取链待证 |
| STK [avatar jewel] | 19 | 511 | 507 | 507 | 装扮徽章，以 A/B/C/D/S 孔位掩码匹配 |
| STK [unlimited etc] | 20 | 2 | 2 | 2 | 独立类型，使用次数/期限/结算待证 |
| STK [disguise] | 21 | 18 | 18 | 18 | 城镇 COS。NPC 移动时解除，怪物分待机和移动，期限取整数表第二项（秒） |
| STK [global effect] | 22 | 3 | 3 | 3 | 独立全局效果类型，范围/组队结算待证 |
| STK [expert town potion] | 23 | 4 | 4 | 4 | 独立副职业城镇药剂类型，模式限制/效果执行待证 |
| STK [contract] | 24 | 0 | 0 | 0 | EXE 有独立编号，当前注册 PVF 未发现该类型正文 |

## PVF 有类型声明而本次 EXE 类型表未匹配的值

- .equ `（无类型声明）`：74 份，注册 0 份；首例 `equipment/character/partset/2choroset1.equ`。
- .stk `[pandora box]`：1 份，注册 0 份；首例 `sample/stackablesample-pandora.stk`。
- .stk `（无类型声明）`：1 份，注册 0 份；首例 `stackable/coke_legacy.stk`。

## 多个编号引用同一脚本

全部关系见 `evidence.json` 的 registries.*.aliases 和 `files.tsv` 的 ids 列。不能按文件数代替物品编号数，也不能静默用最后一个编号覆盖前面的编号。

- EQU 装备：注册行 24332，独立编号 24332，独立路径 24332，多编号路径 0，缺失路径 0，重复编号 0；后缀分布 {'equ': 24332}。
- STK 可堆叠物品：注册行 5690，独立编号 5690，独立路径 5690，多编号路径 0，缺失路径 0，重复编号 0；后缀分布 {'equ': 1657, 'stk': 4033}。
- CRE 宠物：注册行 40，独立编号 40，独立路径 40，多编号路径 0，缺失路径 0，重复编号 0；后缀分布 {'cre': 40}。
