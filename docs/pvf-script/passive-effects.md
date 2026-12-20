# 被动对象的附加状态、牵引、强制位移与碰撞

证据来自本地 Citris-60。下文地址均为十六进制虚地址。原始字节范围和直接调用见[复核清单](evidence/passive-lifecycle-exe.json)，生成脚本为 [passive_lifecycle_evidence.py](../../tools/passive_lifecycle_evidence.py)。对象创建、席位与收发入口见[联机生命周期](passive-lifecycle.md)。

| 输入 | SHA-256 |
|---|---|
| raw-exe/DNF.exe | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| dnf-client/Script.pvf 50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| Citris60-Server 的 Net/PeerRelayServer.cs | `d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13` |

## 接收者和控制权

ACT 经 `AE4FA0` 或 `AE5820` 选择对象，`AFDB50` 解析行为接收者。`AE59E4 → AE5B00` 还会继续处理同一命中触发器后面的指令。`monster/frenken/action/body.act` 先对自己请求销毁，再选择最后命中者。实现先派发该触发器的剩余行为，再回收来源。跨对象行为保留发出时的位置、朝向和实例身份。`[DIM]` 写入源动作变量表，按目标转发的附加效果不会把变量写到受体。

| 接收者 | 实际消费范围 |
|---|---|
| 现有角色 | 属性与装备、光环一起重算，疾病走 HP 请求，牵引和强制位移写物理轴。状态九、四和零走公共状态队列。受击框开关参与本地普通命中与对端检查 |
| 仍由 ACT 独立管理的 MOB、APC（[装备召唤另列](equipment-combat.md)） | 接收附加记录、删除、到期、接触传染、牵引、直接位置和受击开关。碰撞尺寸取 MOB 声明或 APC 的 CHR。召唤物可由待机进入跳出或指定攻击动作，未建立完整独立战斗属性、HP、受击和倒地执行器，疾病数值和能力变化尚不能结算为召唤物战斗结果 |
| 普通 OBJ | 可作行为来源、牵引锚点和 MOVE ME 的移动方，可接受受击框开关及碰撞事件。`AEF4A4`、`AEFFB3`、`AEF97B` 的活动对象类型门限制受体，普通 OBJ 没有 IRDActiveObject 的附加对象表 |

`AFD450 → 946928` 传递 0x33 的源动作、触发器、行为和已选目标。角色控制端提交 HP、状态与位移，沿用 0x0C、0x05 和已有 MOTION。接收端不重抽角色目标、不回发请求。`4AB741` 的销毁沿用 0x17。中继只转发消息。收到 0x16 或 0x2E 并完成身份登记的召唤物参与 0x33 的目标查找。未登记的召唤阵不作为独立角色。对象集合按房间重建，受体跨房间清除附加记录，重置受击门并解除强制位置。

## 附加对象

| 标签 | 读取与运行 |
|---|---|
| `[APPENDAGE]` | `AF7B9B..AF7D07` 读取持续毫秒，再按 `92B1A0` 的名称表逐项读取能力、操作和数值，直到 `[/APPENDAGE]`。名称忽略 ASCII 大小写。只有 `[%]` 置百分比位，`[+]`、`[-]` 的符号取数值本身。`899610 → C5C294` 向零截断。`AEF420..AEF622` 每次以一项调用 `5B1900`，同能力、操作和数值替换旧项。`477160 → 5B01D0` 创建，`5B5FC0 → 578F40` 安装，`5B0470` 更新能力。`578EA0` 对非零期限检查大于等于。来源消失不提前移除限时能力 |
| `[DELETE APPENDAGE]` | `AF898B..AF8AE9` 同样读取期限和属性列表，以 `[/DELETE APPENDAGE]` 结束。`AF0B54` 取得来源，`AF0C32` 比对来源，`AF0C7F` 逐项查询相同的三项值，`AF0C8E` 使匹配项失效。期限不参与比较 |
| `[PULL APPENDAGE]` | `AF8468` 经 `899580` 顺序读 X 速度、Y 速度、持续毫秒。`AEFFB3..AF01F2` 记录来源实例和当时的 XY，刷新同来源的牵引。`5BBE90` 设置速度和锚点，`5BBED0` 处理来源消失。`AF3580` 到非零期限时标记到期，本次仍可完成已满 30 毫秒的步进 |
| `[DISEASE APPENDAGE]` | `AF4DFC..AF4EBA` 依次读持续毫秒、半径、每秒伤害、传播等待毫秒，内部构造顺序为第 1、3、2、4 项。`AF2C2D → AF3750 → 5B7100` 创建 CNDiseaseHost。`5B70E0 → 5B6DA0` 先对上一轮近邻检查停留时间严格大于等待值，再经 `5B6F70` 扫描半径内的活动对象。感染方持有剩余时间和伤害，不再传播，已有疾病时不重复安装 |

`5BC0A0..5BC252` 的牵引使用距上一步的实际毫秒数，先计算双轴位移再查通行。`D46460` 是单精度的负三十分之一，按锚点方向取速度符号，中间结果向零截断。距锚点小于 30 的轴保持原值，Z 不变。被阻挡也重新计时。`5BC0C0` 排除类别 24，`8FF44B`、`903F38` 的 `FECC90` 表中该项是 `[fixture]`。角色和召唤物使用房间地图及动态 OBJ 足迹。

`5B6A80` 把第一次结算排在 500 毫秒后。`5B6AE0` 按整数总伤害及已过时间求累计值，减去已结算值，`5B6BD0` 通过 HP 请求写回。每次从实际结算时刻再等 500 毫秒。`5B6A10` 引用 `Common/CommonEffect/Animation/status_effect/disease.ani`，当前归档找不到此路径，未替换素材。疾病每次结算的数字由 [4A5770](../resources/damage-number.md) 显示。

### MIND CONTROL APPENDAGE

`AF85CF..AF8665` 读取三个整数。`AF05BB..AF070C` 对存活的活动对象执行，`AF0643` 为本机角色请求站立。`A65D70 → 5BF010` 把三项分别写入 `+A0`、`+A4` 和 `+70` 的时钟上限。`5BF290` 在达到上限或受体死亡时失效。当前归档 `mind_control_octo.act` 的原参数是 60、500、1。保留三个原数值，未将第一项换算成持续秒数。

`5BF1A0` 从 `Common/CommonEffect/Animation/status_effect/mindControl.ani` 创建独立动画，播放 `CHANGE_MIND`。`5BF140` 取前层坐标，`5BF240` 清理动画和声组。角色使用现有状态前层及对象声组。换房提前清理时，仍持有该附加对象的角色停止声组，重复清理不再发送。召唤物仅接入动画。`tools/active_status_resources.py` 的 `build_appendage` 经本机维护工具只选 `mindControl.img` 和 `change_mind.wav`，运行时读取 `appendage-resources.json`、`appendage-audio.json`。IMG 首帧解码像素 SHA-256 为 `2a75d29052c34b6252ee92d5311a035200541f66736ea7afba2194fdc3b02bdc`。

`578F00` 的独立回调要求 `+60` 已经启用且超过间隔。`5BF050` 的 CNMindControlAppendage::onTimerEvent 对本机、存活且不在状态四的角色请求状态 11，再以 `B47680` 写入一个方向键。`471180` 初始化受体指针为空，构造阶段 `5BF03D → 578DC0` 在该指针为空时返回。`579074` 后受体才已安装。尚未证实本 ACT 在到期前有再次启用回调的路径，故未自行向角色注入方向键。`+A0` 后续读取和 `+51C` 在特殊受体上的显示门仍待核对。

## 强制位移和姿态

`AF77DB..AF7B9B` 解析 `[SET POS FORCE]` 到 `[/SET POS FORCE]`。`AEF97B..AEFC76` 先清理旧绑定，逐个登记活动目标。`+2B8` 中记录的步长为 `0x38`。`AE78F2 → AE3FC0` 在触发器后处理，换帧和换动作清理。

| 参数 | 位置规则 |
|---|---|
| `[X START]`、`[Y START]`、`[Z START]`、三个 `END` | 沿用 `AF3E80` 固定值、范围和列表取样。没有声明的轴保持目标坐标，单值为固定偏移，成对值按当前动画帧已过时间和时长插值 |
| `[USE TARGET POS]`、`[USE MY BASEPOS]`、`[USE MAP POS]` | 参照目标位置、来源位置或地图原点。默认目标位置 |
| `[USE MY DIRECTION]`、`[NOT USE OBJECT DIRECTION]` | 默认取目标朝向，可改用来源或不翻转。只有 X 随朝向翻转 |
| `[MOVE UNIFORM]`、`[MOVE ACCELATE]`、`[MOVE REDUCE]` | 保留原拼写。`AE41A4..AE4429` 只有模式一走 `4D9B30 → BC7430`，其余走 `43F720 → BC7400` |
| `[MOVE TARGET]`、`[MOVE ME]` | 写入受体或来源。平面不可通行时保留原 XY，仍写 Z。角色控制端通过 `4C9380` 使用显式零重力，最后一条绑定清理后恢复固定重力。抓取资格沿用 `4BC280` 的公共角色判断 |

`[SET ACTION] [HOLD] [NOW]` 在 `AF6C95` 产生操作数 8，`AED5CA` 减二后查 `AF2EC0` 到 `AED610` 的状态九。`AED94E` 登记受体，`AE4025` 维持姿态，排除状态 9、5、13。显式 `[STAND]` 解除登记。`AE6890`、`AE6C70` 对来源回收和动作结束执行状态四的释放。角色现有状态四读取方向、阶段、类型、水平和垂直参数。`[DOWN]` 的 `[DEFAULT]`、`[LEFT]`、`[RIGHT]` 分别写 4、0、1，`[FORCE]`、`[BOUNCE]`、`[VALUE]` 分别写 1、3、0。对应 `AF6AAE..AF6C05` 与 `AED65A..AED797`。本轮未实现延迟 HOLD 或 DOWN。

## 特殊碰撞

- `[SET DAMAGE BOX]` 由 `AF9148` 读取。`AF145B` 对 `[ON]`、`[OFF]` 写入 `+49D`，`[RESET]` 不改写。`43E4A0`、`43E4B0` 与 `4F91C9` 的受击框开关和攻击框开关、角色死亡、显式 APPEND HIT 分别判定。
- `43EC39 → 43D840` 把 OBJ 的 `+51C+1C` 初始化为一。`900A32` 只将整数 1 识别为开启。`4AD85A` 仅在出现 `[vanish on move collision]` 时覆盖 `+538`。当前归档写了该标签的 57 个 OBJ 均显式关闭。
- `520DF0..520F0E` 沿轴逐坐标尝试。`4F81E0 → 51C640 → 4FBA80` 先判足迹和通行类型，再判格子。普通 OBJ 采用公共轴步进。PTL 沿用自身积分，在本次移动的终点判定，专用投射物沿用墙面与落地效果。
- `4AB330 → 4F9130 → AE73A0` 先通知 `[ON MOVE COLLISION]`，再检查销毁开关。`4AB440..4AB724` 取攻击和受击双方全部 ANI 框的 Z 极值，含接触边界。XY 取攻击首框，左向翻转后平移。角色接触复用 `4FAF50` 对应的直达命中与 0x13，递交后销毁。`4AB3D6 → 4FC030` 查询普通命中历史，同一角色已经命中时跳过本次直达命中。详见[场景碰撞与回收](passive-room.md)。`4FB560` 的[机关通行名单](object-pass-list.md)按实例检查。房间足迹使用本轮开始时的快照，多个对象同帧相向移动的先后差异尚未核对。

## 验证与剩余依赖

[Python 用例](../../tests/test_object_lifecycle.py)通过 [Rust 探针](../../crates/game/examples/object_lifecycle/effects.rs)读取实际声明。[原指令验证](../../tests/reference_object_position.py)在独立映像执行 `5BC0A0` 与 `4D9B30`，替换坐标存储、地图返回和计时重启，检查双轴候选点、近轴、类别 24 和加速截断。真实脚本含 8449、8600、reina01、drive1、body、Blackhole、RedOilFlask。Blackhole 的两端对象世界按路径加载，切到额外动作后回放 0x33。多目标加速、角色重力、HP 控制权、碰撞边界和部分清理使用构造的测试场景。两端对象世界的回放不覆盖真实网络延迟。

[双客户端测试](../../tests/test_active_status_party.py)使用本地服务器和两条 NUDP 连接，分别只预置 8854，检查接收侧从父对象换为 30389。此测试覆盖原有的对象行为、销毁和创建消息。牵引本身的 0x33 验证在进程内进行。

[全量清单](generated/object-gaps.json)保留每个 OBJ 的首个故障。附加状态首次接入时，4,044 份声明中一秒推进由 3,598 份升至 3,666 份。按改动前的首个诊断分组，新增通过的 68 份来自 PULL APPENDAGE 16 份、APPENDAGE 14 份、HOLD 12 份、SET POS FORCE 11 份、SET DAMAGE BOX 9 份、DISEASE APPENDAGE 3 份、ON MOVE COLLISION 2 份和 MIND CONTROL APPENDAGE 1 份。另有 11 份遇到后续故障，当时仍在未通过的 378 份之中。[后续场景判断](passive-room.md)另列本次扫描变化。一秒推进检查没有遍历所有条件分支，也不保证专用对象行为完整。

[播放读取与原版组边界](passive-playback.md)对照说明未知标签会如何影响已提交的指令。没有为下列未证实标签补造相近效果，包括 `[LANDTYPE APPENDAGE]`、`[PULL APPENDAGE EX]`、`[TERROR APPENDAGE]`、`[DARKSCALP APPENDAGE]`、`[INFECTION APPENDAGE]`。部分 ACT 还依赖 SHAKE INPUT、AI 攻击动作、目标查询或缺失 ANI。未确认同版本入口的指令不借用相似名称的算法。场景范围只包括现有角色、召唤物和被动对象。地图原生怪物、机关控制器和仇恨目标仍为外部依赖。
