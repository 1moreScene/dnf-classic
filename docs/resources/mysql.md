# MySQL 角色库与升级

[服务端入口](../../crates/server/src/main.rs)默认读取 `runtime/mysql/server.json`。本机使用独立的 MySQL 8.0.44 实例，地址 `127.0.0.1:3308`，数据库 `dnf_classic`，使用 InnoDB 和 `utf8mb4_0900_bin`。游戏频道仍由服务端自己的 `--listen` 参数控制。

## 本机启动

开发机使用项目的 VS Code 启动项。`tools/start_dnf.py` 会用项目虚拟环境检查现有专用实例、数据目录和角色库版本，实例停止时自动拉起。只启动客户端不会触碰数据库。专用实例是后台进程，关闭游戏不关闭 MySQL。直接运行 Rust 程序前可手动启动并检查。

```powershell
.venv/Scripts/python -X utf8 tools/mysql_local.py check
python -X utf8 tools/start_dnf.py --server-only --console
```

先停游戏服务端，再按需执行 `.venv/Scripts/python -X utf8 tools/mysql_local.py stop`。没有注册系统服务，也不会接管 3306 或 3307。`runtime/mysql/data` 是数据目录。`runtime/mysql/admin.json` 只供本机建库、升级和测试。`server.json` 是游戏进程使用的账号。两种凭据均在本机生成，禁止打进客户端、安装包、仓库或日志。

### 已有版本 3 角色库

#### 公会与账号黑名单

1. 先停止旧频道并备份完整角色库，记录 `guilds`、`guild_members`、`guild_state` 的行数。公会登记现只需要名称，升级会删除旧 `guilds.address` 及其唯一索引，回退旧服需还原备份。公会编号、名称、成员、会长、公告、技能和其他公会进度继续关联同一编号。
2. 本机项目实例运行 `.venv/bin/python tools/mysql_local.py check`。它与安装器共用版本 3 升级逻辑，按实际列和表增量执行，重复运行会跳过已完成的项目。单独执行 `start` 只启动数据库进程。在已有 `runtime/mysql/admin.json` 的项目实例中，`tools/start_dnf.py --server-only` 未指定 `--database` 时会自动调用上述检查。单独编译、直接运行频道二进制、显式指定数据库路径都不会自动升级 MySQL。
3. 自管 MySQL 可改用脚本。先用 `SHOW COLUMNS FROM guilds` 确认仍有旧列时，执行一次 [guild_name_upgrade.sql](../../crates/server/guild_name_upgrade.sql)。如果 `guild_members` 仍只有角色、公会、职位三列，执行一次 [guild_upgrade.sql](../../crates/server/guild_upgrade.sql)。执行 [blacklist_upgrade.sql](../../crates/server/blacklist_upgrade.sql) 补齐账号黑名单、黑名单点数和角色好友表。已有黑名单的旧库也需要建好 `character_friends`，可重复执行，关系与核对步骤见[好友服务](../pvf-script/friends-server.md)。再按顺序执行 [guild_presence_upgrade.sql](../../crates/server/guild_presence_upgrade.sql)、[guild_storage_upgrade.sql](../../crates/server/guild_storage_upgrade.sql) 和 [power_war_upgrade.sql](../../crates/server/power_war_upgrade.sql)。后三份均用 `CREATE TABLE IF NOT EXISTS`。
4. 对照升级前的行数，核对 `guilds` 只含 `guild_id` 和 `name`，并点名查询 `SELECT character_id,guild_id,grade,joined_at,memo FROM guild_members`。后两列是 MySQL 隐藏列。没有可查入会时刻的旧成员保留零，新成员记录加入时刻。再启动配套新版频道和客户端。

[建库与升级工具](../../tools/migrate_mysql.py) 在旧版本 3 库中按依赖顺序补建十四张表。角色在线时间为 `character_presence`，无历史记录时离线时长为零。仓库主表、物品、流水为 `guild_storage`、`guild_storage_items`、`guild_storage_log`。频道安排、参战记录、上期排名、雕像留言、胜方增益、角色余额分别为 `power_war_rounds`、`power_war_members`、`power_war_ranking`、`power_war_messages`、`power_war_bonus`、`character_power`。其余四张表均在同一份 `power_war_upgrade.sql` 中。已安装早期势力战版本的自管实例也应再次执行这份脚本。

| 表 | 关联与生命周期 |
| --- | --- |
| `power_war_hp` | 同一角色在不同频道的幸存者 HP 分开保存，按频道和角色号关联 `power_war_members`。无记录为 100%，存活时的 0% 仍可入场。删除场次时级联清理，主动退出和重启不会重置。 |
| `power_war_guild_ranks` | 一条记录对应一个频道和一个上届获奖公会。依赖已结算的 `power_war_ranking`，不依赖下一场排期。解散或下一场结算撤销旧勋章。 |
| `power_war_ghosts` | 按角色号保存原场次频道和复活截止 Unix 秒。换线不改截止时刻，原场次结束时删除。 |
| `character_power_status` | 按角色号保存判罚截止 Unix 秒与最近结算的东八区自然日。旧角色无基准日时先登记当天，避免更新后追扣过往所有日期。主动退场冷却仍保存在 `character_power.rejoin_at`。 |

旧场次若没有公会排名快照，不用现有公会余额或角色前三名推算。首次实际结算后才产生勋章。排期和开战不会撤销上期勋章、雕像和留言。

#### 师徒关系

已有版本 3 角色库先停服、备份。项目本机检查和 Ubuntu 安装器使用同一份 [MySQL 建表定义](../../crates/server/mysql.sql) 补建师徒关系、活动、贡献、角色及账号的每日疲劳记录。自管实例可重复执行 [mentor_upgrade.sql](../../crates/server/mentor_upgrade.sql)。新库直接包含这五张表。服务端会在监听前检查表结构。字段与生命周期见[师徒关系](../pvf-script/mentor-server.md)。

#### 其他版本 3 更新

宠物更新前请先停服、备份角色库。本机执行 `.venv/bin/python tools/mysql_local.py check`，升级程序会按需增加 `character_creatures.name` 和 `creature_feed_effects`，保留已有实例、任务和成长记录。自管 MySQL 若尚未加列，可改为在该角色库执行一次 [creature_upgrade.sql](../../crates/server/creature_upgrade.sql)。两种升级方式任选其一。

本机 `mysql_local.py check` 和 Ubuntu 安装器共用 [ensure_dungeon_schema](../../tools/migrate_mysql.py)。核对实例 UUID、库名和版本后，管理连接按 [mysql.sql](../../crates/server/mysql.sql) 补齐缺失的异界入场记录、两塔成绩、奖励和每日物品记录表，保留已有记录。

直接运行服务端或使用自管 MySQL 时，先备份，在游戏所用的角色库执行 [tower_upgrade.sql](../../crates/server/tower_upgrade.sql) 可补齐下列三张表。前两张用于选塔校验，缺表会报“您选择了不存在的地下城”。第三张在选角时读写，升级服务端前需要建好。可用游戏账号在当前库检查，应能查到三行。

```sql
SELECT table_name FROM information_schema.tables
WHERE table_schema = DATABASE() AND table_name IN ('tower_records', 'tower_reward_runs', 'character_daily_items');
```

[每日物品](../pvf-script/apc-tower-network.md#每日补足死神的邀请函)按角色与物品编号保存最后一次成功检查的游戏日。升级不会修改背包，也不预填领取记录。当天第一次选角时已有五张及以上的角色只登记游戏日。

## 新机器与备份

1. 安装 MySQL 8，确保 `mysqld` 可从 PATH 启动，按 README 安装 `requirements-dev.txt`。建表使用 MySQL 8 的不可见列和表达式默认值，本机实测版本为 8.0.44。
2. 在项目根目录执行 `.venv/Scripts/python -X utf8 tools/mysql_local.py start`。它只在本机回环地址创建和启动独立实例，尚未创建角色库。
3. 首次建库执行下列命令。仅显式指定 `--empty` 才会创建空白角色库。同名库由 MySQL 拒绝。已有实例按上文升级或使用 MySQL 备份恢复。

```powershell
.venv/Scripts/python -X utf8 tools/migrate_mysql.py --empty
```

[建库工具](../../tools/migrate_mysql.py)执行[建表脚本](../../crates/server/mysql.sql)并登记版本 3。MySQL 的建表操作独立提交，异常退出可能留下未完成的库，需查明原因后用新库名重试。定期使用 MySQL 一致性备份并在独立实例试恢复，覆盖数据、表结构、触发器和自增值。另行保护数据库配置和频道 TLS 密钥。不要直接复制运行中的数据目录。

## 部署到公网主机

- 部署时使用 Release 或 packaged 构建。开发、测试和发布共用 MySQL 连接、预处理、取值及事务实现。服务端只接受 MySQL JSON 配置，连接失败直接退出。
- 自管 MySQL 可用 `tools/migrate_mysql.py --admin 管理配置.json --database 库名 --empty` 建库。管理员配置使用 PyMySQL 的连接参数。仅显式回环 IP 可省略 CA 文件。其他地址须提供 `ssl_ca` 或 `ca`，建库和升级均强制启用 TLS 并验证服务器证书和主机名。建库完成后，游戏进程单独使用只有目标库 `SELECT, INSERT, UPDATE, DELETE` 的账号。调试版还需要创建临时表的权限。
- 游戏配置字段为 `host`、`port`、`database`、`user`、`password` 和可选 `ca`。`port` 为数字。可用 `--database 绝对路径.json` 显式指定。Windows 安装版默认从服务端 EXE 同级 `runtime/mysql/server.json` 读取，macOS 安装版从 `$HOME/Library/Application Support/dnf-classic/runtime/mysql/server.json` 读取。
- 同机优先使用回环 IP。跨主机使用内网地址，配置 `ca` 指向可信的 MySQL CA 文件，服务器证书须匹配 `host`。不要在公网开放 MySQL 端口。实际服务器按需单独设置实例管理、数据库备份、并发配额和防火墙。
- 非回环游戏监听须提供 `DNF_TLS_CERT` 和 `DNF_TLS_KEY`，分别为 DER 证书和匹配的 PKCS#8 DER 私钥。服主将游戏频道的连接配置 `connection.json` 随客户端打包。数据库 CA 与游戏频道证书分别配置。公网链路、慢连接、故障恢复和多机负载仍需在部署环境验证。
- 每个服务端进程维护本地在线角色和队伍状态。只让一个游戏服务端进程负责这份角色库。离线改库后重新选角，直接在运行中修改 MySQL 不会自动推送到已选角色。

## 语句与参数

[频道连接](../../crates/server/src/db.rs)使用 MySQL 二进制预处理。业务代码直接写 MySQL 语句。[参数计划](../../crates/server/src/db/dialect.rs)把 `?1`、`?2` 等编号按出现顺序绑定到 `?`，同一个参数可以重复传入。非负数传给有符号 BIGINT 列时先核验上限，以免扣款表达式按无符号减法执行。

严格写入与允许重复登记可以复用相同的 SQL 文本。只有显式调用 `insert_if_absent` 才把 MySQL 重复键错误 1062 视作未插入，外键错误、越界或其他失败仍交给上层处理。使用 `ON DUPLICATE KEY UPDATE` 时按一条登记记录返回受影响行数。GM 强化临时表在频道主连接创建，用于在强化事务中消费一次性效果。发行版游戏数据库用户同样需要目标库的 CREATE TEMPORARY TABLES 权限。

## 回归与复测

游戏存档测试统一使用本项目的 MySQL。先启动本机 3308 实例，在项目虚拟环境安装已有测试依赖（含 PyMySQL）。[Python 夹具](../../tests/mysql_database.py)和 [Rust 夹具](../../crates/server/src/db/fixture_test.rs)通过 `tools/migrate_mysql.py` 的 `isolated_database` 按正式 `mysql.sql` 建库。每个用例独占一个随机库，重启同一用例的频道时沿用原库。频道使用受限账号，建触发器和调整表结构使用该临时库的管理连接。Rust 默认使用项目 `.venv`，可用 `DNF_TEST_PYTHON` 指定其他已安装依赖的解释器。缺少本机专用实例时测试会报告错误，不会自动改用其他数据库。

```sh
cargo build --locked --offline -p dnf-server -p dnf-client
cargo test --locked --offline -p dnf-server --bin dnf-server -- --test-threads=4
cargo test --locked --offline -p dnf-protocol --lib
PYTHONPATH=tests .venv/bin/python -m unittest -v test_quest_growth test_class_change test_career_chains test_quest_catalog test_quest_chain test_career_dungeons
.venv/bin/python tools/quest_audit.py
```

[类型回归](../../crates/server/src/db/mysql_types_test.rs)通过实际 MySQL 二进制协议核对带符号整数、无符号列、浮点数、UTF-8、二进制和空值，并验证跨频道与房间事务回滚。开发和发布构建都应运行 `cargo test --locked --offline -p dnf-server --bin dnf-server -- db::`，发布构建在 `--bin` 前增加 `--release`。现行频道没有文件存档入口。以往测试记录中的本地文件只说明当时的实验条件，复测时使用本文的隔离 MySQL 流程。[工具回归](../../tests/test_mysql_tools.py)核对默认、packaged 和全部特性的实际依赖树，拒绝第二套驱动。参考服源码对照只读原包，项目的扣量与跨槽冷却由[临时频道](../../tests/test_fighter_brawler_channel.py)实测。调试启动器测试检查工作区任务和内置调试器清单，不访问个人编辑器状态库。

同账号的角色可以同时在不同频道开通契约。续期先按账号和服务号插入或锁定记录，再通过 `SELECT ... FOR UPDATE` 读取最新截止时间。这样即使礼包、邮件事务先前已建立读取快照，也能累加已提交的续期。遗忘之契约洗点先锁同一记录再核验有效期，防止技能固定后重建备份。通知只记入本次提交的期限，其他频道的变化由契约版本触发复查。[契约并发回归](../../tests/test_mysql.py)检查同时开包、固定期间洗点、提取商城赠礼期间开通另一项契约。

在本机项目实例上运行，测试服使用随机的 `dnf_test_*` 独立库和临时端口。结束时撤销本次授权并删除该库。测试用触发器仅安装在测试库。Windows 和 macOS 的发布包登录验证也使用独立库。

```powershell
cargo build --locked --release -p dnf-server
$env:DNF_TEST_SERVER="$pwd/target/release/dnf-server.exe"
$env:DNF_MYSQL_TEST="1"
$env:PYTHONPATH="$pwd/tests"
.venv/Scripts/python -X utf8 -m unittest -v test_mysql test_channel_mysql test_mysql_tools
.venv/Scripts/python -X utf8 -u tools/benchmark_mysql.py party solo login
.venv/Scripts/python -X utf8 -u tools/benchmark_wan.py --seconds 900 --pause-seconds 2
.venv/Scripts/python -X utf8 -u tools/benchmark_wan.py --seconds 900 --pause-seconds 8
```

[频道并发回归](../../tests/test_channel_mysql.py)用测试连接锁住单行并从 Performance Schema 核实等待关系。测试服的管理命令只通过该进程私有的标准输入发送。[50 人延迟测试](../../tools/benchmark_wan.py)默认持续 900 秒，在本机启动 50 条独立 TLS 连接和仅限回环地址的 TCP 中继。限速和延迟在登录、选角、进街和建房完成后开始，不修改系统网络。4 个慢读会话每 30 秒暂停一次，下行每秒上限 8 KiB。结束时检查各人的公会通知、决斗胜负、退回选角的回执和城镇坐标。使用普通 Python 模式运行，保留所有断言。

每次测试在本机生成单独的 `artifacts/wan-年月日-时分秒/`。`samples.jsonl` 是服务端进程和参与者采样，`latencies.json` 的原始耗时以秒计，`summary.json` 汇总客户端毫秒分位数、逐人计数、中继错误和服务器二进制哈希。`metrics.json` 为每秒刷新的服务端累积快照，可能缺少退出前最后不足一秒的事件。

使用 `DNF_SERVER_METRICS` 指向尚不存在的文件可以每秒导出累计次数、总微秒、最大微秒和以 2 为底的微秒直方图。`wait` 含本频道互斥锁、同队或同房席位的等待，`checkout` 和 `checkin` 是取出和归还房间的处理时间，`room` 是独立房间执行时间，`rules` 是启动预热，`sql` 含驱动执行和取回结果，`commit` 是其事务提交子集，`queue_to_write` 从通知入队计到写出。`character` 是同账号角色命令，`street` 是入城或过门准备，`depart` 是退选角或断线写回，`guild` 含同会排队，`duel` 是房间独立处理死亡或超时的时间。指标有包含关系，不能累加为端到端耗时。详见[性能复测](server-performance.md)。

## 本机对照记录

本轮在 macOS 本机专用实例中按相同的 MySQL 表结构建立独立库。以下检查只涉及当次构建和临时数据。

- 默认、packaged、全部特性通过 `cargo tree --offline --locked` 检查，服务端均使用 mysql 26.0.1。开发和 Release 二进制分别核对了动态库、配置文件拒绝路径、真实频道登录和事务。
- 111 条改写的 SQL 及片段通过两版参数计划逐条比对，忽略排版空白后，实际 SQL、参数顺序、重复键和更新策略相同。全源码预处理扫描扩展到不带参数的语句及 REPLACE，批量测试夹具逐条验证。开发和 Release 各有 623 条通过。该扫描不涵盖动态字符串拼接，另用实际登录、材料、设置、势力战和交易测试覆盖相关调用。
- 两版各自以 [任务审计](../../tools/quest_audit.py) 生成相同的角色用例。1479 个任务产生 2372 条结果，接取状态、可用等级、奖励选项、金币、经验、物品编号和数量均一致。对 977 条不同的交付报文逐件解析，差异全在 998 件装备的四字节品质种子。按 [交付代码](../../crates/server/src/quest.rs) 的 13 字节物品记录和 PVF 装备索引核实编号、数量、种子范围、强化类别和数值，其他字节一致。改写前后的开发构建比较也得到相同结论。
- [移动用例](../../tests/test_mysql.py) 以 SET_IP 应答作为移动处理完毕的依据。查看角色现在额外读取势力战积分，不能用它测移动查询量。十二次移动前后计数相同，另按位置表核实等待期间的读写计数、退选角的唯一写入和实际坐标。
- [安装器用例](../../tests/test_ubuntu_install.py) 另建临时 MySQL 实例，验证初次建库、最小授权、缺表修复、复用凭据和拒绝接管已有库。该测试不安装系统服务。
