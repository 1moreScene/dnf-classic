# Ubuntu 部署 DNF Classic 服务端

## 保留存档升级与 GM 授权

已有一键部署可执行以下命令。它沿用原端口和数据库配置，更新程序时会重启服务。先确认管理账号归属，尤其要检查旧库中已设置 GM 标志的账号。所有标志为 1 的账号都能执行服务端 GM 指令。

```bash
sudo mysql dnf_classic -e "SELECT account_id,account_name,gm_enabled FROM accounts WHERE gm_enabled=1 OR BINARY account_name='admin';"
sudo /usr/bin/python3 -I dnf-server-linux-x86_64.pyz --upgrade
```

确认账号存在且属于服主后执行以下语句。把 1 改成 0 即可撤权。没有匹配行时不会创建账号。旧版客户端不能发送 GM 指令，需同时更新管理者使用的客户端。

```bash
sudo mysql dnf_classic -e "UPDATE accounts SET gm_enabled=1 WHERE BINARY account_name='admin'; SELECT account_id,account_name,gm_enabled FROM accounts WHERE BINARY account_name='admin';"
```

授权和撤权在下一条命令生效。该标志也影响异界入场等已有规则。详见[聊天框 GM 命令使用手册](../../docs/gm-commands-guide.md)。

## 一键部署

适用于使用 systemd 和系统 Python 3.10 以上版本的 Ubuntu x86-64。将单文件安装器 `dnf-server-linux-x86_64.pyz` 上传到 SSH 登录用户的主目录 `~/`，例如 `/home/ubuntu/`。也可上传到其他目录，在文件所在目录执行以下命令。无需上传源代码或另装 Rust。

```bash
sudo /usr/bin/python3 -I dnf-server-linux-x86_64.pyz
```

如果使用的是完整 tar.gz 压缩包，解压后进入 `dnf-classic` 目录，改用 `sudo /usr/bin/python3 -I install.py`。单独复制源码中的 install.py 不含程序和资源。

1. 输入玩家可以访问的公网 IPv4。服务端绑定本机 `0.0.0.0`，证书按输入的公网 IP 签发。
2. 输入公网入口端口。只输入 `18002` 时，脚本分配入口 TCP 18002、中继 TCP 18003–18007、探测 UDP 18008–18017。也可输入 `18002,19000,20000`，分别指定入口、连续 5 个中继端口的起点和连续 10 个探测端口的起点。
3. 输入本机端口。内外端口相同时直接回车。异端口映射可在上一步输入 `28002`，此处输入 `18002`。低于 1024 的公网入口需映射到普通用户可绑定的本机高端口。

仅预览端口分配时使用 `--plan`，不需要 sudo。以下文档 IP 请替换成实际值。

```bash
/usr/bin/python3 -I dnf-server-linux-x86_64.pyz --plan --ip 203.0.113.10 --ports 28002 --local-ports 18002
```

去掉 `--plan` 并用 sudo 执行即为无人值守安装。可选参数 `--ufw` 仅向已启用的 UFW 添加本机游戏端口，不会启用防火墙、删除原规则或放行数据库。云安全组和路由器上的实际公网转发需按输出的端口表配置。更改端口后请核对旧放行规则。

### 部署新版并清空游戏库

**以下命令会停服，永久删除 `dnf_classic` 中的全部账号、角色、公会和交易记录，不生成数据库备份。** 只在已有一键部署、明确要清空全部游戏存档时执行一次。普通安装和后续升级请省略 `--reset-mysql`。

```bash
sudo /usr/bin/python3 -I dnf-server-linux-x86_64.pyz --reset-mysql
```

需要预览原端口时，可在命令末尾加 `--plan`。预览只读取原网络配置，不连接 MySQL。重置沿用 `/etc/dnf-classic/` 中的网络映射、证书、私钥和数据库配置，无需输入公网 IP 或端口，不能同时传入 `--ip`、`--ports`、`--local-ports`、`--ufw` 或 `--export-client`。使用单独的本机管理账号时可照常指定 `--mysql-admin`。

安装器先检查包、网络、PVF、证书、游戏库版本、临时表权限和 MySQL 实例身份。旧版游戏账号缺少临时表权限时，检查会在停服前中止，请先用 `--upgrade` 保留存档升级。

停服成功后在同一管理连接上删除并新建 `dnf_classic`，按当前建表脚本创建表、触发器和版本记录。其他数据库、MySQL 账号、口令与授权保持原样。确认原游戏账号可以读取空库后，启动新版服务并检查 TLS 和 PVF。若停服后重建或启动失败，请先查库和服务日志，勿重复执行重置命令。重置无法通过回退程序恢复存档。

客户端须使用配套版本和相同的 `Script.pvf`。沿用原地址和 CA 时可继续使用原 `connection.json`。

### 普通安装自动执行的操作

- 校验随包文件、网络配置和完整 PVF。通过 apt 安装缺少的 MySQL Server、python3-pymysql 和 python3-cryptography，启用本机 mysql.service。首次安装需要能访问已配置的 Ubuntu 软件源。
- 默认通过本机 `/run/mysqld/mysqld.sock` 使用系统 root 的 MySQL 套接字认证。已有 MySQL 8 且使用其他管理认证时，可添加 `--mysql-admin /root/mysql-admin.json`。文件权限设为 0600，填写 `host` 为 `127.0.0.1`、`port`、`user` 和 `password`。脚本不修改原 MySQL root 密码，不自动切换数据库产品。
- 调用项目建库工具创建 `dnf_classic`，生成随机数据库密码，向 `dnf_game@127.0.0.1` 授予目标库的读写权限。游戏连接配置位于 `/etc/dnf-classic/server.json`。重复执行会校验并复用现有配置。若同名库或用户存在且缺少配置则停止，不删除任何存档。建库时若 MySQL 中途出错，先检查其现有对象，脚本不会销毁已执行的 DDL。
- 签发专用 CA 和包含公网 IP 的服务证书。CA 有效期 3650 天，服务证书最长 365 天。请在服务证书到期前 30 天内重新运行安装器续签，或在公网 IP 变化时重新执行。可复用的 CA 不变。备份 `/etc/dnf-classic/` 和数据库，特别是仅 root 可读的 `ca.key.der`。私钥缺失时脚本会停止。
- 安装服务并设置开机自启。程序、资源或网络配置变化时会重启服务，请在维护时段操作。成功前通过回环端口按公网 IP 校验证书，检查实际 TLS 频道和 PVF 握手。日志位于 `/var/log/dnf-classic/server.log`。

### 服主打包客户端

1. 新版安装器自动生成 `/opt/dnf-classic/client/connection.json`。如果已经用旧版一键部署，在新版安装器所在目录执行下方命令即可导出配置，无需重启服务或重装数据库。

   ```bash
   sudo /usr/bin/python3 -I dnf-server-linux-x86_64.pyz --export-client
   ```

2. 服主只取这个文件，放到新版 `dnf-client.exe` 旁的资源目录 `dnf-client/native/connection.json`，再通过可信渠道分发完整客户端。配置包含公网入口和公开的 CA 证书，仅供游戏验证服务器身份。不要分发私钥、`/etc/dnf-classic/` 或服务端包。
3. 玩家直接双击 `dnf-client.exe`，无需导入证书、设置环境变量或运行启动脚本。客户端不会修改系统证书库。旧版客户端需要更新程序才能识别随包配置。

更换公网 IP、入口端口或 CA 后，请随客户端更新 `connection.json`。同一 CA 下续签相同地址的服务证书时无需更新客户端。

## 手动部署

使用一键部署后无需重复下列安装步骤。运行维护可直接查看第 5、6 节。

本包面向 Ubuntu x86-64，使用外置资源和 MySQL 8。先用 `uname -m` 确认架构为 `x86_64`。不要把服务端包、数据库配置或私钥发给玩家。以下步骤适用于首次安装，升级前应先停服、备份数据库并保留旧程序、资源和配置。

## 1. 核对文件

在空目录解压，进入包内目录。后续安装命令均从此目录运行。

```bash
tar -xzf dnf-server-linux-x86_64.tar.gz
cd dnf-classic
sha256sum -c SHA256SUMS
./dnf-server --verify-pvf --pvf data/Script.pvf
./dnf-server --network network.example.json --check-network
```

从源码在 Ubuntu 本机构建时，使用项目的 Rust stable 工具链和 C 编译工具，运行 `cargo build --release --locked -p dnf-server`。将 `target/release/dnf-server`、`deploy/ubuntu/` 中的模板以及 `dnf-client/` 中的 `Script.pvf` 和 `Strings/{etc,quest,stackable}.txt` 按包内路径摆放。文件名区分大小写。若需生成相同的静态包，在已配置 musl 编译工具和 Rust 目标的工作区执行下列命令，输出路径必须尚不存在。

```bash
CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release --locked -p dnf-server --target x86_64-unknown-linux-musl
python3 tools/package_linux.py
```

## 2. 配置监听和端口映射

将一份样例复制为 `network.json`，把示例 `203.0.113.10` 换成玩家可以访问的公网 IPv4。不要把云厂商分配但网卡上不存在的公网 IP 填入 `listen`。

| 用途 | Ubuntu 监听 | 同端口样例的公网端口 | 异端口样例的公网端口 |
| --- | --- | --- | --- |
| 入口 TCP | 18002 | 18002 | 28002 |
| 中继 TCP | 18003–18007 | 18003–18007 | 28003–28007 |
| 探测 UDP | 18008–18017 | 18008–18017 | 28008–28017 |

- 公网直接绑定或内外同端口映射用 `network.example.json`。异端口映射用 `network.nat.example.json`。所有端口都是示例，可以改为实际分配值。
- `listen` 为本机 IPv4 和入口端口，`0.0.0.0` 表示所有本机 IPv4 网卡。`public_ip` 和 `public_port` 为外部入口。每个频道用 `id` 指定归属，`relay` 和 `nat` 为本机中继和两个 UDP 探测端口，`public_relay` 和 `public_nat` 为对应外部端口。未指定外部端口则使用对应的本机端口。
- 路由器或云网关需另行配置实际映射。例如异端口样例将 TCP 28002–28007 顺序转到主机 TCP 18002–18007，UDP 28008–28017 顺序转到 UDP 18008–18017。回包应从同一公网 IP 和相应的对外端口发出，两个 UDP 端口之间有交叉应答。纯 TCP 代理不能转发 UDP 探测。保留客户端来源地址，避免所有玩家共用代理的登录配额。
- 主机防火墙按本机端口放行，云安全组按其所在网络层实际看到的地址和端口放行。无需对玩家开放 MySQL。若运营商未分配可入站的公网地址，需要有入站能力的网关。内网玩家使用同一对外地址时还需网关支持 NAT 回环。

```bash
cp -n network.example.json network.json
# 修改 network.json 后核对输出的每个端口
./dnf-server --network network.json --check-network
```

此命令不访问数据库或实际监听。启动时若端口被占用，服务会报告协议和端口并退出。修改配置后需重启。

## 3. 准备数据库和证书

已有本项目 MySQL 库可跳过建库，只允许一个游戏进程管理同一份存档。全新部署先准备 MySQL 8 和有建库权限的独立管理配置，使用包内工具建空库。管理配置使用 PyMySQL 字段 `host`、`port`、`user`、`password`，放在服务用户无法读取的私有路径。示例使用本机回环地址。在 Python 3.11 或更新的虚拟环境运行。

```bash
python3 -m venv .venv
.venv/bin/python -m pip install PyMySQL cryptography
.venv/bin/python tools/migrate_mysql.py --admin "$HOME/mysql-admin.json" --database dnf_classic --empty
```

已有版本 3 的 MySQL 角色库升级前请停服并做好备份。安装器会按缺项补建师徒表，手动维护的实例可执行安装包内的 `crates/server/mentor_upgrade.sql`。该脚本可重复执行，保留已登记的关系与亲密度。

不要直接把 `mysql.sql` 导入空库，工具还会安装触发器并写入版本号。为游戏单独创建数据库账号，仅授予目标库的 SELECT、INSERT、UPDATE、DELETE、CREATE TEMPORARY TABLES。将连接信息写入私有的 `server.json`，将下例密码换成实际值。非回环连接还需设置 `ca` 为服务用户可读的数据库 CA 文件绝对路径，主机名须与证书匹配。

```json
{"host":"127.0.0.1","port":3306,"database":"dnf_classic","user":"dnf_game","password":"替换成实际密码"}
```

准备频道用的 `server.der` 和 `server.key.der`，分别为 X.509 DER 证书及匹配的 PKCS#8 DER 私钥。证书 SAN 要覆盖玩家使用的域名或 IP。当前服务端发送一张证书，客户端显式信任对应的自签名证书或直接签发它的根证书。频道证书与 MySQL 证书分别配置。

## 4. 安装 systemd 服务

以下假设当前目录已备好前述配置和证书，并且使用全新安装路径。服务只需要读取文件，使用独立账号运行。

```bash
sudo useradd --system --user-group --home-dir /opt/dnf-classic --no-create-home --shell /usr/sbin/nologin dnf-classic
sudo install -d -m 0755 /opt/dnf-classic/data/Strings
sudo install -m 0755 dnf-server /opt/dnf-classic/dnf-server
sudo install -m 0644 data/Script.pvf /opt/dnf-classic/data/
sudo install -m 0644 data/Strings/*.txt /opt/dnf-classic/data/Strings/
sudo install -d -o root -g dnf-classic -m 0750 /etc/dnf-classic
sudo install -o root -g dnf-classic -m 0640 network.json server.json server.der server.key.der /etc/dnf-classic/
sudo install -m 0644 dnf-server.service /etc/systemd/system/dnf-server.service
sudo systemd-analyze verify /etc/systemd/system/dnf-server.service
sudo systemctl daemon-reload
sudo systemctl enable --now dnf-server.service
sudo systemctl status dnf-server.service
sudo journalctl -u dnf-server.service -n 80 --no-pager
sudo ss -lntup | grep dnf-server
```

服务启动前会检查端口配置和全部 PVF 条目。日志中出现 `listening` 后，核对该进程有 6 个 TCP 和 10 个 UDP 监听端口。若有部署失败，先按日志检查网卡、端口、资源大小写、证书读权限和数据库版本。配置保存在 `/etc/dnf-classic`，服务不可访问用户主目录。修改服务单元后执行 `sudo systemctl daemon-reload`，计划停服时使用 `sudo systemctl stop dnf-server`。

## 5. 服务端日志

本包的 systemd 服务将日志追加到 **`/var/log/dnf-classic/server.log`**。systemd 通过 `LogsDirectory=dnf-classic` 创建可写目录，服务以 `dnf-classic` 用户运行。新日志文件权限为 0600。日志含来源 IP，按运维需要限制访问。

```bash
sudo tail -n 100 -F /var/log/dnf-classic/server.log
sudo journalctl -u dnf-server.service -n 100 --no-pager
```

每条记录独占一行 JSON，包含 UTC 时间、进程号、级别和消息。记录启动、网络配置检查、PVF 全检、监听就绪、握手拒绝、注册登录结果、连接关闭和业务错误。不保存认证请求正文、口令或票据。服务重启时追加。单个文件达到 10 MiB 后从下一条记录开始轮转，`server.log.1` 最新，最多保留到 `server.log.5`。不要再为这组文件配置第二套轮转。

如果文件没有创建，先查 journal 中的目录权限和服务启动错误。手动启动时可设置 `DNF_SERVER_LOG_DIR`，每个实例使用独立目录。未设置时普通命令行版本使用工作目录下的 `runtime/logs/server.log`，独立检查命令默认只输出到终端。

## 6. 玩家连接与外网验收

使用上方[服主打包客户端](#服主打包客户端)步骤准备的完整客户端，双击 `dnf-client.exe`。确认两端使用相同的完整 `Script.pvf`。手动部署时可将直接签发服务证书的公开根证书以 DER 格式放到 `/etc/dnf-classic/ca.der` 后运行上述导出命令。使用自签名服务证书时将其公开证书用作信任根。

从两个不同的外部网络测试注册、登录、选角、换线、组队进图和决斗场。确认 UDP 能直连，并在测试网络限制直连时检查 TCP 中继回退。重启后再次核对端口和客户端登录。仅测试服务器本机或入口 TCP 无法验证外部映射。资源版本校验无法证明玩家的运行时未被修改。
