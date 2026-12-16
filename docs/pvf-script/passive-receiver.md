# 被动对象的目标保存、受击条件与动画读取

本轮沿用 [ACT 场景判断](passive-room.md)的对象集合和联机控制权。所有地址均为本地 32 位映像的十六进制虚地址。[证据清单](evidence/passive-lifecycle-exe.json)由 [Python 脚本](../../tools/passive_lifecycle_evidence.py)提取，参数 `--check` 比较映像、归档、中继源码及指令区间的摘要。

| 输入 | SHA-256 |
|---|---|
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| dnf-client/Script.pvf 50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| Citris60-Server 的 Net/PeerRelayServer.cs | `d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13` |

## 选择、保存与行为顺序

`AE4FA0`、`AE5320`、`AE5820` 分别遍历一般、受击、命中触发器。三条入口都在遇到行为时使用当时的候选集合。比如 `divol_down.act` 在第一次 DO BEHAVIOR 之后再次 WHICH，再把另一条行为交给筛出的对象。执行端按声明顺序穿插选择、过滤、保存和行为。后续重新选择不会覆盖已经发出的行为。单次调度中对坐标、HP 等的修改仍在命令交付时应用，同一轮先写后查的所有分支尚未与原程序逐项对照。

| 声明 | 解析和读取 |
|---|---|
| `[WHICH] [TARGET]` | `AFAD45` 生成 WHICH 参数 4。`AFE1A8..AFE2D5` 查询动作来源的 AI 目标。当前 OBJ 没有选敌器。 |
| `[DO BEHAVIOR] [TARGET] n` | `AFA891..AFA8B7` 写接收者编号 1。`AFDBF2..AFDD42` 遍历当前候选，对应类型经 `7AB3F0`、怪物虚函数或 `4CD6B0` 取已有 AI 目标。没有目标时不产生接收者。 |
| `[SUMMON MASTER]` | `AFDDE5..AFDF2F` 对每个候选取父对象。对怪物与 AI 角色调用 +37C，对 OBJ 调用 +198。WHICH 则按来源查父对象。 |
| `[LAST ATTACKER]`、`[LAST ATTACKSUCCESS]`、`[CHARACTER ATTACKSUCCESS]` | `AFDD42..AFDDE5` 依次使用 +80、+84、带角色类型检查的 +84。命中时 `AE585F` 写 +84，`AE58DE` 把 +7C 的来源放入初始集合。 |
| `[SAVE TARGET OBJECT] n` | `AFBE81..AFBFBE` 读到整数直接写 6，与 `[CHECKUP OBJECT]` 同义。若指定 TARGET、SUMMON MASTER、LAST ATTACKER、LAST ATTACKSUCCESS 或 CHARACTER ATTACKSUCCESS，按上述接收者规则查找，再读取槽号。 |
| `[LOAD TARGET] n` | `AFE840` 的 WHICH 查来源，`AFDF6C` 的 DO BEHAVIOR 分别查每个候选的槽位。可用的槽表来自房间现有 OBJ。 |

`AFE990 → AFEB6C` 与 `AFED17 → AFED41` 只保存第一个有效结果。空集合保留原值。对象的 +14C 容器通过 `4A86C0` 新增或覆盖，`4A8220` 按键查询，换动作保留。`4FEAFD → 4A8780..4A87BF` 删除离场对象的所有引用。自身使用当前槽位，其他实例使用本帧快照。外部离场仍有[相邻快照的限制](passive-room.md)。

`AFD5A0..AFD5EA` 检查接收者非空、来源存活和控制权。只有网络身份齐备才发 33，`946928..946A74` 在接收端按动作、触发器、行为和目标身份回放。验证候选域只读取本条行为之前的选择指令。保存操作没有新增网络字段，接收端无法重建仅由控制端写入的槽内容，按房间身份、静态选择规则和接收者数量核对。[现有召唤物的独立身份](passive-playback.md)由控制端分配。没有接入自动选敌器。

### 48076 的束缚

`passiveobject.lst` 指向 `ActionObject/Common/ThrowWebAttack.obj`。工厂分配返回到 `610BEA`，普通 OBJ 虚表为 `D4CB04`。原命中入口中，普通 OBJ 经接收者 1 得到空列表，接收者 4 则取实际命中对象。之前将两者合用时额外交付了 ACT 状态。本轮分开以下两份声明。

- `ThrowWebAttack.atk` 的 `[active status]` 为 hold，概率 50、等级 60、时长 3000 毫秒。沿用角色的状态概率与抗性计算。
- `ThrowWeb.act` 的 `[ACTIVE STATUS]` 为 hold，概率 100、等级 20、时长 3000 毫秒。行为用 `[TARGET]`。普通 OBJ 不会追加这条状态。另以显式 AI 目标验证该行为能指向与命中对象不同的角色。

## 受击、位置与速度

- `AFBCE0..AFBE3B` 解析 `[IS PHYSICAL DAMAGE]`、`[IS MAGICAL DAMAGE]`、`[IS ABSOLUTE DAMAGE]` 和 `[IS FIRE DAMAGE]`、`[IS WATER DAMAGE]`、`[IS DARK DAMAGE]`、`[IS LIGHT DAMAGE]`、`[IS NONE DAMAGE]`。被动对象受击入口 `4AC520` 在 HP 上限为正、未出现 STUCK、来源满足控制权时走伤害计算，随后 `4AC6BE → 4FB830 → 4FBA4C` 进入当前 ACT 的 `AE5320`。还存在 +128 的另一动作回调。
- `AE55D8..AE574A` 对空攻击者跳过检查。已知攻击者取不到攻击信息时不通过。类型查攻击者 +1A8 返回结构的 +18。元素查 `472480 → 936650`，四项可以同时存在，无属性要求四项均空。和状态解除一样，检查的是本次攻击属性，未重新计算角色强化与抗性。
- `damage_from` 读取既有房间快照的角色或 OBJ 攻击。已结算的伤害、动作命令、子对象创建和销毁共用已有入口。`throwitem/action/redoil.act` 受到混合火暗攻击后创建 9110 并销毁。此验证从传入伤害开始，尚未覆盖普通角色攻击任意 OBJ 的自动碰撞派发、全套伤害计算及其跨机 HP 同步。召唤物没有独立的攻击信息。
- `[IS INDEX]` 的整数向量由 `AFB291..AFB2DF` 连续调用 `89B170`，遇到第一个非整数时已消耗该标记。当前归档使用 `[/IS INDEX]` 和 `[/INDEX]`。两种写法均由 `AFF849` 比较怪物或 OBJ 编号。
- `AFB21B..AFB26F` 为 `[IS BACKPOS]` 写 1，为 `[IS FRONTPOS]` 写 0。`AFF78D → 408680` 在来源朝右且候选 X 较小，或来源朝左且候选 X 较大时返回 1。`AFF793` 在返回值与参数**相等时移除**。因而同 X 只通过 BACKPOS，左右两侧也按原指令实际保留结果处理。
- `AFA63C..AFA73E` 读取 `[XSPEED]`、`[YSPEED]`、`[ZSPEED]`、比较符和整数。指令 2、3、4 在 `AFEEDF..AFF1BC` 分别调用控制器的 +8 取得三个分量，`58C700` 进行单精度比较。角色使用物理轴，OBJ 使用当前运动速度。召唤物的运动轴和跳出分支见[播放与回收](passive-playback.md)。实际 `silkhatcard_over.act` 从高度 80 开始沿 Z 轴上升，达到 130 后反向，下降到 80 时停止。

## ANI 播放与归档校验

`ADE11D` 调用 `ADB420`。`ADC0E4` 读有符号两字节的 LOOP END，`ADC12F` 前进两字节。`ADC154` 判断声明帧数，读完后 `ADC171` 返回成功。用 `namgyu_blue/animation/start_pointmark.ani` 的最后四字节 `9F 86 01 00` 实测，循环次数为 -31073，最后两个字节未读取。

[播放入口](../../crates/pvf/src/ani.rs)和[归档校验](ani.md)共享解码。OBJ 主动画、附加动画、粒子、召唤和客户端播放使用声明帧。严格读取器继续报告尾字节，重编码仍需严格解析。播放时遇到无效索引、截断或不支持的区段仍报错。此处没有把循环次数改读为四字节。

## 复核与范围

[原指令探针](../../tests/reference_passive_receiver.py)沿用固定映像，替换分配、外部网络接口、坐标与速度存储、类型转换、元素节点迭代器、保存写入记录或析构。[对象探针](../../crates/game/examples/object_lifecycle/receiver.rs)使用原 PVF、独立实例、构造的攻击与候选集合。[Python 对照](../../tests/test_object_lifecycle.py)检查普通 OBJ 接收者、八项伤害条件、速度与位置的边界和动画最后一帧。联机回环沿用 8854 → 30389，未模拟跨机延迟或独立召唤 AI。

## 历次扫描

最新统计及播放语义见[播放、创建与回收](passive-playback.md)。以下保留接入受击和目标保存时的统计。

[逐文件清单](generated/object-gaps.json)共 4,044 个 OBJ。ACT 编译从 6,296 增至 6,383，OBJ 定义从 3,717 增至 3,763，一秒推进从 3,716 增至 3,762。按上次推进的首个诊断分类，新增通过的 46 份中有 16 份 ANI、8 份索引列表、7 份带 TARGET 的保存、5 份省略选择器的保存、6 份受击属性、2 份 ZSPEED、1 份 IS FRONTPOS 和 1 份非命中事件上的 TARGET。没有原先通过后本轮失败的文件。另有 13 份遇到后续诊断，仍计入未通过的 282 份。

剩余首个诊断包括 44 份 PVF 缺失引用、28 份 ANI、12 份 IS IN POS、11 份 PLAYER、10 份 JUMP OUT 和 10 份 SEND MESSAGE。现有 6 个动作表诊断仍保留。通过一秒推进不保证全部条件、状态效果、循环时长、特殊碰撞和专用对象都已验证。

- 同映像检索尚未定位 `[PULL APPENDAGE EX]`、`[LANDTYPE APPENDAGE]`、`[INFECTION APPENDAGE]`、`[TERROR APPENDAGE]`、`[DARKSCALP APPENDAGE]`、`[REMOVE ACTIVE STATUS]`、`[IS IN POS]` 和 `[PLAYER]` 的完整 ACT 入口。按包含方括号的完整标签，在原始文件字节中分别忽略 ASCII 大小写检索 ASCII 与 UTF-16LE，以上八项均为零处。作为对照，`[PULL APPENDAGE]` 与 `[IS FIRE DAMAGE]` 均可找到一个 UTF-16LE 常量。常量缺失本身不能证明原版没有关联机制。未用名称相近的机制代行。详细进度见[附加状态和碰撞](passive-effects.md)。
- `[FIX DIRECTION] [NEUTRAL]` 在 `AF5257` 写入 4，`[RANDOM]` 在 `AF527D` 写入 5。`AEB98F` 读取方向，`AEBA7F` 和 `4FA572` 传入创建参数与方向字节。[后续方向验证](passive-playback.md)区分了无 PTL 的方向原值、展开放置时的翻转和已初始化的对象朝向。
- 地图原生怪物和出生表、机关、陷阱、地图事件、可破坏物、NPC、AI 仇恨与选敌仍在接入范围外。召唤物已增加网络身份，独立战斗仍待核对。
