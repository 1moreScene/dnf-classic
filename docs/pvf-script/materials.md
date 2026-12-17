# Citris-60 材料、副职业材料和任务物品

[按注册号列出的清单](items/materials.tsv)包含名称、主类型、整数参数、职业、堆叠上限、截止秒、兑换条件、图像、移动音效和每份正文的 SHA-256。空栏表示原脚本没有该声明。[证据](evidence/materials.json)记录原档与项目档摘要、原程序地址区间、参考服务端源码摘要及使用分支。运行时始终读取 PVF。标签含义见 [STK](generated/types/stk.md)。

## 范围

本机原客户端和项目的 Script.pvf 都是版本 50325。两份归档整体摘要不同，stackable/stackable.lst 的注册项、下表 913 份正文及 Strings/stackable.txt 逐项一致。直接文本保留原文，表 13 引用按原键查找。清单按编号统计，同名和同图不合并。

| STK 主类型 | EXE 值 | 注册编号数 | 物品栏页序（从零起） | 主背包槽号（含两端） |
| --- | ---: | ---: | ---: | --- |
| [material] | 1 | 376 | 2 | 73 至 104 |
| [material expert job] | 2 | 142 | 3 | 137 至 168 |
| [quest] | 8 | 395 | 4 | 105 至 136 |

本次只处理已注册的三种主类型。未注册的六份材料和两份任务物品正文不分配编号。单独的 [quest receive]、[recipe]、[expert town potion] 各自保持原主类型。3072 的路径在 material 目录，仍由 [quest] 决定分栏。

## 声明和客户端

地址为本机 raw-exe/DNF.exe 的十六进制虚拟地址，映像基址 00400000，SHA-256 为 93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a。证据区间左闭右开，结论限于该样本。

- 8D8474、8D84A3、8D85B9 分别将类型写到 +A4，另读整数至 +E0。8D8B9E 读出 [need material] 两个整数至 +34 和 +38。参考服 PvfScriptHelpers.cs 323 起分别读作兑换所需编号和数量。三类共有 28 条，只保存声明，背包持有、右键或换位均不触发兑换。
- 8D8C91 和 8D8CF9 分开读取整数及字符串序列。97 张卡片属于副职业材料子类型 1，保留图像名、部位、[foil]、[unlimited challenge] 和两个整数。属性由 [附魔共用读取器](enchant.md)解析，按目标装备的实际附魔编号生效。未接入卡片专用大图窗口，未将整数推断成战斗属性。
- [物品栏与详情](../resources/item-hover.md)按 974B50 的页起点查槽。59E19E 把数量交给实例，483C97 经虚表 +AC 调 483660，4836C8 只画大于一的数量，达到 +218 上限后切换数字组。位置为图标原点加 (27, 1)。483CA3 随后绘制交易限制边框及 [icon mark]。装备品质种子不参与计数。
- 913 个编号均有图标，其中 554 个声明 [field image]。背包图标、角标和落地图共引用 24 份 IMG 的 671 个不同帧。独立对照原包和已挂载包的 IMG 正文完全一致，每个引用帧均可解压。客户端按既有掉落规则取落地图，缺省沿用图标。物品注册后直接查图像路径和帧，不在每次掉落时重读整张 LST。913 个 [move wav] 涉及 18 种音效，其中 37 条引用原 XML 未定义的 STONE_TOUCH，详见[声音资源](../resources/audio.md)。未用其他声音代替。
- 47D840 的两级分派先按主类型，再按编号查 47D9C4。913 项中 51 个任务物品选中 47D93F，返回 2。48A6CE 在未进入副职业配方分支时转虚表 +C0，和返回 1 时 48A57E 的使用请求分开。47F750 比较的 12h 对应 [quest receive]。未证明这 51 件会直接改变角色职业或发放任务，保留职业限制和说明，不自行修改成长、任务或库存。7596 的 [summon apc] 在 8D99BE 读取五个整数到 +1E0 至 +1F0，另设 +1F4 标志。该编号为已过期材料，未把它接成消耗品。

## 库存和现有使用场景

1. 8D8DA3 写入堆叠上限，8E6665 初始化为 1000000。67 件有显式上限。落地、[管理发放](../resources/inventory-grant.md)、换格和登录校验使用同一 STK 主类型和上限。手动换位双向检查，主背包快捷格沿用命令 19 已有规则。普通材料与副职业材料管理发放可补充已有快捷堆。参考服 PartyLootRules.IsQuickConsumableSlotRule 仅对 41 起始段开启拾取补快捷堆，三类物品拾取只使用本页。
2. 参考服 CharacterStore.PartyAndPvp.cs 的 StorePartyDropCore 调用 CharacterStore.Inventory.cs 的 StoreItemSplitLocked。项目沿用已有获得者判定，在同一事务中先补同实例、同期限的未满堆，再按槽号分配空格。装不下则保留地面 UID 和旧库存。成功后沿用 ITEM_PICKED 的槽号和通知 14 的多行物品列表。未改组队分配和掷骰规则。
3. 8D8E9D 读取 [expiration date] 至 +104。参考服 DropAndLootRules.cs 426 起过滤截止秒已到的掉落。三类中有 30 件历史活动材料带绝对日期，均已到期。项目在管理发放、掉落登记、实际入包和登录快照检查期限，沿用服务器的到期清理。过期编号仍可查阅和预览。没有给活动物品重置期限。
4. [技能与装备扣料](../resources/use-feedback.md)沿用命令 18 原因 2 和通知 14。普通地下城仍校验参考服 InventoryHandlers.cs 238 至 243 明列的耗材、库存校验值、就绪状态、槽位和整批数量。个人附魔沿用配方、材料和卡片的校验。持久化扣除同时检查旧编号、数量及实例期限。任务接取、提交、回收及完整副职业生产属于另外的系统。

## 复核

指定 CITRIS_SERVER 为包含 src/Citris60.Server/Rules/Dungeon/DropAndLootRules.cs 的本机完整参考服目录，CITRIS_CLIENT 可沿用本机来源配置。设置 PYTHONPATH 包含 tools 与 tests。以下命令只对临时测试库执行物品操作。

```text
python tools/material_research.py
cargo build --offline -p dnf-client -p dnf-server --features dnf-server/gm-api
cargo test --offline -p dnf-pvf --lib malformed_material_declarations
python -m unittest -v test_material_items test_gm_tool.GmTool.test_material_expiration_and_split
python -m unittest -v test_item_move.ItemMoveSession.test_all_inventory_categories test_dungeon_session.DungeonSession.test_equipment_consumption test_enchant.EnchantSession.test_personal test_item_hover.ItemHover.test_main
```

自动化分别检查清单、逐件说明渲染和帧加载、库存分堆、满栏拒绝、过期处理、换位前后的实际像素与登录后的数据库。逐件人工构造库存不证明每件物品在当前已开放地图中都有自然掉落来源。
