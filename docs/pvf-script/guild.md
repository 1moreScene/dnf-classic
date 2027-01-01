# Citris 60 公会

## 版本与复核范围

- 只对照项目的 `raw-exe/DNF.exe`，SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。文中十六进制地址均为该 PE 的虚拟地址。用本地反汇编定位输入、收发、界面和姓名绘制，再由 [test_guild.py](../../tests/test_guild.py) 等固定分发表和部分参数。地址断言只证明对应版本的静态入口。
- 本机 `Citris60-Server-src-20261206.zip` 的 SHA-256 为 `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d`。下文服务端路径相对 `src/Citris60.Server`，用于校对权限、事务、错误码和跨频道收件范围。历史运营服的内部实现不能直接由该参考服推出。
- 原始 Citris-60 的 `Script.pvf` SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`，工作区为 `a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697`。分别读取并比较七个文件，内容一致，路径为 `etc/guild.etc`、`etc/power.etc`、`etc/serverparameter.etc`、`npc/npc.lst`、`itemshop/birken.shp`、`stackable/stackable.lst`、`stackable/book_expguild1.stk`。角色技能表另见公会技能文档。字段见 [ETC](generated/types/etc.md)，界面只使用客户端原有词条和素材。

| 链路 | 主要证据及实现 |
| --- | --- |
| 博肯、公会窗口、名册、操作确认 | [窗口与输入](guild-ui.md) 和 [客户端窗口](../../crates/client/src/game_ui/guild.rs) |
| 登记、权限、邀请、离会、解散、群发邮件 | [服务端和邮件](guild-server.md) 和 [成员事务](../../crates/server/src/guild/social.rs) |
| 公会升级、技能、个人和公会经验 | [公会技能与经验](guild-skills.md) 和 [脚本解析器](../../crates/pvf/src/guild.rs) |
| 势力、基地、战况及适用范围 | [势力与基地](power.md) 和 [势力战协议](../../crates/protocol/src/guild/power.rs) |
| 博肯基地与公会仓库 | [目标阶段、存取和流水](guild-facilities.md) |
| 审批、排期、参战、街头突袭与结算 | [势力战与控制台命令](power-war.md) |
| 势力战幸存者的 HP | [战斗、入场和保存](power-hp.md)、[本人血球](power-hp-ui.md) |
| 排名勋章、幽灵复活、违规禁入和每日扣点 | [本频道上届排名](power-war.md)、[幽灵](power-ghost.md)、[角色判罚和战点](power-penalty.md) |
| 贡献与名次、雕像、本人留言 | [战果与雕像](power-result.md) |
| 强化队伍、胜方随机增益 | [抽取、属性与清除](power-up.md) |
| 南部溪谷 | [入口、房间与角色修正](power-dungeon.md) |
| 数据库升级 | [MySQL 说明](../resources/mysql.md) |

## 本项目的登记与邮件规则

1. 登记只填写公会名称。打开时发 168 清空旧检查，名称通过 166 查重，确认时以空包 71 提交。改名后必须重新查重。服务端在同一事务内复核重名、会长身份和建会费用。原版的公会域名、网址、查重命令 167 和主页入口已按项目要求移除。通知 167 属于势力战，仍单独解析。
2. 新库的 `guilds` 只有 `guild_id` 和 `name`。旧库升级移除域名列和对应的唯一性约束，保留公会编号及其成员、公告、技能等关系。升级前备份，按 [MySQL 升级说明](../resources/mysql.md) 选择适用的步骤。旧客户端仍会等待域名检查，应同步更新客户端与频道。
3. 公会邮件由会长或副会长发送，只扣一次 50000 金币，不能携带物品和金币。按项目要求，投递范围为发件人以外的全体成员，包括新进和离线角色。原客户端的发包证据与参考服拒绝该包的具体差异见 [公会邮件](guild-server.md)。

## 命令与通知

命令与回复的种类为 1，通知的种类为 0。两者分别分派，特别是命令 70 的在线名册、通知 70 的公会资料及命令 205、通知 205。命令处理从 410800 取 4202B8 的压缩索引，转到 41FFF0 的地址表。通知由 42368A 跳至 438438 的地址表。字符串在线上按四字节小端长度和客户端编码的字节串读写。见 [guild.rs](../../crates/protocol/src/guild.rs)、[player.rs](../../crates/protocol/src/player.rs)、[guild_notice.rs](../../crates/client/src/game_ui/guild_notice.rs)。

| 通知 | 原始入口 | 数据和消费者 |
| --- | --- | --- |
| 59 | 430E75 | 公会号、成员号、离会类型、公会名、角色名。主动退出与开除的词条分别为 6724、6725 |
| 61 | 431058 | 解散时释放资料，显示 679 |
| 64 | 430D71 | 上下线标记、频道、角色名，使用 670、671 |
| 65 | 427594..4277A9 | 跨频道发言由发送人姓名定位。公会类别为 6 |
| 70、71 | 431499..43184F | 资料含公告，创建成功携带编号与名称。使用 6726、1251 |
| 139 | 431172 | 当前职务，5 表示已无公会。离会一并清理基地阶段、邀请和本机公会技能 |
| 152、153 | 431217、43133C | 职务改变使用 6581 到 6584，公告变更更新资料并送入聊天记录 |
| 159、160 | 431914、4319B2..431AAB | 邀请含公会名及邀请人名。结果 1 成功，0 拒绝，其余按 4388E4 对应分支处理 |
| 161、162 | 431AB2、431B11 | 会长移交和本人接任，分别使用 6703、6598 |
| 203、204、205 | 437998、4379A3、437A4B | 创建、删除和阶段变更按当前城镇、原区域与基地阶段处理 |
| 211 | 43790D..437974 | 先读姓名，再读备注，56E200、572A20 查找成员，更新原行 +3C |

在项目中，选角的资料先并入 PlayerData，再在绑定时播一次公告。技能、经验等重发的资料只覆盖状态，避免重复刷屏。成员操作和邀请提示遇到已有模态窗口时排队。离会和解散都清理本地身份，基地中的角色按原有回程机制换区。个人备注从 9DCD67 打开窗口 182，9E58B9..9E593D 检查空值和长度，9E5993 发送命令 238，只含本人的备注。41EB22 处理成功及失败 34、108。参考服的 `Handlers/Social/ServerSession.Guild.cs` 在成员列表按 20 字节写备注。项目同时限制编码后长度，避免下次查询截断汉字。

## 聊天、名单和头顶公会名

A5CDF5 的 /g 与 /G 经过 A5CE4E、A593A0、A59446 校验本机公会。A66E00、A671C5 处理第二个频道选项，A67A85 按模式取底图 59。命令 17 的类别 6 和其它普通发言共用限频。服务端按当前角色查同公会的在线会话，包含自己和其它频道，不读取请求内的发言人身份。通知 65 的两个首字节为 6 和 0，接发送人名、正文。A62A60、A5BD20 按类别 6 和筛选项 2 显示，不生成同屏气泡。离会取消公会草稿。[输入](../../crates/client/src/game_ui/chatting/input.rs) 和 [服务端路由](../../crates/server/src/guild_chat.rs) 复用原聊天与会话处理。

参考服 `Handlers/Core/SocialAndMegaphoneHandlers.cs` 在聊天分发前识别 `/解散公会` 和 `/guilddisband`，服务端要求当前会长，地下城中拒绝。

`Rules/World/WorldAndPvpPackets.cs` 的 USERINFO 0 在外观之后携带公会编号，在黑名单点数之后携带公会等级和名称。更新身份时只改这些字段，保留其它变长字段。参考服该处另有 BlackDiamond 字节。原客户端 424B5D、424B9B、424BC9、424BF5、424C30、424C49 依次读取宠物状态、一字节、四字节、黑名单点数、公会等级与名称，本项目按此版实际读包位置编码。4B4B70、4B58CC 在段位显示分支进入 4B5DDB..4B6088，+1B8 指向公会资料，5767C0 取名，D245DC、D245D8 为左右方括号。没有徽章时按 4B5F89 水平居中，4B606D 与 4B5D84 之差为 17 像素。4B5F32 另查势力 +20C。公开身份现在包含势力和参战状态，详见[头顶显示和徽章来源](guild-ui.md)。远程公会徽章无本地素材，未用其它图代替。

## 账号黑名单

城镇 B20948..B20967 首帧发送查询 130。社区第四页 9DE6E5 经 572230、57227F 发查询 130，572251..572277 分别按上次收到后的十秒、上次请求后的三秒限制重复查询。572970 按 40 字节行依次比较角色名，命中返回零基下标，未找到返回负一。572B80 仅拦截正下标的重复登记，首行重复由服务端拒绝。9DE6F5 使用 21249，9DDB37、9DDB5D 使用 21237、21238。9DBA1B..9DBA84 创建姓名框，9DB84B、572B30、572BC7 处理登记 128。解除经 9DB85D 进入窗口 110，9A24A0..9A264E 使用 938 和 21403、21404，确认后经 9A23FE、572BF0、572C2B 发 129。418CAC..418DB6 处理回执，登记成功用 4758。A5B3F5、A63D1E 对应聊天快捷命令及词条 4764、4765。

- `Handlers/Social/ServerSession.FriendsAndBlacklist.cs`、`Handlers/Core/TownAndTutorialHandlers.cs` 和 `Data/Social/CharacterStore.Social.cs` 定义名单归账号所有，目标按角色号存储。按登记时间和角色号排序，最多十人。130 返回状态、条数、逐条姓名与三个日期字节，年从 1900 起，月份从零起。增删成功后再查询，以数据库时间为准。
- 同一账号的写操作在事务中检查本人、GM、重复、缺失和容量，同步变更目标角色的黑名单点数。问题儿童时间的门槛为 100。参考服 `Services/GameServices.cs` 的抵消规则依赖 `[black list help parameter]`，本版没有该参数，保留已存抵消点数，不假定衰减速度。添加成功前给同账号发送命令回复 64。同一事务从该账号全部角色的[好友表](friends-server.md)移除目标，添加好友时解除该账号对目标的屏蔽。
- `Data/Social/CharacterStore.Guild.cs` 的邀请和接受均检查发起账号对目标角色、目标账号对发起角色的记录。邀请后才加入黑名单也会使接受失败，错误码为 77。解除不会自动恢复已经失效的邀请。
- 实现见 [界面](../../crates/client/src/game_ui/blacklist.rs)、[协议](../../crates/protocol/src/blacklist.rs)、[事务](../../crates/server/src/blacklist.rs)。既有 MySQL 库的升级和新库建表必须同时包含成员列及两张黑名单表。

## 验证入口

在工作区使用 Python 夹具执行，数据库用例仅指向随机测试库。图像验证使用 `Canvas::desktop()` 的 854×480 画布。各脚本中的原地址核查、原函数局部执行、Rust 离屏回放、隔离频道收发分别证明不同范围。未经过实机联机的内容不据此认定为历史运营服验收通过。

- [test_guild.py](../../tests/test_guild.py) 用真实 TLS 验证频道 1 和 10 的发言、无关角色隔离、公告、解散与双向黑名单。网络用例需设置 `DNF_MYSQL_TEST=1`。
- [协议边界](../../crates/protocol/tests/guild_test.rs) 检查截断、尾随字节、变长身份往返和退会清理。
- [test_guild_ui.py](../../tests/test_guild_ui.py) 驱动窗口、输入和渲染，[test_guild_skills.py](../../tests/test_guild_skills.py) 与 [test_power.py](../../tests/test_power.py) 驱动技能和基地用例。
- [test_channel_mysql.py](../../tests/test_channel_mysql.py)、[test_common_skills.py](../../tests/test_common_skills.py)、[test_mail.py](../../tests/test_mail.py) 和 [test_mysql_tools.py](../../tests/test_mysql_tools.py) 覆盖权限、名册、升级、邮件和旧库升级。

### 本次联机回放

以下测试均以本地进程和随机库执行。离屏输入走正式网络线程，初始角色、金币和位置由夹具准备。调试构建在高负载下使用 `DNF_TEST_PEER_TIMEOUT` 延长回放等待。正常窗口仍按协议的超时规则运行。

| 用例 | 已通过的断言 |
| --- | --- |
| `GuildDesktop.test_registration_window` | 走到博肯，打开创建窗，检查只有名称、重复确认和确认。建会后公会名为同盟，本人为会长，名册一人，累计经验零，头顶公会名已显示，金币从 700000 变为 400000 |
| `GuildDesktop.test_blacklist_window` | 进入社区第四页，输入离线角色名，查到新行。先取消解除，再确认解除。最后名单清空，目标点数恢复 |
| `GuildNetwork.test_account_capacity` | 登记十人，重复与超限分别拒绝，同账号换角色和频道保留名单，删除后能补一人 |
| `GuildNetwork.test_membership_session` | 账号行锁互不阻塞、GM 限制、跨日日期、双向拦截、收到邀请后才拉黑、解除后重新邀请、跨频道发言与公告、非会长拒绝和解散。第三名角色未收到同会通知 |
| [`ChatInput.test_guild_chat`](../../tests/test_chat_input.py) | 实际输入栏切换公会和附近并接收回显，只有附近发言显示头顶气泡 |
| `Mailbox.test_guild_mail_window` | 选全体成员时清空金币，禁用附件，扣一次邮费并给离线新进成员投递正文 |

本机多条 TLS 连接未覆盖公网延迟、双设备或历史运营服实测。原版分发表、原指令局部执行和本项目的离屏回放均保留各自的验证范围。

### 复测

在仓库根目录使用项目 Python 环境。第一组覆盖同版入口、参数、角色修正、提示、公会与黑名单升级、势力战各表的保留和清理。数据库测试需要已配置的本机测试实例，夹具创建独立的临时库。

```sh
PYTHONPATH=tests DNF_MYSQL_TEST=1 .venv/bin/python -B -m unittest -v \
  test_guild.NativeGuild test_guild_skills.GuildNative \
  test_guild_facilities.NativeFacilities test_guild_ui.GuildInputs \
  test_power_gate.NativeSouthGate test_power_up.NativePowerUp test_power_war.NativePowerWar \
  test_assault_ghost.NativeAssaultGhost test_assault_hp_native test_power_penalty.NativePowerPenalty \
  test_mysql_tools.Migration.test_assault_hp_upgrade test_mysql_tools.Migration.test_power_war_lifetime \
  test_mysql_tools.Migration.test_guild_services_upgrade \
  test_mysql_tools.Migration.test_guild_and_blacklist_upgrade
```

联机测试使用配套的客户端、频道和本机素材。可用 `DNF_TEST_CLIENT`、`DNF_TEST_SERVER` 指定已编译的可执行文件。以下各模块还包含部分同版入口测试，不能与上一组重复计数。测试中使用的 `power` 命令从隔离频道的标准输入发出。

```sh
PYTHONPATH=tests DNF_MYSQL_TEST=1 DNF_TEST_PEER_TIMEOUT=110 DNF_TEST_UI_TIMEOUT=620 \
  .venv/bin/python -B -m unittest -v test_guild test_guild_facilities test_guild_skills \
  test_power test_power_gate test_power_up test_power_war \
  test_power_ranks test_power_penalty test_assault_ghost test_assault_hp
```
