"""开发启动入口：等待本次服务端监听，再启动客户端，不依赖 PowerShell 执行策略。"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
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


def default_gm_api_file() -> Path:
    """按用户状态目录发布管理 API，独立工具通过同一公开文件约定自动发现。"""
    state = os.environ.get("LOCALAPPDATA") or os.environ.get("XDG_STATE_HOME")
    return (Path(state) if state else Path.home()/".local/state")/"gm-tool/management-api.json"


def report_server_line(line: str, api_file: Path | None, pid: int):
    """从本次服务进程的输出原子发布地址，令牌不会写入工具源码或配置。"""
    print(line, end="", flush=True)
    try:
        record = json.loads(line)
    except ValueError:
        return None
    if api_file is not None and isinstance(record, dict) and isinstance(record.get("gm_api"), str):
        api_file.parent.mkdir(parents=True, exist_ok=True)
        temporary = None
        try:
            with tempfile.NamedTemporaryFile(mode="w", encoding="utf8", prefix=".gm-api-", suffix=".tmp",
                                             dir=api_file.parent, delete=False) as output:
                temporary = Path(output.name)
                json.dump(dict(gm_api=record["gm_api"], server_pid=pid), output)
                output.flush()
                os.fsync(output.fileno())
            os.replace(temporary, api_file)
        finally:
            if temporary is not None:
                temporary.unlink(missing_ok=True)
    return record


def unpublish_gm_api(api_file: Path | None, pid: int) -> None:
    """只移除仍由本次进程登记的地址，旧启动器退出不能清掉新服务的登记。"""
    if api_file is None:
        return
    try:
        record = json.loads(api_file.read_text("utf8"))
        if isinstance(record, dict) and record.get("server_pid") == pid:
            api_file.unlink(missing_ok=True)
    except (OSError, ValueError):
        pass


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


def launch(args: argparse.Namespace) -> int:
    """核对所选模式的构建产物，所有客户端入口共用独立运行副本。"""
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
        if args.window_smoke:
            command.append("--window-smoke")
        process = None
        try:
            process = subprocess.Popen(command, cwd=ROOT)
            print(json.dumps(dict(client_pid=process.pid, client_executable=str(executable))), flush=True)
            return process.wait()
        finally:
            stop_owned_process(process)


def launch_pair(args: argparse.Namespace, server: Path, client: Path) -> int:
    """先准备运行副本，重启检查仍以工作区的原构建路径为准。"""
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
    api_file = None
    if getattr(args, "gm_api", False) or getattr(args, "gm_api_file", None):
        api_file = Path(args.gm_api_file).resolve() if args.gm_api_file else default_gm_api_file()
        command.extend(["--gm-api-listen", "127.0.0.1:0"])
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
        if not args.server_only or api_file is not None:
            options.update(stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
            # 联合启动时保留集成终端的标准输入，供服务端读取本地管理命令。
            if os.name == "nt" and not args.console and not args.server_only:
                options["creationflags"] = subprocess.CREATE_NO_WINDOW
        server_process = subprocess.Popen(command, cwd=ROOT, **options)
        with registration.open("x", encoding="ascii") as record:
            registered = True
            record.write(str(server_process.pid))
        if args.server_only and api_file is None:
            return server_process.wait()
        lines = queue.Queue()
        reader = threading.Thread(target=read_server_lines, args=(server_process.stdout, lines), daemon=True)
        reader.start()
        if args.server_only:
            while (line := lines.get()) is not None:
                report_server_line(line, api_file, server_process.pid)
            return server_process.wait()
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
            record = report_server_line(line, api_file, server_process.pid)
            if isinstance(record, dict) and isinstance(record.get("listening"), str):
                endpoint = record["listening"]
        if server_process.poll() is not None:
            raise RuntimeError("Server exited after listening")
        command = [str(client), "--characters", "--server", endpoint]
        if args.window_smoke:
            command.append("--window-smoke")
        client_process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.DEVNULL if args.console else None)
        print(json.dumps(dict(server_pid=server_process.pid, client_pid=client_process.pid,
                              server_executable=str(executable), client_executable=str(client))), flush=True)
        while client_process.poll() is None:
            if server_process.poll() is not None:
                raise RuntimeError("Server exited while client was running")
            try:
                line = lines.get(timeout=0.1)
                if line is not None:
                    report_server_line(line, api_file, server_process.pid)
            except queue.Empty:
                pass
        return client_process.returncode
    finally:
        stop_owned_process(client_process)
        stop_owned_process(server_process)
        if server_process is not None:
            unpublish_gm_api(api_file, server_process.pid)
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
    parser.add_argument("--gm-api", action="store_true", help="启用管理 API 并自动发布给独立 GM Tool")
    parser.add_argument("--gm-api-file", help="指定管理 API 自动发现文件；指定即启用管理 API")
    parser.add_argument("--restart-server", "-RestartServer", action="store_true")
    parser.add_argument("--console", action="store_true", help="从启动终端读取服务端本地管理命令")
    parser.add_argument("--dev-seed-items", action="store_true", help="仅供开发阶段，创建角色时发放装扮和徽章，默认关闭")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--server-only", "-ServerOnly", action="store_true")
    mode.add_argument("--client-only", action="store_true")
    parser.add_argument("--window-smoke", "-WindowSmoke", action="store_true")
    parser.add_argument("client_arguments", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.client_only and (args.restart_server or args.listen or args.database or args.console or args.dev_seed_items or args.gm_api or args.gm_api_file):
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
