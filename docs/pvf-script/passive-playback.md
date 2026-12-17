# 普通装备和被动对象的播放、创建与回收

## 复查范围

原地址使用本地 32 位 `raw-exe/DNF.exe` 的虚拟地址，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。运行用的 `dnf-client/Script.pvf` 版本为 50325，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。同机 Citris-60 原始归档为 `565b9d14bc4fb1f108e82704b7bbd9d984738c113caa9eb1ecb7b175b8494d23`。两边 140,175 项的路径和归档校验值对照只发现五份称号和一份称号箱的差异。没有用外部资源补路径。

[复查脚本](../../tools/passive_lifecycle_evidence.py)保存[代码范围、调用和中继摘要](evidence/passive-lifecycle-exe.json)。本地 `references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs` 负责会话与接收者中继。下文的对象声明、模板、重放与归属检查属于本项目接收端的校验，未证明原版中继执行同样的检查。

## ACT、OBJ、ANI、ATK 和 PTL 的读取

- `AF4320..AFC40C` 在 `AF4DE0` 和 `AFA5A0` 分别比较行为与触发器标签。`AFA4AD..AFA50D`、`AFC33C..AFC3E0` 退出当前组时提交已经生成的指令，保留空槽和下一组编号。未知 WHICH 参数在 `AFAE21` 返回，未知 DO 目标在 `AFC153` 返回。嵌套 CREATE PASSIVEOBJECT、召唤、TELEPORT、SET SPEED 的内部读取循环可继续找下个属性，见 `AF5379`、`AF5958`、`AF5B65`、`AF5FFD`。重复的 BEHAVIOR 开始符由组内读取器消耗。严格编译保留诊断，播放入口按执行路径提交前缀，识别到但缺少消费逻辑的指令仍报错。
- IS TEAM 与 IS OBJECT TYPE 消耗第一个不属于各自列表的标签。原拼写为 `[CHARCTER TEAM]`。对照测试把终止符换成另一个有效条件，检验下一条 FRAME 仍然存在。`AEB69C`、`AEB6CE` 在执行前检查行为号，越界不发行为通知。`[IS END MAP]` 在 `AFFF36..AFFF55` 的转换结果没有影响 `B00680` 的成功分支。
- `[DO PROC BEHAVIOR]` 在 `AE5175` 取 +114，普通被动对象的 `408710` 返回 +128。未安装该独立动作时不把它转给当前动作。SET PARTY TARGET 的 `AF1169` 要求 CNAIMonster，CASTING 的 `AEF05A` 要求活动对象。普通 OBJ 不满足相应类型。`[ON END ACTION]` 的 `AE6C70 → AE6F13 → AE6570` 在退出动作时执行，和动画结束事件分开处理。
- OBJ 的 `[sound category]` 在 `901024..901055` 复用上次读到的字符串，整数读取失败返回零。ATK 的 `8A2BED..8A2C34` 继续寻找顶层标签，遇游离参数时 `89AE06` 清除成功标志，安装在此结束，`8A2930`、`8A29D4` 在血液参数缺失时沿用字符串。`899580`、`899610` 读取一次令牌后再判断类型。播放行为与严格解析结果分别保存。
- `[add object effect]` 的 `9011BE..90122D` 保存数组，`4AD4EC` 按 OBJ 目录和声明的相对路径构造附层。`ADE3DB → ADDF90` 在缓存查询失败时，经 `ADE01E` 输出原诊断，`ADE024..ADE030` 只为这个 ANI 设置 +168 的 20h 位，`ADE3E4` 返回自身。`4AD67B` 逐个挂接。独立执行原缓存未命中分支可见标志由 01h 变成 21h。48073 的 `passiveobject/common/animation/gorecross2.ani` 缺失，主体、ATK 与主体结束条件继续运行。原路径在 `missing_effects` 单列。主体、坏索引、损坏条目的读取错误仍单独报告。
- 二进制 ANI 的 `ADB748..ADB924` 按有符号数量遍历框，未知框号只读两字节。帧参数也按有符号数量循环。`ADB961 → ADBFBE` 拒绝非负越界图像路径下标。截断、未知帧参数仍返回路径和偏移。末帧完成后的读取见[动画末尾](passive-receiver.md)。
- PTL 的 `4496A0` 初始化三轴参数，两个透明度端点为 100。`912CA5` 将 EBX 设为零，`912D55/83/B4` 切换 X、Y、Z。`912DF8..912E5D` 安装 stop、straight line、sin、cos，`912E57` 遇到其他移动名时保留旧值。`912F24..912F66` 与 `91302C..91308E` 分别设置变化和着地类型。`9130AF` 与 `9130B8` 连读两次数值，第二次读到标签时返回零，`9132C1 → 89ADB0` 继续查找后续标签。原始声明和严格诊断仍保留。

## 时钟与接收对象

| 标签 | 原地址与消费 |
| --- | --- |
| SOUND PROBABILITY | `AF4AEF` 读取权重，普通音效权重为 100。`AE4A14..AE4B1F` 按同一帧做一次抽取，模数取总权重与 100 的较大者。按顺序累加，剩余区间静音 |
| SET COLOR | `AEFC79..AEFCC7` 写入行为源 ACT，多个目标不重复写。`AE331C..AE33A5 → AD7F30` 的模式 2 在 700 毫秒内把透明度从 100 变至 220 |
| COLOR CHANGE EFFECT | `AF20B8/AF22AD` 选择活动对象，`5AB570` 初始化 RGBA 和比例，`AF23D3` 安装非负通道和正时长，`5AB790` 刷新时沿用当前值，`5AB910` 检查寿命。`BC7400 → 5ABA7B` 使用效果 2。现有角色和召唤物把颜色、透明度与尺寸交给主体绘制 |
| SET Z ACCEL | `AF5DE0 → AEC72B..AEC79E` 写入运动数据 +24。同一行为取样一次，角色、召唤物和被动对象沿用各自的运动时钟 |
| SET ACTION、SET HOLD DOWNANI | `AF6CC5 → AED61C` 的 ATTACK 选择活动对象状态 8，`AEDA4F` 排除被动对象。`AF1ACA` 只在状态 9 安装倒地动画 |
| CAMOUFLAGE、MUCU LIMIT CONTROL | `AF0E87..AF0E95` 使用现有装备效果。限制控制经 `AF0794 → 4DD390` 保存时钟，`4EEC60` 检查消耗物品的技能，`4EE8C9` 处理结束。角色渲染和音效使用原 silence.ani 与 CHANGE_SILENCE |

## 召唤与命令

`AF5636` 的 JUMP OUT 读取三个数和两个方向。`AEBE26..AEBEE4`、`AEC122..AEC160` 形成三个小端有符号短整数与两个方向字节，模式 1 经 `4FAB95` 跳过召唤阵。`945597..94590F` 的 +620 对应 `500BB0`，长度为 8 才写入 +2700。`500975` 调用 +624，`500C50..500D1A` 只消费一次。状态 11 的 +4B0 安装平面轴，+4C4 安装方向，`4C9380` 设置重力模式，`522B60` 按高度计算初速。测试使用 MOB 1000 的原跳跃数据与待机、攻击动画。`[FOLLOW SUMMONER]` 的 `AF9431` 写入 8，`AF173F` 在本分支跳过，`AF1944..AF1946` 向 `4F8420` 传入空数据。

`AF6DE5 → AEDB44` 的 SEND MESSAGE 经 0x34、`943177` 转给 +1BC。`7AC510` 仅允许待机怪物进入状态 8，+3D4 对应 `7A6B90` 选择攻击槽。`7AC6BE` 与 `7AC6DA` 处理起身和消失。MOVE 在该分支返回，ETC 的 `7AC60B..7AC6A6 → 544DC0` 依赖 +3008 的 AI 实例。现有召唤物接入动作、受击框、跳出和待机恢复。原生怪物、机关和仇恨目标不接入。召唤物的消息和归属按下列入口区分。

| 消息 | 创建和回收顺序 |
| --- | --- |
| 0x15，48024 | `4FAB95..4FAC35` 的模式 2 传入 17 个附加字节。前十字节依次为零、怪物编号、队伍、等级、FFFF、两个零字节。`46DF55/46E1C1` 的装备召唤附加 1、2、0 和四字节持续时间。`AEBD44` 的 ACT 传入 0、0、0 和持续时间。`AF1874` 在活动对象上召唤 APC 时将第二个字节改成 2 |
| 0x16，MOB | `6BE180..6BE4E9` 在召唤阵第 9 帧重新取得创建者，`6BE24C → 4FAB70` 由控制端发送。`4FAC94..4FAF46 → 945597..94590F` 的普通召唤使用模式 0，跳出使用模式 1。`4FAD0F..4FAD39` 比较力量和智力，写入两者的较大值。动画结束后由 `6BE4D3` 销毁阵，0x17 不移除刚生成的怪物 |
| 0x2E，APC | `4F8420..4F85DA → 9450DC..94542A` 只发送对象号和智力值对应的字段。`945324` 使用 0111 作为网络号。MOB 使用 F000 加席位。`51E7F0..51E888` 以时间随机数模 FFFF 为起点，连续试探可用对象号。分配时同时避开现存角色、OBJ、召唤物和未回收的阵 |
| 0x34，SEND MESSAGE | `AEDBE8..AEDF62 → 943177..9431FC → 4F90D0` 检查控制者对象号。1 含攻击槽，2 携四个整数但接收分支直接返回，4 重新启动当前动作并解除暂停，5 带一个整数。`7AC741` 的零参数直接移除，非零走死亡分支。消息 3 在 `AEDDDF` 要求 CNAIMonster 来源，普通 OBJ 不伪造该身份 |

`0x2D` 的装备触发和 `0x33` 的 ACT 行为先登记预期来源、坐标、队伍、等级和参数。接收端由 `0x16` 或 `0x2E` 完成网络身份绑定，供目标选择和命令查询。重复创建、重复命令、冒用其他控制者或未登记的参数不生效。原 EXE 发送探针逐字节比较创建和命令。双端测试只在队长身上穿戴 14897，对比两端看到的召唤物编号。

## 0x15 创建、控制权和对象号

`AF5216..AF527D` 的 FIX DIRECTION 取 LEFT 0、RIGHT 1、NEUTRAL 4、RANDOM 5。无 PTL 时，`AEB9BF` 仅对 1 保留相对 X，其他值取反，地图绝对坐标保持原值。`AEBA8F/AEBB0B → 4FA572` 传递原始编号。`944F9E → +C8 → 4A5D90 → 521C80` 只写入 0 或 1，`52265A` 的初始值为 1。不能把 5 直接改成本地随机左右。带 PTL 时，`AEBB18..AEBBC5` 按基准对象镜像 X，`AEBCB5 → 4FB5F0` 在编号为 4 时先查创建者方向，再按是否为 1 写入 +58 翻转位。

`46DEAC → 4FA8F0` 的普通装备和 ACT 子对象共用 `4FA610`，发送者写两个归属字、空的第二归属、数量 1、编号、四字节参数和网络号及对象号。`4FA832` 的运动标志为 1 时，`4FA848 → 93CFE0` 返回掩码和变长字节。`944F0D → 93CDB0 → 521F20` 还原运动，`944F3C` 根据翻转位决定朝向。

| 掩码位 | 数据 |
| --- | --- |
| 31..26 | Z、Y、X 移动类型各两位 |
| 25..22 | 变化和着地类型各两位 |
| 21..10 | 先写三轴第一组的首尾值，再写第二组。置位表示省略一个零值，非零值为有符号四字节 |
| 9..5 | 变化周期为四字节，重力和三个角度各两字节。省略规则相同 |
| 4 | 横向翻转 |
| 3..0 | 此发送入口没有使用 |

运动字节始终以三个四字节坐标开始，以寿命和两个透明度字节结束。控制端在首帧前绑定网络号。接收端只消费已回放的 ACT 创建指令或 0x2D 已登记的装备参数，按路径重新读取 PTL，核对轴类型、参数、寿命和透明度。方向、编号、创建者与控制席位分别验证。运动参数和静止创建不能相互替代。原有法师直线投射物仍须通过单轴形状及技能校验。显式绑定的对象号可能和本地实例号不同，分配新号时避开两类在用编号与 FFFF。

### 48012 和后续子对象

- `46DD32` 的模式一从目标左方或右方 500、高度 400 处按 ShootingStarPath.ptl 进入，方向由来源和目标 X 比较确定。`46DDA2` 模式二从正上方进入。ACT 的 `AEBA2B`、`AEBBCF` 根据 WARNING MARK 的横纵偏移计算地面标记点。标记朝向取创建者，子对象方向保留在附加数据里。
- `4FAA40` 形成 24 字节头，依次是编号、等级、三个有符号短坐标、是否带 PTL、方向、速度、额外字节数、浮点比例。`4FAAF1..4FAB00` 直接复制 103 字节运动参数，含 PTL 内原始坐标，合计 127 字节。`6CBFE7..6CC058` 安装模板并调整动画速度。该模板和 0x15 的压缩运动块使用不同布局。
- 控制端在预警动画结束后经 `6CBE6D` 或 `6CBEB9` 发送子对象，再回收标记。两条路径都传入 +890 的比例地址。`4FA89E` 和 `4FA5CA` 在末尾写存在标志及四个字节。`945030..94505D` 读取。当前 ACT 和装备的无额外数据分支使用 `4FAA93` 的单位比例。接收端在标记仍有效时按预警的创建者、控制席位、位置、编号和运动校验，消费后重复创建失效。

## 按构造器区分数据

`allocated_constructors` 在 2,254 个登记编号上实际执行 `610710` 的分派，到第一次分配后的构造器入口停止。探针将 `439EA0` 的登记资源可用性查询置为成功，并隔离分配器 `401E80`。键包含 479 种入口或入口与模式的组合。`5EDFF0` 为 913 个编号的通用入口。构造器映射可证明某个编号选择哪个分支，不能证明该类的每个虚函数都已实现。

| 原类 | 入口、读值和可观察结果 |
| --- | --- |
| CNThunderBolt | `5EF088` 的实际第三实参选择模式。模式 0 的 `6BEED0` 以第一个整数作上限，用 `BC7400` 对三对端点插值，分别写入攻击力、首异常概率和截断等级。模式 1 写浮点攻击力，模式 2 写攻击加成，模式 3 保留 ATK。`6BF3B9` 对 24012 和 24013 选择三种 ANI。`6BF406` 在到达帧 1 时只提交一次 2、150 的镜头震动，模式 3 在 Y 减一处显示 EarthQuake.ani。`6BF582` 检查动画结束 |
| CNFireExplosion | `5EEDC0` 的 61 个注册编号共用 `6B91E8`。首个整数非正时将创建参数转为浮点攻击力。`6B9238` 按构造分支选择声音。`6B89B0` 使 PTL 跟随主体，主体结束经 `6B8A64` 申请回收 |
| CNShootingStar | `6BBDED` 将首个额外动作挂到层 -1。`6BBE9B` 取前三个整数插值。`6BBD1E` 检查第四项，负值继承等级。`6BBD66` 在 Z 不超过 30 时以方向 4 派生下一编号，`6BBD80` 震动 8、500，之后销毁。48030 以 50 创建时，48031 收到 15。48057 的下一编号 48058 进入气体分支。`6BC150..6BC2FB` 的爆炸发出三组粒子 |
| CNDangerousGas | `5EF3D0 → 6B7170 → 6B7275` 对八个编号选六种异常。`4AC169` 默认创建者等级为 1，`4AA39D` 取来源等级。异常等级加上创建参数，时长和附加值只用创建参数查询 `938730/9388C0`，保留 ATK 原概率。`6B755F` 在动画结束时关闭命中，`6B756D → 450DB0 → 93DCE0` 在发射器结束后停声和回收，已发出的粒子继续推进 |
| CNEarthQuake、CNIceNiddleGroup | `6B7C06` 将地震环放到层 -1，到帧 1 后使用截断的等级乘 7.5 与等级乘 750，播放两次追加声音。`6BB22B` 将冰针光放到层 1，以第二个整数开始的三项插值。超过 2,000 毫秒才重置攻击历史 |
| CNIceWaveUp、CNVoid | `6CB09F → 4F81E0` 即使静止也检查占地和地图。`6CB2AF` 检查动画完成位。48055 的 IceNiddleGroup.ani 有 13 帧各 80 毫秒，再加 5,000 和 200 毫秒。虚无之球读取攻击加成并挂接层 1。`5F5219..5F5293` 仅在有 PTL 时将第 7 帧转至第 3 帧，最后 300 毫秒进入第 8 帧 |
| CNDendroidNeedle、CNPierceHeadLegOfLotus | `605470` 的树针只由控制端在动画结束时销毁。`604E80` 的触手保存原始高度并以 -3000 加速，在高度不超过 50 时改用基础重力绝对值的三倍，重新越过原高度后回收 |
| CNRedRock | `6BBB20` 用前三个整数插值并安装层 1 的附加动画。`6BBBDD` 将销毁粒子移交给 `6BBA40` 的单次命中回调。`6BB920` 在地面由控制端重新设置运动。`4A2350` 返回对象加 4，`6BB990` 写原始块 +4C 的第一个旋转角，保留 +48 的重力。`6BB99F..6BBA0F` 的类型 2、0x09 在身份后写 1、103 字节原始 PTL 和零经过时间。`943511..943650` 复制整个运动块，按 +58 的翻转位恢复朝向并通过 `93C890` 重置时钟。对照用例运行原发送指令，篡改重力或重复落地均不能再次安装 |
| CNLaunchJOL | `69BDD0` 选择层 -2 的起始火焰和 LANTURN_FIRE。32290 的 Straight.ptl 已安装，`69B9FD..69BA55` 切换额外动画 0 和层 -1 的额外动画 2。32290 的命中爆炸见[命中后创建](equipment-combat.md#命中后创建)。无运动模板时 `69B7EA` 的技能参数仍须核对 |
| CNMountSub | `651019` 将创建参数作为浮点攻击力，`6510D1..6513D2` 按四个构造编号设置一次独立动画，位置和方向取创建时的主体。`650FD0` 在成功命中时播放 CV_HIT_FIN，`6513EB` 在主体动画结束后请求销毁 |
| CNEntangleVine | `6272F7` 读第一个整数。`6277E0..627831` 无目标时到指定帧改用释放动作，有目标则等待抓取动作结束。`627AA4` 只允许地面且非跳跃、跳跃攻击的活动对象。`627B38` 和 `62792B` 从 `114F790` 取异常最大等级，`9388C0` 查时长，+42C 直接设置束缚。角色和战斗怪物命中后重复登记只保留一个目标，受体失去状态时复查，`6275B0` 在移除时只清理该来源。这里没有登记地图机关 |
| CNHunterSpittle | `604610 → 6CAB30`。`6CAB94..6CAC0D` 在 Z 不大于零时安装额外动画 0，经 `43ED10` 取 +51C，写入偏移 +14 的贯穿力 1,000。`900840 → 4AC85B` 写入相同字段。只有落地动画结束且由本端控制时才提交销毁。CNHunterMaster 来源的 ATK 替换不属于当前对象域 |
| CNGhoulSkullBomb | `60584E` 保存时钟，`6BA37D..6BA3E2` 在 3,000 毫秒后将透明度从 100 插值至 220。`6BA4AB` 要求动画完成和 700 毫秒插值结束。`6BA410 → 6BA2C0 → 4FA3A0` 在自身移除时取直接创建者，没有创建者则取自身。在同一位置以参数 0 创建 30093。`6BA500` 按高度决定是否挂接 2、1、1 三层，`6BA612/6BA64C` 读取两个 PTL，`6BA71D` 检查动画结束 |

`AF07D2` 的 ACT 震动和派生类走同一个 `548E20 → 548E70` 时钟。镜头只改变场景绘图坐标。HUD 和命中框保留原坐标。

## 复现与剩余范围

[Python 校验](../../tests/test_object_lifecycle.py)使用[原指令探针](../../tests/reference_object_compiler.py)执行 ACT 分派、跳出、方向写入及读取。运动使用原版 `93CFE0` 独立编码一份三轴非零数据和一份有省略字段的真实 PTL。两端对象世界校验截断、篡改、重复、不同归属、两个装备预警模式及真实 8854 的五个落石标记。分配器的回归用例显式指定父对象号 5。测试隔离内存分配、时钟与外部网络接口。实机跨网、乱序、断线重入和完整的逐帧演出仍需验证。

```powershell
.venv/Scripts/python.exe -X utf8 tools/passive_lifecycle_evidence.py --check
.venv/Scripts/python.exe -X utf8 tools/job_verification.py --docs
$env:PYTHONPATH = 'tests'
.venv/Scripts/python.exe -X utf8 -m unittest test_object_lifecycle test_passive_objects
```

控制限制、专用动画和声音使用本地 Citris-60 原包。项目忽略 `dnf-client`，新工作区可用下列命令在本地重建。将 `$client` 指向未改动的 Citris-60 目录。脚本先校验源包 SHA-256。

```powershell
$client = 'D:/BaiduNetdiskDownload/60Citris/Citris60-1.1.0-full/Citris-60'
$tool = '.agents/skills/dnf-npk-maintenance/scripts/npk_maintenance.py'
.venv/Scripts/python.exe -X utf8 $tool --exe raw-exe/DNF.exe repack "$client/ImagePacks2/sprite_common_commoneffect_status_effect.NPK" dnf-client/ImagePacks2/act_silence_sprite_common_commoneffect_status_effect.npk --include sprite/common/commoneffect/status_effect/silence06.img --expect-sha256 613c8026627de71a534951c893e5b0ab43745954ead14f7d75bb9ce082707340
$env:PYTHONPATH = 'tools;tests'
.venv/Scripts/python.exe -X utf8 -c "from equipment_effect_resources import ROOT,special_resources; special_resources(ROOT/'dnf-client')"
.venv/Scripts/python.exe -X utf8 -c "from pathlib import Path; from audio_resources import build; build(Path(r'$client'),Path('dnf-client'),False,passive_object=True)"
```

[逐文件清单](generated/object-gaps.json)中有 4,044 份 OBJ，严格检查时 3,984 份建立定义，3,983 份通过一秒推进。运行时按路径推进 4,044 份，见[异常逐份处理](generated/obj-recovery.md)。严格检查的 61 份首个错误包括 45 份两套 PVF 都没有的引用、11 份图像路径索引越界、4 份二进制 ANI 截断和 1 份 Throw_wp.act 相对路径越过 PVF 根目录。严格编译通过且含主体动画的 ACT 为 6,938 份。OBJ 直接引用的 ACT 中 281 份保留严格诊断。400 份无主体定义的专用行为不能通过推进空时钟确认。两个口径均不代表每个条件、专用行为或联机事件都已覆盖。

`registered_failures` 把运行诊断反查到 `passiveobject/passiveobject.lst`。2,254 个编号映射到 2,158 个不同路径，逐文件扫描失败的 61 份中有 8 份在表内。其余 53 份没有直接登记编号。下表列出当前注册路径的第一个问题，便于在原归档上复核。

| 编号 | 原始声明 | 首个缺失引用或错误 |
| --- | --- | --- |
| 341 | MineOld.obj | BombMineReady.ani |
| 721 | Act3Helipad.obj | map/behemoth/animation/helipad.ani |
| 820 | Act4ScRock1.obj | map/marpissa/animation/scrock1.ani |
| 8168 | IceStalactite.obj | IceStalactite.atk |
| 8300 | Throw_wp.obj | Throw_wp.act 的行为 0 创建 8312，PTL 路径向上越过归档根目录 |
| 8402 | Bomb.obj | BombFly.act |
| 8835 | Obstacle_Tong3.obj | Obstacle_Tong_Throw.act |
| 21023 | GaiaCrasherEarthQuake.obj | EarthQuake.atk |

`first_error` 的 45 条缺失引用和 `missing_effects` 的一条附层合计指向 33 个不同路径。运行归档与本机原始归档均不存在这些路径。另有 15 条 ANI 结构错误和一条越界相对路径。此外 `missing_registered_paths` 记录 10 个在两份归档中均找不到登记路径的编号，包括 824、1049、1052、8114、8327、8445、8507、30096、30097、30261。它们在读取 OBJ 之前就无法按原路径定位，不包含在 4,044 份现存文件的统计里。30261 的登记路径无扩展名，归档中有带 .obj 后缀的文件。未证实查表时会自动补后缀，保留原始名称。

装备召唤怪物的独立 HP、受击、脚本选招和攻击结算见[装备战斗](equipment-combat.md#脚本怪物的攻击物件)。其他 ACT 召唤入口尚未全部核验。角色对任意可受击 OBJ 的自动碰撞结算、CNThunderBolt 和 CNFireExplosion 的其余非默认附加数据以及部分其他派生类还需要逐入口复查。普通装备直接引用的 48 个编号均能创建，48073 的附层在两套归档均缺失。CNLaunchJOL 的技能附加数据和 CNMountSub 的技能入口仍需验证。没有按相似文件名补造 ANI 或将未证实的标签解释为已有指令。

严格审计与运行时的分支、MAP 网络身份、状态 1、派生数据和验证边界见 [OBJ 核对记录](obj.md)。
