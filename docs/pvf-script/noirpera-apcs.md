# 诺伊佩拉地狱队伍 APC

范围来自 DGN 的地狱队伍：616、620、5606、5607、5609、10618、10620、10623、10624、15603、15605、15608、25617、25623。只使用本机 Citris-60 原 PVF 和 EXE；版本及逐文件摘要见 [声明证据](evidence/noirpera-apcs.json) 和 [枪手原指令证据](evidence/gunner-melee.json)。

`tools/noirpera_apc_audit.py` 从每份 AIC 的四个 AI 入口递归 `[import ai]`，记录数字或字符串 `[return]` 可能选择的 KEY，再递归 `[import key]`。AI/KEY 名字已有目录分隔符时按归档路径读取；无分隔符时才使用 AIC 的 `ai/`、`key/` 子目录。KEY 的 PTL 相对 AIC 定位。快捷栏有某项技能并不能证明 AI 会调用；616 的 `gore` 未由四入口的声明链返回，`apopis` 则实际声明创建 56113。

闭包包含全部14份AIC、四入口递归AI、实际声明选择的95份KEY、学习技能、装备外观及创建物；逐项统计和摘要由 [声明证据](evidence/noirpera-apcs.json) 随原生后端补充共同重建，已知脚本路径缺项为零。EQU 外观复用公共装扮收集器，保留 `[variation]`、`[layer variation]` 与普通外观分支。装备 `[passive object]` 的 `Redrock.ptl` 由 `46DE7C → 45A1F0` 统一加入 `equipment/character/particle/`，不相对武器的 EQU 文件；该原 PTL 存在。

`tools/noirpera_apc_resources.py` 扣除正式角色、地图、装备清单已挂接的图片，新增部分按摘要打入NPK，包内逐图清单与文件摘要可重建。清单 `dungeon-noirpera-apc-resources.json` 已接角色资源与地下城资源入口，`noirpera-apc-audio.json` 已接正式声音库。声音根 `SLASH_HIT` 在本机原声明/样本中缺失，报告原样保留，没有补造替代声音。

`tools/noirpera_apc_handoff.py` 生成 `artifacts/noirpera/apc-backend-handoff.json`。按职业保留已学 SKL 原路径和 `[command]`、AI 返回点精确行号、根 KEY 输入与导入、ASDFGH 快捷技能候选、创建请求及实际 `USE_SKILL` 回放结果。回放使用真实 AIC、装备、KEY、公共指令仲裁、消耗与收状态入口；每条 KEY 从站立单独开始，记录的空 `used` 不能证明该技能在所有前置状态都不可用，也不能证明自然 AI 的条件已经满足。

男女枪手的回旋、瞬踢、移动回旋、起身回旋及三重控制共用 [枪手近战与射击衔接](gunner-melee.md) 的机制。其他高级技能仍按职业交接继续补后端；资源闭包不代表这些技能已经全部实现。声明选择、实际用技、对象创建请求、独立对象落地和玩家命中分别核查。

普通爆头5与47共用射击和15创建接收，完整证据及公共命中附层、登记排序见 [神枪手技能弹](gunner-shot.md)。成功声音、原目标身高、两份无碰撞附层与本机震屏门均由实际消费者核对，不把专属枪口图形当作技能已命中。

`tests/test_noirpera_apcs.py` 重建声明和原指令证据，检查正式图片挂载，运行游戏 KEY/输入/阶段回归及客户端实际命中与离屏绘制。独立原指令执行、Rust 回归、离屏像素一致性均不等于原 Windows 客户端或真人联机验收。
