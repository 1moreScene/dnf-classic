"""隔离复核人偶玄关雕像的原生换招分派和客户端绘制。"""
import re
import subprocess
import unittest
from pathlib import Path

from reference_game_windows_exe import OriginalGameWindows
from reference_ani import parse
from test_monster_slot_evidence import Archive, Constructors, dispatch, registry, relative
import test_expeller

ROOT = Path(__file__).resolve().parents[1]


class CharacterStatue(unittest.TestCase):
    """用本机原指令核对附层槽位，以真实地图检查渲染。"""

    def test_attack_sources(self):
        """逐个执行工厂，检查主体的攻击帧，刀光只参与显示。"""
        image = Constructors()
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        mobs = registry(pvf, 'monster')

        def attack_frames(owner, name):
            """按零基帧号收集原 ANI 的攻击框。"""
            frames = parse(pvf.read(relative(owner, name.decode('ascii'))))['frames']
            return [i for i, f in enumerate(frames) if any(b['code'] == 15 for b in f['boxes'])]

        for index, update, state, frames in [
                (80, '8170c0', '817660', [1, 3, 4, 7, 8]),
                (81, '8171e0', '8176f0', [1, 2, 3, 4, 5, 6]),
                (82, '817770', '8178f0', []),
                (83, '817430', '817990', [3, 4, 5]),
                (84, '817010', '8174f0', [3])]:
            self.assertEqual(dispatch(image, index)[3:5], [update, state])
            owner = mobs[index]
            raw = pvf.read(owner)
            body = re.search(rb'\[attack motion\]\s*`([^`]+)`', raw)[1]
            self.assertEqual(attack_frames(owner, body), frames)
            self.assertEqual(b'[throw attack]' in raw, index == 81)
            if index == 84:
                section = raw.split(b'[etc motion]')[1].split(b'[/etc motion]')[0]
                _, first, second = re.findall(rb'`([^`]+)`', section)
                for name in (first, second):
                    self.assertEqual(attack_frames(owner, name), [])

    def test_sword_state(self):
        """保留原槽查表和进出状态判断，仅隔离安全整数、基类及动画调用。"""
        m = OriginalGameWindows()
        obj, table, slots = m.manager, 0xe751fc, 0x2020000
        m.write(obj, table)
        m.write(obj + 0x304d, 1)
        m.write(obj + 0x1b2c, slots, slots + 12)
        first, second = 0x2030000, 0x2040000
        m.write(slots, 0, first, second)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        remove, add = m.read(table + 0x108), m.read(table + 0x104)
        self.assertEqual((remove, add), (0x4a7c50, 0x4bbd80))
        stub(remove, 1)
        stub(add, 10)
        stub(0xad9bc0, 1)
        stub(0x50ef20, 4)
        for old, state, slot in [(0, 8, 0), (8, 8, 0), (8, 0, 0), (0, 8, 1)]:
            m.write(obj + 0x1e20, old)
            m.write(obj + 0x20dc, slot)
            calls.clear()
            m.call(0x8174f0, obj, state, 0, 0, 0)
            clean = [(remove, first), (remove, second)]
            expected = clean.copy() if old == 8 else []
            expected.append((0x50ef20, state, 0, 0, 0))
            if state == 8 and slot == 0:
                expected += clean + [(0xad9bc0, 1)] * 2
                expected += [(add, layer, ani, 0, 0, 0, 0, 0, 0, 0, 1)
                             for layer, ani in [(20, first), (30, second)]]
            self.assertEqual(calls, expected)

    def test_render(self):
        """运行真实房间的接收、动作推进、子弹及绘制差分。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        '--config', 'profile.dev.package.dnf-client.opt-level=0',
                        '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
                        'test', '--offline', '--locked', '-p', 'dnf-client', '--lib',
                        'character_statue_pixels'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
