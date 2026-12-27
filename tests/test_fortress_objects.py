"""同版 x86 地图物件构造、动作、销毁和 Rust 离屏双席测试。"""
import hashlib
from pathlib import Path
import subprocess
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class FortressObjects(unittest.TestCase):
    """只替换外部资源、网络和子物件创建边界，保留原版分支和参数。"""

    def test_factory_and_states(self):
        """核对正耐久特殊行的原工厂入口，以及 CNMapObject 对自定义状态的覆盖。"""
        self.assertEqual(hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for index in (8050, 8051, 8058, 8221, 8324, 8326, 8331, 8453, 8612, 8821, 8822):
            self.assertEqual(PassiveActionMachine().factory(index), 0x610bea)
        for special in (False, True):
            m = PassiveActionMachine()
            if special:
                m.write(m.obj, 0xd21404)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(0x61f31a, 0x61f35d)
            state = 3 if special else 2
            self.assertEqual(m.request(0), [5, 2, 0xf001, 7, state, 0])
            # 在 CNMapObject 验证 +238 的预警分派，不能直接从基类入口开始。
            table = m.read(m.obj)
            m.write(m.obj + 0x130, m.slots, m.slots + 4)
            m.write(m.slots, m.custom)
            m.stub(0x61fe70, 0)
            m.call(m.read(table + 0x238), m.obj, state, 0, 0, 0)
            self.assertEqual(m.read(m.obj + 0x11c), m.custom)
            self.assertEqual(m.read(m.obj + 0x7f4), state)
            self.assertEqual(m.call(m.read(table + 0x100), m.obj), m.read(m.custom + 0x20))
            self.assertNotIn(0x61fe70, [pc for pc, _, _ in m.log])

    def test_release(self):
        """61DF50 在 +944 置位时走一次 +3C0，只有控制席可调用 +2CC。"""
        for host in (False, True):
            for fallback in (False, True):
                for index in (2000, 2010):
                    m = PassiveActionMachine()
                    m.write(m.obj, 0xd21404)
                    m.write(m.obj + 0x944, int(fallback))
                    m.stub(0x4aba40, 1)
                    m.stub(0x620570, 0)
                    m.stub(0x61ec90, 0)
                    m.stub(0x4a8e70, 0, result=int(host))
                    create = m.read(0xd21404 + 0x2cc)
                    m.stub(create, 13, 13)
                    m.write(m.obj + 0x90c, m.slots, m.slots + 8)
                    m.write(m.slots, index, 1)
                    for _ in range(2):
                        m.call(0x61df50, m.obj, 0)
                    self.assertEqual((m.read(m.obj + 0x944) >> 8) & 255, int(fallback))
                    expected = [[index, 1, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0]] if host and fallback else []
                    self.assertEqual([args for pc, _, args in m.log if pc == create], expected)

    def test_declarations(self):
        """比对原档脚本和当前安装包，区分宽屏水平偏移与真实的对象或绑定变更。"""
        sys.path.insert(0, str(ROOT / 'tools'))
        from audit_death_actions import BLOCK, registry, relative
        from reference_pvf import Archive, WIDE_SHA256
        from version_manifest import load_sources, sha256

        original = load_sources()['client'] / 'Script.pvf'
        self.assertEqual(sha256(original), '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230')
        installed = ROOT / 'dnf-client/Script.pvf'
        wide = sha256(installed) == WIDE_SHA256
        source, current = Archive.open(original), Archive.open(installed)
        paths = registry(source, 'map')
        moved = {}
        for room in (*range(11100, 11124), *range(11201, 11233), 60043, 60044):
            before, after = [BLOCK.findall(p.read(paths[room]).decode('cp949', 'replace'))
                             for p in (source, current)]
            for (tag, left), (other, right) in zip(before, after, strict=True):
                self.assertEqual(tag, other)
                if tag == 'special passive object':
                    self.assertEqual(left.split(), right.split())
                if tag != 'passive object':
                    continue
                a, b = map(str.split, (left, right))
                for offset in (0, 2, 3):
                    self.assertEqual(a[offset::4], b[offset::4])
                for x, y in zip(a[1::4], b[1::4], strict=True):
                    if x != y:
                        self.assertEqual(int(y) - int(x), 224)
                        moved[room] = moved.get(room, 0) + 1
        self.assertEqual(moved, {11217: 8, 11232: 8} if wide else {})
        objects = registry(source, 'passiveobject')
        missing = set()
        for idx in (800, 2000, 2010, *range(8049, 8054), 8055, 8056, 8058, 8324, 8326, 8328, 8329, 8331, 30528):
            path = objects[idx]
            self.assertEqual(source.read(path), current.read(path), path)
            for token in source.read(path).decode('cp949', 'replace').split('`')[1::2]:
                if token.lower().endswith(('.ani', '.act', '.ptl')):
                    script = relative(path, token)
                    if script not in source.by_path:
                        self.assertNotIn(script, current.by_path)
                        missing.add((idx, script))
                    else:
                        self.assertEqual(source.read(script), current.read(script), script)
        self.assertEqual(missing, {(30528, 'passiveobject/monster/cosmofiend/particle/barreldestroy.ptl')})

    def test_rooms(self):
        """在原房间加载入口逐行检查并通过双席收发验证破损、掉落和移除。"""
        subprocess.run(["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
                        "--config", "profile.dev.package.dnf-pvf.opt-level=0",
                        "--config", "profile.dev.package.dnf-client.opt-level=0",
                        "test", "--offline", "--locked", "-p", "dnf-client", "--lib",
                        "fortress_objects", "--", "--nocapture", "--test-threads=1"],
                       cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
