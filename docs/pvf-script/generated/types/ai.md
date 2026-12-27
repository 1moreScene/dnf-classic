# .ai 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：2569；解密后总字节数：861787；带词法诊断文件：0。

下表区分脚本读取与场景执行。角色按键表、怪物动作槽及尚未接入的事件见 [AI 与 ACT 核对记录](../../ai-act.md)。

内容分类 `text_lexed`：2569 个文件。示例：

- aicharacter/_weresist/swordman/tombstone/ai/fight.ai
- aicharacter/_weresist/magician/penguin/ai/destinationselect.ai
- aicharacter/swordman/sajin/ai/movemethod.ai

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/ai pattern] | 2551 | 2549 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:30 | AI 脚本结束标记。 |
| [/thik] | 1 | 1 | monster/newmonsters/crimebuffalo/grim_crimebuffalo/ai/destinationselect.ai:49 | 归档中的异常结束拼写。读取两个分支后，错误码 2 不撤销已登记的子树。 |
| [/think] | 8783 | 1678 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:27 | 当前判断结束，回到外层。 |
| [/thkink] | 1 | 1 | monster/act8/chiefsars/ai/action.ai:121 | 归档中的异常结束拼写。读取两个分支后，错误码 2 不撤销已登记的子树。 |
| [ai pattern] | 2571 | 2562 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:1 | AI 根入口。按脚本所有者和难度装入，已编译不代表场景可执行全部操作。 |
| [attack success] | 79 | 79 | aicharacter/fighter/myre_striker/ai/event.ai:3 | 变量 16。545770 初始化本轮环境，目的地树读取未写入时的 -1。54632F 在攻击成功事件写 1，后续选取目的地不继承该值。 |
| [check item slot cooltime] | 23 | 15 | aicharacter/swordman/pit/ai/action.ai:3 | 从一开始的快捷栏序号。空槽、越界和到期返回假。STK 按物品号或共享组查询，EQU 按穿戴部位查询。 |
| [check key cooltime] | 32 | 21 | aicharacter/fighter/slummyprincessparis/ai/action.ai:50 | 按名称查按键序号。检查该实例的按键流冷却，到期时返回假。 |
| [check party buff on] | 6 | 5 | aicharacter/priest/santa/ai/wisdom_pattern.ai:13 | 按职业、技能号取得增益类别，查询选中队员有效附加对象。圣职者 19 和 24 共用类别 37。 |
| [check skill on] | 44 | 38 | aicharacter/swordman/gsd_awaken/ai/action.ai:3 | 查询本职业当前有效的技能对象、射击编号或职业状态。技能未开启或未命中职业分支时返回假。 |
| [check target direction] | 3 | 3 | aicharacter/swordman/sayoung/ai/notenoughhp.ai:32 | 目标是否在朝向一侧。横坐标相同返回假。 |
| [check use skill] | 416 | 236 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:3 | 先查等级、冷却和 MP，再按职业检查念气珠数量、枪手技能 56 至 58 的独立使用时刻或白虎放置距离。 |
| [combo] | 3 | 3 | aicharacter/fighter/jisun/ai/event.ai:7 | 变量 31。读取攻击角色当前连击数，545470 在命中后重启 1500 毫秒时钟，5464C0 到期清零。 |
| [command] | 34 | 30 | monster/newmonsters/goblin/guardianarcher/ai/action.ai:3 | 变量 52。初值 −1，由怪物 ACT 的 0x34 第三类命令更新，正时长到期后复位。 |
| [cube item number] | 43 | 42 | monster/newmonsters/dragon/scasa/ai/event.ai:63 | 变量 53。技能使用通知中消耗 3037 的数量，由 546030 写入事件槽。 |
| [distance] | 3 | 3 | monster/newmonsters/direzie/ai/event.ai:15 | 变量 20。受击入口按攻击归属对象的距离是否达到 150 写入 1 或 0。near 和 far 由 OperatingValue.lst 解析。 |
| [false] | 7792 | 1630 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:8 | 条件不成立时执行的分支。 |
| [hit] | 82 | 80 | monster/newmonsters/direzie/ai/event.ai:11 | 变量 17。怪物和地图 AI 角色在目标回调中处理，未发生 STUCK 时写入 1。 |
| [hp] | 369 | 261 | aicharacter/swordman/pit/ai/action.ai:43 | 变量 2。当前 HP 与上限分别写入单精度槽，带百分号的比较先求当前值占上限的百分比。 |
| [import ai] | 553 | 238 | aicharacter/swordman/gsd_awaken/ai/action.ai:13 | 文件名没有目录时从所属对象的 ai/ 读取，已有分隔符时使用原归档路径。执行选中的子树。 |
| [last result] | 1098 | 411 | aicharacter/fighter/die_fighter/ai/action.ai:16 | 变量 7。后续分支可以比较随机结果、范围内对象数或队伍人数，直至下一次写入。 |
| [mp] | 47 | 45 | aicharacter/_weresist/gunner/4gen1ghost_meca/ai/action.ai:3 | 变量 3。读取当前 MP，带百分号时按当前值与上限计算比例。 |
| [my active status] | 14 | 4 | monster/newmonsters/bantu/_rabbitbird/ai/event2.ai:38 | 按编号或 OperatingValue.lst 名称检查自身的活动异常。53A600 对 18 排除加速和祝福，对 19 遍历全部，其余只检查指定槽。 |
| [my attack] | 166 | 80 | aicharacter/fighter/myre_striker/ai/event.ai:7 | 变量 39。在技能使用事件比较技能编号，在攻击事件比较角色 +22B4 的当前攻击技能。 |
| [my hp down] | 47 | 33 | aicharacter/magician/limlim2/ai/event.ai:3 | 检查变更前的 HP 大于指定值，变更后的 HP 小于或等于指定值。% 按上限换算，+ 使用原值。 |
| [my level] | 57 | 22 | aicharacter/priest/santa/ai/event.ai:18 | 变量 49。当前对象等级。is in range() 包含两个端点。 |
| [my state] | 64 | 42 | monster/newmonsters/goblinkingdom/bombgoblin/ai/action.ai:3 | 变量 14。当前对象的状态编号。 |
| [party member alive] | 1 | 1 | aicharacter/priest/heal_soldier/ai/action.ai:6 | 查询所选队员的存活状态，无参数。 |
| [party member hp] | 8 | 7 | aicharacter/priest/santa/ai/movemethod.ai:24 | 变量 46。按所选队员的实际 HP 和最大 HP 计算百分比。 |
| [return str] | 521 | 255 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:6 | 按名称查找 AI 角色的按键流，返回第一个匹配下标，未命中为 −1。 |
| [return] | 9238 | 2395 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:25 | 数值结果转为整数。反引号内的值按名称查 AI 角色按键表，即使内容全是数字。怪物攻击使用 MOB 原始下标。 |
| [second type] | 22 | 22 | monster/newmonsters/bantu/_rabbitmedusa/ai/event.ai:8 | 变量 54。560AE0 检查普通转职等级上限均不为正，且二次转职等级上限存在正值。 |
| [set bound] | 6 | 5 | aicharacter/_weresist/magician/kasyas/ai/destinationselect.ai:24 | 登记四个方向的活动边界。目的地按参照对象朝向交换横向两侧，遇阻逐次折半。 |
| [set friend character] | 15 | 13 | aicharacter/gunner/sr_philip/ai/destinationselect.ai:19 | 按模板号查同队 AI 角色，模式 5 接近，模式 7 在其附近活动。 |
| [set friend monster] | 14 | 13 | monster/act8/plover/ai/destinationselect.ai:14 | 按模板号查同队怪物，模式 13 接近最近的匹配对象。 |
| [set friend object] | 1 | 1 | aicharacter/fighter/anastatia2/ai/destinationselect.ai:47 | 按编号查同队被动对象，模式 8 以其为活动中心。 |
| [set party member] | 20 | 13 | aicharacter/priest/santa/ai/movemethod.ai:21 | 零选自身，正数选择登记队员，负数选择其余同队角色。越界保留原选择，空引用回到自身。 |
| [set target monster] | 13 | 13 | aicharacter/magician/aukuso_girl/ai/destinationselect.ai:13 | 读取模板号和队伍关系。−1 排除同队和队伍 200，0 限队伍 200，1 限同队。模式 6 和 9 使用。 |
| [skill cooltime correction] | 15 | 12 | aicharacter/magician/limlim2/ai/event.ai:8 | 技能编号、倍率。角色以原始冷却表重算各级时长，普通 AI 怪物直接返回真。 |
| [stat change] | 3 | 1 | aicharacter/gunner/gost/ai/event.ai:23 | 变量 15。53C306 遇到它后再读取一次变量，按后一个变量执行比较。 |
| [state] | 10 | 5 | aicharacter/gunner/hesus/ai/jumpcannon.ai:3 | 变量 4。545841 取所属对象当前状态，545855 写入条件变量。 |
| [target active status] | 4 | 4 | monster/newmonsters/realsky/mirkius/ai/event.ai:6 | 按编号或 OperatingValue.lst 名称检查目标的活动异常。53A600 对 18 排除加速和祝福，对 19 遍历全部，其余只检查指定槽。 |
| [target distance] | 178 | 178 | aicharacter/swordman/sajin/ai/movemethod.ai:3 | 变量 10。调用 408580 和 4A6CE0 计算到目标的对象距离，地图 AI 角色按当前目标查询。 |
| [target state] | 395 | 220 | monster/act8/wooden_doll/ai/action.ai:42 | 变量 11。所选对象的状态编号。 |
| [think] | 8741 | 1645 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:2 | 按真假标记分别登记子树，先后顺序不限。缺少的结果槽初始化为 −1。直接嵌套使用真分支。 |
| [true] | 7913 | 1645 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:5 | 条件成立时执行的分支。 |
| [use skill] | 1 | 1 | aicharacter/priest/high_hapmadan/ai/event.ai:38 | 变量 26。判断事件技能编号是否与参数相同。 |
| [void] | 5322 | 1225 | aicharacter/_weresist/swordman/tombstone/ai/fight.ai:17 | 支持攻击区域、冷却、ACT 触发器开关、随机、场景计数、队伍人数与 damage check()。累计伤害达到阈值后清零并重启时钟。 |
