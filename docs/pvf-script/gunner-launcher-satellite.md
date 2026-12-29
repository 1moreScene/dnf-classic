# 狂暴者的卫星射线与卫星定位

依据本地 Citris-60 原客户端 Script.pvf（SHA-256 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`）与 `raw-exe/DNF.exe`（`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`）。下文地址均为虚拟地址，S 和 L 分别指当前场景的静态列和等级列，从零开始。静态调用链只用于确认参数、状态和消费者，不构成实机对照。

## 学习

`skill/gunnerskill.lst` 的 54 SatelliteLaser.skl、65 RadarStuckDown.skl 普通五列均为零，在 `[second growtype maximum level]` 下标 4（男神枪手转职 2、觉醒 1）分别为 20、10。`[skill fitness second growtype]` 均列 1。Citris60-Server 的 `Rules/World/CharacterGrowthAndSkills.cs` 在 290 行按觉醒标记查第二组。主动 48 级起，每 2 级 50 SP，要求 39、45 各 5 级，物品 3037 消耗 5，联赛禁用。被动 45 级起，每 3 级 30 SP。公共学习、使用、装备和增益重算沿用角色技能表。

## 卫星射线 54

- 7028EF 开放普通地面状态，723CE7…723E21 在状态 0、11 匹配并调用 +78C(54,1,1,1)，以优先级 1 请求 10 [0,0,54,S0,S1,1,3,3]。两段均按速度来源 3，沿用 4E8AED 的投掷动作 2-1、2-2。718FFF…7190AD 按 +2CF0 挂一层 Cast1 或 Cast2。准备时控制端以 S7、S8 乘 +1ED4 再整除 1000，4F0D40 传当前位置、两速度和零半径。4F6002 检查 FCD95C CNGunner，4F603A…4F6050 用 GunnerAimPointMark.ani 和 4BA080(1)。语音 GN_SBEAM、SATELLITE_CALL。70C423…70C453 撤当前层，准备中断走 70C5CA…70C5DB → 4E47E0。正常出手的 7191D4 调 4E48A0 取点并关闭准星。
- 719195…71933A 仅控制端创建 22211，方向 4，构造参数 L2 为毫秒。两次 4D9B00 取固定伤害 L0、L1 后各过 705590，再经 C5C294 截断。附加数据按小端依次为两项 32 位伤害、16 位 S2、8 位 S3、16 位 S4/S5/S6。6FF240 查活动的 +34F0，非零再附取负单精度命中修正。控制端发 15，接收端按 94500B 的定点对象格式消费，13、17 仍沿用公共命中与注销。接收校验属于本项目。转职状态、装备与决斗场由技能实例提供，地下城和决斗场的一级伤害列分别为 2071/828 与 1188/238。
- 工厂 5F7F90 的虚表 D6A69C 为 CNSateLaserManager，680810 从 `data/skill/gunner.sd` 查 `sl set direction term` 和 `sl set target term`，关闭 +214 停顿。+374 → 680610…680801 安装攻击、B2FA40(S2,-1,0,1) 和射线数，按原预警动作时长乘 100 除以 S4 设 ADE170 速度。+194 → 681200 在 0、2、3 按首次更新和 ANI 完成依次切到 2、3、4。+238 → 681810 依次选择 OBJ 主体、额外 0、额外 1。2 挂 Warning，3 创建独立 Crash、CrashDust 与 S3 份 CNSateLaser，无额外攻击体。681D43 调技能的 5609F0 震屏，681D50 播 SATELLITE_FIRE。4 取 SateLaser.ptl，按序号乘 360 整除 S3 设置相位，6819B3 启动声组 10000。681328…681370 每次定时器触发重置唯一攻击历史，第一轮改用持续伤害。寿命从状态 3 开始，末 500 毫秒淡出并停循环声，+170 注销。680BA0 处理目标、预警、射线与声音的解绑。
- 6812A0…681323 在 PTL 变化时间到达后才检查方向。680D50 仅控制端按 4FB700、活动对象、死亡和受击门选取敌人。408580 距离减去目标最大 HP 乘 SD 的 `sl hp max distance bonus` 再除以 A4ADD0 的场景基数。原 680D69 在重选前清空目标，680E51 比较的是本轮已选对象，不能额外给上一轮目标加权。6802D0 以两轴位移绝对值乘 1000 整除 S5、S6 的较大者为时间，522130 写回两轴速度。
- 681EC0 构造 CNSateLaser，虚表 DC2AC4。681630 载入 SateLaser、Tile、Floor、Spark 与 Burn.ptl，680F10 按画面高度向上重复 Tile。680920 用 DC27E8、DC27EC 的 43、41 计算偏移，680A80 切阶段并挂卸 Floor、Spark。6814D0 在阶段 1 用发射器产生 BurnDodge 并附 Burn。681375…6814B0 读 SD 的起止透明度和比例，消失时只收窄横向。未见 4BA080 改写这些光束，也未见使用 SateLaserDisappearDust.ani 的入口，不为 MoveDust.img 添图。

## 卫星定位 65

70B1DD…70B350 在技能生效时安装 S0 与 CNRadarStuckDown（72B610，虚表 DD680C / DD67E0），失去等级时解除。72B680 存 L1、L2、L3、−L0×0.1。5D3DD0 过滤非敌方及死亡，5D3E40…5D3F12 以朝向为正，前方 X 在 [L1,L2]，纵向偏差不大于 L3 整除 2，两端均包含，未读取 Z。5D4090…5D4123 构造 0x27 类型变化，实际修改第 27 项回避率，系数 DD38A0 为 10，类别 0x1F。5D3F20 按目标、来源和类别解除，5D4030 比较同类数值。7053F6…70557A 在前方 S0 内另向 A44130 提交敌人位置，按是否已进入范围选择颜色。这是独立的显示扫描，S0 不决定减益范围。

### 同类覆盖与显示

- 72B610 → 5E43C0 → 5E4340 → 578430 首次立即扫描，之后间隔 250 毫秒。57817C…5781E7 按类别和来源判重，只有扫描时才可能替换已有附加。5D406B 比较受体旧值和新来源 +18 的值，旧值小于等于新值则保留旧附加。5D40DE 只在写入受体时乘 10，5B3D30…5B3D98 将该浮点数作为第 27 项的加算值保存。因此，一级来源附加 −5 后，另一个二级来源比较时用的是 −1，保留 −5。来源离开后按扫描时间重新接管。项目的 `AuraChanges` 让单项附加共用已有的来源、退出和替换处理。
- 5B440C…5B4475 构造 0x27 时实例化 `Character/Gunner/Effect/Animation/RadarStuckDown.ani`。5B2119…5B2179 比较本地控制者及附加来源的 +1D0 队伍，5B2958…5B296A 从受体坐标扣除 +F0 的高度。见 [怪物高度](monster-height.md)。
- 7053F6…70557A 的名字扫描按每帧更新。受影响时 ARGB 为 FFD200FF，其余为 FF0000FF。A44130…A4426E 调 A4BDC1、BB1B10(3) 使用 `interface/base.img`。原版横向判据为 X 小于 −20 或大于等于 660，纵向为 0 至 479。两侧箭头使用帧 88、90，坐标为 (12 或 619, Y−70)。名字放在 (24 或 545, Y−67)，A4C977…A4C9C1 设置宽 72、左或右对齐、单行和描边。宽屏实现使用 `ScreenView` 的最终左右边界保留相同边距。基础图集的来源见 [组队](../resources/party.md)。

- 5B0470 的表项 5B16D4 指向 5B0932。5B0956 把百分比写入 +1D8，5B0961…5B097D 把加算值截断后写入 +150。4BD0F4…4BD136 在每次命中先乘倍率、截断，再乘以 0.1 转为回避率。角色通过 `apply_status`，怪物通过 `Monster::modified("[stuck resistance]")` 读取同一类变化。`gunner_launcher_satellite_radar_hit` 对两个房间副本的真实怪物检查 `stuck_chance`，并将测试输入 5 改为 15 检查回避率差值。

### 卫星射线的场景与绘制

- 680D50 调 A4ADD0 取场景基准。A4AEF1…A4AF98 在场景 3、10 按 DGN +B8 等级索引 114D7C8 的第零张表，记录步长 0xC0，字段偏移 +8，90B61B…90B65B 装入第 5 列。复用 [怪物血条](../resources/monster-health.md) 的 `Battle.gauge_reference_hp`。场景 4、6、7、9 查本机角色最大 HP，A4AFB0 的未登记场景返回 100。
- 6802D0 经 4A8E70 区分控制端，+D0、+D4 为 408520、408550。680421、680432 调 522130 按阈值更新两轴，5228A0 产生物件 04，942B3D → 520F60 应用物理数据。游戏中通过 `collect_native_motion` 和 `receive_native_motion` 走同一套控制席与房间检查。22211 使用定点创建参数，进入移动后由父物件同步普通物理，子光柱的 PTL 只用于图形。
- `SateLaser.atk` 选择物理、光属性、攻击敌人和 ELECTRIC_HIT。初击和持续期分别使用 `SateLaserCrashFloor.ani`、`SateLaserMove.ani` 内的攻击框。681C6A…681C9D 用光柱总数除以三的余数减一作为所有子光柱的 Y 偏移。681015…68118E 在 SateLaser 和 Tile 的第七帧结束后以 AD8720、AD6F00(1) 将剩余时间移到帧 1 起点。两者的 300 毫秒首帧只播一次，其余六帧各 100 毫秒。6814D0…6815FD 的 BurnDodge 由 `SateLaserBurn.ptl` 产生，+104 把 Burn 作为附层。680EB0 启动组零 SIZZLE_LOOP，680AD8 在收束时停止。68148E 同时停止组 10000 的 SATELLITE_LOOP，68149C 播放 SATELLITE_BEAM_FADEOUT。项目将重叠的子光柱循环声归并至父物件上的同一组。
- 214 份 AIC 中有 42 份 job 2。按 `Profile` 和 `Battle` 的列宽核对 `[skill]`、`[quick skill]` 和 `[custom skill level]`，均未列 54 或 65。未把测试注入的玩家技能当作 APC 自然触发证据。脚本清单在 `dnf-client/gunner-launcher-resources.json`，准星图共用房间已挂载的 `dungeon-monster-objects-resources.json`。

## 验证边界

`tests/test_gunner_launcher_satellite.py` 核对觉醒上限、脚本数据、AIC 和实际资源包。隔离 x86 测试执行 5D3E40 的 800 个矩形与朝向组合、6802E6…680415 的 25 个速度组合、5D4030 的 20 个同类比较组合和 5B0470 → 4BD0F4 的 40 个回避率组合。位置、方向、字段读写和 +A0 状态接口使用测试输入，速度测试止于写入 522130 前，回避率测试止于 4BD139。七项 Python 测试通过。独立复核另将上述 20 份脚本及 5 份共用准星脚本与本地 Citris-60 逐字节比较。

游戏层测试前缀 `gunner_launcher_satellite_` 覆盖等级与脚本变更、决斗场、潜能爆发、准星移动、中断、换房、双端 05 和 15、控制端 04、房间内 13 与 17 及重叠区域。客户端 `gunner_launcher_satellite_touch` 与 `launcher_satellite_radar_edges` 在 854×480 检查触点、方向、光柱收束、名字和局部重绘，并可通过 `DNF_LAUNCHER_TOUCH_FRAMES` 留存卫星射线画面。这里只列出测试范围，是否执行通过以本次联合构建记录为准。尚未进行真机触控、跨设备通信、原版逐帧与混音对照。
