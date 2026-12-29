"""开发启动入口：等待本次服务端监听，再启动客户端，不依赖 PowerShell 执行策略。"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import errno
import ipaddress
import json
import os
from pathlib import Path
import queue
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]


def listener_pids(port: int) -> list[int]:
    """通过 Windows IPv4 监听表查找指定回环端口，不执行外部 shell。"""
    api = ctypes.WinDLL("iphlpapi", use_last_error=True).GetExtendedTcpTable
    api.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD), wintypes.BOOL,
                    wintypes.ULONG, ctypes.c_int, wintypes.ULONG]
    api.restype = wintypes.DWORD
    size = wintypes.DWORD()
    result = api(None, ctypes.byref(size), False, socket.AF_INET, 3, 0)
    if result != 122:
        raise ctypes.WinError(result)
    # 表大小可在两次读取间增长；只有取得完整快照后才查找进程。
    for _ in range(3):
        buffer = ctypes.create_string_buffer(size.value)
        result = api(buffer, ctypes.byref(size), False, socket.AF_INET, 3, 0)
        if result == 122:
            continue
        if result:
            raise ctypes.WinError(result)
        count, = struct.unpack_from("<I", buffer)
        if 4 + count * 24 > len(buffer):
            raise RuntimeError("Incomplete TCP listener table")
        found = []
        for index in range(count):
            _, address, network_port, _, _, pid = struct.unpack_from("<6I", buffer, 4 + index * 24)
            if socket.inet_ntoa(struct.pack("<I", address)) == "127.0.0.1" and socket.ntohs(network_port & 0xffff) == port:
                found.append(pid)
        return found
    raise RuntimeError("TCP listener table kept changing")


def is_workspace_server(image: Path, executable: Path, pid: int) -> bool:
    """保留原构建路径的识别方式，运行副本还必须匹配本次启动登记的进程号。"""
    image = image.resolve()
    if image == executable.resolve():
        return True
    directory = image.parent
    if (directory.parent != ROOT / "artifacts/server-launch"
            or not directory.name.startswith("dnf-server-") or image.name != executable.name):
        return False
    try:
        return (directory / "server.pid").read_bytes() == str(pid).encode("ascii")
    except OSError:
        return False


def stop_debug_listener(endpoint: str, executable: Path) -> None:
    """持有进程句柄，复核路径和监听所有者后，只结束本工作区的旧服务。"""
    host, separator, value = endpoint.rpartition(":")
    if not separator or host != "127.0.0.1" or not value.isdecimal():
        return
    port = int(value)
    if port == 0:
        return
    if not 0 < port <= 65535:
        raise ValueError(f"Invalid listen endpoint: {endpoint}")
    if os.name != "nt":
        raise RuntimeError("Automatic server restart requires Windows; omit --restart-server")
    owners = listener_pids(port)
    if not owners:
        return
    if len(owners) != 1:
        raise RuntimeError(f"Multiple listeners on {endpoint}; refusing to restart")
    owner, = owners
    api = ctypes.WinDLL("kernel32", use_last_error=True)
    api.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    api.OpenProcess.restype = wintypes.HANDLE
    api.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
    api.QueryFullProcessImageNameW.restype = wintypes.BOOL
    api.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    api.WaitForSingleObject.restype = wintypes.DWORD
    api.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
    api.TerminateProcess.restype = wintypes.BOOL
    api.CloseHandle.argtypes = [wintypes.HANDLE]
    api.CloseHandle.restype = wintypes.BOOL
    handle = api.OpenProcess(0x1000 | 0x100000 | 1, False, owner)
    if not handle:
        error = ctypes.get_last_error()
        # 查询期间监听者可能自行退出；已有其他监听者时仍拒绝继续操作。
        if not listener_pids(port):
            return
        raise ctypes.WinError(error)
    try:
        if api.WaitForSingleObject(handle, 0) == 0:
            return
        path = ctypes.create_unicode_buffer(32768)
        length = wintypes.DWORD(len(path))
        if not api.QueryFullProcessImageNameW(handle, 0, path, ctypes.byref(length)):
            raise ctypes.WinError(ctypes.get_last_error())
        if not is_workspace_server(Path(path.value), executable, owner):
            raise RuntimeError(f"{endpoint} is occupied by PID {owner} outside this workspace. No process was stopped.")
        if listener_pids(port) != [owner] or api.WaitForSingleObject(handle, 0) == 0:
            return
        print(f"Restarting dnf-server on {endpoint} (old PID {owner})", file=sys.stderr, flush=True)
        if not api.TerminateProcess(handle, 1):
            raise ctypes.WinError(ctypes.get_last_error())
        if api.WaitForSingleObject(handle, 5000) != 0:
            raise RuntimeError(f"Timed out stopping dnf-server PID {owner}")
    finally:
        api.CloseHandle(handle)


def read_server_lines(stream, lines: queue.Queue) -> None:
    """用独立线程读取日志，避免 Windows 管道阻塞启动超时和进程退出检查。"""
    try:
        for line in stream:
            lines.put(line)
    finally:
        lines.put(None)


def stop_owned_process(process: subprocess.Popen | None) -> None:
    """只清理本次创建的进程，并等待退出释放监听端口和数据库。"""
    if process is not None and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def client_copy(executable: Path):
    """客户端和联合启动共用同一份复制与清理逻辑。"""
    return launch_copy(executable, "client")


@contextmanager
def launch_copy(executable: Path, role: str):
    """两端均从独立副本运行，避免 Windows 锁住 Cargo 下次构建要替换的文件。"""
    parent = ROOT / "artifacts" / (role + "-launch")
    if role not in ("server", "client") or parent.resolve() != parent:
        raise ValueError("Invalid launch directory")
    parent.mkdir(parents=True, exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix=f"dnf-{role}-", dir=parent)).resolve()
    if directory.parent != parent:
        raise ValueError("Launch directory escaped its parent")
    copied = []
    try:
        debug_symbols = executable.with_name(executable.stem.replace("-", "_") + ".pdb")
        for source in (executable, debug_symbols):
            if source == executable or source.is_file():
                destination = directory / source.name
                copied.append(destination)
                shutil.copy2(source, destination)
        yield directory / executable.name
    finally:
        # 仅删除本次明确创建的两个文件，不递归清理其他启动实例或构建输出。
        for destination in copied:
            destination.unlink(missing_ok=True)
        directory.rmdir()


def client_options(args: argparse.Namespace) -> list[str]:
    """单独启动客户端和联动启动时使用相同的窗口参数。"""
    options = []
    if args.gpu:
        options.append("--gpu")
    if args.window_smoke:
        options.append("--window-smoke")
    return options


def project_python() -> str:
    """局域网签发和 MySQL 检查共用已安装项目依赖的解释器。"""
    python = ROOT / ".venv" / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    return str(python) if python.is_file() else sys.executable


def configure_lan(args: argparse.Namespace) -> None:
    """本机明确配置了局域网时，默认启动使用与手机同一入口，独立测试参数仍优先。"""
    directory = ROOT / "runtime/lan"
    profile = directory / "connection.json"
    if (sys.platform != "darwin" or args.listen or args.database or args.client_arguments
            or args.restart_server or not profile.is_file()):
        return
    data = json.loads(profile.read_bytes())
    host, port = data["address"].rsplit(":", 1)
    if host.endswith(".local"):
        result = subprocess.run([project_python(), "-X", "utf8", str(ROOT / "tools/lan_bonjour.py")],
                                cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True, timeout=30)
        endpoint = result.stdout.strip()
        if not endpoint:
            print("未找到局域网 IPv4 地址，本次使用默认本机配置，手机无法连接此服务。",
                  file=sys.stderr, flush=True)
            return
        print(f"局域网入口 {data['address']} → {endpoint}", file=sys.stderr, flush=True)
        host, port = endpoint.rsplit(":", 1)
    ip = ipaddress.IPv4Address(host)
    if (not ip.is_private or ip.is_loopback or ip.is_unspecified or ip.is_link_local
            or not 0 < int(port) <= 65535):
        raise ValueError("局域网入口需要本机的私有 IPv4 地址和有效端口")
    with socket.socket() as local:
        try:
            local.bind((host, 0))
        except OSError as error:
            if error.errno != errno.EADDRNOTAVAIL:
                raise
            # 切换网络后旧证书不能用于新 IP，沿用未配置局域网时的启动流程。
            print(f"本机当前没有局域网地址 {host}，本次使用默认本机配置，手机无法连接此服务。",
                  file=sys.stderr, flush=True)
            return
    ca = directory / "ca.der"
    if list(ca.read_bytes()) != data["ca_der"]:
        raise ValueError("局域网证书与手机配置不匹配")
    os.environ["DNF_TLS_CA"] = str(ca)
    args.listen = f"{host}:{port}"
    if not args.client_only:
        # 只复用本工作区登记的监听进程。客户端仍需独立验证 TLS 证书与 PVF。
        result = subprocess.run(["/usr/sbin/lsof", "-nP", "-a", "-iTCP@" + args.listen,
                                 "-sTCP:LISTEN", "-Fp"], capture_output=True, text=True, timeout=5)
        owners = set(result.stdout.splitlines())
        if owners:
            if not any("p" + p.read_text("ascii") in owners
                       for p in (ROOT / "artifacts/server-launch").glob("dnf-server-*/server.pid")):
                raise RuntimeError(f"局域网入口 {args.listen} 已被其他进程占用")
            if args.server_only or args.dev_seed_items:
                raise RuntimeError(f"本工作区的局域网服务已在运行 {args.listen}")
            print(f"复用局域网服务 {args.listen}，只启动客户端，管理控制台仍属于原进程", flush=True)
            args.client_only = True
    if args.client_only:
        args.client_arguments = ["--characters", "--server", args.listen]
    else:
        args.lan_tls = directory


def launch(args: argparse.Namespace) -> int:
    """核对所选模式的构建产物，所有客户端入口共用独立运行副本。"""
    configure_lan(args)
    suffix = ".exe" if os.name == "nt" else ""
    server = ROOT / "target/debug" / ("dnf-server" + suffix)
    client = server.with_name("dnf-client" + suffix)
    required = ([server] if not args.client_only else []) + ([] if args.server_only else [client])
    for binary in required:
        if not binary.is_file():
            raise FileNotFoundError(f"Missing {binary}; build the client/server first")
    if args.server_only:
        return launch_pair(args, server, client)
    with client_copy(client) as executable:
        if not args.client_only:
            return launch_pair(args, server, executable)
        values = args.client_arguments
        if values[:1] == ["--"]:
            values = values[1:]
        command = [str(executable), *(values or ["--characters"])]
        command.extend(client_options(args))
        process = None
        try:
            process = subprocess.Popen(command, cwd=ROOT)
            print(json.dumps(dict(client_pid=process.pid, client_executable=str(executable))), flush=True)
            return process.wait()
        finally:
            stop_owned_process(process)


def launch_pair(args: argparse.Namespace, server: Path, client: Path) -> int:
    """先准备运行副本，重启检查仍以工作区的原构建路径为准。"""
    if not args.database and (ROOT / "runtime/mysql/admin.json").is_file():
        # 只拉起已有的项目实例。确认角色库可用后再关闭正在运行的频道。
        subprocess.run([project_python(),
                        "-X", "utf8", str(ROOT / "tools/mysql_local.py"), "check"],
                       cwd=ROOT, check=True, timeout=45)
    with launch_copy(server, "server") as executable:
        return run_server(args, executable, server, client)


def run_server(args: argparse.Namespace, executable: Path, server: Path, client: Path) -> int:
    """登记运行副本所属进程，联合启动时确认服务端监听后才创建客户端。"""
    if args.restart_server:
        endpoint = args.listen
        if not endpoint:
            result = subprocess.run([str(executable), "--print-default-listen"], cwd=ROOT,
                                    capture_output=True, text=True, encoding="utf-8", timeout=10, check=True)
            endpoint = result.stdout.strip()
            if not endpoint:
                raise RuntimeError("Unable to determine the default server address")
        stop_debug_listener(endpoint, server)
    command = [str(executable)]
    if args.console:
        command.append("--console")
    if args.dev_seed_items:
        command.append("--dev-seed-items")
    for name in ("listen", "database"):
        if value := getattr(args, name):
            command.extend(["--" + name, value])
    server_process = client_process = reader = None
    registration = executable.with_name("server.pid")
    registered = False
    try:
        options = {}
        if directory := getattr(args, "lan_tls", None):
            # 仅本次开发服可接受同机客户端的 GM，手机和其他电脑仍按普通连接处理。
            options["env"] = dict(os.environ, DNF_TLS_CERT=str(directory / "server.der"),
                                  DNF_TLS_KEY=str(directory / "server.key.der"),
                                  DNF_DEV_LOCAL_GM=args.listen.rsplit(":", 1)[0])
        if not args.server_only:
            options.update(stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
            # 联合启动时保留集成终端的标准输入，供服务端读取本地管理命令。
            if os.name == "nt" and not args.console:
                options["creationflags"] = subprocess.CREATE_NO_WINDOW
        server_process = subprocess.Popen(command, cwd=ROOT, **options)
        with registration.open("x", encoding="ascii") as record:
            registered = True
            record.write(str(server_process.pid))
        if args.server_only:
            return server_process.wait()
        lines = queue.Queue()
        reader = threading.Thread(target=read_server_lines, args=(server_process.stdout, lines), daemon=True)
        reader.start()
        deadline = time.monotonic() + 30
        endpoint = None
        while endpoint is None:
            if time.monotonic() > deadline:
                raise RuntimeError("Server startup timed out")
            try:
                line = lines.get(timeout=0.05)
            except queue.Empty:
                continue
            if line is None:
                raise RuntimeError("Server exited before listening")
            print(line, end="", flush=True)
            try:
                record = json.loads(line)
            except ValueError:
                continue
            if isinstance(record, dict) and isinstance(record.get("listening"), str):
                endpoint = record["listening"]
        if server_process.poll() is not None:
            raise RuntimeError("Server exited after listening")
        command = [str(client), "--characters", "--server", endpoint]
        command.extend(client_options(args))
        client_process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.DEVNULL if args.console else None)
        print(json.dumps(dict(server_pid=server_process.pid, client_pid=client_process.pid,
                              server_executable=str(executable), client_executable=str(client))), flush=True)
        while client_process.poll() is None:
            if server_process.poll() is not None:
                raise RuntimeError("Server exited while client was running")
            try:
                line = lines.get(timeout=0.1)
                if line is not None:
                    print(line, end="", flush=True)
            except queue.Empty:
                pass
        return client_process.returncode
    finally:
        stop_owned_process(client_process)
        stop_owned_process(server_process)
        if registered:
            registration.unlink(missing_ok=True)
        if reader is not None:
            reader.join(timeout=5)
        if server_process is not None and server_process.stdout is not None:
            server_process.stdout.close()


def main() -> int:
    """接收开发启动参数，保留旧脚本参数别名并返回真实退出状态。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--listen", "-Listen")
    parser.add_argument("--database", "-Database")
    parser.add_argument("--restart-server", "-RestartServer", action="store_true")
    parser.add_argument("--console", action="store_true", help="从启动终端读取服务端本地管理命令")
    parser.add_argument("--dev-seed-items", action="store_true", help="仅供开发阶段，创建角色时发放装扮和徽章，默认关闭")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--server-only", "-ServerOnly", action="store_true")
    mode.add_argument("--client-only", action="store_true")
    parser.add_argument("--gpu", action="store_true", help="强制使用 GPU 绘制。macOS 默认优先 Metal，可设 DNF_RENDERER=software 使用软件绘制")
    parser.add_argument("--window-smoke", "-WindowSmoke", action="store_true")
    parser.add_argument("client_arguments", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.server_only and args.gpu:
        parser.error("--gpu requires a client")
    if args.client_only and (args.restart_server or args.listen or args.database or args.console or args.dev_seed_items):
        parser.error("--client-only cannot manage a server; pass client options after --")
    if args.client_arguments and not args.client_only:
        parser.error("client arguments after -- require --client-only")
    try:
        return launch(args)
    except KeyboardInterrupt:
        return 130
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr, flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
