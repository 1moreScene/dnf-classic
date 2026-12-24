"""固定版本原指令对照及 Rust 正式 MAP、受击、发包和奖励测试。"""
import hashlib
import json
import subprocess
import struct
import unittest
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class BreakableTests(unittest.TestCase):
    """复用对象映像，只隔离 getAttackInfo 的返回指针和判交函数。"""

    def test_ice_field(self):
        """核对白色废墟的攻击框、复位时刻和原版通用动作表的两个状态。"""
        from reference_ani import parse
        from reference_pvf import Archive
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        base = "passiveobject/actionobject/trap/"
        self.assertEqual(PassiveActionMachine().factory(8018), 0x610bea)
        obj = b" ".join(pvf.read(base + "icefield.obj").lower().split())
        self.assertNotIn(b"[trap]", obj)
        self.assertIn(b"[etc action] `action/icefieldreset.act` `action/icefield.act`", obj)
        for index, name in enumerate(("icefield", "icefieldreset")):
            act = b" ".join(pvf.read(base + "action/" + name + ".act").split())
            self.assertIn(b"[SET ACTION] [CUSTOM] %d [NOW]" % index, act)
            frames = parse(pvf.read(base + "animation/" + name + ".ani"))["frames"]
            if index == 0:
                self.assertIn(b"[ON ATTACKSUCCESS]", act)
                self.assertIn(b"[ATTACKRECT] [RESET]", act)
                for frame in frames:
                    self.assertEqual([b["value"]["value"] for b in frame["boxes"] if b["code"] == 15],
                                     [[-54, -22, 0, 107, 45, 25]])
            else:
                self.assertIn(b"[FRAME] 8 8", act)
                self.assertFalse(any(f["boxes"] for f in frames))
                self.assertEqual(sum(p["value"]["value"] for f in frames[:8]
                                     for p in f["parameters"] if p["tag"] == "[DELAY]"), 2200)
            self.assertEqual(PassiveActionMachine().request(index, controlling=False), [])
            self.assertEqual(PassiveActionMachine().request(index), [5, 2, 0xf001, 7, 2 + index, 0])

    def test_rolling_stone_animation(self):
        """运行 62E6AB 的速度分支，核对停帧、换向下标和传给 ADE170 的实参。"""
        m = PassiveActionMachine()
        table = 0xD9F374
        m.write(m.obj, table)
        motion = m.obj + 0x9000
        m.write(m.obj + 0xC8, motion)
        m.write(motion, motion + 16)
        m.write(motion + 16, motion + 32)
        m.write(motion + 40, motion + 64)
        # 只替代物理轴 +8，按原调用约定返回 X 速度。
        m.cpu.mem_write(motion + 64, bytes.fromhex('D9 41 04 C2 04 00'))
        m.write(m.obj + 0xEC, m.action)
        m.write(m.obj + 0xF4, m.slots)
        m.write(m.slots, m.last)
        for address, count in [(0xADAF80, 1), (0xAD6F00, 1), (0xADB2A0, 1), (0xADE170, 1)]:
            m.stub(address, count, count)
        for slot, count in [(0xFC, 1), (0x118, 4), (0x11C, 1), (0x360, 1)]:
            m.stub(m.read(table + slot), count, count)
        for speed in (0., 4., 5., 200., -345.):
            with self.subTest(speed=speed):
                moving = abs(speed) >= 5
                old, new = (m.action, m.last) if speed >= 0 else (m.last, m.action)
                m.write(old + 0x60, m.slots, m.slots + 8 * 0x8C)
                m.write(old + 0xF8, 2)
                m.write(m.obj + 0xD8, old)
                m.write(m.obj + 0x87C, int(moving))
                m.cpu.mem_write(motion + 20, struct.pack('<f', speed))
                m.log.clear()
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x40)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.run(0x62E6AB, 0x62E869 if moving else 0x62E720)
                self.assertEqual(m.read(m.obj + 0x49C) & 255, int(moving))
                self.assertIn((m.read(table + 0x360), m.obj, [0 if moving else 2]), m.log)
                if moving:
                    self.assertIn((0xAD6F00, new, [5]), m.log)
                    self.assertIn((m.read(table + 0xFC), m.obj, [new]), m.log)
                    self.assertEqual(struct.unpack('<f', struct.pack('<I', m.log[-1][2][0]))[0], abs(speed))
                    self.assertEqual(m.log[-1][0], 0xADE170)
                else:
                    self.assertIn((0xADAF80, old, [1]), m.log)

    def test_monster_ai_condition(self):
        """保留实际 51CF90 行遍历与 50ED70 比较，只替换时钟、状态、HP、计数和发送接口。"""
        for hp, nearby, expected in [(50, 0, (0, 0)), (51, 1, (2, 0)),
                                     (51, 2, (2, 1)), (51, 3, (2, 2))]:
            with self.subTest(hp=hp, nearby=nearby):
                m = PassiveActionMachine()
                manager = m.obj + 0x10000
                m.write(manager + 0x90, m.slots, m.slots + 4)
                m.write(m.slots, m.obj)
                table = 0xE25994
                m.write(m.obj, table)
                m.write(m.obj + 0x261C, 0xFFFFFFFF, 0xFFFFFFFF)
                m.write(0xD0128C, m.stop + 0x600)
                m.stub(m.stop + 0x600, 0, result=1000)
                for offset, count, result in [(0x2C, 1, 1), (0x23C, 0, 0),
                                              (0x240, 0, hp), (0x244, 0, 101),
                                              (0x40, 0, 0x211), (0x44, 0, 10000)]:
                    address = m.stop + 0x700 + offset
                    m.write(table + offset, address)
                    m.stub(address, count, result=result)
                m.stub(0x4A8E70, 0, result=1)
                m.stub(0x50C3F0, 4, 4, result=nearby)
                m.stub(0x571010, 1, 1, result=2)
                for changed in (True, False):
                    m.packet.clear()
                    m.write(m.stack, m.stop)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                    m.cpu.reg_write(UC_X86_REG_ECX, manager)
                    m.run(0x51CF90, m.stop)
                    # 消息头先写，只有存在变化时才追加终止符并提交。
                    self.assertEqual(m.packet, [0x22, 2, 0x211, 10000, *expected, 0xFFFF]
                                     if changed else [0x22, 2])
                    m.write(m.obj + 0x261C, *expected)

    def test_ai_drop_offset(self):
        """运行原工厂跳转表及 5118E3 到 5118FB，验证两个不同值的真实输入。"""
        machine = PassiveActionMachine()
        self.assertEqual(machine.read(0xDF48A4 + 0x674), 0x7AB9E0)
        machine.write(machine.obj, 0xDF48A4)
        setter = machine.stop + 0x400
        machine.write(0xDF48A4 + 0x8C, setter)
        machine.stub(setter, 3, 3)
        for axis, value in enumerate((100, 180, 30)):
            address = setter + 16 * (axis + 1)
            machine.write(0xDF48A4 + 0x98 + 4 * axis, address)
            machine.stub(address, 0, result=value)
        for index, x, y in [(61704, 300, 150), (61456, 200, 0), (61811, 0, 0),
                            (61812, 0, 0), (61813, 0, 0)]:
            with self.subTest(index=index):
                machine.cpu.reg_write(UC_X86_REG_ESI, index)
                machine.run(0x7C2F90, 0x7C8952)
                machine.cpu.reg_write(UC_X86_REG_ESI, machine.slots)
                machine.cpu.reg_write(UC_X86_REG_EBX, machine.obj)
                machine.write(machine.slots + 0x390, x, y)
                machine.run(0x5118E3, 0x5118FB)
                self.assertEqual(machine.read(machine.obj + 0x2FC4), x)
                self.assertEqual(machine.read(machine.obj + 0x2FC8), x)
                # 隔离物品分配，保留两次取坐标和真正传入选点前的位置改写。
                machine.write(machine.stack, machine.stop, *([0] * 8))
                machine.cpu.reg_write(UC_X86_REG_ESP, machine.stack)
                machine.cpu.reg_write(UC_X86_REG_ECX, machine.obj)
                machine.run(0x7AB9E0, 0x511230)
                self.assertEqual(machine.log[-1], (setter, machine.obj, [100 + x, 180 + x, 30]))

    def test_starfish_egg(self):
        """执行原蛋的耐久初始化与破裂帧分派，隔离声音、控制权、创建和移除。"""
        for controlling in (0, 1):
            for hp in (0, 300):
                m = PassiveActionMachine()
                m.write(m.obj, 0xDA4794)
                m.write(m.obj + 0x208, m.slots)
                m.write(m.slots, 300, m.action)
                m.write(m.obj + 0xF4, m.slots)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(0x6311C0, 0x6311E0)
                self.assertEqual((m.read(m.obj + 0x51C), m.read(m.obj + 0x520)), (300, 300))
                m.write(m.obj + 0x51C, hp)
                m.write(m.obj + 0x8AC, 0)
                m.write(m.obj + 0x1BC, 0)
                m.stub(0x4A6B90, 0, result=m.action)
                m.stub(0x4A5F60, 4, 4)
                m.stub(0x4A8E70, 0, result=controlling)
                m.stub(0x630F90, 0)
                m.stub(0x4FA8F0, 13, 13)
                m.stub(0x4ABA40, 1, 1)
                for frame in (5, 6, 6, 8, 9):
                    m.write(m.action + 0xF8, frame)
                    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                    m.run(0x6313A4, 0x631480)
                    calls = [addr for addr, _, _ in m.log]
                    self.assertEqual(calls.count(0x4A5F60), int(frame >= 6))
                    self.assertEqual(calls.count(0x630F90), int(frame >= 6 and controlling and hp > 0))
                    self.assertEqual(calls.count(0x4ABA40), int(frame >= 9 and controlling))
                    children = [args for addr, _, args in m.log if addr == 0x4FA8F0]
                    self.assertEqual(children, [[1031] + [0]*6 + [4] + [0]*5] if frame >= 9 and controlling else [])
                self.assertEqual(m.read(m.obj + 0x51C), 0 if controlling else hp)

    def test_mechanism_resources(self):
        """验证副本运行时挂载的资源包、IMG 切片和国服字符串文件。"""
        root = ROOT / "dnf-client"
        for name in ("dungeon-tombstone-resources", "tombstone-audio", "dungeon-vehicle-resources", "vehicle-audio", "dungeon-fairy-text",
                     "dungeon-mechanism-resources", "mechanism-audio",
                     "dungeon-devices-resources", "devices-audio", "dungeon-sealed-resources",
                     "dungeon-special-rooms-resources",
                     "dungeon-starfish-resources", "starfish-audio"):
            manifest = json.loads((root / (name + ".json")).read_bytes())
            for asset in manifest["packages"] + manifest.get("files", []):
                path = root / (asset.get("output") or asset["path"])
                with self.subTest(path=path):
                    data = path.read_bytes()
                    self.assertEqual(hashlib.sha256(data).hexdigest(), asset["sha256"])
                    for entry in asset.get("entries", []):
                        if isinstance(entry, dict):
                            offset = entry["offset"]
                            raw = data[offset:offset + entry["bytes"]]
                            self.assertEqual(hashlib.sha256(raw).hexdigest(), entry["sha256"])

    def test_grass(self):
        """原初始化写入限制位和次数，逐一核对有血、无血的跳转终点。"""
        m = PassiveActionMachine()
        base = m.obj
        for gate in (0, 1, 2):
            for motion in (0, m.action):
                m.write(base + 0x898, 0)
                m.write(base + 0x208, m.slots, m.slots + 8)
                m.write(m.slots, 42, gate, motion)
                m.write(base + 0xf4, m.slots + 8, m.slots + 12)
                m.cpu.reg_write(UC_X86_REG_ESI, base)
                m.cpu.reg_write(UC_X86_REG_EBX, 1)
                m.run(0x61c4a2, 0x61c4ff)
                self.assertEqual(m.read(base + 0x898), int(gate == 1))
                self.assertEqual(m.read(base + 0x884), 2 if motion else 1)
                m.run(0x61c278, 0x61c282 if gate == 1 else 0x61c296)
                for blood in (0, 1):
                    m.write(m.action + 0x17c, blood)
                    m.cpu.reg_write(UC_X86_REG_EAX, m.action)
                    m.run(0x61c28c, 0x61c296 if blood else 0x61c2f2)
        m.write(base + 0x880, 0)
        for hits in (1, 2):
            m.cpu.reg_write(UC_X86_REG_ECX, base)
            m.run(0x5ee150, 0x5ee156)
            self.assertEqual(m.read(base + 0x880), hits)

    def test_map_object(self):
        """执行原七个整数槽的读取，最后一项停在传给两个 HP 接口前。"""
        m = PassiveActionMachine()
        m.write(m.obj + 0x208, m.slots, m.slots + 28)
        m.write(m.slots, 1, 3, 7, 10, 20, 30, 500)
        m.write(m.obj + 0x894, 0)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.run(0x61f7c0, 0x61f819)
        self.assertEqual([m.read(m.obj + k) for k in
                          (0x88c, 0x890, 0x894, 0x87c, 0x880, 0x884)], [1, 3, 1, 10, 20, 30])
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), 500)

    def test_mechanism_evidence(self):
        """核对本次独立机关、精灵、掉落和怪物行动的指令范围指纹。"""
        import sys
        subprocess.run([sys.executable, "tools/mechanism_evidence.py", "--check"],
                       cwd=ROOT, check=True)

    def test_runtime(self):
        """运行真实 PVF 上的客户端、游戏逻辑和服务端测试，无需操纵桌面。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "--config", "profile.dev.package.dnf-pvf.opt-level=0",
                        "--config", "profile.dev.package.dnf-client.opt-level=0",
                        "test", "--offline", "--locked", "-p", "dnf-game",
                        "-p", "dnf-protocol", "-p", "dnf-server", "-p", "dnf-client", "--lib", "--bins",
                        "--no-fail-fast", "breakable"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
