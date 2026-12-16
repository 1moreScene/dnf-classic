# 被动对象 OBJ、动作 ACT 和粒子 PTL

[全部标签拼写及出现次数](object-tags.md)　[逐文件诊断及缺少主体的清单](generated/object-gaps.json)　[职业及射击调用链](../resources/jobs.md)

## 数据范围与验证

全量统计检查独立对象和初始职业。原始文件、带编号的对象、可以建立实例的定义和具有完整游戏行为的对象是不同的统计范围。

[普通装备引用的对象](equipment-effects.md)另按注册编号测试 48 个 OBJ。48 个均能实际创建，含 3 个先经 CNMagicTargetWarning 的对象。48073 的附加动画在原 PVF 缺失。[ACT 目标、专用对象和联机生命周期](passive-lifecycle.md)记录本轮新增的选择与消费范围。[附加状态、牵引、强制位移与碰撞](passive-effects.md)另列各受体的实现范围。[场景判断、触发器与回收](passive-room.md)记录 CHECK DISTANCE、跨动作触发器和子对象归属。[目标保存和受击条件](passive-receiver.md)记录本轮修正的选择顺序、速度判断、受击过滤及动画读取。[播放与子对象创建](passive-playback.md)记录后续读取、运动、预警和控制权检查。4,044 份声明中，61 份未通过一秒推进。首个原因包括 45 份缺失引用、15 份 ANI 诊断和 1 份路径越过归档根目录。

### 装备引用中的消费缺口

[原始注册编号和字段索引](evidence/equipment-effects-exe.json)的 `object_tags` 按对象去重。下表中的数量存在交集。

| 检查 | 声明数 | 已接通的范围与待核对项 |
| --- | ---: | --- |
| `[basic motion]`、`[basic action]` | 38、10 | 分开装载 ANI 和 ACT，检查首个动画帧。仅有 ANI 的对象仍可能由原工厂专用类驱动 |
| `[attack info]`、`[piercing power]` | 44、47 | 命中使用实际 ATK 与独立命中历史。48076 的 ThrowWebAttack.atk 声明 50% 概率、等级 60、3,000 毫秒的束缚。ThrowWeb.act 的 [TARGET] 在普通 OBJ 上为空，不追加等级 20 的束缚。其余编号未逐个验证伤害与贯穿 |
| `[int data]`、`[string data]` | 22、15 | 48045 的首项决定下落速度，雷击、火焰爆炸、流星、气体、冰针和骷髅炸弹读取各自的参数和子资源。见[按构造器区分数据](passive-playback.md) |
| `[homing]`、`[team]`、`[sound category]` | 各 1 | 均为 8085。当前实例保留标志和声音事件，目标搜索、转向和角色队伍过滤尚未完整核对 |
| `[add object effect]` | 2 | 附加动画按声明路径装载。未命中的附层单独结束并记录路径。48073 保留原主体和攻击，不查找其他目录的同名文件 |

| 检查 | 结果 | 含义 |
|---|---:|---|
| OBJ 声明遍历 | 4,044 份，74 种拼写 | 包括样例、其他地区、专用地图对象和未登记文件 |
| ACT 声明遍历 | 7,568 份，373 种拼写 | 包括怪物和非被动对象使用的脚本 |
| PTL 声明遍历 | 2,321 份，56 种拼写 | 包括韩文别名和仅提供运动参数的文件 |
| ACT 编译 | 6,938 份 | 当前指令集接受，具有 BASE ANI 声明。没有逐一载入其引用图像 |
| OBJ 定义 | 3,984 份 | 主体、动作表和攻击资料通过装载。缺失附层单列在 `missing_effects` |
| OBJ 一秒推进 | 3,983 份 | 从创建到 16、100、500、1,000 毫秒推进无错，含按条件正常销毁 |
| 无基础主体 | 400 份 | 上一行中只有数据或没有基础动画和动作的定义。这些没有验证专用类的行为 |

归档扫描按路径做单文件检查，验证时没有给未登记文件分配官方编号。实战使用 passiveobject/passiveobject.lst；遍历结果不能当作已开放对象数量。词法扫描保留所有有序声明。结构错误、未实现的指令、缺少的资源各自有诊断。运行统计不证明每个分支都已执行、调用者已提供全部上下文、引用的每个 IMG 都已打包或原客户端表现相同。

在 PVF 50325 中，`passiveobject/actionobject/monster/waterdrop.obj` 没有 `[etc action]`。落地或攻击成功时，脚本请求的额外动作不存在，原客户端记录状态 2，保留当前动作。对象移出场景后才播放末动作。下文记录了从对象工厂到回收的复核路径。

运行 `python tools/job_verification.py --docs` 可重新生成上述两份清单。artifacts/jobs/inventory.json 记录每种声明的次数、空文件和结构诊断，runtime.json 保存各 ACT 与 OBJ 的首个失败原因，verification.json 汇总核对结果。原始 EXE 哈希与反汇编入口见职业文档。

## OBJ 字段

| 标签组 | 载荷与消费 |
|---|---|
| `[name]`、`[category]`、`[int data]`、`[string data]` | 名称保留本地化引用，类别、整数和字符串按声明顺序保留。含义由具体对象类决定 |
| `[basic motion]`、`[etc motion]` | 单路径和有序路径表，允许空槽。额外动画切换时重新建立该实例的时钟 |
| `[basic action]`、`[etc action]`、`[last action]` | 相对 OBJ 解析 ACT。STAND 取基础动作，CUSTOM 从额外表下标零开始，保留空槽。通用被动对象在移出场景时为末动作另建实例 |
| `[attack info]`、`[etc attack info]` | 基础 ATK 和有序表。安装时清空当前实例命中历史，其他实例不受影响 |
| `[width]`、`[pass type]` | 两个整数为地面足迹的宽、深。角色落点及水平移动使用[被动对象通行判定](../resources/object-pass.md)，同时读取 MAP 位置、实例宽深及当前通行类型。原始声明文本独立保留 |
| `[floating height]` | 对象的浮空高度。遇到 `[pass only float type]` 物件时，角色检查自身浮空高度 |
| `[is blocking obj]`、`[trap]`、`[apply physics]` | 分别保存独立开关。普通角色遇到 `[do not pass]` 物件不要求额外声明 `[is blocking obj]`。未接入专用机关和陷阱控制器 |
| `[layer]`、`[layer level]`、`[add object effect]` | 图层、次序、数量及成对的 ANI 与绘制顺序。局部场景绘制独立动画，完整地图层间穿插未验收 |
| `[under gravity]`、`[vanish on move collision]` | 普通对象按公共轴积分，逐坐标检查地面、地图和房间足迹。缺省开启碰撞销毁，显式 0 关闭。见[碰撞回调](passive-effects.md) |
| `[piercing power]`、`[piercing tolerance]` | 贯穿力与抵抗。初始子弹使用父角色的发射参数，目标角色读取贯穿抗性。独立对象作受击目标的完整链尚未接通 |
| `[hp max]`、`[hp destroy]`、`[following immortal]`、`[follow parent]`、`[die when parent die]` | 每实例耐久、归零销毁、跟随时免伤、相对父坐标三元组及父死亡销毁。复杂多级归属仍待场景提供 |
| `[object destroy condition]`、`[time limite]`、`[destroy particle]` | 反引号内是子指令。解析销毁条件、计时、动画结束、Z 坐标、父死亡、命中行为、数量及对象索引和粒子路径。生成及销毁事件独立处理 |
| `[add particles]`、`[particle]`、`[file]`、`[create delay]`、`[create sound]` | 多组相对路径、毫秒延迟、声音名，按实例记录各项是否发出 |
| `[sound category]` | 数量之后为事件、名称和索引。on frame 另读帧号。保留额外尾值。发出声音事件，未接声音设备 |
| `[homing]`、`[homing use]`、`[homing follow]`、`[homing velocity]`、`[homing check gap]`、`[homing time]`、`[homing z axis]`、`[homing keep distance]`、`[init rotation]`、`[max rotation]`、`[diff rotation]`、`[sync animation rotation]` | 开关、目标类型和可选编号、速度对、检查间隔、时限、Z 轴、距离和角度。保存参数和运行开关，目标搜索、转向与旋转同步未接入 |
| `[transparent on meet player]` | 缺省保留未声明状态，整数 0 关闭，非零开启。部分对象编号在脚本赋值后由工厂强制开启。地图和动作生成的物件按各自主体当前帧与本地角色判定，再渐变主体及附加动画的 alpha。见[原指令、优先级与像素验证](../resources/meet-player.md) |
| `[team]`、`[allow friend hit]`、`[sync target move]`、`[can beat index]`、`[quest type]`、`[for tournament]`、`[for school]`、`[hp gage]`、`[is hp by difficulty]`、`[pvp room transparent value for observer]` | 保存声明。队伍归属、友军过滤、目标同步、任务、难度、赛事、血条和观察者透明度需要对应场景消费者 |

大小写变体和所有结束标签保留在原声明中。两份 `[/etc actioin]` 仍保留来源拼写。空的 destroy particle 和 attack info 作为无路径处理。未给不完整的声音记录虚构名称或索引。严格审计中一份 OBJ 缺声音参数、四份 PTL 在指定轴之前写运动参数、一份 PTL 缺透明度终值。

## ACT

[附加状态与位移的参数及消费者](passive-effects.md)覆盖 APPENDAGE、DELETE APPENDAGE、PULL APPENDAGE、DISEASE APPENDAGE、MIND CONTROL APPENDAGE、SET POS FORCE、SET ACTION 的 HOLD 和 DOWN、SET DAMAGE BOX 与 ON MOVE COLLISION。

- MOTION 的 BASE ANI 相对 ACT 定位，SUB ANI 成组读取路径及两个整数。附加时钟独立。SOUND 与 SPEECH 生成事件。
- TRIGGER 按顺序编号，支持 FRAME、ENABLE、LIMIT、CHECK TIME、ON SET ACTION、ON ATTACKSUCCESS、ON DAMAGE、ON DESTROY OBJECT 等。自身 CHECKUP 可使用 ZPOS、HP、IS INDEX 和 RANDOM CHECK。DO BEHAVIOR 可取固定或随机编号。BEHAVIOR 内的 TRIGGER 为已有触发器的开关或复位。
- DIM、IF、GET TIME 支持本轮的整数、变量、加法和关系运算。SET SPEED、SET FRAME、SET ACTION、ATTACKRECT、CHANGE ATTACKINFO、RESTORE、DESTROY、CREATE PASSIVEOBJECT 和 PARTICLE 作用于实例或进入场景生成队列。部分屏幕、警告、语音和附加效果只有事件或参数，未呈现。不能执行的选择器和指令返回带行号的错误。
- 现有角色、MOB 和 APC 召唤实例及被动对象可参加选择。队员席位、编号、类型、队伍、计数、目标保存、召唤、预警与跨对象派发见[运行范围和依赖](passive-lifecycle.md)。地图原生怪物、机关及仇恨目标不在当前对象集合中。

### 通用被动对象的 SET ACTION 与末动作

依据为 Citris-60 1.1.0 的 `raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。地址为该 PE 的虚拟地址，结构偏移和指令地址均用十六进制。运行 `python tools/job_verification.py --docs` 后，可在 `artifacts/jobs/native.json` 和 `tables.json` 核对指令、字节摘要和虚表。

| 环节 | 原 EXE 入口与数据流 |
|---|---|
| 工厂与声明 | `passiveobject.lst` 的 8513 经 `610710 → 6125F0 → 610BCD → 5EDFF0 → 49C040` 走 CNRDPooledPassiveObject，虚表 `D4CB04`。另一个编号 814 的 `act4waterdrop.obj` 经 `610DC5 → 6111A0 → 60C660` 走 CNWaterDrop。两条路径可在分配器的返回地址 `610BEA` 和 `6111AA` 区分 |
| 动作表 | `900966` 读取三个字段。`4AC9B8…4ACBBA` 把基础、末动作分别放在对象 `+120`、`+124`，额外表从 `+130` 到 `+134`，`4ACADE` 保留空项。基础 ACT 的种类与序号均为零，额外 ACT 的种类为十进制 10，末动作种类为十进制 11 |
| 高度与命中 | `WaterDrop.act` 的第一条触发器经 `AE7840 → AE4FA0`，`AFDFE0` 选择自身。`AFA5E1` 读取 ZPOS，`AFED70 → AFEE8E` 取候选对象的整数 Z，`58C7A0 → 58C7E2` 执行有符号的 `<= 0`，不符合的对象从候选表移除。行为 0 取 CHECKUP OBJECT。第二条触发器经 `4AA6D0 → 4F9350 → 4F954F → AE5820`，`AE5902` 接受事件 9，行为 1 取 ME。`AE5320` 是受击入口，`AE5437` 在此排除事件 9 |
| 行为通知 | `4A8E70` 比较对象控制者和非零的本地控制者。`AFDB50 → AFD5A0` 对存活对象发出类型 1、操作码 `0x33`，写入来源身份、动作种类与序号、触发器与行为序号、目标数及目标身份。控制端 `AFD720` 和接收端 `946928…946A6B` 均经 `+184 → 4A9F10 → AEB670` 分派。接收端另外调用 `+188` 更新触发器 |
| 状态请求 | `AF6A04` 读取 SET ACTION，`AF6D0A` 读取 CUSTOM 的参数和 NOW 或 END。两条水滴行为均经 `AED4F0 → AEDA81` 取对象 `+36C` 的基数，加上额外表下标。`4AC22D` 初始化通用基数为 2。STAND 请求 0，状态 1 有独立的受击参数。NOW 经 `+2A0 → 4FC5B0` 检查控制权与优先级，`+2A4 → 4FD040` 发出类型 2、操作码 5 的 SET_STATE，正文含两段 u16 身份、状态低字节及长度为零的参数。对自身发出请求后置 ACT 的 `+290` |
| 动画结束 | END 在 `AEDACA` 保存基数和下标至 ACT 的 `+288/+28C`。进入动作时 `AE6C30 → AE3400` 清零，默认返回 STAND。`AE78F7…AE7A6F` 仅在动画不循环、已结束、`+AD` 已启用且 `+290` 尚未置位时请求。基础和末动作构造时关闭，额外动作开启。`AF4D3B` 读取显式 `[AUTOEND]`，`AE8AA6` 以声明值覆盖构造参数，值为 1 时启用 |
| 状态接收 | `942C54` 查找对象后调 `+238 → 4AA9E0`。STAND 只在有基础 ACT 且当前动作不同的情况下重装。CUSTOM 经 `+370 → 43EED0` 检查额外表。有效槽经 `4AAB22 → 4F9970 → 4A6BB0` 退出旧动作并安装目标，重复 CUSTOM 也会重装。空槽或越界经 `4AAB37` 记录诊断，`4AAB52` 仍更新对象 `+7F4`，不改当前动作指针 `+11C` |
| 绘制与命中 | `4A6B90 → AE3200` 从当前动作取主体 ANI，`4A7D6F…4A7F31`、`4A8550` 消费主体和附加动画，`4F953F` 仍从当前动作取攻击成功回调。水滴继续播放带攻击框的 `Waterdrop1.ani`，三帧各 100 毫秒。它没有声明落地销毁条件，`4AAB70` 对未设条件直接返回 |
| 移除与回收 | 控制端 `4A5DD0` 发出类型 2、操作码 `0x17`，接收端 `9459A1` 调 `+64(0)`。场景移除经 `51DAA0`、`51EB60` 调 `+168 → 4ADA00`。若自身被移除且 `+800` 有末动作路径，`4B0D20` 新建 ACT，`4B0C20 → 4ABC70` 创建 CNRDPooledObjectAddAction，`51F090` 挂接场景，`4ADB23…4ADB63` 复制整数坐标和朝向。`4AA250` 在 ANI 的结束标志置位时停用该实例。水滴的 `waterdrop2.ani` 六帧共 1,500 毫秒，无攻击框 |

[原指令回放](../../tests/reference_passive_action.py)在隔离映像中按解析出的布局构造触发器与行为，执行帧、攻击成功、通知写入、状态接收和移除分支。位置输入、资源装载、网络接口、场景挂接及部分动作回调由测试替代。[Python 对照](../../tests/test_passive_objects.py)独立读取 PVF 和 ANI，并核对 Rust 实例的帧、攻击框、历史、朝向和寿命。另用 8260 检查有效槽和重复请求，8241 检查末帧的 STAND END。空槽测试只改内存里的声明副本。

Rust 独立对象在本地提交并处理状态，连续请求相同缺失状态只打印一次诊断。组队收发和双端对象世界回放见[联机生命周期](passive-lifecycle.md)。Citris60-Server 的 `Net/PeerRelayServer.cs` 负责中继。尚未验证真实双端对局或逐像素渲染。

## PTL

- creation pos、create area size 和 create area rotation angle 决定起点。rotation angle、rotation angle range type、rotation angle variable 和 random range 决定方向与随机量。x/y/z axis 下的 move type、move variable 1、move variable 2 控制直线、停止、正弦或余弦。changing term 与 changing type 决定插值，gravity、life time、landing type 和 transparent value 负责下降、结束、着地与透明度。
- creation frequency 为每秒生成数量，负一使用 maximum create number 一次生成。maximum create time 限制生成器，粒子自身寿命独立。object type 和 object 表分别解析图集帧、ANI 或对象编号，how to create object 控制顺序。layer、start sound、display effect rate 分别提供图层、声音和显示比例。create pos correct 仍依赖地图。ACT 的 PARTICLE FILENAME 可以仅为指定 OBJ 提供运动数据。
- 运动积分和随机角度来源包括归档里的 sample/particlesample.ptl 注释。方向正负、随机分布、创建修正、跨帧插值和特效质量档位尚未逐一与原版运行结果对照。

## 跳帧与粒子边界

- `SET FRAME` 定位时，ANI 从头计算时间，但定位前的帧不再次触发声音、附加动画和行为。旧时间轴未执行的帧被替换，同一行为在 `SET FRAME` 后面的指令继续执行。立即换动作或销毁后停止处理旧动作。输出按发出时的原点和朝向记录。
- `tests/test_job_boundaries.py` 直接读取 `seria_box.obj` 的 `Sera_box.act`，检查第 0 帧声音、19509 创建请求、震屏、第 1 帧声音、粒子和销毁。另用 `litteldend_see.obj` 的 `LittelDend1.act` 检查跳至第 1 帧后能执行第 6 帧的 9905 创建请求和销毁。只核对请求，不递归实例化这些子对象。
- `chain1.ptl` 和 `ghoulthrowerskull.ptl` 检查停止与滑行在落地当帧和下一帧的速度。`shockwave.ptl` 检查来源消亡后无限发射停止。`bomedestroy1.ptl` 在第三档显示比例下每两秒生成 8213，推进至第六秒时检查补发对象的实际年龄和销毁状态。以上是 Rust 运行时和本地脚本的定向检查，尚未与原客户端逐帧对照。

## 实际验证与证据边界

- 样例来自 sample/passiveobjectsample.obj 和 sample/particlesample.ptl。OBJ 解析器定位在 900679–901847，ACT 在 AF438C、AF6033、AF754E、AFA524 和 AFAE52 周边，PTL 在 912CEB–913545。CNRDPassiveObject 原虚表 D11AD4，父对象安装 4AA360、更新 4AAE90、命中 4AA6D0。版本静态证据只覆盖部分分支。归档出现但未证实属于该 EXE 的字段也保留在声明层。
- 8889 检查按帧销毁，8752 检查速度和实际坐标，8066 检查命中成功触发器，8043 检查 9,999 与 10,000 毫秒边界。8677 生成带运动数据的 8679，8173 产生有当前帧的 ANI 粒子。20021 检查两实例的额外动画、ATK、命中历史和贯穿边界。22001、22002、22003 由男女神枪手在实际客户端回放中发射。
- 未接入所有专用对象的工厂、完整地图碰撞和联网生命周期。独立对象验证只检查上述路径。未对每一份对象递归触发全部子图，也没有全量打包其它对象的素材。
