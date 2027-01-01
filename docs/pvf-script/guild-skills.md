# 公会技能、经验与公会等级

## 同版来源

本地 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下文地址是该映像的虚拟地址。脚本来自 Citris-60 的 `Script.pvf`，SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。测试所用项目宽屏归档为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`。服务端依据本地 `Citris60-Server-src-20261206.zip`，SHA-256 为 `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d`。下列 C# 路径从 `src/Citris60.Server` 开始。参考服提供结算规则，客户端不能单独证明服务端如何入账。

## 技能声明和学习

博肯 18 的公共技能只有 200、201。六个角色职业按技能表取得各自目录的 `statusup.skl`、`experienceup.skl`。两项都是 `[passive]`，`[skill class]` 为 4，`[maximum level]` 为 20，各 `[growtype maximum level]` 为 8。保留全部等级数据，正常学习只开放前八级。415C3E..415C94 把 FFh 应答的公会技能号映射到个人技能槽，FB59C4 起为 204 至 215，后接 200 至 211。逐项核对 `skill/skilllist.lst` 引用的六份职业表后，这段范围只有 200、201。扫描 `skill/` 下 755 份 SKL，带 `[purchase gsp]` 的仅上述十二份。检查 `npc/npc.lst` 的 65 项，16 对应的 `board_pub.npc` 缺失，其余 64 份 NPC 脚本中仅 18 的 `[skill]` 声明 `[common]` 200、201。预留编号 202 至 211 没有可装载的技能或可证的独立领取入口。

| 编号与原名 | 所需公会等级 | 当前可学等级的 `[level info]` | 图标 |
| --- | --- | --- | --- |
| 200 公会 : 增加角色属性 | 2、4、6、8、10、12、14、16 | 四列各为 4、9、15、22、30、39、49、60 | Common/SkillIcon.img 第 42、43 帧 |
| 201 公会 : 极速成长 | 1、3、5、7、9、11、13、15 | 经验百分数 1 至 8 | 同图第 44、45 帧 |

- A710ED..A71106 限定职务 1、2。A713F8..A7146C 另做公会升级判断。98A7F5..98A8D3 经 561520、5615C0 取 GSP 和金币，565DB0 读取所需起始等级和间隔。下一级需求等于 `[required level] + [required level range] × 已学等级`，与数据库公会等级加一比较。
- 两项技能的 `[purchase gsp]`、`[purchase gold]` 都只声明一项，每级各用 1 GSP 和 100000 金币。短表复用末项。`[purchase cost]` 为 0。98A86A 的 7003 提示所需金币总额，98AA15 对等级不足、点数不足分别用 1250、770。9B22F1..9B231A 用 7002 确认。
- 9D9F1E..9D9FC0 在前置技能循环之外绘制 7004。学习说明的两种上下文 2、3 取当前角色持有金币，与下一级报价做无符号比较。余额大于报价显示白字，等于或低于报价显示 FF3232FF。98A87C..98A87E 对相等值允许购买。该提示读取当前角色钱包，服务器仍按参考服扣会长金币。
- 415D5B..415D60 在成功时调用教学模块 45。415D9B、415DB2 对 12h、15h 仅记诊断，415DCD..415DF8 对 16h、5Bh、5Ch 分别取编号 770、6426、6427，41FFBF 交给原提示窗口。公会分支单独保存请求技能号，普通职业技能仍走原有应答处理。
- 5621EC 发送命令 31 和一字节技能号。参考服 `Handlers/Items/SkillHandlers.cs` 还有技能树字段，项目按本版 EXE 沿用单树请求。公会学习成功应答含成功字节、原个人 SP、FFh、编号、等级。FFh 用于识别公会学习，不作为普通技能槽写入。
- `Rules/World/SocialAndGuildRules.cs` 的 `PrepareGuildSkill` 与 `Data/Social/CharacterStore.Guild.cs` 的 `LearnGuildSkill` 分别校验脚本和会员、余额。频道按数据库中的当前等级、职务、会长重算。会长和副会长均可操作，扣款来自会长。GSP、技能等级、会长金币在同一事务更新，失败全部回滚。超过上限返回 12h，声明或身份无效返回 15h，GSP 不足返回 16h，金币不足返回 5Bh，等级不足返回 5Ch。客户端学习窗口与服务端共用 `skill::learning::prepare_guild_skill`。
- `Rules/World/WorldAndPvpPackets.cs` 和 `Session/Town/ServerSession.TownSync.cs` 在角色详情与通知 19 加入公会技能。428B5F..428BC1 的 19 读槽位、编号、等级各一字节，公会槽位从 204 开始。431520..431680 的 70 中经验、GSP、技能数分别占 4、2、1 字节，每项为四字节编号和一字节等级。学习者从应答和 70 得到新等级。项目同步其他已转正在线会员的 19，见习会员只通过 70 看到公会学习结果。收到退出或解散时清除公会技能，再通过角色原有技能表和装备重算路径更新属性。

## 被动效果

200 在 4E6EA0..4E706A 按有效技能等级创建或更新角色 +2E6C 的 CNChangeStatus，依次取第 0、1、2、3 列，属性类型为 0、3、1、2，分别对应力量、体力、智力、精神。4E7012 经虚表 +9Ch 清除旧属性，4E7028..4E706A 逐列写入，4E7084 调 +50h 挂接。4E709A 经 +68h 检查旧对象已启用，4E726E 调 579D00 解除。项目复用 `character/mastery.rs` 和 `install_skill_info` 的技能等级及属性重算。原说明中两项均要求普通及以上会员。431172..4311CB 的 139 经 422E20 更新职务，刷新虚表 +678h 和 +67Ch。DF2044 对应的 +67Ch 为 4E3E10，遍历被动技能到 200，+670h 为 4DE8E0，取 +31Ch 的有效等级。+784h 的 6DD1A0 调用 4E6EA0，4E6F02..4E6F04 遇非正等级分支到 4E709A。

`Data/Character/CharacterStore.Records.cs:385..403` 先清角色公会技能，职务为 0 时提前返回。`Data/Social/CharacterStore.Guild.cs:181` 读取整份公会资料时仍列全部已学技能。故见习会员在 70 可见公会技能，19 与 USERINFO 1 不下发这两项，200 和 201 均不生效。项目按 139 和 152 的职位变化替换本人的技能及详情，并重算已入场角色。重复收到 70 不会给见习会员装入技能。

角色的四维实际写入 `CharacterAttributes`。在 `combat/character_damage.rs`，攻击经 `from_attack_source` 和 `InheritedAttack::capture` 读取力量、智力，防御读取体力、精神。已经创建且持有攻击副本的被动对象仍使用原快照。

`Handlers/Items/SkillHandlers.cs` 跳过学习者自身的 19，避免关掉学习窗口。`Session/Town/ServerSession.TownSync.cs` 只在个人技能确有变化时给其他人发送 19。项目另补入场队友可见的刷新。跨频道会员通知在 `PartyRegistry::apply_patches` 合并后按编号比较公会技能等级，再由现有的组队详情通道把最终 USERINFO1 仅发给在场队友。客户端穿戴不变时只更新技能，复用 `install_skills_with_equipment` 和 `refresh_skill_status`。保留已有角色、冷却和状态投影，副本内按非升级重算，无升级补满。参考服的个人通知及 USERINFO1 字段有明确依据，未确认其是否同样在副本中途主动推送其他角色的 USERINFO1。

201 对应 `Session/Social/GuildSkillEffects.cs`。每次按当前数据库会员身份检查，见习会员（职务 0）、无公会、未学该技能均为零。读取职业 SKL 的单列百分数，用 64 位无符号整数计算 `基础经验 × 百分数 / 100` 并截断。`Handlers/Dungeon/MonsterExperienceHandler.cs` 和 `SettlementHandler.cs` 分别使用个人击杀基础经验与通关基础经验，额外奖励不再二次加成。项目在 `stage_grants` 合并加成后共用角色经验流程。角色个人 SP 仅在升级时按新达到的等级发放，公会 GSP 独立结算。

## 公会经验与升级

1. 8CF190 注册 `etc/guild.etc`。8CF1E8 读 17 组 `[guild levelup cost]`，每行为序号、累计经验门槛、金币。8CF283 和 8CF2A0..8CF303 按 `[guild exp prob]` 给出的组数读取 `[guild exp weight]` 并展开闭区间。参考服 `ReadGuildRules` 拒绝等级序号不连续、累计门槛不递增、分组数不匹配、越界或重叠。
2. `CharacterStore.DungeonState.cs` 和 `CharacterStore.Guild.cs` 的 `RecordGuildFatigueLocked` 在新挑战开始时清掉上次暂存，免疲劳入场也要清理。每次扣疲劳以角色等级取权重，1 至 15 为 200%，16 至 30 为 175%，31 至 40 为 150%，41 至 50 为 125%，51 至 99 为 100%。每个扣费事件先整除 100，再按角色和公会暂存。当前扣费一次一单位。无公会或公会满级不累积。
3. `CompleteGuildExperience` 只结算当前仍同会且满足通关条件的暂存，结算后清除。副本等级惩罚倍率至少为 1 或满足风险条件时有资格。按会员总数从 `GuildMemberCountWeights` 取不超过该人数的最大档，不足首档用首档。单精度权重转双精度后乘暂存并截断，累计值不超过当前门槛。例如 15 级角色两次各扣一点，少于五名会员时产生 `trunc((2 + 2) × 1.99f) = 7`。
4. 同队先完成各自入账，再给有贡献的本人读取同一事务内的最终公会资料。`Handlers/Social/ServerSession.Guild.cs` 的 `syncGuild` 区分本人增长、跨门槛推送、主动查看名册时刷新。平时其他人刷图不会反复发送公告。升级需另发命令 76，支付会长金币、当前等级加一、GSP 加一，不清零累计经验。原表最高显示 17 级，内部下标 16 不再开放升级。
5. `[guild point acquirement ratio]` 为 0。上述经验不能直接视作势力战积分。势力申请、基地和势力战证据见 [power.md](power.md)。

## 回归范围

`guild_rule_boundaries` 检查字段和升级边界，`guild_skills_purchase_levels` 按六职业、转职、觉醒和全部可学等级核价，`common_skill_guild_experience` 检查经验、跨图清理和上限。`tests/test_guild_skills.py` 的 `test_guild_status_levels` 执行原 4E6EA0、562690 和装备修正，预置已构造的属性对象，记录各次刷新及解除。八级以外另用一行互异的测试输入核对列序。`guild_power_membership_skills` 核对 139、152、19 和 70 不同顺序下的技能栏与本人详情。隔离频道核对逐级购买、金币不足回滚、公会资料及见习、转正、退出时实际四维。`tests/test_common_skills.py` 覆盖建会、升级、技能借用和退会。

- `test_guild_catalog` 和 `test_guild_price` 核对职业注册、全部 GSP 声明、NPC 学习入口和原生余额比较。原函数测试只替换词条查找和格式化，保留两处分支。
- 854×480 的 `test_birken_skill_ui` 通过真实街道进入博肯菜单，取消一次，再将两项各学两级，核对颜色、钱包、个人 SP、GSP、四维与技能槽。夹具标记已看过教程 45，未测首次购买的教学表现。`test_status_battle_ui` 通过普通洛兰入场，核对城镇门口和战斗首房的八级 200 均增加 60 点四维。该项检查的是战斗角色属性，没有单独测量最终伤害浮字。
- `test_cross_channel_experience` 在独立库中使用三个真实 TLS 会话。1 频道两人队伍已入场，10 频道会长把 201 由七级升至八级。普通会员取 19，见习会员取 70 和队友的 USERINFO1。洛兰逐怪比较两人的经验增量和组队分项，通关再比较基础、评价和频道奖励，最终核对角色经验与公会入账。这里以独立协议端报告击杀，尚未用两台图形客户端同步录制战中状态和实战伤害。

局部原函数、隔离数据库与宽屏回放均不能代替原客户端和真实多人频道联机验收。
