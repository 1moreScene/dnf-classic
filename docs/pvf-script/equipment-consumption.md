# EQU 声明解析与装备属性消费

此前实现普通装备声明、直接属性与公共消费入口，复用已有 PVF、物品字段、装扮属性、实例品质、强化、增幅、角色属性和技能等级机制。**没有完成全部 EQU 标签的运行时语义。** 全部标签资料见 [EQU 调研](items/equ.md)，保留声明不表示效果已经执行。

2026-12-16 按部位 9 至 18 复核 11,696 件注册装备，接入击退、浮空、武器 ATK 弱点追加、HP 变化调速与异常修正。见[普通装备字段、原程序证据和剩余缺口](equipment-fields.md)。

2026-12-16 接入手镯和称号的 [条件赋予攻击元素](equipment-effects.md#条件赋予攻击元素)，并将普通怪物的本体命中接入装备事件 0。独立对象已接入[直接父对象攻击资料复制和装备召唤战斗](equipment-combat.md)。附魔见[卡片及徽章](enchant.md)。

2026-12-14 已实现普通装备套装的实例计件、常驻属性、技能等级及 `[skill data up]` 公共消费，见 [普通装备套装](equipment-sets.md)。

2026-12-15 在副本接入了根段和套装条件调度、常驻与临时光环、部分增益、耗材、被动对象和召唤。原始证据、实际消费范围和缺口见[普通装备的条件、光环与对象](equipment-effects.md)。

2026-12-15 后续进展：补齐 `[elemental property]` 到本体 ATK、元素伤害和已有控制端扣血的传递；`[stuck]` 改为攻击安装时逐来源追加，移除命中现场的重复汇总，见[攻击元素属性与命中修正](equipment-attack.md)。

同日补齐九种强化/抗性字段的[完整消费链](elemental-attributes.md)：公共能力保留原整数精度，实例品质、套装和徽章进入同一属性所有者，真实 ATK 筛选抗性后连接原伤害及 HP 消费；普通非致死直接命中仍按原码清除延迟同步标记，不增加报文。

来源仍为本机 Citris-60，未使用互联网实现或其他版本资源。原 EXE SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`；项目 PVF SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。来源 PVF 版本 50325、哈希及正文差异见 [来源说明](items/README.md)。本轮没有修改 PVF 或添加素材。

## 公共入口与范围

原装备入口 `8DC296 → 8D3360` 与 STK 的 `[enchant]` 共用属性读取器。项目同样复用 `equipment::Ability`。类型仍取 `FECB70` 的 23 项表；注册在 `stackable.lst`、后缀为 `.equ` 的设计图不进入装备入口。

24,332 个装备注册项全部通过声明校验：12,513 件装扮沿用已有解析，另外 11,819 份武器、称号、防具、首饰、宠物及宠物装备现在保留字段树并校验支持的直接字段。当前归档在非装扮根作用域实际使用 51 种直接属性标签。角色消费仍限部位 9～18；宠物声明可以解析，不表示宠物能力已经执行。

| 原声明 | 本轮解析和消费 |
| --- | --- |
| `[name]`、`[name2]`、`[explain]`、`[basic explain]`、`[detail explain]`、`[flavor text]`、`[set name]` | 反引号或 `<表号::键>`，复用物品说明字符串解析；引用键不会变成界面文字。 |
| `[icon]`、`[field image]`、`[icon mark]`、`[extra icon]` | 字符串路径和整数帧号，重复 extra icon 保留顺序；声明校验不代表落地或覆盖绘制全部完成。 |
| `[equipment type]`、`[usable job]`、`[minimum level]`、`[durability]`、`[part set index]`、`[grade]`、`[rarity]`、`[sub type]` | 从根作用域严格读取，嵌套段不能覆盖工厂字段；已有职业、部位、耐久回退、强化和武器子类消费者继续复用。 |
| `[required skill]` | 根作用域单个有符号整数。缺省或 −1 无要求。其余编号保留到运行时目录，供[穿戴与物品说明](equipment-wear.md)查询。 |
| `[weight]`、`[price]`、`[value]`、`[repair price]`、`[finish point price]`、`[cool time]`、`[creation rate]`、`[cash]`、`[medal]`、`[expiration date]`、`[usable period]` | 按原 `899580` 校验整数；已有说明、重量和售价继续读取。[修理](npc.md)与[强化及增幅](upgrade.md)另有独立的实例事务。 |
| `[attach type]`、`[move wav]` | 字符串校验；不将附着类型简化为交易布尔值。 |
| `[HP MAX]`、`[MP MAX]`、四维，以及速度、恢复、负重、跳跃、僵直等已有角色属性 | 整数读取，复用品质和角色属性入口。速度千分值等单位不在解析时提前换算；重量不追加为角色体重。 |
| `[equipment physical attack]`、`[equipment magical attack]`、`[equipment physical defense]`、`[equipment magical defense]` | 严格保存两个整数；`466FB0` 对应的既有实例基础值及品质抽取继续使用首项，不用第二项另造随机过程。 |
| 各元素/异常抗性、`[all elemental resistance]`、`[all activestatus resistance]` | 复用 `character::ATTRIBUTE_TAGS` 和已有抗性、面板、伤害封送。抗性不等于异常状态施加机制已经完成。 |
| `[fire attack]`、`[water attack]`、`[dark attack]`、`[light attack]`、`[anti evil]`、`[rigidity]` | 整数进入已有属性强化、抗魔及僵直消费者。 |
| `[physical critical hit]`、`[magical critical hit]`、`[stuck]`、`[MP regen speed rate]` | 原 `899610` 浮点读取；修复 MP 恢复倍率之前按整数读取的问题。 |
| `[MP MAX rate]` | 原 `8D34B8 → 899E60(1, 0)`：单精度输入加 0.5，经 CRT 向零截断后还原为浮点，交给既有 MP 上限倍率。例如 1.25→1、1.5→2、−1.25→0。 |
| `[room list move speed rate]` | 原 `8D7B76` 浮点读取；普通装备现在与装扮共用 `Bonuses.room_speed`，进入已有城镇速度入口。原消费者见 [装备与装扮](equipment.md)。 |
| `[skill levelup]` | 根作用域读取带方括号职业名、技能编号、等级变化量和结束标签。共用 `SkillLevelAdjustment` 和已有 `4E2F70` 对应技能安装入口，处理本职业、公共职业、已学与等级上限。 |
| `[elemental property]` | 与 ATK 共用原 `899A30` 枚举；只在武器承担部位及攻击启用 `[weapon damage apply]` 时追加有效元素，保留原 ATK 元素。 |

`EquipmentParameters`、`ItemFields` 是项目 Rust 类型名，不声称已恢复原 C++ 类型名。字段树保存标签原拼写、行号、参数词法种类和实际闭合状态；结束标记以闭合状态表示。条件、整套、计件等子段独立保存，同名段和参数顺序保留。

`Catalog.item_info` 复制已校验的普通装备字段，品质只修改实例副本。角色详情或等级变化后仍从基础资料重新合并一次；反复消费不会修改注册表，卸下沿用默认装备规则。强化、增幅和面板/战斗复用 [既有证据链](equipment-stats.md)，没有新增协议字段。

已消费字段缺参数、多参数、错误词法种类、非有限数值、越界整数、重复直接字段及必需段未闭合会产生诊断。这是项目严格输入校验，不据此宣称原 EXE 对所有畸形脚本采用相同错误处理。

## 同名标签的作用域

真实装备 `equipment/character/swordman/weapon/ssword/sswd_sajinchamsa.equ` 的四个 `[then]` 段各含单条 `[skill levelup]`，职业参数是 `swordman`，没有独立 `[/skill levelup]`。它与根作用域带方括号职业名的列表不同。根列表原位置为 `8D7870..8D7973`，条件效果另有 `8D5623` 起点。本轮只保留条件参数，不调用常驻技能等级读取或消费。

同样，`[then]`、`[set ability]`、`[piece set ability]` 内的 HP、攻击、技能等不能因同名就追加到单件基础值。字段树校验也不代表整个条件语言语义已验证。

## 需要前置机制或补齐证据的部分

以下声明不添加单件特判。最初范围未包含新前置机制；后续用户已授权普通装备套装及其涉及的其它前置机制。该范围内继续补齐完整原证据链和公共机制，不再次询问相同依赖；其余额外范围仍按项目要求确认。

| 部分及原标签举例 | 已有基础 | 尚缺的前置机制或证据 |
| --- | --- | --- |
| 普通装备套装：`[set item master]`、`[set item]`、`[set ability]`、`[part set index]`、`[piece set ability]` | 已补齐主件、耐久、生效、精确计件键及穿脱数据流，接入常驻属性、技能加级和技能资料修正。 | 套装附带的条件、光环、异常及对象等仍待完成；见 [实例消费与证据范围](equipment-sets.md)。 |
| 条件效果：`[if]`、`[then]`、`[cooltime]`、`[module]`、`[time]`、`[target]`、`[probability]`、`[stat]`、`[restore]` | `8D3360` 声明、当前实例及部分装扮效果读取。 | 装备事件、条件对象、模式、概率单位、共享冷却、持续状态、更新/释放、死亡/换装/过图恢复、命中/属性消费者、控制端和联机收发。 |
| 光环：`[item aura]`、`[aura active]` | 参数及说明。 | 公共对象筛选、距离、队伍关系、叠加、离开范围撤销和联机结算；不作为本人永久加成。 |
| 附魔、卡片：STK `[enchant]`、实例 enchant | [个人附魔](enchant.md)、实例查表、穿脱重算、白金徽章条件、服务端校验及持久化。 | 委托附魔和副职业任务交互。 |
| 穿戴资格涉及 `[required skill]`、`[usable job]`、`[minimum level]` 及实例增幅选项 | 已接入城镇普通穿入和换装、解封前拦截、命令 19 事务校验、技能及异界气息和增幅说明。见[原指令与覆盖范围](equipment-wear.md)。 | 特殊等级修正、控制指数、其他模式和净化操作仍待补齐。 |
| 技能数据及职业精通涉及 `[skill data up]`、`[skill]` | 已接入七项技能资料修正及查询时消费，保留部位、模式、来源和穿脱恢复。[职业精通](mastery.md)已关联五类防具与各职业武器子类型。 | 条件状态中的修改、转职自动学习和各技能专属动作另核。 |
| 攻击特性：`[elemental property]`、`[elemental weapon]`、`[attack info]`、`[increase damage]`、`[increase critical damage]`、`[add absolute damage]`、`[add absolute defense]`、`[HP drain]`、`[MP drain]`、`[ignore defense]` | 已有伤害封送、属性强化、部分 ATK；已接入[条件增伤、暴击增伤和受击防御](equipment-conditions.md)，另已完成本体攻击的 `[elemental property]`、条件 `[elemental weapon]`、逐来源 `[stuck]`、`[push aside]`、`[lift up]` 及武器 `[attack info]` 的弱点安装与伤害。 | 专用对象的继承覆写、其余攻击特性安装/撤销、命中/伤害优先级与叠加、吸取仍待补齐。条件动作 [`[add absolute damage]`](../resources/damage-number.md) 已接入普通地下城的怪物目标，根标签另行核对。 |
| 被动对象、召唤、异常：`[passive object]`、`[summon monster]`、`[summon apc]`、`[active status control info]`、`[change status on change hp]` | 角色的异常修正、HP 变化调速与已支持的[状态和对象](equipment-effects.md)。 | [装备召唤](equipment-combat.md)已接入 MOB 和 APC 的战斗流程，APC 退场动作、继承值的使用和部分控制端路径待核对。 |
| 装备专用资料 `[int data]`、`[custom animation]`、`[custom wav]`、`[spectrum]`、`[y move dash speed]`、`[hardcoding cooltime]` | [按装备工厂、角色动作、称号及战斗对象分派](equipment-fields.md)。 | [称号](titles.md)中 192 件能加载主动画，含 3 件有越界帧。26495 的主动画原档异常。未实现的职业技能入口及其他类型的 `[string data]` 和 `[special ability]` 仍须分别核对。 |
| 宠物及宠物装备：`[creature species]`、`[creature minimum level]`、各 `[creature ...]` | EQU 类型、CRE 注册、CreatureCommon 和说明。 | 创建/孵化/装备、等级/进化、饱食度/喂食、充能/MP、AI/动作/伤害、控制端和收发；部位 19～22 不进入角色直接属性。 |
| 交易、期限、修理、掉落、制作、兑换：价格/附着/耐久/期限、`[creation rate]`、`[need material]`、`[output index]`、`[user power war point]` | 声明、说明、背包移动、发放和强化实例数值。 | 完整资格、物品状态生命周期、数量/货币事务、失败/回滚、持久化和协议，解析字段不执行流程。 |

其余未知含义和样例专有标签仍见 [待证清单](items/pending.md)。这里区分运行时前置和证据缺口；样例注释、原字符串或局部分支执行不能替代整条机制验证。

## 证据与验证

[本轮证据](evidence/equipment-parser-exe.json) 保存 16 个直接属性分支的原 VA、字段偏移、读取入口、次数、指令和区间 SHA-256，以及 `899E60`、原常量和 17 项公共元数据读取位置。已有证据来源也记录在 JSON 中。

`tests/reference_equipment_parser_exe.py` 在 Unicorn 内执行原分支、原保护对象写入和倍率舍入。标签匹配、输入整数及浮点词法器是夹具边界；`899E60`、CRT 舍入和保护值赋值仍执行原指令。没有动态运行完整原客户端或宣称条件/联机机制完成。

```powershell
.venv/Scripts/python.exe -X utf8 tools/equipment_parser_evidence.py --check
.venv/Scripts/python.exe -X utf8 -m unittest discover -s tests -p test_equipment_parser.py -v
.venv/Scripts/python.exe -X utf8 -m unittest discover -s tests -p test_equipment_stats.py -v
target/debug/pvf-tool equipment-verify dnf-client/Script.pvf
```

新 Python 测试覆盖完整注册表、16 个原参数分支、双值、浮点及倍率舍入、元数据、非法声明、作用域、真实条件技能形式、普通称号城镇速度、普通装备技能、重复装载和卸下恢复。`equipment-verify` 的 `ability_tags` 是直接属性入口识别的根标签；`retained_tags` 包含元数据、外观及待实现机制，不能整体解释为“均未消费”。

本轮验证结果：新增 7 项 Python 测试，以及既有 `EquipmentStats`、`EquipmentScripts`、`ItemSets` 的 13 项回归全部通过。套装说明的 Rust 探针由 Python 调用，覆盖 487 套定义、313,294 个组合案例；这是说明与激活显示验证，不是普通装备套装运行时属性已经完成的证明。
