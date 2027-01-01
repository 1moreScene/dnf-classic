"""原 1082 手雷的 MOB 发射、工厂实参、引信和 ETC 选择。"""
import hashlib
import re
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_ani import parse
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive, CITRIS_SHA256
from audit_death_actions import registry, relative
from version_manifest import load_sources


class StatueGrenade(unittest.TestCase):
    """原映像保留构造、读表和选层逻辑，外部贴图、音频与网络调用只记录实参。"""

    @classmethod
    def setUpClass(cls):
        """以原始 MAP 和 MOB 的登记号找到 OBJ，不依赖 PTL 内占位对象的编号。"""
        pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        assert hashlib.sha256(pvf.data).hexdigest() == CITRIS_SHA256
        room = pvf.read(registry(pvf, "map")[6204])
        assert re.search(rb"\[monster\]\s*1082\s", room)
        mob = pvf.read(registry(pvf, "monster")[1082]).decode("cp949")
        obj = int(re.search(r"`\[passive object index\]`\s*(\d+)", mob)[1])
        cls.frame = int(re.search(r"`\[throw frame\]`\s*(\d+)", mob)[1])
        cls.height = int(re.search(r"`\[passive object start z cood\]`\s*(\d+)", mob)[1])
        path = re.search(r"`\[passive object filename\]`\s*`([^`]+)`", mob)[1]
        cls.ptl = pvf.read(path)
        cls.index = obj
        cls.path = registry(pvf, "passiveobject")[obj]
        cls.script = pvf.read(cls.path).decode("cp949")
        cls.fuse = int(re.search(r"\[int data\]\s*(\d+)", cls.script)[1])
        cls.pvf = pvf

    def test_throw(self):
        """509BAE 至 509D6A 只有控制者超过帧号后才将 OBJ 与 PTL 分别交给 4FA610。"""
        self.assertEqual((self.index, self.frame, self.height), (30536, 3, 97))
        self.assertIn(b"[stop]", self.ptl)
        self.assertNotIn(b"[life time]", self.ptl)
        self.assertIn(b"22236", self.ptl)
        for local, frame, end in [(1, 3, 0x509F7D), (0, 4, 0x509F26), (1, 4, 0x4FA610)]:
            m = PassiveActionMachine()
            vt, row = 0xE5B2BC, m.slots
            self.assertEqual(m.read(vt + 0x2CC), 0x4FA8F0)
            m.write(m.obj, vt)
            m.write(m.obj + 0xD8, m.action)
            m.write(m.action + 0xF8, frame)
            m.write(m.obj + 0x2A88, row)
            m.write(row + 0x10, self.index, 0, self.frame)
            for i, value in enumerate([0, 0, self.height]):
                m.write(row + 0x20 + 16*i, row + 0x80 + 4*i)
                m.write(row + 0x80 + 4*i, value)
            m.write(row + 0x58, 1)
            m.write(row + 0x60, 1)
            m.write(m.stack + 8, 1)
            m.write(m.stack - 0x18, 0)
            m.write(m.obj + 0x2AAC, row + 0x100)
            m.write(row + 0x104, row + 0x110)
            m.write(row + 0x110, m.custom)
            m.stub(0x4A8E70, 0, result=local)
            for slot, value in ((0x174, 0), (0x68, 1), (0xCC, 1),
                                (0x98, 409), (0x9C, 211), (0xA0, 0)):
                m.stub(m.read(vt + slot), 0, result=value)
            for reg, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBX, 0), (UC_X86_REG_EDI, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)):
                m.cpu.reg_write(reg, value)
            m.run(0x509BAE, end)
            if local and frame > self.frame:
                # 4FA9D7 返回后还原 PTL 原点，须在 4FA610 入口读取调用栈及传入的运动块。
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual([m.read(sp + 4*i) for i in range(1, 11)],
                                 [m.obj, self.index, 0, m.custom] + [0]*6)
                self.assertEqual([m.read(m.custom + i) for i in (0, 4, 8)], [409, 211, 97])

    def test_fuse(self):
        """5F7950 进入 6753E0，保留 +1D8 的原读数和状态请求。未安装 ATK 写入路径。"""
        self.assertEqual(PassiveActionMachine().factory(self.index), 0x6180F6)
        m = PassiveActionMachine()
        self.assertEqual(0x618117 + m.read(0x618113) - 2**32, 0x5F7950)
        vt = 0xD697C4
        m.stub(0x49C040, 2)
        m.write(m.obj + 0x1D8, self.index)
        m.write(m.obj + 0x208, m.slots, m.slots + 4)
        m.write(m.slots, self.fuse)
        state = m.read(vt + 0x238)
        self.assertEqual(state, 0x6754C0)
        m.stub(state, 4, 4)
        m.call(0x5F7950, m.obj, self.index, 0)
        self.assertEqual((m.read(m.obj), m.read(m.obj + 0x87C)), (vt, 1500))
        self.assertEqual([args for pc, _, args in m.log if pc == state], [[2, 0, 1, 1]])
        self.assertEqual(m.read(vt + 0x194), 0x675050)
        request, destroy = m.read(vt + 0x2A0), m.read(vt + 0x170)
        m.stub(request, 5, 5)
        m.stub(destroy, 1, 1)
        m.stub(0x4AAE90, 0)
        m.stub(m.read(vt + 0xA0), 0, result=0)
        m.stub(0xBC3B90, 0, result=self.fuse)
        m.write(m.obj + 0x880, 1)
        m.write(m.obj + 0x7F4, 2)
        m.call(0x675050, m.obj)
        self.assertEqual([a[0] for pc, _, a in m.log if pc == request], [3, 4])
        m.write(m.obj + 0x7F4, 4)
        m.write(m.obj + 0xD8, m.action)
        for flags in [0, 0x20]:
            m.write(m.action + 0x168, flags)
            m.call(0x675050, m.obj)
            self.assertEqual([a for pc, _, a in m.log if pc == destroy], [[0]] if flags else [])

    def test_blast(self):
        """675532 覆盖空中和地面分支。仅 ETC 1 含攻击框，层号 -1 的 ETC 2 不另判交。"""
        motions = self.script.split("[etc motion]")[1].split("[/etc motion]")[0]
        layers = re.findall(r"`([^`]+)`", motions)
        self.assertEqual(len(layers), 3)
        parsed = [parse(self.pvf.read(relative(self.path, name)))["frames"] for name in layers]
        self.assertEqual([any(box["code"] == 15 for frame in frames for box in frame["boxes"])
                          for frames in parsed], [False, True, False])
        attack = re.search(r"\[etc attack info\]\s*`([^`]+)`", self.script)[1]
        self.assertRegex(self.pvf.read(relative(self.path, attack)), rb"\[damage\]\s+500\b")
        for z in (0, 31):
            m = PassiveActionMachine()
            vt = 0xD697C4
            m.write(m.obj, vt)
            m.write(m.obj + 0x874, self.index)
            m.write(m.obj + 0xF4, m.slots)
            m.write(m.slots, *range(len(layers)))
            body, attach, atk = (m.read(vt + p) for p in (0xFC, 0x104, 0x1A4))
            m.stub(m.read(vt + 0xA0), 0, result=z)
            m.stub(0x4AA9E0, 4)
            m.stub(body, 1, 1)
            m.stub(attach, 10, 10)
            m.stub(0xAD9BC0, 1)
            m.stub(0x521F20, 1)
            m.stub(0x537A00, 1, 1, result=m.custom)
            m.stub(atk, 1, 1)
            m.call(0x6754C0, m.obj, 4, 0, 1, 1)
            self.assertEqual([a for pc, _, a in m.log if pc == body], [[1]])
            self.assertEqual([a[:2] for pc, _, a in m.log if pc == attach], [[0xFFFFFFFF, 2]])
            self.assertEqual([a for pc, _, a in m.log if pc == 0x537A00], [[0]])
            self.assertEqual([a for pc, _, a in m.log if pc == atk], [[m.custom]])


if __name__ == "__main__":
    unittest.main()
