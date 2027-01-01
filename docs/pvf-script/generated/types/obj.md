# .obj 文件与文本标签

[两座脊椎的地图物件](../../spine-objects.md)中，1032 的 `[int data]` 依次是触发百分比和创建的 OBJ 编号。1025、1072 的第 0 项控制是否强制向左，横扫粒子读取 `[etc motion]` 槽 0。1027 的五项整数依次为重力插值起止值、持续时间插值起止值和触发百分比，共用同一次插值抽样。[激光龙头炮](../../spine.md)的 48029、30036 按第 0 项设置命中历史的重置间隔，段数来自创建参数。

[炼狱落石](../../purgatory-map.md)中，1028 的 `[int data]` 槽 0 是命中抽样的百分比阈值。1029 的创建参数从 0 起，同时选取 `[string data]` 的 ANI 绝对路径和 `[int data]` 的攻击值。626C5F 仅让前四种保留 `[destroy particle]`，前五种 ANI 有攻击框。

[树精丛林](../../jungle-map.md)的 1006、1007 以 `[int data]` 槽 0 确定花的方向。槽 1 为扫描等待毫秒数，槽 2 为燃烧后 40006 的等级，槽 3 是 1070 的创建倍率百分比，槽 4 是 1070 的创建参数。`[string data]` 在 CNFireExplosion 中按声明顺序安装附属粒子。1023 的槽 0 是触发 1030 前的等待毫秒数，槽 1 是燃烧地火 40006 的等级。`[width]` 两项是藤蔓触发时比较的完整范围。[爆裂种子的爆炸](../../jungle.md) 30033 缺少 `[object destroy condition]` 时默认条件为 −1，透明末帧没有攻击框，动画结束不产生注销。

[神殿外围](../../temple-map.md)中的 CNGravityChangeBack 以 `[basic motion]` 为第 0 层，按 `[etc motion]` 原序登记第 1 至 N 层。`[int data]` 第 0 项是横向重复步距，第 1 项是常态重力时的高度偏移，也是上下浮动的振幅基数。各列沿用对应层的同一份动画。

[龙人之塔的牢笼](../../sky-dragon.md) 267 的 `[int data]` 两项为耐久插值端点。62376E 取地下城 `[basis level]` 减一，62378C 以 98 为分母。捕获目标后仍是独立可受击物件。

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：4044；解密后总字节数：1171451；带词法诊断文件：0。

[邪龙派生物件](../../drake.md)中，CNDrakeBreath 30395 的 `[int data]` 0 至 4 依次是命中间隔、次数、横移速度、纵移速度和纵向全宽。CNDrakeChain 30511 的 `[object destroy condition]` 使物件落地后保留，`[add object index]` 只在首次落地提交 30548。CNSacrificeOfDrakeSlower 30396 的整数 0 和 1 是移速固定变化和毫秒时长。30512 的 `[string data]` 给出四个随主体播放的 PTL。

本表区分声明读取、运行时消费与仅保留原文的字段。原版入口和未覆盖的场景见 [OBJ 核对记录](../../obj.md)。

[诺伊佩拉的陨石与生成器](../../noirpera-ador.md)中，30500、30501 的 `[int data]` 经原等级函数设置攻击力。30501 的槽 3 控制落地地火。30503 的槽 0、1、2、3 分别提供召唤次数、间隔（毫秒）、怪物等级和生命上限。次数耗尽与生命清零分别处理，只有后者由 `6C1360` 请求 30506。

暗黑城岩浆池 1056 的 `[int data]` 槽 7、8 为异常编号 9（灼伤）与等级 10，槽 9 不作为该接触回调的概率。`CNMagmaSwamp` 沿用 `CNSwamp` 的脚底并集、减速和低跳，静止严格超过一秒后由受体控制端走公共异常判定；专用排除回调针对 `CNBurningHela`。详见[暗黑城核查与原地址](../../underfoot.md)。

[暗黑城原生对象](../../underfoot.md)：342 的 `[int data]` 0 至 4 为随机落石数量、主落石高度、随机高度范围、查询矩形 X/Y；866、881–883 的整数槽参与原速度与循环周期。1062 的门开闭使用原附层，1063 的命中复制继承目标原参数。`CNCreateOnDestroyObject` 的 0/1 是移除后创建的 OBJ 编号与构造参数，缺省编号为 FFFF；30322 油迹的 0/1 是爆炸数量公式参数，2 至 4 是三类爆炸等级。不能按是否声明 HP 决定这些原生对象是否运行。


内容分类 `text_lexed`：4044 个文件。示例：

- passiveobject/common/freezegasvertical.obj
- passiveobject/monster/characterstatue/launchjol.obj
- passiveobject/character/mage/launchfluorescent.obj

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/add object effect] | 26 | 26 | passiveobject/monster/skeleton/magicstick.obj:46 | 结束 add object effect 区段 |
| [/add particles] | 29 | 29 | passiveobject/creature/belzebuite/hell_breath.obj:30 | 结束 add particles 区段 |
| [/category] | 3 | 3 | passiveobject/actionobject/breakableobject/waterway.obj:18 | 结束 category 区段 |
| [/destroy particle] | 105 | 105 | passiveobject/actionobject/common/junkladder.obj:24 | 结束 destroy particle 区段 |
| [/etc actioin] | 2 | 2 | passiveobject/actionobject/map/gentdefence/alaram.obj:25 | 原文拼写异常，保留为额外 ACT 表结束标记 |
| [/etc action] | 465 | 465 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_red02.obj:33 | 结束 etc action 区段 |
| [/etc attack info] | 48 | 48 | passiveobject/character/gunner/g2.obj:27 | 结束 etc attack info 区段 |
| [/etc motion] | 511 | 511 | passiveobject/monster/characterstatue/launchjol.obj:16 | 结束 etc motion 区段 |
| [/homing] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:43 | 结束 homing 区段 |
| [/int data] | 837 | 837 | passiveobject/common/freezegasvertical.obj:13 | 结束 int data 区段 |
| [/object destroy condition] | 704 | 704 | passiveobject/actionobject/map/haze/drum_map1.obj:24 | 结束 object destroy condition 区段 |
| [/particle] | 57 | 29 | passiveobject/creature/belzebuite/hell_breath.obj:29 | 结束 particle 区段 |
| [/sound category] | 183 | 183 | passiveobject/actionobject/common/junkladder.obj:45 | 结束 sound category 区段 |
| [/string data] | 685 | 685 | passiveobject/common/freezegasvertical.obj:16 | 结束 string data 区段 |
| [FOLLOWING IMMORTAL] | 5 | 5 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/attribute-light.obj:20 | 跟随期间免伤的声明。该版 OBJ 分派未安装，保留原文 |
| [TEAM] | 1 | 1 | passiveobject/actionobject/breakableobject/jailapc.obj:25 | 构造时设置初始队伍，−1 保留原值。登记直接父对象时再复制其队伍 |
| [add object effect] | 26 | 26 | passiveobject/monster/skeleton/magicstick.obj:42 | 数量及 ANI 相对路径与附加层顺序的成对列表 |
| [add particles] | 29 | 29 | passiveobject/creature/belzebuite/hell_breath.obj:21 | 粒子记录组，每组可包含多条记录 |
| [apply physics] | 2 | 2 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/swaycle/block_up.obj:23 | 物理参数原值。该版 OBJ 分派未安装，保留原文 |
| [attack info] | 2034 | 2034 | passiveobject/common/freezegasvertical.obj:7 | 基础攻击资料 ATK，允许空路径。文件缺失时跳过复制 |
| [basic action] | 2167 | 2167 | passiveobject/actionobject/map/antber/stonetower.obj:10 | 相对 OBJ 的基础 ACT。缺文件仍保留动作槽，不回退到基础 ANI |
| [basic motion] | 1521 | 1521 | passiveobject/common/freezegasvertical.obj:5 | 相对 OBJ 的基础 ANI。引用不存在或图像表索引越界时置为结束，空声明不置位 |
| [can beat index] | 3 | 3 | passiveobject/actionobject/monster/at_5t_walker/barr.obj:16 | 可攻击编号原值。该版 OBJ 分派未安装，保留原文 |
| [category] | 3 | 3 | passiveobject/actionobject/breakableobject/waterway.obj:16 | 顺序读取类别列表，专用类别判断待核对 |
| [create delay] | 43 | 20 | passiveobject/creature/belzebuite/hell_breath.obj:25 | 超过所声明的毫秒数后启动该粒子 |
| [create sound] | 7 | 6 | passiveobject/creature/belzebuite/hell_breath.obj:27 | 当前粒子启动时播放一次的声音 |
| [destroy particle] | 332 | 332 | passiveobject/actionobject/map/haze/drum_map1.obj:12 | 销毁时的 PTL 相对路径。4ACF86 经 4B07E0 装配到 +7A0，指针为空时 4ADBC9 跳过发射。普通物件移除自身时，4ADBD7…4ADC33 重置发射器、写入世界坐标并只向场景交付一批粒子。见[根特夜间果袋](../../antberr.md)和[利库天井](../../ridge.md#哥布林投石车与雪球)。 |
| [die when parent die] | 2 | 2 | passiveobject/actionobject/monster/magneus/lightning_item1.obj:9 | 父对象死亡时销毁的声明。该版 OBJ 分派未安装，保留原文 |
| [diff rotation] | 74 | 74 | passiveobject/actionobject/spc/airsword/airsword00.obj:39 | 允许转向的角差上限，达到时维持原整数角度 |
| [etc action] | 493 | 482 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_red02.obj:24 | 额外 ACT 表，CUSTOM 使用零起下标，保留空槽 |
| [etc attack info] | 48 | 48 | passiveobject/character/gunner/g2.obj:25 | 可按序号安装的额外 ATK 表；6BE570 的 CNSunkenRock 依创建者 RTTI 选择CNSteelMaster 0、CNClayMaster 1、CNMasterDogri 2，未符合三类时保留默认 ATK |
| [etc motion] | 506 | 506 | passiveobject/monster/characterstatue/launchjol.obj:12 | 额外 ANI 有序表，保留空槽。[吊灯开关](../../skycastle-chandelier.md) 889 的 1 为亮灯动作，890 的 8 为随高度改变透明度的遮罩。CNCutableGrass 的 0 为割后动作，1 和 2 为左右倾倒动作。CNMapObject 的 0 为释放动作，1 为未耗尽耐久时的动作。喷泉 2、3 为待机附件，4 为释放后附件。钟 3、4 为响铃，5 为破损。喷火龙头 1 为攻击。30035 的 0 至 2 为爆炸附件，30036、46003 和 48029 的 0 为重复平铺的分段。23008 的 0、1、2 依次为移动主体、起手火焰和移动火焰。 |
| [file] | 57 | 29 | passiveobject/creature/belzebuite/hell_breath.obj:23 | 当前粒子的 PTL 相对路径 |
| [floating height] | 3257 | 3257 | passiveobject/monster/characterstatue/launchjol.obj:4 | 浮空高度，供通行判定使用。精灵创建时将其作为主体高度坐标 |
| [follow parent] | 3 | 2 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/feather.obj:24 | 当前粒子跟随所属 OBJ 的三轴偏移，不改变 OBJ 位置 |
| [for school] | 1 | 1 | passiveobject/mapobject/obstacle/superschool.obj:12 | 学校活动类型 9 或 10 才装载 |
| [for tournament] | 3 | 3 | passiveobject/mapobject/obstacle/2008shinhantower.obj:12 | 赛事活动类型 7 才装载 |
| [homing check gap] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:31 | 更新目标坐标的间隔毫秒，严格超过才更新 |
| [homing follow] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:26 | 目标类型，角色另读席位，怪物另读编号 |
| [homing keep distance] | 1 | 1 | passiveobject/actionobject/monster/dimensiongate/bakal/bakal/flybr.obj:34 | 追踪保持距离原值。该版 OBJ 分派未安装，保留原文 |
| [homing time] | 72 | 72 | passiveobject/actionobject/spc/airsword/airsword00.obj:41 | 追踪时限毫秒，正值且严格超时后停止更新 |
| [homing use] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:24 | 非零启用追踪 |
| [homing velocity] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:28 | 单精度初速与加速度，装入运动器时各自向零截断 |
| [homing] | 119 | 119 | passiveobject/actionobject/spc/airsword/airsword00.obj:23 | 开始追踪参数，启用后实例锁定目标 |
| [hp destroy] | 659 | 648 | passiveobject/actionobject/map/haze/drum_map1.obj:16 | 仅值 1 启用销毁。要求上限为正且状态 1 写回的剩余生命小于或等于零 |
| [hp gage] | 33 | 33 | passiveobject/actionobject/map/gentdefence/alaram.obj:20 | 生命槽声明。该版 OBJ 分派未安装，保留原文 |
| [hp max] | 634 | 623 | passiveobject/actionobject/map/haze/drum_map1.obj:14 | 对象初始生命上限。正上限参与受击计算，控制端发送状态 1 的绝对剩余生命 |
| [init rotation] | 68 | 68 | passiveobject/actionobject/spc/airsword/airsword00.obj:37 | 初始角度，左向增加 180 度 |
| [int data] | 837 | 837 | passiveobject/common/freezegasvertical.obj:9 | 派生对象按序号或等级读取的整数表。[吊灯开关](../../skycastle-chandelier.md) 889 的 0 至 3 为点亮次数、回避修正、切换耐久阈值和熄灭次数。890 的 2 至 5 为最低和最高高度、透明度两端。CNCutableGrass 的 0 为碎片高度，1 等于 1 时要求本次 ATK 有 blood 标志。CNMapObject 的 0 至 6 依次为释放段、段数、最终移除开关、XYZ 偏移和每段 HP。喷泉 7、8 为释放和停止受击次数，钟 7 为破损次数。碉堡 7、8 为耐久插值端点，9、10 为冰、火投射物等级。龙头 7、8 为耐久和破损阈值。祝福与加速精灵 9 至 11 为三档异常等级。4600、4613 的 0 是间隔毫秒，4650 至 4652 的 0、1 后跟候选表与首次立即生成开关。2950 至 2959 的 7、8 为浮动周期和振幅，9 至 11 为消失颜色，12 起为能力参数。沼泽 7、8 为异常编号和等级，风扇 0 至 3 为宝石耐久、平面两轴推力与朝向。落雪管理器 0 至 3 为检查间隔、万分率、累计上限和每轮数量。详见[决斗场地图物件](../../pvp-objects.md)。30036、46003、48029 的 0 为重置命中历史的毫秒间隔，见[城主宫殿](../../palace-of-lord.md)。30046 的 1、2 是伤害端点，3、4 是持续时间端点。独立机关按构造器另读。蜘蛛卵 6 是 HP，观察者 0 至 4 是 HP、横纵范围、间隔和异常等级。滚石 0 至 7 是攻击两端、质量两端、初始方向、耐久两端和缩放百分比。[生成器](../../vilmark.md) 7 至 10 是数量上限、怪物编号和 XY 偏移，11 起每组为间隔毫秒、数量和等级，间隔为零时读结束或循环参数。见[各类证据](../../dungeon-object-audit.md)。 |
| [is blocking obj] | 4 | 4 | passiveobject/actionobject/monster/at_5t_walker/barr.obj:18 | 阻挡标记。该版 OBJ 分派未安装，保留原文 |
| [is hp by difficulty] | 29 | 29 | passiveobject/actionobject/map/gentdefence/alaram.obj:18 | 难度与生命值关联声明。该版 OBJ 分派未安装，保留原文 |
| [last action] | 70 | 66 | passiveobject/actionobject/monster/bubble.obj:24 | 本体移出场景时按移除位置和朝向创建独立 ACT。主体动画结束后回收，帧触发的召唤沿用原来源身份。详见 [末动作](../../last-action.md)。 |
| [layer level] | 188 | 188 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_red02.obj:14 | 同层排序声明。该版 OBJ 分派未安装，保留原文 |
| [layer] | 3956 | 3956 | passiveobject/common/freezegasvertical.obj:3 | 物件的地图绘制层，90DBAE 默认为 [normal]。4AC846 把模板 +14 复制到实例 +C4。带运动 PTL 的物件也按 OBJ 的层登记，见[斯卡萨](../../scasa.md)。 |
| [max rotation] | 105 | 105 | passiveobject/actionobject/spc/airsword/airsword00.obj:35 | 每秒最大转角，零时在检查点直接对准 |
| [name] | 3063 | 3063 | passiveobject/common/freezegasvertical.obj:17 | 名称或本地化引用 |
| [object destroy condition] | 704 | 704 | passiveobject/actionobject/map/haze/drum_map1.obj:18 | 反引号子指令表，含条件、时限、销毁与命中生成表 |
| [particle] | 57 | 29 | passiveobject/creature/belzebuite/hell_breath.obj:22 | 开始一条独立的粒子记录 |
| [pass type] | 3605 | 3605 | passiveobject/monster/characterstatue/launchjol.obj:8 | 通行类型，包含地面、浮空和红蓝队限制 |
| [piercing power] | 2730 | 2730 | passiveobject/common/freezegasvertical.obj:1 | 攻击方贯穿力，命中时扣除目标抗性 |
| [piercing tolerance] | 3 | 3 | passiveobject/actionobject/breakableobject/waterway.obj:10 | 被击物件的贯穿抗性，攻击方控制端从贯穿力中扣除后判定是否停止 |
| [pvp room transparent value for observer] | 3 | 3 | sample/passiveobjectsample.obj:94 | 决斗场观察者透明度。席位类型 3、4 且场景模式为 4、6、7、9 时检查低 16 位，FFFF 不覆盖，其余使用低 8 位 |
| [quest type] | 3 | 3 | passiveobject/actionobject/monster/dimensiongate/blackearth/michaela/micha.obj:11 | none、must be destroyed、chaos object。必须破坏的物件参与清场检查，陷阱会覆盖该值 |
| [sound category] | 183 | 183 | passiveobject/actionobject/common/junkladder.obj:40 | 记录数、事件、名称和索引，帧事件另读阈值。索引 −2 禁用 |
| [string data] | 685 | 685 | passiveobject/common/freezegasvertical.obj:14 | 派生对象使用的有序字符串表，保留空槽。CNCutableGrass 的 0 为 PTL，1 和 2 为声音。CNMapObject 的 0 至 2 为 PTL，3 至 5 为声音，宝箱另取 6 为移除动画。普通精灵 6、7 为吸收动画。2950 至 2959 的 6 为提示。4650 至 4652 的 0 至 2 依次为预告、声音与生成消息。钟与碉堡 6 为阶段转换 PTL，龙头 6 用于朝向比较。精灵的 8 至 10 是三档周期提示，可引用表 9。30035 的 0、1 为爆炸粒子路径。CNKagelBombSub 的 6CB9F2、6CBA2C 取第 0、1 项 PTL，经 520160 各触发一次。 |
| [sync animation rotation] | 93 | 93 | passiveobject/actionobject/spc/airsword/airsword00.obj:33 | 非零时把运动角度换算为动画旋转，否则按目标 X 定朝向 |
| [sync target move] | 1 | 1 | passiveobject/actionobject/monster/haze/nils_scope.obj:41 | 目标移动同步标记。该版 OBJ 分派未安装，保留原文 |
| [team] | 893 | 893 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/namgyu_blue/start_tile_red02.obj:10 | 构造时设置初始队伍，−1 保留原值。登记直接父对象时再复制其队伍 |
| [time limite] | 1 | 1 | passiveobject/actionobject/common/bombgunmissile.obj:23 | 独立标签保留原文。只有反引号内的销毁条件设置计时器 |
| [transparent on meet player] | 3 | 3 | sample/passiveobjectsample.obj:92 | 与本地角色相交时渐变透明，工厂可强制启用 |
| [trap] | 3 | 3 | passiveobject/actionobject/breakableobject/iceshisuke.obj:12 | 整数 1 标记陷阱。MAP 原始行号标识实例，未指定父对象时由房主控制动作 |
| [under gravity] | 3 | 3 | passiveobject/actionobject/trap/snowball.obj:19 | 整数 1 启用重力 |
| [vanish on move collision] | 57 | 57 | passiveobject/actionobject/monster/dimensiongate/cosmofiend/insent/steam.obj:13 | 移动受阻后销毁，缺省启用，显式值仅 1 开启 |
| [width] | 2013 | 2013 | passiveobject/monster/characterstatue/launchjol.obj:1 | 地面足迹宽、深，按 X、Y 顺序读取 |
