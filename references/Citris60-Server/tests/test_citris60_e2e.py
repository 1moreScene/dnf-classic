# -*- coding: utf-8 -*-
"""Citris 60 纯 C# (.NET 10) 单体服务端 (Citris60.Server.exe) 自包含端到端全链路回归测试。

零外部网关脚本依赖，直接拉起 Citris60.Server.exe 验证：
1) --check 模式下 PVF 全量解析、内置 SQLite 建库与默认 GM/点券账号初始化（退出码 0，无 -wal/-shm）；
2) --serve 无头模式五端口就绪（Bootstrap 10005 / HF2009 17001 / Citris 17002 / CitrisCore 27001 / GM 27002）；
3) 10005 控制长连接保持、17001 与 17002 入口四步握手（缓存标志位 1 vs 0、频道脚本与 12 大区组表）；
4) 17002 Citris 2009 游戏频道会话与越界协议防护（全程不收 >244 通知包、默认不下发 CMD 65 客户端三速暴走态）；
5) 聊天框快捷 // GM 指令、27002 JSON 控制口、经典 60 级原版 SP 递增曲线（20 级 741 SP，60 级 3481 SP）与剑魂 0 SP 光剑掌握学习；
6) 副本内无色消耗实时余量通知（NOTI 14）、过门不重发 NOTI 36（保留状态栏 BUFF）与副本内仓库存取/整理；
7) 副职业附魔师 Citris CMD 265 学习卷轴、1 级卡片对穿戴栏装备（Space=3）直接附魔；
8) [depend give item] 转职任务（狂战士 809）直接 FINISH_QUEST 不报 error=22，以及远古/深渊派对门票检票与真实扣除；
9) stop.request 优雅停服后收敛为单文件 dnf_citris60.sqlite（无 -wal/-shm，journal_mode=delete，integrity_check=ok）。
"""
from contextlib import closing
import binascii
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import struct
import subprocess
import tempfile
import time
import unittest
import zlib

from Crypto.Cipher import AES

ROOT = Path(__file__).resolve().parents[1]

LOGIN_OK_BYTES = bytes([1, 0, 4, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])


def derive_hf2009_client_key(index: int) -> bytes:
    key_strings = [
        b"0214799992158780", b"1214670882044781", b"2214528773140782", b"3214398662149783",
        b"4214278552191784", b"5219178442142785", b"6214978332143986", b"7314078222145287",
        b"8204478112146708", b"9215878002147999", b"0214238552191784", b"8219148442132785",
        b"7214928332123986", b"6314018222115287", b"1204488112196708", b"2215898002167999",
    ]
    offs = [9, 40, 71, 102, 133, 164, 195, 226, 257, 288, 325, 356, 387, 418, 449, 480]
    consts = [5, 2, 4, 2, 0, 7, 2, 6, 3, 2, 2, 0, 7, 2, 6, 3]
    out = bytearray(16)
    for j in range(16):
        slot = offs[j] // 32
        ch = offs[j] % 32
        src = key_strings[slot][ch] if ch < 16 else 0
        out[j] = (src + index + consts[j]) & 0xFF
    return bytes(out)


def recv_exact(sock: socket.socket, count: int) -> bytes:
    buf = bytearray()
    while len(buf) < count:
        chunk = sock.recv(count - len(buf))
        if not chunk:
            raise ConnectionError(f"Expected {count} bytes, got {len(buf)} before EOF")
        buf.extend(chunk)
    return bytes(buf)


def decode_server_body(raw: bytes) -> bytes:
    return bytes((((b << 6) | (b >> 2)) & 0xFF) ^ 0xB5 for b in raw)


def read_server_packet(sock: socket.socket) -> tuple[int, int, bytes]:
    hdr = recv_exact(sock, 7)
    kind, opcode, total_len = struct.unpack("<BHI", hdr)
    if total_len < 7:
        raise ValueError(f"Invalid server packet length: {total_len}")
    enc_body = recv_exact(sock, total_len - 7)
    plain = decode_server_body(enc_body)
    if kind == 0:
        if len(plain) < 4 or plain[-4:] != b"\x00\x00\x00\x00":
            raise AssertionError(f"Notification {opcode} missing 4-byte zero slack")
        plain = plain[:-4]
    return kind, opcode, plain


def send_entrance_frame(sock: socket.socket, fid: int, body: bytes = b"") -> tuple[int, bytes]:
    pkt = struct.pack("<BBII", 0, fid, 10 + len(body), 0) + body
    sock.sendall(pkt)
    hdr = recv_exact(sock, 11)
    ftype, reply_id, total_len, _crc, marker = struct.unpack("<BBIIB", hdr)
    assert ftype == 0 and marker == 1 and total_len >= 11
    payload = recv_exact(sock, total_len - 11)
    return reply_id, payload


class SliceReader:
    def __init__(self, data: bytes):
        self.data = data
        self.pos = 0

    def take(self, n: int) -> bytes:
        if self.pos + n > len(self.data):
            raise AssertionError(f"Buffer underflow: pos={self.pos} need={n} total={len(self.data)}")
        out = self.data[self.pos : self.pos + n]
        self.pos += n
        return out

    def u8(self) -> int:
        return self.take(1)[0]

    def u16(self) -> int:
        return struct.unpack("<H", self.take(2))[0]

    def u32(self) -> int:
        return struct.unpack("<I", self.take(4))[0]


class Citris2009Client:
    def __init__(self, port: int, allow_extended_noti: bool = False):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=10)
        self.sock.settimeout(10)
        self.seq = 0
        self.aes = AES.new(derive_hf2009_client_key(0), AES.MODE_ECB)
        self.allow_extended_noti = allow_extended_noti
        self.seen_client_gm_activation = False
        self.noti1 = self.wait(0, 1)
        self.noti0 = self.wait(0, 0)

    def send(self, opcode: int, body: bytes = b"") -> None:
        if body:
            body = self.aes.encrypt(body + bytes((-len(body)) % 16))
        raw = struct.pack("<BHIIH", 1, opcode, 13 + len(body), 0, self.seq & 0xFFFF) + body
        self.sock.sendall(raw)
        self.seq += 1

    def send_chat(self, text: str, chat_type: int = 3) -> None:
        raw_text = text.encode("utf-8")
        payload = struct.pack("<BHII", chat_type, 0, 0, len(raw_text)) + raw_text
        self.send(17, payload)

    def wait_with_history(
        self, kind: int, opcode: int, predicate=lambda b: True, timeout: float = 15.0
    ) -> tuple[bytes, list[tuple[int, int, bytes]]]:
        deadline = time.monotonic() + timeout
        history: list[tuple[int, int, bytes]] = []
        while time.monotonic() < deadline:
            pkt_kind, pkt_op, pkt_body = read_server_packet(self.sock)
            if pkt_kind == 0 and pkt_op > 244 and not self.allow_extended_noti:
                raise AssertionError(f"Citris2009 client received unsupported notification opcode={pkt_op}")
            if pkt_kind == 1 and pkt_op == 65 and pkt_body == b"\x01\x00":
                self.seen_client_gm_activation = True
            if (pkt_kind, pkt_op) == (kind, opcode) and predicate(pkt_body):
                return pkt_body, history
            history.append((pkt_kind, pkt_op, pkt_body))
        raise TimeoutError(f"Timed out waiting for ({kind}, {opcode})")

    def wait(self, kind: int, opcode: int, predicate=lambda b: True, timeout: float = 15.0) -> bytes:
        body, _ = self.wait_with_history(kind, opcode, predicate, timeout)
        return body

    def close(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass


def gm_control_call(port: int, payload: dict) -> dict:
    with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
        s.settimeout(5)
        s.sendall((json.dumps(payload, ensure_ascii=False) + "\n").encode("utf-8"))
        buf = bytearray()
        while b"\n" not in buf and len(buf) < 8192:
            chunk = s.recv(1024)
            if not chunk:
                break
            buf.extend(chunk)
        return json.loads(buf.decode("utf-8").splitlines()[0])


def locate_test_pvf() -> Path | None:
    candidates = [
        os.environ.get("CITRIS_TEST_PVF", ""),
        os.environ.get("CITRIS_SERVER_PVF", ""),
        str(ROOT / "runtime" / "Script.pvf"),
        str(ROOT.parent / "runtime" / "Script.pvf"),
    ]
    for item in candidates:
        if item and Path(item).is_file():
            return Path(item)
    return None


class Citris60EndToEndTest(unittest.TestCase):
    def test_full_monolith_lifecycle(self):
        pvf_src = locate_test_pvf()
        if pvf_src is None:
            self.skipTest("未找到服务端测试 Script.pvf（可通过 CITRIS_TEST_PVF 指定或放入 runtime/Script.pvf）")

        engine_exe = ROOT / "Release" / "Citris60.Server.exe"
        if not engine_exe.is_file():
            engine_exe = ROOT / "src" / "Citris60.Server" / "bin" / "Release" / "net10.0-windows" / "Citris60.Server.exe"
        self.assertTrue(engine_exe.is_file(), f"缺少编译产物: {engine_exe}")

        port_base = 37200
        backend_port = port_base + 1
        hf_port = port_base + 2
        citris_port = port_base + 3
        boot_port = port_base + 4
        gm_port = port_base + 5

        temp_root = Path(tempfile.mkdtemp(prefix="citris60_e2e_"))
        proc = None
        try:
            runtime_dir = temp_root / "runtime"
            runtime_dir.mkdir(parents=True, exist_ok=True)
            for cfg in (ROOT / "config").iterdir():
                if cfg.is_file() and cfg.name != "server.ini":
                    shutil.copy2(cfg, runtime_dir / cfg.name)
            shutil.copytree(ROOT / "config" / "script", runtime_dir / "script")
            shutil.copy2(pvf_src, runtime_dir / "Script.pvf")

            client_dir = temp_root / "client"
            (client_dir / "Strings").mkdir(parents=True, exist_ok=True)
            (client_dir / "citris.ini").write_text("[Settings]\nLang=3\nStringPack=1\n", encoding="ascii")
            # 精确译文命中断言依赖真实 PVF 的 <n::key>，由自包含验证覆盖；此处注入干扰行确保词条加载与字符安全不崩溃
            (client_dir / "Strings" / "stackable.txt").write_bytes(
                b"\xef\xbb\xbf"
                + "// e2e\r\nbad>\u0e01\r\n键>x\r\ndummy_key_not_in_pvf>测试\r\n".encode("utf-8")
            )

            server_ini_text = (
                f"[network]\n"
                f"listen_ip=127.0.0.1\n"
                f"client_ip=127.0.0.1\n"
                f"port={backend_port}\n"
                f"hf2009_port={hf_port}\n"
                f"citris_port={citris_port}\n"
                f"bootstrap_port={boot_port}\n"
                f"gm_control_port={gm_port}\n"
                f"nat_primary_port={port_base + 10}\n"
                f"nat_secondary_port={port_base + 11}\n"
                f"relay_tcp_port={port_base + 12}\n"
                f"relay_udp_port={port_base + 12}\n\n"
                f"[database]\n"
                f"file=dnf_citris60.sqlite\n"
                f"seed_default_account=1\n\n"
                f"[client]\n"
                f"dir={client_dir}\n"
            )
            (runtime_dir / "server.ini").write_text(
                server_ini_text,
                encoding="ascii" if server_ini_text.isascii() else "utf-16",
            )

            # 1) 验证 --check 自检模式与默认账号种子
            chk = subprocess.run(
                [str(engine_exe), "--check", "--data-dir", str(runtime_dir)],
                cwd=runtime_dir,
                timeout=90,
            )
            self.assertEqual(chk.returncode, 0, "--check 自检退出码非 0")
            db_file = runtime_dir / "dnf_citris60.sqlite"
            self.assertTrue(db_file.is_file(), "未生成默认数据库 dnf_citris60.sqlite")
            self.assertFalse((runtime_dir / "dnf_citris60.sqlite-wal").exists(), "--check 停服后残留 -wal")
            self.assertFalse((runtime_dir / "dnf_citris60.sqlite-shm").exists(), "--check 停服后残留 -shm")

            with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True)) as db:
                acc_row = db.execute(
                    "SELECT account_id, gm_enabled, cera FROM accounts WHERE account_name='test'"
                ).fetchone()
                self.assertIsNotNone(acc_row, "未自动创建默认 test 账号")
                self.assertEqual(acc_row[1], 1, "默认 test 账号应自动开启 gm_enabled=1")
                self.assertEqual(acc_row[2], 1000000, "默认 test 账号应自动赠送 1,000,000 点券")

            # 为多客户端并发深渊、组队过图与非 GM 商城送礼回归测试预置账号（复用 test 账号密码哈希）
            with closing(sqlite3.connect(db_file)) as db:
                for extra_acc in ("peer1", "peer2"):
                    db.execute(
                        "INSERT INTO accounts(account_name, password, gm_enabled, cera) "
                        "SELECT ?, password, 1, 1000000 FROM accounts WHERE account_name='test'",
                        (extra_acc,),
                    )
                for normal_acc in ("nongm1", "nongm2"):
                    db.execute(
                        "INSERT INTO accounts(account_name, password, gm_enabled, cera) "
                        "SELECT ?, password, 0, 100000 FROM accounts WHERE account_name='test'",
                        (normal_acc,),
                    )
                db.commit()

            # 2) 启动单进程 --serve
            proc = subprocess.Popen(
                [str(engine_exe), "--serve", "--data-dir", str(runtime_dir)],
                cwd=runtime_dir,
            )
            deadline = time.monotonic() + 45
            ready_ports = set()
            while time.monotonic() < deadline:
                self.assertIsNone(proc.poll(), "服务端进程提前异常退出")
                for p in (boot_port, hf_port, citris_port, backend_port, gm_port):
                    if p in ready_ports:
                        continue
                    try:
                        with socket.create_connection(("127.0.0.1", p), timeout=0.3):
                            ready_ports.add(p)
                    except OSError:
                        pass
                if len(ready_ports) == 5:
                    break
                time.sleep(0.2)
            self.assertEqual(len(ready_ports), 5, f"部分监听端口未就绪: {ready_ports}")

            # 3) 验证 10005 Bootstrap 长连接与 17001 / 17002 入口四步握手差异
            with socket.create_connection(("127.0.0.1", boot_port), timeout=5) as boot_sock:
                for port, expect_flag in ((hf_port, 1), (citris_port, 0)):
                    with socket.create_connection(("127.0.0.1", port), timeout=5) as ent:
                        ent.settimeout(5)
                        rid, p12 = send_entrance_frame(ent, 11)
                        self.assertEqual(rid, 12)
                        self.assertEqual(p12[:4], b"\x00\x00\x00\x00")
                        key16 = p12[4:20]
                        self.assertEqual(key16, b"20090629 00002\x00\x00")
                        aes_ent = AES.new(key16, AES.MODE_ECB)

                        rid, p6 = send_entrance_frame(ent, 5)
                        self.assertEqual(rid, 6)
                        dec6 = aes_ent.decrypt(p6)
                        flag = struct.unpack_from("<I", dec6, 0)[0]
                        self.assertEqual(flag, expect_flag)
                        self.assertEqual(dec6[4:20], b"KRDNF60-LOCAL123")

                        rid, p10_1 = send_entrance_frame(ent, 9)
                        self.assertEqual(rid, 10)
                        script_plain = aes_ent.decrypt(zlib.decompress(p10_1))
                        self.assertIn(b"[server]", script_plain)
                        if port == citris_port:
                            norm_script = script_plain.rstrip(b"\x00").replace(b"\r\n", b"\n")
                            self.assertIn(
                                b"`[elven_guard]`\n10\n",
                                norm_script,
                                f"Citris 单频道脚本经验加成应为 10%: {norm_script!r}",
                            )

                        rid, p10_2 = send_entrance_frame(ent, 9)
                        self.assertEqual(rid, 10)
                        arr_plain = aes_ent.decrypt(zlib.decompress(p10_2))
                        self.assertEqual(arr_plain[1], 9)

                        rid, p3 = send_entrance_frame(ent, 1)
                        self.assertEqual(rid, 3)
                        groups_plain = aes_ent.decrypt(zlib.decompress(p3))
                        self.assertEqual(struct.unpack_from("<I", groups_plain, 0)[0], 12)
                        self.assertTrue(groups_plain[4:].startswith(b"cain\x00"))

                boot_sock.setblocking(False)
                try:
                    data = boot_sock.recv(16)
                    self.assertNotEqual(data, b"")
                except BlockingIOError:
                    pass

            # 4) 验证 17002 Citris 2009 游戏频道完整业务流与快捷 // GM 指令
            cli = Citris2009Client(citris_port)
            try:
                self.assertEqual(len(cli.noti1), 65, f"Citris2009 CHANNELINFO 应为 65 字节: {cli.noti1.hex()}")
                self.assertEqual(cli.noti1[:16], bytes(16))
                self.assertEqual(cli.noti1[16:26], struct.pack("<I", 6) + b"Citris")
                self.assertEqual(cli.noti0, b"KRDNF60-LOCAL123")

                cli.send(0, b"")

                login_body = b"\x00\x00" + struct.pack("<I", 4) + b"test" + struct.pack("<I", 4) + b"test"
                cli.send(1, login_body)
                self.assertEqual(cli.wait(1, 1), LOGIN_OK_BYTES)

                # 重复发送 LOGIN 触发幂等短路回复
                cli.send(1, login_body)
                self.assertEqual(cli.wait(1, 1), LOGIN_OK_BYTES)

                # 创建鬼剑士角色
                char_name = b"CitrisE2E"
                cli.send(5, b"\x00" + struct.pack("<I", len(char_name)) + char_name)
                self.assertEqual(cli.wait(1, 5), b"\x01")
                roster = cli.wait(0, 2, lambda b: b[:1] == b"\x02")
                self.assertIn(char_name, roster)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    acc_id, char_id, tut_done, init_wp, init_pvp_grade = db.execute(
                        "SELECT account_id, character_id, tutorial_completed, win_points, pvp_grade FROM characters WHERE name=?",
                        ("CitrisE2E",),
                    ).fetchone()
                    self.assertEqual(tut_done, 0, "Citris2009 新建角色应保持 tutorial_completed=0 以触发新手教程副本")
                    self.assertEqual(init_wp, 10000, "新建角色初始必须默认发放 10,000 点决斗胜点")
                    self.assertEqual(init_pvp_grade, 0, "新建角色初始决斗等级应为默认 10 级 (pvp_grade=0)")
                    init_mods = {
                        r[0] for r in db.execute(
                            "SELECT module_id FROM character_modules WHERE character_id=?",
                            (char_id,),
                        ).fetchall()
                    }
                    self.assertNotIn(30, init_mods, "新建角色初始不应预写入 module 30")

                def complete_citris_tutorial(c: Citris2009Client, *, full_verify: bool = False, use_giveup: bool = False) -> None:
                    # Citris 2009 在 module 30 未完成时不发送 CMD 37，而是等待选角末服务端主动推送 NOTI 136。
                    c.wait(0, 136)
                    c.send(15, b"")
                    ack15, h15 = c.wait_with_history(1, 15)
                    self.assertEqual(ack15, b"\x00\x15")
                    self.assertFalse(any(k == 0 and op == 27 for k, op, _ in h15), "新手引导自动 CMD 15 不应误弹大地图选图包 NOTI 27")
                    c.send(16, struct.pack("<HBB", 10000, 0, 0))
                    noti28 = c.wait(0, 28)
                    noti29 = c.wait(0, 29)
                    if full_verify:
                        self.assertEqual(struct.unpack_from("<H", noti28, 0)[0], 10000, f"新手教程 NOTI 28 副本编号应为 10000: {noti28.hex()}")
                        r29 = SliceReader(noti29)
                        hdr29 = r29.take(8)  # x, y, seed(4), dungeon_flags, room_state
                        self.assertEqual((hdr29[0], hdr29[1]), (0, 0), f"新手教程出生坐标应为 (0,0): {hdr29.hex()}")
                        self.assertIn(hdr29[7], (1, 2))
                        map_id_29 = r29.u16()
                        self.assertEqual(map_id_29, 61000, f"新手教程 NOTI 29 地图编号应为 61000: got {map_id_29}")
                        mob_cnt_29 = r29.u8()
                        self.assertEqual(mob_cnt_29, 4, f"森林救赛丽亚新手本应刷新 4 只哥布林: got {mob_cnt_29}")
                        r29.take(mob_cnt_29 * 11)
                        drop_cnt_29 = r29.u8()
                        r29.take(drop_cnt_29 * 16)
                        r29.u8()  # hell enabled
                        self.assertEqual(r29.pos, len(noti29), "Citris2009 新手教程 NOTI 29 必须逐字节对齐")
                    c.send(153, struct.pack("<IB", 30, 1))
                    self.assertEqual(c.wait(1, 153)[0], 1)
                    c.send(40, b"")
                    _, h30 = c.wait_with_history(0, 30)
                    if full_verify:
                        tut_f36 = [b for k, op, b in h30 if k == 0 and op == 36]
                        self.assertTrue(tut_f36, "新手教程进图加载完成后必须在 NOTI 30 前补发 NOTI 36 校准客户端疲劳显示")
                        t_used, t_max = struct.unpack_from("<HH", tut_f36[-1], 0)
                        self.assertEqual((t_used, t_max), (0, 156), f"新手教程进图校准疲劳应为 0/156: got {(t_used, t_max)}")
                        with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                            tut_db_f = db.execute(
                                "SELECT used_fatigue, cumulative_fatigue FROM characters WHERE character_id=?",
                                (char_id,),
                            ).fetchone()
                            self.assertEqual(tut_db_f, (0, 0), f"新手教程房间不应扣除数据库疲劳值: got {tut_db_f}")
                    if use_giveup:
                        c.send(45, b"")
                    else:
                        c.send(153, struct.pack("<IB", 31, 1))
                        self.assertEqual(c.wait(1, 153)[0], 1)
                    noti24 = c.wait(0, 24)
                    self.assertEqual(noti24[:2], b"\x01\x01", f"新手教程结束后应返回赛丽亚房间 (town=1,area=1): {noti24.hex()}")
                    c.wait(0, 3)
                    c.send(37, struct.pack("<HHBH", 474, 234, 5, 100))
                    if full_verify:
                        with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                            post_tut_f = db.execute(
                                "SELECT used_fatigue, cumulative_fatigue FROM characters WHERE character_id=?",
                                (char_id,),
                            ).fetchone()
                            self.assertEqual(post_tut_f, (0, 0), f"新手教程结束后数据库疲劳值应保持满值: got {post_tut_f}")

                # 角色进城前调用 27002 控制口应返回未在线错误
                offline_res = gm_control_call(gm_port, {
                    "account_id": acc_id,
                    "character_id": char_id,
                    "command": "//gold 1000",
                })
                self.assertFalse(offline_res["ok"])

                # 选角进入新手教程副本并完整走通闭环
                cli.send(4, b"\x00")
                self.assertEqual(cli.wait(1, 4)[0], 1)
                u_ident = cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                u_detail = cli.wait(0, 2, lambda b: b[:1] == b"\x01")
                self.assertGreater(len(u_ident), 30)
                self.assertGreater(len(u_detail), 80)
                cli_actor_id = struct.unpack_from("<H", u_ident, 3)[0]
                self.assertGreaterEqual(cli_actor_id, 1)
                self.assertLess(cli_actor_id, 10000)

                skill_info = cli.wait(0, 19)
                sr = SliceReader(skill_info)
                sr.take(2)
                sr.take(sr.u8() * 3)
                sr.take(sr.u8() * 3)
                self.assertEqual(sr.pos, len(skill_info), "Citris NOTI 19 必须恰好裁剪为单技能树")

                quests_pkt = cli.wait(0, 21)
                q_count = struct.unpack_from("<H", quests_pkt, 1)[0]
                quest_ids = struct.unpack_from("<" + "H" * q_count, quests_pkt, 3)

                complete_citris_tutorial(cli, full_verify=True)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    tut_after = db.execute(
                        "SELECT tutorial_completed FROM characters WHERE character_id=?",
                        (char_id,),
                    ).fetchone()[0]
                    mods_after = {
                        r[0] for r in db.execute(
                            "SELECT module_id FROM character_modules WHERE character_id=?",
                            (char_id,),
                        ).fetchall()
                    }
                    self.assertEqual(tut_after, 1, "新手教程完成后必须持久化 tutorial_completed=1")
                    self.assertTrue({30, 31}.issubset(mods_after), f"新手教程完成后必须同时落库 module 30 与 31: {mods_after}")

                # 返回选角界面重新登录同一角色，验证不会二次触发新手教程副本（直接进城）
                cli.send(7, b"")
                cli.wait(1, 7)
                cli.send(4, b"\x00")
                self.assertEqual(cli.wait(1, 4)[0], 1)
                u_ident2 = cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                cli_actor_id = struct.unpack_from("<H", u_ident2, 3)[0]
                _, relog_hist = cli.wait_with_history(0, 21)
                self.assertFalse(any(k == 0 and op == 136 for k, op, _ in relog_hist), "已完成教程的角色不应在选角阶段提前推送 NOTI 136")
                cli.send(37, struct.pack("<HHBH", 474, 234, 5, 100))
                cli.wait(0, 136)

                # 5) 验证聊天框快捷 // GM 指令（默认 test 账号无需手工改库即可直接使用）
                cli.send_chat("//gold 8888")
                inv_gold = cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                self.assertGreater(len(inv_gold), 10)

                cli.send_chat("//cera 50000")
                cera_noti = cli.wait(0, 53)
                self.assertEqual(cera_noti, b"\x01" + struct.pack("<I", 1050000))
                chat_cera = cli.wait(0, 12, lambda b: b"GM Cera granted." in b)
                self.assertIn(b"GM Cera granted.", chat_cera)

                cli.send_chat("//level 20")
                prog_23 = cli.wait(0, 37)
                self.assertEqual(len(prog_23), 23, "Citris NOTI 37 经验进度包必须裁剪为 23 字节")

                cli.send_chat("//career 1 1")
                career_skill = cli.wait(0, 19)
                sp_points = struct.unpack_from("<H", career_skill, 0)[0]
                self.assertEqual(sp_points, 741, "20 级角色经典 60 级原版 SP 曲线基础点数必须为 sum(30..48)=741")
                csr = SliceReader(career_skill)
                csr.take(2)
                csr.take(csr.u8() * 3)
                csr.take(csr.u8() * 3)
                self.assertEqual(csr.pos, len(career_skill), "转职觉醒后下发的 NOTI 19 仍须为单技能树")

                # 验证剑魂缺省 [required level] 的 0 SP 被动技能“光剑掌握”(Skill 33) 在洗点归零后可正常手动学习（修复前报 0x15）
                cli.send_chat("//skill 33 0")
                cli.wait(0, 19)
                cli.send(31, bytes([33]))
                buy_light_sword = cli.wait(1, 31)
                self.assertEqual(buy_light_sword[0], 1, f"剑魂 0 SP 光剑掌握学习失败: {buy_light_sword.hex()}")

                # 验证 27002 JSON 在线 GM 控制口同样支持 // 前缀指令
                gm_ok = gm_control_call(gm_port, {
                    "account_id": acc_id,
                    "character_id": char_id,
                    "command": "//gold 1111",
                })
                self.assertTrue(gm_ok["ok"], f"27002 在线 GM 调用失败: {gm_ok}")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                # 发放 100 个无色小晶块 (3037)，记录所在背包槽位供副本内消耗验证
                cli.send_chat("//item 3037 100")
                cube_grant_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                self.assertEqual(struct.unpack_from("<H", cube_grant_noti, 1)[0], 1)
                cube_slot, cube_id, cube_count = struct.unpack_from("<HII", cube_grant_noti, 3)
                self.assertEqual((cube_id, cube_count), (3037, 100))

                # 6) 验证任务接取、快捷键移动与洛兰进入流程
                accepted_quest = None
                for qid in quest_ids:
                    cli.send(33, struct.pack("<H", qid))
                    q_rep = cli.wait(1, 33)
                    if q_rep[:1] == b"\x01":
                        accepted_quest = qid
                        break
                self.assertIsNotNone(accepted_quest, "Citris 2B 宽度任务接取未成功")

                cli.send(30, struct.pack("<BB", 0, 1))
                s30_rep = cli.wait(1, 30)
                if s30_rep[:1] == b"\x01":
                    self.assertEqual(len(s30_rep), 3)

                cli.send(38, struct.pack("<BBHHB", 1, 1, 800, 220, 5))
                self.assertEqual(cli.wait(1, 38), b"\x00\x00")
                cli.wait(0, 24)

                cli.send(15, b"")
                self.assertEqual(cli.wait(1, 15), b"\x00\x15")
                cli.wait(0, 27)

                # 默认 gm_enabled=1 但未开启 client_gm_mode 调试态时，服务端仍应严格拦截越权高难度进图请求
                cli.send(16, struct.pack("<HBBBB", 1, 3, 0, 0, 0))
                diff_refused = cli.wait(1, 16)
                self.assertEqual(
                    diff_refused[:2],
                    b"\x00\x08",
                    f"未解锁难度(王者级)进图未被服务端拦截: {diff_refused.hex()}",
                )

                cli.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                d_info = cli.wait(0, 28)
                self.assertEqual(len(d_info), 8, "Citris NOTI 28 必须截断为 8 字节")
                boss_x, boss_y = d_info[4], d_info[5]

                start_map = cli.wait(0, 29)
                mr = SliceReader(start_map)
                mh = mr.take(8)
                cur_x, cur_y = mh[0], mh[1]
                self.assertIn(mh[7], (1, 2))
                mroom = mr.take(3)
                mr.take(mroom[2] * 11)
                mdrops = mr.u8()
                mr.take(mdrops * 16 + 1)
                self.assertEqual(mr.pos, len(start_map), "Citris NOTI 29 房间怪物布局不匹配 11B 宽度")

                cli.send(40, b"")
                _, first_load_hist = cli.wait_with_history(0, 30)
                self.assertNotIn(36, [op for k, op, _ in first_load_hist if k == 0], "副本加载完成不应下发清空状态栏 BUFF 的 NOTI 36")

                # 6a) 副本内释放无色技能消耗 1 个无色 (CMD 18, reason=2) -> 必须立即补发 NOTI 14 同步余量 99，且支持副本内整理仓库 (CMD 20, space=2)
                del_body = struct.pack("<BBHHII", 0, 1, 2, cube_slot, 3037, 1) + bytes(5)
                cli.send(18, del_body)
                self.assertEqual(cli.wait(1, 18)[0], 1, "副本内技能消耗无色小晶块失败")
                cube_remain_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                rem_slot, rem_id, rem_count = struct.unpack_from("<HII", cube_remain_noti, 3)
                self.assertEqual((rem_slot, rem_id, rem_count), (cube_slot, 3037, 99), "消耗无色后未实时同步剩余数量 99")

                cli.send(20, b"\x02")
                self.assertEqual(cli.wait(1, 20), b"\x01\x02", "副本内应允许整理个人仓库")

                # 6a2) 单人地下城内聊天：客户端“一般(Gen.)”输入栏上报 chatType=2（以及 chatType=3），必须回发 NOTI 12 给本人
                for d_chat_type, d_chat_text in ((2, "solo_dungeon_chat_t2"), (3, "solo_dungeon_chat_t3")):
                    cli.send_chat(d_chat_text, chat_type=d_chat_type)
                    d_chat_noti = cli.wait(0, 12, lambda b, txt=d_chat_text.encode("ascii"): txt in b)
                    self.assertEqual(d_chat_noti[0], d_chat_type, f"单人地下城聊天 chatType={d_chat_type} 回包类型不符")
                    self.assertIn(d_chat_text.encode("ascii"), d_chat_noti, f"单人地下城聊天 chatType={d_chat_type} 未回发内容")

                # 6b) 洛兰清怪 -> 过门前往领主房（验证过门不重发 NOTI 36）-> 击杀领主 -> NOTI 35 翻牌结算 -> 免费翻牌 -> 回城
                visited_rooms = {(cur_x, cur_y)}
                room_stack = [(cur_x, cur_y)]
                while (cur_x, cur_y) != (boss_x, boss_y):
                    cli.send_chat("//killall")
                    candidates = sorted(
                        [(cur_x + dx, cur_y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= cur_x + dx < 8 and 0 <= cur_y + dy < 8 and (cur_x + dx, cur_y + dy) not in visited_rooms],
                        key=lambda p: abs(p[0] - boss_x) + abs(p[1] - boss_y),
                    )
                    moved_to = None
                    for nx, ny in candidates:
                        cli.send(48, bytes([nx, ny]))
                        deadline_move = time.monotonic() + 10.0
                        while time.monotonic() < deadline_move:
                            pk, po, pb = read_server_packet(cli.sock)
                            if pk == 0 and po > 244:
                                raise AssertionError(f"Citris2009 client received unsupported notification opcode={po}")
                            if (pk, po) == (0, 29):
                                moved_to = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48):
                                break
                        if moved_to is not None:
                            break

                    if moved_to is None:
                        room_stack.pop()
                        prev_x, prev_y = room_stack[-1]
                        cli.send(48, bytes([prev_x, prev_y]))
                        back_map = cli.wait(0, 29)
                        cur_x, cur_y = back_map[0], back_map[1]
                    else:
                        cur_x, cur_y = moved_to
                        visited_rooms.add((cur_x, cur_y))
                        room_stack.append((cur_x, cur_y))

                    cli.send(40, b"")
                    _, room_hist = cli.wait_with_history(0, 30)
                    self.assertNotIn(36, [op for k, op, _ in room_hist if k == 0], "过门扣疲劳不应下发 NOTI 36 清空状态栏")

                cli.send_chat("//killall")
                cli.wait(0, 31)

                # 验证地下城通关态可在德利拉商店 (shop=1000) 用红色小晶块 (3035 x3) 购买锐眼药剂 (1016)
                cli.send_chat("//item 3035 6")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3035)
                cli.send(21, struct.pack("<III", 1016, 1, 1000))
                delilah_rep = cli.wait(1, 21)
                self.assertEqual(delilah_rep[0], 1, f"地下城通关态购买德利拉商店锐眼药剂失败: {delilah_rep.hex()}")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cnt_1016 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=1016",
                        (char_id,),
                    ).fetchone()
                    cnt_3035 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3035",
                        (char_id,),
                    ).fetchone()
                    self.assertEqual(cnt_1016, (1,), "德利拉商店购买锐眼药剂 (1016) 未入包")
                    self.assertEqual(cnt_3035, (3,), "德利拉商店购买锐眼药剂后红色小晶块 (3035) 余量应为 3")

                cli.send(49, b"\x64")
                cli.wait(0, 34)
                clear_reward = cli.wait(0, 35)
                self.assertIn(len(clear_reward), (67, 75, 83, 91), "Citris NOTI 35 结算包长度不合法")

                cli.send(72, b"\x01")
                cli.send(73, struct.pack("<HHHH", 1, 0, 0, 0))
                cli.wait(1, 73)
                cli.send(74, b"\x00\x00")
                card_rep = cli.wait(1, 74)
                self.assertGreaterEqual(len(card_rep), 4)

                cli.send(45, b"")
                cli.wait(0, 24)
                cli.wait(0, 36)

                # 6c) 副职业附魔师：Citris CMD 265 学习卷轴 + 1 级哥布林卡 (3619) 对身上穿戴布甲鞋 (Space=3, Slot=14) 直接附魔
                cli.send_chat("//quest 2701")
                cli.wait(1, 36)
                cli.send_chat("//quest 2702")
                cli.wait(1, 36)
                cli.wait(0, 219)

                cli.send_chat("//item 2600208 1")
                scroll_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 2600208)
                scroll_slot = struct.unpack_from("<H", scroll_noti, 3)[0]

                cli.send(265, struct.pack("<IH", 2600208, scroll_slot))
                learn_rep = cli.wait(1, 265)
                self.assertEqual(learn_rep, b"\x01" + struct.pack("<H", scroll_slot), "Citris CMD 265 学习附魔卷轴失败")

                cli.send_chat("//item 18000 1")
                shoes_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 18000)
                shoes_bag_slot = struct.unpack_from("<H", shoes_noti, 3)[0]

                # 穿戴布甲鞋至角色穿戴栏 Space=3, Slot=14
                cli.send(19, struct.pack("<BHIIBHII", 0, shoes_bag_slot, 18000, 1, 3, 14, 0, 0))
                self.assertEqual(cli.wait(1, 19)[0], 1, "穿戴布甲鞋失败")

                cli.send_chat("//item 3619 1")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3619)

                # 直接传入 1 级怪物卡片 ID 3619 对穿戴栏 Space=3, Slot=14 装备附魔 (CMD 179)
                cli.send(179, struct.pack("<BIBBH", 0, 3619, 1, 3, 14))
                ench_rep = cli.wait(1, 179)
                self.assertEqual(ench_rep[:3], b"\x01\x00\x01", f"1 级附魔卡对穿戴装备直接附魔失败: {ench_rep.hex()}")
                cli.wait(0, 14, lambda b: b[:1] == b"\x03")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    ench_card = db.execute(
                        "SELECT enchant_card FROM character_items WHERE character_id=? AND item_space=3 AND slot_index=14",
                        (char_id,),
                    ).fetchone()
                    self.assertEqual(ench_card, (3619,), "穿戴中装备的附魔卡片未持久化为 3619")

                # 6d) 验证远古 + 深渊派对门票检票与真实扣除（即便账号 gm_enabled=1 亦严格执行门票消耗）
                cli.send_chat("//level 50")
                cli.wait(0, 37)
                cli.send_chat("//quest 428")
                cli.wait(1, 36)
                cli.send_chat("//quest 2610")
                q2610_rep = cli.wait(1, 36)
                # 深渊资格任务 (2610, [hell challenge]) 完成回包必须按 DNF.exe 0x00416EDA 发送 wireRewardType=0 + itemCount=0，
                # 以触发 CNRDQuestRewardWindow (Window 0x37) 绘制“获得深渊派对挑战资格”弹窗并在确认关闭时经 0x00A22320 自动续接 2611；
                # 同时回包展示经验置 0 避免与横幅重叠（真实经验经 NOTI 37 同步）。
                self.assertEqual(
                    q2610_rep,
                    struct.pack("<BHBIBB", 1, 2610, 6, 0, 0, 0),
                    f"深渊资格任务 2610 完成回包必须为 10 字节 (wireRewardType=0, itemCount=0, displayExp=0): {q2610_rep.hex()}",
                )
                q2610_noti21 = cli.wait(0, 21)
                q2610_avail_cnt = struct.unpack_from("<H", q2610_noti21, 1)[0]
                q2610_avail_ids = struct.unpack_from(f"<{q2610_avail_cnt}H", q2610_noti21, 3)
                self.assertIn(2611, q2610_avail_ids, "完成深渊资格任务 2610 后 NOTI 21 必须立即解锁后续任务 2611")

                # 无票进入比尔马克普通远古模式 (dungeon=1500, diff=0, mode=0) ->
                # 必须精准返回 3 字节 [0, 0x11, seatIndex=0]，匹配 DNF.exe @ 0x00412344 提示缺票并解锁选图界面（严禁发 count=1 导致卡死）
                cli.send(16, struct.pack("<HBBBB", 1500, 0, 0, 0, 0))
                ancient_refused = cli.wait(1, 16)
                self.assertEqual(
                    ancient_refused,
                    b"\x00\x11\x00",
                    f"无门票进入远古图应返回 3 字节 [0, 0x11, seat=0]: {ancient_refused.hex()}",
                )

                # 无票进入比尔马克深渊模式 (dungeon=1500, diff=0, mode=1) -> 必须返回缺票错误 [0, 27, ...] 与缺票提示 NOTI 12
                cli.send(16, struct.pack("<HBBBB", 1500, 0, 1, 0, 0))
                hell_refused, hist = cli.wait_with_history(1, 16)
                self.assertEqual(hell_refused[:2], b"\x00\x1b", f"无深渊票进入深渊未被拦截: {hell_refused.hex()}")
                hell_notice_bodies = [body[7:] for kind, op, body in hist if kind == 0 and op == 12 and len(body) > 7]
                self.assertTrue(
                    any(
                        "玩家[".encode("gbk") in msg and "无法进入深渊派对".encode("gbk") in msg
                        for msg in hell_notice_bodies
                    ),
                    f"缺票拒绝未附带预期 NOTI 12 中文提示: {[m.hex() for m in hell_notice_bodies]}",
                )

                # 发放免疫胶囊 (3209 x2) 与强韧的破魔石 (4158 x2) 后再次进入深渊模式 -> 成功入场并各扣 1 个
                cli.send_chat("//item 3209 2")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3209)
                cli.send_chat("//item 4158 2")
                cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 4158)

                cli.send(16, struct.pack("<HBBBB", 1500, 0, 1, 0, 0))
                cli.wait(0, 28)
                cli.wait(0, 29)
                cli.send(40, b"")
                cli.wait(0, 30)
                cli.send(45, b"")
                cli.wait(0, 24)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    rem_3209 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3209",
                        (char_id,),
                    ).fetchone()
                    rem_4158 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=4158",
                        (char_id,),
                    ).fetchone()
                    self.assertEqual(rem_3209, (1,), "远古图门票免疫胶囊 (3209) 未扣除")
                    self.assertEqual(rem_4158, (1,), "深渊派对门票破魔石 (4158) 未扣除")

                # 6d_multi) 多客户端同频道并发进城、创建自定义队名队伍与深渊激活/封印房破柱刷怪回归验证
                def parse_citris_start_map(payload: bytes):
                    r = SliceReader(payload)
                    hdr = r.take(8)
                    rx, ry, rstate = hdr[0], hdr[1], hdr[7]
                    if rstate == 0:
                        self.assertEqual(r.pos, len(payload))
                        return rx, ry, rstate, [], 0
                    self.assertIn(rstate, (1, 2))
                    rm = r.take(3)
                    m_cnt = rm[2]
                    mobs = []
                    for _ in range(m_cnt):
                        hw, plc, muid, tpl, mlvl, mkind, sp_f, sp_i = struct.unpack("<HBHHBBBB", r.take(11))
                        mobs.append((hw, plc, muid, tpl, mlvl, mkind, sp_f, sp_i))
                    d_cnt = r.u8()
                    r.take(d_cnt * 16)
                    h_en = r.u8()
                    self.assertEqual(r.pos, len(payload))
                    return rx, ry, rstate, mobs, h_en

                def spawn_peer_in_town(acc_name: bytes, role_name: bytes, town_id: int, area_id: int) -> tuple[Citris2009Client, int]:
                    p_cli = Citris2009Client(citris_port)
                    p_cli.send(0, b"")
                    p_login = b"\x00\x00" + struct.pack("<I", len(acc_name)) + acc_name + struct.pack("<I", 4) + b"test"
                    p_cli.send(1, p_login)
                    self.assertEqual(p_cli.wait(1, 1), LOGIN_OK_BYTES)
                    p_cli.send(5, b"\x00" + struct.pack("<I", len(role_name)) + role_name)
                    self.assertEqual(p_cli.wait(1, 5), b"\x01")
                    p_cli.wait(0, 2, lambda b: b[:1] == b"\x02")
                    p_cli.send(4, b"\x00")
                    self.assertEqual(p_cli.wait(1, 4)[0], 1)
                    p_ident = p_cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                    p_actor = struct.unpack_from("<H", p_ident, 3)[0]
                    self.assertGreaterEqual(p_actor, 1)
                    self.assertLess(p_actor, 10000, "在线玩家 ActorId 必须严格位于 [1, 9999] 区间内")
                    p_cli.wait(0, 21)
                    complete_citris_tutorial(p_cli)
                    p_cli.send(38, struct.pack("<BBHHB", town_id, area_id, 800, 220, 5))
                    self.assertEqual(p_cli.wait(1, 38), b"\x00\x00")
                    p_cli.wait(0, 24)
                    return p_cli, p_actor

                # 自动定位已解锁深渊派对的世界地图入口区域（完成任务 2610 对应的城镇门点）
                hell_town, hell_area = None, None
                for cand_t in range(1, 8):
                    for cand_a in range(0, 5):
                        cli.send(38, struct.pack("<BBHHB", cand_t, cand_a, 800, 220, 5))
                        if cli.wait(1, 38) != b"\x00\x00":
                            break
                        cli.wait(0, 24)
                        cli.send(15, b"")
                        self.assertEqual(cli.wait(1, 15), b"\x00\x15")
                        n27_probe = cli.wait(0, 27)
                        cli.send(45, b"")
                        cli.wait(0, 24)
                        if len(n27_probe) >= 6 and n27_probe[4] == 1:
                            hell_town, hell_area = cand_t, cand_a
                            break
                    if hell_town is not None:
                        break
                self.assertIsNotNone(hell_town, "未找到完成深渊前置 2610 后可激活深渊按钮的城镇区域")

                peer1_cli = None
                peer2_cli = None
                try:
                    # 玩家 B (peer1) 进入同一频道同一区域，并创建 Title=0、1字节队名 "A"（旧实现下 u32(1) 错位会拼出 0x0001 污染主角色 CParty）
                    peer1_cli, peer1_actor = spawn_peer_in_town(b"peer1", b"PeerOneE2E", hell_town, hell_area)
                    self.assertNotEqual(peer1_actor, cli_actor_id)

                    party1_req = b"\x00" + struct.pack("<I", 1) + b"A" + b"\x04\x00\x00"
                    peer1_cli.send(12, party1_req)
                    self.assertEqual(peer1_cli.wait(1, 12), b"\x01", "PeerOne 创建 Title=0 队伍失败")
                    peer1_noti9 = peer1_cli.wait(0, 9)
                    self.assertEqual(len(peer1_noti9), 20, f"Citris2009 NOTI 9 (mode=0, title=0) 必须剥离队名并精确为 20 字节: {peer1_noti9.hex()}")

                    # 触发主角色冲刷城镇队列并核验收到的 NOTI 9 广播无字节错位、未误把主角色拉入他人队伍
                    cli.send(37, struct.pack("<HHBH", 790, 220, 5, 100))
                    cli_noti9 = cli.wait(0, 9)
                    self.assertEqual(len(cli_noti9), 20)
                    n9_cnt, _, n9_mode, n9_title, n9_cap = struct.unpack_from("<HHBBB", cli_noti9, 0)
                    self.assertEqual((n9_cnt, n9_mode, n9_title, n9_cap), (1, 0, 0, 4))
                    n9_members = [struct.unpack_from("<HB", cli_noti9, 7 + i * 3)[0] for i in range(4)]
                    self.assertEqual(n9_members, [peer1_actor, 0xFFFF, 0xFFFF, 0xFFFF], "NOTI 9 成员槽位解析错位")
                    self.assertNotIn(cli_actor_id, n9_members, "单人玩家 ActorId 绝不能因错位出现在他人队伍槽位中")
                    self.assertEqual(cli_noti9[19], 0)

                    # 同频道已有其他玩家与队伍时，主角色打开选图界面：HOST_INFO=0 且 NOTI 27 深渊开关字节必须为 1
                    cli.send(15, b"")
                    self.assertEqual(cli.wait(1, 15), b"\x00\x15")
                    self.assertEqual(cli.wait(0, 26), b"\x00")
                    hell_sel = cli.wait(0, 27)
                    self.assertEqual(hell_sel[4], 1, f"同频道有其他玩家时选图界面深渊激活位应为 1: {hell_sel.hex()}")

                    # 使用剩余的最后 1 套门票进入比尔马克深渊模式 (dungeon=1500, diff=0, mode=1)，并验证耗尽槽位下发 0xFFFFFFFF 哨兵
                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        ticket_slots = {
                            r[0]
                            for r in db.execute(
                                "SELECT slot_index FROM character_items WHERE character_id=? AND item_space=0 AND item_key IN (3209, 4158)",
                                (char_id,),
                            ).fetchall()
                        }
                    self.assertEqual(len(ticket_slots), 2)

                    cli.send(16, struct.pack("<HBBBB", 1500, 0, 1, 0, 0))
                    hell_info, e_hist1 = cli.wait_with_history(0, 28)
                    self.assertEqual(len(hell_info), 8)
                    h_boss_x, h_boss_y, h_seal_x, h_seal_y = hell_info[4], hell_info[5], hell_info[6], hell_info[7]
                    self.assertNotEqual((h_seal_x, h_seal_y), (h_boss_x, h_boss_y), "深渊封印房不应与领主房重合")

                    hell_start, e_hist2 = cli.wait_with_history(0, 29)
                    hx, hy, _, start_mobs, _ = parse_citris_start_map(hell_start)
                    for m in start_mobs:
                        self.assertGreaterEqual(m[2], 10000, f"副本怪物 UID ({m[2]}) 必须 >= 10000 以隔离玩家 ActorId")
                    cli.send(40, b"")
                    _, e_hist3 = cli.wait_with_history(0, 30)

                    cleared_ticket_sentinels = {}
                    for pk, po, pb in (e_hist1 + e_hist2 + e_hist3):
                        if pk == 0 and po == 14 and len(pb) >= 3 and pb[0] == 0:
                            icnt = struct.unpack_from("<H", pb, 1)[0]
                            if icnt > 0:
                                stride = (len(pb) - 3) // icnt
                                for idx_i in range(icnt):
                                    sl_i, key_i = struct.unpack_from("<HI", pb, 3 + idx_i * stride)
                                    if sl_i in ticket_slots:
                                        cleared_ticket_sentinels[sl_i] = key_i
                    self.assertEqual(
                        cleared_ticket_sentinels,
                        {sl: 0xFFFFFFFF for sl in ticket_slots},
                        f"最后一张门票耗尽时 NOTI 14 必须下发 0xFFFFFFFF 空槽哨兵: {cleared_ticket_sentinels}",
                    )

                    # 主角色正在深渊副本内战斗时，第 3 名玩家 C (peer2) 登录进入同一频道同一区域并创建第 2 支队伍
                    peer2_cli, peer2_actor = spawn_peer_in_town(b"peer2", b"PeerTwoE2E", hell_town, hell_area)
                    self.assertNotIn(peer2_actor, (cli_actor_id, peer1_actor))
                    peer2_cli.send(12, b"\x00" + struct.pack("<I", 2) + b"AB" + b"\x04\x00\x00")
                    self.assertEqual(peer2_cli.wait(1, 12), b"\x01")
                    self.assertEqual(len(peer2_cli.wait(0, 9)), 20)

                    # 定义副本内通用 DFS 寻路器（避开领主房直至先抵达深渊封印房）
                    h_visited = {(hx, hy)}
                    h_stack = [(hx, hy)]
                    current_mobs = start_mobs
                    leaked_peer2_packets = []

                    def record_leaks(pkts):
                        for pk, po, pb in pkts:
                            if pk == 0 and po == 9:
                                leaked_peer2_packets.append((po, pb))
                            elif pk == 0 and po == 2 and len(pb) >= 5 and struct.unpack_from("<H", pb, 3)[0] == peer2_actor:
                                leaked_peer2_packets.append((po, pb))
                            elif pk == 0 and po == 3 and len(pb) >= 3 and struct.unpack_from("<H", pb, 1)[0] == peer2_actor:
                                leaked_peer2_packets.append((po, pb))

                    def step_to_target(goal_x: int, goal_y: int, avoid_boss: bool):
                        nonlocal hx, hy, current_mobs
                        guard = 0
                        seal_payload = None
                        while (hx, hy) != (goal_x, goal_y):
                            guard += 1
                            self.assertLess(guard, 64, f"深渊副本寻路超时: pos=({hx},{hy}) goal=({goal_x},{goal_y})")
                            cli.send_chat("//killall")
                            cands = sorted(
                                [
                                    (hx + dx, hy + dy)
                                    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                                    if 0 <= hx + dx < 8
                                    and 0 <= hy + dy < 8
                                    and (hx + dx, hy + dy) not in h_visited
                                    and (not avoid_boss or (hx + dx, hy + dy) != (h_boss_x, h_boss_y))
                                ],
                                key=lambda p: abs(p[0] - goal_x) + abs(p[1] - goal_y),
                            )
                            stepped = None
                            got_map = None
                            for nx, ny in cands:
                                cli.send(48, bytes([nx, ny]))
                                dl = time.monotonic() + 10.0
                                while time.monotonic() < dl:
                                    pk, po, pb = read_server_packet(cli.sock)
                                    record_leaks([(pk, po, pb)])
                                    if pk == 0 and po > 244:
                                        raise AssertionError(f"Unsupported Citris noti {po}")
                                    if (pk, po) == (0, 29):
                                        stepped = (pb[0], pb[1])
                                        got_map = pb
                                        break
                                    if (pk, po) == (1, 48):
                                        break
                                if stepped is not None:
                                    break

                            if stepped is None:
                                h_stack.pop()
                                px, py = h_stack[-1]
                                cli.send(48, bytes([px, py]))
                                back_pb, hist = cli.wait_with_history(0, 29)
                                record_leaks(hist)
                                hx, hy, _, current_mobs, _ = parse_citris_start_map(back_pb)
                            else:
                                hx, hy, _, current_mobs, h_en = parse_citris_start_map(got_map)
                                h_visited.add((hx, hy))
                                h_stack.append((hx, hy))
                                if (hx, hy) == (goal_x, goal_y):
                                    seal_payload = (current_mobs, h_en)

                            cli.send(40, b"")
                            _, l_hist = cli.wait_with_history(0, 30)
                            record_leaks(l_hist)
                        return seal_payload

                    seal_result = step_to_target(h_seal_x, h_seal_y, avoid_boss=True)
                    self.assertIsNotNone(seal_result, "未成功进入深渊封印房")
                    seal_mobs, seal_hell_enabled = seal_result
                    self.assertEqual(seal_hell_enabled, 1, "深渊封印房 NOTI 29 末尾 HellEnabled 必须为 1 以允许击破深渊柱")
                    self.assertEqual(leaked_peer2_packets, [], f"副本战斗中不应收到同频道新进陌生人的 NOTI 2/3/9 广播: {leaked_peer2_packets}")

                    hell_wave_mobs = [m for m in seal_mobs if m[0] > 0]
                    self.assertGreater(len(hell_wave_mobs), 0, "深渊封印房必须包含 HellWave > 0 的深渊波次恶魔/APC")
                    for m in seal_mobs:
                        self.assertGreaterEqual(m[2], 10000, f"深渊房实体 UID ({m[2]}) 必须 >= 10000，绝不与玩家 ActorId 冲突")
                        self.assertNotIn(m[2], (cli_actor_id, peer1_actor, peer2_actor))

                    # 模拟破开深渊柱后逐只发送真实 DIE_MONSTER (CMD 42) 击杀封印房内全部普通怪与深渊波次怪/深渊 APC
                    for hw, _, muid, _, _, _, sp_f, _ in seal_mobs:
                        if sp_f != 0 and hw == 0:
                            continue
                        cli.send(42, struct.pack("<HH", muid, cli_actor_id))
                        die_noti, d_hist = cli.wait_with_history(0, 38, lambda b, u=muid: len(b) >= 2 and struct.unpack_from("<H", b, 0)[0] == u)
                        record_leaks(d_hist)
                        self.assertGreaterEqual(len(die_noti), 6)

                    # 清空深渊波次后前往领主房通关并返回城镇
                    step_to_target(h_boss_x, h_boss_y, avoid_boss=False)
                    cli.send_chat("//killall")
                    cli.wait(0, 31)
                    cli.send(45, b"")
                    town_area24, ret_hist = cli.wait_with_history(0, 24)
                    cli.wait(0, 36)

                    # 验证返回城镇后自动补齐副本期间新进频道玩家 PeerTwo 的视野与详情同步
                    ret_noti2_actors = [
                        struct.unpack_from("<H", b, 3)[0]
                        for k, op, b in ret_hist
                        if k == 0 and op == 2 and len(b) >= 5 and b[0] == 0
                    ]
                    self.assertIn(peer2_actor, ret_noti2_actors, "返回城镇后必须自动同步副本期间新进频道玩家的 NOTI 2 详情")
                    area_peer_cnt = struct.unpack_from("<H", town_area24, 2)[0]
                    area_actors = [struct.unpack_from("<H", town_area24, 4 + i * 8)[0] for i in range(area_peer_cnt)]
                    self.assertIn(cli_actor_id, area_actors)
                    self.assertIn(peer1_actor, area_actors)
                    self.assertIn(peer2_actor, area_actors)

                    # 6d-2) 验证 Citris 222..274 命令段防串台：发送 CMD 258 (LOAD_COMPLETE_AFTER_ASSAULT 空包) 与 CMD 264 (LODING_TIME_REPORT)
                    # 修复前 CMD 258 空包会直接串台触发 GIVEUP_EXPERT_JOB 清空主角色的附魔师副职业与已学配方！
                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        sk_style_before = db.execute("SELECT skill_style FROM characters WHERE character_id=?", (char_id,)).fetchone()[0]
                    cli.send(258, b"")
                    cli.send(264, b"\x00")
                    cli.send(227, b"")
                    cli.send(234, b"")
                    cli.send_chat("//gold 1")
                    cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        exp_job, sk_style = db.execute(
                            "SELECT expert_job, skill_style FROM characters WHERE character_id=?",
                            (char_id,),
                        ).fetchone()
                        rec_cnt = db.execute(
                            "SELECT COUNT(*) FROM character_expert_recipes WHERE character_id=? AND recipe_id=2600208",
                            (char_id,),
                        ).fetchone()[0]
                        self.assertEqual(exp_job, 1, "CMD 258 空包绝不能串台清空玩家副职业")
                        self.assertEqual(rec_cnt, 1, "CMD 258 空包绝不能清空玩家已学习的副职业配方")
                        self.assertEqual(sk_style, sk_style_before, "CMD 264 加载上报绝不能串台翻转双天赋树")

                    # 6d-3) 验证右键查看其他玩家面板 (CMD 8 sub=3 -> NOTI 2 status=3) 单技能树 + 33 字节尾部精确对齐
                    cli.send(8, struct.pack("<HB", peer1_actor, 3))
                    insp_pkt = cli.wait(0, 2, lambda b: len(b) >= 5 and b[0] == 3)
                    ir = SliceReader(insp_pkt)
                    self.assertEqual(ir.u8(), 3)
                    self.assertEqual(ir.u16(), 1)
                    self.assertEqual(ir.u16(), peer1_actor)
                    ir.take(4)  # exp
                    ir.take(ir.u32())  # stats blob
                    eq_cnt = ir.u8()
                    for _ in range(eq_cnt):
                        eq_item = ir.take(23)
                        if eq_item[0] < 9:
                            ir.take(ir.u32())
                    sk_cnt = ir.u8()
                    ir.take(sk_cnt * 2)  # Citris 单技能树
                    ir.take(1 + 3)       # petLevel + 3 个前置扩展字节
                    ir.take(33)          # 33 字节决斗胜负/段位/COF/签名尾部
                    self.assertEqual(ir.pos, len(insp_pkt), f"NOTI 2 status=3 面板包字节长度未精确对齐: pos={ir.pos} len={len(insp_pkt)}")

                    # 6d-4) 验证副职业分解师多人摆摊 (NOTI 220 广播 + 后进场同步 + CMD 255/249 跨玩家付费分解 + 摊主 NOTI 217 + 收摊 NOTI 230)
                    cli.send(38, struct.pack("<BBHHB", 1, 0, 750, 267, 5))
                    self.assertEqual(cli.wait(1, 38), b"\x00\x00")
                    cli.wait(0, 24)

                    peer1_cli.send(38, struct.pack("<BBHHB", 1, 0, 783, 267, 5))
                    self.assertEqual(peer1_cli.wait(1, 38), b"\x00\x00")
                    peer1_cli.wait(0, 24)

                    peer1_cli.send_chat("//level 20")
                    peer1_cli.wait(0, 37)
                    peer1_cli.send_chat("//gold 1000")
                    peer1_cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                    peer1_cli.send_chat("//quest 2709")
                    peer1_cli.wait(1, 36)
                    peer1_cli.send_chat("//quest 2710")
                    self.assertEqual(peer1_cli.wait(1, 36)[0], 1, "PeerOne 就职分解师任务 2710 失败")
                    peer1_cli.wait(0, 219)

                    shop_title = b"CitrisDisjoint"
                    open_shop_req = struct.pack("<I", len(shop_title)) + shop_title + struct.pack("<IHH", 500, 783, 267)
                    peer1_cli.send(248, open_shop_req)
                    self.assertEqual(peer1_cli.wait(1, 248), b"\x01", "PeerOne 开设分解机商店失败")

                    # 主角色在同一区域移动冲刷队列，必须收到 NOTI 220 (CREATE_DISJOINT_STORE) 广播
                    cli.send(37, struct.pack("<HHBH", 752, 267, 5, 100))
                    noti220 = cli.wait(0, 220)
                    r220 = SliceReader(noti220)
                    self.assertEqual(r220.u16(), peer1_actor)
                    tlen220 = r220.u32()
                    self.assertEqual(r220.take(tlen220), shop_title)
                    self.assertEqual(struct.unpack("<BBHH", r220.take(6)), (1, 0, 783, 267))
                    self.assertEqual(r220.pos, len(noti220))

                    # 玩家 C (peer2) 在开摊后切入该区域，必须自动收到区域内活跃分解机的 NOTI 220 同步包
                    peer2_cli.send(38, struct.pack("<BBHHB", 1, 0, 720, 267, 5))
                    self.assertEqual(peer2_cli.wait(1, 38), b"\x00\x00")
                    noti220_late = peer2_cli.wait(0, 220)
                    self.assertEqual(struct.unpack_from("<H", noti220_late, 0)[0], peer1_actor)

                    # 主角色点击进入 PeerOne 的分解机 (CMD 255) 并付费 500 金币分解一件装备 (CMD 249)
                    cli.send(255, struct.pack("<H", peer1_actor))
                    enter_shop_rep = cli.wait(1, 255)
                    self.assertEqual(enter_shop_rep[0], 1, f"跨玩家进入他人分解商店失败: {enter_shop_rep.hex()}")
                    mach_lv, mach_fee, mach_endur = struct.unpack_from("<BII", enter_shop_rep, 1)
                    self.assertEqual((mach_lv, mach_fee), (1, 500))
                    self.assertGreater(mach_endur, 0)

                    cli.send_chat("//item 18000 1")
                    disj_eq_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 18000)
                    disj_eq_slot = struct.unpack_from("<H", disj_eq_noti, 3)[0]

                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        cli_gold_before = db.execute("SELECT gold FROM characters WHERE character_id=?", (char_id,)).fetchone()[0]
                        peer1_gold_before = db.execute("SELECT gold FROM characters WHERE name=?", ("PeerOneE2E",)).fetchone()[0]

                    cli.send(249, struct.pack("<HHB", peer1_actor, disj_eq_slot, 0))
                    disj_rep = cli.wait(1, 249)
                    self.assertEqual(disj_rep[0], 1, f"跨玩家使用他人分解机分解装备失败: {disj_rep.hex()}")
                    rep_slot, rep_space, rep_rcnt = struct.unpack_from("<HBB", disj_rep, 1)
                    self.assertEqual((rep_slot, rep_space), (disj_eq_slot, 0))
                    self.assertGreaterEqual(rep_rcnt, 1)
                    cli_gold_after, new_endur = struct.unpack_from("<II", disj_rep, 5 + rep_rcnt * 10)
                    self.assertEqual(cli_gold_after, cli_gold_before - 500, "跨玩家分解应精确扣除 500 手续费")
                    self.assertLess(new_endur, mach_endur, "分解后摊主分解机耐久度应扣减")
                    cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                    # 摊主 PeerOne 冲刷队列，必须收到 NOTI 217 收益与磨损同步（金币精确增加 500，耐久同步）
                    peer1_cli.send(37, struct.pack("<HHBH", 783, 267, 5, 100))
                    noti217 = peer1_cli.wait(0, 217)
                    self.assertEqual(len(noti217), 9)
                    n217_ok, seller_gold_now, seller_endur_now = struct.unpack("<BII", noti217)
                    self.assertEqual((n217_ok, seller_gold_now, seller_endur_now), (1, peer1_gold_before + 500, new_endur))

                    # 摊主收摊 (CMD 256) -> 摊主与同区域玩家均收到 NOTI 230 (CLOSE_DISJOINT_STORE)，绝不误发 NOTI 231 (公会改名)
                    peer1_cli.send(256, b"")
                    close_self, close_hist = peer1_cli.wait_with_history(0, 230)
                    self.assertEqual(close_self, struct.pack("<H", peer1_actor))
                    self.assertFalse(any(k == 0 and op == 231 for k, op, _ in close_hist), "Citris2009 收摊绝不能下发 NOTI 231 公会改名通知")

                    cli.send(37, struct.pack("<HHBH", 750, 267, 5, 100))
                    close_area = cli.wait(0, 230)
                    self.assertEqual(close_area, struct.pack("<H", peer1_actor))

                    # 6d-5) 验证达芙妮徽章合成 (Citris CMD 270 -> Reply 270)
                    cli.send_chat("//item 2052 2")
                    emb_noti = cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 2052)
                    emb_slot = struct.unpack_from("<H", emb_noti, 3)[0]
                    cli.send(270, struct.pack("<BHH", 2, emb_slot, emb_slot))
                    emb_rep = cli.wait(1, 270)
                    self.assertEqual(emb_rep[0], 1, f"Citris CMD 270 达芙妮徽章合成失败: {emb_rep.hex()}")
                    self.assertEqual(len(emb_rep), 11)
                    _, out_emb_id, out_emb_cnt = struct.unpack_from("<HII", emb_rep, 1)
                    self.assertGreater(out_emb_id, 0)
                    self.assertEqual(out_emb_cnt, 1)
                    cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                    # 6d-6) 验证 Citris 130 字节快捷键保存 (CMD 211)
                    custom_keys = bytearray()
                    for ki in range(65):
                        custom_keys += struct.pack("<H", (ki + 5) % 130)
                    cli.send(211, struct.pack("<I", 130) + bytes(custom_keys))
                    cli.send_chat("//gold 1")
                    cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                finally:
                    if peer1_cli is not None:
                        peer1_cli.close()
                    if peer2_cli is not None:
                        peer2_cli.close()

                # 6e) 返回角色选择界面创建第 2 个角色，验证 [depend give item] 转职任务（狂战士 809）直接 FINISH_QUEST 不报 error=22
                cli.send(7, b"")
                cli.wait(1, 7)
                char2_name = b"BerserkE2E"
                cli.send(5, b"\x00" + struct.pack("<I", len(char2_name)) + char2_name)
                self.assertEqual(cli.wait(1, 5), b"\x01")
                cli.wait(0, 2, lambda b: b[:1] == b"\x02")

                cli.send(4, b"\x01")
                self.assertEqual(cli.wait(1, 4)[0], 1)
                cli.wait(0, 21)
                # 通过 ESC 退出（GIVEUP_GAME=45）跳过新手教程并验证落库 tutorial_completed=1 + module 30/31
                complete_citris_tutorial(cli, use_giveup=True)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    b_cid, b_tut = db.execute(
                        "SELECT character_id, tutorial_completed FROM characters WHERE name=?",
                        ("BerserkE2E",),
                    ).fetchone()
                    b_mods = {
                        r[0] for r in db.execute(
                            "SELECT module_id FROM character_modules WHERE character_id=?",
                            (b_cid,),
                        ).fetchall()
                    }
                    self.assertEqual(b_tut, 1)
                    self.assertTrue({30, 31}.issubset(b_mods), f"ESC 跳过教程必须同时落库 module 30/31: {b_mods}")

                cli.send_chat("//level 20")
                cli.wait(0, 37)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    lv20_threshold_exp = db.execute(
                        "SELECT exp FROM characters WHERE name=?",
                        ("BerserkE2E",),
                    ).fetchone()[0]
                cli.send_chat("//quest 807")
                cli.wait(1, 36)
                cli.send_chat("//quest 808")
                cli.wait(1, 36)

                # 普通客户端流程接取狂战士终步任务 809 ([depend give item] 3099 1)，不发 CMD 35 直接发 CMD 36 完成
                cli.send(33, struct.pack("<H", 809))
                acc_809 = cli.wait(1, 33)
                self.assertEqual(acc_809[0], 1, f"接取狂战士转职任务 809 失败: {acc_809.hex()}")

                cli.send(36, struct.pack("<HHH", 809, 0, 1))
                fin_809 = cli.wait(1, 36)
                self.assertEqual(fin_809[0], 1, f"提交狂战士转职任务 809 失败（修复前报 error=22）: {fin_809.hex()}")

                # 验证转职完成后自动学习的初始主动技能已正确分配至快捷栏 (slot 0..5)，不再被全部丢进 K 技能面板
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    berserk_cid = db.execute(
                        "SELECT character_id FROM characters WHERE name=?",
                        ("BerserkE2E",),
                    ).fetchone()[0]
                    quick_slots = db.execute(
                        "SELECT slot_index, skill_id, skill_level FROM character_skills "
                        "WHERE character_id=? AND tree_index=0 AND slot_index<6 ORDER BY slot_index",
                        (berserk_cid,),
                    ).fetchall()
                self.assertEqual(
                    [s[0] for s in quick_slots],
                    [0, 1, 2, 3, 4, 5],
                    f"狂战士转职完成后前 6 个自动学习主动技能应填入快捷栏 0..5: got {quick_slots}",
                )

                self.assertFalse(cli.seen_client_gm_activation, "默认不应向客户端下发 DEBUG_COMMAND [1, 0] 导致进图三速暴走")
            finally:
                cli.close()

            # 6e_tut_dc) 验证新手教程中途掉线（仅落库 module 30 未发 31）再次选角自动对齐 tutorial_completed=1，防止双端分叉卡死
            dc_cli = Citris2009Client(citris_port)
            try:
                dc_cli.send(0, b"")
                dc_cli.send(1, b"\x00\x00" + struct.pack("<I", 5) + b"tutdc" + struct.pack("<I", 4) + b"test")
                self.assertEqual(dc_cli.wait(1, 1), LOGIN_OK_BYTES)
                dc_cli.send(5, b"\x00" + struct.pack("<I", 7) + b"TutDcHr")
                self.assertEqual(dc_cli.wait(1, 5), b"\x01")
                dc_cli.wait(0, 2, lambda b: b[:1] == b"\x02")
                dc_cli.send(4, b"\x00")
                self.assertEqual(dc_cli.wait(1, 4)[0], 1)
                dc_cli.wait(0, 21)
                dc_cli.wait(0, 136)
                dc_cli.send(153, struct.pack("<IB", 30, 1))
                self.assertEqual(dc_cli.wait(1, 153)[0], 1)
            finally:
                dc_cli.close()
            time.sleep(0.15)
            dc_relog = Citris2009Client(citris_port)
            try:
                dc_relog.send(0, b"")
                dc_relog.send(1, b"\x00\x00" + struct.pack("<I", 5) + b"tutdc" + struct.pack("<I", 4) + b"test")
                self.assertEqual(dc_relog.wait(1, 1), LOGIN_OK_BYTES)
                dc_relog.send(4, b"\x00")
                self.assertEqual(dc_relog.wait(1, 4)[0], 1)
                _, dc_hist = dc_relog.wait_with_history(0, 21)
                self.assertFalse(any(k == 0 and op == 136 for k, op, _ in dc_hist), "已含 module 30 的断线重连角色应自动对齐并直接进城")
                dc_relog.send(37, struct.pack("<HHBH", 474, 234, 5, 100))
                dc_relog.wait(0, 136)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    dc_tut = db.execute("SELECT tutorial_completed FROM characters WHERE name='TutDcHr'").fetchone()[0]
                    self.assertEqual(dc_tut, 1)
            finally:
                dc_relog.close()

            # 6e_live_bugfix) 实机三项反馈专项回归：
            #   1) 森林教程返回赛丽亚房间后自动接取/交付 Q1016（《与赛丽亚的初次见面》）并防重复接取；
            #   2) 洛兰通关 NOTI 35 结算包字段位序：offset 34=频道加成(>0)、38=师徒(0)、42=宠物(0)；
            #   3) 地下城内交 Q102 升级时 NOTI 37 严格先于 USERINFO(NOTI 2) 且不发送 USERINFO(type=0)，保证触发 LVUP 特效。
            lv1_cli = Citris2009Client(citris_port)
            try:
                lv1_cli.send(0, b"")
                lv1_cli.send(1, b"\x00\x00" + struct.pack("<I", 4) + b"test" + struct.pack("<I", 4) + b"test")
                self.assertEqual(lv1_cli.wait(1, 1), LOGIN_OK_BYTES)
                lv1_name = b"Lv1RegE2E"
                lv1_cli.send(5, b"\x00" + struct.pack("<I", len(lv1_name)) + lv1_name)
                self.assertEqual(lv1_cli.wait(1, 5), b"\x01")
                lv1_cli.wait(0, 2, lambda b: b[:1] == b"\x02")
                lv1_cli.send(4, b"\x02")
                self.assertEqual(lv1_cli.wait(1, 4)[0], 1)
                lv1_cli.wait(0, 21)
                complete_citris_tutorial(lv1_cli)

                # (1) 教程返城后客户端自动接取 Q1016（[exposed by npc] 0）并在赛丽亚处交付领奖
                lv1_cli.send(33, struct.pack("<H", 1016))
                rep_1016_acc = lv1_cli.wait(1, 33)
                self.assertEqual(rep_1016_acc[0], 1, f"教程返城自动接取赛丽亚见面任务 Q1016 失败: {rep_1016_acc.hex()}")
                lv1_cli.send(35, struct.pack("<HB", 1016, 0))
                self.assertEqual(lv1_cli.wait(1, 35)[0], 1)
                lv1_cli.send(36, struct.pack("<HHH", 1016, 0, 1))
                self.assertEqual(lv1_cli.wait(1, 36)[0], 1, "交付 Q1016（与赛丽亚的初次见面）失败")
                lv1_cli.wait(0, 21)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    lv1_cid = db.execute("SELECT character_id FROM characters WHERE name='Lv1RegE2E'").fetchone()[0]
                    done_1016 = db.execute(
                        "SELECT 1 FROM character_completed_quests WHERE character_id=? AND quest_id=1016",
                        (lv1_cid,),
                    ).fetchone()
                    self.assertIsNotNone(done_1016, "Q1016 交付后未写入已完成任务表")
                    q1016_items = dict(db.execute(
                        "SELECT item_key, item_count FROM character_items WHERE character_id=? AND item_key IN (1055, 1004, 18113)",
                        (lv1_cid,),
                    ).fetchall())
                    self.assertEqual(q1016_items.get(1055), 3, f"Q1016 奖励 1055 异常: {q1016_items}")
                    self.assertEqual(q1016_items.get(1004), 3, f"Q1016 奖励 1004 异常: {q1016_items}")
                    self.assertEqual(q1016_items.get(18113), 1, f"Q1016 奖励 18113 异常: {q1016_items}")

                # Q1016 为一次性任务，二次接取必须被拒绝
                lv1_cli.send(33, struct.pack("<H", 1016))
                self.assertEqual(lv1_cli.wait(1, 33)[0], 0, "Q1016 已完成后不应允许重复接取")

                # 接取并完成 Q101 -> 接取 Q102（通关洛兰 577 EXP，足够 1 级升 2 级）
                lv1_cli.send(33, struct.pack("<H", 101))
                self.assertEqual(lv1_cli.wait(1, 33)[0], 1)
                lv1_cli.send(35, struct.pack("<HB", 101, 0))
                self.assertEqual(lv1_cli.wait(1, 35)[0], 1)
                lv1_cli.send(36, struct.pack("<HHH", 101, 0, 1))
                self.assertEqual(lv1_cli.wait(1, 36)[0], 1)
                lv1_cli.wait(0, 21)
                lv1_cli.send(33, struct.pack("<H", 102))
                self.assertEqual(lv1_cli.wait(1, 33)[0], 1)

                # 进入洛兰 (dungeon=1, diff=0) 并清怪至领主房通关
                lv1_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                self.assertEqual(lv1_cli.wait(1, 38), b"\x00\x00")
                lv1_cli.wait(0, 24)
                lv1_cli.send(15, b"")
                lv1_cli.wait(0, 27)
                lv1_cli.send(16, struct.pack("<HBB", 1, 0, 0))
                l_info = lv1_cli.wait(0, 28)
                l_start = lv1_cli.wait(0, 29)
                lx, ly = l_start[0], l_start[1]
                lbx, lby = l_info[4], l_info[5]
                lv1_cli.send(40, b"")
                lv1_cli.wait(0, 30)

                l_visited = {(lx, ly)}
                l_stack = [(lx, ly)]
                while (lx, ly) != (lbx, lby):
                    lv1_cli.send_chat("//killall")
                    cands = sorted(
                        [(lx + dx, ly + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= lx + dx < 8 and 0 <= ly + dy < 8 and (lx + dx, ly + dy) not in l_visited],
                        key=lambda p: abs(p[0] - lbx) + abs(p[1] - lby),
                    )
                    moved_to = None
                    for nx, ny in cands:
                        lv1_cli.send(48, bytes([nx, ny]))
                        deadline_move = time.monotonic() + 10.0
                        while time.monotonic() < deadline_move:
                            pk, po, pb = read_server_packet(lv1_cli.sock)
                            if (pk, po) == (0, 29):
                                moved_to = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48):
                                break
                        if moved_to is not None:
                            break
                    if moved_to is None:
                        l_stack.pop()
                        px, py = l_stack[-1]
                        lv1_cli.send(48, bytes([px, py]))
                        rm = lv1_cli.wait(0, 29)
                        lx, ly = rm[0], rm[1]
                    else:
                        lx, ly = moved_to
                        l_visited.add((lx, ly))
                        l_stack.append((lx, ly))
                    lv1_cli.send(40, b"")
                    lv1_cli.wait(0, 30)
                lv1_cli.send_chat("//killall")
                lv1_cli.wait(0, 31)

                # (2) 校验 NOTI 35 结算包 Citris2009 46B 头部后半段真实字段位序
                lv1_cli.send(49, b"\x64")
                lv1_cli.wait(0, 34)
                lv1_clear = lv1_cli.wait(0, 35)
                base_xp = struct.unpack_from("<I", lv1_clear, 1)[0]
                pcroom_xp = struct.unpack_from("<I", lv1_clear, 30)[0]
                channel_xp = struct.unpack_from("<I", lv1_clear, 34)[0]
                member_xp = struct.unpack_from("<I", lv1_clear, 38)[0]
                creature_xp = struct.unpack_from("<I", lv1_clear, 42)[0]
                self.assertGreater(base_xp, 0, "1 级角色通关洛兰基础经验应大于 0")
                self.assertGreater(channel_xp, 0, f"Citris 频道 10% 经验加成应写入 NOTI 35 offset 34 (Custom Channel): {lv1_clear[:46].hex()}")
                self.assertEqual(member_xp, 0, f"单人无师徒时 NOTI 35 offset 38 (Member) 必须为 0: got {member_xp}")
                self.assertEqual(creature_xp, 0, f"无宠物时 NOTI 35 offset 42 (Creature) 必须为 0: got {creature_xp}")
                self.assertEqual(pcroom_xp, 0, f"无网吧加成时 NOTI 35 offset 30 必须为 0: got {pcroom_xp}")

                # (3) 地下城内交任务 Q102 升级：NOTI 37 必须严格早于 USERINFO(NOTI 2)，且不发 USERINFO(type=0)
                lv1_cli.send(35, struct.pack("<HB", 102, 0))
                self.assertEqual(lv1_cli.wait(1, 35)[0], 1)
                lv1_cli.send(36, struct.pack("<HHH", 102, 0, 1))
                self.assertEqual(lv1_cli.wait(1, 36)[0], 1)
                _, q102_hist = lv1_cli.wait_with_history(0, 21)
                noti37_indices = [idx for idx, (k, op, _) in enumerate(q102_hist) if k == 0 and op == 37]
                noti2_indices = [idx for idx, (k, op, _) in enumerate(q102_hist) if k == 0 and op == 2]
                self.assertTrue(noti37_indices, f"交 Q102 升级后未收到 NOTI 37: {[(k, op) for k, op, _ in q102_hist]}")
                self.assertGreaterEqual(q102_hist[noti37_indices[0]][2][0], 2, "交 Q102 后角色应升至 2 级及以上")
                if noti2_indices:
                    self.assertLess(
                        noti37_indices[0],
                        noti2_indices[0],
                        f"交任务升级时 NOTI 37 必须严格早于 NOTI 2(USERINFO)，否则客户端跳过 LVUP 特效: {[(k, op, b[:1].hex()) for k, op, b in q102_hist]}",
                    )
                self.assertFalse(
                    any(k == 0 and op == 2 and b[:1] == b"\x00" for k, op, b in q102_hist),
                    "地下城内交任务不应下发 USERINFO(type=0) 覆盖角色本地状态",
                )

                lv1_cli.send(45, b"")
                lv1_cli.wait(0, 24)
            finally:
                lv1_cli.close()

            # 6e_bugfix) 综合回归：每日死神邀请函 5 张、商城送礼与契约提取即生效（禁手动使用/禁赠 Sticker=99）、
            # 多附件邮件保留正文、设计图消耗装备合成与装备锁保护、交任务升级自动解虚弱、组队 1P 阵亡过图与人偶杀怪/领主开门
            def connect_and_enter_town(
                port: int,
                acc_bytes: bytes,
                create_role: bytes | None,
                slot_idx: int = 0,
                allow_ext: bool = False,
            ) -> tuple[Citris2009Client, int]:
                c = Citris2009Client(port, allow_extended_noti=allow_ext)
                c.send(0, b"")
                c.send(1, b"\x00\x00" + struct.pack("<I", len(acc_bytes)) + acc_bytes + struct.pack("<I", 4) + b"test")
                self.assertEqual(c.wait(1, 1), LOGIN_OK_BYTES)
                if create_role is not None:
                    c.send(5, b"\x00" + struct.pack("<I", len(create_role)) + create_role)
                    self.assertEqual(c.wait(1, 5), b"\x01")
                    c.wait(0, 2, lambda b: b[:1] == b"\x02")
                c.send(4, bytes([slot_idx]))
                self.assertEqual(c.wait(1, 4)[0], 1)
                ident = c.wait(0, 2, lambda b: b[:1] == b"\x00")
                actor = struct.unpack_from("<H", ident, 3)[0]
                c.wait(0, 21)
                if create_role is not None and port == citris_port:
                    complete_citris_tutorial(c)
                else:
                    c.send(37, struct.pack("<HHBH", 474, 234, 5, 100))
                    c.wait(0, 136)
                c.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                self.assertEqual(c.wait(1, 38), b"\x00\x00")
                c.wait(0, 24)
                return c, actor

            nongm1_cli = None
            nongm2_cli = None
            peer1_hf = None
            peer1_party = None
            weak_cli = None
            try:
                nongm1_cli, nongm1_actor = connect_and_enter_town(citris_port, b"nongm1", b"NonGmOne", 0)
                nongm2_cli, nongm2_actor = connect_and_enter_town(citris_port, b"nongm2", b"NonGmTwo", 0)

                # 触发一次城镇位置包以确保主循环执行完每日道具补给
                nongm1_cli.send(37, struct.pack("<HHBH", 798, 220, 5, 100))
                nongm2_cli.send(37, struct.pack("<HHBH", 796, 220, 5, 100))
                time.sleep(0.15)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    nongm1_acc_id, nongm1_cid = db.execute(
                        "SELECT account_id, character_id FROM characters WHERE name='NonGmOne'"
                    ).fetchone()
                    nongm2_acc_id, nongm2_cid, nongm2_coins_before = db.execute(
                        "SELECT account_id, character_id, revival_coins FROM characters WHERE name='NonGmTwo'"
                    ).fetchone()
                    daily_4183 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=4183",
                        (nongm1_cid,),
                    ).fetchone()
                    self.assertEqual(daily_4183, (5,), f"每日死神的邀请函 (4183) 应自动补发 5 张: {daily_4183}")

                # 1) 非 GM 账号商城送礼（Citris 2009 线格式，DNF.exe 0x00A82AC4，每行不含 payment 字节）：
                # 特惠 Sticker=99 霸王契约 (100043) 禁止赠送；普通达人契约 (100058) + 复活币 (100001) 允许赠送
                rcpt_name = b"NonGmTwo"
                bad_gift = (
                    b"\x01"
                    + struct.pack("<I", len(rcpt_name))
                    + rcpt_name
                    + b"\x01"
                    + struct.pack("<BBI", 0xFF, 0xFF, 100043)
                    + b"\x00\x00"
                )
                nongm1_cli.send(67, bad_gift)
                bad_gift_rep = nongm1_cli.wait(1, 67)
                self.assertEqual(len(bad_gift_rep), 23, f"送礼失败回包应为 23 字节: {bad_gift_rep.hex()}")
                self.assertEqual(bad_gift_rep[0], 0, f"非 GM 不应允许赠送 Sticker=99 特价契约 100043: {bad_gift_rep.hex()}")
                self.assertEqual(bad_gift_rep[2], 1, f"送礼失败回包 mode 字节应为 1: {bad_gift_rep.hex()}")

                ok_gift = (
                    b"\x01"
                    + struct.pack("<I", len(rcpt_name))
                    + rcpt_name
                    + b"\x02"
                    + struct.pack("<BBI", 0xFF, 0xFF, 100058)
                    + b"\x00\x00"
                    + struct.pack("<BBI", 0xFF, 0xFF, 100001)
                    + b"\x00\x00"
                )
                nongm1_cli.send(67, ok_gift)
                gift_rep1, gh1 = nongm1_cli.wait_with_history(1, 67)
                gift_rep2, gh2 = nongm1_cli.wait_with_history(1, 67)
                cera_notis = [b for k, op, b in (gh1 + gh2) if k == 0 and op == 53]
                self.assertEqual((gift_rep1[0], gift_rep1[1]), (1, 1), f"赠送达人契约回包异常: {gift_rep1.hex()}")
                self.assertEqual((gift_rep2[0], gift_rep2[1]), (1, 1), f"赠送复活币回包异常: {gift_rep2.hex()}")
                self.assertEqual(len(gift_rep1), 24, f"非末条成功回包 (1/2) 不应附加 bonusItem: {gift_rep1.hex()}")
                self.assertEqual(len(gift_rep2), 32, f"末条成功回包 (2/2) 必须附加 8 字节 bonusItem: {gift_rep2.hex()}")
                self.assertEqual(
                    gift_rep2[-8:],
                    struct.pack("<II", 0xFFFFFFFF, 0),
                    f"末条成功回包 bonusItem 应为 (-1, 0): {gift_rep2.hex()}",
                )
                self.assertTrue(len(cera_notis) >= 2, f"赠送两件点券商品应收到点券同步 NOTI 53: {cera_notis}")
                self.assertEqual(cera_notis[-1], b"\x01" + struct.pack("<I", 100000 - 3150 - 1400))

                # 1b) Citris 2009 商城单件直购（0x00A891D7，真实实机载荷 105004 宠物饲料 1000 个）、购物车批量购买（2 件）与畸形包防锁 UI
                single_buy = bytes.fromhex("00 01 FF 00 2C 9A 01 00")
                nongm1_cli.send(67, single_buy)
                single_rep, single_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual(len(single_rep), 32, f"单件直购成功回包应为 32 字节: {single_rep.hex()}")
                self.assertEqual((single_rep[0], single_rep[1]), (1, 0), f"单件直购宠物饲料 105004 应成功: {single_rep.hex()}")
                self.assertEqual(struct.unpack_from("<I", single_rep, 6)[0], 105004)
                self.assertEqual(single_rep[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                single_cera = [b for k, op, b in single_hist if k == 0 and op == 53]
                self.assertTrue(single_cera, "单件直购应同步 NOTI 53 点券余额")
                cera_after_single = struct.unpack_from("<I", single_cera[-1], 1)[0]
                self.assertLess(cera_after_single, 100000 - 3150 - 1400)

                cart_buy = (
                    b"\x00\x02"
                    + struct.pack("<BBI", 0xFF, 0x00, 100001)
                    + b"\x00\x00"
                    + struct.pack("<BBI", 0xFF, 0x00, 100001)
                    + b"\x00\x00"
                )
                nongm1_cli.send(67, cart_buy)
                cart_rep1, ch1 = nongm1_cli.wait_with_history(1, 67)
                cart_rep2, ch2 = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual((cart_rep1[0], len(cart_rep1)), (1, 24), f"购物车第 1/2 条回包异常: {cart_rep1.hex()}")
                self.assertEqual((cart_rep2[0], len(cart_rep2)), (1, 32), f"购物车第 2/2 条回包异常: {cart_rep2.hex()}")
                self.assertEqual(cart_rep2[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                cart_cera = [b for k, op, b in (ch1 + ch2) if k == 0 and op == 53]
                self.assertEqual(cart_cera[-1], b"\x01" + struct.pack("<I", cera_after_single - 2800))

                # 畸形 CMD 67 不得被静默吞掉，必须返回 23 字节失败回包解锁客户端弹窗
                nongm1_cli.send(67, b"\x00\x00\x00\x00\x00\x00\x00\x00")
                bad_buy_rep = nongm1_cli.wait(1, 67)
                self.assertEqual((bad_buy_rep[0], bad_buy_rep[2], len(bad_buy_rep)), (0, 0, 23))

                # 1b-2) 阿拉德忍者礼包 (goods=80001542 C款 / 80001541 B款) 含 pinkghosthand 皮肤选属性购买回归：
                #       101580504.equ/101580503.equ 的无效 `<include> \`1\`` 已直接在 runtime/Script.pvf 清除，
                #       服务端亦需完整放行携带全部 9 件装扮（含皮肤选 opt=1 魔伤追加减少 3.5%）的购买与越界 option 校验。
                cera_before_ninja = cera_after_single - 2800
                ninja_c_items = [
                    (101551071, 0),
                    (101561203, 0),
                    (101501229, 0),
                    (101511382, 0),
                    (101541142, 0),
                    (101580504, 1),  # 赤诚忍者健康肤色皮肤 [C款] 选择第 2 项属性（魔伤追加减少 3.5%）
                    (101570945, 0),
                    (101521016, 0),
                    (101530979, 0),
                ]
                ninja_c_buy = (
                    b"\x00\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001542, len(ninja_c_items))
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in ninja_c_items)
                    + b"\x00"
                )
                nongm1_cli.send(67, ninja_c_buy)
                ninja_rep, ninja_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual((ninja_rep[0], ninja_rep[1], len(ninja_rep)), (1, 0, 24 + 9 * 8 + 8), f"阿拉德忍者礼包 C款购买失败: {ninja_rep.hex()}")
                self.assertEqual(struct.unpack_from("<II", ninja_rep, 2), (4, 80001542))
                self.assertEqual(struct.unpack_from("<H", ninja_rep, 22)[0], 9)
                self.assertEqual(ninja_rep[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                ninja_cera = [b for k, op, b in ninja_hist if k == 0 and op == 53]
                self.assertTrue(ninja_cera, "购买阿拉德忍者礼包 C款应同步 NOTI 53 点券余额")
                cera_after_ninja = cera_before_ninja - 34900
                self.assertEqual(ninja_cera[-1], b"\x01" + struct.pack("<I", cera_after_ninja))

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    ninja_avatars = dict(
                        db.execute(
                            "SELECT item_key, durability FROM character_items WHERE character_id=? AND item_space=1 AND item_key BETWEEN 101501229 AND 101580504",
                            (nongm1_cid,),
                        ).fetchall()
                    )
                for eq_id, opt_idx in ninja_c_items:
                    self.assertEqual(ninja_avatars.get(eq_id), opt_idx, f"忍者礼包装扮 {eq_id} 属性/到账校验失败: {ninja_avatars}")

                # 负向校验：忍者礼包 B款皮肤 101580503 仅 2 项属性 (0/1)，传入越界 option=2 必须被服务端拒绝且不扣点券
                ninja_b_items = [
                    (101551070, 0),
                    (101561202, 0),
                    (101501228, 0),
                    (101511381, 0),
                    (101541141, 0),
                    (101580503, 2),
                    (101570944, 0),
                    (101521015, 0),
                    (101530978, 0),
                ]
                ninja_b_bad = (
                    b"\x00\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001541, len(ninja_b_items))
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in ninja_b_items)
                    + b"\x00"
                )
                nongm1_cli.send(67, ninja_b_bad)
                ninja_b_rep = nongm1_cli.wait(1, 67)
                self.assertEqual((ninja_b_rep[0], ninja_b_rep[2], len(ninja_b_rep)), (0, 0, 23), f"越界皮肤属性不应允许购买: {ninja_b_rep.hex()}")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(db.execute("SELECT cera FROM accounts WHERE account_id=?", (nongm1_acc_id,)).fetchone()[0], cera_after_ninja)

                # 收件人 NonGmTwo 打开邮箱并提取契约与复活币附件：必须在提取瞬间自动激活契约 (NOTI 66) / 增加复活币，绝不进入背包
                nongm2_cli.send(99, b"")
                nongm2_cli.wait(0, 97)
                self.assertEqual(nongm2_cli.wait(1, 99)[0], 1)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    gift_mails = dict(
                        db.execute(
                            "SELECT item, id FROM character_mail WHERE character_id=? AND claimed=0 AND item IN (44, 1)",
                            (nongm2_cid,),
                        ).fetchall()
                    )
                self.assertIn(44, gift_mails, "收件人邮箱未收到赠送的达人契约 (item=44)")
                self.assertIn(1, gift_mails, "收件人邮箱未收到赠送的复活币 (item=1)")

                nongm2_cli.send(98, struct.pack("<I", gift_mails[44]))
                claim_44_rep, claim_44_hist = nongm2_cli.wait_with_history(1, 98)
                self.assertEqual(claim_44_rep, b"\x01" + struct.pack("<I", gift_mails[44]))
                self.assertTrue(
                    any(k == 0 and op == 66 for k, op, _ in claim_44_hist),
                    f"提取契约附件瞬间必须自动激活并推送 NOTI 66 (PREMIUM): {claim_44_hist}",
                )

                nongm2_cli.send(98, struct.pack("<I", gift_mails[1]))
                claim_1_rep = nongm2_cli.wait(1, 98)
                self.assertEqual(claim_1_rep, b"\x01" + struct.pack("<I", gift_mails[1]))

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    bag_44 = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_key=44",
                        (nongm2_cid,),
                    ).fetchone()[0]
                    bag_1 = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND slot_index>=3 AND item_key=1",
                        (nongm2_cid,),
                    ).fetchone()[0]
                    prem_rows = db.execute(
                        "SELECT expires_at FROM account_premiums WHERE account_id=?",
                        (nongm2_acc_id,),
                    ).fetchall()
                    nongm2_coins_after = db.execute(
                        "SELECT revival_coins FROM characters WHERE character_id=?",
                        (nongm2_cid,),
                    ).fetchone()[0]
                    self.assertEqual(bag_44, 0, "原版契约道具在提取瞬间自动生效，绝不能进入角色背包")
                    self.assertEqual(bag_1, 0, "提取赠送复活币应直接入账复活币余额，不进普通背包槽位")
                    self.assertTrue(any(r[0] > int(time.time()) + 86400 for r in prem_rows), f"收件人账号契约时长未生效: {prem_rows}")
                    self.assertEqual(nongm2_coins_after, nongm2_coins_before + 10, "收件人提取复活币附件后余额未增加 10")

                # 1b-3) 重复商品号 80001521 拆分及失效商品 100022 下架回归（均已在 runtime/Script.pvf 直接修正，不再依赖 DLL/服务端特判；使用 NonGmTwo 初始 100,000 点券，避免影响后续 NonGmOne 契约测试）：
                #       - 原撞号 row#301 (2006 圣诞礼包 A 款 [鬼剑士] itemId=100005013) 在 PVF 直接映射为 80001558（8 件装扮）
                #       - 保留 row#385 (2012 万圣节惊魂礼包 A 款 [男枪手] itemId=2660780) 为 80001521（9 件男枪手装扮）
                #       - 验证已从 PVF [premium] 移除的失效商品 goodsId=100022 被服务端直接识别为未知商品 (error=21)
                nongm2_cli.send(67, struct.pack("<BBBBII", 0, 1, 0xFF, 0xFF, 100022, 0)[:8])
                removed_100022_rep = nongm2_cli.wait(1, 67)
                self.assertEqual((removed_100022_rep[0], removed_100022_rep[1], len(removed_100022_rep)), (0, 21, 23), f"已从 PVF 下架的 goodsId=100022 应返回 error=21: {removed_100022_rep.hex()}")
                remap_sm_items = [
                    (39520, 1),
                    (39081, 0),
                    (39865, 2),
                    (40261, 1),
                    (40730, 3),
                    (41129, 2),
                    (41464, 4),
                    (41905, 1),
                ]
                remap_sm_buy = (
                    b"\x00\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001558, len(remap_sm_items))
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in remap_sm_items)
                    + b"\x00"
                )
                nongm2_cli.send(67, remap_sm_buy)
                remap_sm_rep, remap_sm_hist = nongm2_cli.wait_with_history(1, 67)
                self.assertEqual((remap_sm_rep[0], remap_sm_rep[1], len(remap_sm_rep)), (1, 0, 24 + 8 * 8 + 8), f"重映射礼包 80001558 购买失败: {remap_sm_rep.hex()}")
                self.assertEqual(struct.unpack_from("<II", remap_sm_rep, 2), (4, 80001558))
                self.assertEqual(struct.unpack_from("<H", remap_sm_rep, 22)[0], 8)
                self.assertEqual(remap_sm_rep[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                remap_sm_cera = [b for k, op, b in remap_sm_hist if k == 0 and op == 53]
                self.assertTrue(remap_sm_cera)
                self.assertEqual(remap_sm_cera[-1], b"\x01" + struct.pack("<I", 100000 - 34900))

                horror_gn_items = [
                    (104550411, 0),
                    (104560581, 1),
                    (104570368, 2),
                    (104520401, 3),
                    (104500599, 5),
                    (104510599, 2),
                    (104530376, 4),
                    (104540547, 1),
                    (104580088, 1),
                ]
                horror_gn_buy = (
                    b"\x00\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001521, len(horror_gn_items))
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in horror_gn_items)
                    + b"\x00"
                )
                nongm2_cli.send(67, horror_gn_buy)
                horror_gn_rep, horror_gn_hist = nongm2_cli.wait_with_history(1, 67)
                self.assertEqual((horror_gn_rep[0], horror_gn_rep[1], len(horror_gn_rep)), (1, 0, 24 + 9 * 8 + 8), f"原号 80001521 男枪手惊魂礼包购买失败: {horror_gn_rep.hex()}")
                self.assertEqual(struct.unpack_from("<II", horror_gn_rep, 2), (4, 80001521))
                self.assertEqual(struct.unpack_from("<H", horror_gn_rep, 22)[0], 9)
                self.assertEqual(horror_gn_rep[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                horror_gn_cera = [b for k, op, b in horror_gn_hist if k == 0 and op == 53]
                self.assertTrue(horror_gn_cera)
                self.assertEqual(horror_gn_cera[-1], b"\x01" + struct.pack("<I", 100000 - 34900 - 34900))

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    nongm2_avatars = dict(
                        db.execute(
                            "SELECT item_key, durability FROM character_items WHERE character_id=? AND item_space=1",
                            (nongm2_cid,),
                        ).fetchall()
                    )
                for eq_id, opt_idx in remap_sm_items + horror_gn_items:
                    self.assertEqual(nongm2_avatars.get(eq_id), opt_idx, f"重映射/男枪手礼包装扮 {eq_id} 属性/到账校验失败: {nongm2_avatars}")

                # 1b-4) 跨职业全量礼包赠送与嵌套子礼包展开回归（goods=80001044 木偶剧团礼包 112 -> 113，19,800 点券）：
                #       先验证越界 option=99 赠送必须被拒绝且不扣点券，再正常赠送给 NonGmOne 并验证邮件投递与提取入装扮栏。
                rcpt_nongm1 = b"NonGmOne"
                puppet_bad_gift = (
                    b"\x01"
                    + struct.pack("<I", len(rcpt_nongm1))
                    + rcpt_nongm1
                    + b"\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001044, 5)
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in [(39154, 99), (40801, 0), (41199, 0), (41973, 0), (41525, 0)])
                    + b"\x00"
                )
                nongm2_cli.send(67, puppet_bad_gift)
                puppet_bad_rep = nongm2_cli.wait(1, 67)
                self.assertEqual((puppet_bad_rep[0], puppet_bad_rep[2], len(puppet_bad_rep)), (0, 1, 23), f"越界属性礼包赠送应被拒绝: {puppet_bad_rep.hex()}")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(db.execute("SELECT cera FROM accounts WHERE account_id=?", (nongm2_acc_id,)).fetchone()[0], 100000 - 34900 - 34900)

                puppet_items = [
                    (39154, 1),
                    (40801, 2),
                    (41199, 1),
                    (41973, 3),
                    (41525, 0),
                ]
                puppet_ok_gift = (
                    b"\x01"
                    + struct.pack("<I", len(rcpt_nongm1))
                    + rcpt_nongm1
                    + b"\x01"
                    + struct.pack("<BBIB", 0xFF, 0x00, 80001044, len(puppet_items))
                    + b"".join(struct.pack("<IB", eq_id, opt_idx) for eq_id, opt_idx in puppet_items)
                    + b"\x00"
                )
                nongm2_cli.send(67, puppet_ok_gift)
                puppet_ok_rep, puppet_ok_hist = nongm2_cli.wait_with_history(1, 67)
                self.assertEqual((puppet_ok_rep[0], puppet_ok_rep[1], len(puppet_ok_rep)), (1, 1, 32), f"嵌套礼包 80001044 赠送失败: {puppet_ok_rep.hex()}")
                self.assertEqual(struct.unpack_from("<II", puppet_ok_rep, 2), (4, 80001044))
                self.assertEqual(struct.unpack_from("<H", puppet_ok_rep, 22)[0], 0)
                self.assertEqual(puppet_ok_rep[-8:], struct.pack("<II", 0xFFFFFFFF, 0))
                puppet_cera = [b for k, op, b in puppet_ok_hist if k == 0 and op == 53]
                self.assertTrue(puppet_cera)
                self.assertEqual(puppet_cera[-1], b"\x01" + struct.pack("<I", 100000 - 34900 - 34900 - 19800))

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    gift_avatar_mails = {
                        row[0]: (row[1], row[2], row[3])
                        for row in db.execute(
                            "SELECT item, id, space, durability FROM character_mail WHERE character_id=? AND claimed=0 AND item IN (39154, 40801, 41199, 41973, 41525)",
                            (nongm1_cid,),
                        ).fetchall()
                    }
                self.assertEqual(len(gift_avatar_mails), 5, f"收件人应收到嵌套礼包拆包后的 5 封独立装扮邮件: {gift_avatar_mails}")
                for eq_id, opt_idx in puppet_items:
                    mail_id_av, mail_space_av, mail_dur_av = gift_avatar_mails[eq_id]
                    self.assertEqual((mail_space_av, mail_dur_av), (1, opt_idx), f"赠送礼包装扮 {eq_id} 邮件附件空间或属性异常")

                nongm1_cli.send(99, b"")
                nongm1_cli.wait(0, 97)
                self.assertEqual(nongm1_cli.wait(1, 99)[0], 1)

                mail_39154 = gift_avatar_mails[39154][0]
                nongm1_cli.send(98, struct.pack("<I", mail_39154))
                self.assertEqual(nongm1_cli.wait(1, 98), b"\x01" + struct.pack("<I", mail_39154))
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    claimed_39154 = db.execute(
                        "SELECT durability FROM character_items WHERE character_id=? AND item_space=1 AND item_key=39154",
                        (nongm1_cid,),
                    ).fetchone()
                self.assertEqual(claimed_39154, (1,), f"提取赠送礼包装扮 39154 后耐久(属性索引)应为 1: {claimed_39154}")

                # 1c) Citris 2009 聊天 (NOTI 12)、系统聊天 (NOTI 12 type=0)、私聊 (CMD 17 无 recipientGroup -> NOTI 65)
                #     与宠物台词 (CMD 132 -> NOTI 131) 协议回归：必须剥离偏移 3 的 serverGroup 字节（7B 头 + 原文），
                #     避免 DNF.exe 0x00427114 / 0x004272F2 误读 length >= 256 并显示“信息长度有误”，同时原样透传 GBK/CP949 字节。
                for label, raw_msg in (
                    ("GBK 中文", "发放afafa".encode("gbk")),
                    ("CP949 韩文", "안녕하세요".encode("cp949")),
                ):
                    nongm1_cli.send(17, struct.pack("<BHII", 3, nongm1_actor, 0, len(raw_msg)) + raw_msg)
                    expected_noti12 = struct.pack("<BHI", 3, nongm1_actor, len(raw_msg)) + raw_msg
                    got_self_12 = nongm1_cli.wait(0, 12)
                    got_peer_12 = nongm2_cli.wait(0, 12)
                    self.assertEqual(got_self_12, expected_noti12, f"{label}普通聊天自收 NOTI 12 错位: {got_self_12.hex()}")
                    self.assertEqual(got_peer_12, expected_noti12, f"{label}普通聊天广播 NOTI 12 错位: {got_peer_12.hex()}")

                # 非 GM 触发 sendChat(0, "GM permission denied.") -> 系统消息 NOTI 12 同样必须为 7B 头
                nongm1_cli.send_chat("//cera 1")
                sys_msg = b"GM permission denied."
                sys_noti12 = nongm1_cli.wait(0, 12, lambda b: b[:1] == b"\x00")
                self.assertEqual(
                    sys_noti12,
                    struct.pack("<BHI", 0, 0, len(sys_msg)) + sys_msg,
                    f"系统聊天 NOTI 12 错位: {sys_noti12.hex()}",
                )

                # 私聊 (type=1 / type=33) 不带末尾 u8 recipientGroup（含刚好 32B 无 AES 填充的边界包）
                for p_type, p_msg in (
                    (1, "你好priv".encode("gbk")),
                    (33, b"123456789"),  # 11 + 9 + 4 + 8 = 32B 精确对齐边界
                ):
                    rcpt_b = b"NonGmTwo"
                    priv_payload = (
                        struct.pack("<BHII", p_type, 0, 0, len(p_msg))
                        + p_msg
                        + struct.pack("<I", len(rcpt_b))
                        + rcpt_b
                    )
                    nongm1_cli.send(17, priv_payload)
                    got_65 = nongm2_cli.wait(0, 65)
                    expected_65 = (
                        bytes([p_type, 0])
                        + struct.pack("<I", len(b"NonGmOne"))
                        + b"NonGmOne"
                        + struct.pack("<I", len(p_msg))
                        + p_msg
                    )
                    self.assertEqual(got_65, expected_65, f"私聊 type={p_type} NOTI 65 异常: {got_65.hex()}")

                # 宠物脚本台词 (CMD 132 -> NOTI 131)：临时装配存活宠物，验证 GBK/CP949 台词 7B 头零错位后清理
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    cur = db.execute(
                        "INSERT INTO character_creatures(character_id, item_key, experience, level, stomach, name, no_charge) "
                        "VALUES(?, 63000, 0, 1, 100, 'TestPet', 0)",
                        (nongm1_cid,),
                    )
                    temp_pet_uid = cur.lastrowid
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count, creature_uid) "
                        "VALUES(?, 3, 19, 63000, 1, ?)",
                        (nongm1_cid, temp_pet_uid),
                    )
                    db.commit()
                try:
                    for pet_label, pet_msg in (
                        ("宠物 GBK", "主人加油!".encode("gbk")),
                        ("宠物 CP949", "주인님화이팅".encode("cp949")),
                    ):
                        nongm1_cli.send(132, struct.pack("<BHII", 3, 0, nongm1_actor, len(pet_msg)) + pet_msg)
                        expected_131 = struct.pack("<BHI", 3, nongm1_actor, len(pet_msg)) + pet_msg
                        got_self_131 = nongm1_cli.wait(0, 131)
                        got_peer_131 = nongm2_cli.wait(0, 131)
                        self.assertEqual(got_self_131, expected_131, f"{pet_label}自收 NOTI 131 错位: {got_self_131.hex()}")
                        self.assertEqual(got_peer_131, expected_131, f"{pet_label}广播 NOTI 131 错位: {got_peer_131.hex()}")
                finally:
                    with closing(sqlite3.connect(db_file, timeout=10)) as db:
                        db.execute("DELETE FROM character_items WHERE character_id=? AND item_space=3 AND slot_index=19 AND creature_uid=?", (nongm1_cid, temp_pet_uid))
                        db.execute("DELETE FROM character_creatures WHERE creature_uid=?", (temp_pet_uid,))
                        db.commit()

                # 1d) 遗忘之契约（goods=100168 30天 / 100166 1天）+ 技能风格固定券（goods=100167）+ CMD 223 免费洗点 + 到期自动还原
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cera_before_lethe = db.execute("SELECT cera FROM accounts WHERE account_id=?", (nongm1_acc_id,)).fetchone()[0]

                # 未开通遗忘之契约时：CMD 223 返回 [0, 3]，购买固定券 100167 失败且绝不扣点券
                nongm1_cli.send(223, b"\x01")
                self.assertEqual(nongm1_cli.wait(1, 223), b"\x00\x03", "未开通遗忘之契约时 CMD 223 必须返回 error=3")
                nongm1_cli.send(67, struct.pack("<BBBBII", 0, 1, 0xFF, 0, 100167, 0)[:8])
                dec_fail = nongm1_cli.wait(1, 67)
                self.assertEqual((dec_fail[0], len(dec_fail)), (0, 23), f"未开通遗忘之契约购买固定券应失败: {dec_fail.hex()}")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(db.execute("SELECT cera FROM accounts WHERE account_id=?", (nongm1_acc_id,)).fetchone()[0], cera_before_lethe)

                # 购买遗忘之契约 (30天) goods=100168（真实报错载荷 00 01 FF 00 48 87 01 00）
                nongm1_cli.send(67, bytes.fromhex("00 01 FF 00 48 87 01 00"))
                lethe30_rep, lethe30_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual((lethe30_rep[0], len(lethe30_rep)), (1, 32), f"购买遗忘之契约(30天)失败: {lethe30_rep.hex()}")
                self.assertEqual(struct.unpack_from("<I", lethe30_rep, 6)[0], 100168)
                prem33 = [b for k, op, b in lethe30_hist if k == 0 and op == 66 and len(b) == 7 and b[2] == 33]
                self.assertTrue(prem33 and struct.unpack_from("<I", prem33[-1], 3)[0] > 29 * 86400, f"缺少遗忘之契约 NOTI 66: {lethe30_hist}")
                self.assertIn((0, 194, b"\x02"), lethe30_hist, f"首次激活遗忘之契约应推送 NOTI 194 [2]: {lethe30_hist}")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    snap_row_1 = db.execute(
                        "SELECT sp, skills_blob, saved_at FROM character_lethe_snapshots WHERE character_id=?",
                        (nongm1_cid,),
                    ).fetchone()
                    self.assertIsNotNone(snap_row_1, "购买遗忘之契约后未保存角色技能快照")

                # 契约期内续费遗忘之契约 (1天) goods=100166：时长叠加且不得覆盖原快照、不重发 NOTI 194 [2]
                nongm1_cli.send(67, struct.pack("<BBBBI", 0, 1, 0xFF, 0, 100166))
                lethe1_rep, lethe1_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual((lethe1_rep[0], len(lethe1_rep)), (1, 32), f"续费遗忘之契约(1天)失败: {lethe1_rep.hex()}")
                prem33_ext = [b for k, op, b in lethe1_hist if k == 0 and op == 66 and len(b) == 7 and b[2] == 33]
                self.assertTrue(prem33_ext and struct.unpack_from("<I", prem33_ext[-1], 3)[0] > 30 * 86400)
                self.assertNotIn((0, 194, b"\x02"), lethe1_hist, "续费遗忘之契约不应覆盖快照或重发 NOTI 194 [2]")

                # 契约期内 CMD 223 免费初始化技能
                nongm1_cli.send(223, b"\x01")
                reset_rep, reset_hist = nongm1_cli.wait_with_history(1, 223)
                self.assertEqual(reset_rep, b"\x01", f"遗忘之契约期内 CMD 223 洗点失败: {reset_rep.hex()}")
                self.assertTrue(any(k == 0 and op == 19 for k, op, _ in reset_hist), "CMD 223 洗点后应同步 NOTI 19 技能列表")

                # 购买技能风格固定券 goods=100167：提前结束契约、清除快照
                nongm1_cli.send(67, struct.pack("<BBBBI", 0, 1, 0xFF, 0, 100167))
                dec_ok, dec_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertEqual((dec_ok[0], len(dec_ok)), (1, 32), f"契约期内购买固定券失败: {dec_ok.hex()}")
                self.assertTrue(
                    any(k == 0 and op == 66 and len(b) == 7 and b[2] == 33 and struct.unpack_from("<I", b, 3)[0] == 0 for k, op, b in dec_hist),
                    f"固定券应推送 NOTI 66 (kind=33, sec=0): {dec_hist}",
                )
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertIsNone(db.execute("SELECT 1 FROM character_lethe_snapshots WHERE character_id=?", (nongm1_cid,)).fetchone())
                nongm1_cli.send(223, b"\x01")
                self.assertEqual(nongm1_cli.wait(1, 223), b"\x00\x03", "固定券终止契约后 CMD 223 应恢复拒绝")

                # 自然到期自动还原验证：再买 1 天契约 -> 修改当前 SP/技能 -> 过期 -> 买 1 复活币触发 syncPremiums -> 还原快照并推送 NOTI 194 [1]
                nongm1_cli.send(67, struct.pack("<BBBBI", 0, 1, 0xFF, 0, 100166))
                self.assertEqual(nongm1_cli.wait(1, 67)[0], 1)
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    orig_sp = db.execute("SELECT skill_points FROM characters WHERE character_id=?", (nongm1_cid,)).fetchone()[0]
                    orig_skills = db.execute(
                        "SELECT tree_index, slot_index, skill_id, skill_level FROM character_skills WHERE character_id=? ORDER BY tree_index, slot_index",
                        (nongm1_cid,),
                    ).fetchall()
                    db.execute("UPDATE characters SET skill_points=7 WHERE character_id=?", (nongm1_cid,))
                    db.execute("DELETE FROM character_skills WHERE character_id=?", (nongm1_cid,))
                    db.execute("UPDATE account_premiums SET expires_at=1 WHERE account_id=? AND service_id=33", (nongm1_acc_id,))
                    db.commit()
                # 购买霸王契约 1 天触发 syncPremiums(true) 验证自动还原 + NOTI 194 [1]
                nongm1_cli.send(67, struct.pack("<BBBBI", 0, 1, 0xFF, 0, 100039))
                _, exp_hist = nongm1_cli.wait_with_history(1, 67)
                self.assertIn((0, 194, b"\x01"), exp_hist, f"遗忘之契约到期未推送 NOTI 194 [1]: {exp_hist}")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    restored_sp = db.execute("SELECT skill_points FROM characters WHERE character_id=?", (nongm1_cid,)).fetchone()[0]
                    restored_skills = db.execute(
                        "SELECT tree_index, slot_index, skill_id, skill_level FROM character_skills WHERE character_id=? ORDER BY tree_index, slot_index",
                        (nongm1_cid,),
                    ).fetchall()
                    self.assertEqual(restored_sp, orig_sp, "遗忘之契约到期未还原原始 SP")
                    self.assertEqual(restored_skills, orig_skills, "遗忘之契约到期未还原原始技能列表")
                    self.assertIsNone(db.execute("SELECT 1 FROM character_lethe_snapshots WHERE character_id=?", (nongm1_cid,)).fetchone())

                nongm2_cli.close()
                nongm2_cli = None

                # 2) 验证契约放入背包后禁止右键手动使用 (CMD 47)、设计图消耗非堆叠装备合成 (CMD 27) + 装备锁保护 (CMD 286)、多附件邮件保留正文 (CMD 298)
                peer1_hf, peer1_hf_actor = connect_and_enter_town(hf_port, b"peer1", None, 0, allow_ext=True)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    peer1_cid = db.execute("SELECT character_id FROM characters WHERE name='PeerOneE2E'").fetchone()[0]

                # 验证 HF2009 (17001) 韩文聊天 NOTI 12 同样剥离 serverGroup 且 CP949 频道喇叭 NOTI 130 原样透传
                ko_chat = "한글채팅테스트".encode("cp949")
                peer1_hf.send(17, struct.pack("<BHII", 3, peer1_hf_actor, 0, len(ko_chat)) + ko_chat)
                hf_noti12 = peer1_hf.wait(0, 12)
                self.assertEqual(
                    hf_noti12,
                    struct.pack("<BHI", 3, peer1_hf_actor, len(ko_chat)) + ko_chat,
                    f"HF2009 韩文普通聊天 NOTI 12 错位: {hf_noti12.hex()}",
                )
                peer1_hf.send_chat("//item 37 1")
                mega_item_noti = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 37)
                mega_slot = struct.unpack_from("<H", mega_item_noti, 3)[0]
                ko_mega = "확성기테스트!".encode("cp949")
                peer1_hf.send(17, struct.pack("<BHII", 14, 0, mega_slot, len(ko_mega)) + ko_mega)
                mega_noti130 = peer1_hf.wait(0, 130)
                sender_len = struct.unpack_from("<I", mega_noti130, 4)[0]
                mega_text_off = 8 + sender_len
                mega_text_len = struct.unpack_from("<I", mega_noti130, mega_text_off)[0]
                self.assertEqual(
                    mega_noti130[mega_text_off + 4 : mega_text_off + 4 + mega_text_len],
                    ko_mega,
                    f"频道喇叭 NOTI 130 未原样透传 CP949 韩文字节: {mega_noti130.hex()}",
                )

                peer1_hf.send_chat("//item 44 1")
                noti_44 = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 44)
                slot_44 = struct.unpack_from("<H", noti_44, 3)[0]
                peer1_hf.send(47, struct.pack("<HBI", slot_44, 0, 44))
                use_44_rep = peer1_hf.wait(1, 47)
                self.assertEqual(use_44_rep[0], 0, f"契约道具绝不允许通过 USE_STACKABLE 手动右键使用: {use_44_rep.hex()}")

                peer1_hf.send_chat("//item 5200 1")
                rcp_noti = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 5200)
                rcp_slot = struct.unpack_from("<H", rcp_noti, 3)[0]
                for mat_id, mat_cnt in ((3037, 500), (3024, 1), (3029, 16), (3047, 4)):
                    peer1_hf.send_chat(f"//item {mat_id} {mat_cnt}")
                    peer1_hf.wait(0, 14, lambda b, m=mat_id: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == m)

                peer1_hf.send_chat("//item 27014 1")
                eq1_noti = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 27014)
                eq1_slot = struct.unpack_from("<H", eq1_noti, 3)[0]

                # 给唯一的材料装备 27014 加锁 -> 设计图合成必须拒绝消耗已锁装备
                peer1_hf.send(286, struct.pack("<BH", 0, eq1_slot))
                self.assertEqual(peer1_hf.wait(1, 286)[0], 1, "给材料装备 27014 加锁失败")

                peer1_hf.send(27, struct.pack("<IBH", rcp_slot, 0, 1))
                comp_locked_rep = peer1_hf.wait(1, 27)
                self.assertEqual(comp_locked_rep[0], 0, f"材料装备全部处于锁定状态时设计图合成必须拒绝: {comp_locked_rep.hex()}")

                # 再发放第 2 把未加锁的 27014 -> 设计图 5200 合成成功产出 27020，且已加锁槽位 eq1_slot 完好保留
                peer1_hf.send_chat("//item 27014 1")
                peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 27014)
                peer1_hf.send(27, struct.pack("<IBH", rcp_slot, 0, 1))
                comp_ok_rep = peer1_hf.wait(1, 27)
                self.assertEqual(comp_ok_rep[0], 1, f"含非堆叠背包装备材料的设计图 5200 合成失败: {comp_ok_rep.hex()}")
                peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    crafted_27020 = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=27020",
                        (peer1_cid,),
                    ).fetchone()[0]
                    locked_still_there = db.execute(
                        "SELECT item_key FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=?",
                        (peer1_cid, eq1_slot),
                    ).fetchone()
                    self.assertEqual(crafted_27020, 1, "设计图 5200 合成产物 27020 未生成")
                    self.assertEqual(locked_still_there, (27014,), "设计图合成不应误消耗已加锁的那把 27014")

                # 多附件玩家寄信 (CMD 298)：拆分投递的每封邮件均须保留正文
                peer1_hf.send_chat("//gold 50000")
                peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00")
                peer1_hf.send_chat("//item 3035 2")
                m1_noti = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3035)
                m1_slot = struct.unpack_from("<H", m1_noti, 3)[0]
                peer1_hf.send_chat("//item 3029 2")
                m2_noti = peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3029)
                m2_slot = struct.unpack_from("<H", m2_noti, 3)[0]

                rcpt_one = b"NonGmOne"
                mail_text = b"CitrisMultiBodyPreserved"
                multi_mail_payload = (
                    struct.pack("<I", len(rcpt_one))
                    + rcpt_one
                    + struct.pack("<IB", 0, 2)
                    + struct.pack("<BHII", 0, m1_slot, 3035, 1)
                    + struct.pack("<BHII", 0, m2_slot, 3029, 1)
                    + struct.pack("<I", len(mail_text))
                    + mail_text
                    + struct.pack("<I", 0)
                )
                peer1_hf.send(298, multi_mail_payload)
                self.assertEqual(peer1_hf.wait(1, 298), b"\x01", "多附件寄信 CMD 298 失败")
                peer1_hf.wait(0, 14, lambda b: b[:1] == b"\x00")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    split_bodies = [
                        r[0]
                        for r in db.execute(
                            "SELECT body FROM character_mail WHERE character_id=? AND sender='PeerOneE2E' ORDER BY id",
                            (nongm1_cid,),
                        ).fetchall()
                    ]
                    self.assertEqual(
                        split_bodies,
                        ["CitrisMultiBodyPreserved", "CitrisMultiBodyPreserved"],
                        f"多附件邮件拆分后每封信必须完整保留正文: {split_bodies}",
                    )

                peer1_hf.close()
                peer1_hf = None

                # 3) 验证城镇/副本虚弱状态升级：必须严格遵循 NOTI 37 -> NOTI 4([100]) -> NOTI 2(status=1 且 Stamina=100)
                def assert_weak_levelup_pkts(pkts: list[tuple[int, int, bytes]], label: str, allow_status0: bool) -> None:
                    n37 = [i for i, (k, op, _) in enumerate(pkts) if (k, op) == (0, 37)]
                    n4 = [i for i, (k, op, b) in enumerate(pkts) if (k, op) == (0, 4) and b == b"\x64"]
                    n2_s0 = [i for i, (k, op, b) in enumerate(pkts) if (k, op) == (0, 2) and b[:1] == b"\x00"]
                    n2_s1 = [i for i, (k, op, b) in enumerate(pkts) if (k, op) == (0, 2) and b[:1] == b"\x01"]
                    self.assertTrue(n37, f"{label}: 未收到 NOTI 37: {[(k, op) for k, op, _ in pkts]}")
                    self.assertTrue(n4, f"{label}: 未收到 NOTI 4 ([100]): {[(k, op, b.hex()) for k, op, b in pkts if k == 0 and op in (4, 33)]}")
                    self.assertTrue(n2_s1, f"{label}: 未收到 NOTI 2 (status=1): {[(k, op, b[:1].hex()) for k, op, b in pkts if k == 0 and op == 2]}")
                    if not allow_status0:
                        self.assertFalse(n2_s0, f"{label}: 副本内升级不应下发 NOTI 2 (status=0): {n2_s0}")
                    if n2_s0:
                        self.assertLess(n37[0], n2_s0[0], f"{label}: NOTI 37 必须早于 NOTI 2 (status=0)，否则客户端跳过升级回血标记")
                    self.assertLess(n37[0], n4[0], f"{label}: NOTI 37 必须早于 NOTI 4 ([100])")
                    self.assertLess(n4[0], n2_s1[-1], f"{label}: NOTI 4 ([100]) 必须早于最终 NOTI 2 (status=1)")
                    stats_pkt = pkts[n2_s1[-1]][2]
                    self.assertGreaterEqual(len(stats_pkt), 96, f"{label}: NOTI 2 (status=1) 长度异常: {len(stats_pkt)}")
                    stats_len = struct.unpack_from("<I", stats_pkt, 9)[0]
                    self.assertEqual(stats_len, 83, f"{label}: NOTI 2 (status=1) stats 长度应为 83: got {stats_len}")
                    self.assertEqual(stats_pkt[13 + 82], 100, f"{label}: NOTI 2 (status=1) 携带的 Stamina 必须已恢复为 100")

                weak_cli, _ = connect_and_enter_town(citris_port, b"peer2", b"WeakUpE2E", 1)
                weak_cli.send_chat("//level 2")
                weak_cli.wait(0, 21)
                weak_cli.close()
                weak_cli = None
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    lv2_threshold_exp = db.execute(
                        "SELECT exp FROM characters WHERE name='WeakUpE2E'"
                    ).fetchone()[0]
                    db.execute(
                        "UPDATE characters SET level=1, exp=?, stamina=15, stamina_updated_at=? WHERE name='WeakUpE2E'",
                        (lv2_threshold_exp - 1, int(time.time()) + 3600),
                    )
                    db.commit()

                # 3a) 副本内虚弱打怪升级 (Lv1->Lv2)
                weak_cli, _ = connect_and_enter_town(citris_port, b"peer2", None, 1)
                weak_cli.send(15, b"")
                weak_cli.wait(0, 27)
                weak_cli.send(16, struct.pack("<HBB", 1, 0, 0))
                weak_cli.wait(0, 28)
                weak_cli.wait(0, 29)
                weak_cli.send(40, b"")
                weak_cli.wait(0, 30)
                weak_cli.send_chat("//killall")
                _, kill_weak_hist = weak_cli.wait_with_history(0, 21)
                assert_weak_levelup_pkts(kill_weak_hist, "副本内虚弱打怪升级", allow_status0=False)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    kw_lv, kw_stam = db.execute(
                        "SELECT level, stamina FROM characters WHERE name='WeakUpE2E'"
                    ).fetchone()
                    self.assertGreaterEqual(kw_lv, 2, f"副本内打怪后应升至 >=2 级: got {kw_lv}")
                    self.assertEqual(kw_stam, 100, f"副本内打怪升级后数据库 stamina 应恢复为 100: got {kw_stam}")
                weak_cli.send(45, b"")
                weak_cli.wait(0, 24)
                weak_cli.close()
                weak_cli = None

                # 3b) 副本内虚弱通过 GM //level 5 升级
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE characters SET stamina=15, stamina_updated_at=? WHERE name='WeakUpE2E'",
                        (int(time.time()) + 3600,),
                    )
                    db.commit()
                weak_cli, _ = connect_and_enter_town(citris_port, b"peer2", None, 1)
                weak_cli.send(15, b"")
                weak_cli.wait(0, 27)
                weak_cli.send(16, struct.pack("<HBB", 1, 0, 0))
                weak_cli.wait(0, 28)
                weak_cli.wait(0, 29)
                weak_cli.send(40, b"")
                weak_cli.wait(0, 30)
                weak_cli.send_chat("//level 5")
                _, gm_weak_hist = weak_cli.wait_with_history(0, 21)
                assert_weak_levelup_pkts(gm_weak_hist, "副本内虚弱GM调级升级", allow_status0=False)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    gw_lv, gw_stam = db.execute(
                        "SELECT level, stamina FROM characters WHERE name='WeakUpE2E'"
                    ).fetchone()
                    self.assertEqual((gw_lv, gw_stam), (5, 100), f"副本内 GM 升级后应为 5 级且 stamina=100: got {(gw_lv, gw_stam)}")
                weak_cli.send(45, b"")
                weak_cli.wait(0, 24)
                weak_cli.close()
                weak_cli = None

                # 3c) 城镇交任务升级自动解除虚弱恢复 Stamina=100
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE characters SET level=19, exp=?, stamina=15, stamina_updated_at=? WHERE name='WeakUpE2E'",
                        (lv20_threshold_exp - 1, int(time.time()) + 3600),
                    )
                    db.commit()

                weak_cli, _ = connect_and_enter_town(citris_port, b"peer2", None, 1)
                weak_cli.send_chat("//quest 807")
                fin_weak, weak_hist = weak_cli.wait_with_history(1, 36)
                self.assertEqual(fin_weak[0], 1, "WeakUpE2E 完成任务 807 失败")
                # 继续等待紧随 FINISH_QUEST 之后下发的 NOTI 37 / NOTI 4(100) / NOTI 2 / NOTI 21
                _, weak_post_hist = weak_cli.wait_with_history(0, 21)
                assert_weak_levelup_pkts(weak_hist + weak_post_hist, "城镇虚弱交任务升级", allow_status0=True)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    weak_lv, weak_stam = db.execute(
                        "SELECT level, stamina FROM characters WHERE name='WeakUpE2E'"
                    ).fetchone()
                    self.assertEqual((weak_lv, weak_stam), (20, 100), "交任务升级后角色等级应为 20 且虚弱体力恢复为 100")
                weak_cli.close()
                weak_cli = None

                # 4) 验证组队副本：1P 队长阵亡后 2P 存活仍可正常过图 + 人偶/友方 APC 未知 killerUserId=54321 击杀小怪与领主 CMD 127 开门通关
                peer1_party, peer1_p_actor = connect_and_enter_town(citris_port, b"peer1", None, 0)
                peer1_party.send(12, b"\x00" + struct.pack("<I", 4) + b"Team" + b"\x04\x00\x00")
                self.assertEqual(peer1_party.wait(1, 12), b"\x01")
                peer1_party.wait(0, 9)

                peer1_party.send(10, struct.pack("<HBI", nongm1_actor, 0, 0))
                self.assertEqual(peer1_party.wait(1, 10), b"\x01")
                nongm1_cli.send(0, b"")
                nongm1_cli.send(11, struct.pack("<HBI", peer1_p_actor, 0, 0))
                self.assertEqual(nongm1_cli.wait(1, 11)[0], 1)
                nongm1_cli.wait(0, 9)
                peer1_party.send(0, b"")
                peer1_party.wait(0, 9)

                peer1_party.send(15, b"")
                peer1_party.wait(0, 27)
                nongm1_cli.send(0, b"")
                nongm1_cli.wait(0, 27)

                peer1_party.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                p_dinfo = peer1_party.wait(0, 28)
                p_boss_x, p_boss_y = p_dinfo[4], p_dinfo[5]
                p_map1 = peer1_party.wait(0, 29)
                px, py, _, p_mobs, _ = parse_citris_start_map(p_map1)

                nongm1_cli.send(0, b"")
                nongm1_cli.wait(0, 28)
                nongm1_cli.wait(0, 29)

                peer1_party.send(40, b"")
                nongm1_cli.send(40, b"")
                peer1_party.wait(0, 30)
                nongm1_cli.wait(0, 30)

                # 首房由 2P 使用未知人偶/APC killerUserId=54321 击杀全部小怪
                for _, _, muid, _, _, _, _, _ in p_mobs:
                    nongm1_cli.send(42, struct.pack("<HH", muid, 54321))
                    nongm1_cli.wait(0, 38, lambda b, u=muid: len(b) >= 2 and struct.unpack_from("<H", b, 0)[0] == u)

                # 1P 队长阵亡 (CMD 43 -> NOTI 32 CHANGE_CHARAC_LIVE)
                peer1_party.send(43, struct.pack("<HH", 300, 220))
                peer1_party.wait(0, 32, lambda b: len(b) >= 3 and struct.unpack_from("<H", b, 0)[0] == peer1_p_actor and b[2] == 0)
                nongm1_cli.send(0, b"")
                nongm1_cli.wait(0, 32, lambda b: len(b) >= 3 and struct.unpack_from("<H", b, 0)[0] == peer1_p_actor and b[2] == 0)

                # 在 1P 队长阵亡状态下，存活的 2P 推进房间直至领主房
                p_visited = {(px, py)}
                p_stack = [(px, py)]
                moved_while_leader_dead = 0
                while (px, py) != (p_boss_x, p_boss_y):
                    cands = sorted(
                        [
                            (px + dx, py + dy)
                            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                            if 0 <= px + dx < 8 and 0 <= py + dy < 8 and (px + dx, py + dy) not in p_visited
                        ],
                        key=lambda p: abs(p[0] - p_boss_x) + abs(p[1] - p_boss_y),
                    )
                    next_map_pkt = None
                    for nx, ny in cands:
                        nongm1_cli.send(48, bytes([nx, ny]))
                        dl_m = time.monotonic() + 10.0
                        while time.monotonic() < dl_m:
                            pk, po, pb = read_server_packet(nongm1_cli.sock)
                            if (pk, po) == (0, 29):
                                next_map_pkt = pb
                                break
                            if (pk, po) == (1, 48) and (len(pb) < 2 or pb[1] != 0):
                                break
                        if next_map_pkt is not None:
                            break

                    if next_map_pkt is None:
                        p_stack.pop()
                        bx, by = p_stack[-1]
                        nongm1_cli.send(48, bytes([bx, by]))
                        next_map_pkt = nongm1_cli.wait(0, 29)
                        px, py, _, p_mobs, _ = parse_citris_start_map(next_map_pkt)
                    else:
                        px, py, _, p_mobs, _ = parse_citris_start_map(next_map_pkt)
                        p_visited.add((px, py))
                        p_stack.append((px, py))
                        moved_while_leader_dead += 1

                    peer1_party.send(0, b"")
                    peer1_party.wait(0, 29)
                    peer1_party.send(40, b"")
                    nongm1_cli.send(40, b"")
                    peer1_party.wait(0, 30)
                    nongm1_cli.wait(0, 30)

                    if (px, py) != (p_boss_x, p_boss_y):
                        for _, _, muid, _, _, _, _, _ in p_mobs:
                            nongm1_cli.send(42, struct.pack("<HH", muid, 54321))
                            nongm1_cli.wait(0, 38, lambda b, u=muid: len(b) >= 2 and struct.unpack_from("<H", b, 0)[0] == u)

                self.assertGreaterEqual(moved_while_leader_dead, 1, "1P 队长阵亡时存活的 2P 必须能正常触发过图")

                # 领主房内使用未知人偶/友方 APC actorId=54321 发送 CMD 127 领主校验与 CMD 42 击杀领主 -> 必须正常下发 NOTI 127 与 NOTI 31 通关
                saw_boss_127 = False
                for _, _, muid, _, _, _, _, _ in p_mobs:
                    nongm1_cli.send(127, struct.pack("<HHI", 54321, muid, 0))
                    nongm1_cli.send(42, struct.pack("<HH", muid, 54321))
                clear_pkt, clear_hist = nongm1_cli.wait_with_history(0, 31)
                self.assertIsNotNone(clear_pkt)
                saw_boss_127 = any(k == 0 and op == 127 and b[:2] == b"\x01\x01" for k, op, b in clear_hist)
                self.assertTrue(saw_boss_127, f"人偶/友方 APC actorId=54321 击杀领主必须通过 CMD 127 校验并下发 NOTI 127 [1,1]: {clear_hist}")
            finally:
                for extra_c in (nongm1_cli, nongm2_cli, peer1_hf, peer1_party, weak_cli):
                    if extra_c is not None:
                        extra_c.close()

            # 6f) 重新连接验证登录下发的 NOTI 187 (GAME_OPTION) 严格裁剪为 222 字节（84 设置 + 130 键位，零 BSS 越界）且完整持久化自定义快捷键
            relog_cli = Citris2009Client(citris_port)
            try:
                relog_cli.send(0, b"")
                relog_cli.send(1, b"\x00\x00" + struct.pack("<I", 4) + b"test" + struct.pack("<I", 4) + b"test")
                self.assertEqual(relog_cli.wait(1, 1), LOGIN_OK_BYTES)
                relog_cli.send(8, struct.pack("<HB", 0, 2))
                opt_187 = relog_cli.wait(0, 187)
                self.assertEqual(len(opt_187), 222, f"Citris2009 NOTI 187 必须精确为 222 字节以防覆盖 0x0108D780: len={len(opt_187)}")
                self.assertEqual(struct.unpack_from("<I", opt_187, 0)[0], 84)
                self.assertEqual(struct.unpack_from("<I", opt_187, 88)[0], 130)
                self.assertEqual(opt_187[92:222], bytes(custom_keys), "重登后 130 字节自定义快捷键未完整还原")
            finally:
                relog_cli.close()

            # 6g) 66 项 BUG 修复专项全链路回归验证
            auto_cli = None
            gm_reg_cli = None
            cust_cli = None
            third_cli = None
            try:
                # 1. 全新账号不存在自动注册 (PBKDF2 哈希，gm_enabled=0)
                auto_cli, auto_actor = connect_and_enter_town(citris_port, b"brandnew_auto", b"AutoRegHero", 0)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    auto_acc_row = db.execute(
                        "SELECT account_id, password, gm_enabled, cera FROM accounts WHERE account_name='brandnew_auto'"
                    ).fetchone()
                    self.assertIsNotNone(auto_acc_row, "新账号登录应自动注册")
                    self.assertTrue(auto_acc_row[1].startswith("$citris$pbkdf2-sha256$"))
                    self.assertEqual(auto_acc_row[2], 0, "自动注册账号默认不应开启 GM")
                    self.assertEqual(auto_acc_row[3], 1000000)
                    auto_cid = db.execute(
                        "SELECT character_id FROM characters WHERE name='AutoRegHero'"
                    ).fetchone()[0]

                # 2. 黑钻特权进城中文播报（不显示剩余时间）+ 退图免虚弱 + 疲劳药 7456 & 2600026 双包机制
                auto_cli.close()
                auto_cli = None
                now_ts = int(time.time())
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "INSERT OR REPLACE INTO account_premiums(account_id, service_id, expires_at) VALUES(?, 256, ?)",
                        (auto_acc_row[0], now_ts + 86400 * 7),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO account_premiums(account_id, service_id, expires_at) VALUES(1, 8, ?)",
                        (now_ts + 86400 * 7,),
                    )
                    db.execute(
                        "UPDATE characters SET level=30, used_fatigue=60, gold=50000000 WHERE character_id=?",
                        (auto_cid,),
                    )
                    db.execute("UPDATE characters SET used_fatigue=80 WHERE name='CitrisE2E'")
                    db.commit()

                auto_cli = Citris2009Client(citris_port)
                auto_cli.send(0, b"")
                auto_cli.send(1, b"\x00\x00" + struct.pack("<I", 13) + b"brandnew_auto" + struct.pack("<I", 4) + b"test")
                self.assertEqual(auto_cli.wait(1, 1), LOGIN_OK_BYTES)
                auto_cli.send(4, b"\x00")
                self.assertEqual(auto_cli.wait(1, 4)[0], 1)
                ident_bd = auto_cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                auto_actor = struct.unpack_from("<H", ident_bd, 3)[0]
                auto_cli.wait(0, 21)
                auto_cli.send(37, struct.pack("<HHBH", 474, 234, 5, 100))
                auto_cli.wait(0, 136)
                auto_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                rep38_bd, hist38 = auto_cli.wait_with_history(1, 38)
                self.assertEqual(rep38_bd, b"\x00\x00")
                _, bd_hist = auto_cli.wait_with_history(0, 24)
                bd_pred = (
                    lambda b: "黑钻特权".encode("gbk") in b
                    or "黑钻特权".encode("cp949", errors="ignore") in b
                    or b"\xba\xda\xd7\xea" in b
                )
                bd_chat = next(
                    (pkt_b for pkt_k, pkt_op, pkt_b in (hist38 + bd_hist) if pkt_k == 0 and pkt_op == 12 and bd_pred(pkt_b)),
                    None,
                )
                if bd_chat is None:
                    auto_cli.send(37, struct.pack("<HHBH", 802, 220, 5, 100))
                    bd_chat = auto_cli.wait(0, 12, bd_pred, timeout=5.0)
                self.assertNotIn(b"86400", bd_chat)

                # GM 角色上线准备测试物资（已在 SQLite 预设 used_fatigue=80）
                gm_reg_cli, gm_reg_actor = connect_and_enter_town(citris_port, b"test", None, 0)

                # 2a) 12点疲劳药 7456 (CMD 32)
                gm_reg_cli.send_chat("//item 7456 1")
                f12_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 7456)
                f12_slot = struct.unpack_from("<H", f12_noti, 3)[0]
                gm_reg_cli.send(32, struct.pack("<H", f12_slot))
                f12_rep = gm_reg_cli.wait(1, 32)
                self.assertEqual(len(f12_rep), 10)
                self.assertEqual(f12_rep[0], 1)
                self.assertEqual(f12_rep[3], 11)
                self.assertEqual(struct.unpack_from("<I", f12_rep, 4)[0], 12)
                gm_reg_cli.wait(0, 36)

                # 2b) 30点疲劳灵药 2600026 双包机制 (CMD 47 -> 自动衍生 CMD 32 解锁且不二次扣数量)
                gm_reg_cli.send_chat("//item 2600026 2")
                f30_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 2600026)
                f30_slot = struct.unpack_from("<H", f30_noti, 3)[0]
                gm_reg_cli.send(47, struct.pack("<HBI", f30_slot, 0, 1))
                self.assertEqual(gm_reg_cli.wait(1, 47), struct.pack("<BHB", 1, f30_slot, 0))
                gm_reg_cli.send(32, struct.pack("<H", f30_slot))
                f30_der_rep = gm_reg_cli.wait(1, 32)
                self.assertEqual(f30_der_rep[0], 1)
                self.assertEqual(struct.unpack_from("<I", f30_der_rep, 4)[0], 30)
                f30_sync = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<H", b, 3)[0] == f30_slot)
                self.assertEqual(struct.unpack_from("<I", f30_sync, 9)[0], 1, "2600026 双包后 2 个应精确剩余 1 个")

                # 3. 购物券 133 使用增加 5000 点券并下发 NOTI 53
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cera_before_coupon = db.execute("SELECT cera FROM accounts WHERE account_name='test'").fetchone()[0]
                gm_reg_cli.send_chat("//item 133 1")
                cp_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 133)
                cp_slot = struct.unpack_from("<H", cp_noti, 3)[0]
                gm_reg_cli.send(47, struct.pack("<HBI", cp_slot, 0, 2))
                self.assertEqual(gm_reg_cli.wait(1, 47), struct.pack("<BHB", 1, cp_slot, 0))
                cera_noti = gm_reg_cli.wait(0, 53)
                self.assertEqual(struct.unpack_from("<I", cera_noti, 1)[0], cera_before_coupon + 5000)

                # 4. COS 变身道具 (CMD 224 -> NOTI 2 status=0 含 disguiseType=1, targetId=17) 与取消 (CMD 225)
                gm_reg_cli.send(224, struct.pack("<BH", 1, 17))
                cos_ident = gm_reg_cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                self.assertIn(struct.pack("<BH", 1, 17), cos_ident, "COS 变身广播 NOTI 2 必须携带 disguiseType=1, targetId=17")
                gm_reg_cli.send(225, b"")
                gm_reg_cli.wait(0, 2, lambda b: b[:1] == b"\x00")

                # 5. 瞬间移动药剂 2600014 (Citris CMD 251 -> 严格 1B [1] + NOTI 24 跨城镇切图)
                gm_reg_cli.send_chat("//item 2600014 1")
                tp_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 2600014)
                tp_slot = struct.unpack_from("<H", tp_noti, 3)[0]
                gm_reg_cli.send(251, struct.pack("<HBB", tp_slot, 0, 2))
                tp_rep = gm_reg_cli.wait(1, 251)
                self.assertEqual(tp_rep, b"\x01", f"瞬间移动药剂 CMD 251 回复必须严格为 1 字节 [1]: {tp_rep.hex()}")
                tp_area = gm_reg_cli.wait(0, 24)
                self.assertEqual(tp_area[0], 2, "瞬间移动药剂应切换至目标 townId=2")
                # 切回赫顿玛尔公用区 (town=1, area=0) 与 auto_cli 同图互动
                gm_reg_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                self.assertEqual(gm_reg_cli.wait(1, 38), b"\x00\x00")
                gm_reg_cli.wait(0, 24)

                # 6. 黑钻角色进普通副本扣疲劳后中途强退 -> 免虚弱 (Stamina 保持 100) + 灵魂猎者 CMD 18 (reason=2) 消耗灵魂晶石 3187
                gm_reg_cli.send_chat("//item 3187 2")
                sc_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3187)
                sc_slot = struct.unpack_from("<H", sc_noti, 3)[0]
                auto_cli.send(38, struct.pack("<BBHHB", 1, 1, 800, 220, 5))
                self.assertEqual(auto_cli.wait(1, 38), b"\x00\x00")
                auto_cli.wait(0, 24)
                auto_cli.send(15, b"")
                self.assertEqual(auto_cli.wait(1, 15), b"\x00\x15")
                auto_cli.wait(0, 27)
                auto_cli.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                auto_cli.wait(0, 29)
                auto_cli.send(40, b"")
                auto_cli.wait(0, 30)
                auto_cli.send(45, b"")
                auto_cli.wait(0, 24)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    bd_stamina = db.execute("SELECT stamina FROM characters WHERE character_id=?", (auto_cid,)).fetchone()[0]
                    self.assertEqual(bd_stamina, 100, "黑钻状态下中途退出副本不应进入虚弱状态")

                gm_reg_cli.send(38, struct.pack("<BBHHB", 1, 1, 800, 220, 5))
                self.assertEqual(gm_reg_cli.wait(1, 38), b"\x00\x00")
                gm_reg_cli.wait(0, 24)
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                gm_reg_cli.wait(0, 29)
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                # 发送原版 18 字节 CMD 18 (reason=2, itemId=3187, amount=1)
                gm_reg_cli.send(18, struct.pack("<BBHHIII", 0, 1, 2, sc_slot, 3187, 1, 0))
                del_sc_rep = gm_reg_cli.wait(1, 18)
                self.assertEqual(del_sc_rep, struct.pack("<BBBH", 1, 0, 1, sc_slot) + struct.pack("<I", 1))
                sc_rem = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<H", b, 3)[0] == sc_slot)
                self.assertEqual(struct.unpack_from("<I", sc_rem, 9)[0], 1, "灵魂猎者消耗 1 个灵魂晶石后应剩余 1 个")
                gm_reg_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)
                gm_reg_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                self.assertEqual(gm_reg_cli.wait(1, 38), b"\x00\x00")
                gm_reg_cli.wait(0, 24)

                # 7. 个人商店摆摊上架品级 != 1 的普通装备 (+9..+12 填品级 88)
                gm_reg_cli.send_chat("//item 18000 1")
                eq_st_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 18000)
                eq_st_slot = struct.unpack_from("<H", eq_st_noti, 3)[0]
                gm_reg_cli.send(88, struct.pack("<BBHH", 1, 0, 800, 220))
                self.assertEqual(gm_reg_cli.wait(1, 88), b"\x01")
                st_title = b"EquipShop"
                cmd90_body = (
                    struct.pack("<I", len(st_title))
                    + st_title
                    + b"\x01"
                    + struct.pack("<HIBHI", 0, 5000, 0, eq_st_slot, 88)
                )
                gm_reg_cli.send(90, cmd90_body)
                self.assertEqual(gm_reg_cli.wait(1, 90), b"\x01", "摆摊上架品级为 88 的非堆叠装备必须成功")
                gm_reg_cli.send(89, b"")
                self.assertEqual(gm_reg_cli.wait(1, 89), b"\x01")

                # 8. 附魔师跨玩家双向邀请双人附魔 (peerType=7 附魔师邀请供卡模式全链路)
                gm_reg_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                gm_reg_cli.wait(1, 38)
                gm_reg_cli.wait(0, 24)
                auto_cli.send(38, struct.pack("<BBHHB", 1, 0, 802, 220, 5))
                auto_cli.wait(1, 38)
                auto_cli.wait(0, 24)

                # 给客户 AutoRegHero 发一件布甲鞋 18000，给附魔师 CitrisE2E 发一张哥布林卡 3619
                gm_reg_cli.send_chat("//item 3619 1")
                mcard_noti = gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3619)
                mcard_slot = struct.unpack_from("<H", mcard_noti, 3)[0]
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, sealed, quality_seed) "
                        "VALUES(?, 0, 15, 18000, 1, 20, 0, 50)",
                        (auto_cid,),
                    )
                    db.commit()

                # 8a) 附魔师发起 peerType=7 邀请 -> 客户收 NOTI 7 -> 客户回 CMD 11 同意 -> 附魔师收 NOTI 8
                gm_reg_cli.send(10, struct.pack("<HBI", auto_actor, 7, 1))
                noti7_ench = auto_cli.wait(0, 7, lambda b: len(b) == 7 and b[2] == 7)
                self.assertEqual(struct.unpack_from("<H", noti7_ench, 0)[0], gm_reg_actor)
                auto_cli.send(11, struct.pack("<HBI", gm_reg_actor, 7, 1))
                self.assertEqual(auto_cli.wait(1, 11), struct.pack("<BHB", 1, gm_reg_actor, 7))
                noti8_ench = gm_reg_cli.wait(0, 8, lambda b: len(b) == 7 and b[2] == 7)
                self.assertEqual(struct.unpack_from("<H", noti8_ench, 0)[0], auto_actor)

                # 8b) 客户放入装备 (CMD 180 op=1) 与手续费 1000 金币 (op=0)；附魔师放入卡片 (op=2)
                auto_cli.send(180, struct.pack("<BBH", 1, 0, 15))
                self.assertEqual(auto_cli.wait(1, 180), b"\x01")
                self.assertEqual(gm_reg_cli.wait(0, 169), struct.pack("<BI", 0, 18000))

                auto_cli.send(180, struct.pack("<BI", 0, 1000))
                self.assertEqual(auto_cli.wait(1, 180), b"\x01")
                self.assertEqual(gm_reg_cli.wait(0, 169), struct.pack("<BI", 2, 1000))

                gm_reg_cli.send(180, struct.pack("<BBH", 2, 0, mcard_slot))
                self.assertEqual(gm_reg_cli.wait(1, 180), b"\x01")
                self.assertEqual(auto_cli.wait(0, 169), struct.pack("<BI", 1, 3619))

                # 8c) 附魔师提议 CMD 179 (Mode=1) -> 客户收 NOTI 168 -> 客户发 CMD 178 [1] -> 双方完成附魔结算！
                gm_reg_cli.send(179, struct.pack("<BIB", 1, 3619, 0))
                noti168 = auto_cli.wait(0, 168)
                self.assertEqual(len(noti168), 8)
                self.assertEqual(struct.unpack_from("<I", noti168, 4)[0], 3619)

                auto_cli.send(178, b"\x01")
                agree_rep = auto_cli.wait(1, 178)
                self.assertEqual(agree_rep, b"\x01\x01", f"双人附魔 1 级卡 100% 成功率应返回 [1, 1]: {agree_rep.hex()}")
                ench_final_rep = gm_reg_cli.wait(1, 179)
                self.assertEqual(ench_final_rep[:3], b"\x01\x01\x01")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cust_card_on_eq = db.execute(
                        "SELECT enchant_card FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=15",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertEqual(cust_card_on_eq, 3619, "双人附魔后客户装备 enchant_card 应写入 3619")

                # 9. 普通队员邀请路人入队 & 路人向普通队员申请入队 (#61)
                third_cli, third_actor = connect_and_enter_town(citris_port, b"brandnew_p3", b"PartyThree", 0)
                # 先让 gm_reg_cli (队长) 与 auto_cli (普通队员) 组队
                gm_reg_cli.send(10, struct.pack("<HBI", auto_actor, 0, 0))
                auto_cli.wait(0, 7, lambda b: b[2] == 0)
                auto_cli.send(11, struct.pack("<HBI", gm_reg_actor, 0, 0))
                auto_cli.wait(1, 11)
                gm_reg_cli.wait(0, 8)
                # 普通队员 auto_cli 邀请路人 third_cli 入队
                auto_cli.send(10, struct.pack("<HBI", third_actor, 0, 0))
                self.assertEqual(auto_cli.wait(1, 10)[0], 1, "普通队员应允许向路人发起组队邀请")
                p3_inv = third_cli.wait(0, 7, lambda b: b[2] == 0)
                self.assertEqual(struct.unpack_from("<H", p3_inv, 0)[0], auto_actor)
                third_cli.send(11, struct.pack("<HBI", auto_actor, 0, 0))
                self.assertEqual(third_cli.wait(1, 11)[0], 1, "接受普通队员的组队邀请应成功入队")
                auto_cli.wait(0, 8)
                # third_cli 退队后，再右键点击普通队员 auto_cli 申请入队 -> 队长 gm_reg_cli 收到 NOTI 7 并同意！
                third_cli.send(13, b"")
                self.assertEqual(third_cli.wait(1, 13)[0], 1)
                third_cli.send(10, struct.pack("<HBI", auto_actor, 0, 0))
                self.assertEqual(third_cli.wait(1, 10)[0], 1, "路人向普通队员申请入队应转发给队长")
                leader_req = gm_reg_cli.wait(0, 7, lambda b: b[2] == 0)
                self.assertEqual(struct.unpack_from("<H", leader_req, 0)[0], third_actor)
                gm_reg_cli.send(11, struct.pack("<HBI", third_actor, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 11)[0], 1, "队长同意路人向队员发起的入队申请应成功")
                third_cli.wait(0, 8)

                # 10. 满材料栏 (73..104) 强化 +11 碎装防白嫖：原装备必须销毁且碎装结晶自动通过邮件发送 (#45 & #12/#51 NOTI 97 单 u32 头)
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    for mat_s in range(74, 105):
                        db.execute(
                            "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                            "VALUES(?, 0, ?, 3187, 1)",
                            (auto_cid, mat_s),
                        )
                    # 放入炉岩炭 3171 到材料栏 73 (足够消耗但消耗后仍占槽！)，放入一把 +11 稀有太刀 27020 到装备栏 16
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 73, 3171, 5000)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 11, 50)",
                        (auto_cid,),
                    )
                    db.commit()

                # 循环强化槽位 16 直到触发碎装 (result == 3)
                broke_confirmed = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                    up_rep = auto_cli.wait(1, 83)
                    self.assertEqual(up_rep[0], 1, f"满材料栏下强化不应回滚报错: {up_rep.hex()}")
                    # CitrisCompat.AdaptCitrisUpgradeReply 剥离了 byte 8..9 (ticketLevel, before)，故 Citris2009 端 result 位于 byte 8
                    up_result_code = up_rep[8]
                    if up_result_code == 3:
                        broke_confirmed = True
                        break
                    # 若未碎（如上到 +12），重置为 +11 继续冲碎
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()

                self.assertTrue(broke_confirmed, "30 次 +11->+12 强化应至少触发一次碎装")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    remain_eq = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertEqual(remain_eq, 0, "满材料栏强化碎装后原装备必须销毁，绝不可保留白嫖")
                    shatter_mails = db.execute(
                        "SELECT COUNT(*) FROM character_mail WHERE character_id=? AND claimed=0",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertGreaterEqual(shatter_mails, 1, "满材料栏强化碎装结晶应自动通过系统邮件发放")

                # 打开邮箱验证 NOTI 97 单 u32 postal_id 头 + senderName 正常对齐 + 15 天剩余秒数 limit > 1200000
                auto_cli.send(99, b"")
                mail97 = auto_cli.wait(0, 97)
                auto_cli.wait(1, 99)
                self.assertGreaterEqual(mail97[0], 1)
                first_sender_len = struct.unpack_from("<I", mail97, 6)[0]
                self.assertGreater(first_sender_len, 0, "NOTI 97 附件第 1 个 u32 后紧跟非空 senderName，绝不可多出第 2 个 u32(0)")
                after_fixed = 2 + 4 + 4 + first_sender_len + 23
                mail_limit_sec = struct.unpack_from("<I", mail97, after_fixed)[0]
                self.assertGreater(mail_limit_sec, 1200000, f"邮件剩余保管秒数应接近 15 天 (1296000s): {mail_limit_sec}")

                # 10b. 装备强化保护券 (#8050) 与装备增幅保护券 (#10014791) 全场景回归：
                # 包含：跳过已锁/已过期槽位、按槽位升序扣 1、最后 1 张清槽、非碎裂失败不误扣、强化/增幅互不混用、增幅红字属性保留且归零 +0
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("UPDATE characters SET gold=50000000 WHERE character_id=?", (auto_cid,))
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 45",
                        (auto_cid,),
                    )
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 74 AND 104",
                        (auto_cid,),
                    )
                    db.execute(
                        "DELETE FROM character_item_locks WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 45",
                        (auto_cid,),
                    )
                    # 槽 41: 已加锁的 #8050 (必须跳过); 槽 42: 正常的 2 张 #8050; 槽 43: 已过期的 #8050 (必须跳过)
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count, expires_at) "
                        "VALUES(?, 0, 41, 8050, 1, 0), (?, 0, 42, 8050, 2, 0), (?, 0, 43, 8050, 1, 1)",
                        (auto_cid, auto_cid, auto_cid),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_item_locks(character_id, item_space, slot_index, unlock_at) "
                        "VALUES(?, 0, 41, 0)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 73, 3171, 5000)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed, enhance_type, enhance_value) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 11, 50, 0, 0)",
                        (auto_cid,),
                    )
                    db.commit()

                # (1) 强化 +11 失败触发 #8050：应跳过锁槽 41 与过期槽 43，扣减槽 42 至 1 张，装备保留且归零 +0
                protected_upgrade = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                    up_rep = auto_cli.wait(1, 83)
                    self.assertEqual(up_rep[0], 1, f"持强化保护券强化不应报错: {up_rep.hex()}")
                    up_res, up_after = up_rep[8], up_rep[9]
                    if up_res != 0:
                        self.assertEqual(up_res, 2, f"强化保护券生效后应返回 result=2 防止碎裂: {up_rep.hex()}")
                        self.assertEqual(up_after, 0, f"强化保护券生效后等级应归零 +0: {up_rep.hex()}")
                        auto_cli.wait(0, 14)
                        chat_noti = auto_cli.wait(0, 12)
                        self.assertIn("装备强化保护券已生效".encode("gb18030"), chat_noti)
                        protected_upgrade = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(protected_upgrade, "30 次 +11 强化应至少触发一次强化保护券")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    eq_row = db.execute(
                        "SELECT item_key, item_attr FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(eq_row, (27020, 0), "强化保护券触发后装备应保留且归零 +0")
                    cnt41 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=41",
                        (auto_cid,),
                    ).fetchone()
                    cnt42 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(cnt41, (1,), "已加锁的保护券槽 41 不应被扣除")
                    self.assertEqual(cnt42, (1,), "正常保护券槽 42 应由 2 扣减为 1")

                # (2) +7 稀有装备强化失败不碎裂（仅掉级/归零）：绝对不可误耗剩余的最后 1 张 #8050
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE character_items SET item_attr=7, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    )
                    db.commit()
                non_shatter_failed = False
                for _ in range(40):
                    auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                    up_rep = auto_cli.wait(1, 83)
                    self.assertEqual(up_rep[0], 1)
                    if up_rep[8] != 0:
                        self.assertEqual(up_rep[8], 2)
                        non_shatter_failed = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=7, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(non_shatter_failed, "40 次 +7->+8 强化应至少触发一次非碎裂失败")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cnt42_after_non_shatter = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(cnt42_after_non_shatter, (1,), "非碎裂强化失败绝不可误耗保护券")

                # (3) 再次 +11 失败消耗槽 42 最后 1 张 #8050 并清槽
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    )
                    db.commit()
                last_ticket_used = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                    up_rep = auto_cli.wait(1, 83)
                    self.assertEqual(up_rep[0], 1)
                    if up_rep[8] != 0:
                        self.assertEqual((up_rep[8], up_rep[9]), (2, 0))
                        auto_cli.wait(0, 14)
                        auto_cli.wait(0, 12)
                        last_ticket_used = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(last_ticket_used)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cnt42_gone = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertEqual(cnt42_gone, 0, "消耗最后 1 张强化保护券后槽位 42 必须清空")

                # (4) 跨券隔离：背包仅放增幅保护券 #10014791（清除锁槽/过期槽）进行凯丽强化 +11 失败 -> 必须正常碎裂且不扣 #10014791
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_item_locks WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 45",
                        (auto_cid,),
                    )
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 45",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 42, 10014791, 1)",
                        (auto_cid,),
                    )
                    db.execute(
                        "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    )
                    db.commit()
                upg_shattered_with_amp_ticket = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                    up_rep = auto_cli.wait(1, 83)
                    self.assertEqual(up_rep[0], 1)
                    if up_rep[8] == 3:
                        upg_shattered_with_amp_ticket = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(upg_shattered_with_amp_ticket, "仅有增幅保护券时凯丽强化 +11 失败应正常碎裂")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    amp_left = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(amp_left, (1,), "强化失败绝不可误扣增幅保护券 #10014791")

                # (5) 克伦特增幅 +11 红字装备触发 #10014791：保留装备与红字属性 (enhance_type=3)，增幅等级归零 +0，不误扣 #8050
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 44, 8050, 1), (?, 0, 73, 3242, 5000)",
                        (auto_cid, auto_cid),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed, enhance_type, enhance_value) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 11, 50, 3, 30)",
                        (auto_cid,),
                    )
                    db.commit()
                protected_amplify = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 1, 16, 27020, 73))
                    amp_rep = auto_cli.wait(1, 83)
                    self.assertEqual(amp_rep[0], 1, f"持增幅保护券增幅不应报错: {amp_rep.hex()}")
                    amp_res, amp_after = amp_rep[8], amp_rep[9]
                    if amp_res != 0:
                        self.assertEqual(amp_res, 2, f"增幅保护券生效后应返回 result=2 防止碎裂: {amp_rep.hex()}")
                        self.assertEqual(amp_after, 0, f"增幅保护券生效后等级应归零 +0: {amp_rep.hex()}")
                        auto_cli.wait(0, 14)
                        amp_chat = auto_cli.wait(0, 12)
                        self.assertIn("装备增幅保护券已生效".encode("gb18030"), amp_chat)
                        protected_amplify = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(protected_amplify, "30 次 +11 增幅应至少触发一次增幅保护券")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    amp_eq = db.execute(
                        "SELECT item_key, item_attr, enhance_type, enhance_value FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(amp_eq, (27020, 0, 3, 30), "增幅保护券触发后应保留装备与红字异次元属性，仅等级归零 +0")
                    amp_ticket_gone = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42",
                        (auto_cid,),
                    ).fetchone()[0]
                    upg_ticket_kept = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=44",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(amp_ticket_gone, 0, "增幅保护券 #10014791 消耗后应清空槽 42")
                    self.assertEqual(upg_ticket_kept, (1,), "增幅保护不应误扣强化保护券 #8050")

                # (6) 跨券隔离：此时仅剩强化保护券 #8050，增幅 +11 失败必须正常碎裂且保留 #8050
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                        (auto_cid,),
                    )
                    db.commit()
                amp_shattered_with_upg_ticket = False
                for _ in range(30):
                    auto_cli.send(83, struct.pack("<BHIH", 1, 16, 27020, 73))
                    amp_rep = auto_cli.wait(1, 83)
                    self.assertEqual(amp_rep[0], 1)
                    if amp_rep[8] == 3:
                        amp_shattered_with_upg_ticket = True
                        break
                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        db.execute(
                            "UPDATE character_items SET item_attr=11, durability=35 WHERE character_id=? AND item_space=0 AND slot_index=16",
                            (auto_cid,),
                        )
                        db.commit()
                self.assertTrue(amp_shattered_with_upg_ticket, "仅有强化保护券时克伦特增幅 +11 失败应正常碎裂")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    upg_left = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=44",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(upg_left, (1,), "增幅失败绝不可误扣强化保护券 #8050")

                # 清理 10b 临时道具，保持后续测试状态洁净
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index IN (16, 44, 73)",
                        (auto_cid,),
                    )
                    db.commit()

                # 11. 55KR 玩家快捷指令全量回归 (//pl, //hirokun, //mscp, //style, //tech / //technic)
                # 确保普通玩家 third_cli (gm_enabled=0) 与 auto_cli 先退队并在纯城镇独立验证
                third_cli.send(13, b"")
                third_cli.wait(1, 13)
                auto_cli.send(13, b"")
                auto_cli.wait(1, 13)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    third_cid, third_gm = db.execute(
                        "SELECT c.character_id, a.gm_enabled FROM characters c JOIN accounts a ON a.account_id=c.account_id WHERE c.name=?",
                        ("PartyThree",),
                    ).fetchone()
                    self.assertEqual(third_gm, 0, "third_cli 必须是普通非 GM 账号")

                def wait_chat_contains(c: Citris2009Client, needle: bytes) -> bytes:
                    return c.wait(0, 12, lambda b: needle in b)

                # 11a) //pl 设置剩余疲劳（立即推 NOTI 36 + 私聊回显 NOTI 12 + 非法参数拒绝）
                for pl_val in (0, 156, 42):
                    third_cli.send_chat(f"//pl {pl_val}")
                    noti36 = third_cli.wait(0, 36)
                    used_f, max_f = struct.unpack_from("<HH", noti36, 0)
                    self.assertEqual((used_f, max_f), (156 - pl_val, 156))
                    wait_chat_contains(third_cli, f"Fatigue: {pl_val}/156".encode("ascii"))
                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        db_used = db.execute(
                            "SELECT used_fatigue FROM characters WHERE character_id=?",
                            (third_cid,),
                        ).fetchone()[0]
                        self.assertEqual(db_used, 156 - pl_val)
                for bad_pl in ("//pl", "//pl -1", "//pl 157", "//pl abc", "//pl 10 20"):
                    third_cli.send_chat(bad_pl)
                    wait_chat_contains(third_cli, b"Usage: //pl 0-156")
                # 恢复满疲劳供后续副本测试使用
                third_cli.send_chat("//pl 156")
                third_cli.wait(0, 36)
                wait_chat_contains(third_cli, b"Fatigue: 156/156")

                # 11b) //hirokun 领取 DNF 管理员称号 (26058)，支持重复领取拦截且不波及他人
                third_cli.send_chat("//hirokun extra")
                wait_chat_contains(third_cli, b"Use //hirokun in town with other activities closed.")
                third_cli.send_chat("//hirokun")
                title_noti = third_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 26058
                )
                self.assertEqual(struct.unpack_from("<I", title_noti, 5)[0], 26058)
                wait_chat_contains(third_cli, b"DNF Administrator title received.")
                third_cli.send_chat("//hirokun")
                wait_chat_contains(third_cli, b"You already own the DNF Administrator title.")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    own_cnt, sealed_flag = db.execute(
                        "SELECT COUNT(*), COALESCE(MIN(sealed), 0) FROM character_items WHERE character_id=? AND item_key=26058",
                        (third_cid,),
                    ).fetchone()
                    self.assertEqual((own_cnt, sealed_flag), (1, 0), "//hirokun 应仅发放 1 件未封装 26058 称号")
                    peer_cnt = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_key=26058",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertEqual(peer_cnt, 0, "//hirokun 绝不能发放给同区其他角色")

                # 11c) //mscp 任务准备：满包原子回滚（不部分发金币）、共享材料合计补缺、PVP 段位不改角色段位、绝不自动交付
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("DELETE FROM character_quests WHERE character_id=?", (third_cid,))
                    db.execute("DELETE FROM character_completed_quests WHERE character_id=?", (third_cid,))
                    db.execute("UPDATE characters SET gold=10, win_points=0, pvp_grade=0 WHERE character_id=?", (third_cid,))
                    db.execute(
                        "INSERT INTO character_quests(character_id, quest_id, progress) VALUES(?, 422, 1)",
                        (third_cid,),
                    )
                    # 填满全部材料栏 (73..104) 与消耗品栏 (41..72) 触发 Q422 (30000金币+材料) 满包回滚
                    for s_idx in range(41, 105):
                        db.execute(
                            "INSERT OR REPLACE INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                            "VALUES(?, 0, ?, 3187, 1)",
                            (third_cid, s_idx),
                        )
                    db.commit()

                third_cli.send_chat("//mscp")
                wait_chat_contains(third_cli, b"Quests ready: 0/1")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    g_after_fail = db.execute("SELECT gold FROM characters WHERE character_id=?", (third_cid,)).fetchone()[0]
                    p_after_fail = db.execute(
                        "SELECT progress FROM character_quests WHERE character_id=? AND quest_id=422",
                        (third_cid,),
                    ).fetchone()[0]
                    self.assertEqual(g_after_fail, 10, "满包回滚时绝不能部分发放任务所需金币")
                    self.assertEqual(p_after_fail, 1, "满包跳过时任务进度必须保持未就绪")

                # 腾出背包并同时接取 6 个典型任务（金币+材料 Q422、共享材料 Q12+Q123、决斗胜点 Q902、杀怪 Q64、PVP段位 Q1751）
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 104",
                        (third_cid,),
                    )
                    for qid_add, init_p in ((12, 1), (123, 1), (902, 1), (64, 35940), (1751, 1)):
                        db.execute(
                            "INSERT INTO character_quests(character_id, quest_id, progress) VALUES(?, ?, ?)",
                            (third_cid, qid_add, init_p),
                        )
                    db.commit()

                third_cli.send_chat("//mscp")
                _, mscp_hist = third_cli.wait_with_history(0, 12, lambda b: b"Quests ready: 6/6" in b)
                trig_qids = {
                    struct.unpack_from("<H", hb, 1)[0]
                    for hk, ho, hb in mscp_hist
                    if hk == 1 and ho == 35 and len(hb) >= 7 and hb[0] == 1 and struct.unpack_from("<I", hb, 3)[0] == 0
                }
                self.assertEqual(trig_qids, {422, 12, 123, 902, 64, 1751}, "//mscp 必须下发全部 6 个任务的就绪触发器")
                self.assertFalse(any(hk == 1 and ho == 36 for hk, ho, _ in mscp_hist), "//mscp 绝不可自动交付任务")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    g_ok, wp_ok, pvp_g_ok = db.execute(
                        "SELECT gold, win_points, pvp_grade FROM characters WHERE character_id=?",
                        (third_cid,),
                    ).fetchone()
                    self.assertGreaterEqual(g_ok, 30000)
                    self.assertGreaterEqual(wp_ok, 700)
                    self.assertEqual(pvp_g_ok, 0, "//mscp 准备 PVP 段位任务时绝不可修改角色实际段位")
                    qty_3104 = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3104",
                        (third_cid,),
                    ).fetchone()[0]
                    self.assertEqual(qty_3104, 6, "共享材料任务 Q12(3)+Q123(3) 必须按合计缺额补足 6 个 3104")
                    done_cnt = db.execute(
                        "SELECT COUNT(*) FROM character_completed_quests WHERE character_id=?",
                        (third_cid,),
                    ).fetchone()[0]
                    self.assertEqual(done_cnt, 0, "//mscp 执行后不应存在自动完成记录")

                # 二次 //mscp 保持幂等，不重复多发材料
                third_cli.send_chat("//mscp")
                wait_chat_contains(third_cli, b"Quests ready: 6/6")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    qty_3104_again = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3104",
                        (third_cid,),
                    ).fetchone()[0]
                    self.assertEqual(qty_3104_again, 6)

                # 手动交付 Q12、Q123 与 Q1751，确认可正常扣材选奖交付且不改变 PVP 段位
                for turnin_qid, remain_3104 in ((12, 3), (123, 0), (1751, 0)):
                    third_cli.send(36, struct.pack("<HHH", turnin_qid, 0, 1))
                    fin_rep = third_cli.wait(1, 36)
                    self.assertEqual(fin_rep[0], 1, f"手动交付任务 {turnin_qid} 应成功: {fin_rep.hex()}")
                    with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                        q_left = db.execute(
                            "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3104",
                            (third_cid,),
                        ).fetchone()[0]
                        self.assertEqual(q_left, remain_3104)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT pvp_grade FROM characters WHERE character_id=?", (third_cid,)).fetchone()[0],
                        0,
                        "交付 PVP 段位任务后角色段位仍应保持 0",
                    )

                # 11d) //style 与 //tech / //technic：城镇拒绝、本局有效、组队每人隔离、Citris2009 28字节结算覆盖与下局重置
                third_cli.send_chat("//style")
                wait_chat_contains(third_cli, b"Score locks apply only during the current dungeon.")

                # 队长 gm_reg_cli 邀普通玩家 third_cli 组队进洛兰 (dungeon=1, diff=0)
                gm_reg_cli.send(38, struct.pack("<BBHHB", 1, 2, 100, 220, 5))
                gm_reg_cli.wait(1, 38)
                gm_reg_cli.wait(0, 24)
                third_cli.send(38, struct.pack("<BBHHB", 1, 2, 120, 220, 5))
                third_cli.wait(1, 38)
                third_cli.wait(0, 24)
                gm_reg_cli.send(10, struct.pack("<HBI", third_actor, 0, 0))
                third_cli.wait(0, 7, lambda b: b[2] == 0)
                third_cli.send(11, struct.pack("<HBI", gm_reg_actor, 0, 0))
                third_cli.wait(1, 11)
                gm_reg_cli.wait(0, 8)

                gm_reg_cli.send(15, b"")
                gm_reg_cli.wait(0, 27)
                third_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                dinfo_p = gm_reg_cli.wait(0, 28)
                third_cli.wait(0, 28)
                p_bx, p_by = dinfo_p[4], dinfo_p[5]
                rm_p = gm_reg_cli.wait(0, 29)
                third_cli.wait(0, 29)
                px_cur, py_cur = rm_p[0], rm_p[1]
                gm_reg_cli.send(40, b"")
                third_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                third_cli.wait(0, 30)

                # 普通玩家 third_cli 使用地下城默认频道 (chat_type=2) 校验参数边界并锁定 style=70、tech=70；队长 gm_reg_cli 不锁分
                third_cli.send_chat("//style 71", chat_type=2)
                wait_chat_contains(third_cli, b"Score must be 0-70.")
                third_cli.send_chat("//tech -1", chat_type=2)
                wait_chat_contains(third_cli, b"Score must be 0-70.")
                third_cli.send_chat("//style", chat_type=2)
                wait_chat_contains(third_cli, b"style: 70 (this dungeon)")
                third_cli.send_chat("//technic 70", chat_type=2)
                wait_chat_contains(third_cli, b"tech: 70 (this dungeon)")

                # 队长一路清怪到 Boss 触发通关 NOTI 31
                p_visited = {(px_cur, py_cur)}
                p_stack = [(px_cur, py_cur)]
                while (px_cur, py_cur) != (p_bx, p_by):
                    gm_reg_cli.send_chat("//killall")
                    cands = sorted(
                        [(px_cur + dx, py_cur + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= px_cur + dx < 8 and 0 <= py_cur + dy < 8 and (px_cur + dx, py_cur + dy) not in p_visited],
                        key=lambda pt: abs(pt[0] - p_bx) + abs(pt[1] - p_by),
                    )
                    moved_to = None
                    for nx, ny in cands:
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        dl_m = time.monotonic() + 10.0
                        while time.monotonic() < dl_m:
                            pk, po, pb = read_server_packet(gm_reg_cli.sock)
                            if (pk, po) == (0, 29):
                                moved_to = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48) and pb not in (b"\x01", b"\x00\x00"):
                                break
                        if moved_to is not None:
                            break
                    if moved_to is None:
                        p_stack.pop()
                        nx, ny = p_stack[-1]
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        rm_p = gm_reg_cli.wait(0, 29)
                        px_cur, py_cur = rm_p[0], rm_p[1]
                    else:
                        px_cur, py_cur = moved_to
                        p_visited.add((px_cur, py_cur))
                        p_stack.append((px_cur, py_cur))
                    third_cli.wait(0, 29)
                    gm_reg_cli.send(40, b"")
                    third_cli.send(40, b"")
                    gm_reg_cli.wait(0, 30)
                    third_cli.wait(0, 30)
                gm_reg_cli.send_chat("//killall")
                gm_reg_cli.wait(0, 31)
                third_cli.wait(0, 31)

                # 双方均上报极低原始分的 Citris2009 28 字节 CMD 49（style=1, tech=2, hit=0, rank=0）
                low_cmd49 = struct.pack("<6HiHHHHi", 0, 0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0)
                gm_reg_cli.send(49, low_cmd49)
                third_cli.send(49, low_cmd49)
                leader_noti34 = gm_reg_cli.wait(0, 34)
                member_noti34 = third_cli.wait(0, 34)
                gm_reg_cli.wait(0, 35)
                third_cli.wait(0, 35)
                self.assertEqual(leader_noti34[0], 0, f"未锁分的队长应保持 F 级 (rank=0)，不应被队友锁分污染: {leader_noti34.hex()}")
                self.assertEqual(member_noti34[0], 99, f"锁满 70+70 的普通队员应按锁定值结算为 SSS (rank=99): {member_noti34.hex()}")
                self.assertEqual(member_noti34[6], 100, f"锁满 70+70 的普通队员结算得分应为 100: {member_noti34.hex()}")

                # 完成组队翻牌并回城再重进洛兰验证锁分已清除（下局未发 //style //tech 时恢复低分）
                for pc, card_idx in ((gm_reg_cli, 0), (third_cli, 1)):
                    pc.send(72, b"\x01")
                    pc.send(73, struct.pack("<HHHH", 1, 1, 0, 0))
                    pc.wait(1, 73)
                    pc.send(74, bytes([card_idx, 0]))
                    pc.wait(1, 74)
                gm_reg_cli.send(45, b"")
                third_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)
                third_cli.wait(0, 24)
                # CMD 45 离队返城后由原残余队长 third_cli 退队，再由 gm_reg_cli 重建队伍进洛兰，验证上局 //style //tech 锁分已清除
                third_cli.send(13, b"")
                third_cli.wait(1, 13)
                gm_reg_cli.send(10, struct.pack("<HBI", third_actor, 0, 0))
                third_cli.wait(0, 7, lambda b: b[2] == 0)
                third_cli.send(11, struct.pack("<HBI", gm_reg_actor, 0, 0))
                third_cli.wait(1, 11)
                gm_reg_cli.wait(0, 8)
                gm_reg_cli.send(15, b"")
                gm_reg_cli.wait(0, 27)
                third_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 1, 0, 0, 0, 0))
                dinfo_p2 = gm_reg_cli.wait(0, 28)
                third_cli.wait(0, 28)
                p2_bx, p2_by = dinfo_p2[4], dinfo_p2[5]
                rm_p2 = gm_reg_cli.wait(0, 29)
                third_cli.wait(0, 29)
                p2x, p2y = rm_p2[0], rm_p2[1]
                gm_reg_cli.send(40, b"")
                third_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                third_cli.wait(0, 30)
                p2_visited = {(p2x, p2y)}
                p2_stack = [(p2x, p2y)]
                while (p2x, p2y) != (p2_bx, p2_by):
                    gm_reg_cli.send_chat("//killall")
                    cands = sorted(
                        [(p2x + dx, p2y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= p2x + dx < 8 and 0 <= p2y + dy < 8 and (p2x + dx, p2y + dy) not in p2_visited],
                        key=lambda pt: abs(pt[0] - p2_bx) + abs(pt[1] - p2_by),
                    )
                    moved_to = None
                    for nx, ny in cands:
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        dl_m = time.monotonic() + 10.0
                        while time.monotonic() < dl_m:
                            pk, po, pb = read_server_packet(gm_reg_cli.sock)
                            if (pk, po) == (0, 29):
                                moved_to = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48) and pb not in (b"\x01", b"\x00\x00"):
                                break
                        if moved_to is not None:
                            break
                    if moved_to is None:
                        p2_stack.pop()
                        nx, ny = p2_stack[-1]
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        rm_p2 = gm_reg_cli.wait(0, 29)
                        p2x, p2y = rm_p2[0], rm_p2[1]
                    else:
                        p2x, p2y = moved_to
                        p2_visited.add((p2x, p2y))
                        p2_stack.append((p2x, p2y))
                    third_cli.wait(0, 29)
                    gm_reg_cli.send(40, b"")
                    third_cli.send(40, b"")
                    gm_reg_cli.wait(0, 30)
                    third_cli.wait(0, 30)
                gm_reg_cli.send_chat("//killall")
                gm_reg_cli.wait(0, 31)
                third_cli.wait(0, 31)
                gm_reg_cli.send(49, low_cmd49)
                third_cli.send(49, low_cmd49)
                gm_reg_cli.wait(0, 34)
                member_noti34_next = third_cli.wait(0, 34)
                gm_reg_cli.wait(0, 35)
                third_cli.wait(0, 35)
                self.assertEqual(member_noti34_next[0], 0, f"下局新副本必须自动清除上局 //style //tech 锁分: {member_noti34_next.hex()}")
                for pc, card_idx in ((gm_reg_cli, 0), (third_cli, 1)):
                    pc.send(72, b"\x01")
                    pc.send(73, struct.pack("<HHHH", 1, 1, 0, 0))
                    pc.wait(1, 73)
                    pc.send(74, bytes([card_idx, 0]))
                    pc.wait(1, 74)
                gm_reg_cli.send(45, b"")
                third_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)
                third_cli.wait(0, 24)

                # 6z) 回归验证：组队通关任务（Q1003《适应组队通关》，原要求 2 人以上通关雷鸣废墟 dungeon=5）单人可完成并正常交付
                third_cli.send(13, b"")
                third_cli.wait(1, 13)
                gm_reg_cli.send(33, struct.pack("<H", 1003))
                q1003_acc = gm_reg_cli.wait(1, 33)
                self.assertEqual(q1003_acc[:1], b"\x01", f"接取 Q1003 失败: {q1003_acc.hex()}")
                self.assertEqual(struct.unpack_from("<HI", q1003_acc, 1), (1003, 1))
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 5, 0, 0, 0, 0))
                dinfo_q1003 = gm_reg_cli.wait(0, 28)
                q_bx, q_by = dinfo_q1003[4], dinfo_q1003[5]
                rm_q = gm_reg_cli.wait(0, 29)
                qx, qy = rm_q[0], rm_q[1]
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                q_visited = {(qx, qy)}
                q_stack = [(qx, qy)]
                while (qx, qy) != (q_bx, q_by):
                    gm_reg_cli.send_chat("//killall")
                    cands = sorted(
                        [(qx + dx, qy + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= qx + dx < 8 and 0 <= qy + dy < 8 and (qx + dx, qy + dy) not in q_visited],
                        key=lambda pt: abs(pt[0] - q_bx) + abs(pt[1] - q_by),
                    )
                    moved_to = None
                    for nx, ny in cands:
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        dl_q = time.monotonic() + 10.0
                        while time.monotonic() < dl_q:
                            pk, po, pb = read_server_packet(gm_reg_cli.sock)
                            if (pk, po) == (0, 29):
                                moved_to = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48) and pb not in (b"\x01", b"\x00\x00"):
                                break
                        if moved_to is not None:
                            break
                    if moved_to is None:
                        q_stack.pop()
                        nx, ny = q_stack[-1]
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        rm_q = gm_reg_cli.wait(0, 29)
                        qx, qy = rm_q[0], rm_q[1]
                    else:
                        qx, qy = moved_to
                        q_visited.add((qx, qy))
                        q_stack.append((qx, qy))
                    gm_reg_cli.send(40, b"")
                    gm_reg_cli.wait(0, 30)
                gm_reg_cli.send_chat("//killall")
                gm_reg_cli.wait(0, 31)
                gm_reg_cli.send(35, struct.pack("<HB", 1003, 0))
                q1003_trig = gm_reg_cli.wait(1, 35)
                self.assertEqual(
                    q1003_trig,
                    struct.pack("<BHI", 1, 1003, 0),
                    f"单人通关雷鸣废墟后 Q1003 SET_QUEST_TRIGGER 未归零完成: {q1003_trig.hex()}",
                )
                gm_reg_cli.send(49, low_cmd49)
                gm_reg_cli.wait(0, 34)
                gm_reg_cli.wait(0, 35)
                gm_reg_cli.send(72, b"\x01")
                gm_reg_cli.send(73, struct.pack("<HHHH", 1, 1, 0, 0))
                gm_reg_cli.wait(1, 73)
                gm_reg_cli.send(74, bytes([0, 0]))
                gm_reg_cli.wait(1, 74)
                gm_reg_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)
                gm_reg_cli.send(36, struct.pack("<HHH", 1003, 0, 1))
                q1003_fin = gm_reg_cli.wait(1, 36)
                self.assertEqual(q1003_fin[:1], b"\x01", f"单人完成 Q1003 后交付失败: {q1003_fin.hex()}")

                # 6z2) 回归验证：决斗等级任务（Q1751《更强的格斗家》，原需 1 段）在默认 10 级 (pvp_grade=0) 下无需 //mscp 即可直接完成交付
                gm_reg_cli.send(33, struct.pack("<H", 1751))
                q1751_acc = gm_reg_cli.wait(1, 33)
                self.assertEqual(q1751_acc[:1], b"\x01", f"接取 Q1751 失败: {q1751_acc.hex()}")
                gm_reg_cli.send(35, struct.pack("<HB", 1751, 0))
                q1751_trig = gm_reg_cli.wait(1, 35)
                self.assertEqual(
                    q1751_trig,
                    struct.pack("<BHI", 1, 1751, 0),
                    f"默认 10 级 (pvp_grade=0) 下 Q1751 SET_QUEST_TRIGGER 未归零完成: {q1751_trig.hex()}",
                )
                gm_reg_cli.send(36, struct.pack("<HHH", 1751, 0, 1))
                q1751_fin = gm_reg_cli.wait(1, 36)
                self.assertEqual(q1751_fin[:1], b"\x01", f"默认 10 级完成 Q1751 后交付失败: {q1751_fin.hex()}")

                # 12. NPC 赠礼 (CMD 236 -> GIVE_GIFT_TO_NPC) 失败错误码必须触发客户端弹窗（严禁静默 17）且合法赠礼正常结算
                # 12a) 畸形包尾填充非零 (16B 且 byte[13]!=0) -> err=1 (dnf.str[44013] 出现未知错误)
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, 73, 3171, 1) + b"\x01\x00\x00")
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x01", "畸形赠礼包应返回 [0, 1] 触发未知错误弹窗")

                # 12b) 数量为 0 -> err=22 (dnf.str[44012] 要赠送的物品数量不正确)
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, 73, 3171, 0))
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x16", "赠礼数量为 0 应返回 [0, 22]")

                # 12c) 非好感 NPC (999) / 非主背包空间 (已穿戴 space=3) -> err=7 (dnf.str[44015] 无法对该NPC赠送该物品)
                gm_reg_cli.send(236, struct.pack("<HBHII", 999, 0, 73, 3171, 1))
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x07", "非好感 NPC 赠礼应返回 [0, 7] 弹窗提示")
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 3, 0, 18000, 1))
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x07", "赠送已穿戴装备 (space=3) 应返回 [0, 7] 弹窗提示")

                # 12d) 赠送背包装备 (item=18000, 非可堆叠) -> err=19 (dnf.str[44014] 无法赠送的物品，绝不可静默返回 17)
                gm_reg_cli.send_chat("//item 18000 1")
                eq_gift_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 18000
                )
                eq_gift_slot = struct.unpack_from("<H", eq_gift_noti, 3)[0]
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, eq_gift_slot, 18000, 1))
                self.assertEqual(
                    gm_reg_cli.wait(1, 236),
                    b"\x00\x13",
                    "赠送背包装备给泽丁(58)必须返回 [0, 19] 弹出「无法赠送的物品」提醒框",
                )

                # 12e) 赠送任务栏道具 (item=3104, Begin=105) -> err=19；赠送超持仓数量材料 -> err=22；赠送合法材料 3171x5 -> 成功涨好感
                gm_reg_cli.send_chat("//item 3104 1")
                qitem_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3104
                )
                qitem_slot = struct.unpack_from("<H", qitem_noti, 3)[0]
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, qitem_slot, 3104, 1))
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x13", "赠送任务栏物品 (Begin=105) 应返回 [0, 19]")

                gm_reg_cli.send_chat("//item 3171 5")
                mat_gift_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3171
                )
                mat_gift_slot = struct.unpack_from("<H", mat_gift_noti, 3)[0]
                mat_gift_cnt = struct.unpack_from("<I", mat_gift_noti, 9)[0]
                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, mat_gift_slot, 3171, mat_gift_cnt + 10))
                self.assertEqual(gm_reg_cli.wait(1, 236), b"\x00\x16", "赠送超出持仓数量应返回 [0, 22]")

                gm_reg_cli.send(236, struct.pack("<HBHII", 58, 0, mat_gift_slot, 3171, 5))
                ok_gift_rep = gm_reg_cli.wait(1, 236)
                self.assertEqual(ok_gift_rep[0], 1, f"赠送 5 个炉岩炭 (3171) 给泽丁(58) 应成功: {ok_gift_rep.hex()}")
                self.assertEqual(struct.unpack_from("<H", ok_gift_rep, 2)[0], 58)
                new_zeldin_favor = struct.unpack_from("<H", ok_gift_rep, 21)[0]
                self.assertGreater(new_zeldin_favor, 1500, f"赠送喜欢的材料后泽丁好感度应高于默认 1500: {new_zeldin_favor}")

                # 12f) 满好感 (3200) 向凯丽 (NPC 17) 赠送最下级硬化剂 (3151) x5：
                # 即使好感数值已达上限不再增长，仍须判定 change=1 (FAVOR_UP) 并正常抽取 Lv.4 回礼池（含黄金粉末等），
                # 直至达到每日 20 次上限后才返回 change=0 / exception=2 且不消耗物品。
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    gm_cid_row = db.execute(
                        "SELECT character_id FROM character_npc_favor WHERE npc_id=58 ORDER BY version DESC LIMIT 1"
                    ).fetchone()
                    self.assertIsNotNone(gm_cid_row, "未找到已赠礼泽丁的角色记录")
                    gm_reg_cid = gm_cid_row[0]
                    db.execute(
                        "INSERT INTO character_npc_favor(character_id,npc_id,favor,gift_day,gift_count,version) "
                        "VALUES(?,17,3200,-1,0,1) "
                        "ON CONFLICT(character_id,npc_id) DO UPDATE SET favor=3200,gift_day=-1,gift_count=0,version=version+1",
                        (gm_reg_cid,),
                    )
                    db.commit()

                gm_reg_cli.send_chat("//item 3151 110")
                kiri_mat_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3151
                )
                kiri_mat_slot = struct.unpack_from("<H", kiri_mat_noti, 3)[0]
                kiri_lv4_pool = {2610003, 2610012, 2610014, 2610020, 2610027}
                kiri_rewards = []
                for attempt in range(20):
                    gm_reg_cli.send(236, struct.pack("<HBHII", 17, 0, kiri_mat_slot, 3151, 5))
                    krep = gm_reg_cli.wait(1, 236)
                    self.assertEqual(len(krep), 31, f"满好感赠礼回包长度应为 31 字节: {krep.hex()}")
                    self.assertEqual(krep[0], 1, f"第 {attempt + 1} 次满好感赠礼凯丽应成功: {krep.hex()}")
                    self.assertEqual(struct.unpack_from("<H", krep, 2)[0], 17)
                    self.assertEqual(krep[19], 1, f"满好感送喜欢材料必须返回 change=1 (FAVOR_UP): {krep.hex()}")
                    self.assertEqual(krep[20], 0, f"未达每日上限时 exception 应为 0: {krep.hex()}")
                    self.assertEqual(struct.unpack_from("<H", krep, 21)[0], 3200, "满好感数值应保持 3200")
                    rew_item, rew_cnt = struct.unpack_from("<II", krep, 23)
                    if rew_item != 0:
                        self.assertIn(rew_item, kiri_lv4_pool, f"凯丽 Lv.4 满好感回礼物品非法: {rew_item}")
                        self.assertIn(rew_cnt, (3, 5), f"凯丽 Lv.4 满好感回礼数量异常: {rew_cnt}")
                        kiri_rewards.append((rew_item, rew_cnt))
                self.assertTrue(
                    len(kiri_rewards) > 0,
                    "满好感 (3200) 连续 20 次向凯丽赠送喜欢材料必须能触发 Lv.4 回礼池（修复前恒为 0）",
                )

                # 第 21 次达到每日 20 次上限：必须返回 change=0, exception=2, reward=0 且不扣道具
                gm_reg_cli.send(236, struct.pack("<HBHII", 17, 0, kiri_mat_slot, 3151, 5))
                kcap = gm_reg_cli.wait(1, 236)
                self.assertEqual(kcap[0], 1)
                self.assertEqual(kcap[19], 0, f"达到每日上限时 change 应为 0: {kcap.hex()}")
                self.assertEqual(kcap[20], 2, f"达到每日上限时 exception 应为 2: {kcap.hex()}")
                self.assertEqual(struct.unpack_from("<II", kcap, 23), (0, 0), "达到每日上限时不得发回礼")

                # 12g) 单人地下城内孵化、穿戴与卸下宠物必须实时下发 NOTI 2 (USERINFO sub=0)，
                # 触发客户端 CPlayer::CreateCreature (0x004D9F70) 将宠物实体刷入/移出当前房间
                def parse_userinfo_sub0_pet(body: bytes):
                    self.assertGreaterEqual(len(body), 16)
                    self.assertEqual(body[0], 0, f"USERINFO 应为 sub=0: {body[:8].hex()}")
                    u_cnt, u_actor = struct.unpack_from("<HH", body, 1)
                    self.assertEqual(u_cnt, 1)
                    pos = 5
                    name_len = struct.unpack_from("<I", body, pos)[0]
                    pos += 4 + name_len
                    pos += 6  # job, grow/awake, level, pvpGrade, 0, siegeGhost
                    eq_cnt = body[pos]
                    pos += 1
                    equips = {}
                    for _ in range(eq_cnt):
                        e_slot = body[pos]
                        e_key = struct.unpack_from("<I", body, pos + 1)[0]
                        equips[e_slot] = e_key
                        pos += 14
                    pos += 1 + 4 + 1  # u8(0) + u32(guildId) + u8(privateStore)
                    pet_key = struct.unpack_from("<I", body, pos)[0]
                    pos += 4
                    pet_name_len = struct.unpack_from("<I", body, pos)[0]
                    pos += 4 + pet_name_len
                    pet_alive = body[pos]
                    return u_actor, equips, pet_key, pet_alive

                gm_reg_cli.send_chat("//item 63031 1")
                egg_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x07" and struct.unpack_from("<I", b, 5)[0] == 63031
                )
                egg_slot = struct.unpack_from("<H", egg_noti, 3)[0]

                # 单人进入洛兰 (dungeon=2, diff=0) 并完成进图加载
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 26)
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 2, 0, 0, 0, 0))
                gm_reg_cli.wait(0, 28)
                gm_reg_cli.wait(0, 29)
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)

                # 在单人副本内孵化贝雷斯宠物蛋 (63031 -> 63032)
                gm_reg_cli.send(105, struct.pack("<BH", 7, egg_slot))
                self.assertEqual(gm_reg_cli.wait(1, 105), b"\x01", "单人副本内孵化宠物蛋失败")
                gm_reg_cli.wait(0, 105)
                gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x07" and struct.unpack_from("<I", b, 5)[0] == 63032
                )

                # 在单人副本内穿戴宠物 63032 至穿戴槽 3:19：必须同时下发 NOTI 103 (CREATURE_STATE) 与 NOTI 2 (USERINFO sub=0)
                gm_reg_cli.send(19, struct.pack("<BHIIBHII", 7, egg_slot, 63032, 1, 3, 19, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 19)[0], 1, "单人副本内穿戴宠物失败")
                gm_reg_cli.wait(0, 103)
                equip_pet_ui = gm_reg_cli.wait(
                    0, 2, lambda b: len(b) >= 5 and b[0] == 0 and struct.unpack_from("<H", b, 3)[0] == gm_reg_actor
                )
                u_actor, u_eqs, u_pet_key, u_pet_alive = parse_userinfo_sub0_pet(equip_pet_ui)
                self.assertEqual(u_actor, gm_reg_actor)
                self.assertEqual(u_eqs.get(19), 63032, f"副本穿戴宠物后 USERINFO 装备栏 19 应为 63032: {u_eqs}")
                self.assertEqual(u_pet_key, 63032, f"副本穿戴宠物后 USERINFO petItemKey 应为 63032: got {u_pet_key}")
                self.assertEqual(u_pet_alive, 1, f"副本穿戴满饱食度宠物后 USERINFO petAlive 应为 1: got {u_pet_alive}")

                # 在单人副本内卸下宠物：同样必须实时下发 NOTI 2 (USERINFO sub=0) 且 petItemKey=0
                gm_reg_cli.send(19, struct.pack("<BHIIBHII", 7, egg_slot, 0, 0, 3, 19, 63032, 1))
                self.assertEqual(gm_reg_cli.wait(1, 19)[0], 1, "单人副本内卸下宠物失败")
                unequip_pet_ui = gm_reg_cli.wait(
                    0, 2, lambda b: len(b) >= 5 and b[0] == 0 and struct.unpack_from("<H", b, 3)[0] == gm_reg_actor
                )
                u_actor2, u_eqs2, u_pet_key2, u_pet_alive2 = parse_userinfo_sub0_pet(unequip_pet_ui)
                self.assertEqual(u_actor2, gm_reg_actor)
                self.assertNotIn(19, u_eqs2, f"副本卸下宠物后 USERINFO 装备栏不应保留槽位 19: {u_eqs2}")
                self.assertEqual(u_pet_key2, 0, f"副本卸下宠物后 USERINFO petItemKey 应为 0: got {u_pet_key2}")
                self.assertEqual(u_pet_alive2, 0, f"副本卸下宠物后 USERINFO petAlive 应为 0: got {u_pet_alive2}")

                # 12h) 公会经验实时同步、博肯门槛升级 (CMD 76) 与 GM 调级 (//guild level up) 回归验证
                gm_reg_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)
                gm_reg_cli.wait(0, 36)

                def parse_guild_info_noti(body: bytes):
                    pos = 0
                    nlen = struct.unpack_from("<I", body, pos)[0]
                    pos += 4
                    gname = body[pos : pos + nlen].decode("utf-8", errors="replace")
                    pos += nlen
                    is_master, g_level, g_flag = struct.unpack_from("<BBB", body, pos)
                    pos += 3
                    g_members = struct.unpack_from("<H", body, pos)[0]
                    pos += 2
                    pos += 1  # const 2
                    g_points = struct.unpack_from("<I", body, pos)[0]
                    pos += 4
                    g_rank = body[pos]
                    pos += 1
                    g_exp = struct.unpack_from("<I", body, pos)[0]
                    pos += 4
                    g_gsp = struct.unpack_from("<H", body, pos)[0]
                    return gname, is_master, g_level, g_members, g_exp, g_gsp

                gm_reg_cli.send_chat("//gold 2000000")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                # 创建 1 级公会
                gm_reg_cli.send(168, b"")
                g_name_raw = b"CitrisUp"
                g_addr_raw = b"citrisup"
                gm_reg_cli.send(166, struct.pack("<I", len(g_name_raw)) + g_name_raw)
                self.assertEqual(gm_reg_cli.wait(1, 166), b"\x01", "公会名重名校验应通过")
                gm_reg_cli.send(167, struct.pack("<I", len(g_addr_raw)) + g_addr_raw)
                self.assertEqual(gm_reg_cli.wait(1, 167), b"\x01", "公会主页校验应通过")
                gm_reg_cli.send(71, b"")
                self.assertEqual(gm_reg_cli.wait(1, 71), b"\x01", "创建公会应成功")
                g0_noti = gm_reg_cli.wait(0, 70)
                g0_name, g0_master, g0_lv, g0_mem, g0_exp, g0_gsp = parse_guild_info_noti(g0_noti)
                self.assertEqual((g0_name, g0_master, g0_lv, g0_exp, g0_gsp), ("CitrisUp", 1, 0, 0, 0))

                # 经验不足时发送 CMD 76 (CALL_GUILD_LEVEL_UP) 必须返回错误 84
                gm_reg_cli.send(76, b"")
                self.assertEqual(gm_reg_cli.wait(1, 76), b"\x00\x54", "经验不足时升级公会应返回 [0, 84]")

                # 刷冰雪宫殿 (dungeon=44, basis=50，匹配 Lv.50 无等级压制) 通关一次：服务端必须实时下发更新后 NOTI 70 且 experience > 0
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 26)
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 44, 0, 0, 0, 0))
                gd_info = gm_reg_cli.wait(0, 28)
                gboss_x, gboss_y = gd_info[4], gd_info[5]
                gstart_map = gm_reg_cli.wait(0, 29)
                gcur_x, gcur_y = gstart_map[0], gstart_map[1]
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)

                g_visited = {(gcur_x, gcur_y)}
                g_stack = [(gcur_x, gcur_y)]
                while (gcur_x, gcur_y) != (gboss_x, gboss_y):
                    gm_reg_cli.send_chat("//killall")
                    cands = sorted(
                        [(gcur_x + dx, gcur_y + dy) for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))
                         if 0 <= gcur_x + dx < 8 and 0 <= gcur_y + dy < 8 and (gcur_x + dx, gcur_y + dy) not in g_visited],
                        key=lambda p: abs(p[0] - gboss_x) + abs(p[1] - gboss_y),
                    )
                    moved = None
                    for nx, ny in cands:
                        gm_reg_cli.send(48, bytes([nx, ny]))
                        dl = time.monotonic() + 10.0
                        while time.monotonic() < dl:
                            pk, po, pb = read_server_packet(gm_reg_cli.sock)
                            if (pk, po) == (0, 29):
                                moved = (pb[0], pb[1])
                                break
                            if (pk, po) == (1, 48):
                                break
                        if moved is not None:
                            break
                    if moved is None:
                        g_stack.pop()
                        px, py = g_stack[-1]
                        gm_reg_cli.send(48, bytes([px, py]))
                        bm = gm_reg_cli.wait(0, 29)
                        gcur_x, gcur_y = bm[0], bm[1]
                    else:
                        gcur_x, gcur_y = moved
                        g_visited.add((gcur_x, gcur_y))
                        g_stack.append((gcur_x, gcur_y))
                    gm_reg_cli.send(40, b"")
                    gm_reg_cli.wait(0, 30)

                gm_reg_cli.send_chat("//killall")
                gm_reg_cli.wait(0, 31)
                gm_reg_cli.send(49, b"\x64")
                _, gsettle_hist = gm_reg_cli.wait_with_history(0, 35)
                gm_reg_cli.send(45, b"")
                _, gclear_hist = gm_reg_cli.wait_with_history(0, 36)
                g_exp_notis = [b for k, op, b in (gsettle_hist + gclear_hist) if (k, op) == (0, 70)]
                if not g_exp_notis:
                    g_exp_notis.append(gm_reg_cli.wait(0, 70))
                _, _, g1_lv, _, g1_exp, g1_gsp = parse_guild_info_noti(g_exp_notis[-1])
                self.assertEqual(g1_lv, 0)
                self.assertGreater(g1_exp, 0, "通关地下城后必须实时收到包含新增公会经验的 NOTI 70（修复前被签名屏蔽）")

                # 模拟队友将公会经验推进至 1300，验证打开公会面板 (CMD 70 CALL_GUILD_MEMBERS) 实时同步最新经验
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    db.execute("UPDATE guild_state SET experience=1300 WHERE master=?", (gm_reg_cid,))
                    db.commit()
                gm_reg_cli.send(70, b"")
                g_panel_noti = gm_reg_cli.wait(0, 70)
                _, _, _, _, g_panel_exp, _ = parse_guild_info_noti(g_panel_noti)
                self.assertEqual(g_panel_exp, 1300, "拉取公会成员列表时应同步最新公会经验 1300")
                gm_reg_cli.wait(1, 70)

                # 再推进至 1 级升级门槛 1350 并同步，再发 CMD 76 正常升级到 2 级（level=1, gsp=1, 扣 30 万金币）
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    gold_before_up = db.execute("SELECT gold FROM characters WHERE character_id=?", (gm_reg_cid,)).fetchone()[0]
                    db.execute("UPDATE guild_state SET experience=1350 WHERE master=?", (gm_reg_cid,))
                    db.commit()
                gm_reg_cli.send(70, b"")
                g_ready_noti = gm_reg_cli.wait(0, 70)
                self.assertEqual(parse_guild_info_noti(g_ready_noti)[4], 1350)
                gm_reg_cli.wait(1, 70)

                gm_reg_cli.send(76, b"")
                self.assertEqual(gm_reg_cli.wait(1, 76), b"\x01", "满经验升级 1->2 级公会应成功")
                g_up_noti = gm_reg_cli.wait(0, 70)
                _, _, g_up_lv, _, g_up_exp, g_up_gsp = parse_guild_info_noti(g_up_noti)
                self.assertEqual((g_up_lv, g_up_exp, g_up_gsp), (1, 1350, 1))
                with closing(sqlite3.connect(db_file, timeout=10)) as db:
                    gold_after_up = db.execute("SELECT gold FROM characters WHERE character_id=?", (gm_reg_cid,)).fetchone()[0]
                self.assertEqual(gold_before_up - gold_after_up, 300000, "1->2 级公会升级应扣除会长 300000 金币")

                # GM 指令 //guild level up 升至 3 级：提示 1-based 等级 3，且实时同步 level=2, gsp=2, experience>=4894
                gm_reg_cli.send_chat("//guild level up")
                gm_gup_noti = gm_reg_cli.wait(0, 70)
                _, _, gm_g_lv, _, gm_g_exp, gm_g_gsp = parse_guild_info_noti(gm_gup_noti)
                self.assertEqual((gm_g_lv, gm_g_gsp), (2, 2))
                self.assertGreaterEqual(gm_g_exp, 4894, "GM 升至 3 级公会时应补齐至 2->3 级保底累计经验 4894 防止经验条倒扣")
                gm_gup_chat = gm_reg_cli.wait(0, 12, lambda b: b"Guild level updated to 3." in b)
                self.assertIn(b"Guild level updated to 3.", gm_gup_chat)

                # 12i) 赛丽亚房间代币商人奥菲利亚 (shop=7000, tokenshop.shp) 购买与边界防绕过校验
                gm_reg_cli.send_chat("//item 100000001 100")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 100000001)

                # 购买古代装扮合成器 (40001000 x1，需 60 个代币 100000001)
                gm_reg_cli.send(21, struct.pack("<III", 40001000, 1, 7000))
                tok_rep1 = gm_reg_cli.wait(1, 21)
                self.assertEqual(tok_rep1[0], 1, f"代币商店 7000 购买 40001000 失败: {tok_rep1.hex()}")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                # 购买深渊邀请函礼盒 (100000005 x2，需 2 个代币 100000001)
                gm_reg_cli.send(21, struct.pack("<III", 100000005, 2, 7000))
                tok_rep2 = gm_reg_cli.wait(1, 21)
                self.assertEqual(tok_rep2[0], 1, f"代币商店 7000 购买 100000005 x2 失败: {tok_rep2.hex()}")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                # 剩余 38 个代币不足 60 时再次购买 40001000 必须拒绝且不扣币
                gm_reg_cli.send(21, struct.pack("<III", 40001000, 1, 7000))
                tok_rep_insuff = gm_reg_cli.wait(1, 21)
                self.assertEqual(tok_rep_insuff[0], 0, f"代币不足时不应允许购买: {tok_rep_insuff.hex()}")

                # 城镇状态下仍禁止伪造购买地下城通关德利拉商店 (shop=1000)
                gm_reg_cli.send(21, struct.pack("<III", 1016, 1, 1000))
                town_delilah = gm_reg_cli.wait(1, 21)
                self.assertEqual(town_delilah[:2], b"\x00\x11", f"城镇中仍应拒绝购买地下城德利拉商店 1000: {town_delilah.hex()}")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    tok_rem = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=100000001",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                    got_40001000 = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=40001000",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                    got_100000005 = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=100000005",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                self.assertEqual((tok_rem, got_40001000, got_100000005), (38, 1, 2), "代币商店扣币或发货数量不符")

                # 12i-2) 异界管理校将杜罗西商店 (shop=34, EquipmentShop18.shp) 远古二套装购买回归（验证客户端过滤重排后按 itemId 购买畅通）
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    mat_3248_before = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3248",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                gm_reg_cli.send_chat("//item 3248 300")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3248)
                gm_reg_cli.send(21, struct.pack("<III", 180086, 1, 34))
                doro_rep = gm_reg_cli.wait(1, 21)
                self.assertEqual(doro_rep[0], 1, f"杜罗西商店 34 购买 180086 失败: {doro_rep.hex()}")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    mat_3248_after = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=3248",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                    got_180086 = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=180086",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                self.assertEqual(mat_3248_after, mat_3248_before + 300 - 225, "杜罗西商店 34 购买 180086 未正确扣除 225 个特级邪念结晶")
                self.assertGreaterEqual(got_180086, 1, "杜罗西商店 34 购买 180086 未入包")

                # 12j) 死亡之塔 (11000) 与迷妄之塔 (11001) Citris2009 NOTI 154/155 逐字节线格式、刷怪击杀与跨层推进闭环
                def parse_citris_start_death_tower_map(payload: bytes):
                    r = SliceReader(payload)
                    floor_no, room_seed, map_id, mob_cnt = struct.unpack("<HIHB", r.take(9))
                    mobs = []
                    for _ in range(mob_cnt):
                        plc, muid, tpl, mlvl, mkind, sp_f, sp_i = struct.unpack("<BHHBBBB", r.take(9))
                        mobs.append((plc, muid, tpl, mlvl, mkind, sp_f, sp_i))
                    drop_cnt = r.u8()
                    r.take(drop_cnt * 16)
                    self.assertEqual(
                        r.pos,
                        len(payload),
                        f"Citris2009 NOTI 155 必须与 DNF.exe 0x00429EB0 9B/怪布局严格等长: parsed={r.pos} total={len(payload)}",
                    )
                    return floor_no, room_seed, map_id, mobs

                # 记录发放前的死神的邀请函 (4183) 数量，再额外发放 3 张
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    inv_4183_before = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=4183",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                gm_reg_cli.send_chat("//item 4183 3")
                gm_reg_cli.wait(0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 4183)

                # 进入死亡之塔 (dungeon=11000)：校验 NOTI 154、1 层怪物 (map=30001)、2 层 APC (map=30002) 与 3 层推进 (map=30003)
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 11000, 0, 0, 0, 0))
                t154 = gm_reg_cli.wait(0, 154)
                self.assertEqual(len(t154), 6)
                self.assertEqual(struct.unpack("<IH", t154), (11000, 45))

                t155_f1 = gm_reg_cli.wait(0, 155)
                f1_no, _, f1_map, f1_mobs = parse_citris_start_death_tower_map(t155_f1)
                self.assertEqual((f1_no, f1_map, len(f1_mobs)), (1, 30001, 3))
                self.assertEqual([m[0] for m in f1_mobs], [0, 1, 2])
                self.assertEqual([m[2] for m in f1_mobs], [55001, 55001, 55001])
                self.assertTrue(all(m[5] == 0 and m[6] == 0 for m in f1_mobs))

                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)

                # 未清怪前直接上报 stage=2 或切层必须被服务端拒绝 (error=19)
                gm_reg_cli.send(169, struct.pack("<BHHHH", 2, 0, 0, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x00\x13")
                gm_reg_cli.send(48, struct.pack("<BB", 1, 0))
                self.assertEqual(gm_reg_cli.wait(1, 48), b"\x00\x13")

                # 正常开战 stage=1 -> 击杀 1 层全部 3 只怪 -> 清层 stage=2 -> 切入第 2 层 (APC)
                gm_reg_cli.send(169, b"\x01")
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                for _, muid, _, _, _, _, _ in f1_mobs:
                    gm_reg_cli.send(42, struct.pack("<HH", muid, gm_reg_actor))
                    n38 = gm_reg_cli.wait(0, 38)
                    self.assertEqual(struct.unpack_from("<H", n38, 0)[0], muid)

                gm_reg_cli.send(169, struct.pack("<BHHHH", 2, 100, 0, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                gm_reg_cli.send(48, struct.pack("<BB", 0, 0))

                t155_f2 = gm_reg_cli.wait(0, 155)
                f2_no, _, f2_map, f2_mobs = parse_citris_start_death_tower_map(t155_f2)
                self.assertEqual((f2_no, f2_map, len(f2_mobs)), (2, 30002, 1))
                self.assertEqual((f2_mobs[0][0], f2_mobs[0][2], f2_mobs[0][4]), (0, 600, 5))

                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                gm_reg_cli.send(169, b"\x01")
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                gm_reg_cli.send(42, struct.pack("<HH", f2_mobs[0][1], gm_reg_actor))
                n38_f2 = gm_reg_cli.wait(0, 38)
                self.assertEqual(struct.unpack_from("<H", n38_f2, 0)[0], f2_mobs[0][1])

                gm_reg_cli.send(169, struct.pack("<BHHHH", 2, 100, 0, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                gm_reg_cli.send(48, struct.pack("<BB", 1, 0))

                t155_f3 = gm_reg_cli.wait(0, 155)
                f3_no, _, f3_map, f3_mobs = parse_citris_start_death_tower_map(t155_f3)
                self.assertEqual((f3_no, f3_map, len(f3_mobs)), (3, 30003, 1))
                self.assertEqual((f3_mobs[0][0], f3_mobs[0][2], f3_mobs[0][4]), (0, 5004, 5))
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                gm_reg_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)

                # 进入迷妄之塔 (dungeon=11001)：校验 NOTI 154、1 层 (map=31001) 清怪并推进到 2 层 (map=31002)
                gm_reg_cli.send(15, b"")
                self.assertEqual(gm_reg_cli.wait(1, 15), b"\x00\x15")
                gm_reg_cli.wait(0, 27)
                gm_reg_cli.send(16, struct.pack("<HBBBB", 11001, 0, 0, 0, 0))
                i154 = gm_reg_cli.wait(0, 154)
                self.assertEqual(len(i154), 6)
                self.assertEqual(struct.unpack("<IH", i154), (11001, 25))

                i155_f1 = gm_reg_cli.wait(0, 155)
                if1_no, _, if1_map, if1_mobs = parse_citris_start_death_tower_map(i155_f1)
                self.assertEqual((if1_no, if1_map, len(if1_mobs)), (1, 31001, 3))
                self.assertEqual([m[0] for m in if1_mobs], [0, 1, 2])
                self.assertEqual([m[2] for m in if1_mobs], [4, 4, 4])

                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                gm_reg_cli.send(169, b"\x01")
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                for _, muid, _, _, _, _, _ in if1_mobs:
                    gm_reg_cli.send(42, struct.pack("<HH", muid, gm_reg_actor))
                    n38_i = gm_reg_cli.wait(0, 38)
                    self.assertEqual(struct.unpack_from("<H", n38_i, 0)[0], muid)

                gm_reg_cli.send(169, struct.pack("<BHHHH", 2, 100, 0, 0, 0))
                self.assertEqual(gm_reg_cli.wait(1, 169), b"\x01")
                gm_reg_cli.send(48, struct.pack("<BB", 0, 0))

                i155_f2 = gm_reg_cli.wait(0, 155)
                if2_no, _, if2_map, if2_mobs = parse_citris_start_death_tower_map(i155_f2)
                self.assertEqual((if2_no, if2_map, len(if2_mobs)), (2, 31002, 7))
                self.assertEqual([m[0] for m in if2_mobs], [0, 1, 2, 3, 4, 5, 6])
                gm_reg_cli.send(40, b"")
                gm_reg_cli.wait(0, 30)
                gm_reg_cli.send(45, b"")
                gm_reg_cli.wait(0, 24)

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    inv_4183 = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=4183",
                        (gm_reg_cid,),
                    ).fetchone()[0]
                self.assertEqual(
                    inv_4183,
                    inv_4183_before + 1,
                    f"进死亡之塔+迷妄之塔各扣 1 张死神的邀请函后应为 {inv_4183_before + 1} 张，实际: {inv_4183}",
                )

                # 12k) Citris 2009 拍卖行上架 (CMD 193)、我上架的物品 (CMD 198, 79B/行)、搜索 (CMD 196, 91B/行)、
                #      竞拍 (CMD 195)、我竞拍的物品 (CMD 199, 87B/行) 与撤单 (CMD 194) 逐字节线格式闭环
                gm_reg_cli.send_chat("//gold 200000")
                gm_reg_cli.wait(0, 14)
                gm_reg_cli.send_chat("//item 3037 10")
                auc_item_noti = gm_reg_cli.wait(
                    0, 14, lambda b: b[:1] == b"\x00" and struct.unpack_from("<I", b, 5)[0] == 3037
                )
                auc_slot = struct.unpack_from("<H", auc_item_noti, 3)[0]

                gm_reg_cli.send(193, struct.pack("<BBIIII", 0, auc_slot, 3037, 5, 12345, 54321))
                self.assertEqual(gm_reg_cli.wait(1, 193), b"\x01", "拍卖行上架 3037 x5 必须返回 [1]")

                # CMD 198 (AUCTION_MY_REGISTED_ITEM_INFO): u8(1) + u8(cnt) + cnt * 79B (0x4F)
                gm_reg_cli.send(198, b"")
                r198 = gm_reg_cli.wait(1, 198)
                self.assertEqual(
                    len(r198), 2 + 79,
                    f"Citris2009 CMD 198 单条回包必须为 81 字节 (2 + 79B/行)，实际 {len(r198)}B: {r198.hex()}",
                )
                self.assertEqual((r198[0], r198[1]), (1, 1))
                auc_id, auc_bid, auc_buyout = struct.unpack_from("<QII", r198, 2)
                auc_bidder_raw = r198[18:31].split(b"\x00", 1)[0]
                auc_hours = r198[31]
                auc_sealed, auc_item_key, auc_attr, auc_add_info = struct.unpack_from("<BIBI", r198, 32)
                self.assertGreater(auc_id, 0)
                self.assertEqual((auc_bid, auc_buyout), (12345, 54321))
                self.assertEqual(auc_bidder_raw, b"", "无人竞拍时 CMD 198 当前竞拍者字段应为空")
                self.assertGreater(auc_hours, 0)
                self.assertEqual((auc_item_key, auc_add_info), (3037, 5))

                # CMD 196 (AUCTION_SEARCH_BY_ITEM_KEY): u8(1) + u32(total) + u16(cnt) + cnt * 91B (0x5B, 无末尾 4B)
                gm_reg_cli.send(196, struct.pack("<IBBBHI", 0, 0, 31, 1, 0xFFFF, 3037))
                r196 = gm_reg_cli.wait(1, 196)
                self.assertEqual(
                    len(r196), 7 + 91,
                    f"Citris2009 CMD 196 单条回包必须为 98 字节 (7 + 91B/行)，实际 {len(r196)}B: {r196.hex()}",
                )
                self.assertEqual(struct.unpack_from("<BIH", r196, 0), (1, 1, 1))
                s_id, s_bid, s_buyout, s_avg = struct.unpack_from("<QIII", r196, 7)
                s_seller = r196[27:48].split(b"\x00", 1)[0]
                s_hours = r196[48]
                s_sealed, s_key, s_attr, s_add = struct.unpack_from("<BIBI", r196, 49)
                self.assertEqual((s_id, s_bid, s_buyout, s_avg), (auc_id, 12345, 54321, 0xFFFFFFFF))
                self.assertTrue(len(s_seller) > 0)
                self.assertGreater(s_hours, 0)
                self.assertEqual((s_key, s_add), (3037, 5))

                # 另一角色 third_cli (PartyThree) 竞拍 CMD 195 -> 查 CMD 199 (87B/行) 与卖家 CMD 198 当前竞拍者
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    third_aid = db.execute("SELECT account_id FROM characters WHERE character_id=?", (third_cid,)).fetchone()[0]
                gm_gold_p3 = gm_control_call(gm_port, {"account_id": third_aid, "character_id": third_cid, "command": "/gm gold 100000"})
                self.assertTrue(gm_gold_p3.get("ok"), f"GM 发金币给 third_cli 失败: {gm_gold_p3}")

                third_cli.send(195, struct.pack("<IQ", 20000, auc_id))
                self.assertEqual(third_cli.wait(1, 195), b"\x01", "竞拍 20000 金币应返回 [1]")

                # CMD 199 (AUCTION_MY_BIDDING_INFO): u8(1) + u16(cnt) + cnt * 87B (0x57)
                third_cli.send(199, b"")
                r199 = third_cli.wait(1, 199)
                self.assertEqual(
                    len(r199), 3 + 87,
                    f"Citris2009 CMD 199 单条回包必须为 90 字节 (3 + 87B/行)，实际 {len(r199)}B: {r199.hex()}",
                )
                self.assertEqual(struct.unpack_from("<BH", r199, 0), (1, 1))
                b_id, b_bid, b_buyout = struct.unpack_from("<QII", r199, 3)
                b_my_bid, b_pad = struct.unpack_from("<II", r199, 32)
                b_hours = r199[40]
                b_sealed, b_key, b_attr, b_add = struct.unpack_from("<BIBI", r199, 41)
                self.assertEqual((b_id, b_bid, b_buyout, b_my_bid, b_pad), (auc_id, 20000, 54321, 20000, 0))
                self.assertGreater(b_hours, 0)
                self.assertEqual((b_key, b_add), (3037, 5))

                gm_reg_cli.send(198, b"")
                r198_bidded = gm_reg_cli.wait(1, 198)
                self.assertEqual(len(r198_bidded), 2 + 79)
                self.assertEqual(struct.unpack_from("<I", r198_bidded, 10)[0], 20000)
                self.assertEqual(r198_bidded[18:31].split(b"\x00", 1)[0], b"PartyThree")

                # 撤单清理 CMD 194
                gm_reg_cli.send(194, struct.pack("<Q", auc_id))
                self.assertEqual(gm_reg_cli.wait(1, 194), b"\x01", "撤单应返回 [1]")
                gm_reg_cli.send(198, b"")
                self.assertEqual(gm_reg_cli.wait(1, 198), b"\x01\x00", "撤单后我上架的物品列表应为空")

                # 12l) 背包整理自动合并同类兼容堆叠、强化/增幅跨格扣料与副职业炼金跨格扣料/错误码回归
                # 12l-1) 背包整理 (CMD 20, space=0) 自动合并材料栏同类堆叠且保留快捷栏 3..8
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("UPDATE characters SET gold=50000000 WHERE character_id=?", (auto_cid,))
                    db.execute(
                        "DELETE FROM character_item_locks WHERE character_id=? AND item_space=0 AND slot_index IN (3,16,73,74,75,76)",
                        (auto_cid,),
                    )
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND (slot_index IN (3,16) OR slot_index BETWEEN 41 AND 45 OR slot_index BETWEEN 73 AND 104)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 3, 3171, 2), (?, 0, 73, 3171, 3), (?, 0, 75, 3171, 50)",
                        (auto_cid, auto_cid, auto_cid),
                    )
                    db.commit()

                auto_cli.send(20, b"\x00")
                self.assertEqual(auto_cli.wait(1, 20), b"\x01\x00", "主背包整理应返回成功 [1, 0]")
                auto_cli.wait(0, 13)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    q_row = db.execute(
                        "SELECT item_key, item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=3",
                        (auto_cid,),
                    ).fetchone()
                    m73_row = db.execute(
                        "SELECT item_key, item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=73",
                        (auto_cid,),
                    ).fetchone()
                    m75_cnt = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=75",
                        (auto_cid,),
                    ).fetchone()[0]
                    self.assertEqual(q_row, (3171, 2), "背包整理不得改动或合并快捷栏槽位 3")
                    self.assertEqual(m73_row, (3171, 53), "背包整理应将材料栏 73(3) 与 75(50) 同类堆叠合并为 53")
                    self.assertEqual(m75_cnt, 0, "被合并抽空的材料槽 75 应清空")

                # 12l-2) 凯丽强化 (mode=0) 与克伦特增幅 (mode=1) 跨格扣料及总量不足拒付
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index IN (3, 16, 73, 74)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed, enhance_type, enhance_value) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 9, 50, 0, 0)",
                        (auto_cid,),
                    )
                    # +9 -> +10 需 10 个炉岩炭 3171：拆为槽 73(6个) + 槽 74(6个)，单格均不足但总量 12 >= 10
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 73, 3171, 6), (?, 0, 74, 3171, 6)",
                        (auto_cid, auto_cid),
                    )
                    db.commit()

                auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                split_upg_rep = auto_cli.wait(1, 83)
                self.assertEqual(split_upg_rep[0], 1, f"跨格强化应当成功: {split_upg_rep.hex()}")
                self.assertEqual(struct.unpack_from("<I", split_upg_rep, 4)[0], 0, "跨格强化后主材料槽 73 应下发剩余 0")
                auto_cli.wait(0, 14)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cnt73 = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=73",
                        (auto_cid,),
                    ).fetchone()[0]
                    cnt74 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=74",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(cnt73, 0, "强化主材料槽 73 (6个) 用尽后应删空")
                    self.assertEqual(cnt74, (2,), "强化应跨格从槽 74 (6个) 补扣 4 个，剩余 2 个")

                # 增幅跨格扣料 (mode=1, 矛盾的结晶体 3242: 槽 73=4 + 槽 74=8 -> 需 10)
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index IN (16, 73, 74)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed, enhance_type, enhance_value) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 9, 50, 3, 30)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 73, 3242, 4), (?, 0, 74, 3242, 8)",
                        (auto_cid, auto_cid),
                    )
                    db.commit()

                auto_cli.send(83, struct.pack("<BHIH", 1, 16, 27020, 73))
                split_amp_rep = auto_cli.wait(1, 83)
                self.assertEqual(split_amp_rep[0], 1, f"跨格增幅应当成功: {split_amp_rep.hex()}")
                self.assertEqual(struct.unpack_from("<I", split_amp_rep, 4)[0], 0)
                auto_cli.wait(0, 14)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    cnt73 = db.execute(
                        "SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=73",
                        (auto_cid,),
                    ).fetchone()[0]
                    cnt74 = db.execute(
                        "SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=74",
                        (auto_cid,),
                    ).fetchone()
                    self.assertEqual(cnt73, 0, "增幅主材料槽 73 (4个) 用尽后应删空")
                    self.assertEqual(cnt74, (2,), "增幅应跨格从槽 74 (8个) 补扣 6 个，剩余 2 个")

                # 总量不足时（槽 73=6 + 槽 74=3 < 10）应返回 Fail(22) 且零扣料
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index IN (16, 73, 74)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability, item_attr, quality_seed, enhance_type, enhance_value) "
                        "VALUES(?, 0, 16, 27020, 1, 35, 9, 50, 0, 0)",
                        (auto_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 73, 3171, 6), (?, 0, 74, 3171, 3)",
                        (auto_cid, auto_cid),
                    )
                    db.commit()

                auto_cli.send(83, struct.pack("<BHIH", 0, 16, 27020, 73))
                self.assertEqual(auto_cli.wait(1, 83), b"\x00\x16", "材料总量不足时强化应返回 Fail(22)")

                # 12l-3) 副职业炼金制备 (CMD 252 -> 257)：跨格扣料成功，且不再将等级/配方错误误报为材料不足 (21)
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "UPDATE characters SET expert_job=2, expert_exp=0, expert_revision=expert_revision+1 WHERE character_id=?",
                        (third_cid,),
                    )
                    db.execute(
                        "DELETE FROM character_skills WHERE character_id=? AND tree_index=0 AND skill_id=193",
                        (third_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_skills(character_id, tree_index, slot_index, skill_id, skill_level) "
                        "VALUES(?, 0, 200, 193, 1)",
                        (third_cid,),
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO character_expert_recipes(character_id, recipe_id) "
                        "VALUES(?, 2600149), (?, 2600071)",
                        (third_cid, third_cid),
                    )
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND item_space=0 AND (slot_index IN (3,4,5) OR slot_index BETWEEN 41 AND 45 OR slot_index BETWEEN 137 AND 145)",
                        (third_cid,),
                    )
                    # 2600149 需要 2610001 x2 + 2610002 x2，故意把各材料拆进快捷栏 3..4 和副职材料栏 137..139
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) "
                        "VALUES(?, 0, 3, 2610001, 1), (?, 0, 137, 2610001, 1), (?, 0, 138, 2610002, 1), (?, 0, 139, 2610002, 1)",
                        (third_cid, third_cid, third_cid, third_cid),
                    )
                    db.commit()

                third_cli.send(252, struct.pack("<IB", 2600149, 1))
                alch_ok = third_cli.wait(1, 252)
                self.assertEqual(alch_ok[0], 1, f"跨格拆分材料炼金制备应成功: {alch_ok.hex()}")
                # 校验 Reply 252 末尾 16 字节产物明细字段（漏洞 4 对齐 DNF.exe 0x0041BBA9..0x0041BC66）
                alch_pos = 1
                alch_prod_cnt = alch_ok[alch_pos]
                alch_pos += 1 + alch_prod_cnt * 8
                alch_succ, alch_fail = struct.unpack_from("<II", alch_ok, alch_pos)
                alch_pos += 8
                alch_cons_cnt = alch_ok[alch_pos]
                alch_pos += 1 + alch_cons_cnt * 7
                alch_inline_flag = alch_ok[alch_pos]
                alch_pos += 1
                self.assertEqual(alch_succ, 1)
                self.assertEqual(alch_fail, 0)
                self.assertEqual(alch_inline_flag, 1, f"炼金制作成功应携带末尾内联产物标志 1: {alch_ok.hex()}")
                self.assertEqual(
                    len(alch_ok) - alch_pos,
                    16,
                    f"Reply 252 内联产物尾字段应严格为 16 字节，实际 {len(alch_ok) - alch_pos}: {alch_ok.hex()}",
                )
                inline_slot, inline_key, inline_cnt, _, _, _, _ = struct.unpack_from("<HIIBHBH", alch_ok, alch_pos)
                self.assertEqual((inline_key, inline_cnt), (1110, 1))
                third_cli.wait(0, 14)
                third_cli.wait(0, 219)
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    mat_left = db.execute(
                        "SELECT COALESCE(SUM(item_count), 0) FROM character_items WHERE character_id=? AND item_space=0 AND item_key IN (2610001, 2610002)",
                        (third_cid,),
                    ).fetchone()[0]
                    prod_row = db.execute(
                        "SELECT slot_index, item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=1110",
                        (third_cid,),
                    ).fetchone()
                    self.assertEqual(mat_left, 0, "炼金跨格制作后应耗尽两份材料共 4 个")
                    self.assertEqual(prod_row, (inline_slot, 1), "Lv1 炼金制作 Lv1 配方应产出 1 个 1110 且与内联产物槽位一致")

                # 材料确实不足 -> 返回 error=21 (0x15 所需材料不足)
                third_cli.send(252, struct.pack("<IB", 2600149, 1))
                self.assertEqual(third_cli.wait(1, 252), b"\x00\x15", "材料不足时应返回 error=21")

                # 熟练度等级不足 (Lv1 制作 Lv6 配方 2600071) -> 返回 error=14 (0x0E 还未达到设计图的Lv要求)，不可误报 21
                third_cli.send(252, struct.pack("<IB", 2600071, 1))
                self.assertEqual(third_cli.wait(1, 252), b"\x00\x0e", "熟练度等级不足应返回 error=14 而非 21")

                # 未学会配方 (2600150) -> 返回 error=19 (0x13 目前无法进行合成)，不可误报 21
                third_cli.send(252, struct.pack("<IB", 2600150, 1))
                self.assertEqual(third_cli.wait(1, 252), b"\x00\x13", "未学配方应返回 error=19 而非 21")

                def parse_noti14_rows(noti_body: bytes, expected_space: int) -> dict[int, tuple[int, int]]:
                    self.assertEqual(noti_body[0], expected_space, f"NOTI 14 space 应为 {expected_space}: {noti_body.hex()}")
                    row_cnt = struct.unpack_from("<H", noti_body, 1)[0]
                    self.assertEqual(
                        len(noti_body),
                        3 + row_cnt * 21,
                        f"NOTI 14 (space={expected_space}) 长度应为 {3 + row_cnt * 21}（不含 cargoCapacity），实际 {len(noti_body)}: {noti_body.hex()}",
                    )
                    parsed_rows: dict[int, tuple[int, int]] = {}
                    for r_i in range(row_cnt):
                        r_off = 3 + r_i * 21
                        r_slot, r_key, r_cnt = struct.unpack_from("<HII", noti_body, r_off)
                        parsed_rows[r_slot] = (r_key, r_cnt)
                    return parsed_rows

                # 12l-4) 漏洞 1 根治验证：邮件领取 & 仓库取出先补满未满旧格 (41: 950->1000)，剩余再开新格 (42: 50)
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("UPDATE characters SET cargo_capacity=24 WHERE character_id=?", (third_cid,))
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND ((item_space=0 AND (slot_index BETWEEN 3 AND 8 OR slot_index BETWEEN 41 AND 72)) OR item_space=2)",
                        (third_cid,),
                    )
                    # 快捷栏 3..8 占坑避免消耗品溢出优先落入快捷栏，确保新格稳定落到 42
                    for q_s in range(3, 9):
                        db.execute(
                            "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES(?, 0, ?, 1047, 1)",
                            (third_cid, q_s),
                        )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES(?, 0, 41, 1110, 950)",
                        (third_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_mail(character_id, auction_id, reason, claimed, source_key, sender, subject, body, gold, item, count, space, durability, enhance_type, enhance_value, sealed, attr, expires_at, creature_uid, created_at) "
                        "VALUES(?, NULL, 0, 0, 'e2e_split_mail_1110', 'System', 'SplitTest', 'SplitTest', 0, 1110, 100, 0, 0, 0, 0, 0, 0, 0, 0, ?)",
                        (third_cid, int(time.time())),
                    )
                    split_mail_id = db.execute(
                        "SELECT id FROM character_mail WHERE character_id=? AND source_key='e2e_split_mail_1110'",
                        (third_cid,),
                    ).fetchone()[0]
                    db.commit()

                third_cli.send(98, struct.pack("<I", split_mail_id))
                mail_claim_rep, mail_claim_hist = third_cli.wait_with_history(1, 98)
                self.assertEqual(mail_claim_rep, b"\x01" + struct.pack("<I", split_mail_id))
                mail_sync_noti = next((p for k, op, p in mail_claim_hist if k == 0 and op == 14 and p[:1] == b"\x00"), None)
                if mail_sync_noti is None:
                    mail_sync_noti = third_cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                mail_sync_rows = parse_noti14_rows(mail_sync_noti, 0)
                self.assertEqual(mail_sync_rows.get(41), (1110, 1000), f"邮件领取应先补满旧格 41 至 1000: {mail_sync_rows}")
                self.assertEqual(mail_sync_rows.get(42), (1110, 50), f"邮件领取溢出 50 应落入新格 42: {mail_sync_rows}")
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=41", (third_cid,)).fetchone(),
                        (1000,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42", (third_cid,)).fetchone(),
                        (50,),
                    )

                # 仓库取出 100 个 1110 到主背包 (41=950 -> 41=1000, 42=50)
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("DELETE FROM character_items WHERE character_id=? AND item_space=0 AND slot_index BETWEEN 41 AND 72", (third_cid,))
                    db.execute("DELETE FROM character_items WHERE character_id=? AND item_space=2", (third_cid,))
                    db.execute("INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES(?, 0, 41, 1110, 950)", (third_cid,))
                    db.execute("INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES(?, 2, 0, 1110, 120)", (third_cid,))
                    db.commit()

                third_cli.send(19, struct.pack("<BHIIBHII", 2, 0, 1110, 100, 0, 42, 0, 0))
                cargo_take_rep = third_cli.wait(1, 19)
                self.assertEqual(cargo_take_rep[0], 1, f"仓库取出溢出拆分应成功: {cargo_take_rep.hex()}")
                cargo_split_noti = third_cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                cargo_split_rows = parse_noti14_rows(cargo_split_noti, 0)
                self.assertEqual(cargo_split_rows.get(41), (1110, 1000))
                self.assertEqual(cargo_split_rows.get(42), (1110, 50))
                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=41", (third_cid,)).fetchone(),
                        (1000,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42", (third_cid,)).fetchone(),
                        (50,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=2 AND slot_index=0", (third_cid,)).fetchone(),
                        (20,),
                    )

                # 12l-5) 漏洞 2 根治验证：同空间 CMD 19 合堆后必须下发 NOTI 14（含全量合堆、部分合堆与仓库内部合堆）
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute(
                        "DELETE FROM character_items WHERE character_id=? AND ((item_space=0 AND slot_index IN (41,42,73,74)) OR item_space=2)",
                        (third_cid,),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES"
                        "(?, 0, 73, 3171, 10), (?, 0, 74, 3171, 50),"
                        "(?, 0, 41, 1110, 600), (?, 0, 42, 1110, 800),"
                        "(?, 2, 0, 3171, 15), (?, 2, 1, 3171, 25)",
                        (third_cid, third_cid, third_cid, third_cid, third_cid, third_cid),
                    )
                    db.commit()

                # 主背包全量合堆: 0:73(10) -> 0:74(50)
                third_cli.send(19, struct.pack("<BHIIBHII", 0, 73, 3171, 10, 0, 74, 3171, 50))
                self.assertEqual(third_cli.wait(1, 19)[0], 1, "主背包全量合堆 CMD 19 应成功")
                full_merge_rows = parse_noti14_rows(third_cli.wait(0, 14, lambda b: b[:1] == b"\x00"), 0)
                self.assertEqual(full_merge_rows.get(73), (0xFFFFFFFF, 0), f"全量合堆源格 73 应下发删槽 0xFFFFFFFF: {full_merge_rows}")
                self.assertEqual(full_merge_rows.get(74), (3171, 60), f"全量合堆目标格 74 应下发总量 60: {full_merge_rows}")

                # 主背包部分合堆: 0:41(600) -> 0:42(800) => 41=400, 42=1000
                third_cli.send(19, struct.pack("<BHIIBHII", 0, 41, 1110, 600, 0, 42, 1110, 800))
                self.assertEqual(third_cli.wait(1, 19)[0], 1, "主背包部分合堆 CMD 19 应成功")
                part_merge_rows = parse_noti14_rows(third_cli.wait(0, 14, lambda b: b[:1] == b"\x00"), 0)
                self.assertEqual(part_merge_rows.get(41), (1110, 400), f"部分合堆源格 41 应下发余量 400: {part_merge_rows}")
                self.assertEqual(part_merge_rows.get(42), (1110, 1000), f"部分合堆目标格 42 应下发上限 1000: {part_merge_rows}")

                # 仓库内部合堆: 2:0(15) -> 2:1(25) => NOTI 14 (space=2, 不含 cargoCapacity)
                third_cli.send(19, struct.pack("<BHIIBHII", 2, 0, 3171, 15, 2, 1, 3171, 25))
                self.assertEqual(third_cli.wait(1, 19)[0], 1, "仓库内部合堆 CMD 19 应成功")
                cargo_merge_rows = parse_noti14_rows(third_cli.wait(0, 14, lambda b: b[:1] == b"\x02"), 2)
                self.assertEqual(cargo_merge_rows.get(0), (0xFFFFFFFF, 0), f"仓库全量合堆源格 0 应下发删槽 0xFFFFFFFF: {cargo_merge_rows}")
                self.assertEqual(cargo_merge_rows.get(1), (3171, 40), f"仓库全量合堆目标格 1 应下发总量 40: {cargo_merge_rows}")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=73", (third_cid,)).fetchone()[0],
                        0,
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=74", (third_cid,)).fetchone(),
                        (60,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=41", (third_cid,)).fetchone(),
                        (400,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=42", (third_cid,)).fetchone(),
                        (1000,),
                    )
                    self.assertEqual(
                        db.execute("SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=2 AND slot_index=0", (third_cid,)).fetchone()[0],
                        0,
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=2 AND slot_index=1", (third_cid,)).fetchone(),
                        (40,),
                    )

                # 12m) 代币商店随机礼盒 (#100000002 / #100000003 / #100000000) 与远古装扮合成器 (#40001000) 端到端回归
                with closing(sqlite3.connect(db_file, timeout=5)) as db:
                    db.execute("DELETE FROM character_items WHERE character_id=? AND item_space IN (0, 1, 7)", (third_cid,))
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES"
                        "(?, 0, 8, 100000002, 1),"
                        "(?, 0, 7, 100000003, 1),"
                        "(?, 0, 43, 100000000, 1),"
                        "(?, 0, 6, 40001000, 5)",
                        (third_cid, third_cid, third_cid, third_cid),
                    )
                    db.execute(
                        "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count, durability) VALUES"
                        "(?, 1, 0, 39032, 1, 0),"
                        "(?, 1, 1, 39033, 1, 0),"
                        "(?, 1, 2, 39032, 1, 0),"
                        "(?, 1, 3, 39033, 1, 0),"
                        "(?, 1, 4, 39000, 1, 0),"
                        "(?, 1, 5, 39001, 1, 0)",
                        (third_cid, third_cid, third_cid, third_cid, third_cid, third_cid),
                    )
                    db.commit()

                # 12m-1) 随机称号礼盒 (#100000002)
                third_cli.send(170, struct.pack("<H", 8))
                title_rep = third_cli.wait(1, 170)
                self.assertEqual(title_rep[0], 1, f"随机称号礼盒 #100000002 开启应成功: {title_rep.hex()}")
                title_slot, title_rem, title_cnt = struct.unpack_from("<HIH", title_rep, 1)
                self.assertEqual((title_slot, title_rem, title_cnt), (8, 0, 1))
                title_item, title_item_cnt = struct.unpack_from("<II", title_rep, 9)
                self.assertGreater(title_item, 26000)
                self.assertEqual(title_item_cnt, 1)
                third_cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                # 12m-2) 随机宠物礼盒 (#100000003)
                third_cli.send(170, struct.pack("<H", 7))
                cre_rep = third_cli.wait(1, 170)
                self.assertEqual(cre_rep[0], 1, f"随机宠物礼盒 #100000003 开启应成功: {cre_rep.hex()}")
                cre_slot, cre_rem, cre_cnt = struct.unpack_from("<HIH", cre_rep, 1)
                self.assertEqual((cre_slot, cre_rem, cre_cnt), (7, 0, 1))
                cre_item, cre_item_cnt = struct.unpack_from("<II", cre_rep, 9)
                self.assertGreaterEqual(cre_item, 63035)
                self.assertEqual(cre_item_cnt, 1)
                third_cli.wait(0, 14, lambda b: b[:1] == b"\x00")
                third_cli.wait(0, 14, lambda b: b[:1] == b"\x07")

                # 12m-3) 装备品级调整箱礼盒 (#100000000)
                third_cli.send(170, struct.pack("<H", 43))
                kal_rep = third_cli.wait(1, 170)
                self.assertEqual(kal_rep[0], 1, f"装备品级调整箱礼盒 #100000000 开启应成功: {kal_rep.hex()}")
                self.assertEqual(struct.unpack_from("<II", kal_rep, 9), (15, 1))
                third_cli.wait(0, 14, lambda b: b[:1] == b"\x00")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT COUNT(*) FROM character_items WHERE character_id=? AND item_space=0 AND item_key=? AND slot_index BETWEEN 9 AND 40", (third_cid, title_item)).fetchone()[0],
                        1,
                    )
                    self.assertEqual(
                        db.execute("SELECT sealed FROM character_items WHERE character_id=? AND item_space=7 AND item_key=? AND slot_index BETWEEN 0 AND 139", (third_cid, cre_item)).fetchone(),
                        (1,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND item_key=15", (third_cid,)).fetchone(),
                        (1,),
                    )

                # 12m-4) 远古装扮合成器 (#40001000) 随机合成 & 指定合成 & 普通装扮拒绝
                ancient_hat_pool = {39174, 39028, 39029, 39030, 39031, 39085, 39138, 39173}
                third_cli.send(102, struct.pack("<HHIHIIHBB", 6, 0, 39032, 1, 39033, 1, 0, 1, 0))
                anc_rand_rep = third_cli.wait(1, 102)
                self.assertEqual(anc_rand_rep[0], 1, f"远古装扮合成器随机合成高级装扮应成功: {anc_rand_rep.hex()}")
                consumed_cnt = anc_rand_rep[1]
                self.assertEqual(consumed_cnt, 3)
                rand_res_slot, rand_res_item = struct.unpack_from("<HI", anc_rand_rep, 2 + consumed_cnt * 7)
                self.assertIn(rand_res_item, ancient_hat_pool)

                third_cli.send(102, struct.pack("<HHIHIIHBB", 6, 2, 39032, 3, 39033, 39085, 0, 0, 0))
                anc_pick_rep = third_cli.wait(1, 102)
                self.assertEqual(anc_pick_rep[0], 1, f"远古装扮合成器指定合成应成功: {anc_pick_rep.hex()}")
                pick_consumed_cnt = anc_pick_rep[1]
                self.assertEqual(pick_consumed_cnt, 3)
                pick_res_slot, pick_res_item = struct.unpack_from("<HI", anc_pick_rep, 2 + pick_consumed_cnt * 7)
                self.assertEqual(pick_res_item, 39085)

                # 普通装扮 (grade=1) 使用远古装扮合成器必须拒绝 (error=23)
                third_cli.send(102, struct.pack("<HHIHIIHBB", 6, 4, 39000, 5, 39001, 1, 0, 1, 0))
                anc_grade_rej = third_cli.wait(1, 102)
                self.assertEqual((anc_grade_rej[0], anc_grade_rej[1]), (0, 23), f"普通装扮使用远古装扮合成器应拒绝: {anc_grade_rej.hex()}")

                with closing(sqlite3.connect(f"file:{db_file.as_posix()}?mode=ro", uri=True, timeout=5)) as db:
                    self.assertEqual(
                        db.execute("SELECT item_count FROM character_items WHERE character_id=? AND item_space=0 AND slot_index=6", (third_cid,)).fetchone(),
                        (3,),
                    )
                    self.assertEqual(
                        db.execute("SELECT item_key FROM character_items WHERE character_id=? AND item_space=1 AND slot_index=?", (third_cid, pick_res_slot)).fetchone(),
                        (39085,),
                    )

                # 12m-5) 女神枪手 (job=5) 使用远古装扮合成器必须拒绝 (error=23)
                atg_cli = Citris2009Client(citris_port)
                try:
                    atg_cli.send(0, b"")
                    atg_cli.send(1, b"\x00\x00" + struct.pack("<I", 8) + b"atg_cube" + struct.pack("<I", 4) + b"test")
                    self.assertEqual(atg_cli.wait(1, 1), LOGIN_OK_BYTES)
                    atg_cli.send(5, b"\x05" + struct.pack("<I", 7) + b"AtgCube")
                    self.assertEqual(atg_cli.wait(1, 5), b"\x01")
                    atg_cli.wait(0, 2, lambda b: b[:1] == b"\x02")
                    atg_cli.send(4, b"\x00")
                    self.assertEqual(atg_cli.wait(1, 4)[0], 1)
                    atg_cli.wait(0, 2, lambda b: b[:1] == b"\x00")
                    atg_cli.wait(0, 21)
                    complete_citris_tutorial(atg_cli)
                    atg_cli.send(38, struct.pack("<BBHHB", 1, 0, 800, 220, 5))
                    self.assertEqual(atg_cli.wait(1, 38), b"\x00\x00")
                    atg_cli.wait(0, 24)

                    with closing(sqlite3.connect(db_file, timeout=5)) as db:
                        atg_cid = db.execute("SELECT character_id FROM characters WHERE name=?", ("AtgCube",)).fetchone()[0]
                        db.execute(
                            "INSERT INTO character_items(character_id, item_space, slot_index, item_key, item_count) VALUES"
                            "(?, 0, 6, 40001000, 1),"
                            "(?, 1, 0, 1600009, 1),"
                            "(?, 1, 1, 1600010, 1)",
                            (atg_cid, atg_cid, atg_cid),
                        )
                        db.commit()

                    atg_cli.send(102, struct.pack("<HHIHIIHBB", 6, 0, 1600009, 1, 1600010, 1, 0, 1, 0))
                    atg_rej = atg_cli.wait(1, 102)
                    self.assertEqual((atg_rej[0], atg_rej[1]), (0, 23), f"女神枪手使用远古装扮合成器应拒绝: {atg_rej.hex()}")
                finally:
                    atg_cli.close()
            finally:
                for reg_c in (third_cli, cust_cli, gm_reg_cli, auto_cli):
                    if reg_c is not None:
                        reg_c.close()

            # 7) 写入 stop.request 优雅停服并核验单文件 SQLite 存档完整性
            (runtime_dir / "stop.request").write_text("stop\n", encoding="ascii")
            proc.wait(timeout=25)
            self.assertEqual(proc.returncode, 0)
            proc = None

            srv_log_text = (runtime_dir / "server_log.txt").read_text(encoding="utf-8", errors="replace")
            self.assertIn(
                "Citris single-channel all-dungeon exp bonus=10%",
                srv_log_text,
                "服务端日志缺少 Citris 单频道全副本 10% 经验加成初始化记录",
            )

            self.assertFalse((runtime_dir / "dnf_citris60.sqlite-wal").exists(), "停服后不应残留 -wal 文件")
            self.assertFalse((runtime_dir / "dnf_citris60.sqlite-shm").exists(), "停服后不应残留 -shm 文件")
            with closing(sqlite3.connect(db_file)) as db:
                self.assertEqual(db.execute("PRAGMA integrity_check").fetchone(), ("ok",))
                jmode = db.execute("PRAGMA journal_mode").fetchone()[0].lower()
                self.assertEqual(jmode, "delete")
                lv, grow, awake, gold_val = db.execute(
                    "SELECT level, grow_type, awakening_type, gold FROM characters WHERE name=?",
                    ("CitrisE2E",),
                ).fetchone()
                self.assertEqual((lv, grow, awake), (50, 1, 1))
                self.assertGreaterEqual(gold_val, 9999)
                lv2, grow2 = db.execute(
                    "SELECT level, grow_type FROM characters WHERE name=?",
                    ("BerserkE2E",),
                ).fetchone()
                self.assertEqual((lv2, grow2), (20, 3), "狂战士 809 转职任务完成后 grow_type 应更新为 3")
                cera_val = db.execute("SELECT cera FROM accounts WHERE account_name='test'").fetchone()[0]
                self.assertEqual(cera_val, 1055000)
        finally:
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
            shutil.rmtree(temp_root, ignore_errors=True)

    def test_pvf_bidirectional_convert_and_direct_read(self):
        engine_exe = ROOT / "Release" / "Citris60.Server.exe"
        if not engine_exe.is_file():
            engine_exe = ROOT / "src" / "Citris60.Server" / "bin" / "Release" / "net10.0-windows" / "Citris60.Server.exe"
        self.assertTrue(engine_exe.is_file(), f"缺少编译产物: {engine_exe}")

        def rol6(v: int) -> int:
            return (((v << 6) & 0xFFFFFFFF) | (v >> 26)) & 0xFFFFFFFF

        def build_mini_standard_pvf(variant_81: bool) -> bytes:
            guid = b"13ff9a94-0204-0410-845a-ceeffe637190"
            files = [
                (101, b"etc/test_alpha.etc", b"[name]\r\n`CitrisPvfTest`\r\n"),
                (202, b"etc/empty.etc", b""),
                (303, b"stackable/sample.stk", b"[price]\r\n12345\r\n"),
            ]
            tree_plain = bytearray()
            body_enc = bytearray()
            for num, vpath, content in files:
                padded_len = (len(content) + 3) & ~3
                padded_plain = content + b"\x00" * (padded_len - len(content))
                crc = binascii.crc32(padded_plain, num) & 0xFFFFFFFF
                offset = len(body_enc)
                if padded_len > 0:
                    words = struct.unpack(f"<{padded_len // 4}I", padded_plain)
                    mask = (crc ^ 0x81A79011) if variant_81 else crc
                    enc_words = [rol6(w) ^ mask for w in words]
                    body_enc.extend(struct.pack(f"<{len(enc_words)}I", *enc_words))
                tree_plain.extend(struct.pack("<II", num, len(vpath)))
                tree_plain.extend(vpath)
                tree_plain.extend(struct.pack("<III", len(content), crc, offset))

            while len(tree_plain) % 4 != 0:
                tree_plain.append(0)

            fcnt = len(files)
            tkey = (binascii.crc32(tree_plain, fcnt) & 0xFFFFFFFF) if not variant_81 else 0x12345678
            tmask = (tkey ^ 0x81A79011) if variant_81 else tkey
            twords = struct.unpack(f"<{len(tree_plain) // 4}I", tree_plain)
            tree_enc = struct.pack(f"<{len(twords)}I", *[rol6(w) ^ tmask for w in twords])

            hdr = struct.pack("<I", len(guid)) + guid + struct.pack("<4I", 0xC495, len(tree_enc), tkey, fcnt)
            return hdr + tree_enc + bytes(body_enc)

        temp_dir = Path(tempfile.mkdtemp(prefix="citris60_pvf_conv_"))
        try:
            # 1) 验证经典标准 PVF <-> Citris 客户端加密 PVF 100% 字节级无损往返
            std_classic = temp_dir / "mini_classic.pvf"
            cit_out = temp_dir / "mini_citris.pvf"
            std_roundtrip = temp_dir / "mini_roundtrip.pvf"
            cit_roundtrip = temp_dir / "mini_citris2.pvf"
            std_classic.write_bytes(build_mini_standard_pvf(variant_81=False))

            r1 = subprocess.run([str(engine_exe), "--convert-pvf", str(std_classic), str(cit_out)], timeout=30)
            self.assertEqual(r1.returncode, 0)
            self.assertNotEqual(std_classic.read_bytes()[:16], cit_out.read_bytes()[:16])

            # 验证 Citris 加密头部可使用固定运行时密钥解密出 "foealg" 魔数
            cit_bytes = cit_out.read_bytes()
            iv_default = hashlib.md5(b"0" * 32).digest()
            dec_hdr = AES.new(bytes(16), AES.MODE_CBC, iv=iv_default).decrypt(cit_bytes[:64])
            self.assertEqual(dec_hdr[0x20:0x26], b"foealg")

            r2 = subprocess.run([str(engine_exe), "--convert-pvf", str(cit_out), str(std_roundtrip)], timeout=30)
            self.assertEqual(r2.returncode, 0)
            self.assertEqual(std_classic.read_bytes(), std_roundtrip.read_bytes(), "Classic 标准 PVF 往返转换必须 100% 字节一致")

            r3 = subprocess.run([str(engine_exe), "--convert-pvf", str(std_roundtrip), str(cit_roundtrip), "--format", "citris"], timeout=30)
            self.assertEqual(r3.returncode, 0)
            self.assertEqual(cit_bytes, cit_roundtrip.read_bytes(), "Citris 加密 PVF 二次重加密必须 100% 字节一致")

            # 2) 验证第三方编辑器导出的 0x81A79011 变体 PVF 可自动重编码为 Citris 客户端原生 Classic + AES 格式
            std_v81 = temp_dir / "mini_v81.pvf"
            cit_from_v81 = temp_dir / "mini_from_v81.pvf"
            std_from_v81 = temp_dir / "mini_from_v81_std.pvf"
            std_v81.write_bytes(build_mini_standard_pvf(variant_81=True))

            r4 = subprocess.run([str(engine_exe), "--convert-pvf", str(std_v81), str(cit_from_v81), "--format", "citris"], timeout=30)
            self.assertEqual(r4.returncode, 0)
            self.assertEqual(cit_from_v81.read_bytes(), cit_bytes, "0x81A79011 变体重编码为 Citris 格式后应与原生 Classic 密文完全一致")

            r5 = subprocess.run([str(engine_exe), "--convert-pvf", str(cit_from_v81), str(std_from_v81), "--format", "standard"], timeout=30)
            self.assertEqual(r5.returncode, 0)
            self.assertEqual(std_from_v81.read_bytes(), std_classic.read_bytes())

            # 3) 若存在完整测试 Script.pvf，额外验证服务端无需转换直接读取 Citris 加密版 Script.pvf 通过 --check
            pvf_src = locate_test_pvf()
            if pvf_src is not None:
                full_citris = temp_dir / "Script.pvf"
                rc_conv = subprocess.run(
                    [str(engine_exe), "--convert-pvf", str(pvf_src), str(full_citris), "--format", "citris"],
                    timeout=90,
                )
                self.assertEqual(rc_conv.returncode, 0)
                rt_dir = temp_dir / "direct_read_rt"
                rt_dir.mkdir(parents=True, exist_ok=True)
                rc_chk = subprocess.run(
                    [str(engine_exe), "--check", "--data-dir", str(rt_dir), "--pvf", str(full_citris)],
                    cwd=rt_dir,
                    timeout=90,
                )
                self.assertEqual(rc_chk.returncode, 0, "服务端直读客户端原版加密 Script.pvf 自检必须退出码为 0")
        finally:
            shutil.rmtree(temp_dir, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
