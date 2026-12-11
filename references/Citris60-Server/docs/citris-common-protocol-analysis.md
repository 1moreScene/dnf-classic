# Citris 2009 常用操作兼容检查（2026-10-06）

范围：原 Citris EXE 的命令写入/回复读取宽度，与本地 Citris 实现及用户提供的同源 GUID PVF 对照。游戏显示和点击由用户测试。本次只启动独立服务端副本，不操作游戏，不修改正式存档或客户端。

## 已确认并修复

| 操作 | 版本差异 | 修复位置 |
| --- | --- | --- |
| 技能拖动 CMD30 | EXE 0x56B00B 只发 from/to 两个 u8；Citris 在前面增加 tree。旧回复 0x4159D9 也没有 tree | Citris 请求补 tree=0，成功回复去 tree，保留 to/from 顺序 |
| 技能学习 CMD31 | EXE 0x5621EE 只发 ID u8；Citris 要求 tree/ID。旧回复 0x415B7E 读取 SP u16、slot/ID/level 三个 u8 | Citris 请求补 tree=0，成功回复去 tree；原失败回复保持 |
| 技能列表 NOTI19 / USERINFO1 | Citris 有两套技能；旧 0x428A3C 只有 SP/count/三字节技能条目/额外技能。USERINFO 也需选择相同一套 | 校验两套 NOTI19，转发第一套；Citris USERINFO 固定第一套，17001 原选择规则保持 |
| 经验/SP/胜点 NOTI37 | 旧 0x42C484..0x42C9D9 读取 23 字节：level、三个 u32、SP u16、两个 u32；Citris 增加第二套 SP 和尾部标记 | 去除第二套 SP 和未读取尾标记，26→23，保留胜点及各经验计数 |
| 强化 CMD83 回复 | 旧 0x41AEB0 读取 mode、材料槽/剩余数、result、结果强化等级、装备槽；Citris 多了券标记和此前等级 | 去额外两字节，14→12；损毁结果的 count 和十字节奖励条目保留 |
| 强化/增幅 PVF 表 | 用户包各有 255×10=2550 个 table 数值；Citris 为 255×15。2550 本身也能被 15 整除，不能仅凭整除判断宽度 | 原生 `upgrade_rules.h` 完整校验候选行，兼容 10/15 列；不改 PVF、价格、概率或材料 |
| 时装列表/更新 NOTI13/14、USERINFO1 | EXE 经公共函数 0x423320 → 0xB3E470 读取 u32 长度及镶嵌正文；不能仅按主分支直接读取的字段判断布局 | 保留每件时装的 4+30 字节镶嵌字符串，USERINFO 的已穿戴时装也保留 |
| 时装邮件附件 NOTI97 | 旧 0x433FBD 调用 0xB3E470 读取镶嵌字符串，随后才读取保留值和附件 ID | 保留镶嵌字符串并校验整个包；2026-10-07 原生邮件列表已改为输出真实 socket blob，非零预览/领取验证通过 |

网关转换只在 `native_citris=True` 生效。第一套技能的学习、扣 SP、列表、拖动、角色详情和经验更新使用相同 tree=0；没有把两套技能或两套 SP 合并。原生人物等级、前置技能、材料、金币、事务和持久化检查保留。

## 验证

- Python 协议回归 36 项通过，包含已有入图/结算/任务/商店，以及新增技能、非零第二套 SP、不同技能树 USERINFO、多件时装、强化成功/失败/损毁、混合邮件附件和损坏包检查。时装背包、更新、已穿戴详情及邮件转换使用非零镶嵌正文检查保留。
- 原生 Release 编译成功：`Citris/source/server/Release-citris/Citris60.Server.exe`。网关优先使用此新文件；`build-citris.cmd` 后续也输出到此目录。原运行中 `Release/Citris60.Server.exe` 不被覆盖，不中断用户连接。
- C++ `verify_citris_upgrade_tables.cpp` 直接使用生产解析器：用户包强化/增幅 10 列、原 Citris 包强化/增幅 15 列，四张表各 255 行的五个业务字段逐项比对通过，损坏材料字段拒绝。1 级普通鞋强化报价 300，增幅报价 105。
- 更正后隔离重放结果：`town-replay-avatar-sockets-restored-20261006/result.json`。原生 EXE 和独立 Citris 网关同一连接回归任务、购买/分次卖出/修理、学习 Quick Standing（190，扣 10 SP）、拖动并还原、整叠移动、仓库部分存入/合并取出、脱穿鞋、丢弃/整理；非法数量和槽位拒绝不改存档。
- 副本鞋 18800 强化 +0→+1，扣 300 金币、1 个炉岩炭（3171），12 字节旧回复和数据库均核对。两件时装列表及其镶嵌字符串正确；时装/消耗品混合邮件及信件解析恰好读完，附件领取保存，重复领取拒绝；时装增量更新为 58 字节（头 3+条目 21+长度 4+镶嵌 30）。此重放未执行实际打孔、镶嵌或非零镶嵌邮件的存档流程。
- 副本故意设置 style=1、第二套 SP=5678 和不同第二树技能。初始 USERINFO/NOTI19、任务经验更新、重登后 USERINFO/NOTI19 全部与第一树存档匹配，重登城镇初始化成功。
- 新原生 EXE 加原 Citris PVF 的隔离城镇回归通过：`town-replay-common-citris-regression-20261006/result.json`。

运行方式：

```powershell
python -m unittest test_protocol test_citris_dungeon test_citris_settlement test_citris_quests test_citris_commerce test_citris_skills test_citris_items
python diagnostics/replay_citris_town.py --label <新的唯一标签> --common --quests --commerce
cmd /c diagnostics\verify-citris-upgrade.cmd
```

重放用 SQLite backup 创建副本，所需金币、材料、时装、邮件、任务状态只在副本中准备。正式角色数据不依赖这些测试状态，也不被它们改写。

## 核对范围和边界

| 操作 | 当前结论 |
| --- | --- |
| CMD18 丢弃、19 背包/装备/仓库、20 整理 | 请求字段宽度一致；实际成功和非法数量重放通过。单条旧丢弃正文末尾少于 Citris 一字节，但 AES 补零提供该保留位，原生接受，不额外改包 |
| CMD21 购买、24 卖出、25 修理 | 上轮卖出校验和修复已一起回归 |
| CMD28 NPC 分解、29 开罐、32 永久药、47 消耗品 | 已静态核对基础请求/回复宽度；本轮验证不存在槽位的拒绝路径。不能据此宣称所有实际物品效果或奖励已验证 |
| CMD83 强化 | 已成功重放旧 PVF +0→+1；损毁/券/不同失败惩罚回复有协议测试；没有逐级游戏验证。增幅表解析通过，实际增幅操作尚未重放 |
| CMD97 发邮件、98 提取、99 打开 | 打开、混合附件解析、提取、重复提取已重放；发送正文做过静态对照，实际发送/跨角色通知未回归 |
| CMD27 合成、51 装备损耗、50 副本扔地面、好友/黑名单/教程/公会 | 基础发包宽度已对照，未进行完整成功流程验证 |
| 背包部分数量移到空槽 | 原生 SwapBagItems 目前只接受整叠换位；部分数量合并到已有同类物品和仓库分量转移支持。这是原生业务范围限制，尚不能因合成的部分移动请求被拒绝就认定为 Citris 字段错位；本轮没有宣称该拆分功能已实现 |
| Citris 通知 ID 大于 244 的新增功能 | 旧 EXE 通知分派范围为 0..244，其余忽略；未擅自重编号模拟支持 |
| 时装镶嵌 | 2026-10-07 已支持旧版 jewel 类型/颜色标签，真实打孔/镶嵌/扣材料/事务拒绝/非零邮件领取/重登通过；游戏界面和属性仍待用户测试。新中文 PVF 存在独立分解表启动问题，见 `citris-avatar-socket-analysis.md` |
| 完整 PVP/组队/拍卖/高级副本 | 未作全玩法兼容承诺 |

更正记录：上轮遗漏公共读取函数，误判当前 EXE 不读取镶嵌字段并删除了这些字段。现已恢复 NOTI13/14、NOTI97 及 USERINFO 的镶嵌字符串。此前 `town-replay-common-mail-final-20261006` 使用了错误的解析模型，不能证明被删字段后的客户端兼容性；请以更正后的重放与 EXE 调用证据为准。

备份：`backups/citris-common-protocol-20261006`。当前连接仍使用此前已加载的代码；全部修复要退出游戏、停止服务后再启动，单独重启游戏不会重载网关。
