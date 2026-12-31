# 职业、技能和状态编号复核

本轮整理已有的 Citris-60 编号和调用，未增加技能、脚本标签或报文类型。以开始复核时的工作区文件为对照，包含当时尚未提交的第十一阶段修改。固定输入回放使用第十一阶段保存的基线，两种对照的用途不同。

## 定义及引用

|领域|原先并存的写法|统一后的定义和边界|
|---|---|---|
|职业和转职|CHR、EQU、角色、外观和任务各自判断整数|[PVF 职业表](../../crates/pvf/src/job.rs)提供职业、职业内转职及标签。游戏通过 `jobs::constants::job` 重导出。男女枪手的共用转职号由 `job::gunner` 提供。|
|技能号|模块自定义 ID、直接传号、职业表并存|[技能表](../../crates/game/src/jobs/constants/mod.rs)使用 `pub const NAME: i32`，声明上一行保留原名。同一技能在调用点可用 `use` 导入或起本地别名。相同数值跨职业分别查表。|
|公共状态和子状态|重复维护双向匹配、状态参数数组直接写数字|[公共状态](../../crates/game/src/character/state.rs)通过 `numeric_state!` 维护双向转换，`numeric_substate!` 同时提供默认值。公共层把职业号段转交所属职业，开放参数保留无法识别的原值。|
|职业状态|鬼剑士单独编码，其余职业分别列出成员和映射|五张表统一使用 [job_state!](../../crates/game/src/jobs/basic.rs)，每个动作只声明一次原编号。两个枪手职业共用 `GunnerState`。未知值返回 `None`，格斗家 32 和魔法师 38 等空位继续保留。|
|技能阶段|本地状态、发送参数、接收校验分别填写整数|运行时以相应的枚举或所属技能的具名阶段表示。原整数切片模式需要常量时从已定义的枚举导出，或直接复用该技能的阶段常量。仅由本机特效使用的进度可用内部枚举，例如嗜魂封魔斩的 `VisualStage`。|
|异常状态|枚举、ATK 标签、EQU 名称和参数宽度分别维护|[FECD90 对应表](../../crates/pvf/src/active_status.rs)按原顺序生成 18 个有效槽及列宽，游戏从同一表生成 [ActiveStatus](../../crates/game/src/character/active_status/rules.rs)。ATK 空槽 `NONE`、EQU 选择条件 `ANY` 同为 18，`ALL` 为 19。三者都不能作为异常实例发送。|
|能力变化|按整数、字符串或本地别名构造相同属性|[CNChangeStatus](../../crates/pvf/src/equipment/change_status.rs)统一声明 46 个已识别的编号和标记。调用处用 `stat` 引用。脚本同名标签按实际读取入口解释，保留既有未知值处理。|
|协议|技能号、目标子命令、槽号、阶段字节混在同一字段|[公会技能](../../crates/protocol/src/skill.rs)按 200…211 映射到槽 204…215。[1Ah](../../crates/protocol/src/peer/combat.rs)按所属职业、物件及附加区解码。协议库独立保留字节类型，游戏在编译期核对公共编号和异常槽数。|

[第六阶段表](phase6.tsv)的 755 条职业技能记录对应 531 个声明。六职业共用 28 项，鬼剑士 94 项，格斗家 97 项，枪手 92 项，魔法师 110 项，圣职者 102 项，女枪手另有 8 项。男女枪手仅合并同号且 SKL 文件名相同的项，两端仍读取自己的 SKL。原有 499 个声明的名称与编号保持不变，补齐 32 个声明。

## 容易混淆的数值

- 动作的无技能标记 `NO_SKILL` 为 0，当前攻击技能的无值标记 `NO_ATTACK_SKILL` 为 -1。物件 1Ah 的零号命令由各物件分派。攻击资料的 `active_status[0]` 选取第一个附加槽，槽内的 `status` 才是异常号。
- `4DB680` 和 `579AD0` 通过附加对象类别查询队友增益。天籁之音和天堂谐音共用类别 37。灵魂牺牲、圣愈之风的队伍名单按各自流程发送。圣愈之风的恢复、保护、结束三个阶段和人物动作的准备、释放分别命名。
- `70CE6D` 把枪手普通攻击技能转入普攻，首参数为射击序号。反击 `794E05…794F4A` 的第一项是方向。连击阶级按 `72E067` 的六个阈值计数。动画帧、技能数据列、资源索引、计时和次数继续按其实际意义使用。
- [空战机械](../../crates/game/src/dungeon/battle/mechanic_air/command.rs)和[拦截机](../../crates/game/src/dungeon/battle/mechanic_air/sparrow.rs)在 `7087D9`、`708863` 使用不同的指向引爆状态，前者为 18，后者为 20。拦截机的 18 表示飞入，地面机械的 18 携带跳跃落点。[下级精灵献祭](../../crates/game/src/dungeon/battle/summoner_support.rs)使用 21，参数包含等级和名单。班图抛摔的 19、20 在 `866A50` 按抓取和松手处理，与树精的扎根、拔根分别定义。
- 怪物事件与攻击霸体在 `9069F2` 和 `906B86` 分别读取。攻击霸体种类有偏移 13，与 `CNChangeStatus` 的生命上限 13 相互独立。城镇地图技能类别 6、7 由 MM 和原字符串 6290、6291 确认为通用技能、偷学技能。

## 边界

技能层外仍有直接使用整数的地方。例如 [怪物状态收发](../../crates/game/src/dungeon/battle/peer.rs)中各地图怪物专有的动作、[CNOvergrowth](../../crates/game/src/passive_object/overgrowth.rs)的生长阶段、[城镇角色栏](../../crates/client/src/characters.rs)各职业的图集起帧。这些独立对象和 UI 数值不按角色技能号或角色子状态解释。独立的原始输入、期望字节和表格样本继续保留数字，以便检查定义本身是否改错。

## 复核方法

[检查脚本](../../tests/skill_architecture/phase11/magic.py)先核对职业表归属、原名、编号、顺序、缺项与重复项，再沿游戏、客户端、服务端、协议及 PVF 的 Rust 模块入口检查业务区间。按数值在源码中的位置去重，覆盖指定技能 API、状态参数、字段比较、分派模式、能力入口和收发校验。测试输入、探针、注释、字符串及未注册源码不计入业务扫描。该检查依赖语法位置，不能证明任意表达式、物件模板或所有怪物 AI 分支都已具名。

```sh
.venv/bin/python -B tests/skill_architecture/phase11/magic.py
.venv/bin/python -B tests/skill_architecture/phase11.py replay
```

[状态测试](../../crates/game/src/character/state_test.rs)逐号往返并检查空位、跳跃、物品施法及受击参数。[协议测试](../../crates/protocol/src/peer/combat_test.rs)用独立字节预期检查技能和出血字段，[公会测试](../../crates/protocol/tests/skill_details_test.rs)覆盖全部字节值。固定输入回放按桌面 854×480 比较。实测结果和范围见[本地记录](../../artifacts/skill-architecture/constants-review/verification.md)。

本轮沿用项目的本地证据。原件 SHA-256 如下。

|文件|SHA-256|
|---|---|
|`raw-exe/DNF.exe`|`93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`|
|`dnf-client/Script.pvf`|`a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`|
