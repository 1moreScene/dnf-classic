# 60 版好友关系、在线状态与账号黑名单

## 核对依据

- 本地 `raw-exe/DNF.exe` 的 SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。下表使用虚拟地址。`tests/test_friends_server.py` 校验分发表，在隔离 x86 环境中执行好友读包与容器操作，未运行原版完整会话。
- 本地 `Citris60-Server-src-20261206.zip` 的 SHA-256 为 `3497186c618c97bdc7f6fb47dbaccb1b5cde2e0cb1bda05854ba6ab55bfcf54d`。以压缩包内 `src/Citris60.Server` 为根，核对了 `Data/CharacterStore.Core.cs`、`Data/CharacterStore.Social.cs`、`Handlers/Social/ServerSession.FriendsAndBlacklist.cs`，以及 `ServerSession.MainLoop.cs`、`ServerSession.TownSync.cs`、`TownPresence.cs` 和 `Proto/PacketIds.cs`。仓库内的参考源码只包含其中一部分。
- 这组功能复用现有字符串、社区窗口和角色字段，未增加 PVF 标签或脚本值。

## 命令和通知

下文的变长名字使用四字节小端长度和 1 至 29 个客户端代码页字节。命令允许原有分组末尾的零填充。错误应答为 0 和单字节错误码。角色号为角色数据库主键，不能用城镇 ActorId 或槽位代替。

| 帧类型和编号 | 客户端入口 | 线字段及消费者 |
| --- | --- | --- |
| 命令 63 ADD_FRIEND | 41891F | 请求为变长名字。成功应答依次为 1、名字、等级 u8、职业 u8、成长 u8、角色号 u32、两次频道 u8。418965..4189B1 分别调用 B3E570、BC8210、BC82A0，418A39 调用 573540。 |
| 命令 64 REMOVE_FRIEND | 418B80 | 请求为变长名字。成功应答为 1 和名字，418BC6 调用 5730D0。类型 0 的通知 64 属于公会。 |
| 通知 56 FRIEND_LIST | 4306BA | 数量 u8，4306E6、4306E9 按每条 42 字节读取。依次为频道 u8、对方是否拉黑本人 u8、在线 u8、补零至 30 字节的名字、等级 u16、职业 u8、成长 u8、角色号 u32、频道 u8。430791、4307E4 走 573540 和 572A80。 |
| 通知 54 和 55 | 43081F、4308A5 | 依次为频道 u8、变长名字、对方是否拉黑本人 u8。上线或离线分别用 572A80、572AC0 更新，再转入 573D70、573F40。离线频道为 255。类型 1 的同号命令属于决斗场。 |
| 命令 128、129、130 | 418C36、418D54、418DC0 | 登记、解除、请求账号黑名单。新增好友时先推送类型 1 的 129 成功应答，拉黑时先推送类型 1 的 64 成功应答，同账号已入场角色也会收到。 |

`dnf_protocol::friends` 与 `dnf_protocol::blacklist` 共享名字编码和回执匹配。等待删除应答时，其他目标的同号成功通知留在异步队列。服务器没有为同名、同号的联动回执附加请求号。

`NativeFriends.test_native_records` 预留三条记录的容量，替换系统代码页转换、线程临时区、词条、输出及地图同名角色查询。BC8210、BC82A0、BC82F0 和 B3E570 从原读包游标读取，573540、572F40、575EC0 实际构造并写入记录。容器步长 0x154，等级、职业、转职、觉醒分别位于 +1C、+20、+24、+28，频道在 +30，角色号在 +34，屏蔽标志在 +13C。56 的首频道为 255 时，4307C4 跳过 572A80，因此即使线上第二字节为 1，初始离线行仍保留 -1 和 0。63 在 418AA3 至 418B01 用末尾频道更新在线状态。后续 54 和 55 均更新屏蔽标志，64 调用 5730D0 删除对应姓名并前移后续记录。测试在列表整理或消息显示边界停止。

## 服务端

`Handle_FRIEND_CHANGE` 和 `CharacterStore.ChangeFriend` 使用已选角色的有效租约。好友是单向登记，目标可以离线或为同账号其他角色，无需对方确认。不存在、自己、无效名字返回 1，普通账号加 GM 返回 90，删除未登记角色返回 21，重复添加返回 18，满 32 人返回 4。顺序按角色号，项目现有 `characters.grow_type` 已存转职和觉醒组合字节。

`UpdateBlacklist` 以账号为单位，最多登记 10 个目标角色。登记成功时删除该账号全部角色指向目标的好友关系，保留对方指向自己的单向关系。同账号的其他在线角色接收命令 64 的成功应答，黑名单登记时间与排序在请求 130 时更新。添加好友时只给当前角色建关系，同时解除该账号对目标的拉黑。只有确实删掉黑名单行且黑名单点数高于抵消值才回退一点。主关系、黑名单和声望在一个事务中提交，账号行锁与跨频道业务锁保证同账号操作有序。

在本项目中，同账号不同角色可以同时连接不同频道。若甲发 128 时数据库行正在等待解锁，乙发 63 正在等待同账号业务锁，甲提交给乙的 64 可能仍在乙的待发队列。乙拿到业务锁时先取出截至最后一条 64 或 129 的已排队通知，保持顺序发送，再发本轮 129 和 63。`test_account_and_rollback` 用 MySQL 行锁重现该时序，同时检查注入回滚时不发送解除通知。

`ServerSession.TownSync` 首次进入城镇后调用 `syncFriends(true)`，后续增删、上下线和账号屏蔽变化用 `WatchFriends`、`MarkFriendsChanged`、`TakeFriendsChanged` 触发状态刷新。Rust 复用 `World` 的选角路由和 `Outbox`，按目标角色号建立反向索引，合并同一读周期的变更。首次进入下发一次 56，包括 `TownAndTutorialHandlers.cs` 第 379 行教学回房的 `enterTownPresence(firstTownEntry)`，后续按 `ListFriends` 对所有现存好友分别下发 54 或 55。过门、进出副本不会移除路由，退回选角和断线撤销路由并通知关注者。已有路由下同频道再次登记不产生上下线。普通选角、好友增删和异步状态刷新均在频道状态锁外访问 MySQL。教学回房沿用现有同步回城路径。

`TownPresence.cs` 第 279 至 313 行的 `Enter` 登记角色号，522 至 554 行的 `FindOnlineCharacter` 与 `Snapshot(..., false)` 要求该角色已登记，685 至 705 行的 `SendToCharacters` 同样检查角色号。Rust 的教学副本需要提早登记队伍路由，故 `World::social_recipient` 只返回首次入城后的地址。悄悄话与好友列表沿用该判定。按角色号、精确姓名、频道加 ActorId 查找分别走同一目录的三个索引，换区和注销在同一把锁内更新，锁内不读数据库或发送通知。

## 安装和验证

- 新 MySQL 库用 `crates/server/mysql.sql`。旧库停服后，项目专用本地实例运行 `.venv/bin/python tools/mysql_local.py check` 会调用 `ensure_dungeon_schema`。普通 `start` 只启动数据库进程。管理员也可以对项目库执行 `crates/server/blacklist_upgrade.sql` 补建 `character_friends`，同批版本还缺师徒表时执行 `crates/server/mentor_upgrade.sql`。升级脚本可重复执行，保留已有黑名单与点数。
- `cargo test -p dnf-protocol --lib friends::` 核对 GBK、长度、固定行、截断、重复、填充、命令和通知分流。
- 从仓库根目录运行 `DNF_MYSQL_TEST=1 PYTHONPATH=tests .venv/bin/python -m unittest -v test_friends_server test_opening.Opening.test_return`。真服用例使用本机专用 MySQL 实例中的临时库、多条独立 TLS 连接和本次构建的 `DNF_TEST_SERVER`。覆盖跨频道在线状态、反向屏蔽、同账号跨角色联动、回滚、离线容量、教学副本回房前后的好友与悄悄话、重登和重复升级。原版客户端完整联机和公网跨设备未在此脚本内验证。
