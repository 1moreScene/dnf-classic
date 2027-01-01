# .cre 文件与文本标签

来源：同目录上级 `inventory.json` 的归档 SHA-256。

文件数：42；解密后总字节数：63346；带词法诊断文件：0。

种类定义由 `CreatureSkillInfo` 解析，共用参数由 `CreatureCommonDocument` 解析。运行时支持范围见[宠物动作与技能](../../creature-runtime.md)。

内容分类 `text_lexed`：42 个文件。示例：

- creature/bronzepig/bronzepig.cre
- creature/petit_alex/petit_alex.cre
- creature/nazarl/nazarl.cre

| 原始标签 | 次数 | 文件数 | 首个位置（行号从 1 开始） | 支持范围 |
| --- | ---: | ---: | --- | --- |
| [/artifact slot] | 26 | 26 | creature/bronzepig/bronzepig.cre:36 | 结束 [artifact slot] 列表 |
| [/attack info] | 39 | 39 | creature/bronzepig/bronzepig.cre:68 | 结束 [attack info] 列表 |
| [/damage] | 1 | 1 | creature/common/creaturecommon.cre:38 | 结束 [damage] 列表 |
| [/etc motion] | 30 | 30 | creature/bronzepig/bronzepig.cre:58 | 结束 [etc motion] 列表 |
| [/int data] | 41 | 41 | creature/bronzepig/bronzepig.cre:102 | 结束 [int data] 列表 |
| [/mana] | 1 | 1 | creature/common/creaturecommon.cre:43 | 结束 [mana] 列表 |
| [/over skill level values] | 23 | 23 | creature/bronzepig/bronzepig.cre:92 | 结束 [over skill level values] 列表 |
| [/piercing] | 25 | 25 | creature/bronzepig/bronzepig.cre:74 | 结束 [piercing] 列表 |
| [/skill level values] | 15 | 15 | creature/bronzepig/bronzepig.cre:86 | 结束 [skill level values] 列表 |
| [/skill string index] | 1 | 1 | creature/creaturesample.cre:88 | 结束 [skill string index] 列表 |
| [/skill string] | 38 | 38 | creature/bronzepig/bronzepig.cre:80 | 结束 [skill string] 列表 |
| [/string data] | 41 | 41 | creature/bronzepig/bronzepig.cre:106 | 结束 [string data] 列表 |
| [MAX fill point] | 1 | 1 | creature/common/creaturecommon.cre:9 | 共用 CRE 的饱食度上限，新建宠物实例时初始化。 |
| [additional animation] | 24 | 6 | creature/dragon/blue.cre:42 | 附加动作的状态、相对层号、ANI 路径。随主动作切换和释放，按层号排序 |
| [ambient in main game] | 1 | 1 | creature/common/creaturecommon.cre:24 | 地下城 ambient 两整数；具体范围和行为未核 |
| [ambient in pvp] | 1 | 1 | creature/common/creaturecommon.cre:27 | 90317A 读取决斗场 ambient 两整数 2、5 至 +68h、+6Ch，使用范围尚未核实 |
| [ambient in room list] | 1 | 1 | creature/common/creaturecommon.cre:21 | 城镇 ambient 两整数；不能仅按英文推断是声音或空闲动作 |
| [artifact slot] | 26 | 26 | creature/bronzepig/bronzepig.cre:32 | 允许的宠物装备颜色列表 red/blue/green，独立于徽章孔位颜色 |
| [attack constant] | 1 | 1 | creature/common/creaturecommon.cre:1 | CreatureCommon 的单个 f32 攻击参数；完整公式尚未核验 |
| [attack info] | 39 | 39 | creature/bronzepig/bronzepig.cre:65 | 按编号提供 ATK。第零项为普通攻击，下一项为终结技，空路径仍占槽 |
| [basic motion] | 41 | 41 | creature/bronzepig/bronzepig.cre:43 | 基本动作 ANI 路径 |
| [basic over effect] | 17 | 17 | creature/nazarl/nazarl.cre:54 | 基本动作上层效果 ANI 路径 |
| [basic under effect] | 7 | 7 | creature/nazarl/nazarl.cre:62 | 基本动作下层效果 ANI 路径 |
| [damage] | 1 | 1 | creature/common/creaturecommon.cre:30 | CreatureCommon 有序伤害整数表；公共 DamageRules 已消费，宠物完整生命周期未实现 |
| [default particle] | 2 | 2 | creature/haagenti/haagenti.cre:71 | 常驻附加粒子路径，实际生成销毁链另核 |
| [direction correct] | 41 | 41 | creature/bronzepig/bronzepig.cre:14 | 移动时是否随 X 速度调整朝向，未移动时跟随主人 |
| [dying delay] | 1 | 1 | creature/common/creaturecommon.cre:19 | 死亡/消失延迟相关单个整数；适用状态未核 |
| [etc motion] | 30 | 30 | creature/bronzepig/bronzepig.cre:55 | 代码按下标使用的附加动作列表，顺序不可重排 |
| [evolution creature id] | 41 | 41 | creature/bronzepig/bronzepig.cre:109 | 进化后的 CRE 种类编号，旧注释 0 不进化，独立于 EQU 编号 |
| [evolution delay] | 1 | 1 | creature/common/creaturecommon.cre:17 | 进化延迟相关单个整数；单位与生命周期未核 |
| [evolution fade in delay] | 1 | 1 | creature/common/creaturecommon.cre:13 | 进化淡入相关单个整数；单位与时序消费者未核 |
| [evolution fade out delay] | 1 | 1 | creature/common/creaturecommon.cre:15 | 进化淡出相关单个整数；单位与时序消费者未核 |
| [evolution level] | 28 | 28 | creature/bronzepig/bronzepig.cre:111 | 允许进化的宠物等级 |
| [evolution quest] | 41 | 41 | creature/bronzepig/bronzepig.cre:107 | 是否需要进化任务，旧注释 0 否/1 是；实际任务链另核 |
| [fill point to eat feed] | 1 | 1 | creature/common/creaturecommon.cre:11 | 自动使用宠物饲料的饱食度阈值 |
| [floating height] | 41 | 41 | creature/bronzepig/bronzepig.cre:6 | 悬浮高度。为零时按地面追随速度切换步行、奔跑，非零时使用悬浮动作 |
| [gravity] | 41 | 41 | creature/bronzepig/bronzepig.cre:22 | 重力参数；旧注释称默认 1500，本版缺省行为须另核 |
| [int data] | 41 | 41 | creature/bronzepig/bronzepig.cre:93 | 种类实现按顺序读取整数。15 至 17 首项是发射高度，变身种类末项是持续毫秒数 |
| [layer] | 41 | 41 | creature/bronzepig/bronzepig.cre:8 | 绘制层枚举，close/normal/bottom/closeback/middleback/distantback 等 |
| [learn overskill level] | 38 | 38 | creature/bronzepig/bronzepig.cre:37 | 学会终结技能的宠物等级 |
| [mana] | 1 | 1 | creature/common/creaturecommon.cre:39 | 三项 MP 系数，前两项组成基础数和等级和的乘数，除以第三项后取百分比，主人按 50 级封顶 |
| [max level] | 41 | 41 | creature/bronzepig/bronzepig.cre:28 | 当前形态的等级上限。 |
| [move speed] | 41 | 41 | creature/bronzepig/bronzepig.cre:16 | 五项速度：X 基本/斜向、Y 基本/斜向、Z，独立于装备千分速度属性 |
| [name] | 41 | 41 | creature/bronzepig/bronzepig.cre:1 | 宠物种类名称，本版多为文本引用 |
| [over skill MP] | 38 | 38 | creature/bronzepig/bronzepig.cre:41 | 终结技能 MP 消耗参数 |
| [over skill level values] | 23 | 23 | creature/bronzepig/bronzepig.cre:87 | 终结技能按下标取最小和最大值对，使用与普通技能相同的插值函数 |
| [over skill motion] | 38 | 38 | creature/bronzepig/bronzepig.cre:51 | 终结技能动作 ANI 路径 |
| [over skill over effect] | 14 | 14 | creature/nazarl/nazarl.cre:58 | 终结技能上层效果 ANI 路径 |
| [over skill recovery time] | 39 | 39 | creature/bronzepig/bronzepig.cre:12 | 普通蓄积完成后，终结技额外的蓄积毫秒数 |
| [over skill type] | 17 | 17 | creature/petit_alex/petit_alex.cre:66 | 终结技能 active 或 passive。被动时蓄满仍选普通主动技能 |
| [over skill under effect] | 5 | 5 | creature/nazarl/nazarl.cre:66 | 终结技能下层效果 ANI 路径 |
| [parent max level] | 41 | 41 | creature/bronzepig/bronzepig.cre:30 | 技能说明数值插值时采用的主人等级上限。 |
| [permission level] | 41 | 41 | creature/bronzepig/bronzepig.cre:26 | 允许使用宠物的角色最低等级，独立于宠物自身等级 |
| [piercing] | 25 | 25 | creature/bronzepig/bronzepig.cre:69 | 普通和终结各一对穿刺力与固定标志。53490D 在标志为 0 时累加能力键 10 的穿刺修正。4F97C0 用目标穿刺抗性计算继续贯穿的概率 |
| [response delay] | 1 | 1 | creature/common/creaturecommon.cre:3 | CreatureCommon 的单个整数回应延迟参数；计时消费者未核 |
| [response motion] | 41 | 41 | creature/bronzepig/bronzepig.cre:53 | 回应动作 ANI 路径，旧注释描述为鸣叫动作 |
| [response over effect] | 15 | 15 | creature/nazarl/nazarl.cre:60 | 回应动作上层效果 ANI 路径 |
| [response sound tag] | 39 | 39 | creature/bronzepig/bronzepig.cre:59 | 回应动作的声音标签 |
| [response under effect] | 5 | 5 | creature/nazarl/nazarl.cre:68 | 回应动作下层效果 ANI 路径 |
| [revision x] | 33 | 33 | creature/bronzepig/bronzepig.cre:61 | 宠物物品栏显示 X 坐标修正 |
| [revision y] | 33 | 33 | creature/bronzepig/bronzepig.cre:63 | 宠物物品栏显示 Y 坐标修正 |
| [run motion] | 36 | 36 | creature/bronzepig/bronzepig.cre:47 | 奔跑动作 ANI 路径 |
| [run over effect] | 4 | 4 | creature/silverpig/silverpig.cre:59 | 奔跑动作上层效果 ANI 路径 |
| [run sound tag] | 7 | 7 | creature/petit_alex/petit_alex.cre:54 | 奔跑动作进入末帧时的声音标签 |
| [run under effect] | 1 | 1 | creature/creaturesample.cre:41 | 奔跑动作下层效果 ANI 路径 |
| [second per fill point charge] | 1 | 1 | creature/common/creaturecommon.cre:7 | 每恢复一点饱食度的秒数，具体计时环境由实例生命周期管理 |
| [second per fill point spend] | 1 | 1 | creature/common/creaturecommon.cre:5 | 副本每消耗一点饱食度的秒数 |
| [skill MP] | 40 | 40 | creature/bronzepig/bronzepig.cre:39 | 普通宠物技能 MP 消耗参数 |
| [skill level values] | 15 | 15 | creature/bronzepig/bronzepig.cre:81 | 普通技能按下标取最小和最大值对，按宠物和主人各自封顶后的等级和插值 |
| [skill motion] | 39 | 39 | creature/bronzepig/bronzepig.cre:49 | 普通技能动作 ANI 路径 |
| [skill over effect] | 14 | 14 | creature/nazarl/nazarl.cre:56 | 普通技能上层效果 ANI 路径 |
| [skill recovery time] | 41 | 41 | creature/bronzepig/bronzepig.cre:10 | 普通蓄积毫秒数。首次从出战起算，施放后从回到基本状态时起算 |
| [skill string index] | 1 | 1 | creature/creaturesample.cre:83 | 旧样例四个语言编号：技能名/说明、终结技能名/说明，不自动等同 skill string |
| [skill string] | 38 | 38 | creature/bronzepig/bronzepig.cre:75 | 技能名称及说明，每两项一对；本版说明读取允许 0、2、4 项 |
| [skill type] | 17 | 17 | creature/petit_alex/petit_alex.cre:64 | 普通技能 active 或 passive，省略时按主动处理 |
| [skill under effect] | 4 | 4 | creature/nazarl/nazarl.cre:64 | 普通技能下层效果 ANI 路径 |
| [special motion] | 2 | 2 | creature/belz/belz.cre:52 | 特殊动作 ANI 路径，触发状态另核 |
| [special over effect] | 1 | 1 | creature/belz/belz.cre:64 | 特殊动作上层 ANI 路径，保留原脚本拼写 |
| [special over motion] | 1 | 1 | creature/creaturesample.cre:53 | 旧注释称特殊动作上层效果，拼写为 over motion，不能自动改成 effect |
| [special under motion] | 1 | 1 | creature/creaturesample.cre:45 | 旧注释称特殊动作下层效果，拼写为 under motion，不能自动改成 effect |
| [start level] | 41 | 41 | creature/bronzepig/bronzepig.cre:24 | 出战实例的初始等级，用于查经验表起始值。 |
| [string data] | 41 | 41 | creature/bronzepig/bronzepig.cre:103 | 宠物代码使用的有序字符串资料 |
| [walk motion] | 36 | 36 | creature/bronzepig/bronzepig.cre:45 | 步行动作 ANI 路径 |
| [walk over effect] | 4 | 4 | creature/silverpig/silverpig.cre:57 | 步行动作上层效果 ANI 路径 |
| [walk sound tag] | 7 | 7 | creature/petit_alex/petit_alex.cre:52 | 步行动作进入末帧时的声音标签 |
| [walk under effect] | 1 | 1 | creature/creaturesample.cre:40 | 步行动作下层效果 ANI 路径 |
| [width] | 41 | 41 | creature/bronzepig/bronzepig.cre:3 | X、Y 两轴宽度，像素，原注释明确顺序 |
| [wing sound tag] | 9 | 9 | creature/nazarl/nazarl.cre:72 | 主动作进入首帧时的拍翼声音标签 |
