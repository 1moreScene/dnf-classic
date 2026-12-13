# 角色速度最终 getter 调用链

本轮只修复角色自身速度属性的现有消费者，装备额外加成排除。复用 [原 EXE 指令](evidence/character-attribute-consumers-exe.txt)、[机器记录](evidence/character-attribute-consumers-exe.json)及 [REA 记录](evidence/character-attribute-consumers-rea.json)。固定版本 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。

原审计中，移动、攻击和施放速度经 `integer` 直接写入活动对象缓存，绕过已经实现的 `CharacterAttributes::action_speed`。84 组原函数比较有 52 组差异，例如零速度在原版返回一，当前消费者此前返回零。

## 原公共入口与修复

| `4C8EB0` 来源 | 原最终 getter | 当前接入 |
| --- | --- | --- |
| 1：移动 | `4C94B0` | `[move speed]` → `action_speed` → 移动缓存 |
| 2：攻击 | `4C4570` | `[attack speed]` → `action_speed` → 攻击缓存 |
| 3：跳跃攻击 | 虚槽 `+4C8` → `4BCFA0`；无装备分支调用 `4C4570` | 同一攻击速度 getter → 跳跃攻击缓存 |
| 4：施放 | `4C9520` | `[cast speed]` → `action_speed` → 施放缓存 |

三个最终 getter 均按原整数基值转 f32、乘独立倍率、CRT 截断，再在结果不大于一时返回一。公共 `CharacterRuntime::refresh_base_attributes` 与当前职业构造已消费同一个 getter，首次动作、等级重算和属性刷新不再装入未处理的速度值。

原始 `integer`、基值与倍率继续保留原值，个人信息百分比仍读取独立倍率。`4C8F20` 在最终 getter 后还有动作独立倍率；这一层继续按原整数截断，例如最终速度一乘 0.25 后允许得到零，不能在物理/动画倍率层再次添加下限。

`4BCFA0` 的装备修正分支不在本轮实现或验收范围。施放源四的数值连接已修复，完整 Casting 状态、技能阶段和计时仍是原审计列出的独立机制，不能据此称施放系统完成。

## 验证

运行 `.venv/Scripts/python -X utf8 tools/verify_character_speed_getters.py`，完整日志与源码摘要写入 `artifacts/character-speed-getters/verification.json`。原审计脚本也更新 `artifacts/attribute-consumer-audit/report.json`，按实际原函数比较结果标记最终速度 getter 状态。

- 四种来源共 84 组：负值、零、一/二边界、f32 大整数及正负/小数倍率；完整执行原 `4C8EB0`、对应 getter 和无装备 `4BCFA0`，当前零差异。原始零/负属性仍保持原值。
- 十六组实际活动对象序列、共 64 步：倍率安装、属性变化、重复刷新及重新回到下限；原 `4C8F20` 直接通过虚槽调用 `4C8EB0`，然后执行 `4C9100/4C9170` 和原 `4CC101..4CC19B` 刷新块，逐位比较实际物理速度、动画调用参数和两种最终倍率。
- 原独立倍率 0、0.25、1、1.5 的层次得到保留，不在 getter 之后重复钳制。
- 属性成长、公共移动控制、动作入口和恢复回归，以及格式、游戏库严格 Clippy 与工作区构建。客户端探针另跑普通 Clippy，现有个人信息模块的 `manual_is_multiple_of` 样式告警保留在日志，不改动并行 UI 工作。

最终 getter 单项比较只把保护浮点存储读取提供为明确接口；完整移动链比较执行原保护浮点解码、原物理写入及同步字段，动画设备调用为记录边界。未启动原版客户端、未做画面或真实联机验收。
