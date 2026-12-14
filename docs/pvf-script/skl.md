# SKL 技能声明与逻辑键索引

## 说明文字的属性参数

[技能详情窗口](../resources/skill-info.md)通过 `562990`、`562DC0` 分别读取 `[basic property]`、`[level property]`。两端等级均包含，按声明顺序选取第一个符合的区间。模板后的每组三元组按占位符顺序消费。

- 第一项为 -1 时，第二项是 `[level info]` 的零起始列号，取预览等级的原值。
- 其它情况将前两项分别作为 `[static data]` 的首尾索引，使用 `BC7400` 及技能最大等级插值。等级列与静态参数越界时取零。结果乘第三项的单精度比例后写回单精度。
- 编号 01E2、01E5、01E8 为 `<int>`、`<float1>`、`<float2>`。整数经 `449F70` 舍入；浮点经 `44A260` 确定显示精度，去掉末尾多余的零。词条内的 `\n` 强制换行，`%%` 占一个百分号的宽度。

## 声明和逻辑键

固定 EXE 及完整反编译见 [ATK 证据说明](atk.md)。SKL 入口 `0x91D720`，模式筛选 `0x91D200`，模式表初始化 `0xCFAC30`，命令解析分支 `0x91E4C7`。`SkillDocument` 保留原声明顺序、行号、重复记录和模式归属；声明 AST 与 `CNRDSkill` 的消耗、冷却及职业入口执行分开。

| 标签 | 参数 |
| --- | --- |
| `[name]`、`[name2]`、`[explain]`、`[basic explain]`、`[command key explain]` | 一个文本或 `<表号::键>` 语言引用 |
| `[maximum level]`、`[required level]`、`[required level range]`、`[required guild level]`、`[required guild level range]`、`[skill class]`、`[durability decrease rate]` | 各一个整数 |
| `[purchase cost]`、`[skill fitness growtype]`、`[skill fitness second growtype]`、`[limit count]`、`[skill under cooltime effect]`、`[static data]`、`[purchase gsp]`、`[purchase gold]` | 整数列表，以对应结束标签收束 |
| `[pre required skill]` | 每行两个整数，以对应结束标签收束 |
| `[consume item]` | 每行三个整数，以对应结束标签收束 |
| `[steel learning skill]` | 四个整数 |
| `[type]` | 一个文本；原分支为 active/passive |
| `[growtype fitness]`、`[growtype maximum level]` | 五个整数 |
| `[second growtype fitness]`、`[second growtype maximum level]` | 十个整数 |
| `[casting time]` | 两个整数，分别为首级、最高等级的准备时间，单位毫秒。模式和等级表见下文 |
| `[cool time]`、`[start cool time]`、`[shake screen]`、`[skill command advantage]` | 各两个整数 |
| `[consume MP]`、`[maintain MP]` | 各两个浮点数 |
| `[auto limit count reduce]`、`[league ban]`、`[auto cooltime apply]`、`[seal enable]`、`[is linked blast]`、`[linked blast add point]`、`[linked blast dec point]` | 各一个整数 |
| `[weapon effect type]` | 一个文本；原分支为 none/physical/magical |
| `[icon]` | 普通图像文本、帧整数、禁用图像文本、帧整数 |
| `[command]` | 原指令词法序列，以 `[/command]` 收束，由公共 `CNCommandChecker` 消费 |
| `[level info]` | 首个整数为每级列数，随后整数列表，以 `[/level info]` 收束；零列空表合法 |
| `[basic property]`、`[level property]` | 两个等级范围整数、说明文本，随后每个格式参数为两个整数及一个浮点比例，以对应结束标签收束 |
| `[skill preloading image]` | 文本列表，以对应结束标签收束 |
| `[dungeon]`、`[pvp]`、`[warroom]`、`[death tower]` | 模式区块，以对应结束标签收束 |

原十二项模式表的 0、1、2、3、5、8 共用 dungeon；4、9 共用 pvp；6、7 共用 warroom；10 为 death tower；11 段名为空。筛选按原声明顺序消费公共声明、dungeon 回退及选中模式。空模式段不会清掉 dungeon 参数。属性说明重叠范围替换属于技能对象安装阶段，AST 不丢弃重复声明。

公共运行时 `SkillDataTables::from_document` 按选中模式构造静态值、等级列、MP、施法时间、冷却及物品表。职业/公共技能来源编号另行传入：原 `0x91E014..0x91E080` 仅在公共技能编号 6 的分支将 MP 端点乘单精度 0.9，不按模式 6 处理。等级插值使用原 `0xBC7400` 的分支顺序，最大等级一直接选择第二端点；整数表在插值之后截断。`[skill command advantage]` 的两项依次为冷却、MP 优惠，实际消费者乘双精度 0.001 后从既有倍率中减去。

`91DEBB..91DEFE` 比较 `[casting time]` 后读取两个整数，分别写入声明 `+1A0` 和 `+1A8`。按模式筛选后，后一次声明覆盖前一对端点。`564E22..564E8A` 用 `[maximum level]` 减一和当前等级减一调用 `BC7400`，经 `C5C294` 截断，逐项追加到实例 `+1A0` 的容器。`562520` 从 `+1A4` 指向的表取值，传给 `562450` 的参数来源为 5，索引为 0。普通施法使用修正后的值作为准备时间，接收状态时再应用 CHR `[cast speed]`。详见[施法进度条的计时与绘制](../resources/casting-gauge.md)。

`[limit count]` 的安装分支 `91E1B2` 每次清空原表，按声明整数逐项写入；`563D60` 把声明 `+1C8` 复制到实例 `+1B8` 容器，实际元素首址在 `+1BC`。`4F3340` 为空表返回零，否则按传入等级减一直接读取，-1 使用当前等级；不做插值或 MP 表的上限钳制。Rust 对原本会非法访问的等级明确返回错误。`[auto limit count reduce]`、`[auto cooltime apply]` 默认均为一并保留原整数。前者零关闭、其它值启用；后者在 `4E9CE0` 接收链中仅值一调用 `+750`、值 -1 调用 `+754`，其它值不发起这两种冷却操作；`[league ban]` 默认零，`4F31F0` 仅将值一判作禁止。`[type]` 默认 active 零，passive 一，未知文本保持已有类型。84 组声明顺序、重复清空和边界整数由原完整安装分支生成期待值；211 组次数读取包含空表与直接索引，未把原未定义访问当作有效游戏行为。

`skill/rdarkeyindex.dat` 的读取入口是 `0x91D460`。`command_key_indexes` 支持编号后连续多个名称，同名名称以后一次赋值覆盖。九项实际名称为 UP、DOWN、LEFT、RIGHT、SKILL、ATTACK、JUMP、CREATURE、BUFF。这是逻辑键，不能当作键盘扫描码。

公共指令结构沿用 `STKeyCommandUnit`、`STKeyHistoryUnit`、`CNCommandChecker` 原名。逗号、`!`、`~` 将当前组间隔分别设为 300、150、1000 毫秒并结束组；数字指定按住时长；`&` 把此前组设置为持续按住前置条件，再开始新组。触发文本为 DOWN、DOWN_ONCE、UP、UP_ONCE，缺省 DOWN_ONCE。原 `0x4E8140` 的公共双击方向指令使用 500 毫秒，不能直接套用 SKL 逗号缺省值。

数值复用 [ATK 的公共读取转换](atk.md)，语言引用完整保存，不把键当名称显示。`pvf-tool skl` 输出单文档，`skl-verify` 扫描全部 757 个来源 SKL，输出完整标签计数和诊断。两份缺少 level info 结束标签及过时 sample 格式明确诊断，不擅自修补来源 PVF。


技能指令在 `563D60` 初次装载时，先复制原声明，再从首个只含 LEFT 或 RIGHT 之一的组开始反转后续各组，前置按住键同时按原条件反转。需要方向变体时，原声明在表首插入，反转结果留在第二项；不能按直觉调换方向或无条件反转所有组。无普通按键组时不安装指令。`skill/commands.rs` 以公共检查器的记录索引实现 `CNRDSkill` 指令状态，避免匹配状态双份保存。

`5619D0` 仅在技能 `+328` 的状态允许值改变时更新每条指令的 enabled 字节，值等于允许且 `+330` 禁止标记为零；重复设置不刷新，也不清理锁存状态。完整 `561800` 在禁止标记非零时立即返回，保留原优惠标记；其它情况下每个失败命令清优惠、首个成功命令设优惠。一条命令返回方向四，多条时第一项为方向一、其它项为零；空表保留原优惠。`B472E0` 还要求指令指针已经注册在公共检查器的链表里，Rust 的绑定索引必须来自同一个检查器的注册结果。

404 组安装上下文执行原完整安装分支，256 组允许/禁止/优惠/命令状态上下文共 2,816 次操作执行原完整 setter 和叶匹配函数；仅原 CRT HeapAlloc 的存储及已有保护值构造由隔离夹具提供。全部 754 个有效来源 SKL 另做实际 Rust 指令装载烟测，三个原文件诊断保留；该烟测不声称执行原完整文件词法读取器。上挑的来源指令只产生一条 SKILL 命令，按键编号来自原逻辑键表。
