# 库存发放与 GM Tool

固定客户端为 `raw-exe/DNF.exe`，SHA-256：`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。原地址、逐区间字节摘要、原指令及隔离运行结果保存在 [inventory-grant.json](evidence/inventory-grant.json)，由 `python tools/gm_inventory_evidence.py` 生成，`--check` 逐字节复核。

## 已证实的客户端链

1. `8D8424..8D88D8` 读取 STK 的 `[stackable type]`，将原下标写入脚本对象 `+A4`。`4806E3..4806E9` 将该值写入实例 `+F4`。类型名和编号由原比较指令提取，保存在证据中。
2. `8D8D85..8D8DAE` 读取 `[stack limit]` 写入脚本对象 `+218`。`8E6665` 的初值为 `0xF4240`；缺省为 1,000,000，不能沿用其他版本常见的默认值。
3. `483B40` 优先查 EQU 注册表，调用 `459D60` 判断装扮，返回空间 1；普通装备返回 0，宠物和宠物装备返回 7。STK 的 `[creature]` 与 `[feed]` 返回 7，其余返回 0。
4. `485E80` 按真实槽位返回槽段起点；`4860E0` 返回槽段容量；`486720` 按槽号升序选择指定槽段的首个空位，找不到时返回 -1。隔离执行保留这三个函数及原双份数值保护读取，以空、首格占用、只剩末格和全满四种输入复核各段。
5. `A27D68..A27DCB` 的仓库自动移动将普通 EQU 交给 9 槽段，STK `[material]` 交给 73，`[material expert job]` 交给 137，其余普通 STK 交给 41，再调用 `486720`。该路径的证据范围是仓库操作，不能据此声称覆盖所有服务器奖励行为。
6. 接收与绘制沿用既有同版本证据：[原物品通知及入场数据](character-session-attributes.md)、[物品悬停](item-hover.md)、[物品拖放](item-drag.md)。NOTI13/14 的 `Item` 字段及装扮孔位正文不改变。`974B10` 的物品页和已有装扮、宠物消费者按空间、槽位取实际对象；详情使用相同 `CNRDItemInfoWindow`。

## 当前公共实现

`dnf_game::inventory` 从同一 `Catalog`、EQU/STK 构造实例，先生成完整库存变更计划，再由服务端事务提交。普通装备的最大耐久来自 EQU，品质种子使用 `Item.additional`；装扮选择属性通过既有 `Catalog.1.validate` 校验，未打孔实例保持空孔正文。获取时间和截止日复用原服务端的持久化触发器与 `avatar::deadline`。

完整本机参考服务端位于来源磁盘的 `Citris60-Server`。其 `PvfScriptHelpers.ParseItemDefinition`、`HasShortcutStacks`、`GrantGmItem`、`StoreGrants`、`StoreItemSplitLocked`、`StoreItemCoreLocked` 及 `GmHandlers` 更新通知链已按原文件哈希、行号、正文和正文哈希保存到 [inventory-grant-reference.json](evidence/inventory-grant-reference.json)。这些是参考实现的证据，不是官方服务端源码。可用 `python tools/gm_inventory_evidence.py --check --server 完整参考服务端目录` 同时复核原文件。

管理发放使用的槽段如下。材料、副职业材料和普通装备的选段有上述原客户端路径；任务、徽章、宠物消耗品和宠物装备同时核对完整参考解析器及既有消费者。其余同版本已识别的普通 STK 使用参考解析器的普通物品槽段。管理操作本身使用项目的 HTTP 接口。

| 物品 | 空间 | 槽位范围 |
| --- | --- | --- |
| 普通 EQU，部位 9..18 | 0 | 9..40 |
| 装扮 | 1 | 0..104 |
| 普通 STK | 0 | 41..72 |
| `[material]` | 0 | 73..104 |
| `[quest]` | 0 | 105..136 |
| `[material expert job]` | 0 | 137..168 |
| `[avatar jewel]` | 0 | 169..231 |
| 宠物装备 `[artifact red/blue/green]` | 7 | 140..188 |
| STK `[creature]`、`[feed]` | 7 | 189..237 |

同编号且其他实例字段一致、截止时间相同的堆叠可补至 `[stack limit]`，余量继续找空格；结算同时核对完整参考实现的 `StoreGrants` 与 `StoreItemSplitLocked`，以及邮件领取案例（1110 从 950 补至 1000，余量转新格）。普通物品、材料和副职业材料也补充已有快捷栏 3..8 的堆叠，新物品不自动占用空快捷栏。普通 EQU 的封装位依据 `[attach type]` 设置。没有完整官方服务端，不能把参考服务端测试当成官方控制端实现。管理接口不添加拾取、商店购买、邮件领取等游戏命令；后续接入这些系统前仍须补齐各自入口、校验与结算链。

槽位不足、SP 溢出、未知编号、非法装扮选择或原脚本截止日已过时，初始化与整批发放一起回滚。数据库中尚未清理的到期行仍占用物理槽位，不能借客户端隐藏状态覆盖；不同截止日的堆叠不合并，不延长旧物品期限。

在线操作先定位当前租约，再将请求交给该角色线程；消费时复核角色主键与城镇状态。提交后用 NOTI37 或 NOTI14 更新 `PlayerData`，并刷新原城镇/队伍及下次入图的校验快照。提升 Lv 复用已验证的[经验、升级与 SP 结算](experience.md)。离线角色的进度与 CHR 初始技能在同一事务中初始化，不因首次发放而漏发初始技能。

## 尚未证实

宠物实例编号生成、宠物控制端生命周期及专用通知处理留待独立任务，当前宠物本体能查询和预览，发放入口明确拒绝；未知或缺少类型的 STK 同样拒绝。官方服务端的完整奖励与合并结算链未取得，原客户端表和参考服务端中包含物品不代表已验证官方控制端的全部行为。

`tests/test_gm_tool.py` 使用临时 SQLite、随机端口、独立 HTTP 与游戏协议验证管理 API 的查询、初始技能、升级/SP、在线通知、状态限制、容量回滚和 PNG。`tools/verify_gm_web.py` 通过 HTTP 将独立 GM Tool 连接到测试管理 API，用 Python 自动化实际 React 页面。工具项目本身的构建、进程及重启验证位于 `gm-tool/tests`，不导入游戏代码。固定 EXE 隔离执行只覆盖上面列出的辅助函数，不代替未取得的官方控制端验证。
