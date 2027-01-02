#!/usr/bin/env python3
"""在 Ubuntu 上交互安装 DNF Classic 服务端，支持解压目录和单文件 pyz。"""
import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import hmac
import ipaddress
import json
import os
from pathlib import Path
import platform
import secrets
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import zipfile


APP = Path('/opt/dnf-classic')
ETC = Path('/etc/dnf-classic')
UNIT = Path('/etc/systemd/system/dnf-server.service')
SERVICE = UNIT.name
USER = 'dnf-classic'
DB = 'dnf_classic'
DB_USER = 'dnf_game'
CHANNELS = (1, 10, 51, 52, 53)
DATA = ('data/Script.pvf', 'data/Strings/etc.txt', 'data/Strings/quest.txt',
        'data/Strings/stackable.txt')


def parse_ports(text):
    """支持单一入口起点或分别指定入口、中继起点、双端口探测起点。"""
    try:
        parts = [int(n.strip()) for n in text.replace('，', ',').split(',')]
        if len(parts) == 1:
            parts += [parts[0] + 1, parts[0] + 1 + len(CHANNELS)]
        entry, relay, udp = parts
    except ValueError:
        raise ValueError('端口请输入一个整数或逗号分隔的三个整数') from None
    if min(parts) < 1 or max(entry, relay + len(CHANNELS)-1, udp + 2*len(CHANNELS)-1) > 65535:
        raise ValueError('展开后的端口必须全部在 1 到 65535 之间')
    if relay <= entry < relay + len(CHANNELS):
        raise ValueError('入口 TCP 和中继 TCP 端口重叠')
    return entry, relay, udp


def network(ip, ports, local=None):
    """按现有服务端网络配置格式生成各频道内外映射。"""
    try:
        addr = ipaddress.IPv4Address(ip)
    except ipaddress.AddressValueError:
        raise ValueError('IPv4 格式错误，请输入点分十进制地址') from None
    if addr.packed[0] == 0 or addr.packed[0] >= 224 or addr.is_loopback or addr.is_link_local:
        raise ValueError('请输入玩家可以连接的 IPv4 地址')
    outside = parse_ports(ports)
    inside = parse_ports(local) if local else outside
    if min(inside) < 1024:
        raise ValueError('服务使用普通账号，请将本机端口设为 1024 或以上，低位公网端口可用 NAT 映射')
    rows = []
    for i, number in enumerate(CHANNELS):
        rows.append(dict(id=number, relay=inside[1]+i, public_relay=outside[1]+i,
                         nat=[inside[2]+2*i, inside[2]+2*i+1],
                         public_nat=[outside[2]+2*i, outside[2]+2*i+1]))
    return dict(listen=f'0.0.0.0:{inside[0]}', public_ip=str(addr),
                public_port=outside[0], channels=rows)


def settings(args):
    """交互时允许修正误输，命令行给出的错误值直接报错。"""
    while True:
        ip = args.ip or input('玩家连接的公网 IPv4 > ').strip()
        ports = args.ports or input('公网入口端口，或 入口,中继起点,UDP起点 [18002] > ').strip() or '18002'
        local = args.local_ports
        if local is None and not args.ports:
            local = input('本机端口（格式同上，直接回车与公网相同）> ').strip()
        try:
            return network(ip, ports, local)
        except ValueError as error:
            if args.ip or args.ports or args.local_ports:
                raise
            print(f'输入无效，请重试。{error}')


def describe(config):
    """打印路由器和云安全组需要使用的两套端口。"""
    rows = config['channels']
    port = config.get('public_port') or config['listen'].rsplit(':', 1)[1]
    print(f"公网入口 {config['public_ip']}:{port} → {config['listen']}")
    for row in rows:
        print(f"频道 {row['id']:2}  TCP {row.get('public_relay') or row['relay']} → {row['relay']}  "
              f"UDP {row.get('public_nat') or row['nat']} → {row['nat']}")


def run(*argv, **kwargs):
    """直接传递参数，不把用户值拼成 shell 命令。"""
    return subprocess.run(argv, check=True, **kwargs)


def digest(path):
    """以分块方式读取大文件，兼容 Ubuntu 的 Python 3.10。"""
    result = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024*1024), b''):
            result.update(block)
    return result.digest()


def unpack(work):
    """单文件安装时解出内嵌包，运行前核验所有部署文件。"""
    source = Path(sys.argv[0]).resolve()
    root = Path(__file__).resolve().parent
    if zipfile.is_zipfile(source):
        root = work/'payload'
        with zipfile.ZipFile(source) as archive:
            archive.extractall(root)
    verified = set()
    for line in (root/'SHA256SUMS').read_text(encoding='utf8').splitlines():
        expected, name = line.split('  ', 1)
        if not (root/name).resolve().is_relative_to(root) or digest(root/name).hex() != expected:
            raise ValueError(f'安装文件校验失败 {name}')
        verified.add(name)
    required = {*DATA, 'dnf-server', SERVICE, 'tools/mysql_local.py',
                'tools/migrate_mysql.py', 'crates/server/mysql.sql'}
    if not required <= verified:
        raise ValueError(f'安装包缺少文件 {required - verified}')
    return root


def write(path, data, mode=0o600, gid=None):
    """在目标目录内以临时文件原子替换，私钥和口令不会短暂获得宽松的读权限。"""
    if path.is_symlink():
        raise ValueError(f'拒绝替换符号链接 {path}')
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        tmp = Path(out.name)
        try:
            out.write(data)
            out.flush()
            if gid is not None:
                os.chown(tmp, 0, gid)
            tmp.chmod(mode)
            out.close()
            tmp.replace(path)
        finally:
            tmp.unlink(missing_ok=True)


def json_data(value):
    """统一输出 UTF-8 JSON 配置。"""
    return (json.dumps(value, indent=2, ensure_ascii=False)+'\n').encode()


def credentials(directory, gid, admin):
    """调用项目建库工具，不改 root 登录方式，不接管未登记的同名库或数据库用户。"""
    import migrate_mysql
    import mysql_local
    path = directory/'server.json'
    if not path.exists():
        with mysql_local.connect(admin, database=None) as db, db.cursor() as cur:
            cur.execute('SELECT VERSION(), @@port, @@partial_revokes')
            version, port, partial = cur.fetchone()
            if not version.startswith('8.') or 'mariadb' in version.lower():
                raise ValueError('需要本机 Oracle MySQL 8')
            cur.execute('SELECT 1 FROM information_schema.schemata WHERE schema_name=%s', (DB,))
            if cur.fetchone():
                raise ValueError('已有 dnf_classic 库，请恢复原 server.json 后重试，不会覆盖存档')
            cur.execute('SELECT 1 FROM mysql.user WHERE User=%s', (DB_USER,))
            if cur.fetchone():
                raise ValueError('已有 dnf_game 账号，未修改其口令或授权')
        password = secrets.token_urlsafe(32) + 'aA9!'
        cfg = dict(host='127.0.0.1', port=int(port), database=DB, user=DB_USER, password=password)
        migrate_mysql.create_database(admin, DB)
        with mysql_local.connect(admin, database=None) as db, db.cursor() as cur:
            cur.execute("CREATE USER 'dnf_game'@'127.0.0.1' IDENTIFIED BY %s", (password,))
            # 默认 MySQL 库级授权会解释下划线通配符。开启 partial_revokes 时按字面值处理。
            schema = DB if partial else DB.replace('_', r'\_')
            cur.execute(f"GRANT SELECT, INSERT, UPDATE, DELETE, CREATE TEMPORARY TABLES ON `{schema}`.* TO 'dnf_game'@'127.0.0.1'")
        write(path, json_data(cfg), 0o640, gid)
    else:
        print('沿用原 server.json，检查游戏账号连接及存档版本。')
    with mysql_local.connect(path) as db, db.cursor() as cur:
        cur.execute('SELECT version FROM schema_version')
        if list(cur.fetchall()) != [(3,)]:
            raise ValueError('数据库版本不匹配，未修改存档')
        cur.execute('SELECT account_id FROM accounts LIMIT 0')
        # 旧包仅授予增删改查。只给安装器管理的本机账号补齐当前库的临时表权限。
        cur.execute('SELECT DATABASE(), CURRENT_USER(), @@server_uuid')
        schema, user, server = cur.fetchone()
        if (schema, user) == (DB, f'{DB_USER}@127.0.0.1'):
            with mysql_local.connect(admin, database=None) as manager, manager.cursor() as grant:
                grant.execute('SELECT @@server_uuid, @@partial_revokes')
                target, partial = grant.fetchone()
                if target != server:
                    raise ValueError('管理连接与游戏库不在同一 MySQL 实例')
                name = DB if partial else DB.replace('_', r'\_')
                grant.execute(f"GRANT CREATE TEMPORARY TABLES ON `{name}`.* TO 'dnf_game'@'127.0.0.1'")
    migrate_mysql.ensure_dungeon_schema(admin, path)
    # 与 mysql_local.py check 一致，旧角色库须先放宽十六槽限制才能写入协议允许的后四个槽位。
    migrate_mysql.expand_character_slots(admin, path)


def reset_database(directory, admin, *, before_drop=None):
    """只重建已登记的本机游戏库。核对双方身份后再停服，删除和建库使用同一连接。"""
    import migrate_mysql
    import mysql_local
    import pymysql
    path = directory/'server.json'
    if path.is_symlink() or not path.is_file():
        raise ValueError('重置需要原有的 server.json')
    cfg = json.loads(path.read_bytes())
    if (set(cfg) != {'host', 'port', 'database', 'user', 'password'}
            or (cfg['host'], cfg['database'], cfg['user']) != ('127.0.0.1', DB, DB_USER)):
        raise ValueError('只允许重置一键部署的本机 dnf_classic 游戏库')
    with mysql_local.connect(path) as game, game.cursor() as cur:
        cur.execute('SELECT @@server_uuid, @@port, DATABASE(), CURRENT_USER(), version FROM schema_version')
        rows = cur.fetchall()
        if len(rows) != 1 or rows[0][1:] != (cfg['port'], DB, f'{DB_USER}@127.0.0.1', 3):
            raise ValueError('游戏账号、端口或存档版本与一键部署不符')
        server = rows[0][0]
        cur.execute('SELECT a.account_id, c.character_id FROM accounts a JOIN characters c USING(account_id) LIMIT 0')
        # 重置保留原授权。以游戏账号实测启动必需的临时表，连接关闭时自动清理。
        try:
            cur.execute('CREATE TEMPORARY TABLE dnf_reset_check(id BIGINT) ENGINE=InnoDB')
        except pymysql.MySQLError as error:
            raise ValueError(f'游戏账号无法创建临时表，未重置。旧版请先运行 --upgrade。{error}') from error
    with mysql_local.connect(admin, database=None) as db, db.cursor() as cur:
        cur.execute('SELECT @@server_uuid, @@port, VERSION()')
        instance, port, version = cur.fetchone()
        if (instance, port) != (server, cfg['port']) or not version.startswith('8.') or 'mariadb' in version.lower():
            raise ValueError('管理连接与游戏库所在的 MySQL 8 实例不匹配')
        db.select_db(DB)
        cur.execute('SELECT DATABASE(), version FROM schema_version')
        if cur.fetchall() != ((DB, 3),):
            raise ValueError('管理连接与游戏库版本不匹配')
        cur.execute('SET SESSION lock_wait_timeout=5')
        if before_drop is not None:
            before_drop()
        print('正在删除并重建 dnf_classic，不备份，旧账号和角色不可恢复。', flush=True)
        cur.execute('DROP DATABASE dnf_classic')
        migrate_mysql.initialize_database(db, DB)
    with mysql_local.connect(path) as game, game.cursor() as cur:
        cur.execute('SELECT @@server_uuid, DATABASE(), version, (SELECT COUNT(*) FROM accounts), '
                    '(SELECT COUNT(*) FROM characters) FROM schema_version')
        if cur.fetchall() != ((server, DB, 3, 0, 0),):
            raise ValueError('重置后游戏账号未能验证空库')
    print('游戏库已重建，原数据库账号和口令保持不变。', flush=True)


def certificates(directory, ip, *, dns_name=None, preserve=False):
    """首次创建专用 CA，后续更换 IP 或证书即将过期时只重签服务证书。"""
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization as ser
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    def key_bytes(key):
        """输出服务端要求的 PKCS#8 DER。"""
        return key.private_bytes(ser.Encoding.DER, ser.PrivateFormat.PKCS8, ser.NoEncryption())

    def name(value):
        """为证书设置可读的主体名称。"""
        return x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, value)])

    def builder(subject, issuer, key, end):
        """使用独立随机序号并允许少量时钟偏差。"""
        return (x509.CertificateBuilder().subject_name(subject).issuer_name(issuer)
                .serial_number(x509.random_serial_number()).public_key(key.public_key())
                .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), False)
                .not_valid_before(now-timedelta(minutes=5)).not_valid_after(end))

    def expires(cert):
        """兼容系统包中返回无时区时间的旧版本 cryptography。"""
        if hasattr(cert, 'not_valid_after_utc'):
            return cert.not_valid_after_utc
        return cert.not_valid_after.replace(tzinfo=timezone.utc)

    now = datetime.now(timezone.utc)
    names = ('ca.der', 'ca.key.der', 'server.der', 'server.key.der')
    saved = {n: (directory/n).read_bytes() for n in names if (directory/n).exists()}
    addr = ipaddress.IPv4Address(ip)
    identities = [x509.IPAddress(addr)]
    if dns_name:
        identities.append(x509.DNSName(dns_name))
    if preserve and not saved:
        raise ValueError('重置需要原有证书和私钥，未生成新证书')
    if saved:
        if len(saved) != len(names):
            raise ValueError('TLS 材料不完整，请恢复原证书和私钥，未覆盖现有文件')
        ca = x509.load_der_x509_certificate(saved['ca.der'])
        ca_key = ser.load_der_private_key(saved['ca.key.der'], password=None)
        leaf = x509.load_der_x509_certificate(saved['server.der'])
        key = ser.load_der_private_key(saved['server.key.der'], password=None)
        for cert, private in ((ca, ca_key), (leaf, key)):
            if cert.public_key().public_numbers() != private.public_key().public_numbers():
                raise ValueError('TLS 私钥与证书不匹配')
            ca.public_key().verify(cert.signature, cert.tbs_certificate_bytes, ec.ECDSA(cert.signature_hash_algorithm))
        if expires(ca) <= (now if preserve else now+timedelta(days=60)):
            raise ValueError('原 CA 即将到期，请先安排客户端发行配置更新')
        san = leaf.extensions.get_extension_for_class(x509.SubjectAlternativeName).value
        if all(identity in san for identity in identities) and expires(leaf) > (now if preserve else now+timedelta(days=30)):
            return saved
        if preserve:
            raise ValueError('原服务证书已过期或与公网 IP 不匹配，请先更新证书')
    else:
        ca_key = ec.generate_private_key(ec.SECP256R1())
        key = ec.generate_private_key(ec.SECP256R1())
        title = name('DNF Classic private CA')
        ca = (builder(title, title, ca_key, now+timedelta(days=3650))
              .add_extension(x509.BasicConstraints(ca=True, path_length=0), True)
              .add_extension(x509.KeyUsage(False, False, False, False, False, True, True, False, False), True)
              .sign(ca_key, hashes.SHA256()))
    leaf = (builder(name(ip), ca.subject, key, min(expires(ca), now+timedelta(days=365)))
            .add_extension(x509.BasicConstraints(ca=False, path_length=None), True)
            .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), False)
            .add_extension(x509.SubjectAlternativeName(identities), False)
            .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), False)
            .sign(ca_key, hashes.SHA256()))
    return {'ca.der': ca.public_bytes(ser.Encoding.DER), 'ca.key.der': key_bytes(ca_key),
            'server.der': leaf.public_bytes(ser.Encoding.DER), 'server.key.der': key_bytes(key)}


def dependencies():
    """只安装缺失的系统包，拒绝让 apt 删除已有软件或替换 MariaDB。"""
    missing = []
    for package in ('mysql-server', 'python3-pymysql', 'python3-cryptography'):
        result = subprocess.run(['dpkg-query', '-W', '-f=${db:Status-Status}', package],
                                capture_output=True, text=True)
        if result.stdout != 'installed':
            if package == 'mysql-server' and shutil.which('mysqld'):
                # 已有自管服务由后续版本及连接检查识别，不让 apt 接管数据库目录。
                continue
            missing.append(package)
    if missing:
        env = dict(os.environ, DEBIAN_FRONTEND='noninteractive')
        run('apt-get', 'update', env=env)
        run('apt-get', 'install', '-y', '--no-remove', '--no-install-recommends', *missing, env=env)
    run('systemctl', 'enable', '--now', 'mysql.service')


def layout():
    """使用独立无登录账号，程序和配置由 root 管理，只有日志目录允许服务写入。"""
    import pwd
    try:
        user = pwd.getpwnam(USER)
    except KeyError:
        run('useradd', '--system', '--user-group', '--home-dir', APP, '--no-create-home',
            '--shell', '/usr/sbin/nologin', USER)
        user = pwd.getpwnam(USER)
    if user.pw_uid == 0 or user.pw_shell not in ('/usr/sbin/nologin', '/sbin/nologin', '/bin/false'):
        raise ValueError('dnf-classic 必须是无登录权限的专用服务账号')
    import grp
    gid = grp.getgrnam(USER).gr_gid
    if gid == 0 or user.pw_gid != gid:
        raise ValueError('服务账号的主组必须为独立的 dnf-classic 组')
    for path in (APP, APP/'data', APP/'data/Strings', APP/'client', ETC):
        if path.is_symlink():
            raise ValueError(f'安装路径不允许符号链接 {path}')
        path.mkdir(exist_ok=True)
        if path.stat().st_uid or path.stat().st_mode & 0o022:
            raise ValueError(f'安装目录必须属于 root 且其他用户不可写 {path}')
        if path == ETC:
            os.chown(path, 0, gid)
            path.chmod(0o750)
        else:
            path.chmod(0o755)
    return gid


def probe(config, ca_bytes, pvf_hash):
    """在本机直连内网端口，按公网 IP 校验证书和 PVF 挑战，不注册测试账号。"""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.load_verify_locations(cadata=ca_bytes)
    ctx.set_alpn_protocols(['dnf-channel/2'])
    endpoint = ('127.0.0.1', int(config['listen'].split(':')[1]))
    with socket.create_connection(endpoint, timeout=4) as sock:
        with ctx.wrap_socket(sock, server_hostname=config['public_ip']) as tls:
            if tls.selected_alpn_protocol() != 'dnf-channel/2':
                raise ValueError('频道协议版本不匹配')
            with tls.makefile('rb') as reader:
                nonce = reader.read(32)
                if len(nonce) != 32:
                    raise ValueError('频道未发出完整的 PVF 挑战')
                tls.sendall(hmac.digest(pvf_hash, nonce, 'sha256'))
                if reader.read(1) != b'\x01' or len(reader.read(32)) != 32:
                    raise ValueError('部署后 PVF 校验失败')


def healthy(config, ca, pvf_hash):
    """等待 systemd 启动完成，同时核对本机 TLS 和脚本版本。"""
    deadline = time.monotonic() + 45
    while True:
        try:
            probe(config, ca, pvf_hash)
            run('systemctl', 'is-active', '--quiet', SERVICE)
            return
        except (ConnectionRefusedError, TimeoutError):
            if time.monotonic() >= deadline:
                raise RuntimeError('等待游戏服务监听超时') from None
            time.sleep(1)


def client_profile(config, ca):
    """只向发行包提供外部入口与公开信任根，不导出服务私钥、数据库或内部映射。"""
    ip = ipaddress.IPv4Address(config['public_ip'])
    port = config.get('public_port') or int(config['listen'].rsplit(':', 1)[1])
    if not 1 <= port <= 65535 or ip.is_unspecified:
        raise ValueError('客户端入口无效')
    return (json.dumps(dict(address=f'{ip}:{port}', ca_der=list(ca)), separators=(',', ':'))+'\n').encode()


def export_client():
    """从现有一键部署读取公开配置，无需重装数据库、重签证书或重启服务。"""
    config = json.loads((ETC/'network.json').read_bytes())
    ca = (ETC/'ca.der').read_bytes()
    destination = APP/'client'
    if destination.is_symlink() or APP.is_symlink():
        raise ValueError('发行目录不能是符号链接')
    destination.mkdir(exist_ok=True, mode=0o755)
    write(destination/'connection.json', client_profile(config, ca), 0o644)
    print('已生成 /opt/dnf-classic/client/connection.json，请随新版客户端打包到 dnf-client/native/。')


def activate(root, work, config, tls, gid, *, reset_admin=None):
    """先部署文件，显式重置时保留原网络和证书，停服后只重建游戏库。"""
    changes = []
    was_active = subprocess.run(['systemctl', 'is-active', '--quiet', SERVICE]).returncode == 0
    files = [(APP/name, root/name, 0o644, 0) for name in DATA]
    files += [(APP/'dnf-server', root/'dnf-server', 0o755, 0),
              (UNIT, root/SERVICE, 0o644, 0)]
    if reset_admin is None:
        files.append((ETC/'network.json', json_data(config), 0o640, gid))
        for name, data in tls.items():
            private = name == 'ca.key.der'
            files.append((ETC/name, data, 0o600 if private else 0o640, 0 if private else gid))
    files.append((APP/'client/connection.json', client_profile(config, tls['ca.der']), 0o644, 0))
    pvf_hash = digest(root/'data/Script.pvf')
    restarted = False
    stopped_for_reset = False

    def stop_for_reset():
        """必须等 systemd 停服成功才能删库，失败时不再自动拉起旧程序。"""
        nonlocal stopped_for_reset
        run('systemctl', 'stop', SERVICE)
        stopped_for_reset = True

    try:
        for path, value, mode, group in files:
            if path.is_symlink():
                raise ValueError(f'拒绝覆盖符号链接 {path}')
            data = value.read_bytes() if isinstance(value, Path) else value
            backup = None
            if path.exists():
                st = path.stat()
                if st.st_uid != 0:
                    raise ValueError(f'现有文件不归 root 所有 {path}')
                if (digest(path) == hashlib.sha256(data).digest() and
                        st.st_mode & 0o777 == mode and st.st_gid == group):
                    continue
                copy = work/f'backup-{len(changes)}'
                shutil.copyfile(path, copy)
                backup = (copy, st.st_mode & 0o777, st.st_gid)
            write(path, data, mode, group)
            changes.append((path, backup))
        run('systemctl', 'daemon-reload')
        if reset_admin is not None:
            reset_database(ETC, reset_admin, before_drop=stop_for_reset)
        if changes or not was_active or stopped_for_reset:
            restarted = True
            run('systemctl', 'restart', SERVICE)
        healthy(config, tls['ca.der'], pvf_hash)
        run('systemctl', 'enable', SERVICE)
    except BaseException:
        if restarted:
            subprocess.run(['systemctl', 'stop', SERVICE])
        if stopped_for_reset:
            # DROP DATABASE 不能回滚，不能把旧程序自动接到未验证的新库上。
            print('已进入无备份重置流程，服务保持停止。请检查 dnf_classic 和服务日志，'
                  '不要重复执行重置命令。', file=sys.stderr)
            raise
        for path, backup in reversed(changes):
            if backup:
                old, mode, group = backup
                write(path, old.read_bytes(), mode, group)
            else:
                path.unlink(missing_ok=True)
        subprocess.run(['systemctl', 'daemon-reload'])
        if was_active and restarted:
            run('systemctl', 'start', SERVICE)
        raise


def firewall(config):
    """只在显式要求且 UFW 已启用时放行本机游戏端口，不改 SSH、数据库或现有规则。"""
    status = run('ufw', 'status', capture_output=True, text=True, env=dict(os.environ, LC_ALL='C'))
    if not status.stdout.startswith('Status: active'):
        print('UFW 未启用，未修改防火墙。')
        return
    rows = config['channels']
    for protocol, ports in [('tcp', config['listen'].split(':')[1]),
                            ('tcp', f"{rows[0]['relay']}:{rows[-1]['relay']}"),
                            ('udp', f"{rows[0]['nat'][0]}:{rows[-1]['nat'][1]}")]:
        run('ufw', 'allow', 'proto', protocol, 'from', '0.0.0.0/0', 'to', 'any', 'port', ports)


def deploy(args, config):
    """先检查环境和文件，再安装依赖、创建空库与证书并启动服务。"""
    if sys.version_info < (3, 10):
        raise ValueError('需要 Ubuntu 22.04 或更新环境的 Python 3.10+')
    if platform.system() != 'Linux' or platform.machine() != 'x86_64' or not Path('/run/systemd/system').is_dir():
        raise ValueError('需要使用 systemd 的 Ubuntu x86-64 主机')
    if platform.freedesktop_os_release().get('ID') != 'ubuntu':
        raise ValueError('此安装脚本仅供 Ubuntu 使用')
    if os.geteuid() != 0 or Path(sys.executable).resolve() != Path('/usr/bin/python3').resolve():
        raise ValueError('请用 sudo /usr/bin/python3 运行安装器')
    import fcntl
    os.environ['PATH'] = '/usr/sbin:/usr/bin:/sbin:/bin'
    Path('/opt').mkdir(exist_ok=True, mode=0o755)
    with open('/run/dnf-classic-install.lock', 'a') as lock, tempfile.TemporaryDirectory(dir='/opt') as folder:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        work = Path(folder)
        root = unpack(work)
        sys.path.insert(0, str(root/'tools'))
        if args.reset_mysql or args.upgrade:
            if not UNIT.is_file() or UNIT.is_symlink() or ETC.is_symlink():
                raise ValueError('沿用配置仅适用于已使用一键安装器部署的服务')
            for name in ('network.json', 'server.json', 'ca.der', 'ca.key.der', 'server.der', 'server.key.der'):
                path = ETC/name
                if not path.is_file() or path.is_symlink() or path.stat().st_uid or path.stat().st_mode & 0o022:
                    raise ValueError(f'原配置或证书缺失、属主或权限不符 {path}')
            if json.loads((ETC/'network.json').read_bytes()) != config:
                raise ValueError('原网络配置已变化，请重新核对')
        exe = work/'dnf-server'
        shutil.copyfile(root/'dnf-server', exe)
        exe.chmod(0o700)
        check = work/'network.json'
        check.write_bytes(json_data(config))
        run(exe, '--network', check, '--check-network')
        run(exe, '--verify-pvf', '--pvf', root/'data/Script.pvf')
        if args.ufw and not shutil.which('ufw'):
            raise ValueError('未安装 UFW，请去掉 --ufw 后使用现有防火墙管理端口')
        if UNIT.exists() and UNIT.read_bytes() != (root/SERVICE).read_bytes():
            raise ValueError(f'现有 {UNIT} 与包内单元不同，保留自定义服务配置')
        print('准备系统依赖和 MySQL 服务。', flush=True)
        dependencies()
        os.umask(0o077)
        gid = layout()
        print('检查并准备 TLS 证书。', flush=True)
        tls = certificates(ETC, config['public_ip'], preserve=args.reset_mysql)
        admin = args.mysql_admin
        if admin:
            settings = json.loads(admin.read_text(encoding='utf8'))
            if settings.get('host') != '127.0.0.1':
                raise ValueError('自动建库只允许本机管理配置，host 需为 127.0.0.1')
        else:
            admin = work/'admin.json'
            admin.write_bytes(json_data(dict(host='127.0.0.1', user='root',
                                             unix_socket='/run/mysqld/mysqld.sock')))
        if not args.reset_mysql:
            print('检查并准备游戏数据库。', flush=True)
            credentials(ETC, gid, admin)
        print('安装并检查 systemd 服务。', flush=True)
        activate(root, work, config, tls, gid, reset_admin=admin if args.reset_mysql else None)
        if args.ufw:
            firewall(config)
    print('本机 TLS 和 PVF 校验通过。服主将 /opt/dnf-classic/client/connection.json 打入新版客户端的 dnf-client/native/ 目录。')
    print('CA SHA-256', hashlib.sha256(tls['ca.der']).hexdigest())
    print('日志 /var/log/dnf-classic/server.log')
    print('请按上方端口核对云安全组和实际 NAT 转发，外网可达性需从其他网络验证。')


def main():
    """默认交互安装，支持纯预览和自动化传参。"""
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--ip', help='玩家连接的 IPv4')
    parser.add_argument('--ports', help='外部入口，或 入口,中继起点,UDP起点')
    parser.add_argument('--local-ports', help='本机端口，省略时与外部相同')
    parser.add_argument('--mysql-admin', type=Path, help='已有本机 MySQL 管理账号 JSON 文件')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--upgrade', action='store_true', help='沿用原网络和数据库配置升级，保留存档')
    mode.add_argument('--reset-mysql', action='store_true',
                        help='部署新版并永久清空 dnf_classic，不备份，沿用原端口、证书及数据库账号')
    parser.add_argument('--ufw', action='store_true', help='向已启用的 UFW 添加本次游戏端口')
    parser.add_argument('--plan', action='store_true', help='只预览 IP 和端口，不安装')
    parser.add_argument('--export-client', action='store_true', help='只为已部署的服务导出客户端发行配置')
    args = parser.parse_args()
    if args.export_client:
        if any((args.ip, args.ports, args.local_ports, args.mysql_admin, args.ufw, args.plan, args.reset_mysql, args.upgrade)):
            parser.error('--export-client 不能和部署选项一起使用')
        export_client()
        return
    if args.reset_mysql or args.upgrade:
        if any(value is not None for value in (args.ip, args.ports, args.local_ports)) or args.ufw:
            parser.error('沿用原网络配置时不能同时指定地址、端口或 --ufw')
        config = json.loads((ETC/'network.json').read_bytes())
        if args.reset_mysql:
            print('重置将永久删除 dnf_classic 中的全部账号、角色和其他游戏数据，不备份。'
                  + ('本次只预览，不执行重置。' if args.plan else ''), flush=True)
    else:
        config = settings(args)
    describe(config)
    if not args.plan:
        deploy(args, config)


if __name__ == '__main__':
    try:
        main()
    except KeyboardInterrupt:
        sys.exit('安装已中止。')
    except Exception as exc:
        sys.exit(f'安装失败，{exc}。请检查 MySQL 权限、/var/log/dnf-classic/server.log 和 journalctl -u dnf-server。')
