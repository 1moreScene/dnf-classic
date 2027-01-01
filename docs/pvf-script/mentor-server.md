# 师徒登记、名册和在线结算

## 可复核的本地版本

下列路径以 Citris 60 为准，哈希均为 SHA-256。客户端地址是该版 `raw-exe/DNF.exe` 的虚拟地址。登记校验、计时与持久化依据本地参考服，不能从客户端分派表单独推出。

| 文件 | SHA-256 |
| --- | --- |
| `raw-exe/DNF.exe` | `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a` |
| `Citris-60/Script.pvf`，50325 | `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230` |
| `dnf-client/Script.pvf`，50325 | `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697` |
| `Citris60-Server-src-20261206.zip` | `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d` |

[规则读取](../../crates/server/src/mentor/rules.rs)对应参考服 `Rules/World/SocialAndGuildRules.cs` 345～458 行、`Rules/World/QuestRules.cs` 92～185 行、`Services/GameServices.cs` 312～348 行。下文参考服路径均相对于 `Citris60-Server/src/Citris60.Server`。两份归档的目录都没有下列三张表，`etc/serverparameter.etc` 都没有 `[member bonus fatigue limit]`。服务器从同一压缩包的 `Citris60-Server/config/script/` 取表编入程序，保留数据与注释，统一文件换行和行尾空白。这些表只供服务端使用。

| 参考服原文件 | 原始字节 SHA-256 | 含义 |
| --- | --- | --- |
| [member_cnt_config.tbl](../../config/member_cnt_config.tbl) | `83ee773cb699bf24f8029f5df497837bc194c29f88e60877f5dd0c3a6fe71196` | 每行三个无符号数，依次为等级起点、终点和徒弟上限。闭区间连续覆盖 0～99 级，上限最多 10。 |
| [member_exp.tbl](../../config/member_exp.tbl) | `cc930920691efca6473a5ebb4a02bfd248ea8aa9a21c6ac20732fee5f0e137f1` | 每行一个累计值，从零严格递增，最后一项为上限。 |
| [member_reward_config.etc](../../config/member_reward_config.etc) | `cb8fd850ee9231feb2545fd118107836cfa532811b9aa73dae9ef790c12abe21` | `[member bonus fatigue limit]` 先角色后账号，每游戏日分别 10、30。若归档出现唯一非空同名段，优先用归档的两项。每项限 0～32767。 |

## 请求和登记

[原客户端验证](../../tests/test_mentor.py)核对以下分派，另在替代宿主线程、代码页与日志等外部调用后执行 `41A675` 起的名册读取和记录构造，保留两处 `573540` 调用。应用层[命令与通知](../../crates/protocol/src/mentor.rs)按帧类别分别分派。

| 命令或通知 | 客户端地址 | 参考服处理 |
| --- | --- | --- |
| 79 `REQUEST_MEMBER_ENTER`、73 | `41A93D`、`431BDA` | 申请只指定对方角色名，预检通过后先发 73 再回 79。邀请中的发起方等级为 u16。 |
| 80 `REQUEST_MEMBER_ENTER_REPLY`、74 | `41AB12`、`431C3D` | 0、1 同为同意，通知中统一为 1。2～4 仅向发起方转送决定。应答时重查条件并提交，随后双方收到 82。 |
| 81 `MEMBER_SECEDE`、77 | `41A890`、`431D29` | 允许离线解除。主动方收到 81，在线对方收到 77，各自随后刷新名册。 |
| 82 `CALL_MEMBER_LIST` | `41A65F` | 固定一个师父位，然后写徒弟人数和至多十个徒弟。无师父时也要写空行。 |
| 72、76 | `431B1C`、`431DB0` | 72 含在线状态、频道、相对身份和姓名。76 含金币 u32、疲劳 u16 和徒弟姓名。 |

`Proto/PacketIds.cs` 75～78 行、`Session/Town/ServerSession.MainLoop.cs` 895～899 行将四个命令送入 `Handlers/Social/ServerSession.Mentor.cs` 10～57 行。必须持有选角租约，姓名正文为 u32 长度和 1～29 字节有效文本，应答为 0～4 的单字节，名册请求为空。无效正文不改关系。

[邀请与投递](../../crates/server/src/mentor.rs)对应 `Session/Social/MentorRegistry.cs` 19～362 行。同一被邀请人只能挂起一次申请。发起方可以申请多名角色，第一项登记成功后，其余项接受时仍须重新核查。申请保存在全服在线目录旁，以接收方角色号为键，保留两端本次选角的队列。换角色、换频道或断线清除旧邀请。重登后即使角色号相同，也不能接手旧应答。无有效邀请的应答回 80 失败。二次登记失败时，接收方收到 80 失败，发起方另收 79 错误。

[关系事务](../../crates/server/src/mentor/relations.rs)对应 `Data/Social/CharacterStore.Mentor.cs` 12～252 行。申请与接受通过同一入口读取双方账号和等级，由较高者担任师父。双方升级不自动反转关系。校验错误按发起方视角返回。

| 条件 | 错误号 |
| --- | --- |
| 目标已有申请或正反向冲突 | 41 |
| 自己、找不到在线角色或角色与账号不符 | 49 |
| 对方是 GM | 90 |
| 同级，或较高者不足 18 级 | 同级 44，等级不足 46 |
| 任一方本游戏日登记过，或自前两个游戏日起点以来主动解除过 | 55 |
| 徒弟已有师父 | 发起者为高等级时 43，低等级时 53 |
| 师父名额已满 | 发起者为高等级时 52，低等级时 42 |
| 沿新师父的上级链能回到新徒弟 | 50 |
| 规则越界或登记事务失败 | 3 |

游戏日沿用项目东八区 06:00 分界。18～19 级可收 5 人，20～29 级 8 人，30 级起 10 人。提交时锁定两个角色，登记关系并写双方登记时间。解除只记主动方解除时间。关系、名册、师徒发言和上下线共用注册表互斥，跨频道只投递给收件方队列，不嵌套取得对端频道锁。

## 亲密度和结算

- `Session/Town/ServerSession.TownSync.cs` 62～72 行与 `MentorRegistry.cs` 448～484 行在首次入城时公告上线。普通过门和副本切房延用首次入城的社交地址。名册按师父在前、徒弟角色号升序排列，离线频道为 255，姓名后的标志照参考服写零。身份 1 指对方是师父，2 指对方是徒弟。
- `Handlers/Core/SocialAndMegaphoneHandlers.cs` 212～247 行的聊天类别 8 只发给自己和在线直属师徒。没有关系时不发送。项目复用[群聊通知 65](../../crates/server/src/guild_chat.rs)和同一发言限制。
- `ServerSession.MainLoop.cs` 36 行、`ServerSession.Mentor.cs` 59～85 行和 `MentorRegistry.cs` 485～517 行驱动[两项计时](../../crates/server/src/mentor/clock.rs)。每个角色独立每 600 秒触发一次脉搏，双方在线时对应关系加 1，最多 880。双方各触发一次会累加两次。脉搏不额外推送 82。累计值必须严格大于当前阈值才晋级，累计 3 对应 1 级的 3/3，累计 4 对应 2 级的 1/3。
- 结算每轮重新抽取 600～899 整秒。与脉搏同时到期先结算再推进亲密度。重选和下线分别依 `Handlers/Core/CharacterHandlers.cs` 397～411 行、`Session/Town/ServerSession.Stamina.cs` 256～276 行，在撤销在线地址前结清贡献、通知离线。
- [经验、金币和疲劳的调用范围与舍入](mentor-rewards.md)按参考服分项处理。项目在师父本人连接收到 76 后重新读取已提交余额和已用疲劳，沿用 14、36 同步实际值。加载校验期间延后刷新，防止按提示重复入账。升级仅在达到新等级时发整级 SP。

## MySQL 和回归

开发、自动化和发布共用 MySQL 连接池、二进制参数绑定及事务实现。新库使用 [mysql.sql](../../crates/server/mysql.sql)。已安装的 MySQL 库由项目现有安装工具补齐缺表，管理员也可在目标库执行 [mentor_upgrade.sql](../../crates/server/mentor_upgrade.sql)。两条路径使用相同的 InnoDB 表定义。服务端启动时检查必需列，权限不足或缺表会在监听前报告。此处只给出步骤，未操作正式库。

| 表 | 保留范围 |
| --- | --- |
| `mentor_activity` | 每名角色的最近登记和主动解除时间。 |
| `mentor_relations` | 徒弟号作主键，另存师父号、亲密度累计和加入时间。角色删除级联清理。 |
| `mentor_contributions` | 按徒弟和当前师父累计的待结算金币与疲劳。解除时跟随关系级联删除。 |
| `mentor_daily_fatigue`、`mentor_account_fatigue` | 本游戏日角色、账号已返还量，解除不会重置。 |

COF 不参与资格、名册、计时、经验、疲劳、处罚或豁免。以上表和服务端逻辑均不读写该值。固定报文中的留位按协议读过丢弃或写零。

[临时库升级测试](../../tests/test_mentor_schema.py)对照新建、自动补表、重复执行、缺表修复与级联范围，并在临时库植入非零历史列检查原值不变。[登记回归](../../crates/server/src/mentor/tests.rs)覆盖同意冲突、冷却临界、防环、跨频道、重登和结算次序。[数据库回归](../../crates/server/src/db/mysql_types_test.rs)在真实 MySQL 上检查二进制类型、带符号边界、空值和回滚。Rust 时钟临界用例使用可控的单调时刻，跨频道在线回归另用服务端实际时钟。原客户端指令验证和项目本地连接测试均不能替代原生客户端与原服务端的在线验收。

## 2027-01-02 本地验证记录

本轮使用 Python 驱动，在本机独立的临时 MySQL 库和随机回环端口执行。每次测试结束由夹具撤销该库的临时授权并删除对应库。测试中的断线由客户端主动关闭连接触发。

| 运行范围 | 结果与边界 |
| --- | --- |
| 两份 PVF 目录和 `etc/serverparameter.etc` | 两份均为 140175 项。逐一检索三张同名表和疲劳限额段，确认使用服务端表。逐行比对压缩包原表和项目表，换行及行尾空白归一后相同。 |
| `test_mentor.NativeMentor` | 3 项通过，覆盖命令与通知分派、名册原指令和聊天路由。 |
| `dnf-server` 开发版定向单测 | 26 项通过。当时的数据库 6 项含 539 条静态 SQL 预处理、MySQL 类型边界、重复键及约束失败。师徒 8 项含规则、时钟、关系、队列与返还。其余 12 项含组队金币、翻牌、通关、公会经验、体力、势力战、战场和在线队列。首次满级用例遗漏职业表，补入与选角相同的 CHR 后重跑通过。 |
| `test_power_war.ChannelPowerWar`、`test_power_war.PowerDungeonParty` 和 `test_channel_mysql.Channels` 的 `test_selection_lease`、`test_street_and_depart`、`test_parallel_duels` | 开发版分批执行 5 项通过。覆盖势力战入场和战果结算、组队准入、跨频道选角租约、过门与离场锁等待、并发决斗。 |
| `test_mentor.MentorTimers.test_online_period` | 1 项通过，耗时 744.38 秒。两名角色分别在频道 1 和 10 保持在线，通过正常名册请求观察本轮脉搏。关系由 0 变为 2，收件方只收到一次 76，14 和 36 同步本轮返还，贡献清空。 |
| [test_mentor_schema](../../tests/test_mentor_schema.py) | 3 项通过，覆盖建表、补表和以下两种断线故障。 |
| `test_channel_mysql.Channels.test_guild_pages_and_presence` | 1 项通过，覆盖公会成员超过 96 人时的分页、跨频道离线通知和名册刷新。 |

两组断线测试分别向临时库注入 MySQL 错误 1644。角色分别从频道 1 和 10 登记师徒后，徒弟断线。

- `MentorDeparture.test_stamina_rollback` 只拒绝徒弟体力写回。体力时间戳仍为零，待结算贡献清空。师父收到 76、72、14、36，实增 19 金币，已用疲劳从 80 降到 79，名册显示徒弟离线，随后可以按名解除。
- `MentorDeparture.test_settlement_rollback` 在师徒同属一个公会时拒绝删除待结算贡献。结算全额回滚，师父金币、疲劳和两份每日限额均未变化，贡献仍为 1000 金币和 100 疲劳。师父收到师徒下线 72、公会下线 64 和公会在线名册 70，师徒名册 82 显示徒弟离线。数据库已登记下线时间，服务端日志保留原始错误。

项目在原有离线写回顺序中暂存体力事务的结果，独立执行师徒结算、离线通知和公会名册清理后，再上报体力错误。师徒结算失败也先撤销路由、释放师徒锁，再登记公会离线时间、广播名册并上报原错误。参考服的 `CleanupSession` 在最终体力写回前处理师徒。项目沿用现有账号租约和公会广播时序，两种路径均避免体力写回失败跳过师徒清理。

修正前开发版 SHA-256 为 `01646c6d6c83b1549db5c68502680c8e9f2fce46c9d42db6e9a162af106f966e`。该版本注入结算错误后，徒弟的 `login_at>0,logout_at>=login_at` 实际为 `(1,0)`，公会离线登记被跳过。修正后开发版 SHA-256 为 `5099f6261f6a0d58686f4850e087f410a101529d3dfa079191787d6eafa7e599`，同一查询返回 `(1,1)`。以下 4 项用例共耗时 52.600 秒。在仓库根目录复测时将 `DNF_TEST_SERVER` 指向本次构建产物。下例采用本轮独立构建目录，需本地测试 MySQL 已启动。

```sh
DNF_MYSQL_TEST=1 DNF_TEST_PEER_TIMEOUT=90 PYTHONPATH=tests \
  DNF_TEST_SERVER="$PWD/target/mentor/server-build/debug/dnf-server" \
  .venv/bin/python -m unittest -v test_mentor_schema \
  test_channel_mysql.Channels.test_guild_pages_and_presence
```
