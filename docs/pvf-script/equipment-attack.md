# 普通装备的攻击元素属性与命中修正

来源为本机 Citris-60。原 EXE SHA-256：`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`；项目 PVF SHA-256：`5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。未修改来源文件、添加素材或界面文字。原地址、指令区间摘要、335 件已注册元素武器的路径及正文哈希见[证据 JSON](evidence/equipment-attack-exe.json)。

本次完成 EQU `[elemental property]` 到本体实际 ATK、元素抗性伤害及既有控制端扣血的传递；同时把 `[stuck]` 从命中现场的汇总追加移到原攻击安装阶段，保留普通装备、套装及已支持徽章的来源次序。条件、光环、异常、召唤等缺口仍未完成。

## 声明及公共读取

`8D61F6..8D6235` 读取一个反引号字符串，经 `899A30` 写入公共能力 `+200`。该函数也被 ATK 读取器 `8A1D21` 调用，项目由 `dnf_pvf::attack::elemental_property` 共用其枚举，未另建装备元素表。

| 参数 | 原返回值 |
| --- | --- |
| `[fire element]` | 0 |
| `[water element]` | 1 |
| `[dark element]` | 2 |
| `[light element]` | 3 |
| `[no element]` 及其它未识别字符串 | 4 |

比较保留原大小写行为。EQU 只从传入作用域读取，条件里的同名字段不会变成单件常驻来源；套装能力沿用精确计件选择。缺参、多参、非字符串和重复直接字段由项目严格校验，不宣称原 EXE 对全部畸形输入采用相同诊断。

`[fire attack]` 等属性强化仍走角色数值和抗性封送，不因此给攻击安装元素。

强化与抗性的后续完整消费、整数精度修复、真实品质及双方穿脱验证见[元素属性强化与属性抗性](elemental-attributes.md)。实际受击现在按 ATK 的有效元素读取目标抗性，并保留原来源强化查询顺序。

## 实例、攻击安装和释放

`47BE6A` 的公共能力复制保留 `+200`。`4DECC0` 先为来源攻击资料暂补 CHR 的缺省命中资料，再调用 `4BEBD0 → 4FD250` 复制 ATK 和清空本段命中历史，随后按部位 0～22 调用各装备 `+B8 → 46B550`。最后恢复来源 ATK，注册资料不因穿戴或攻击而改变。

`46B550` 对损坏实例查询职业同部位默认装备，再依次消费本件、已生效精确套装档位和装扮孔位/附魔来源。普通 EQU 的本件和套装复用现有 `EquipmentRules`、耐久及 `equipment_sets::collect`。徽章复用已经验证的孔位及 `enchant`；普通附魔按[实例编号](enchant.md)查询怪物卡片。

`463730` 是本次公共消费入口，其部位和应用门不能省略：

- `463736` 要求当前承担部位为 9，`463752` 要求攻击的 `[weapon damage apply]` 非零；`463765` 跳过无属性编号 4。
- 有效元素交给 `477040`，在当前 ATK 的 `+3C` 树中插入并去重，保留原 ATK 已有元素。EQU 的无属性声明不会清空它；ATK 自身读取无属性时的清空行为仍保留。
- `463902 → 46F370` 在武器门之外逐来源把 `[stuck]` 加到 ATK `+108`，每次写回单精度。不能先汇总所有来源再与原 ATK 相加。

`EquipmentAttackAbility` 是项目 Rust 类型名，不声称恢复了原 C++ 符号。活动角色首次详情、重复详情、穿脱及耐久更新会替换后续 ATK 安装所使用的来源。每次攻击从原资源副本重新安装；正在使用的副本和已经创建的独立对象不因详情重发重复累加。升级继续复用同一装备快照，不另行清空或叠加。

本次同时删除隔离命中场景在读取攻击值时的再次汇总。被动对象使用自己的 ATK，不再从来源角色直接追加普通装备的 `[stuck]`。[被动对象的攻击资料](equipment-combat.md#被动对象的攻击资料)按直接父对象创建时的值复制，属性来源标志和元素强化在命中时取得。装扮选择属性 `[STUCK_ON_ATTACK]` 仍由独立角色属性入口消费。

## 命中、伤害及联机边界

实际命中消费者读取已安装 ATK 的 `+108`；原位置为 `4FAFCE → 438B60`。属性强化经 `4FD500` 在封送时从对应抗性扣除。`9373F0` 对已安装的有效元素分别计算并选取最大的元素结果，复用[已有伤害链](../resources/character-damage.md)，没有改写面板攻击或发明新的伤害公式。

装备快照继续来自已有 MOVE_ITEMSPACE、穿戴更新及 USERINFO1。命中 0x13 的原 25 字节正文只传身份、接触信息、STUCK 与随机种子，元素由对象当前 ATK 提供；扣血继续由目标控制端经[已有受击与 HP 请求](../resources/character-hit-receive.md)执行。非控制端接收反馈不再自行计算或扣血。本次未增加协议字段，未推断官方服务器内部实现。

## 自动验证与未完成范围

```powershell
.venv/Scripts/python.exe -X utf8 tools/equipment_attack_evidence.py --check
.venv/Scripts/python.exe -X utf8 -m unittest discover -s tests -p test_equipment_attack.py -v
.venv/Scripts/python.exe -X utf8 -m unittest discover -s tests -p test_equipment_parser.py -v
```

`reference_equipment_attack_exe.py` 在 Unicorn 内执行同版本原 `899A30`、完整 `463730`、原元素树和 `46F370` 双副本保护浮点追加。分配和 ATK 词元由既有夹具提供；不是原完整客户端运行。23 部位、武器应用开关与五种枚举构成 230 组对照，另验原元素保留、去重及容易改变舍入结果的多来源顺序。

Python 还覆盖全部 335 件已注册元素武器的声明，六职业四元素的穿戴、重复详情、损坏、卸下与重新穿上，以及普通套装、徽章和重复攻击安装。无窗口探针调用正式 `ActiveCharacter`、真实 ATK 及命中接收入口，验证抗性改变实际扣血、非控制端不扣血。未启动原客户端或远端对等会话，不能据此宣称全部战斗联机等价。

本次装备攻击 6 项、EQU 解析 8 项、装备数值 4 项、套装 7 项、ATK 安装 4 项、公共伤害 4 项，共 33 项 Python 测试通过；套装回归包含 413 个定义、50,096 个组合。`cargo check --offline --locked --workspace --all-targets` 通过。

`[elemental weapon]` 的条件入口、延迟、攻击安装与武器层着色见[条件赋予攻击元素](equipment-effects.md#条件赋予攻击元素)。属性异常、被动对象继承及其余 EQU 机制见[缺口清单](equipment-consumption.md)。

攻击命中后按全部已安装元素附加 ANI，具体顺序和群怪验证见[元素属性攻击的命中特效](../resources/elemental-hit.md)。

条件动作 `[add absolute damage]` 的参数、控制权及 48081 命中流程见[地下城伤害数字](../resources/damage-number.md)。
