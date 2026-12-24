# 物品说明使用的脚本声明

适用版本和对应 EXE 地址见[物品悬停](../resources/item-hover.md)。注册表、声明读取与界面分离。客户端用本地 Script.pvf 查原路径和正文。脚本引用保存表号和键，按 string.lst 查中文词条。装备、堆叠物品、技能和宠物分别使用表 3、13、12、16。缺失的可选译文不显示内部键。单独查技能名只消费 SKL 的 [name]，完整 SKL 仍按技能解析器校验。

## EQU 和 STK

[ItemFields](../../crates/pvf/src/equipment/info.rs) 顺序保存各声明、参数及子段，结束标签只归并它对应的子段。字符串参数保留原大小写，数值按原读取器转换。对同名的多条 [piece set ability] 和 [skill levelup] 保留顺序。独立的 [if]、[then]、[enchant]、[set ability] 中的字段不进入基础属性。此处是说明用途的字段读取，未执行这些段的战斗逻辑。

| 声明 | 数据和使用范围 |
| --- | --- |
| [name]、[name2]、[flavor text] | 各为一个文本或表引用。主副名与附加说明分别绘制 |
| [explain]、[basic explain]、[detail explain] | 直接说明优先，后两者共同存在时显示简详切换提示 |
| [icon] | IMG 相对路径与非负帧号。装备和可堆叠物品共用编号查询 |
| [weight] | 单件克数。非零时在名称下方左侧显示 kg，最多三位小数 |
| [finish point price] | 非零时不显示金币售价，来自 EQU 或 STK 的整数 |
| [price]、[value] | 单件价格和价值。出售单价优先取 [value]，未设置或为 −1 时取 [price]，再应用价格表首个倍率与当前耐久。堆叠数量不参与计算 |
| [rarity]、[attach type]、[minimum level]、[usable job] | 稀有度整数、附着类型字符串、等级整数、职业列表。封装位、职业和角色等级来自实例和会话 |
| [required skill] | EQU 根技能编号。城镇按本职业技能生效等级决定 041D 颜色，异职业按首个允许职业查询技能名并标红。详见[普通装备穿戴条件与说明](equipment-wear.md) |
| 武器实例 attribute 低五位 | 9CC1E0..9CC1E7 传入 FFEDD568。9C3FA8..9C4033、9C4098..9C412F 在对应的基础攻击后读 +B0、+C8，非零时分别用 2041、2042 显示无视防御的物理、魔法攻击力。正值沿用传入颜色，负值用 FFAC8FAF。强化和增幅共用[装备属性](equipment-stats.md)中的 469016 分支，异次元选项另列。440210 在管理器 +4E8 为 7～10 时跳过这两行，这些特殊模式未在本次验证范围内 |
| 防具、首饰实例 attribute 低五位 | [装备属性](equipment-stats.md)的 469218、469277 分别生成物理、魔法减伤。9C41AB..9C4417 在物防后读取 +B8、+C0，用 2043、2045。9C447D..9C46AB 在魔防后读取 +D0、+D8，用 2044、2046。整数和百分比分别判零，正值取 FFEDD568，负值取 FFAC8FAF。百分比按 44A260 取至多两位小数，直接使用表中单位。仅基础说明输出，附魔和套装段不重复。tests/test_item_hover.py 的 test_defense_upgrade 对照原指令计算和离屏说明，未验证 2C、2D 选项比较分支及原客户端完整窗口 |
| 实例 enhance_type、enhance_value | 9CC1FF 在基础属性之后调用 9C9E50。128 显示 5339 的异界气息说明，1～4 按 533A～533D 显示[增幅结果](equipment-stats.md) |
| [equipment type]、[sub type]、[durability] | 穿戴类型及类型参数、子类、耐久上限。装扮实例的耐久字段是选择项序号 |
| [stackable type]、[stack limit]、[cool time] | 类型和参数、持有上限、毫秒数。职业材料和普通材料使用同一说明词条 |
| [hp recovery]、[mp recovery] | 加法或百分比、恢复量、时间、作用对象 |
| [active status recovery]、[my status] | 异常名称、可恢复等级、作用对象，或状态名、概率及后续状态参数 |
| [stat change]、[stat change duration] | 按操作符、数值和属性名读取三元组，持续时间另带作用对象 |
| [equipment physical attack]、[equipment physical defense]、[equipment magical attack]、[equipment magical defense] | 两个数值。当前城镇展示使用第一项，保留第二项 |
| [physical attack]、[physical defense]、[magical attack]、[magical defense] | 力量、体力、智力、精神，均为整数 |
| [HP MAX]、[MP MAX]、[MP MAX rate]、[HP regen speed]、[MP regen speed] | 上限、上限变动率、恢复速度。每分钟恢复量按 HP、MP 各自的系数换算 |
| [attack speed] | 千分值。武器基础攻速只显示[攻速档位](../resources/item-hover.md)，其他部位的非零基础攻速显示百分比 |
| [move speed]、[cast speed]、[stuck resistance]、[inventory limit] | 速度和回避以千分值输入，负重从克转千克 |
| [anti evil]、[hit recovery]、[rigidity]、[jump power]、[physical critical hit]、[magical critical hit]、[stuck] | 独立数值。命中率按原 Miss 方向变号 |
| [elemental property]、四种元素的 attack、resistance 及 [all elemental resistance] | 元素攻击、属性强化、单项或总抗性。具体字段和词条顺序见[属性消费者](../../crates/client/src/game_ui/item_info/content/attributes.rs) |
| 各异常的 resistance、[all activestatus resistance]、[piercing resistance] | 异常抗性与药剂效果共用状态名称，原始整数保留正负号 |
| [skill levelup] | 职业、技能编号、等级变化量三元组，按职业注册表回查 SKL |
| [avatar select ability]、[avatar jewel target type]、[enchant] | 复用[装扮和徽章](equipment.md)的选择项、镶嵌掩码和属性，按实例每六个字节读取孔类型与当前徽章编号 |
| [item aura] | 属性名、运算符、数值、半径。8D718A 解析，9BF6E0 处理单件或计件，9D2690 处理整套。效果采用原模板和两次百分号转义 |
| [room list move speed rate] | 浮点倍率，9D6845 乘 100 后使用 4E36 的城镇内移动速度格式 |
| [set name]、[set item]、[set item master]、[set ability] | 套装名称、成员编号列表、主件编号与属性段。主件 −1 表示无引用。整套生效检查穿戴实例和所有成员耐久 |
| [part set index]、[piece set ability] | 查 etc/equipmentpartset.etc 的部位表及关联 EQU。按 ETC 顺序显示部位。计件段首项为件数，随后是属性子段，独立于成员标色判断达标状态。详见[套装验证](../resources/item-hover.md#119-号套装说明窗口) |
| [parameter basic explain]、[parameter detail explain]、[fullset explain]、[fullset basic explain]、[fullset detail explain] | 属性和套装作用域的文本。部分计件脚本中参数说明直接跟结束标签，保持空值 |

## 关联表

- [stat random variation] 取自 etc/etcparameter.etc，依次为 HP、MP、力量、体力、智力、精神、装备物攻、物防、魔攻、魔防、元素抗性、所有元素抗性、异常抗性、所有异常抗性及属性强化。每组两个整数。[实例计算](../../crates/game/src/item.rs)从当前装备的 additional 字段开始顺序抽取，不修改全局随机数。
- CHR 的 [weapon skill info] 按武器子类取四个倍率。神枪手的取出速度复用 etc/gunnerdefaultguninfo.etc 的 [integer] 第十项。
- [creature species] 查 creature/creature.lst。[宠物读取](../../crates/pvf/src/equipment/creature.rs)使用 [start level]、[max level]、[parent max level]、[learn overskill level]。普通与终结技能分别读取 [skill type]、[over skill type]、[skill recovery time]、[over skill recovery time]。[skill string] 每两个文本组成名称与正文。[skill level values] 和 [over skill level values] 按两整数一组表示低值和高值，允许空段。
- [creature minimum level] 是宠物装备的需求等级。[creature physical attack]、[creature magical attack]、[creature skill consume mp rate]、[creature skill charge time rate]、[creature skill over charge time rate]、[creature experience amount rate]、[creature physical critical hit]、[creature magical critical hit]、[creature stuck] 分别取编号 09C5 至 09CD 的格式。

## 装备品级与价格表

[公共表读取](../../crates/pvf/src/equipment/tables.rs)从当前归档中读取以下两份文件。

- equipment/oldequipmentstatinfolist.dat 共 18,432 条。每条为装备编号及 33 个整数，顺序为十项基础属性、四种属性抗性、所有属性抗性、十七种异常抗性、所有异常抗性。配合 etc/etcparameter.etc 的 [stat random variation] 确定先后顺序，使用实例种子。品级根据装备攻防的第一项数值和变化上限计算，不能直接显示 [grade]。
- equipment/pricetable.tbl 的 [비율] 后依次为 200、150、225。随后 [1] 至 [30] 各有 100 个整数。此版本背包悬停使用首个倍率，分母为 1000。其余倍率与分段数据保留在表中。

分档、显示位置与原函数的复核范围见[实例品级、重量与出售价格](../resources/item-hover.md#实例品级重量与出售价格)。
