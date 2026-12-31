"""构建并实测 Windows x64 客户端安装包和独立服务端。"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import queue
import shutil
import socket
import subprocess
import tempfile
import threading
import tomllib

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text("utf8"))["workspace"]["package"]["version"]
TARGET = "x86_64-pc-windows-msvc"
OUTPUT = ROOT / "artifacts/release" / VERSION / "windows-x64"
INSTALLER = f"dnf-client-{VERSION}-windows-x64-setup.exe"
SERVER = "dnf-server.exe"


def digest(path):
    """流式核对大文件，避免一次读入整个安装程序。"""
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def stage_windows_resources(folder):
    """共用桌面资源暂存规则，延迟导入以便桌面脚本复用本模块的构建常量。"""
    from package_desktop import stage_resources
    assets = folder.resolve() / "dnf-client"
    stage_resources(assets, True)
    return assets


def build(folder, compiler):
    """静态链接运行库，两端共用发布配置，安装程序只打包客户端。"""
    if not compiler:
        roots = [Path(os.environ["LOCALAPPDATA"]) / "Programs", Path(os.environ["ProgramFiles"])]
        if "ProgramFiles(x86)" in os.environ:
            roots.append(Path(os.environ["ProgramFiles(x86)"]))
        paths = (base / "Inno Setup 7/ISCC.exe" for base in roots)
        compiler = next((path for path in paths if path.is_file()), None)
    if not compiler:
        raise SystemExit("请用 --iscc 指定 Inno Setup 7 的 ISCC.exe")
    assets = stage_windows_resources(folder)
    env = dict(os.environ, RUSTFLAGS="-C target-feature=+crt-static")
    subprocess.run(["cargo", "build", "--locked", "--release", "--target", TARGET,
                    "--target-dir", ROOT / "target", "-p", "dnf-client", "-p", "dnf-server",
                    "--features", "packaged", "--bins"], cwd=ROOT, env=env, check=True)
    binaries = ROOT / "target" / TARGET / "release"
    shutil.copyfile(binaries / SERVER, folder / SERVER)
    print("正在编译安装包。", flush=True)
    subprocess.run([compiler, "/Q", f"/O{folder}", f"/DBinDir={binaries}",
                    f"/DAssetDir={assets}", f"/DAppVersion={VERSION}",
                    ROOT / "tools/windows/client.iss"], check=True)
    return assets


@contextmanager
def serve(exe, cwd, env, database):
    """只在本次启动的服务端报告就绪后才发起连接，禁止占用其他进程的会话。"""
    command = [exe, "--database", database]
    with socket.socket() as probe:
        try:
            probe.bind(("127.0.0.1", 18002))
        except OSError:
            command.extend(["--listen", "localhost:0"])
    with subprocess.Popen(command, cwd=cwd, env=env, stdout=subprocess.PIPE,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as process:
        try:
            lines = queue.Queue()
            threading.Thread(target=lambda: lines.put(process.stdout.readline()), daemon=True).start()
            line = lines.get(timeout=60)
            endpoint = json.loads(line)["listening"] if line else ""
            if not endpoint.startswith("127.0.0.1:") or (len(command) == 3 and endpoint != "127.0.0.1:18002"):
                raise RuntimeError(f"本机监听失败 {line!r}")
            print("验证监听地址", endpoint, flush=True)
            # 发行包可能带有公网入口，打包自检始终只连接刚启动的本机测试服。
            yield ["--server", "localhost:" + endpoint.split(":")[1]]
        finally:
            process.terminate()
            process.wait(timeout=10)


def verify(folder, *, assets=None):
    """验证单文件启动、PVF 全量读取、安装内容、跨目录 TLS、注册、入城和重启读档。"""
    with tempfile.TemporaryDirectory(prefix="dnf-release-") as work:
        root = Path(work)
        # --verify-only 重新暂存，避免复用旧包，也不能让当前工作目录成为资源后备位置。
        if assets is None:
            assets = stage_windows_resources(root / "expected")
        app = root / "客户端 安装"
        server = root / "服务端" / SERVER
        server.parent.mkdir()
        shutil.copyfile(folder / SERVER, server)
        print("正在临时安装并核对发布文件。", flush=True)
        subprocess.run([folder / INSTALLER, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                        "/VERIFYPACKAGE=1", f"/DIR={app}"], cwd=root, check=True, timeout=300)
        expected = {Path("dnf-client") / p.relative_to(assets): p
                    for p in assets.rglob("*") if p.is_file()}
        installed = {p.relative_to(app) for p in app.rglob("*") if p.is_file()}
        diff = installed ^ (expected.keys() | {Path("LICENSE"), Path("dnf-client.exe")})
        if diff:
            raise RuntimeError(f"安装文件清单差异 {diff}")
        for name, original in expected.items():
            if digest(app / name) != digest(original):
                raise RuntimeError(f"安装后内容不一致 {name}")
        print(f"已逐个核对 {len(expected)} 个客户端资源。", flush=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith("DNF_")}
        env["LOCALAPPDATA"] = str(root / "profile")
        verify_session(root, app / "dnf-client.exe", server, env)


def verify_session(root, client, server, env):
    """发布验证在独立的 MySQL 库中重启两次，不写入安装目录或正式存档。"""
    from migrate_mysql import isolated_database
    with isolated_database() as (database, _):
        verify_mysql_session(root, client, server, env, database)


def verify_mysql_session(root, client, server, env, database):
    """两端共用发布版的日志、内嵌 PVF、注册、进城与重启读档检查。"""
    if client.suffix == ".exe":
        logs = Path(env["LOCALAPPDATA"]) / "dnf-classic/logs"
    else:
        logs = Path(env["HOME"]) / "Library/Logs/dnf-classic"
    # 用不存在的 UI 触发真实的 PVF 查询错误，不向命令行传入密码。
    previous = set(logs.glob("client-*.log"))
    result = subprocess.run([client, "--ui", "ui/release-log-test-missing.ui", "--inspect"],
                            cwd=root, env=env, timeout=60)
    created = set(logs.glob("client-*.log")) - previous
    if result.returncode != 1 or len(created) != 1:
        raise RuntimeError(f"发布版错误日志异常 {result.returncode}, {created}")
    diagnostic = created.pop().read_text("utf8")
    if "PVF path not found" not in diagnostic or "release-log-test-missing.ui" not in diagnostic:
        raise RuntimeError(f"未保存完整资源错误 {diagnostic}")
    print("客户端错误已写入日志。", flush=True)
    if subprocess.check_output([server, "--print-default-listen"], cwd=root, env=env,
                               timeout=15).strip() != b"localhost:18002":
        raise RuntimeError("默认地址不符")
    help_text = subprocess.check_output([client, "--characters", "--help"],
                                        cwd=root, env=env, timeout=15)
    if b"--server localhost:18002" not in help_text:
        raise RuntimeError("客户端默认地址不符")
    result = subprocess.check_output([server, "--verify-pvf"], cwd=root, env=env, timeout=180)
    print("内嵌 PVF", json.loads(result), flush=True)
    enter, wait = dict(type="key", key="Enter"), dict(type="wait_server")
    account, password = dict(type="commit", text="验证"), dict(type="commit", text="test2048")
    register = [dict(type="click", control="open-register"), account, enter,
                password, enter, password, enter, wait]
    login = [password, enter, wait, enter, wait]
    create = [dict(type="click", control="create-character"), dict(type="click", control="confirm-job"),
              dict(type="commit", text="发布测试"), enter, wait]
    events = root / "events.json"
    for first in (True, False):
        steps = register + login + create if first else [account, enter] + login
        events.write_text(json.dumps(steps + [enter, wait]), "utf8")
        with serve(server, root, env, database) as options:
            result = subprocess.check_output([client, "--characters", *options,
                                              "--events", events, "--inspect"],
                                             cwd=root, env=env, timeout=90)
            state = json.loads(result)["flow"]
            if state["page"] != "town":
                raise RuntimeError(f"未进入城镇，当前页面 {state['page']}，弹窗 {state.get('modal')}")
        from mysql_local import connect
        with connect(database) as db, db.cursor() as cur:
            cur.execute("SELECT name FROM characters")
            if cur.fetchall() != (("发布测试",),):
                raise RuntimeError("发布服未持久化测试角色")
        print("注册、建角、入城通过。" if first else "重启后登录与入城通过。", flush=True)

    if any(b"test2048" in path.read_bytes() for path in logs.glob("client-*.log")):
        raise RuntimeError("登录口令出现在客户端日志中")


def main():
    """在独立目录构建，通过校验后再更新发布文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--iscc", type=Path)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    if args.verify_only:
        verify(OUTPUT)
        return
    OUTPUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUTPUT.parent) as work:
        stage = Path(work)
        assets = build(stage, args.iscc)
        verify(stage, assets=assets)
        hashes = "".join(f"{digest(stage / name)}  {name}\n" for name in (INSTALLER, SERVER))
        (stage / "SHA256SUMS.txt").write_text(hashes, "ascii")
        for name in (INSTALLER, SERVER, "SHA256SUMS.txt"):
            (stage / name).replace(OUTPUT / name)
    print(OUTPUT)


if __name__ == "__main__":
    main()
