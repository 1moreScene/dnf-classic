"""以隔离 Rust 会话、Python 频道帧和正式离屏客户端检查左上角通知栏。"""
from contextlib import closing, contextmanager
import os
import select
import socket
import struct
import threading
import unittest
from unittest.mock import patch

import test_characters as characters
from test_session_status import frame
from viewport import INSET

ENTER = [dict(type="wait_server"), dict(type="key", key="Enter"), dict(type="wait_server")]


def notice(text, kind=0):
    """构造 CitrisCompat 已剥离 serverGroup 的 CHAT 帧，不更改正式服务端。"""
    return frame(12, struct.pack("<BH", kind, 0) + characters.wire_string(text))


@contextmanager
def channel(address, messages, later=b""):
    """仅在测试连接的 AREA_USERS 前及换位回复前插入指定通知。"""
    stopped = threading.Event()
    errors = []
    with closing(socket.socket()) as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(8)

        def relay():
            """原样转发客户端命令，按服务端七字节头拆包，不依赖 TCP 分片。"""
            try:
                client, server = characters.tls_proxy(listener, address)
                with client, server:
                    buffer = bytearray()
                    while not stopped.is_set():
                        for sock in select.select([client, server], [], [], 0.1)[0]:
                            data = sock.recv(65536)
                            if not data:
                                return
                            if sock is client:
                                server.sendall(data)
                                continue
                            buffer.extend(data)
                            while len(buffer) >= 7:
                                kind, opcode, size = struct.unpack_from("<BHI", buffer)
                                if len(buffer) < size:
                                    break
                                if (kind, opcode) == (0, 24):
                                    client.sendall(messages)
                                if (kind, opcode) == (1, 30) and later:
                                    client.sendall(later)
                                client.sendall(buffer[:size])
                                del buffer[:size]
            except Exception as exc:
                if not stopped.is_set():
                    errors.append(exc)

        worker = threading.Thread(target=relay, daemon=True)
        worker.start()
        try:
            yield listener.getsockname()
        finally:
            stopped.set()
            worker.join(timeout=10)
            assert not worker.is_alive() and not errors, errors


def point(x, y):
    """左上角通知栏从画面首列开始，回放坐标原点在居中界面左上角。"""
    return dict(type="pointer", x=x-INSET, y=y)


def click(x, y, button="mouse", *, centered=False):
    """通知栏按左边缘定位，底部输入框及频道选择菜单仍然居中。"""
    pointer = dict(type="pointer", x=x, y=y) if centered else point(x, y)
    return [pointer, dict(type=button, down=True), dict(type=button, down=False)]


def checkpoint(name):
    """记录同帧业务数据、控件状态与命中范围。"""
    return dict(type="checkpoint", name=name)


def lines(report):
    """只读取实际登记的文本控件。"""
    return [state["text"] for name, state in zip(report["control_names"], report["ui"]["states"])
            if name.startswith("chat:line:")]


class Chatting(unittest.TestCase):
    """复用测试角色服务，筛选配置限于每项测试的临时目录。"""
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def setUp(self):
        """创建本次会话的角色并隔离 DNF.cfg。"""
        characters.CharacterTests.setUp(self)
        peer = self.peer()
        peer.roster()
        peer.create("通知甲")
        peer.close()
        env = patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root))
        env.start()
        self.addCleanup(env.stop)

    def test_welcome_tabs_resize_and_filters(self):
        """确认首次入场提示，普通标签与系统标签切换，筛选只更新自己的账号键。"""
        cfg = self.root / "DNF.cfg"
        cfg.write_text("[ID other]\nX=unchanged\n", encoding="utf-16")
        events = ENTER + [point(88, 70), checkpoint("open")]
        events += click(8, 185) + [checkpoint("large")] + click(8, 353)
        events += click(93, 47) + [checkpoint("party_filter"), point(380, 200)]
        events += click(240, 45) + [checkpoint("system")]
        events += click(31, 47, "right_mouse") + [checkpoint("menu")]
        events += click(35, 63) + click(41, 144) + [checkpoint("submenu")]
        events += click(90, 142) + [checkpoint("off"), point(380, 200)]
        report, _ = self.ui(events)
        states = report["checkpoints"]
        welcome = lines(states["open"])
        self.assertEqual("".join(welcome), characters.WELCOME)
        self.assertIn("chat:background", states["open"]["control_names"])
        self.assertTrue(states["large"]["game_ui"]["chatting"]["expanded"])
        self.assertFalse(states["system"]["game_ui"]["chatting"]["expanded"])
        self.assertEqual(states["party_filter"]["game_ui"]["chatting"]["filter_tab"], 1)
        self.assertEqual(states["system"]["game_ui"]["chatting"]["selected"], 5)
        self.assertIn("chat:check:0", states["menu"]["control_names"])
        self.assertNotIn("chat:check:0", states["submenu"]["control_names"])
        self.assertIn("chat:check:all", states["submenu"]["control_names"])
        self.assertNotIn("chat:check:all", states["off"]["control_names"])
        self.assertNotIn("chat:background", report["control_names"])
        text = cfg.read_text(encoding="utf-16")
        self.assertIn("[ID other]\nX=unchanged", text)
        raw = bytes.fromhex(text.split("[ID test]\nCHATTING FILTER=")[1].splitlines()[0])
        self.assertEqual(len(raw), 127)
        self.assertEqual(raw[-1], sum(raw[:-1]) % 256)
        self.assertEqual(raw[30:126:6], bytes(16))
        self.assertEqual(raw[35:126:6], bytes([1])*16)
        with channel(self.address, notice("通知")) as proxy, patch.object(self, "address", proxy):
            again, _ = self.ui(ENTER + [checkpoint("first")] + click(240, 45), "again")
        self.assertEqual(lines(again["checkpoints"]["first"]), [])
        self.assertEqual(lines(again), welcome + ["通知"])

    def test_live_delivery(self):
        """首次响应后沿技能槽命令 30 接收通知，验证换行、频道分流和未悬停时的正文。"""
        long_text = "城" * 25
        later = notice(long_text) + notice("组队", 2) + notice("公会", 6)
        events = ENTER + [checkpoint("entry"), dict(type="pointer", x=423, y=451), dict(type="mouse", down=True),
                          dict(type="pointer", x=550, y=415), dict(type="mouse", down=False), dict(type="wait_server"),
                          checkpoint("idle")]
        events += click(72, 45) + [checkpoint("disabled"), dict(type="key", key="]"),
            dict(type="click", control="party-edit"), dict(type="click", control="party-save"),
            dict(type="wait_server"), dict(type="wait_status", party_size=1)]
        events += click(72, 45) + [checkpoint("party")] + click(116, 45) + [checkpoint("guild")]
        events += click(161, 45) + [checkpoint("mentor")] + click(201, 45) + [checkpoint("whisper")]
        events += click(240, 45) + [checkpoint("system")] + click(262, 47)
        with channel(self.address, notice("通知"), later) as proxy, patch.object(self, "address", proxy):
            report, _ = self.ui(events, "live")
        states = report["checkpoints"]
        welcome = lines(states["entry"])[:-1]
        self.assertEqual("".join(welcome), characters.WELCOME)
        self.assertEqual(lines(states["entry"]), welcome + ["通知"])
        self.assertNotIn("chat:background", states["idle"]["control_names"])
        common = welcome + ["通知", long_text[:24], long_text[24:]]
        self.assertEqual(lines(states["idle"]), common + ["组队", "公会"])
        self.assertEqual(states["disabled"]["game_ui"]["chatting"]["selected"], 0)
        self.assertEqual(lines(states["party"]), common + ["组队"])
        self.assertEqual(lines(states["guild"]), common + ["公会"])
        for tab in ["mentor", "whisper", "system"]:
            self.assertEqual(lines(states[tab]), common)
        self.assertEqual(report["game_ui"]["chatting"]["filter_tab"], 5)

    def test_dungeon_history(self):
        """进副本后面板下移，十秒前的消息移出常显区域，重新悬停仍能回看。"""
        from test_dungeon_session import gate_events
        events = gate_events() + [
            dict(type="click", control="worldmap-start"), dict(type="wait_server"),
            dict(type="pointer_leave"), dict(type="tick", milliseconds=1000),
            dict(type="wait_server"), dict(type="tick", milliseconds=2400),
            dict(type="tick", milliseconds=10001), checkpoint("idle"), point(44, 90)]
        with channel(self.address, notice("消息")) as proxy, patch.object(self, "address", proxy):
            report, _ = self.ui(events, "dungeon")
        self.assertEqual(lines(report["checkpoints"]["idle"]), [])
        self.assertEqual(report["game_ui"]["chatting"]["top"], 85)
        self.assertIn("消息", lines(report))

    def test_bad_notice_isolated(self):
        """畸形 CHAT 只影响自身，后续同批通知和 AREA_USERS 仍然交付。"""
        messages = notice("之前")
        for body in (b"", struct.pack("<BHI", 3, 1, 2) + b"a",
                     bytes(3) + characters.wire_string("字" * 128),
                     bytes(3) + characters.wire_string("a\0b"),
                     bytes(3) + struct.pack("<I", 1) + b"\xff"):
            messages += frame(12, body)
        messages += notice("之后")
        with channel(self.address, messages) as proxy, patch.object(self, "address", proxy):
            report, _ = self.ui(ENTER, "malformed")
        self.assertEqual(report["flow"]["page"], "town")
        history = lines(report)
        self.assertEqual("".join(history[:-2]), characters.WELCOME)
        self.assertEqual(history[-2:], ["之前", "之后"])

    def test_history(self):
        """按原通知顺序分行，滚轮、箭头、拖动与展开共享同一段历史。"""
        messages = b"".join(notice(f"通知{i}") for i in range(22))
        events = ENTER + [point(88, 70), checkpoint("open"), dict(type="wheel", lines=2), checkpoint("wheel")]
        events += click(8, 62) + [checkpoint("up")]
        events += click(8, 172) + [checkpoint("down")]
        events += [point(8, 143), dict(type="mouse", down=True), point(8, 114),
                   point(8, 70), dict(type="mouse", down=False), checkpoint("start")]
        events += click(8, 185) + [checkpoint("large")] + click(240, 45)
        with channel(self.address, messages) as proxy, patch.object(self, "address", proxy):
            report, _ = self.ui(events, "history")
        states = report["checkpoints"]
        for name, start in [("open", 14), ("wheel", 12), ("up", 11), ("down", 12)]:
            self.assertEqual(lines(states[name]), [f"通知{i}" for i in range(start, start+8)], name)
        first = lines(states["start"])
        start = first.index("通知0")
        self.assertEqual("".join(first[:start]), characters.WELCOME)
        self.assertEqual(first[start:], [f"通知{i}" for i in range(8 - start)])
        self.assertEqual(lines(states["large"]), [f"通知{i}" for i in range(3, 22)])
        self.assertEqual(lines(report), lines(states["large"]))


if __name__ == "__main__":
    unittest.main()
