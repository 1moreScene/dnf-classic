# ATK 攻击信息声明

被动对象播放时按令牌消费整数和浮点数。缺参、额外参数和字符串复用规则与严格诊断分别保留。参见[播放读取与源码地址](passive-playback.md)。

固定 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。入口 `0x8A19D0`，缺省数据重置 `0x43B330`，公共整数读取 `0x899580`，浮点读取 `0x899610`。完整反编译及限制见 [character-runtime-rea.json](../resources/evidence/character-runtime-rea.json)。声明解析不代表命中或伤害结算已经完成。

`AttackDocument::parse` 保留声明顺序、重复标签、原行号和文本枚举。原根标签比较区分大小写，只有 `[HP drain]`、`[MP drain]` 使用这里的两个大写缩写，其它原标签保持小写；AST 内部名称统一为小写，不能借此接受原入口不识别的拼写。文本不擅自纠正，例如 `[hit horizontal]` 不是原分支识别的 `[hit horizon]`，安装消费者保留既有值。

整数允许十进制、十六进制位模式和浮点数；浮点先读取为 f32，再经 `0xC5C294` 向零截断。非有限数值、溢出、不完整参数及未知根标签明确诊断。

| 标签 | 参数 |
| --- | --- |
| `[damage]` | 一个浮点数 |
| `[absolute damage]`、`[damage bonus]` | 一个整数 |
| `[attack type]` | 一个文本；原分支识别 physic、magic、ignore defense |
| `[weapon damage apply]`、`[attack myself]`、`[attack friend]`、`[attack enemy]` | 各一个整数，原安装时转为非零布尔值 |
| `[elemental property]` | 一个文本；`0x899A30` 识别 fire/water/dark/light element，其它返回无属性编号 4 |
| `[active status]` | 状态文本、概率浮点、等级整数，再按下表读取。模板 61113 的 SpecialForce 两份 ATK 出现单独的 `[none]`。若下一项已经是新标签或文件末尾，仅保留该状态文本，安装时使用空状态 18，不吞后续字段。原版对该缺项的容错尚未确认 |
| `[damage reaction]` | 一个文本；识别 none、damage、down、damage except human |
| `[push aside]`、`[lift up]` | 各一个整数 |
| `[critical hit]`、`[stuck]` | 各一个浮点数 |
| `[stuck prob increase]`、`[knuck back]` | 各一个整数 |
| `[weakness]` | 两个浮点数，与 active status 的 weakness 记录不同 |
| `[bounce]`、`[ignore defense]` | 各一个整数 |
| `[human damage rate]`、`[fort damage rate]`、`[monster damage rate]` | 各一个浮点数 |
| `[HP drain]`、`[MP drain]` | 各一个整数 |
| `[hit wav]` | 一个文本 |
| `[attack direction]` | 一个文本；识别 hit lift up、hit horizon、hit down |
| `[hit info]` | 攻击类型文本、出血文本、一个整数、一个浮点数；攻击类型识别 blow/cut/burn/etc/mana burn，出血识别 no blood/blood |
| `[hit direction]` | 一个文本；识别 auto/front/back/outer/inner |
| `[ignore super armor]`、`[ignore weight]` | 各一个整数 |
| `[human active status rate]` | 一个浮点数 |
| `[is hit number increasing]` | 一个整数 |

[异常状态](active-status.md)在概率、等级之后，除 `[weakness]` 外先读一个持续时间整数，再读以下专有整数。未识别状态文本也读取公共持续时间，但没有专有参数分支。

| 状态 | 专有整数数量 |
| --- | --- |
| blind、slow、haste | 2 |
| stone、confuse、weakness、armor break、weapon break、poison、lightning、bleeding | 1 |
| burn、bless、curse | 4 |
| freeze、stun、sleep、hold 等无专有分支状态 | 0 |

`pvf-tool atk` 输出单个文档，`atk-verify` 扫描全部 3016 个来源 ATK，输出成功声明的标签计数及逐文件诊断。来源 `[catch object]` 等主解析器没有的标签不能按另一版本补实现。原解析器报告未知标签后继续读；本项目严格入口返回错误，避免把未理解的文件带入战斗。

运行时 `AttackInfo::from_document` 对应原重置 `43B330` 和安装 `8A19D0`，由全部 2960 个有效来源 ATK、额外 100 个标量/枚举用例和 259 个状态/属性组合直接比较原入口。保留的 56 个来源诊断见 [atk-script-diagnostics.json](evidence/atk-script-diagnostics.json)，它们没有用补零或跳过标签改为成功。夹具替换文本词元提供、系统堆和保护存储构造，原重置、标签分派、数值写入、红黑树与向量操作仍执行；这不是原文件词法读取或完整战斗验收。

本地双角色消费者已接入 `[damage reaction]`、`[push aside]`、`[lift up]`、`[bounce]`、`[ignore weight]`、`[knuck back]` 和 `[hit info]` 的存活、无防御及异常状态分支。`4DECC0` 对缺省命中资料从当前 CHR 武器行补齐安装副本，不修改来源 ATK；命中暂停和普通硬直倍率的来源及尚未接入的环节见[角色打击反馈](../resources/hit-feedback.md)。

原安装把 `[HP drain]`、`[MP drain]`、`[weapon damage apply]`、攻击对象开关、`[stuck prob increase]` 和 `[ignore defense]` 的整数转为非零布尔值，而 `[ignore super armor]`、`[ignore weight]`、`[bounce]`、`[knuck back]` 保留整数。`[human active status rate]` 乘原 f32 的 0.01，存为倍率。属性文本的无属性编号 4 会清空先前属性集合；有效属性由原红黑树去重并排序。

原重置保留三个异常状态槽，但脚本每次按第一槽是否仍为 `[none]`（18）选择第零或第一槽；第三条声明继续使用第一槽。标量覆盖，参数向量追加，`[weakness]` 不读取持续时间，因此复用槽时保留已有持续时间。FECD90 的状态名表含 `[element]`，不含 `[weakness]`；后者仍走脚本专门的参数读取分支，不能为它补造状态枚举。未识别的状态名保留所选槽的原状态，后续标量及参数照原顺序安装。
