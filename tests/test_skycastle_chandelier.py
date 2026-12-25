"""核对黑暗玄廊和城主宫殿的开关、回避修正、升降和原帧颜色。"""
import os
from pathlib import Path
import subprocess
import unittest

from reference_game_windows_exe import OriginalGameWindows
from test_monster_slot_evidence import Archive, registry

ROOT = Path(__file__).resolve().parents[1]


class Chandelier(unittest.TestCase):
    """槽位来自原 OBJ，开关和透明度在隔离的 x86 映像中执行。"""

    @classmethod
    def setUpClass(cls):
        """加载本机同版脚本的两份参数表。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.archive = archive
        paths = registry(archive, "passiveobject")
        cls.data = {i: list(map(int, archive.read(paths[i]).split(b"[int data]")[1]
                                .split(b"[/int data]")[0].split())) for i in (889, 890)}

    def test_lamp_layouts(self):
        """逐图读取原 MAP 普通物件，核对共享开关控制的各盏灯的出生高度。"""
        maps = registry(self.archive, "map")
        for height, rooms in [(450, (2203, 2208, 2210, 2213, 2216, 2217)),
                              (320, (2402, 2410, 2417))]:
            for room in rooms:
                raw = self.archive.read(maps[room]).split(b"[passive object]")[1]
                data = iter(map(int, raw.split(b"[/passive object]")[0].split()))
                rows = list(zip(data, data, data, data, strict=True))
                self.assertEqual(sum(i == 889 for i, *_ in rows), 1, room)
                self.assertEqual([z for i, x, y, z in rows if i == 890],
                                 [height] * (6 if room in (2203, 2417) else 7), room)

    def test_original_cover(self):
        """只替换位置和 int data 访问及后续父类更新，执行钳制判断、BC7400 和 AD79D0。"""
        m = OriginalGameWindows()
        lamp, table, ani = m.manager, m.manager + 0x1000, m.manager + 0x2000
        m.write(lamp, table)
        m.write(lamp + 0x894, ani)
        m.write(lamp + 8, *self.data[890])
        m.write(table + 0xa0, m.stop + 0x10)
        m.write(table + 0x1d8, m.stop + 0x20)
        m.cpu.mem_write(m.stop + 0x10, bytes.fromhex("8b4104 c3"))
        m.cpu.mem_write(m.stop + 0x20, bytes.fromhex("8b442404 8b448108 c20400"))
        m.cpu.mem_write(0x623bb0, b"\xc3")
        for height, alpha in [(150, 0), (225, 42), (320, 96), (450, 170)]:
            m.write(lamp + 4, height)
            m.write(ani + 0x88, 0x99123456)
            m.call(0x623c50, lamp)
            self.assertEqual(m.read(ani + 0x88), alpha << 24 | 0x123456)

    def test_original_switch(self):
        """保留 623E30、624D30、624A10 和 6244E0，替换属性存储、动画及房间外部接口。"""
        m = OriginalGameWindows()
        obj, table, room = m.manager, m.manager + 0x1000, m.manager + 0x2000
        m.write(obj, table)
        m.write(obj + 8, *self.data[889])
        m.write(obj + 0xd4, room)
        m.write(obj + 0xf4, room + 0x100)
        for slot, code in {
                0x1cc: "c20400", 0x1d8: "8b442404 8b448108 c20400", 0xfc: "c20400",
                0x240: "8b4130 c3", 0x37c: "8b442404 894130 c20400", 0x380: "c20400"}.items():
            m.write(table + slot, m.stop + slot * 4)
            m.cpu.mem_write(m.stop + slot * 4, bytes.fromhex(code))
        m.cpu.mem_write(0x4ac520, bytes.fromhex("c20c00"))
        # 给原场景循环一盏灯、一名敌人、队伍 11 的召唤物和夜视镜卡格。
        lamp, bodies, vt = room + 0x1000, room + 0x2000, room + 0x7000
        m.write(room + 0x10, room + 0x200, room + 0x210)
        m.write(room + 0x200, lamp, bodies, bodies + 0x1000, bodies + 0x2000)
        m.write(lamp, vt, 0x21)
        m.write(lamp + 0xc8, lamp + 0x100)
        for n, (team, index) in enumerate(((100, 700), (11, 700), (100, 1100))):
            body = bodies + n * 0x1000
            m.write(body, vt, 0x211)
            m.write(body + 0x47c, team)
            m.write(body + 0x1d8, index)
        # 原 +368 取属性组，替换 RTTI、物理写入、属性存储和刷新，保留类型和队伍分支。
        m.write(vt + 0x2c, m.stop + 0x2000)
        m.write(vt + 0x368, 0x7a6880, m.stop + 0x2100)
        m.cpu.mem_write(m.stop + 0x2000, bytes.fromhex("8b4104 3b442404 0f94c0 c20400"))
        m.cpu.mem_write(m.stop + 0x2100, bytes.fromhex("c20400"))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex("8b442404 c3"))
        m.cpu.mem_write(0x522c00, bytes.fromhex("8b442408 8901 c20800"))
        m.cpu.mem_write(0x40ff90, bytes.fromhex("8b442404 8b00 0101 c20400"))
        m.cpu.mem_write(0x4ae350, bytes.fromhex("8b442404 8b00 2901 c20400"))
        m.cpu.mem_write(0x4a8980, b"\xc3")
        m.call(0x623e00, obj)
        m.call(0x623e30, obj, 0)
        self.assertEqual(m.read(obj + 0x30), 16000)
        for _ in range(2):
            m.call(0x6248e0, obj)
            self.assertEqual([m.read(bodies + n * 0x1000 + 0x674) for n in range(3)], [500, 0, 0])
        for count, initial in [(3, 0), (10, 1)]:
            for n in range(count):
                self.assertEqual(m.read(obj + 0x888), initial)
                m.write(obj + 0x30, 9000)
                m.call(0x624d30, obj, 0, 0, 0)
            self.assertEqual(m.read(obj + 0x888), 1 - initial)
            self.assertEqual(m.read(obj + 0x30), 16000)
            self.assertEqual(m.read(lamp + 0x100), (1500 if initial else -1500) & 0xffffffff)
            self.assertEqual(m.read(bodies + 0x674), 500 * initial)
        for hp, state in [(8001, 0), (8000, 1), (0, 0)]:
            m.write(obj + 0x30, hp)
            m.call(0x624a10, obj, 0, 0, 0, 0, 0)
            self.assertEqual(m.read(obj + 0x888), state)

    def test_game(self):
        """复核回避来源、原始 05 耐久回放和已有吊灯乘员回归。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "--config", "profile.dev.package.dnf-pvf.opt-level=0", "test", "--locked",
                        "--offline", "-p", "dnf-game", "--lib", "--", "chandelier",
                        "underfoot_marve", "breakable_trap_peer"], cwd=ROOT, check=True)

    def test_client(self):
        """通过实际地图攻击框与画布，在两个副本复核开关和遮罩。"""
        out = ROOT / "artifacts/sky-light/frames"
        out.mkdir(parents=True, exist_ok=True)
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-client", "--lib",
                        "--", "chandelier_room_switch"], cwd=ROOT, check=True,
                       env={**os.environ, "DNF_CHANDELIER_FRAMES": str(out)})


if __name__ == "__main__":
    unittest.main()
