# 装备注册与装扮 EQU

普通装备声明、直接属性消费和需要前置机制的部分见 [EQU 声明解析与装备属性消费](equipment-consumption.md)。

本次使用仓库固定的 `dnf-client/Script.pvf` 和 `raw-exe/DNF.exe`。两者 SHA-256 分别为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`、`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。EXE 映像基址为 `0x00400000`，地址均为虚拟地址。静态分析适用于当前样本，没有验证其为未经修改的官方发行文件。

[原地址、区间摘要、装备槽表和逐标签统计](evidence/equipment-exe.json)包含各组出现次数、涉及文件数、样例编号或路径。每个标签的 `pointer_operands` 是在 `0x8D0000..0x8DF000` 中搜索对应 UTF-16 字符串地址的结果，记录的是操作数字节地址。字符串引用仅辅助定位。部分列表读取直到参数类型变化，在这个范围没有找到同名结束标签指针。项目另外检查结束标签是否匹配。原客户端对异常输入的宽容程度没有全部验证。

本机 Citris-60 当前归档 SHA-256 为 `565b9d14bc4fb1f108e82704b7bbd9d984738c113caa9eb1ecb7b175b8494d23`。两份目录按路径比较，6 个条目 CRC 不同。五个 `seahero_*.equ` 称号的绑定声明由 `[trade delete]` 变为 `[trade]`，`stackable/cash/booster_titlebox.stk` 中五个编号由 26070..26074 变为 26080..26084。注册清单及装扮正文没有发现差异。未替换归档。

## 归档与注册范围

`equipment/equipment.lst` 注册 24,332 项，全部解析注册字段、读取正文并验证 CRC。目录还有 2,585 份未注册 EQU。类型由 `0x8DBAD9..0x8DBB37` 在 `0xFECB70` 的 23 个字符串指针中查找，命中的下标写入 +A4，第二个整数写入 +6D0。目录名称不能区分全部类型，例如女神枪手使用 `at_avatar`。普通装备只解析名称、图标、类型及参数、职业和最低等级等公共字段，武器的分职业外观仍由既有读取器负责。其余普通装备标签没有完整语义。

| 槽 | 类型 | 注册数 |
| --- | --- | ---: |
| 0 | [hat avatar] | 1583 |
| 1 | [hair avatar] | 1572 |
| 2 | [face avatar] | 1314 |
| 3 | [coat avatar] | 1703 |
| 4 | [pants avatar] | 1661 |
| 5 | [shoes avatar] | 1599 |
| 6 | [breast avatar] | 1343 |
| 7 | [waist avatar] | 1316 |
| 8 | [skin avatar] | 422 |
| 9..10 | [weapon]、[title name] | 3488、201 |
| 11..15 | [coat]、[shoulder]、[pants]、[shoes]、[waist] | 1186、1130、1173、1147、1105 |
| 16..18 | [amulet]、[wrist]、[ring] | 756、748、762 |
| 19..22 | [creature]、[artifact red]、[artifact blue]、[artifact green] | 71、27、20、5 |

注册装扮 12,513 件，涉及 88 个标签拼写，含结束标签。另有 493 份未注册角色或转职效果等声明和 160 份怪物声明也使用前九种类型。连同这些脚本共 115 个标签拼写。独立审计消费这些脚本，不分配物品编号。注册装扮拒绝未知标签，读完列表、嵌套作用域和全部参数才返回。下表中“保存”表示可通过 `pvf-tool equipment` 复核数据，相关玩法尚未接入。

## 注册装扮标签与消费者

| 标签 | 当前来源参数及消费 |
| --- | --- |
| [equipment type] | 反引号类型、整数。用于注册、空间分类、穿戴槽校验、装扮行判定与绘制分组。 |
| [usable job] … [/usable job] | 反引号职业列表。穿戴及显示外观时校验，背包持有不要求本职业可穿戴。 |
| [minimum level] | 整数。服务端校验实际穿戴等级，未声明时保留缺省。 |
| [name]、[name2]、[explain]、[set name] | 原文字面量或 `<表号::键>`。保存，未接装扮提示窗与商城。 |
| [icon]、[extra icon]、[field image]、[icon mark] | 路径和帧号。公共物品图标入口使用 [icon]。保留重复 [extra icon] 的顺序。额外覆盖、地面显示及标记未接。 |
| [grade]、[rarity]、[sub type]、[price]、[cash]、[usable period]、[expiration date]、[epic routing] | 各一个整数。使用期限和绝对日期参与实例过期处理，价格、交易、掉落和分配不在本期。 |
| [attach type]、[move wav] | 各一个反引号字符串。城镇装扮移动成功后播放移动声音，交易暂未接入。 |
| [variation] | 两整数。`0x8DDAA4` 调用 `0x8E8420` 后按展开状态写入不同字段。常规层用于 ANI 图像模板，皮肤用于 CHR 主体。 |
| [layer variation] | 有符号层号和目录。20,789 次带 `<include>` 和 LAY 路径，含展开动画。另 13 次是皮肤的 `pinkghosthand` 声明，无 include，单独保存，未恢复专用消费者。 |
| [hide equipment] … [/hide equipment]、[hide layer] … [/hide layer] | 装备类型列表和整数层号列表。4B43B0 的预览移除指定部位中匹配的层；活动对象 4C7E30 读取前十一穿戴槽的 [hide layer] ID 并按层号过滤，不以部位交集代替。 |
| [clear avatar] | 一整数。等于 1 时使用同槽 look，未指定时使用职业默认外观。 |
| [hide growtype avatar] … [/hide growtype avatar] | 穿戴时隐藏列表内转职编号对应的外观层，卸下后恢复。名称和技能不变。 |
| [avatar type select] … [/avatar type select] | 每行五整数，随后按第五项读取插槽字符串。当前出现 A、B、C、D、S。`0x8DDF6C` 起有五次整数读取，读取前还有默认项构造。按显式行核验孔位类型和排列。未开孔允许全零。商城购买和价格处理暂缓。 |
| [avatar select ability] … [/avatar select ability] | `0x8D7973` 起读取选择项。属性名、操作符和有限浮点值，或 `[SKILL_LEVEL]`、职业、技能编号及等级。允许混排，保留绝对防御的 3.5。按装扮实例的 durability 零基下标消费，技能追加只作用于本职业或公共已学技能。 |
| [avatar func filter]、[part set index]、[special ability]、[chat emoticon index]、[required full set for chatting emoticon] | 各一个整数。part set index 用于计件套装。筛选、表情和 special ability 的旗标语义待查。 |
| [set item master]、[set item] … [/set item] | 单个编号或编号列表。注册时验证指向已注册装扮。未注册旧脚本的 -1 保留。验证成员回指，逐编号检查主件的完整清单。 |
| [set ability] … [/set ability]、[fullset explain] | 套装属性作用域及其中的说明引用。整套满足后叠加一次，说明引用保留。 |
| [HP MAX]、[MP MAX]、[HP regen speed]、[MP regen speed]、[inventory limit]、[hit recovery]、[all activestatus resistance] | 各一个整数。单件、选择项、计件和整套分别进入同一角色属性实例。 |
| [attack speed]、[cast speed]、[move speed]、[physical attack]、[physical defense]、[magical attack]、[magical defense]、[physical critical hit]、[magical critical hit] | 各一个整数。使用基础属性、速度倍率和暴击字段，见下文。 |
| [equipment physical defense]、[item aura] | 前者为两整数，后者为属性字符串、操作符和两整数。定值防御进入装备防御。范围光环尚未进入队伍结算。 |
| [skill levelup] … [/skill levelup] | 每项职业字符串、技能编号、等级。[逐条结算已学技能](../resources/avatar-skill-level.md)，数据库和校验值保留学习等级，技能栏、说明及施放读取生效等级。 |
| [expand ani] … [/expand ani]、[expand path]、[custom wav] … [/custom wav] | 开头四整数，内含 variation、层、可选 sub type 或声音列表及路径。`0x8DC2A6..0x8DC345` 写入展开标记与独立参数。23 件展开动画已接替换层及攻击声音。 |
| [int data] … [/int data]、[string data] … [/string data] | 整数列表和字符串列表。首值 654321 由攻击帧粒子消费者处理。 |
| [if] … [/if]、[cooltime]、[module] … [/module]、[attack success]、[casting] | 每个条件保存冷却整数、模块字符串及攻击成功或施放参数。未调度条件。 |
| [then] … [/then]、[target]、[passive object] … [/passive object]、[probability] | 目标字符串、每条六整数和路径、概率整数。保持与前一个条件配对，未生成对象或结算命中。 |

未注册脚本另含 `[animation job]` 分职业层、`[spectrum]` 五个整数及内嵌 `[LAYER]`。单动作包括 waiting、move、sit、damage 1/2、down、overturn、jump、jumpattack、rest、throw 1-1 至 3-2、dash、dashattack、getitem、buff。多动作使用 `[attack motion]`、`[etc motion]` 及对应闭合标签。内嵌脚本可有空的 etc 列表，独立 LAY 仍按[原有规则](character-appearance.md)检查。逐一拼写见证据文件。

## 外观与会话

- `0x8DBB37`、`0x8DBCD4` 分别填充 +7AC 和 +7BC。预览装入 `0x4B89C0` 在 `0x4B8CCD` 调用 `0x4B6940`，经虚表 +1FC 到 `0x4B43B0`。外层取部位，内层取层号，在该部位列表命中才对多个动作调用 `0xADB150`。移除装备时 `0x4B83E6` 经 +1F8 到 `0x4B8430` 重建。项目在创建各动作实例时从当前穿戴重新组合，沿用主体计时和稳定层序。未验证所有战斗动作与原窗口逐帧一致。
- `0x8DB705` 写 +800，`0x4B8A75`、`0x4B8B0E` 读取透明装扮标记，`0xB3FAD0` 查询外观，缺省经 `0x464FF0`、`0x4DABF0` 按职业与部位查询。透明装扮的额外默认部位见 `0x4DAD7A`、`0x4DADA6`。两件无常规层的光头装扮不再强求 variation。
- 第三方参考项目 `references/Citris60-Server` 的 `WorldAndPvpPackets.cs` 及 `CitrisCompat.cs` 提供穿戴行和空名册默认行。兼容层默认行使用 1、4、5、7、8、9，实际 EQU 部位为 1、3、4、5、8、9。保留默认协议行，组合时按 EQU 部位覆盖。USERINFO0 和名册共享穿戴外观行，USERINFO1 保留装扮槽的 30 字节正文。NOTI 13/14 穿戴空间依据注册类型解析可变长正文，读取入口见 `0x423320`。穿脱、期限及镶嵌见下文，商城暂缓。
- 服务端启动、显式检查的区别见[容器读取证据](container.md)。启动同时建立装备注册表，持久化物品下发前校验编号、空间、穿戴部位、职业、等级、装扮外观和镶嵌正文长度。这是本项目的数据完整性检查。没有官方服务端，第三方实现不能证明官方服务端的校验策略。

## 实例、协议与消费

以下地址来自同一份 EXE。服务端以本项目规则执行，字段布局另与用户提供的第三方 Citris60-Server 源码交叉检查。没有官方服务端样本，未证实官方是否遍历全部 PVF 条目。

### 开发阶段建角种子

`--dev-seed-items` 是本项目仅供开发阶段的统一开关。服务端和 `tools/start_dnf.py` 默认关闭，F5「DNF：服务端」已显式传入该参数。启动后用「DNF：客户端」连接。「DNF：客户端 + 服务端」会重启服务端且未启用种子。启用后在服务端终端提示，不在游戏界面添加说明。开发组合见 [dev_seed.rs](../../crates/server/src/dev_seed.rs)，不代表原版建角奖励。

- 开启时，监听之前按固定 PVF 校验六个职业的样本。建角与发放共用同一 SQLite 事务。已有角色、重登、返回选角和创建失败均不发放。关闭开关并重启不会清除已有库存。
- 装扮栏从第一个格子依次放普通帽、皮肤、限时装扮、透明帽、八件高级装扮、八件稀有装扮，再按主件的 [set item] 放入八件或九件整套装扮。高级腰部带展开动画。首件帽子选取第二项魔法防御。末尾追加一件一级可穿的上衣，按职业初始技能查找选择项。其余采用第一个选项。保留装备等级和使用期限，角色初始等级与穿戴不变。
- 使用每件 EQU 允许的孔数最多的完整方案，未声明方案的装扮保持无孔。主背包 169..176 放入单色、职业技能和混色徽章。每种数量等于可匹配的空孔数，核对 STK 堆叠限制。进入城镇按 I 切换装扮页，首件帽子可用第一堆徽章测试镶嵌。
- 可用 `python -X utf8 tools/start_dnf.py --server-only --database runtime/development.sqlite --dev-seed-items` 在独立数据库上测试。删除开关后重新启动服务端即可停止发放。

### 期限

- EQU 的 0x8DBD9C、0x8DBDD1 及 STK 的 0x8D8E69、0x8D8E9E 分别读取使用天数与截止日期。0x45A9A0 优先返回非零天数，0x45A9BA 后按当前时刻计算日期差，显示下限为一天。这个查询不能证明服务端的到期策略。
- 本项目使用 SQLite character_items.acquired_at 和 expires_at 的 Unix 秒。新物品从插入时起算，旧库没有获得日期时以迁移时间作为起点。非零实例到期时间优先，否则按使用天数计算，另用非零绝对日期限制上界。无期限时装扮 additional 为零，限时装扮最多下发 i32 正上限秒。徽章仍在 additional 传数量。参考第三方 ItemAndEconomyPackets.cs 的 AvatarRemainingSeconds。
- 角色列表跳过到期装备。选择角色时在同一事务清理过期物品并生成快照。进城用本人详情重新核对外观，避免沿用选角期间到期的穿戴行。在线到期时清除过期实例、释放格子，装扮栏或徽章页发送删除行，穿戴栏重建身份和详情。读循环在半包超时重试之间也检查到期，不重置收包计时器。未实现商城续期、到期邮件和倒计时提示。

### 装扮栏的角色与滚动条

- 在 `0x969CA0` 中，`0x96A212` 取窗口左边，`0x96A22E..0x96A262` 开启效果 2，以窗口原点加 (5, 148) 绘制 `interface/newiteminventory.img` 第 18 帧并恢复混合状态。脚下光环来自该 IMG，原包已包含此帧。
- `0x96A270..0x96A2B2` 取本人对象 10DC138，调用虚表 +1A0。D0A8C4 的对应函数 408FF0 取 +1EC，指向 CHR 的 [rest motion]，装载过程见[角色页面](../resources/character-pages.md)。ADABE0 推进动作，AD9230 按窗口原点加 (65, 177) 绘制负层、主体和其余装备层。使用公共 ANI 时间轴，保留个人信息窗口独立的 Waiting 第零帧逻辑。
- 四行模式下，`0x96A6A2..0x96A6E6` 按窗口原点加 (231, 225) 放置两页的滚动条，并传入 9 和 114。虚表 EAE370 的 +30 指向 BC57A0，轨道高度为 114 减 13，和构造处 96AC70 写入的 101 相同。BC57DE..BC57E4 在上箭头和轨道之后放下箭头。公共 VScroll 需要包括两个箭头的总高，当前为 127 像素。默认窗口原点 (334, 40) 时下箭头顶边 y 为 379。

### 装扮栏与镶嵌

- 0x955A6E 登记常驻窗口 1。0x969D56 和 0x969D67 读九个穿戴坐标，0x96A6B0、0x969E89 起为当前状态下的七列四行和滚动偏移。0xEAE3DC 是 105 和 63，0x968EC0 的两个分支分别读装扮空间和主背包 169 起的徽章。共用原页签和右侧窗口管理器。
- 城镇按 I 进入装扮页。右键释放时按光标命中的物品穿戴或交换，在穿戴槽上释放右键则卸到首个空格。普通左键单击不穿脱。左键拖到穿戴区按 EQU 部位穿戴，从穿戴格拖回背包可指定格子。装扮和徽章分别支持同栏移动与交换。详见[物品拖动与 MOVE_ITEMSPACE](../resources/item-drag.md)。
- 0xBCF843、0xBC9C04 记录右键释放及命中控件，0x953DAA 分派至窗口虚表 +54。装扮窗口 0xEACD94 的 +54 指向 0x968850，先比对命中编号 0x107F0A4，检查 +19A0 无拖动。普通装扮走 0x96888A → 0x96894F → 0x48A720 → 0x488A20。穿戴区从 0x96895F 调用 0x968780，按部位取穿戴物品，0x968990 起找空格，0x968A30 调用 0x488A20。
- 在背包内有孔的装扮上按 Shift + 右键，157 号窗口打开并转到徽章页。拖入徽章，左键按下取回暂放项。修改已占用孔须在 158 号窗口再次确认。详见[徽章镶嵌](emblem.md)的原指令、物品实例、请求与验证记录。
- 客户端 0x410800 对命令减一，通过 0x4202B8 和 0x41FFF0 分派。19 在 0x412A5D 读空间、槽、数量、空间、槽。214 在 0x414F38 读堆栈数及每个槽和剩余量，0x414FDF 播放 NAVATA_EMBLEM_OK。19 的请求以 0x488560 和 0x488A20 为准。两个端点各为 u8 空间、u16 槽、u32 编号。端点间为 u32 数量，同栏为 0、穿脱为 1。第二端点后为 0x936050 返回的 u32 校验值。214 的请求由 0xA29CE0 写入，参考服务端的请求读取和透明装扮记录另见 AvatarCompoundHandlers.cs 与 CharacterStore.Inventory.cs。214 传 u16 槽、u32 编号、u8 数量，逐项再传 u16 槽、u32 徽章编号、u8 孔号。
- 服务端只在已选角色的城镇会话受理。空间 1 与 3 校验真实物品编号和职业部位，透明装扮保留同槽换下的普通装扮外观。每个孔占六字节，先为 u16 颜色再为 u32 编号。已开孔必须与 EQU 某一完整方案一致。检查物品归属、重复孔、颜色交集、覆盖同编号、堆叠上限和总消耗。成功时在同一事务中构造快照。214 按应答余量更新徽章堆，NOTI 14 下发空间 1 的目标装扮。穿脱时另由 USERINFO0 同步同区外观，USERINFO1 更新本人属性。空孔不赠送徽章，不凭销售行自动打孔。当前 STK 没有 [add avatar socket] 道具，未接 219。
- 固定 PVF 的 stackable.lst 注册 507 份 [stackable type] 为 [avatar jewel] 的 STK，0x8D9BCF 对应 [avatar jewel target type]，0x8CFD74 至 0x8CFE30 将 A/B/C/D/S 映射到 1/2/4/8/16。逐标签次数见证据 JSON 的 jewel_tags。
- STK 的 [name]、[name2]、[explain] 是文本引用，[attach type]、[move wav] 读取字符串，[usable job] 为职业段。[grade]、[rarity]、[minimum level]、[price]、[value]、[stack limit]、[usable period] 读取整数。[icon]、[icon mark]、[field image] 为路径和帧号。[enchant] 复用 EQU 属性及 [skill levelup] 解析，另含 [equipment magical defense]、[jump power]、[water resistance]、[fire resistance]、[stuck]、[stuck resistance]、[all elemental resistance]、[mp regen speed rate]、[room list move speed rate]。
- 其中 6 件徽章在 [enchant] 内有 [if]、[cooltime]、[attack success] 或 [casting]、[then]、[target]、可选 [duration]、[probability] 及 [stat] 或 [restore]。后两项为属性、操作符、数值，恢复另有持续时间。按[实际孔位触发](enchant.md)，条件值不计入常驻属性。

### 套装和属性

- 0x8BE7E1 解析 etc/equipmentpartset.etc 的 [equipment part set]，每组是索引、EQU 路径，以及多行名称、部位、两个整数。装扮表的 2、3 分别指向 upperset.equ 和 rareset.equ。0x8DDB51 读取 [piece set ability] 的门槛和属性，0x46BE71 附近访问 +680 的表。本项目按表内不同部位计件，皮肤没有列在这两张部位表。达到的 3、5、8 件各档累计。72 份整套清单另外按真实编号匹配，28 份八件、44 份九件。
- [本机原指令及虚表](../resources/evidence/experience-exe.json)中通知 14 的 427BD4 按穿戴空间 3 分支，427BEC 查槽位，427C24 经 +444 处理移除，427CD9 的 +43C 位于槽位 0x13 的分支。+444 指向 4E8720，+43C 经公共 4E8500 或职业入口 706660、75E420 转入公共实现。4E8658、4E877A 在满足条件时调用 +5EC(0)，此处不能推断穿戴槽更新本身会回满。项目服务端 worn_frames 另发本人完整详情，城镇的 +5EC(1) 在这一步生效。
- 装扮选择下标采用第三方 CashShopHandlers.cs 和 AvatarCompoundHandlers.cs 写入的 durability。USERINFO1 提供基础记录，客户端每次从基础记录合并固定、可选、徽章、计件和整套属性，重新安装动作速度、HP/MP 上限及技能运行等级。城镇装扮、徽章、套装改变了哪一项最终上限，就通过[统一属性入口](../resources/experience.md#完整属性生效时刷新当前值)刷新对应的当前 HP 或 MP。房间速度从独立倍率计算，0x8D7B76、0x4B7081 和 0xD16E78 见证据。[速度千分值、MP 恢复倍率和技能等级](../resources/avatar-skill-level.md)已追到原属性写入端。绝对防御等其它属性未逐项完成 EXE 动态对照。三件范围光环未接队友距离判定。条件被动对象和徽章触发尚未验证控制端和联机结算。

离线探针逐件执行 12,513 件装扮的所有选择项，无选择项时应用一次，共 115,503 次。另将 507 种徽章逐个放入与颜色匹配的真实孔位方案。每次都从职业 CHR 初始属性副本开始，调用正式的穿戴校验及属性合并函数。此项检查覆盖数据能否进入对应属性字段，未逐个比对数值或触发战斗条件。

### 展开动画

0x4B8B51 将目标槽和优先级写入 +56C、+574。0x4B12F0 逐部位选择优先级严格更高的来源，0x4B7DD0 读展开层、两项 variation 与路径。当前 23 件均指向槽 9。使用原主体时间轴，卸下后恢复原层和音效。

0x4DBD90 复制主体帧时长，0xADE670 挂接附加层，0xAD9230 先画负层，再画主体与非负层。项目重建场景时按外观实例和 CHR 动作路径匹配旧主体，原有同名同路径层保留独立时钟。换装新建或层序变动的层用公共 seek_elapsed 定位到主体已播放的毫秒数，包含帧内时间，立即更新画面并跳过已经过去的通知。城镇和窗口独立计时，切换到另一动作时重新起算。这是项目为场景重建采用的同步方式。

sub type 选择 CHR 声音行，custom wav 覆盖该行，不改变攻击判定类型。

0x45E880 检查 +6B0、+6C0 和首值 654321。0x4EA844 起读普通攻击段数，每段四整数为帧号和三轴偏移，后两行是冲刺攻击、跳跃攻击。对应虚表 +3AC、+610、+3A8，与 0x4CB8EE、0x4E9137、0x4CB77C 交叉核对。0x4E4AE0 比较当前主体和 +F8 帧，+3050 防止连续重复。0x4EBC7F 使用 character/ 根，0x4EBCBE 根据朝向翻转 X，0x4EBD0B 设置发射中心。0x4E61EF 拆除旧记录。公共 ParticleScene 处理粒子、动画、声音和寿命。

## 图像与复核

114 个本地 NPK 含 18,821 条 IMG，另复用 56 条。0xB81D70 的索引覆盖规则见[原客户端资源装载](../resources/ui-runtime.md)。按磁盘枚举与包内顺序选择最后一条，核对源目录序号、路径和正文哈希。确认 76 条重名 IMG，覆盖 38 件装扮。清单和包在本地 dnf-client，依项目设置不纳入 Git。原包和两份 PVF 均未修改。

[引用清单](evidence/avatar-assets.json)仍有 88 件涉及 202 个 IMG、100 件涉及 3,400 个 ANI。只跳过明确在来源审计中缺失的层，其余缺包、坏包和校验错误仍然报错。[粒子清单](evidence/avatar-effects.json)独立记录 10 个附加 IMG 和缺失的 gnsummer.ptl、mgsummer.ptl，影响 49605、49606、53606、53607。未使用其他版本替换。探针对每件展开动画执行首段攻击指定帧及同帧重复检查，不能据此断言全部动作与原版逐帧一致。

```powershell
cargo build --workspace
python tools/equipment_evidence.py
python tools/avatar_resources.py --audit --pack
python tools/avatar_resources.py --effects --pack
target/debug/pvf-tool equipment-verify dnf-client/Script.pvf
target/debug/pvf-tool equipment dnf-client/Script.pvf equipment/character/swordman/avatar/cap/jar_smdanjin.equ
target/debug/dnf-server --verify-pvf --pvf dnf-client/Script.pvf
python -m unittest discover -s tests -p test_equipment.py -v
```
