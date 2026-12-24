# 末动作中的怪物召唤

从项目根目录运行 `python tools/audit_death_actions.py`，读取 Citris-60 的 `dnf-client/Script.pvf`（50325，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`）及同目录 Strings。输出含完整脚本路径和 MAP 摆放次数。

公共执行入口、联机顺序和核验命令见[末动作的创建、召唤和回收](last-action.md)。骑士的倒计时和过门条件见[蠕动之城](avengers.md)。

## 先区分市政厅和被动对象

堕落的盗贼（DGN 50）格子 (2,1) 指定 MAP **6206**，`map/map.lst` 指向 `map/astraythief/n6202.map`。该图的三条固定普通怪物记录分别为疯狂盗匪 1069 两只和被诅咒的市政厅 1093 一座，市政厅坐标 (875,151,0)。`monster/cityhallgate/cityhallgate.mob` 有 `[fixture]`、`[etc motion]` 和 `[int data]`，没有 `[last action]`。下表的末动作统计不包含这条原生怪物逻辑。地图特殊物件预置的箱内怪物也另行处理。

## 末动作脚本路径

7568 份 ACT 共有 383 条 `[SUMMON MONSTER]` 声明。沿登记的 656 个 MOB 和 2254 个 OBJ 编号查找，44 个 MOB、46 个 OBJ 有非空 `[last action]`。另查 184 个非空 MOB `[down action]`，未发现连到召唤的路径。表中帧号从零计，地图次数是静态摆放量。

| 地下城与 MAP | 来源 | 脚本声明 |
|---|---|---|
| 利库天井 42，9001 两台、9005 四台 | 哥布林投石车 8104 | `snowcatapult.obj` 的 `action/last.act` 第 1 帧在 (20,0,60) 偏移处召唤 41 级哥布林投石车指挥官 56705，队伍 100，随后销毁。9005 另有一只开场摆放的 56705 |
| 诺伊佩拉 1502，7106 一只 | 狂乱的伪装者 56408 | `mummy_ghost/action/die.act` 第 14 帧检查场上有 61004 时创建 8858，其基本 ACT 第 0 帧召唤 60 级狂乱的伪装者 61423 |
| 诺伊佩拉 1502，7104 六只 | 不灭的伪装者 61000 | `mummy_basic/action/die.act` 第 15 帧创建 8255。暴戾搜捕团祭司诺比斯 56801 施法时要求范围内的 8255 召唤 58 级 61000 |
| 蠕动之城 63，16205 各一只 | 复仇骑士阿克图 61347、复仇骑士迪斯弗列 61348、复仇骑士莫盖拉 61349 | 各自 `action/last.act` 第 0 帧分别创建 8075、8076、8077，子对象 `action/body.act` 第 10 帧召唤原编号的 60 级怪物 |
| 无直接摆放 | 8090 | `_firewitch/ador/body.obj` 为追踪投射物，动画结束销毁。`action/destroy.act` 第 0 帧有距离及数量条件，召唤亚德炎 601。此项不能算作击杀建筑 |

## 诺伊佩拉的两个触发条件

本地 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。在原指令测试中，56801、61000、56408、61004、61423 均由 `7C22C0 → 7C898A → 7ACF30` 分派给 CNAIMonster。

**7104 的尸体要等祭司施法。** 六只 61000 与一名 56801 在同一张 MAP。8255 的基本动作 `disguisersommoner.act` 没有触发器，主体 ANI 单帧循环。行为 0 声明了 61000、等级 58、队伍 100、原位召唤、无召唤阵和销毁。调用来自 `monster/newmonsters/grim_priest/grimpriest_nubelus/` 下的三个脚本。

1. `ai/action.ai` 先调用 `number of in attack area()`。由 `aicharacter/operatingvalue.lst` 查得 `all` 为 100，`passive object` 为 3。`53BB92` 枚举场上对象，`53A6E0` 检查前 150、后 10、上 25、下 25 的矩形。存在编号 8255 且动作 0 未冷却时优先施法，否则按脚本的冷却分支选招。
2. 动作 1 的 `action/dash.act` 在冲刺期间检查距离不超过 150 的 8255，至少一个时立即切到动作 0。动作 0 的 `action/casting.act` 在第 5 帧重新查找范围内的所有 8255。`AFF6A1` 取对象距离，`AFF6DE` 的虚表 +8 使用平面距离。此处与选招的矩形范围分开计算。
3. `[DIRECT DO BEHAVIOR] [CHECKUP OBJECT] 0` 调用施法 ACT 的行为 0，随后 `[SEND DO BEHAVIOR] [CHECKUP OBJECT] 0` 使用接收对象自己的行为表。`AED095..AED0BC` 取当前 ACT，压入触发器 -1，调用 `AFD450`。`AFD461 → 4A8E70` 检查接收对象控制权，`AFD497` 开始写入可靠类型 2 的 33h，触发器号 FFFF，目标是接收对象自身。Rust 的 `battle/ai.rs` 为 AI 保留来源死亡后仍存在的 OBJ，`battle/act.rs` 与 `battle/revival_actors.rs` 按动作帧选取目标，复用被动对象行为队列。

冲刺的 `[ON MOVE COLLISION]` 内另有 `[AXIS INDEX] 0`，X 轴受阻时关闭计时触发器并立刻回到站立。`AFBE41..AFBE7C` 读取一个整数并登记 2Fh。移动受阻从 `520F08` 经 CNAIMonster 的 +288、`4C8A70`、`4F9130` 到 `AE73A0`。`AE73FD` 默认启用 X、Y，`AE74E6` 按 0、1、2 仅保留对应的 X、Y、Z 轴，`AE7588` 检查实际碰撞轴，`AE760C` 派发行为。测试用原指令覆盖四种掩码与三个输入轴，Rust 的怪物 ACT 接入平面移动，未据此推断普通投射物的落地处理。

**7106 只检查小规模异次元裂缝 61004。** `mummy_ghost/action/die.act` 在第 14 帧由 `[WHICH] [MONSTER]` 选择怪物，`[IS INDEX]` 保留 61004，`[CHECKED NO] [>] 0` 通过才对 `[ME]` 做一次行为 0，按偏移 (0,0,3) 创建 8858。多个匹配目标也只创建一次。筛选、计数和目标分派分别见 `AFF849`、`AE509E..AE50FA`、`AFDB50` 及[被动对象目标与行为](passive-lifecycle.md)。

运行 `PYTHONPATH=tools:tests python -m unittest test_revival_actors`。原指令测试隔离网络写入，检查模板分派和受控、非受控对象的 33h 请求。Rust 部分使用实际 MAP 和 ACT 检查选招方向、冲刺转施法、距离边界及裂缝数量。两套独立房间从确认 61000 死亡开始，等待 8255 实际生成，再指定第二席控制的祭司施法。通过 NUDPCore 重复投递数据报，验证只有第一席的 8255 发送行为请求且两端各复活一次，消息顺序为 15h、33h、16h、17h。未在原客户端实测联机时序。

**本次接入范围**覆盖上述末动作及其复活条件。祭司的 `[HP APPENDAGE]` 和隐藏动作的 `[REMOVE CATEGORY]` 后续已接入公共动作执行，证据、样本和限制见[精英怪和领主的攻击动作](monster-attacks.md)。

## 证据范围

- 扫描按固定 `[INDEX]` 递归展开 `[CREATE PASSIVEOBJECT]` 引用的 OBJ 内各 ACT。结果表示声明可达，不判定条件成败、外部触发、派生类分派、控制端发包或实机效果。地图统计按 1354 份登记 MAP 的普通、条件怪物及普通、特殊被动对象主体读取，不含箱内条目。编号 50000 为非文件项。
- 原档有 10 个 OBJ 登记路径无对应文件，脚本逐项列出。8835 的末动作 `obstacle_tong_throw.act` 缺失，61804 的倒地动作引用未登记的 OBJ 8885，无法继续追踪。普通攻击、定时孵化及存活期间触发的召唤不在本表内。
