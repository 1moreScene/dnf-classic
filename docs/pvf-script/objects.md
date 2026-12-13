# 被动对象 OBJ、动作 ACT 和粒子 PTL

[全部标签拼写及出现次数](object-tags.md)　[逐文件诊断及缺少主体的清单](generated/object-gaps.json)　[职业及射击调用链](../resources/jobs.md)

## 数据范围与验证

本轮范围为独立对象和初始职业。地图及房间切换、怪物与 APC、队伍和任务系统单列为外部依赖。原始文件、带编号的对象、可以建立实例的定义和具有完整游戏行为的对象是不同的统计范围。

| 检查 | 结果 | 含义 |
|---|---:|---|
| OBJ 声明遍历 | 4,044 份，74 种拼写 | 包括样例、其他地区、专用地图对象和未登记文件 |
| ACT 声明遍历 | 7,568 份，373 种拼写 | 包括怪物和非被动对象使用的脚本 |
| PTL 声明遍历 | 2,321 份，56 种拼写 | 包括韩文别名和仅提供运动参数的文件 |
| ACT 编译 | 5,198 份 | 当前指令集接受，具有 BASE ANI 声明。没有逐一载入其引用图像 |
| OBJ 定义 | 3,148 份 | 基础及附加动作、引用的动画和攻击资料通过本轮装载检查 |
| OBJ 一秒推进 | 3,147 份 | 从创建到 16、100、500、1,000 毫秒推进无错，含按条件正常销毁 |
| 无基础主体 | 400 份 | 上一行中只有数据或没有基础动画和动作的定义。这些没有验证专用类的行为 |

归档扫描按路径做单文件检查，验证时没有给未登记文件分配官方编号。实战使用 passiveobject/passiveobject.lst；遍历结果不能当作已开放对象数量。词法扫描保留所有有序声明。结构错误、未实现的指令、缺少的资源各自有诊断。运行统计不证明每个分支都已执行、调用者已提供全部上下文、引用的每个 IMG 都已打包或原客户端表现相同。

运行 `python tools/job_verification.py --docs` 可重新生成上述两份清单。artifacts/jobs/inventory.json 记录每种声明的次数、空文件和结构诊断，runtime.json 保存各 ACT 与 OBJ 的首个失败原因，verification.json 汇总核对结果。原始 EXE 哈希与反汇编入口见职业文档。

## OBJ 字段

| 标签组 | 载荷与消费 |
|---|---|
| `[name]`、`[category]`、`[int data]`、`[string data]` | 名称保留本地化引用，类别、整数和字符串按声明顺序保留。含义由具体对象类决定 |
| `[basic motion]`、`[etc motion]` | 单路径和有序路径表，允许空槽。额外动画切换时重新建立该实例的时钟 |
| `[basic action]`、`[etc action]`、`[last action]` | 相对 OBJ 解析 ACT。基础动作在内部独占首槽，CUSTOM 从额外表的零开始；末动作单独读取。专用类何时自动切换到末动作仍需验证 |
| `[attack info]`、`[etc attack info]` | 基础 ATK 和有序表。安装时清空当前实例命中历史，其他实例不受影响 |
| `[width]`、`[pass type]` | 两个整数为地面足迹的宽、深。角色落点及水平移动使用[被动对象通行判定](../resources/object-pass.md)，同时读取 MAP 位置、实例宽深及当前通行类型。原始声明文本独立保留 |
| `[floating height]` | 对象的浮空高度。遇到 `[pass only float type]` 物件时，角色检查自身浮空高度 |
| `[is blocking obj]`、`[trap]`、`[apply physics]` | 分别保存独立开关。普通角色遇到 `[do not pass]` 物件不要求额外声明 `[is blocking obj]`。未接入专用机关和陷阱控制器 |
| `[layer]`、`[layer level]`、`[add object effect]` | 图层、次序、数量及成对的 ANI 与绘制顺序。局部场景绘制独立动画，完整地图层间穿插未验收 |
| `[under gravity]`、`[vanish on move collision]` | 普通对象按公共轴积分，地面阻挡可销毁；未连接地图墙体 |
| `[piercing power]`、`[piercing tolerance]` | 贯穿力与抵抗。初始子弹使用父角色的发射参数，目标角色读取贯穿抗性。独立对象作受击目标的完整链尚未接通 |
| `[hp max]`、`[hp destroy]`、`[following immortal]`、`[follow parent]`、`[die when parent die]` | 每实例耐久、归零销毁、跟随时免伤、相对父坐标三元组及父死亡销毁。复杂多级归属仍待场景提供 |
| `[object destroy condition]`、`[time limite]`、`[destroy particle]` | 反引号内是子指令。解析销毁条件、计时、动画结束、Z 坐标、父死亡、命中行为、数量及对象索引和粒子路径。生成及销毁事件独立处理 |
| `[add particles]`、`[particle]`、`[file]`、`[create delay]`、`[create sound]` | 多组相对路径、毫秒延迟、声音名，按实例记录各项是否发出 |
| `[sound category]` | 数量之后为事件、名称和索引。on frame 另读帧号。保留额外尾值。发出声音事件，未接声音设备 |
| `[homing]`、`[homing use]`、`[homing follow]`、`[homing velocity]`、`[homing check gap]`、`[homing time]`、`[homing z axis]`、`[homing keep distance]`、`[init rotation]`、`[max rotation]`、`[diff rotation]`、`[sync animation rotation]` | 开关、目标类型和可选编号、速度对、检查间隔、时限、Z 轴、距离和角度。保存参数和运行开关，目标搜索、转向与旋转同步未接入 |
| `[transparent on meet player]` | 缺省保留未声明状态，整数 0 关闭，非零开启。部分对象编号在脚本赋值后由工厂强制开启。地图和动作生成的物件按各自主体当前帧与本地角色判定，再渐变主体及附加动画的 alpha。见[原指令、优先级与像素验证](../resources/meet-player.md) |
| `[team]`、`[allow friend hit]`、`[sync target move]`、`[can beat index]`、`[quest type]`、`[for tournament]`、`[for school]`、`[hp gage]`、`[is hp by difficulty]`、`[pvp room transparent value for observer]` | 保存声明。队伍归属、友军过滤、目标同步、任务、难度、赛事、血条和观察者透明度需要对应场景消费者 |

大小写变体和所有结束标签保留在原声明中。两份 `[/etc actioin]` 仍保留来源拼写。空的 destroy particle 和 attack info 作为无路径处理。未给不完整的声音记录虚构名称或索引。当前还有一份 OBJ 缺声音参数、四份 PTL 在指定轴之前写运动参数、一份 PTL 缺透明度终值。

## ACT

- MOTION 的 BASE ANI 相对 ACT 定位，SUB ANI 成组读取路径及两个整数。附加时钟独立。SOUND 与 SPEECH 生成事件。
- TRIGGER 按顺序编号，支持 FRAME、ENABLE、LIMIT、CHECK TIME、ON SET ACTION、ON ATTACKSUCCESS、ON DAMAGE、ON DESTROY OBJECT 等。自身 CHECKUP 可使用 ZPOS、HP、IS INDEX 和 RANDOM CHECK。DO BEHAVIOR 可取固定或随机编号。BEHAVIOR 内的 TRIGGER 为已有触发器的开关或复位。
- DIM、IF、GET TIME 支持本轮的整数、变量、加法和关系运算。SET SPEED、SET FRAME、SET ACTION、ATTACKRECT、CHANGE ATTACKINFO、RESTORE、DESTROY、CREATE PASSIVEOBJECT 和 PARTICLE 作用于实例或进入场景生成队列。部分屏幕、警告、语音和附加效果只有事件或参数，未呈现。不能执行的选择器和指令返回带行号的错误。
- 含 CHARACTER、PARTY TARGET、PASSIVE、MONSTER、LAST ATTACKSUCCESS、SUMMON MASTER 等目标集合，或需要召唤怪物、APC、跨对象检查和仇恨数据的 ACT 仍未完整实现。独立指令也有缺口，如部分颜色效果、移动资料刷新、特殊位置条件及异常拼写。不同脚本格式的 ATK、ANI 和缺少引用另见逐文件清单。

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
