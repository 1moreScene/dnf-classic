# 消耗品使用特效、召唤和通关经验

按 2026 年 12 月 17 日的[逐编号清单](items/consumables.tsv)统计，普通地下城共开放 168 / 377，其中[恢复](consumables.md) 109 个。本次调查以下 73 个编号，59 个可使用，14 个被原版限制拦截。剩余 209 个未开放编号中，195 个尚未接入，14 个保留下面的限制。两个兼有恢复的召唤编号都已过期，未重复计算。

| 声明 | 已登记 | 可用 | 过期或禁用 |
| --- | ---: | ---: | --- |
| [monster summons] | 25 | 16 | 7378 至 7384、7443、7444 |
| [summon apc] | 31 | 30 | 7607 |
| [summon npc] | 1 | 1 | 无 |
| [exp bonus rate] | 16 | 12 | 7377 同时禁用及过期，7429、7440 禁用，7544 过期 |

样本为本地 Citris-60，Script.pvf 版本 50325，raw-exe/DNF.exe 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。以下均为十六进制 VA。[证据文件](evidence/consumables.json)的 ranges 用左闭右开区间及 SHA-256，constants 记录表项，server 记录另行参考的 Citris60-Server 源文件摘要。

## 恢复类特效复核

`59595B` 的跳转表和 `595A1C` 的普通物品路径未发现 1019、1074 有独立发射函数。`47EC02` 的 +138 通过 `456850 → 93B340` 分配对象，通过虚表 `D1CC10 / D1CC14` 加载模板。`456960` 保存归属，`48037F` 释放。初始化模板本身不能证明发射粒子。

`47F25A` 按解除编号分流。0 至 17 经 `47F266 → 482750 → 5BAEF0`，18、19 跳到 `47F51B`。小世界仪、大世界仪和南瓜糖果的 `all` 为 19。没有给这三项强加指定异常解除的粒子。南瓜糖果的 HP、MP 效果仍各自生效。Python 直接运行该分支的原始指令验证 17、18、19。

## 共同入口和材料

右键和快捷键沿用 `48A400 → 489040`、频道命令 47、成功回复与库存通知 14。`8D9D93` 将 [disable] 对应的可用标志清零。`8D9B28` 反复读两整数并写入 +224。客户端与频道从同一份物品规则生成扣除清单。频道重查槽、数量、到期时间和共享冷却，扣料及角色计时在同一事务提交。无限消耗品保留本体。兑换用的 [need material] 单独解析，涉及该声明的本批三件均已禁用或过期。

7 个无限召唤编号有 [consume item]。另一个 1125 在 STK 中缺少该字段。原版 `stackable/stackable.kor.str` 和 `Strings/stackable.txt` 的 explain_1125 同时写明消耗一枚白色小晶块。调研脚本逐项核对两份名称、数量和唯一注册编号，生成 [材料记录](../../crates/pvf/src/equipment/described_costs.rs)。只在缺少字段且编号及原文 CRC32 一致时补充 3034 × 1。此处采用两份官方说明的约定，未找到 EXE 独立扣料函数，不能据此推断其他物品。

[expiration date] 为绝对秒数，[usable period] 为获得后天数，取所有有效截止时间的最早值。登录清理、库存使用和地下城发放检查相应期限。其他类型不因新分支获得使用资格。

## 召唤链

- `8D995E / 8D99BE / 8D9A1E` 分别读取 MOB、APC 和 NPC。`47FA1D → 47D390`、`47FAB1 → 47D540` 经控制者的 +2DC / +2E0 进入 `4FAB70 / 4F8420`。等级两端都是 −1 时取角色等级，否则使用随机值模 99 后按 100 线性插值。以前方 75 作为目标，沿用 [召唤阵和战斗对象](ai-act.md) 的方式 2、持续时间、碰撞修正与控制权。第五列保留原值，未证实其用途，每次调用只建立一项。
- `4C6BB0 → 945A97` 的 18h 先确认使用者。队员按声明等待召唤阵和 16h 或 2Eh，核对来源、等级区间和实际对象号。战斗安装、敌我筛选、命中、死亡与移除复用已有 MOB 和 APC。频道在本房间记录消耗成功的 APC 声明，校验 2Eh 后登记其击杀归属，换房清空。
- `47FAD6 → 4F86A0 → 4F85E0` 从角色前方 100 发送 39h，正文依次为 NPC 编号、对象号、朝向和三个有符号短坐标。`946BD8 → 94546D` 经 `4A4A50 → 4A4DC0 → 4A4630` 实例化，`51E7F0` 分配 22h 域编号，`94554F` 校正位置。该路径没有战斗命中。`8FA711` 读 [field animation]，`4A2600 / 4A39BA` 控制一秒淡入。`4A47CC → AD8030 → AD61F0` 取首帧上沿，`4A2F7A / 4A2FEF` 取场地名及高度。2600154 的中文说明明确五分钟，与其冷却 300000 毫秒相符。项目采用该时长，到期或离开房间清理。未证实 EXE 对 NPC 生存时钟的具体取值和碰撞尺寸来源。实现范围为场地召唤，未接入商店交易、修理或 NPC 语音。

## 经验药

`8D8A00` 读四个维持位，`8D8A92` 读倍率。[stat change duration] 提供毫秒和 myself。当前可用模板共享 99 组，第三个维持位开启。频道以角色、物品、种类保存截止秒数。`437093 / 437127` 接收通知 185 和 188，各为一字节数量及若干组编号、剩余秒数。`D20D94 → 47FDF0` 恢复增益，`47E3D9 / 47E42D` 到期清除，`47E530 / 480005 → A562F0` 将 5Dh 加入状态栏。`A4F9B0` 绘制，`9E89A0 → 47DCE0` 逐项以单精度累加，悬停使用 A46Bh 词条。

Citris60-Server 的 `CharacterStore.ItemLocksAndTimed.cs` 176、252 和 `ServerSession.CofTimedAndPremium.cs` 120 提供持久化及个人倍率依据。`SettlementHandler.cs` 367、420、516 和 `ExperienceAndFatigueRules.cs` 479 至 531 只给本人通关基础值乘倍率，按双精度计算再截断，未给击杀或其他奖励加倍。`DropAndLootRules.cs` 1090 及 `42BC8A..42BE90` 对应通知 35。项目沿用已有 46 字节头，偏移 22 写入物品经验，偏移 34 保持匹配频道奖励。显示和入账只计一次。

## 复核

在项目根目录使用 Python 及本机原始材料。资源工具只重封缺少的 19 项 IMG，另带 NPC 词条表，原 PVF 不变。

```powershell
$env:PYTHONPATH = "tools;tests"
python tools/consumable_research.py
python tools/item_summon_resources.py
cargo build --offline -p dnf-client -p dnf-server -p dnf-tools
python -m unittest test_item_summon test_consumable_recovery test_dungeon_battle.DungeonBattle.test_replay_settlement -v
```

测试覆盖逐项建房与离屏绘制、快捷键、同伴使用与 NPC 重放、临时数据库扣料、登录时过期、重登计时及换图通关。离屏测试只抽取实际渲染帧，未覆盖所有 AI 动作，未用两台客户端进行完整联机对局。
