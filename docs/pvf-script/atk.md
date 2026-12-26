# ATK 攻击信息声明

角色、怪物、被动对象与 ACT 切换的攻击资料统一通过 `AttackInfo::from_script` 读取。严格检查和运行时安装各保留独立入口。参见[播放读取与源码地址](passive-playback.md)。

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
| `[active status]` | 状态文本、概率浮点、等级整数，再按下表读取。34 份来源以单独的 `[none]` 结束。严格检查报告缺参，运行时依旧调用三个数值读取器，文件末尾返回零，错误类型消耗当前词元 |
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

`pvf-tool atk` 输出单个文档，`atk-verify` 扫描全部 3016 个来源 ATK，输出成功声明的标签计数及逐文件诊断。来源 `[catch object]` 等主解析器没有的标签不能按另一版本补实现。严格入口保留未知标签和参数错误，运行时按原入口已经完成的赋值继续。

### 读取边界

- `8A19D0 → 43B330` 重置，`8A1A46/8A2C22 → 89ADB0` 查找根标签。未知标签经 `8A2BED` 诊断后再次查找。遇到游离实参时 `89AE06` 清除成功标志，后面即使找到标签也不恢复，`89AF16 → 8A2C2C` 结束安装。未安装的后缀不能继续生效。
- `899580/899610` 取走一个非数值词元后返回零。文本走 `89ACE0`，失败分支 `89AD92` 不修改目的串。枚举与 hit info 两个文本共用 `EBP-2C`，hit wav 在 `8A2879` 直接写攻击资料的 `+158`，独立保留上次的音效名。
- [Python 比对](../../tests/test_character_attack_info.py) 的播放用例逐一读取全部 3016 份来源，包含[严格诊断清单](evidence/atk-script-diagnostics.json)中的文件。原入口保留查标签、整数、浮点和字符串四个读取器，比较每个安装字段、属性集合与状态向量。夹具提供词元、编码转换、日志、堆和保护存储构造，未执行原文件词法器或整场战斗。

### 结算范围

- `4BE45B..4BE49D` 在霸体与死亡判定之前检查受击反应。`[none]` 跳过受击反应，`[damage except human]` 对类别 18 的目标跳过受击反应。这个判断不取消伤害结算。
- `4FDE4D..4FDEAB → 4FB5B0` 查询目标类别，`C3/C4` 独立标记人型、建筑护甲。仅当 18、19、20 三类护甲都不存在时才置 `C5`。因此只带神圣护甲的目标三项都不乘，混合人型与建筑护甲可同时乘两项。角色攻击、怪物互击和指定目标的即时攻击均使用目标 MOB 模板缓存的结果。模式满足 `441A70(-1)` 且目标含人型护甲时，`4C02C6..4C0372` 在请求异常之前缩放攻击副本。
- 普通碰撞 `4FEF15..4FEF25` 与指定目标 `6BEA9D..6BEAA7` 开启 `4FAF50` 的 STUCK 检查。发送端按已安装的 `+108/+110`、计入本次后的历史数、最近攻击者、背击及双方修正计算。`43E50C` 在尚无命中记录时返回 1000000000。正概率才抽取随机数，随后生成 13 的命中种子。接收端 `944433` 沿用通知标记，STUCK 不提交成功事件及伤害。详见[公共命中分派](../resources/character-damage.md)。
- MOB 的 `[stuckbonus on damage]` 从 `904B32..904BAE` 依次写 `+634/+63C/+644/+64C`。`50CC43..50CCDE → 92AC90` 按等级分别插值至 `+2550/+2554`。原型 `+5D8 → 7AE9B0` 返回 `+241C`，`4BD192..4BD1E1` 仅在物理攻击时按来源 `+1C4` 选择原型 `+134/+138`。普通实现 `43E3D0` 查询类型位 0x11。特殊对象覆盖、所有附加属性和跨模式恢复时钟尚未逐一验证。
- `4C1CB4..4C1D58` 将 hit info 的 burn、mana burn 分别交给 `472690/472880`，以负伤害、1000 毫秒建立独立实例。`5AEEC6 → 5AEF65` 与 `5AFBE0 → 5AFC8D` 按插值的累计整数差调用 HP 或 MP 请求，角色走已有控制与同步入口。怪物与召唤物也使用对应资源。控制权变化、恢复余额和通知时限见[怪物 MP](../resources/monster-mp.md)。

### 两个 drain 开关

`8A2817/8A2851` 把非零整数安装为开关。原重置 `43B9C5..43BA30` 清零，构造复制 `4AFAF1..4AFB18`、赋值 `4B0644..4B06DF` 都保留这两项。来源的 9 条 HP 和 45 条 MP 声明中，MP 的原始数值包括 1、20、100、200。写入开关后已不能区分这些正值。

`4FD290` 获得攻击资料后，在 `4FD5CF..4FD61C` 取忽略防御、绝对伤害、暴击、背击暴击和伤害倍率。这里从 `+100` 到 `+1B4/+1BC` 没有读取 `+1A4/+1AC`。在 `4C1CAA..4C1D60` 资源分派，[原指令测试](../../tests/test_monster_mp.py) 安装五种 hit info，各配两种 HP、三种 MP 参数，监视 `+1A4..+1B3`。30 组均未访问这两个字段，只有类型 2、4 进入分时处理。普通类型仍直接结算 HP。没有在这些路径附加吸血、吸蓝或额外报文。此结论限于已验证的分派与伤害路径，未证明所有特殊对象的虚函数均不使用这些字段。装备脚本入口 `8D7812..8D786B` 写入另一结构的 `+320/+321`，不能当作 ATK 消费证据。

本地双角色消费者已接入 `[damage reaction]`、`[push aside]`、`[lift up]`、`[bounce]`、`[ignore weight]`、`[knuck back]` 和 `[hit info]` 的存活、无防御及异常状态分支。`4DECC0` 对缺省命中资料从当前 CHR 武器行补齐安装副本，不修改来源 ATK。命中暂停和普通硬直倍率的来源及尚未接入的环节见[角色打击反馈](../resources/hit-feedback.md)。

原安装把 `[HP drain]`、`[MP drain]`、`[weapon damage apply]`、攻击对象开关、`[stuck prob increase]` 和 `[ignore defense]` 的整数转为非零布尔值，而 `[ignore super armor]`、`[ignore weight]`、`[bounce]`、`[knuck back]` 保留整数。`[human active status rate]` 乘原 f32 的 0.01，存为倍率。属性文本的无属性编号 4 会清空先前属性集合；有效属性由原红黑树去重并排序。

怪物的异常等级分两次安装。Citris-60 的版本和映像指纹见[比尔马克帝国试验场](vilmark.md)。8A1D90、8A1DC3 先保存编号和脚本整数。504570 → +68C → 5113B0 以第二参数传入实例等级，513106 至 513159 写入怪物。512D6B、512ECB、513019 在复制跳跃、普通、附加攻击资料后遍历三个槽，跳过 +48 为 18 的项。512D9B 和 40FF90 把等级加到 +6C，不改脚本模板。普通表写入 +1BD8，附加表写入 +428。

项目在普通攻击表、抓咬及抓取读取附加表时共用 `AttackInfo::from_monster_script`。调用 4C0372 时已经完成加法，4BA9DC 仍拒绝等级零。直接请求、角色技能、被动对象和 0E 接收不在此处额外加级。未将独立跳跃状态 7 或 ACT 动态替换文件推断为普通槽调用。测试 `test_vilmark.py` 在隔离映像上运行三条加法循环和 402180，分别核对空槽、偏移零和负偏移。

怪物直接创建的被动对象另走 `4AA360`。基础 ATK 位于 +5D8，`4ACFAE` 起将三个原始等级偏移保留在 +85C。登记父对象时 `4AA39D` 取 +1DC 写入 +7A4，`4AA438` 判定怪物类型后，`4AA444…4AA4B2` 对 +620 的三个非空槽分别取原偏移加父等级写入 +644。项目在 `PassiveObject::set_monster_creator` 安装基础槽，保留派生另行改写的攻击资料。原指令回放见 `tests/test_doll_master.py`，实例见[人偶玄关](doll-master.md)。

原重置保留三个异常状态槽，但脚本每次按第一槽是否仍为 `[none]`（18）选择第零或第一槽；第三条声明继续使用第一槽。标量覆盖，参数向量追加，`[weakness]` 不读取持续时间，因此复用槽时保留已有持续时间。FECD90 的状态名表含 `[element]`，不含 `[weakness]`；后者仍走脚本专门的参数读取分支，不能为它补造状态枚举。未识别的状态名保留所选槽的原状态，后续标量及参数照原顺序安装。
