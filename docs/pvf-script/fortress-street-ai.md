# 热血八番街的受击选招、号令与破损动作

DGN 60 中有六个攻击槽要改变角色站位、命中事件或怪物生命才容易观察到。另有麦吉的槽 3 只在攻击表登记。火箭侠的九个补测槽及五个无入口槽另列在[31 槽复核](fortress-ai.md)。这里按原脚本下标从零计数。其他动作、火箭侠和弹体的证据见[热血八番街怪物](fortress-odesa.md)。

使用 Citris60 1.1.0 的 `Script.pvf` 50325，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。核对 `monster/newmonsters/cartel/westcoast/` 下表中六个目录的全部 108 份 MOB、AI、ACT，项目归档中的对应文件与原归档解包内容一致。`raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文为基址 `400000` 的十六进制虚拟地址。

## 入口与后继

| 原 MAP 行 | MOB、槽与目录 | 触发条件和后继 |
| --- | --- | --- |
| 11107 行 0 | 61303 垃圾投掷者，2，`junk_thrower` | `ai/action.ai` 在槽 0 可用时先做 10/100 的随机检查。槽 0 冷却或检查失败时导入 `RangeAction.ai`。依次匹配横向、纵向半径为 (400,15)、(200,30)、(100,90) 的区域，各自检查槽 3、1、2 的冷却。已匹配区域的技能冷却中会返回 −1。保持横距和纵距均为 60 可只命中第三档。`ShootLadder.act` 第 4 帧在相对位置 (63,0,89) 创建 8002，等级参数 40。 |
| 11103 行 5 | 56303 镜之西切夫，2，`rod_boss` | `ai/event.ai` 在本次扣血前检查 HP ≤99%、状态 0 及槽 2 的冷却。冷却为 13000 毫秒。满血时受第一击后掉血，下一次碰撞才满足 HP 条件。该树未另查 `[hit]`。`order.act` 第 2 帧检查 61300 的数量，为零时进入 CUSTOM 0。第 3 帧将 `[ETC_COMMAND] 1 1 5000` 发给查到的 61300。 |
| 11103 行 0 | 61300 热血街护卫队员，1，`rod_aradman` | 原命令值为 1，使用发送者目标，时长 5000 毫秒。护卫的 `ai/action.ai` 在命令分支检查状态 0 和槽 1 冷却，选中后由 `buff_haste.act` 第 0 帧对自身执行 `[ACTIVE STATUS] [haste] 100 50 5000 100 0`。加速持续时间与命令时间分别计时。 |
| 11118 行 4 | 56301 漫游者麦吉，1，`macgee` | `ai/event.ai` 检查 `[hit] 1`、状态 0、槽 1 可用、`get random() 0 100` 的结果 ≤50。STUCK 时不满足第一项。`Revenge.act` 第 1 帧在相对位置 (63,0,40) 以 `bullet.ptl` 创建 8005，等级参数 40。冷却为 10000 毫秒。 |
| 11113 行 0 | 61306 火箭炮塔，1，`launcher` | `ai/event.ai` 只返回 −1。正常受击进入 `damage.act`，HP ≤33% 时通过 `[SET ACTION] [ATTACK] 1 [NOW]` 请求破损动作。 |
| 11122 行 3 | 61305 坦克碉堡，1，`bunkertank` | `damage1.act` 的 HP ≤50% 条件进入破损动作。另有 99%、66%、33% 三处火焰附层判定。`damage2.act` 只有动作和声音，连续受击时两份受击动作交替。`ai/event.ai` 的返回值 2 在本 MOB 没有对应攻击槽。 |

两个破损动作的 `break.act` 均在第 0 帧执行四次 `[CHANGE ACTION FILE]`。站立换为 `brokenStay.act`。炮塔两种受击共用 `brokenDamage.act`，攻击 0 换为 `brokenAttack.act`。碉堡两种受击分别换为 `brokenDamage1.act` 与 `brokenDamage2.act`，攻击 0 换为 `brokenAttack1.act`。

麦吉的 `macgee.mob` 四个难度都使用同一组 AI。`Action.ai` 可返回的攻击下标为 0、2、4、5、7，`Event.ai` 为 1。`MovingShotUp.act` 与 `MovingShotDown.act` 都转入 6。槽 3 的 `Action/ComeIn2.act` 只声明 `ComeIn.ani`、`Smoke.ani` 和 `M_MCGEE`，MOB 没有将其登记为入场动作。普通和任务首领房均未找到转入 3 的入口，不额外安排入场攻击。

## 同版程序与回放边界

- `944751 → 7ACCE0` 进入目标回调。`7ACD89 → 545BC0` 求事件树，`7ACDAD` 调 `92B830` 后对 100 取余，与 +2FA8 比较，满足时 `7ACDC7 → 7AC3F0` 提交攻击。西切夫和麦吉的 `[intelligence]` 首项均为 90。即使随机检查未通过，`7ACDCC` 仍按事件树的非负返回值提前返回。常规受击在后续 `7ACF14 → 50A220` 执行。
- 周期选招沿用 `7AC9D1…7ACA3B` 和 `50E5BF…50E685` 的思考与冷却判断。号令从 `AEDDDF` 选取接收对象，`AEDE26…AEDE43` 用 `544B50` 读取参数并调 `7AB880`。`544DC0` 设置命令时间，`546CA7` 清除过期命令与目标。
- `4BE410 → 4C1E82` 决定常规受击反应，`4C2032` 写入受击参数。ACT 的 `[ATTACK] [NOW]` 使用 `AED61C…AED630` 和 `AED88D…AED8EE` 的控制权检查和状态 8 提交。

回放在 `crates/game/src/dungeon/battle/peer/tests/odesa/street_ai_test.rs`。四项 `odesa_street_ai_` 用例从普通难度实际 DGN 和 MAP 选取上表各行，保留原怪物等级、类型及编号。由单人控制端运行。投梯用例通过地图通行检查，在实际选中时怪物位于 (696,263)，目标位于 (636,323)。西切夫与麦吉从角色 13h 碰撞结果进入 `receive_attack`，复核同一击只能接受一次、事件截断后生命不再减少，并继续更新到护卫实际取得加速或麦吉发射子弹。炮塔和碉堡以给定伤害量进入 `apply_damage`，经过受击反应和 ACT，检查槽 1 及四次换动作。测试固定随机种子，不直接设置攻击、命令、冷却、生命或 AI 返回值。未回放玩家职业操作到碰撞框相交的上游过程，也未在此组用例验证跨设备通信和原窗口画面。

可用 `.venv/bin/python tests/test_fortress_odesa.py Odesa.test_battle -v` 复跑，入口按 `odesa_` 收集上述四项和八番街其余回放。此次专项日志为 `artifacts/fortress/ai/recheck.log`。以下时间均从建房起算，采用 20 毫秒更新间隔，记录的是指定输入下第一次观察到结果的时刻。

| 测试 | 输入 | 观察结果 |
| --- | --- | --- |
| `odesa_street_ai_ladder` | 随机种子 79，保持横纵距离各 60 | 61303 自行进入 2，3480 毫秒观察到 8002。 |
| `odesa_street_ai_order` | 随机种子 135，2000、2020 毫秒两次非 STUCK 接触 | 56303 首击掉血，第二击进入 2，护卫收到命令 1 后自行进入 1，5040 毫秒取得加速状态。 |
| `odesa_street_ai_revenge` | 随机种子 135，2000 毫秒 STUCK，2020 毫秒正常接触 | 56301 第一击没有进入攻击，第二击进入 1，2220 毫秒观察到 8005。 |
| `odesa_street_ai_broken` | 100 毫秒扣至不高于 33% 和 50%，碉堡首击若进入 Damage2 则追加一击 | 两只怪物都经过常规受击进入 1，各安装四份动作替换。 |
