# CHR 角色档案

`dnf_pvf::character::Document` 解析当前 Citris EXE 已确认的全部 CHR 标签，覆盖六份实际职业档案的全部声明，包括动作、攻击信息引用、初始值、成长、觉醒、抗性、技能和武器参数。选角页面已改用此解析器读取 `[rest motion]`。解析器只保存声明；后续角色运行时已消费部分初始属性与武器命中资料，硬直恢复的消费范围见[角色打击反馈](../resources/hit-feedback.md)，不代表成长与完整伤害结算已经接通。

本次范围是声明解析与动作路径查询。普通攻击连段、跳跃攻击、移动和奔跑的执行规则，以及 ANI/ATK 消费者、输入判定、声音与联机结算，都需要各自的机制证据；CHR 解析通过不代表这些行为已经实现。

通用角色机制审阅补充：`0x907B59..0x90815B` 的动作与攻击信息路径分支不会改写当前属性段和转职段，路径穿插后仍须向此前选中段写入属性。整数改为复用 `0x899580` 的公共语义，支持十六进制位模式和单精度小数向零截断；不能把原读取器接受的小数当作词法错误。新增 Python 回归覆盖初始、成长、觉醒段的路径穿插及正负小数、十六进制整数。

## 依据和版本

唯一游戏资源来源为本机 Citris-60，运行时仍直接读取完整的 `dnf-client/Script.pvf`，不保存提取条目目录。当前六份实际档案为：

- `character/swordman/swordman.chr`
- `character/fighter/fighter.chr`
- `character/gunner/gunner.chr`
- `character/gunner/atgunner.chr`
- `character/mage/mage.chr`
- `character/priest/priest.chr`

固定 EXE 为 `raw-exe/DNF.exe`，SHA-256 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`，PE 基址 `0x00400000`。这是本机已清理文件的静态证据，不是原发行版身份或运行行为的动态证明。

[机器记录](evidence/chr-exe.json)保存 EXE、PVF 和逐条目摘要、全部标签比较位置、抗性名称表和来源声明；[逐指令记录](evidence/chr-exe.txt)保存所选区间。`python tools/chr_evidence.py --check` 在临时目录重建并逐字节核对。

| 地址 | 已确认范围 |
| --- | --- |
| `0x9071B0` | CHR 读取入口；打开脚本、调用 `0x912020` 重置目标，通过 `0x89ADB0` 读取标签 |
| `0x899580`、`0x899610` | 公共整数、浮点数读取 |
| `0x89A4B0`、`0x89ACE0` | 公共字符串读取，接受字面字符串与字符串表引用 |
| `0x9072F7` | 连续读取五个 `[growtype name]` 参数 |
| `0x9073A0`—`0x907599` | 切换初始值、五个成长段及各自的两个觉醒段目标指针 |
| `0x9075B3` | 读取两个 `[awakening name]` 参数 |
| `0x907359` | `[jump speed]` 单独写入职业记录 `+0xBE4`，不属于某个属性成长段 |
| `0x90763C`—`0x907A22` | 十九个具名数值属性 |
| `0x908520`—`0x908575`、`0xFECD38`—`0xFECD7C` | 十七个异常状态抗性名称及公共读取循环 |
| `0x907B23` | `[module damage rate]` 读取四项 |
| `0x907B59`—`0x90815B` | 单动作、动作列表及独立攻击信息声明 |
| `0x908160`—`0x908445` | 武器声音块、命中信息与技能参数，按原顺序填入武器记录 |
| `0x908494`—`0x90851E` | `[upgrade weapon attack power rate]` 的六组双参数 |

归档中的 `sample/charactersample.chr` 是过时示例，不作为当前格式或数值依据。它只有四个转职名、三项 `[module damage rate]`，`[weapon hit info]` 行也更短；其中 `[deelement resistance]`、`[deadlystrike resistance]` 不在当前 EXE 抗性表中。解析器拒绝这些内容，不补参数、不添加旧版兼容。

## 文本和分段

复用公共 CP949/BOM 解码与词法分析，词法错误直接失败。标签查询统一 ASCII 小写；文本值保留原大小写和反斜杠。字符串用反引号，空字符串有效；`<表号::键名>` 保存为 `TextValue::Reference`，不在解析时替换语言文本。路径查询遇到尚未解析的字符串表引用会明确失败，调用方不能把引用键当成 ANI 路径。

`[initial value]`、`[growtype N]`、`[awakening N]` 是切换当前属性目标的标记，没有同名结束标签。结构中保存 `initial`、按编号保存的 `growtypes` 及每个成长段的 `awakenings`，同名属性不会跨段覆盖。`[awakening name]` 属于当前成长段。动作及攻击信息路径声明保留当前属性段；其后的属性继续写入此前选择的段。

解析器要求职业、五个转职名和宽度。未声明的可选字段保留 `None`，显式空列表保留 `Some([])`；不填零值或推算继承值。未知标签、同一目标内的重复唯一字段、错误分段、缺参、多余参数、未闭合或错配列表、非有限数值均明确报错并给出标签行号。重复列表项和重复技能编号保留原顺序，不去重。这里的严格错误检查不模拟 EXE 对畸形输入的所有宽松行为。

| 标签 | 参数和保存位置 |
| --- | --- |
| `[job]` | 一个文本值，保留如 `` `[swordman]` `` 的正文 |
| `[growtype name]` | 五个文本值 |
| `[width]` | 两个有符号整数 |
| `[jump speed]` | 一个有符号整数，根级独立字段 |
| `[initial value]` | 无参数，进入初始值段 |
| `[growtype 1]`、`[growtype 2]`、`[growtype 3]`、`[growtype 4]`、`[growtype 5]` | 无参数，进入对应成长段 |
| `[awakening 1]`、`[awakening 2]` | 无参数，进入当前成长段下的觉醒段 |
| `[awakening name]` | 两个文本值，保存在当前成长段 |
| `[skill]`…`[/skill]` | 零组或多组“技能编号、等级”整数配对，属于当前属性段；零等级不删除 |
| `[awakening skill]`…`[/awakening skill]` | 相同配对结构，属于当前觉醒段 |
| `[category]`…`[/category]` | 零个或多个文本值，属于当前属性段 |
| `[module damage rate]` | 四个数值，属于当前属性段，保留原始顺序 |

## 数值属性

以下每个标签读取一个有限数值，保存在当前属性段的 `values` 中，标签键统一为小写。无论现阶段是否使用，都完整解析。

| 分类 | 全部标签 |
| --- | --- |
| 初始值和成长的数值字段 | `[HP MAX]`、`[MP MAX]`、`[physical attack]`、`[physical defense]`、`[magical attack]`、`[magical defense]` |
| 元素抗性 | `[fire resistance]`、`[water resistance]`、`[dark resistance]`、`[light resistance]` |
| 容量、恢复和动作参数 | `[inventory limit]`、`[HP regen speed]`、`[MP regen speed]`、`[move speed]`、`[attack speed]`、`[cast speed]`、`[hit recovery]`、`[jump power]`、`[weight]` |
| 当前 EXE 抗性表 | `[slow resistance]`、`[freeze resistance]`、`[poison resistance]`、`[stun resistance]`、`[curse resistance]`、`[blind resistance]`、`[lightning resistance]`、`[stone resistance]`、`[sleep resistance]`、`[burn resistance]`、`[weapon break resistance]`、`[bleeding resistance]`、`[piercing resistance]`、`[stuck resistance]`、`[confuse resistance]`、`[hold resistance]`、`[armor break resistance]` |

EXE 的这些属性分支会先将读取值乘以 `0xDD38A0` 的 `10.0`，再经整数转换存入不同宽度的字段。本解析器保留脚本单位的数值，不进行该运行时存储转换，也不计算最终属性。后续消费不能把读取成功等同于公式、取整和存储位宽已经还原。

运行时基础属性由 `dnf-game::character::attributes` 消费，保留原声明与运行时值的区别。`8FE040` 的正负半值远离零取整、字段宽度、初始单位还原、属性重置及当前/最大 HP 的原有范围见[角色基础属性与 HP 生命周期](../resources/character-attributes-hp.md)。后续已接入全部 36 项的公共等级/转职成长与现有消费者，字段宽度、十八级分界及力量/智力、体力/精神的派生关系见[角色自身通用属性、成长与属性联动](../resources/character-common-attributes.md)；觉醒技能、账号奖励和模式/装备修正不能由此推定完成。

实际鬼剑士 CHR 初始 `[hit recovery]` 为 `600`，`[move speed]` 为 `850`；两者直接来自脚本。CHR 中并没有名为“命中率”的当前独立标签，不能仅凭 `[stuck resistance]`、`[weapon hit info]` 的名称就断定最终命中率公式。

## 动作和攻击信息

| 标签 | 参数 |
| --- | --- |
| `[waiting motion]`、`[move motion]`、`[sit motion]` | 一个文本路径 |
| `[damage motion 1]`、`[damage motion 2]`、`[down motion]`、`[overturn motion]` | 一个文本路径 |
| `[jump motion]`、`[jumpattack motion]`、`[rest motion]` | 一个文本路径 |
| `[throw motion 1-1]`、`[throw motion 1-2]`、`[throw motion 2-1]`、`[throw motion 2-2]` | 一个文本路径 |
| `[throw motion 3-1]`、`[throw motion 3-2]`、`[throw motion 4-1]`、`[throw motion 4-2]` | 一个文本路径 |
| `[dash motion]`、`[dashattack motion]`、`[getitem motion]`、`[buff motion]`、`[back motion]` | 一个文本路径 |
| `[simple rest motion]`、`[simple move motion]` | 一个文本路径 |
| `[attack motion]`…`[/attack motion]`、`[ghost motion]`…`[/ghost motion]`、`[etc motion]`…`[/etc motion]` | 零个或多个文本路径，按原顺序保留 |
| `[jumpattack info]`、`[dashattack info]` | 一个文本路径，保存于独立的 `attack_info` |
| `[attack info]`…`[/attack info]`、`[etc attack info]`…`[/etc attack info]` | 零个或多个文本路径，保存于独立的 `attack_info` |

列表下标从零开始，仅表示该声明表内的位置。公共单动作是具名字段，不人为分配统一动作编号。普通攻击和其他攻击信息也有独立列表，不把 `[etc motion]` 的下标直接当成 `[etc attack info]` 的下标。

`Document::motion(tag, index)` 和 `Document::attack(tag, index)` 对列表要求显式索引，对单项禁止索引。未声明或空路径返回 `None`；列表越界明确失败，空字符串不会被移除而使后续索引变化。`resolve_path(chr_path, path)` 相对 CHR 所在目录定位文件，复用 PVF 的斜杠和 ASCII 大小写规范化。

```text
cargo run -p dnf-tools --bin pvf-tool -- chr dnf-client/Script.pvf character/swordman/swordman.chr
cargo run -p dnf-tools --bin pvf-tool -- chr-path dnf-client/Script.pvf character/swordman/swordman.chr motion "[attack motion]" 2
cargo run -p dnf-tools --bin pvf-tool -- chr-path dnf-client/Script.pvf character/swordman/swordman.chr motion "[move motion]"
cargo run -p dnf-tools --bin pvf-tool -- chr-path dnf-client/Script.pvf character/swordman/swordman.chr attack "[jumpattack info]"
```

## 武器和主体图像

| 标签 | 当前格式 |
| --- | --- |
| `[weapon wav]`…`[/weapon wav]` | 可重复的文本列表，每块占一个武器位置；空块也保留，不限定声音项数 |
| `[weapon hit info]`…`[/weapon hit info]` | 每行两个文本值、一个整数、三个数值；行按武器位置保存 |
| `[weapon skill info]`…`[/weapon skill info]` | 每行四个数值，保留顺序 |
| `[upgrade weapon attack power rate]`…`[/upgrade weapon attack power rate]` | 六组双数值，保留顺序 |
| `[body image path]` | 一个文本值，保留 `%04d` 等原始声明，不在解析时替换 |

`[weapon hit info]` 的字面类型验证为 `[blow]`、`[cut]`、`[burn]`、`[etc]` 之一，以及 `[blood]`、`[no blood]` 之一。引用形式保留，等待调用方解析后再消费。整数写入当前武器记录 `+0x18`，三个数值依次写入 `+0x20`、`+0x28`、`+0x30`；技能参数依次写入 `+0x38`、`+0x40`、`+0x48`、`+0x50`。`4E4200、4E4260` 分别取命中资料的 `+0x28、+0x30` 修正物理、魔法技能的[耐久消耗率](equipment-combat.md#普通地下城的装备耐久)。

后续[角色打击反馈](../resources/hit-feedback.md)调研补齐了 `4DECC0` 的安装副本消费者：当 ATK 未覆盖时，当前武器的攻击类型和出血开关、`+0x18` 整数和 `+0x20` 第一个数值分别补入攻击资料。整数经 `4F9350` / `4FB830` 用于攻击方与受击方的命中暂停，首个数值进入普通受击硬直倍率。其余两个数值仍保留原顺序，未将它们推断成已实现的战斗参数。

## 验证

```text
.venv/Scripts/python -X utf8 tools/verify_chr.py
```

结果保存在 `artifacts/chr/verification.json` 及同目录日志，构建使用独立的 `target/chr-verification`，不覆盖正在运行的程序。Python 独立正则读取六份实际 CHR，将 Rust 结构重新展开后逐项比较，共核对 1327 条声明的参数、顺序和所属段；另覆盖当前 EXE 全部抗性表项、空占位、重复声音块、技能零等级、未解析文本引用、动作和攻击信息的索引边界以及畸形脚本失败。过时样例单独验证为失败。

验证还构建整个 Rust 工作区并执行严格 Clippy，复核既有 LAY/EQU 解析和鬼剑士九层 Rest 的离屏像素消费者。未使用 computer-use，也未执行原客户端的普通攻击、跳跃、移动或奔跑验收。
