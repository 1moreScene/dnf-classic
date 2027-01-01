"""在本机初始化和启动项目专用的 MySQL 8 实例。只使用回环地址和项目目录。"""
import argparse
from ipaddress import ip_address
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import time


ROOT = Path(__file__).resolve().parents[1]
HOME = ROOT / "runtime/mysql"
ADMIN = HOME / "admin.json"
CONFIG = HOME / "server.json"
PORT = 3308


def connect(path=ADMIN, **options):
    """与游戏服务端共用回环地址例外，跨主机连接时强制校验证书和主机名。"""
    import pymysql
    config = json.loads(path.read_text(encoding="utf-8")) | options
    try:
        local = ip_address(config.get("host", "")).is_loopback
    except ValueError:
        local = False
    ca = config.pop("ca", None) or config.get("ssl_ca")
    if not local or ca:
        legacy = config.pop("ssl", None) or {}
        ca = ca or legacy.get("ca")
        if config.get("ssl_disabled") or not ca:
            raise ValueError("跨主机连接必须指定 MySQL ca 或 ssl_ca 并启用 TLS")
        if legacy:
            # PyMySQL 的单独 ssl_* 参数会替换整个 ssl 字典，不能丢掉已有的证书目录和密码套件限制。
            config.pop("ssl_ca", None)
            config.pop("ssl_verify_cert", None)
            config.pop("ssl_verify_identity", None)
            for option, name in (("ssl_cert", "cert"), ("ssl_key", "key"), ("ssl_key_password", "password")):
                if option in config:
                    legacy[name] = config.pop(option)
            config["ssl"] = legacy | dict(ca=ca, check_hostname=True, verify_mode=True)
        else:
            config.update(ssl_ca=ca, ssl_verify_cert=True, ssl_verify_identity=True)
    return pymysql.connect(**config, charset="utf8mb4", connect_timeout=3)


def restrict_access(path, *, directory=False):
    """仅设置新建文件或目录的权限，不改动已有存档。"""
    if os.name == "nt":
        sid = subprocess.check_output(["whoami", "/user", "/fo", "csv", "/nh"]).decode(
            "oem").strip().split(",")[-1].strip('"')
        rights = "(OI)(CI)F" if directory else "F"
        subprocess.run(["icacls", str(path), "/inheritance:r", "/grant:r",
                        f"*{sid}:{rights}", f"*S-1-5-18:{rights}"], check=True)
    else:
        path.chmod(0o700 if directory else 0o600)


def write_config(path, **config):
    """创建独占配置，避免覆盖既有实例的凭据。"""
    with path.open("x", encoding="utf-8") as f:
        json.dump(dict(host="127.0.0.1", port=PORT, **config), f, indent=2)
    if os.name != "nt":
        path.chmod(0o600)


def running():
    """检查指定实例的身份，端口被其他程序占用时拒绝启动。"""
    with socket.socket() as sock:
        if sock.connect_ex(("127.0.0.1", PORT)):
            return False
    with connect() as db, db.cursor() as cur:
        cur.execute("SELECT @@datadir")
        if not Path(cur.fetchone()[0]).samefile(HOME / "data"):
            raise RuntimeError("3308 不是本项目的实例")
    return True


def start():
    """首启前生成随机管理口令，通过 init-file 在开始接受连接前设置。"""
    if running():
        return
    exe = shutil.which("mysqld")
    if not exe:
        raise RuntimeError("请把 MySQL 8 的 bin 目录加入 PATH")
    first = not HOME.exists()
    if first:
        HOME.mkdir(mode=0o700, parents=True)
        restrict_access(HOME, directory=True)
        write_config(ADMIN, user="dnf_admin", password=secrets.token_hex(32))
        write_config(CONFIG, user="dnf_game", password=secrets.token_hex(32), database="dnf_classic")
    if not ADMIN.exists() or not CONFIG.exists():
        raise RuntimeError("实例配置不完整，拒绝覆盖")
    data = HOME / "data"
    init = HOME / "initialize.sql"
    args = [exe, "--no-defaults", f"--datadir={data}", f"--port={PORT}",
            "--bind-address=127.0.0.1", "--mysqlx=OFF", "--skip-name-resolve",
            "--secure-file-priv=NULL", "--local-infile=OFF", "--character-set-server=utf8mb4",
            "--collation-server=utf8mb4_0900_bin", f"--log-error={HOME / 'mysql.log'}"]
    if os.name != "nt":
        args.append(f"--socket={HOME / 'mysql.sock'}")
    if first:
        root = json.loads(ADMIN.read_text())["password"]
        password = json.loads(CONFIG.read_text())["password"]
        init.write_text(
            f"ALTER USER 'root'@'localhost' IDENTIFIED BY '{root}';\n"
            f"CREATE USER IF NOT EXISTS 'dnf_admin'@'127.0.0.1' IDENTIFIED BY '{root}';\n"
            "GRANT ALL PRIVILEGES ON *.* TO 'dnf_admin'@'127.0.0.1' WITH GRANT OPTION;\n"
            f"CREATE USER IF NOT EXISTS 'dnf_game'@'127.0.0.1' IDENTIFIED BY '{password}';\n"
            "GRANT SELECT,INSERT,UPDATE,DELETE,CREATE TEMPORARY TABLES ON "
            "dnf_classic.* TO 'dnf_game'@'127.0.0.1';\n", encoding="ascii")
        subprocess.run([*args, "--initialize-insecure"], check=True, cwd=HOME)
    if init.exists():
        args.append(f"--init-file={init}")
    child = subprocess.Popen(args, cwd=HOME, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=os.name != "nt",
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    for _ in range(150):
        time.sleep(.2)
        if child.poll() is not None:
            break
        if running():
            with connect(CONFIG, database=None) as db:
                db.ping()
            init.unlink(missing_ok=True)
            return
    raise RuntimeError(f"启动失败，请检查 {HOME / 'mysql.log'}")


def main():
    """手动启动或关闭项目实例，不操作其他 MySQL 服务。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["start", "stop", "check"])
    args = parser.parse_args()
    if args.action == "check":
        if not ADMIN.is_file() or not CONFIG.is_file():
            raise RuntimeError("本机项目实例未配置")
        start()
        from migrate_mysql import ensure_dungeon_schema, expand_character_slots
        # 与安装器共用版本 3 升级入口，公会保留原编号和名称。普通 start 只启动数据库进程。
        ensure_dungeon_schema(ADMIN, CONFIG)
        expand_character_slots(ADMIN, CONFIG)
    elif args.action == "start":
        start()
        print(f"MySQL 127.0.0.1:{PORT}")
    elif running():
        with connect() as db, db.cursor() as cur:
            cur.execute("SHUTDOWN")


if __name__ == "__main__":
    main()
