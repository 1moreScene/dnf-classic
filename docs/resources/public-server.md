# 公网部署与 Script.pvf 校验

## Ubuntu 部署入口

使用 [Ubuntu 部署说明](../../deploy/ubuntu/README.md)和 [systemd 单元](../../deploy/ubuntu/dnf-server.service)。配置模板提供两种端口安排，均为项目部署示例，可换成运营方实际分配的端口。示例 IP 是文档地址，必须替换。

| 用途 | [同端口](../../deploy/ubuntu/network.example.json)的本机及公网端口 | [异端口映射](../../deploy/ubuntu/network.nat.example.json)的公网端口 | 使用位置 |
| --- | --- | --- | --- |
| 频道入口 | TCP 18002 | TCP 28002 | 客户端 `--server` 和频道目录 |
| 频道 1、10、51、52、53 的中继 | TCP 18003–18007 | TCP 28003–28007 | LOGIN_OK |
| 每频道两个探测端口 | UDP 18008–18017 | UDP 28008–28017 | CHANNELINFO |

服务端以 `--network <network.json>` 启动。它和 `--listen` 互斥。仅用原有 `--listen` 或不带参数，仍按连接实际网卡公布地址、由操作系统分配中继和探测端口，适用于开发测试。

- `listen` 是本机 IPv4 和入口端口，可绑定指定网卡或 `0.0.0.0`。`public_ip` 是客户端能访问的 IPv4。只绑定本机地址，不要求公网 IP 属于本机网卡。
- `public_port` 是映射后的外部入口端口。每行的 `id` 对应频道编号，`relay` 是本机中继 TCP 端口，`nat` 是两个本机 UDP 探测端口。`public_relay` 和 `public_nat` 分别给出对外端口。省略外部端口时使用对应本机值，UDP 的映射顺序不能调换。
- [配置检查](../../crates/server/src/network.rs)要求每个已开放频道恰好一行，不依赖排列顺序。不能使用 0 端口。入口与中继一起检查 TCP 冲突，UDP 单独检查，映射前后分别检查。执行 `dnf-server --network network.json --check-network` 可离线查看完整映射，不尝试绑定端口或访问数据库。真正启动时若端口占用则报告具体失败，不降级为临时端口。
- [目录和换线](../../crates/server/src/channel.rs)、[登录](../../crates/server/src/account.rs)与[初始通知](../../crates/server/src/main.rs)复用同一个对外地址。[中继和探测](../../crates/server/src/peer_network.rs)在本机监听并写入映射后的端口。[客户端](../../crates/protocol/src/peer_network.rs)沿用原字段。中继 TLS 仍校验玩家最初指定的频道主机名或 IP。
- 外部网关仍须执行实际转发并保持返回流量的源地址及端口。UDP 请求 1 从原端口应答，5 从另一个端口应答。玩家间的 UDP 直连另有各自的地址和端口。应用不管理路由器、防火墙或云安全组。

## 日志位置

[服务端日志](../../crates/server/src/server_log.rs)默认对工作区的 `runtime/logs/server.log` 追加写入。Ubuntu [systemd 服务](../../deploy/ubuntu/dnf-server.service)设置 `DNF_SERVER_LOG_DIR=/var/log/dnf-classic`，完整文件路径为 `/var/log/dnf-classic/server.log`。手动部署可用该环境变量分别指定每个进程的日志目录。Windows 安装版默认使用 `%LOCALAPPDATA%\dnf-classic\logs\server.log`，macOS 安装版使用 `~/Library/Logs/dnf-classic/server.log`。

单文件 10 MiB，最多 5 份历史文件，按 UTC 时间记录。启动前的预检命令在显式指定目录时也会记录结果。运行 `python tests/test_server_log.py -v` 验证追加、轮转、版本拒绝和认证敏感信息过滤。业务控制台的输入及响应不写入日志。

## 发布检查

1. 使用同一构建版本的客户端、服务端和对应的资源。按 [MySQL 部署](mysql.md#部署到公网主机)准备独立游戏账号和备份。同一角色库由一个游戏进程管理。MySQL、管理配置和私钥只留在服务侧。
2. 在部署机对实际要使用的归档运行 `dnf-server --verify-pvf --pvf <路径>`，确认退出成功。外置文件旁保留配套的 `Strings/etc.txt`、`stackable.txt`、`quest.txt`。使用打包版内嵌归档时，检查和启动均省略 `--pvf`。全量 CRC 检查只执行检查并退出，不启动监听。
3. 按照 [Ubuntu 部署说明](../../deploy/ubuntu/README.md#服主打包客户端)把 `/opt/dnf-classic/client/connection.json` 放入新版客户端的 `dnf-client/native/`。玩家直接启动 `dnf-client.exe`。频道和中继使用随包的专用信任根[验证服务端身份](account.md#tls-与部署)，无需向系统安装证书。
4. 在不同外网出口分别验证注册、登录、选角、换线、组队过图和决斗场。确认两端能互通，分别验证 UDP 直连和 TCP 中继回退，再重启复查端口。当前[认证配额](account.md#服务端资源限制)是进程级限制，共享出口也共享来源额度。[模拟广域网结果](server-performance.md)不能代替目标主机实测。
5. 更新或回滚时成套切换两端和资源并重启。不要只替换运行中实例旁的文件。旧频道协议在 TLS 协商阶段被拒，已通过新协议但归档不同的客户端收到版本错误。

## 频道如何校验版本

校验属于本项目 TLS 扩展。[客户端](../../crates/client/src/characters.rs)和[服务端](../../crates/server/src/main.rs)都使用所挂载的 [Archive::raw_bytes](../../crates/pvf/src/archive.rs)，按整个文件原始字节计算 SHA-256。服务端每次启动计算一次，在线客户端在创建角色流程时计算一次，重试复用。文件来源可为外置归档或服务端内嵌归档。未固定某个发行版本的摘要，也不信任资源清单中的来源值。

| 顺序 | TLS 1.3 内的内容 |
| --- | --- |
| 1 | 频道只接受 ALPN `dnf-channel/2`。服务端发送独立的 32 字节随机挑战。 |
| 2 | 客户端回复 32 字节 `HMAC-SHA256(key=SHA256(Script.pvf), message=挑战)`。 |
| 3 | 服务端用已加载归档的摘要验证。本次失败返回单字节 0 并关闭连接，客户端沿用原中文词条 159。截断、超时、未知结果均不进入账号流程。 |
| 4 | 成功返回单字节 1，随后才签发独立的 32 字节票据，分配会话并下发通知 1、0。原 LOGIN、REGISTER 及游戏帧不变。仅登录成功才激活中继授权。 |

[公共实现](../../crates/protocol/src/tls.rs)使用 ring 的 SHA-256 和 HMAC 验证接口。[服务端握手](../../crates/server/src/tls.rs)沿用认证前连接配额和 10 秒读取截止时间，不接受客户端上传文件。每次新连接多一次挑战往返。同一连接换线复用已校验的会话，换线成功时轮换票据。中继仍使用 `dnf-relay/1`。

**校验范围**仅限 `Script.pvf` 的字节一致性。包括目录和未使用的正文，也包括尾部填充。不检查 NPK、外置词条、ChannelScript.pvf、程序文件或运行时内存。挑战使旧应答不能直接复用。发行文件和摘要可由玩家取得，持有正确摘要的改造客户端也能算出应答。服务端仍需独立核定伤害、掉落、结算和物品变更。归档结构与正文 CRC 另见[容器检查](../pvf-script/container.md#scriptpvf-的校验时机)。

## 原版证据与验证边界

- 本地 `raw-exe/DNF.exe` SHA-256 为 `93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a`。同版 [PackSet 记录](../pvf-script/container.md)覆盖 `89A7C7 → B352B0` 打开归档和 `B32990` 校验目录或正文。此次静态复核 `42368A` 按通知编号索引 `438438`，编号 1 的表项 `43843C` 指向 `4236D7`。`423890..4238CE` 向 `10873C0/10873C8` 写入[大区与频道](age-type.md)。REA 的函数范围未包括跳转表后的分支，表项和分支字节另用 PE 读取和 Capstone 核对。
- REA 记录依次为 `ev_bcd7f01be32183e4513694c84eae65b25b1ac644e3f07e19cd9a8f1bcef1f400`、`ev_23ada179ef419f10d84aa62c5ca4299996f6a975b857e8d5c3661520f26bd099`、`ev_0a296cd12222acd3a75eae0e6bb726f04dd6a9a1f9697b8a6c3252fd0a4aadce`。
- 本地参考服 [Handle_LOGIN](../../references/Citris60-Server/src/Citris60.Server/Handlers/Core/AccountHandlers.cs) 所在文件 SHA-256 为 `1e031a98e4305d1bdc4cfdb47e1715e7a599d0f67e078e553936b71ffa70358a`。该处理器读取账号密码后执行 Login、Relay.Admit 和 BuildLoginOk。上述材料没有证明原服使用此挑战协议，也没有排除其他入口存在校验。未运行原版联机。
- 本次基准文件 `dnf-client/Script.pvf` SHA-256 为 `5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230`。全量检查读取 140175 项，登记 24332 件装备，其中装扮 12513 件。此处的摘要只用于复核。
- 构建 `cargo build --locked -p dnf-client -p dnf-server --bins` 后，分别运行 `python -m unittest discover -s tests -p test_account_security.py -v` 和 `python tests/test_peer_services.py -v`。前者覆盖实际文件尾部差异、内存快照、登录与注册拒绝、重放和正确版本恢复。后者从实际通知读取五个频道的端点，核对中继和 UDP 双端口。测试使用临时库与回环套接字，未验证实际公网、跨网 NAT、目标 MySQL 或生产证书。
- [部署网络测试](../../tests/test_public_network.py)用两个不同的回环 IP 和实际端口转发检查注册、登录、目录、换线、五个中继、UDP 原端口及交叉端口应答，并验证端口占用会使启动失败。未配置实际外网转发。
