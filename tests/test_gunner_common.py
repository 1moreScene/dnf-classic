"""复查 Citris-60 学习表、原指令和按需资源，并由 Python 启动战斗与离屏渲染回放。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_common_evidence import collect, sha
from gunner_skill_resources import collect as dependencies, filename_key, read_index, load_sources


class GunnerCommon(unittest.TestCase):
    def test_original(self):
        """未转职可学职业技能、跨职业公共项、对象工厂及原帧门分别检查。"""
        actual = collect()
        record = json.loads((ROOT / 'docs/pvf-script/evidence/gunner-common.json').read_bytes())
        self.assertEqual(record, actual)
        ids = {item['id'] for item in actual['skills']}
        self.assertEqual({n for n in ids if n < 169},
                         {3, 4, 6, 7, 8, 12, 13, 14, 16, 18, 19, 25, 27, 30, 33, 37, 47, 56, 84, 85, 86})
        self.assertEqual(len(ids), 44)
        self.assertEqual(len(actual['weapons']), 5)
        for i, weapon in enumerate(actual['weapons']):
            self.assertEqual(weapon['kind'], i)
            self.assertEqual(weapon['draw_multiplier'], weapon['mastery_input'] if i == 3 else 1.0)
            self.assertEqual(weapon['objects'], [22001 + i * 3 + n for n in range(3)])
            self.assertEqual(weapon['lift_offsets'], [None, None] if i == 3 else
                             [[-15, 0], [-15, -8]] if i == 4 else [[0, 0], [0, 0]])
        self.assertEqual(actual['constructors']['22207'], '0x5f3f60')
        self.assertEqual(actual['tread']['destroy'], [300, 301])
        self.assertEqual(actual['tread']['duration'], 300)
        self.assertEqual(len(actual['tread']['decisions']), 18)
        for row in actual['tread']['decisions']:
            repeat = row['target'] == 'alive' and row['count'] < actual['tread']['limit']
            self.assertEqual(row['request'], None if row['frame'] < 12 else 1 if repeat else 2)

    def test_trodden(self):
        """执行 CNTrodden 的 ACT、ANI 切换和帧定位，外部提供动作表、重量和坐标。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
        m = OriginalGameWindows()
        vtable, trodden, target, source, owner, down = (m.manager + offset for offset in
                                                       (0, 0x1000, 0x2000, 0x5000, 0x6000, 0x7000))
        m.write(trodden + 4, target)
        m.write(trodden + 0x70, source)
        m.write(target, vtable)
        m.write(source, vtable)
        # 外部虚表边界。按原 thiscall 参数字节数清栈。
        slots = {0x3c0: 4, 0x3c4: 0, 0x398: 4, 0x39c: 0, 0x110: 0, 0x100: 0, 0x10c: 4,
                 0xfc: 4, 0x368: 4, 0x118: 16, 0xcc: 0, 0x98: 0, 0x9c: 0, 0x8c: 12}
        for slot, size in slots.items():
            address = m.stop + slot
            m.write(vtable + slot, address)
            m.cpu.mem_write(address, bytes([0xc2, size, 0]))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x4cd380, bytes.fromhex('c3'))
        for pc in (0xae45e0, 0xad6f00, 0xadb2a0):
            m.cpu.mem_write(pc, bytes.fromhex('c20400'))

        def record(cpu, address, size, data):
            """记录原版提交的帧、受击槽、声音和受体位置，保留 4A0170 的帧数计算。"""
            arg = cpu.reg_read(UC_X86_REG_ESP) + 4
            slot = address - m.stop
            if slot in slots:
                result = 0
                if slot in (0x398, 0x3c0) and (slot == 0x3c0) == act:
                    if second or not m.read(arg):
                        result = down + 0x100 + m.read(arg)
                elif slot == 0x39c or slot == 0x3c4 and act:
                    result = down
                elif slot in (0x10c, 0xfc) and m.read(arg):
                    bodies.append(m.read(arg) - down)
                elif slot == 0x118:
                    sounds.append(m.read(arg))
                elif slot == 0x8c:
                    positions.append([m.read(arg + i) for i in (0, 4, 8)])
                elif slot in (0x98, 0x9c):
                    result = 100
                cpu.reg_write(UC_X86_REG_EAX, result)
            elif address == 0x4cd380:
                cpu.reg_write(UC_X86_REG_EAX, weight)
            elif address in (0xae45e0, 0xad6f00):
                frames.append((address, m.read(arg)))

        m.cpu.hook_add(UC_HOOK_CODE, record)
        for act, second, count, landing, weight, sound in [
                (False, False, 6, 2, 60000, 0xd26308), (False, True, 7, 3, 60001, 0xd262f0),
                (True, False, 8, 1, 100000, 0xd262f0), (True, True, 5, 2, 100001, 0xd262d8)]:
            m.write(down + 0x60, down, down + 140 * count)
            m.write(target + 0x1fa8, landing)
            m.write(trodden + 0x74, -1, 0)
            bodies, sounds, positions, frames = [], [], [], []
            for frame in (2, 3, 4, 9, 10, 10, 11):
                m.write(owner + 0xf8, frame)
                m.call(0x5d4ab0, trodden, owner)
            self.assertEqual(bodies, [0x100 + int(second)] + [0] * 5)
            self.assertEqual(sounds, [sound, 0xd48930])
            self.assertEqual(positions, [[40, 99, 0]] * 2 + [[40, 99, 0xffffffff]] + [[40, 99, 0]] * 4)
            self.assertEqual(frames, [(0xae45e0 if act else 0xad6f00, n)
                                      for n in [count - 1] * 3 + [landing, count - 1]])

    def test_resources(self):
        """重算全部动画和粒子引用，逐条核对增量 IMG 内容、生成清单与原 NPK。"""
        output = ROOT / 'dnf-client'
        source = load_sources()['client']
        images, scripts, sounds = dependencies(output)
        manifest = json.loads((output / 'gunner-skill-resources.json').read_bytes())
        self.assertEqual(manifest['scripts'], scripts)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        checked = set()
        for package in manifest['packages']:
            path = output / package['output']
            self.assertEqual(sha(path.read_bytes()), package['sha256'])
            src = source / package['source']
            with src.open('rb') as original, path.open('rb') as subset:
                table = {entry['path'].lower(): entry for entry in read_index(original, src.stat().st_size, key)}
                for entry in read_index(subset, path.stat().st_size, key):
                    name = entry['path'].lower()
                    self.assertNotIn(name, checked)
                    checked.add(name)
                    old = table[name]
                    original.seek(old['offset'])
                    subset.seek(entry['offset'])
                    self.assertEqual(sha(original.read(old['bytes'])), sha(subset.read(entry['bytes'])), name)
        self.assertEqual(images, checked)
        audio = json.loads((output / 'gunner-skill-audio.json').read_bytes())
        self.assertEqual(set(audio['roots']), sounds)
        for package in audio['packages']:
            self.assertEqual(sha((output / package['path']).read_bytes()), package['sha256'])

    def test_rust(self):
        """实际职业输入、双席收发、效果回收、场景绘制与混音均走正式实现。"""
        for package in ('dnf-game', 'dnf-client'):
            subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib', 'gunner_',
                            '--', '--test-threads=2'], check=True, cwd=ROOT,
                           env={**os.environ, 'RUST_MIN_STACK': '16777216'})


if __name__ == '__main__':
    unittest.main()
