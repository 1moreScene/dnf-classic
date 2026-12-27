# PVF 读取与脚本清单

当前范围包括容器原格式读写、条目完整性检查、文本词法识别、文本和二进制 ANI 结构解析、二进制 ANI 重编码、完整 UI 控件记录解析、全部条目的文件类型统计和标签清单。其他脚本的语义及完整游戏运行时仍需逐项实现。

## 已实现

- [斯顿雪域](charnak.md)记录七个地下城、任务迷宫和封印地图的怪物、AI 角色、陷阱、物件、原指令与双端回放。[逐项记录](evidence/charnak.tsv)区分自然选招和直接进入攻击动作。

- [陌路者要塞](fortress.md)记录热血八番街、绿都格罗兹尼的任务迷宫、怪物、APC、物件、陷阱和联机回放。

- [鬼剑士、剑魂与剑圣](swordman.md)记录未转职技能、转职与觉醒技能的适合度、动作、命中和组队消息，另列出各项验证范围。

- [地下城恢复](consumables.md)和[物品召唤、经验加成](item-summons.md)记录普通消耗品的使用条件、原版特效、同伴消息及通关结算。

- [异常状态参数表 ActiveStatusTable_ex.etc](active-status.md) 记录十种标签、状态编号、时长分派和专有参数。

- [全部物品脚本标签调研](items/README.md)：全量清点 31,030 份 EQU、STK、CRE、PET，区分注册入口与文件后缀，逐标签记录已有含义、原样例注释、参数实例、EXE 定位及待证范围；这是调研资料，不表示全部物品机制已经实现。

- [徽章镶嵌](emblem.md)记录装扮孔位、徽章颜色、暂放和覆盖、命令 214 与常驻属性。
- [默认装备、强化和增幅](equipment-stats.md)的脚本结构、实例取值、面板和战斗消费。
- [普通装备穿戴条件与说明](equipment-wear.md)记录所需技能、职业和等级、异界气息、增幅说明、解封顺序与命令 19 的校验。
- [EQU 声明解析与装备属性消费](equipment-consumption.md)：普通装备公共读取、直接属性、原 EXE 对照及后续前置机制清单。
- [普通装备套装的实例消费](equipment-sets.md)记录计件档位、耐久与主件、属性和技能资料安装与穿脱恢复。
- [普通装备的条件、光环与对象](equipment-effects.md)记录事件、范围属性、增益、扣料、被动对象及召唤的已接入路径与缺口。
- [普通装备的攻击元素属性与命中修正](equipment-attack.md)：武器应用门、ATK 元素保留、逐来源命中修正、穿脱恢复及控制端伤害消费。
- [元素属性强化与属性抗性的消费链](elemental-attributes.md)：九字段的实例品质、公共整数安装、面板、实际攻击筛选、伤害与 HP 通知边界。

- [角色累计经验阈值和 SP 表](experience.md)的读取、校验及升级发放规则。

- 标准 GUID 头及 Citris AES-128-CBC 头的 Classic CRC32 PVF；Citris 默认密钥为 32 个 `0`，也可显式指定密钥。
- 分块目录解密、目录与每个条目的 CRC32 校验；CRC 包含对齐填充，条目校验使用文件编号作初始值。
- 目录长度、文件数量、路径、条目范围、目录填充及规范化路径重复检查；缺失、损坏、不支持的格式以错误结束。
- 路径采用 CP949，查询统一反斜杠为斜杠并仅折叠 ASCII 大小写；原始路径拼写保留。
- 按虚拟路径列举、读取文本、导出原始解密字节、输出词法单元和生成清单。
- 两种 ANI 共用全局参数、图像路径、每帧碰撞框、图像引用和帧参数。全部 22 个文本 ANI 已解析，78,589 个二进制 ANI 逐字节重编码一致。见 [ani.md](ani.md) 的同版本 EXE 证据和载荷表。

- UI 的两个标签、15 种工厂控件、字符串及整数计数、动态单选参数和公共文字样式；全部 14 个 UI、120 个控件完整解析。详见 [ui.md](ui.md)。
- 按原格式替换已有 PVF 条目，保留原有封装、编号、原始路径及未修改正文；详见 [container.md](container.md)。
- 当前 EXE 已确认的全部 CHR 声明及六份实际职业档案完整解析，提供动作和独立攻击信息的索引查询；属性数值暂不接入计算，过时样例明确拒绝，见 [CHR 角色档案](chr.md)。
- 当前归档全部六份 LAY 的动作声明、角色页面命名限制及职业介绍 ETC、编号清单；EQU 注册、装扮全标签和消费范围见[装备与装扮](equipment.md)。悬停时的 EQU、STK、CRE 和套装字段见[物品说明](item-info.md)。逐标签范围及未完成语义见[角色外观与页面脚本](character-appearance.md)。
- 当前 EXE 主解析器的全部 [ATK 标签](atk.md)、[SKL 标签与逻辑键索引](skl.md)；声明解析与命中、伤害、技能对象执行分别验收，保留来源畸形文件诊断。
- 原 [EtcParameter 与 CreatureCommon](etcparameter-creaturecommon.md) 的有序声明和公共伤害参数装载；54 个 ETC 标签的数据保留与其余机制的实际执行范围分别记录。
- 本版本十份 TWN 和 1776 份 TIL 完整解析，另有一份原始截断 TIL 保留诊断，见 [TWN、MAP、TIL 与场景 OBJ](town-map-tile.md)。
- [WDM 选图](wdm.md)、[DGN 地下城脚本](dgn.md)和[地下城 MAP](dungeon-map.md) 共用场景与等级声明。64 份登记 DGN 和 1354 份登记 MAP 均可解析。洛兰的迷宫、通道和首次加载见[进图协议与验证](../resources/dungeon-entry.md)。

- [OBJ、ACT 与 PTL](objects.md) 包含当前独立实例、动作解释、粒子运动、[全部标签](object-tags.md)和[逐文件缺口](generated/object-gaps.json)。

## 文本词法范围

基准编码为 CP949；存在 BOM 时显式选用 UTF-8、UTF-16LE 或 UTF-16BE。无 BOM 时先严格解码 CP949，失败后仅在完整字节串是合法 UTF-8 时使用 UTF-8，并在清单中记为 `utf-8-no-bom-cp949-invalid`。本次归档中有 26 个这样的条目。两种解码均可接受时保持 CP949；这不是对文本原始编码的绝对证明。任何路径均不插入替代字符。无 BOM 且含非制表符、回车、换行的低位控制字节时，分类为二进制；这只是清单分类规则，不代表识别了其内部格式。

反引号包围字符串，`[...]` 在字符串和注释之外识别为标签；`//` 与 `/* ... */` 分别处理为行注释和块注释。其他内容保留为原始词法单元，包括 `<include>` 和 `<n::key>`。通用词法层不展开 include 或本地化引用、不推断标签参数、不验证标签配对、不执行嵌入 PVF 的程序。独立 UI 解析器在此层之上验证 UI 标签、记录边界和控件参数。

标签清单保留大小写、空格及结束标签，不把反引号中的枚举字符串算作标签。`.str` 的 `key>value` 词条表、`.txt` 说明文档和 `.log` 工具日志记录为非脚本文本，不从正文抽取标签。位置以解码后 UTF-8 字节为单位，行号从 1 开始。未结束的标签、字符串及块注释会产生明确诊断，清单仅保留已解析前缀；`tokens` 命令在此情况下返回失败。

`generated/README.md` 列出每种扩展名和分类数量；`generated/types/` 记录各类文本标签、出现次数、文件数及实例位置；`generated/inventory.json` 提供机器可读清单、全部诊断、归档哈希和逐条目内容摘要。每次扫描都读取并校验全部条目，CRC 错误会中止生成。

## 尚未支持

- `ChannelScript.pvf`：本地文件不符合当前支持的两种外层封装。已纳入版本哈希清单，未尝试猜测解密。
- `0x81A79011` 编辑器变体：不是当前实测 `Script.pvf` 的格式，校验失败时直接报错，没有兼容回退。
- 103 个未按目标 EXE 布局完整解析的二进制 ANI，均已记录路径、哈希和诊断；不自动套用其他版本布局。
- PVF 中 ANI 之外的二进制文件内部结构，包括 `stringtable.bin`。其余文本类型的解析范围见各自文档。NPK 中的 IMG 由独立 `dnf-npk` 库解析，见 [NPK / IMG](../resources/npk-img-rust.md)。
- UI 所需的 ANI 视觉播放已接入，见 [UI 控件接口](../resources/ui-controls.md)；游戏对象、碰撞、影子和声音设备消费者尚未完成。结构解析不代表这些运行时机制已完成。

因此，清单覆盖全部 PVF 条目及各自的支持状态，不代表全部脚本类型或标签行为已经实现。

## 格式证据

本阶段以同版本实际 PVF 的全量 CRC32 检查和独立 Python 解密结果为数据证据。容器布局、默认密钥和分块规则参考 `Citris60-Server/src/Citris60.Server/Pvf/PvfReader.cs` 与 `PvfConverter.cs`；词法规则参考 `PvfScriptHelpers.cs` 的 `ItemScriptTokens`。这些参考文件的哈希均已固定在版本清单。

参考代码提及 `DNF.exe` 的 `0x00BF3670`、`0x00B352B0` 以及 Citris.dll 钩子地址，本阶段未在 EXE 中独立复核这些调用链，因此不将这些地址标为已证实的官方实现证据。

具体容器字段及校验算法见 [container.md](container.md)。依赖 API：AES 块解密使用 RustCrypto `aes`，CP949 解码使用 `encoding_rs::EUC_KR`，CRC 初始值使用 [`crc32fast::Hasher::new_with_initial`](https://docs.rs/crc32fast/1.5.0/crc32fast/struct.Hasher.html#method.new_with_initial)。实际解析行为以锁定依赖后的自动化验证为准。
