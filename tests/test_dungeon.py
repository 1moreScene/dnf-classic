"""洛兰脚本、通道、进图线帧和会话顺序，独立核对 PVF、固定映像及 Rust 消费结果。"""
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import unittest

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from reference_dungeon_exe import DungeonMachine
from reference_pvf import Archive, fixture
from test_characters import key

ROOT = Path(__file__).resolve().parents[1]
PVF = ROOT / "dnf-client/Script.pvf"
EXT = ".exe" if os.name == "nt" else ""
TOOL = Path(os.getenv("PVF_TOOL", ROOT / "target/debug" / ("pvf-tool" + EXT)))
PROBE = Path(os.getenv("DUNGEON_PROBE", TOOL.parent / "examples" / ("dungeon_probe" + EXT)))


def command(opcode, body, sequence=0):
    """由 Python 独立组装上行帧，故意保留任意序号以核对回写。"""
    padded = body + bytes(-len(body) % 16)
    cipher = Cipher(algorithms.AES(key()), modes.ECB()).encryptor()
    header = struct.pack("<BHIIH", 1, opcode, len(padded) + 13, 0, sequence)
    return {"command": list(header + cipher.update(padded) + cipher.finalize())}


def server(opcode, body=b"", kind=0):
    """按通知和命令应答各自边界生成七字节头线帧。"""
    body += bytes(4) if not kind else b""
    encrypted = bytes(((x >> 6) | (x << 2)) & 255 for x in (b ^ 0xb5 for b in body))
    return {"server": list(struct.pack("<BHI", kind, opcode, 7 + len(body)) + encrypted)}


def start(x=0, y=0, index=3, state=1):
    """仅用于验证字段宽度，数值有意取非对称字节以发现错位，不能作为生产生成器。"""
    header = struct.pack("<BBIBB", x, y, 0xF243195B, 0x23, state)
    monster = struct.pack("<HBHHBBBB", 0x1234, 2, 0x4567, 1, 1, 0, 0, 0x82)
    item = struct.pack("<B H I I H B H", 4, 0x1235, 0x12345678, 0xF4523130, 302, 6, 0x7210)
    return header + struct.pack("<HB", index, 1) + monster + bytes([1]) + item + bytes([0])


def probe(cases, boss=0):
    """一次进程加载完整登记表，按独立会话重放线帧。"""
    data = dict(worldmap=1, level=1, info=dict(dungeon_index=1, dungeon_difficulty=0,
                maze_index=0, boss_position=[boss, 2], seal_door_position=[0, 0]), cases=cases)
    return json.loads(subprocess.check_output([PROBE, PVF], input=json.dumps(data).encode(), timeout=60))


def block(source, name):
    """以行首标签分割，反引号内的同名值不会变成段标题。"""
    return re.search(r"(?ms)^\[" + re.escape(name) + r"\](.*?)^\[/" + re.escape(name) + r"\]", source)[1]


def numbers(source, name, count):
    """从标签后独立提取固定宽度的整数记录。"""
    return list(map(int, re.search(r"(?m)^\[" + re.escape(name) + r"\]((?:\s+-?\d+){" +
                                  str(count) + r"})", source)[1].split()))


class DungeonTransition(unittest.TestCase):
    """在固定映像中执行选图命中、声音调用和过渡计时。"""

    def test_selection(self):
        """当前项再次点击与按钮传同一记录，切换、未命中、禁用、未提交分别检查。"""
        exe = DungeonMachine()
        sent = (0xB23760, 11, 2)
        self.assertEqual(exe.click(0x18, 1), [sent, 'MAP_SELECT'])
        self.assertEqual(exe.click(0x1c, -1), [sent, 'MAP_SELECT'])
        self.assertEqual(exe.click(0x18, 0), [(0xB23520, 0, 4), 'MAP_MOUSEOVER'])
        self.assertEqual(exe.click(0x18, -1), [])
        for target, hover in [(0x18, 1), (0x1c, -1)]:
            self.assertEqual(exe.click(target, hover, enabled=False), [])
            self.assertEqual(exe.click(target, hover, accepted=False), [sent])

    def test_cutscene(self):
        """按原计时器阶段检查黑场、保持及完成标记，逐毫秒比对两个方向的透明度。"""
        exe = DungeonMachine()
        for ms in range(300):
            self.assertEqual(exe.cutscene(0, ms), (0, (300 - ms)*255//300, 0), ms)
            self.assertEqual(exe.cutscene(2, ms), (2, ms*255//300, 0), ms)
        self.assertEqual(exe.cutscene(0, 300), (1, 0, 0))
        self.assertEqual(exe.cutscene(1, 1499), (1, 0, 0))
        self.assertEqual(exe.cutscene(1, 1500), (2, 0, 0))
        self.assertEqual(exe.cutscene(2, 300), (3, 255, 1))


class DungeonTests(unittest.TestCase):
    """对照真实脚本和双向协议，不操作窗口或连接玩家账号。"""

    @classmethod
    def setUpClass(cls):
        """原始脚本、机器码及正常与异常报文使用同一组输入。"""
        cls.archive = Archive.open(PVF)
        cls.machine = DungeonMachine()
        cls.select = command(*cls.machine.command())
        cls.finish = command(*cls.machine.command(True), sequence=1)
        cls.info = struct.pack("<H6B", 1, 0, 0, 0, 2, 13, 14)
        cls.notice = server(28, cls.info)
        cls.room = server(29, start())
        cls.done = server(30)
        cls.valid = [cls.select, server(16, b"\1", 1), cls.notice, cls.room, cls.finish, cls.done]
        cls.bad = [
            [command(16, struct.pack("<HBB", i, diff, mode))]
            for i, diff, mode in [(2, 0, 0), (3, 0, 0), (1500, 0, 0), (1, 3, 0), (1, 0, 1)]]
        cls.bad.extend([[command(16, b"\1\0\0\0\1")], [cls.notice], [cls.select, cls.room],
                        [cls.select, cls.finish], [cls.select, cls.notice, cls.done],
                        [cls.select, cls.notice, cls.room, command(40, b"")],
                        [cls.select, cls.notice, cls.room, cls.done],
                        [cls.select, server(16, b"\0\x11", 1)], [cls.select, server(16, b"\0\x08\x01", 1)],
                        [cls.select, server(16, b"\0\x08", 1), cls.notice], cls.valid + [cls.done],
                        cls.valid[:2] + [cls.valid[1]], cls.valid[:2] + [server(16, b"\0\x08", 1)],
                        cls.valid[:-1] + [server(30, b"\x01")]])
        for bad in (cls.info[:-1], cls.info + b"\0", *[struct.pack("<H6B", *v, 0, 0) for v in
                    [(2, 0, 0, 0, 2), (1, 1, 0, 0, 2), (1, 0, 1, 0, 2), (1, 0, 0, 1, 1)]]):
            cls.bad.append([cls.select, server(28, bad)])
        for bad in [start(index=1), start(index=103), start(index=14), start(x=1, index=12),
                    start(x=2), start(y=2), start(state=0)[:8], start(state=3), start() + b"\0",
                    *[start()[:n] for n in range(len(start()))]]:
            cls.bad.append([cls.select, cls.notice, server(29, bad)])
        cls.recovery = [cls.select, cls.notice, server(29, start(index=16)), cls.room, cls.finish, cls.done]
        cls.report = probe([cls.valid, cls.recovery, *cls.bad])
        cls.alternate = [cls.select, server(28, struct.pack("<H6B", 1, 0, 0, 1, 2, 0, 0)),
                         server(29, start(x=1, index=4, state=2)), cls.finish, cls.done]
        cls.second = probe([cls.alternate], 1)
        cls.denied = [[cls.select, server(16, bytes([0, code, 0x37]), 1)]
                      for code in (0x11, 0xab, 0xac, 0xbb, 0xb2)]
        cls.denied.append([cls.select, server(16, b"\0\x08", 1)])
        cls.denied_results = probe(cls.denied)["cases"]

    def test_move_map(self):
        """在隔离映像内执行四向命令，独立核对角色有无、席位顺序、宽度及异常填充。"""
        machine = DungeonMachine()
        cases = []
        for direction in range(4):
            opcode, body = machine.move_map((2, 3), direction, (123, 456) if direction else None)
            self.assertEqual((opcode, len(body)), (48, 38))
            cases.append([command(opcode, body, direction)])
        cases.extend([[command(48, body[:2])], [command(48, body[:32])],
                      [command(48, body + b'\x01')], [command(48, body + bytes(11))]])
        rows = [r for r, in probe(cases)['cases']]
        for i, pos in enumerate(([1, 3], [3, 3], [2, 2], [2, 4])):
            self.assertEqual(rows[i]['wire'], cases[i][0]['command'])
            self.assertEqual(rows[i]['decoded'], dict(position=pos, actor_position=[123, 456] if i else [0, 0],
                             value_490033=4669, values_54=list(range(700, 704)),
                             values_6c=list(range(80000, 80004)), random=0x1234))
        for row in rows[4:]:
            self.assertIn('error', row)

    def test_change_rooms(self):
        """相邻房、首领房、原路复用与重建再次等待 40 和 30，错误通知不得污染缓存。"""
        first, middle, boss = self.room, server(29, start(y=1, index=8)), server(29, start(y=2, index=14))
        reuse = server(29, start(y=1, state=0)[:8])
        rebuild = server(29, start(state=2))
        path = self.valid + [boss, first, reuse, server(29, start(y=1, index=14)),
                             middle, boss, self.done, self.finish, self.done,
                             boss, self.finish, self.done, middle, server(29, start(y=1, index=3, state=2)),
                             reuse, self.finish, self.done, rebuild, self.finish, self.done]
        rows = probe([path])['cases'][0][len(self.valid):]
        self.assertEqual([i for i, r in enumerate(rows) if 'error' in r], [0, 1, 2, 3, 5, 6, 12, 13])
        self.assertEqual([r['room']['index'] for r in rows], [3]*4 + [8]*5 + [14]*5 + [8]*3 + [3]*3)
        self.assertEqual([i for i, r in enumerate(rows) if r['phase'] == 'Loading'], [4, 5, 6, 9, 14, 17])
        self.assertEqual(rows[-1]['phase'], 'Ready')

    def test_archive(self):
        """确保所有已登记的 DGN/MAP 均成功，未登记诊断单独列出，不能静默忽略。"""
        result = json.loads(subprocess.check_output([TOOL, "dungeon-verify", PVF], timeout=60))
        for ext, folder in ((".dgn", "dungeon"), (".map", "map")):
            listing = self.archive.read(f"{folder}/{folder}.lst").decode("cp949")
            paths = re.findall(r"\x60([^\x60]+)\x60", listing)
            registered = {folder + "/" + name.lower() for name in paths if name.lower().endswith(ext)}
            self.assertEqual(result[ext]["registered"], len(registered))
            self.assertEqual(result[ext]["total"], sum(p.endswith(ext) for p in self.archive.by_path))
            self.assertEqual(len(result[ext]["diagnostics"]), 2 if ext == ".dgn" else 18)
            for diag in result[ext]["diagnostics"]:
                self.assertIsNone(diag["id"])
                self.assertNotIn(diag["path"], registered)
        self.assertEqual(len(self.report["visible"]), 57)
        self.assertEqual(result[".map"]["non_files"][0][0], 50000)

    def test_map_footprints(self):
        """独立读取洛兰每一份 MAP 和 OBJ，按顺序比对位置、宽度、深度及禁止通行类型。"""
        paths = {int(key): "passiveobject/" + name for key, name in re.findall(
            r"(\d+)\s+\x60([^\x60]+\.obj)\x60",
            self.archive.read("passiveobject/passiveobject.lst").decode("cp949"), re.I)}
        for room in self.report['rooms'].values():
            source = self.archive.read(room['path']).decode('cp949')
            expected = []
            for group in re.findall(r'\[passive object\](.*?)\[/passive object\]', source, re.S):
                entries = iter(map(int, group.split()))
                for index, x, y, z in zip(entries, entries, entries, entries, strict=True):
                    doc = self.archive.read(paths[index]).decode('cp949')
                    if '[pass type]' not in doc:
                        continue
                    self.assertRegex(doc, r'\[pass type\]\s+\x60\[do not pass\]\x60')
                    width, depth = numbers(doc, 'width', 2)
                    expected.append(([x, y, z], width, depth, 'DoNotPass'))
            actual = [(o['footprint']['position'], o['footprint']['width'], o['footprint']['depth'],
                       o['pass_type']) for o in room['collision'].get('passive_objects', [])]
            self.assertEqual(actual, expected, room['path'])

    def test_room_data(self):
        """从 map.lst 和 MAP 的 [dungeon] 独立建立完整清单，逐项核对出生区域、门、怪物和 TIL。"""
        pvf = self.archive
        listing = re.findall(rb"(\d+)\s+\x60([^\x60]+\.map)\x60", pvf.read("map/map.lst"), re.I)
        expected = {}
        for number, name in listing:
            path = "map/" + name.decode("cp949").lower()
            source = pvf.read(path).decode("cp949")
            if re.search(r"(?m)^\[dungeon\]\s+1\s+\[/dungeon\]", source):
                expected[number.decode()] = (path, source)
        self.assertEqual(set(self.report["rooms"]), set(expected))
        self.assertEqual(len(expected), 15)
        self.assertNotIn("16", expected)
        animations = set()
        for number, (path, source) in expected.items():
            row = self.report["rooms"][number]
            self.assertEqual(row["path"], path)
            data = row["map"]["dungeon"]
            self.assertEqual(data["dungeon_start_area"], numbers(source, "dungeon start area", 4)
                             if "[dungeon start area]" in source else None)
            coords = numbers(source, "pathgate pos", 8)
            self.assertEqual(data["pathgate_pos"], [coords[i:i + 2] for i in range(0, 8, 2)])
            self.assertEqual(data["greed"], [[ord(c)-65 for c in
                             re.search(r"\[greed\]\s+\x60([A-P ]+)\x60", source)[1].replace(" ", "")]])
            tokens = block(source, "monster").split()
            self.assertEqual(len(tokens), 10 * len(data["monsters"]))
            for i, mob in enumerate(data["monsters"]):
                group = tokens[i * 10:(i + 1) * 10]
                self.assertEqual([mob["index"], mob["auto_level"], mob["level"], *mob["position"],
                                  mob["random_item_drop"], mob["specified_item_drop"]], list(map(int, group[:8])))
                self.assertEqual([mob["copy_type"], mob["monster_type"]["kind"]], [s[1:-1] for s in group[8:]])
            self.assertEqual(data["event_monster_position"], [
                list(map(int, row)) for row in re.findall(r"(-?\d+)\s+(-?\d+)\s+(-?\d+)",
                                                           block(source, "event monster position"))])
            for tag in ("animation", "background animation"):
                for ani in re.findall(r"\x60([^\x60]+\.ani)\x60", block(source, tag), re.I):
                    animations.add(path.rsplit("/", 1)[0] + "/" + ani.lower())
            tiles = re.findall(r"\x60([^\x60]+)\x60", block(source, "tile"))
            for tile, actual in zip(tiles, row["collision"]["tiles"], strict=True):
                raw = pvf.read(path.rsplit("/", 1)[0] + "/" + tile).decode("cp949")
                points = list(map(int, re.findall(r"-?\d+", raw.split("[pass type]")[1].split("[")[0])))
                self.assertEqual(points, [v for line in actual for v in line])
        self.assertEqual(set(self.report["animations"]), animations)

    def test_maze_and_gates(self):
        """检查两个首领位置的全部通道、墙壁及方向位，入口图形第二列不参与普通匹配。"""
        self.assertEqual(self.report["directions"], self.machine.directions())
        source = self.archive.read("dungeon/act1/lorien.dgn").decode("cp949")
        ids = numbers(source, "pathgate object", 10)
        dgn = self.report["dgn"]
        self.assertEqual(dgn["pathgate_object"], ids)
        self.assertEqual(dgn["mazes"][0]["greed"], [9, 4, 11, 12, 3, 6])
        self.assertEqual(dgn["mazes"][0]["start_map"], [[0, 0], [1, 0]])
        self.assertEqual(dgn["mazes"][0]["boss_map"], [[0, 2], [1, 2]])
        self.assertEqual(dgn["special_passive_object_item"][0]["items"], [[1000, 2000], [1004, 2000]])
        for tag in ("event monster", "event monster2"):
            section = dgn[tag.replace(" ", "_")]
            self.assertEqual(section["header"] + section["entries"][0], list(map(int, block(source, tag).split())))
        for boss, report in enumerate([self.report, self.second]):
            self.assertEqual([cell["initial"] for cell in report["cells"][:2]], [[3], [4]])
            self.assertEqual([cell["maps"] for cell in report["cells"]],
                             [[3], [4, 12], [8], [9], [14 if not boss else 10], [15 if boss else 11]])
            for cell in report["cells"]:
                x, y = cell["position"]
                for key, gates in cell["gates"].items():
                    expected = []
                    coords = report["rooms"][key]["map"]["dungeon"]["pathgate_pos"]
                    for i, (name, dx, dy) in enumerate([("Left", -1, 0), ("Right", 1, 0),
                                                        ("Up", 0, -1), ("Down", 0, 1)]):
                        target = [x + dx, y + dy]
                        if not report["directions"][cell["shape"]][i]:
                            if i >= 2:
                                continue
                            target, obj = None, ids[i * 3 + 2]
                        else:
                            leader = [boss, 2] in ([x, y], target)
                            obj = ids[[0, 3, 6, 8][i] + leader]
                        expected.append(dict(direction=name, object=obj, position=coords[i], destination=target))
                    self.assertEqual(gates, expected)

    def test_protocol(self):
        """独立组帧、Rust 逆向编解码和原指令实际栈参数必须一致。"""
        self.assertEqual(self.machine.command(), (16, struct.pack("<HBB", 1, 0, 0)))
        values = (0x1278, 0x2, 0x1)
        self.assertEqual(self.machine.command(selection=values), (16, struct.pack("<HBB", *values)))
        self.assertEqual(self.machine.command(True), (40, struct.pack("<II", 0x82345678, 0xF1D2B394)))
        self.assertEqual(self.report["cases"][0][1]["phase"], "AwaitingInfo")
        for packets, results in ((self.valid, self.report["cases"][0]), (self.alternate, self.second["cases"][0])):
            for event, row in zip(packets, results, strict=True):
                self.assertNotIn("error", row)
                self.assertEqual(row["wire"], next(iter(event.values())))
            self.assertEqual([r["phase"] for r in results[-4:]], ["AwaitingMap", "Loading", "AwaitingFinish", "Ready"])
            room = results[-1]["room"]
            original = self.report["rooms"][str(room["index"])]
            self.assertEqual(room["start_area"], original["map"]["dungeon"]["dungeon_start_area"])
            self.assertEqual(room["columns"], len(original["collision"]["tiles"]) * 14)
        info = self.report["cases"][0][2]["decoded"]
        self.assertEqual(self.machine.dungeon_info(self.info), (info["dungeon_index"], info["dungeon_difficulty"],
                         info["maze_index"], *info["boss_position"], *info["seal_door_position"]))
        rows, flags, prefix, count, hell = self.machine.start_map(start())
        frame = self.report["cases"][0][3]["decoded"]
        data = frame["info"]["Create"]
        mob, item = data["monsters"][0], data["items"][0]
        self.assertEqual((flags, prefix, count, hell), (frame["dungeon_flags"], mob["prefix"], len(data["items"]),
                                                        data["hell_enabled"]))
        self.assertEqual(rows, [(*frame["position"], 1, frame["map_random_seed"]),
                                (data["map_index"], len(data["monsters"])),
                                (mob["list_index"], mob["monster_unique_id"], mob["monster_index"], mob["monster_level"],
                                 mob["monster_type"], mob["is_box_monster"], mob["box_index"]),
                                (item["script_line_num"], item["item_unique_id"], item["item_index"], item["data"],
                                 item["durability"], item["amplify_type"], item["amplify_value"])])

    def test_rejections(self):
        """覆盖首图复用、非起始 MAP、越界、等级、难度、错序、逐字节截断及多余尾字节。"""
        for request, rows in zip(self.denied, self.denied_results, strict=True):
            self.assertEqual(rows[-1]["phase"], "Rejected")
            self.assertEqual(rows[-1]["wire"], request[-1]["server"])
        for request, rows in zip(self.bad, self.report["cases"][2:], strict=True):
            for row in rows[:-1]:
                self.assertNotIn("error", row, request)
            self.assertIn("error", rows[-1], request)
        retry = self.report["cases"][1]
        self.assertIn("error", retry[2])
        self.assertEqual(retry[2]["phase"], "AwaitingMap")
        self.assertNotIn("room", retry[2])
        self.assertEqual(retry[-1]["phase"], "Ready")

    def test_malformed_scripts(self):
        """小型独立归档验证未知标签、计数、坐标、多迷宫和事件怪物的变长行。"""
        head = b"[basis level] 1 [minimum required level] 1 "
        maze = b"[maze info] [size] 1 1 [greed] \x60A\x60 [start map] 0 0 [/start map] "
        event = b"[event monster] 1 2 3 4 5 6 7 8 9 10 11 12 [/event monster]"
        tile = b"[tile] \x60x.til\x60 [/tile] "
        with tempfile.TemporaryDirectory() as temp:
            pvf = Path(temp) / "test.pvf"
            good = head + maze * 2 + event
            bad = [head, head + maze.replace(b"0 0", b"2 0"), head + maze.replace(b"0 0", b"1"),
                   head + maze.replace(b"A", b"Q"), head + maze.replace(b"A", b"AB"),
                   head + maze + event.replace(b" 11", b""), head + b"[unknown] 1",
                   head + b"[special passive object item] 1 1 -1 [/special passive object item]",
                   head + b"[death tower map indexes] 2 1 1 [/death tower map indexes]"]
            bad_maps = [tile + v for v in (b"[monster] 1 2 [/monster]", b"[greed] \x60A\x60",
                        b"[monster specific AI] \x60[roaming]\x60 2 1 1 [/monster specific AI]",
                        b"[pathgate pos] 1 2 3 4", b"[special passive object] 1 0 0 0 1 [/special passive object]",
                        b"[unknown] 1")]
            for kind, script in [("dgn", good), *(("dgn", v) for v in bad), *(("map", v) for v in bad_maps)]:
                pvf.write_bytes(fixture([("test." + kind, script)]))
                result = subprocess.run([TOOL, kind, pvf, "test." + kind], capture_output=True, timeout=10)
                if script == good:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    doc = json.loads(result.stdout)
                    self.assertEqual(len(doc["mazes"]), 2)
                    self.assertEqual(doc["event_monster"]["entries"], [[3, 4, 5, 6, 7], [8, 9, 10, 11, 12]])
                else:
                    self.assertNotEqual(result.returncode, 0, script)
