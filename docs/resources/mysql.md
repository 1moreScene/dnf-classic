# MySQL 角色库与 SQLite 存档迁移

[服务端入口](../../crates/server/src/main.rs)默认读取 `runtime/mysql/server.json`。本机使用独立的 MySQL 8.0.44 实例，地址 `127.0.0.1:3308`，数据库 `dnf_classic`，使用 InnoDB 和 `utf8mb4_0900_bin`。游戏频道仍由服务端自己的 `--listen` 参数控制。

## 本机启动

已迁移的开发机继续使用原来的 VS Code 启动项。`tools/start_dnf.py` 会用项目虚拟环境检查现有专用实例、数据目录和角色库版本，实例停止时自动拉起。只启动客户端不会触碰数据库。专用实例是后台进程，关闭游戏不关闭 MySQL。直接运行 Rust 程序前可手动启动并检查。

```powershell
.venv/Scripts/python -X utf8 tools/mysql_local.py check
python -X utf8 tools/start_dnf.py --server-only --console
```

先停游戏服务端，再按需执行 `.venv/Scripts/python -X utf8 tools/mysql_local.py stop`。没有注册系统服务，也不会接管 3306 或 3307。`runtime/mysql/data` 是数据目录。`runtime/mysql/admin.json` 只供本机建库、迁移和测试。`server.json` 是游戏进程使用的账号。两种凭据均在本机生成，禁止打进客户端、安装包、仓库或日志。

## 新机器与备份

1. 安装 MySQL 8，确保 `mysqld` 可从 PATH 启动，按 README 安装 `requirements-dev.txt`。建表使用 MySQL 8 的不可见列和表达式默认值，本机实测版本为 8.0.44。
2. 在项目根目录执行 `.venv/Scripts/python -X utf8 tools/mysql_local.py start`。它只在本机回环地址创建和启动独立实例，尚未创建角色库。
3. 首次建库只选择下面一个入口。脚本对已有同名库直接报错。现有 MySQL 存档应使用 MySQL 备份恢复，禁止把旧的 SQLite 快照再次当作最新进度。

```powershell
# 没有旧存档的新服
.venv/Scripts/python -X utf8 tools/migrate_mysql.py --empty

# 或者停掉旧服后，从项目自己的 SQLite 版本 3 存档迁移
.venv/Scripts/python -X utf8 tools/migrate_mysql.py --source runtime/characters.sqlite
```

[迁移工具](../../tools/migrate_mysql.py)用 SQLite 备份接口读取已提交的 WAL，快照存放在 `runtime/backups/before-mysql-*.sqlite`。先核对完整性、外键、版本与表结构，再按[建表脚本](../../crates/server/mysql.sql)创建新库。业务行在同一事务中写入，提交前后均逐列、逐行比较，包括重复记录、BLOB、原密码哈希、三个顺序列和历史自增上限。DDL 单独提交，异常时可能留下空库，需查明原因后用新库名重试。独立复查命令如下，路径替换为实际快照。

```powershell
.venv/Scripts/python -X utf8 tools/migrate_mysql.py --verify <停服快照路径>
```

快照包含账号哈希和完整角色资料。迁移工具独占创建带随机后缀的新文件，写入前在 Windows 上只向当前用户和 SYSTEM 授权，在其他平台设置权限 `0600`。已有快照权限保持原样。相同时间戳的两次备份会保留两份文件。

首次开放登录之前复查。开放后的新增进度会产生预期差异。迁移是一次性切换，后续写入只进 MySQL。定期使用 MySQL 的一致性备份并在独立实例试恢复，覆盖数据、表结构、触发器和自增值。另行保护数据库配置和频道 TLS 密钥。不要直接复制运行中的数据目录。需要回退时先停写并备份当前 MySQL。仅在确认能接受丢弃切换后的新增进度时，才可用保留的旧程序和停服快照恢复旧库。

## 部署到公网主机

- 使用 Release 或 packaged 构建。开发调试版仍可显式打开旧文件供历史存档升级。Release 和 packaged 只接受 MySQL JSON 配置，连接失败直接退出。
- 自管 MySQL 可用 `tools/migrate_mysql.py --admin 管理配置.json --database 库名 --empty` 建库。管理员配置使用 PyMySQL 的连接参数。仅显式回环 IP 可省略 CA 文件。其他地址须提供 `ssl_ca` 或 `ca`，迁移和复查均强制启用 TLS 并验证服务器证书和主机名。迁移完成后，游戏进程单独使用只有目标库 `SELECT, INSERT, UPDATE, DELETE` 的账号。调试版还需要创建临时表的权限。
- 游戏配置字段为 `host`、`port`、`database`、`user`、`password` 和可选 `ca`。`port` 为数字。可用 `--database 绝对路径.json` 显式指定。Windows 安装版默认从服务端 EXE 同级 `runtime/mysql/server.json` 读取，macOS 安装版从 `$HOME/Library/Application Support/dnf-classic/runtime/mysql/server.json` 读取。
- 同机优先使用回环 IP。跨主机使用内网地址，配置 `ca` 指向可信的 MySQL CA 文件，服务器证书须匹配 `host`。不要在公网开放 MySQL 端口。实际服务器按需单独设置实例管理、数据库备份、并发配额和防火墙。
- 非回环游戏监听须提供 `DNF_TLS_CERT` 和 `DNF_TLS_KEY`，分别为 DER 证书和匹配的 PKCS#8 DER 私钥。服主将游戏频道的连接配置 `connection.json` 随客户端打包。数据库 CA 与游戏频道证书分别配置。公网链路、慢连接、故障恢复和多机负载仍需在部署环境验证。
- 每个服务端进程维护本地在线角色和队伍状态。只让一个游戏服务端进程负责这份角色库。离线改库后重新选角，直接在运行中修改 MySQL 不会自动推送到已选角色。

## 回归与复测

游戏存档测试统一使用本项目的 MySQL。先启动本机 3308 实例，在项目虚拟环境安装已有测试依赖（含 PyMySQL）。[Python 夹具](../../tests/mysql_database.py)和 [Rust 夹具](../../crates/server/src/db/fixture.rs)通过 `tools/migrate_mysql.py` 的 `isolated_database` 按正式 `mysql.sql` 建库。每个用例独占一个随机库，重启同一用例的频道时沿用原库。频道使用受限账号，建触发器和调整表结构使用该临时库的管理连接。Rust 默认使用项目 `.venv`，可用 `DNF_TEST_PYTHON` 指定其他已安装依赖的解释器。缺少本机专用实例时测试会报告错误，不会自动改用其他数据库。

```sh
cargo build --locked --offline -p dnf-server -p dnf-client
cargo test --locked --offline -p dnf-server --bin dnf-server -- --test-threads=4
cargo test --locked --offline -p dnf-protocol --lib
PYTHONPATH=tests .venv/bin/python -m unittest -v test_quest_growth test_class_change test_career_chains test_quest_catalog test_quest_chain test_career_dungeons
.venv/bin/python tools/quest_audit.py
```

旧文件转换测试仍需要 SQLite 输入样本。原版 C# 对照程序和 VS Code 状态文件沿用各自格式。以上均不参与 Rust 频道的存档结算。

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
