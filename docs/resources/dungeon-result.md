# 普通地下城结算

本地 Citris 60 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，下文地址均为该映像的十六进制虚拟地址。界面使用已有 Result.img、Reward.img、EPLP.img、角色 Waiting 动画、装备图标、中文编号词条及 Script.pvf 的 data/ui/newresult.sd。服务端参照 Citris60-Server/src/Citris60.Server 下的普通地下城处理器。

## 领主与评分

- [领主检查及清场](dungeon-battle.md#最后一击和通关窗口)在普通地图确认死亡后累计四种角色类型。重复死亡、已回收对象不能再次入账。通知 31 后由队长提交 49，频道依次公布 34、37、首次通关的 5 和个人 35。42BB35、42BC8A..42C27F 启动窗口。动画按实际时间推进，与最后一击的战斗慢动作独立。
- [实时评分](dungeon-score.md)的同一份操作、技巧、受击和评级用于 AA18C0。AA06A0 的背景 (94,63)，标题 (264,13)。AA1A40 读取 +434、+43C，AA1BFC、AA1C1C 读取 +3F8、+400，AA20FD 读取 +420。AA0740 在行开始后滚动数字，最短 400 毫秒。AA07D0 和 AA236F 取评级印章。AA2556..AA2725 对应 465..470 的说明。
- 怪物数量直接参与结算。频道按死亡条数算基础通关经验，即时击杀经验单独同步。AA1570 的总经验先扣除已经并入基础值的组队项，再按实际生效分项累计，避免重复。词条 470 说明杀死的怪物越多通关经验越多。没有在此版本的这张面板上增加额外计数行。

## 选牌和入库

- AA24FC、AA3790 对应命令 72、73。SettlementHandler.Handle_SCORE_SCROLL_STATE、Handle_CARD_SELECT_RIGHT_STATE 返回成功和四席疲劳标记，空席 FFFF，任意席为零时 AA7935..AA7977 禁用前两项。
- 42C033、EC06E4、AA7A50..AA7AAA 对应四列，横坐标 4 起，每列 158，两排纵坐标 103、356。AA5F71..AA5FE5 分发给 AA36D0、AA3730，命令 74 两字节为类型和牌号。35 带免费牌及本席费用。DropAndLootRules.cs 的 AppendClearCard、BuildCardSelection 按牌号先写两个归属席位和黄金牌奖励条数，接着写每项物品编号和附加值。免费牌按归属席位查 35，黄金牌成功前不公开内容。
- AA6889、AA6B23 使用 250 毫秒的收缩和展开，锚点 x=76。AA5813..AA5882、AA5D0D..AA5DE4 在牌号横坐标加 3 处绘制 Reward 第 60、61 帧，本人与他人分别使用橙色与灰色。按归属席位取角色，在 x+10、y=65 或 318 画 24×24 头像。AA5315..AA548C、AA5B02..AA5C1D 处理图标和装备名称，AA55F5 和 AA5C60 读取 476 号金币词条。
- ClearRewardRules.GenerateClearCards 以普通、精英等四类计数的第 0、2 项各一倍、第 1 项两倍、第 3 项四倍计算金币。免费牌和黄金牌各抽一次。RollClearEquipment 读取 etc/itemdropinfo_clearreward.etc 的 default 和 event 概率组，免费牌按已访问房间占比及总房间倍率修正，黄金牌按 gold card create rate 修正。再按类型、稀有度和等级区间筛选角色装备，复用按 creation rate 加权的装备池及 31 位品级种子。按 PVF 版本缓存候选表，实际牌组只保存在当局。
- SettlementHandler.claimClearCard 的余额要求在发奖前检查。频道按两排分别排除重复席位和已占用牌号，扣费、金币、装备槽、品级种子、耐久和封装原子提交。入库失败仍保留原归属。重复请求复用已确认表，不能重抽或再扣款。自动选择只处理免费行。ServerSession.MainLoop.cs 第 363、392 行和 ClearCards.StartSelection、FinishSelection 分别规定开始四秒后自动领取，以及结束六十秒后由队长触发操作 2。频道在空闲轮询中核对本局时间，换房或退出后的旧任务不会改动新一局。

## 翻牌后操作

- AA3680、AA83AC..AA844B 在两排所有人选完或四秒到期后进入展示，五秒后开始一秒淡出，淡出开始后 1500 毫秒切入阶段 9。AA80E2 调用 AA4560。面板第 0 帧 (352,22)，EC0708 的按钮 (360,76)、(360,106)、(360,136)，EC0720 的三组状态帧依次 1..4、5..8、9..12。AA4652 等绘制第 13..15 帧的高亮。
- AA42F0..AA43A7 的 EPLP_COMMAND 为 75。阶段 2 只同步悬停，最小间隔 500 毫秒。阶段 1 由队长确认操作，频道返回成功、阶段、动作。AA489E..AA4AAE 和 DungeonSelectionHandler.cs 的动作 0 保留原图和难度，恢复门点后重新请求 15、16；动作 1 只重新请求 15；动作 2 留在原城镇。组队恢复所有成员原门点，保留队伍。入场仍需通过疲劳、等级和地图检查。

## 验证范围

tests/test_dungeon_result.py 在隔离映像执行 AA3680、核对两张按钮表，并以临时频道、真实输入和 SQLite 余额验证三条分支。tests/test_party_combat.py 的 test_four_rewards 验证不同席位上报、重复领取与队长操作。tests/test_dungeon_battle.py 的 test_idle_cards 不发 74 和 75，等待频道超时。paid_card_atomic 检查不足额、满栏回滚和成功发放。覆盖普通副本常规分支，未覆盖黑钻额外牌、限时活动、特殊塔和神秘商店，也未对原客户端全部动画逐像素比对。
