"""对照本地 Citris-60 的转职入口、原武器时钟、弹体叠加、资源与双端回放。"""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                              UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_ranger_resources import (Archive, EVIDENCE, GROUP, audit, collect, decode, vector, filename_key,
                                     load_sources, original_pvf, read_index, sha)


def single(x):
    """对照原 x87 的单精度写回点。"""
    return struct.unpack('<f', struct.pack('<f', x))[0]


class Ranger(unittest.TestCase):
    """仅替换外部对象、输入和原脚本访问器，执行实际 PE 指令。"""

    def test_input(self):
        """721ED4、722141 保留原分支、输入编号、资源消耗编号与 05 的两项数据。"""
        m = OriginalGameWindows()
        table, actor = m.manager, m.manager + 0x1000
        m.write(actor, table)
        for address, code in ((0x402180, '8b01c3'), (0x56B360, 'c3')):
            m.cpu.mem_write(address, bytes.fromhex(code))
        for slot, off, code in ((0x760, 0x100, 'c20800'), (0x78c, 0x200, 'c21000'), (0x2a0, 0x300, 'c21400')):
            m.write(table + slot, m.stop + off)
            m.cpu.mem_write(m.stop + off, bytes.fromhex(code))
        events = []

        def observe(cpu, pc, size, user):
            """记录 +760、+78C、+2A0 实际调用，返回匹配结果和扣费是否成功。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc == m.stop + 0x100:
                events.append(('query', m.read(sp + 4)))
            elif pc == 0x56B360:
                cpu.reg_write(UC_X86_REG_EAX, 0 if match else 0xffffffff)
            elif pc == m.stop + 0x200:
                events.append(('use', *(m.read(sp + i) for i in (4, 8, 12, 16))))
                cpu.reg_write(UC_X86_REG_EAX, accepted)
            elif pc == m.stop + 0x300:
                vector = m.read(sp + 8)
                events.append(('send', m.read(sp + 4), m.read(sp + 12),
                               *(m.read(i) for i in range(m.read(vector + 4), m.read(vector + 8), 4))))

        m.cpu.hook_add(UC_HOOK_CODE, observe)
        for skill, use, index, start, end in [(11, 11, 0, 0x722141, 0x7221F6), (20, 5, 1, 0x721ED4, 0x721FA1)]:
            for state in (0, 4, 6, 8, 11, 19, 23):
                for match, accepted in ((False, 1), (True, 0), (True, 1)):
                    events.clear()
                    m.write(actor + 0x1e20, state)
                    for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EBX, 0), (UC_X86_REG_EDI, 0xffffffff),
                                       (UC_X86_REG_EBP, m.stack + 512), (UC_X86_REG_ESP, m.stack)):
                        m.cpu.reg_write(reg, value)
                    m.cpu.emu_start(start, end, count=10000)
                    want = []
                    if state in (0, 11) or state == 8 and skill == 20:
                        want.append(('query', skill))
                        if match:
                            want.append(('use', use, 1, 1, 1))
                            if accepted:
                                want.append(('send', 28, 1, index, skill))
                    self.assertEqual(events, want, (skill, state, match, accepted))

    def test_revolver(self):
        """702E90、702FB0 与 67913E 分别执行下标、枪种、学习等级、倍率和贯穿叠加。"""
        m = OriginalGameWindows()
        table, actor, bullet = m.manager, m.manager + 0x1000, m.manager + 0x6000
        m.write(actor, table)
        for slot, off, code in [(0x368, 0x100, 'c20400'), (0x644, 0x200, 'c3'),
                                (0x670, 0x300, 'c20400'), (0x6a0, 0x400, 'c20400')]:
            m.write(table + slot, m.stop + off)
            m.cpu.mem_write(m.stop + off, bytes.fromhex(code))
        for pc, code in [(0x402180, '8b01c3'), (0x4c4570, 'c3'), (0x562690, 'c22000')]:
            m.cpu.mem_write(pc, bytes.fromhex(code))
        calls = []

        def read(cpu, pc, size, user):
            """输入当前枪种、实际攻速、有效等级和三项变化的原列，保留源指令的算术。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc == m.stop + 0x200:
                cpu.reg_write(UC_X86_REG_EAX, kind)
            elif pc == 0x4c4570:
                cpu.reg_write(UC_X86_REG_EAX, speed)
            elif pc == m.stop + 0x300:
                cpu.reg_write(UC_X86_REG_EAX, level)
            elif pc == m.stop + 0x400:
                cpu.reg_write(UC_X86_REG_EAX, m.read(sp + 4))
            elif pc == 0x562690:
                key = (cpu.reg_read(UC_X86_REG_ECX), m.read(sp + 4))
                calls.append(key)
                cpu.reg_write(UC_X86_REG_EAX, values[key])

        m.cpu.hook_add(UC_HOOK_CODE, read)
        for kind in range(5):
            for speed, level, delay, reload, pierce in [(1000, 0, 9, 11, 12), (1000, 2, 3, 20, 9), (1237, 8, 24, 35, 36)]:
                calls.clear()
                values = {(22, 0): delay, (23, 0): reload, (22, 1): pierce}
                applies = kind == 0 and level > 0
                m.write(actor + 0x33ec, 47)
                m.write(actor + 0x33f4, 113)
                m.write(actor + 0x3404, 842)
                base = single(1000 / speed)
                self.assertEqual(m.call(0x702E90, actor, 0), int(47 * base))
                self.assertEqual(m.call(0x702E90, actor, 1), int(113 * single(base - delay * single(.01) * applies)))
                self.assertEqual(m.call(0x702FB0, actor), int(842 * (single(speed * single(.001)) + reload * single(.01) * applies)))
                m.write(bullet + 0x880, kind)
                m.write(bullet + 0x530, 41)
                m.cpu.reg_write(UC_X86_REG_ESI, actor)
                m.cpu.reg_write(UC_X86_REG_EBX, bullet)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x67913E, 0x679181, count=1000)
                self.assertEqual(m.read(bullet + 0x530), 41 + pierce * applies)
                self.assertEqual(calls, list(values) if applies else [])

    def test_skill_piercing_order(self):
        """6798F2 连续执行 678F30 和 676170，检查武器、穿甲和左轮精通叠加后哪些技能覆盖 +530。"""
        m = OriginalGameWindows()
        table, actor, bullet, skill = (m.manager + k for k in (0, 0x1000, 0x6000, 0x8000))
        m.write(actor, table)
        m.write(bullet, table)
        # 保留 +7FC 的 7A9AE0 和 67A060。只提供武器、等级、技能实例、RTTI 和字段读写边界。
        m.write(table + 0x7FC, m.read(0xDF2844 + 0x7FC))
        for slot, code in [(0x644, '8b4104c3'), (0x670, '8b4108c20400'),
                           (0x6A0, '8b410cc20400'), (0x198, '8b4104c3'),
                           (0x68, '31c0c3'), (0xFC, 'c20400')]:
            address = m.stop + 8 * slot
            m.write(table + slot, address)
            m.cpu.mem_write(address, bytes.fromhex(code))
        for address, code in [(0xC5BA03, '8b442404c3'), (0x402180, '8b01c3'),
                              (0x404350, '8b4424048b008901c20400'), (0x4020F0, 'c3'),
                              (0x562690, '8b410cc22000')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.write(bullet + 4, actor)
        powers = []

        def snapshot(cpu, address, size, user):
            """在两个真实调用之间读取加成值，区分前置修正与最后写入的贯穿力。"""
            powers.append(m.read(bullet + 0x530))

        m.cpu.hook_add(UC_HOOK_CODE, snapshot, begin=0x67991A, end=0x67991A)
        for kind in range(5):
            for index in (-1, 5, 6, 9, 15, 47, 64, 72):
                powers.clear()
                m.write(actor + 4, kind, 1, skill)
                m.write(actor + 0x340C, 41)
                m.write(actor + 0x34D8, 17)
                m.write(actor + 0x3414, index)
                m.write(skill + 8, index, 23)
                for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x80),
                                   (UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, bullet)]:
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x6798F2, 0x679964, count=500)
                bonus = 41 + 17 + (23 if kind == 0 else 0)
                self.assertEqual(powers, [bonus])
                self.assertEqual(m.read(bullet + 0x530), 1000 if index in (6, 9, 64, 72) else bonus)

    def test_turning(self):
        """6775AE 比较转身标志、技能等级，验证同一 5 的动态伤害乘 20 等级列后才扣基准。"""
        m = OriginalGameWindows()
        actor = m.manager + 0x1000
        m.write(actor, m.manager)
        m.write(m.manager + 0x670, m.stop + 0x100)
        m.write(m.manager + 0x6a0, m.stop + 0x200)
        for addr, code in [(m.stop + 0x100, 'c20400'), (m.stop + 0x200, '8b442404c20400'), (0x562690, 'c22000')]:
            m.cpu.mem_write(addr, bytes.fromhex(code))
        calls = []

        def read(cpu, pc, size, user):
            """只提供有效等级、已修正的等级数据。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if pc == m.stop + 0x100:
                self.assertEqual(m.read(sp + 4), 20)
                cpu.reg_write(UC_X86_REG_EAX, level)
            elif pc == 0x562690:
                calls.append((cpu.reg_read(UC_X86_REG_ECX), m.read(sp + 4), m.read(sp + 8)))
                cpu.reg_write(UC_X86_REG_EAX, extra)

        m.cpu.hook_add(UC_HOOK_CODE, read)
        for turning in (0, 1):
            for level in (0, 1, 2):
                for base, extra in ((713, 111), (923, 137)):
                    calls.clear()
                    m.write(actor + 0x3484, turning)
                    for reg, v in [(UC_X86_REG_EDI, actor), (UC_X86_REG_EBX, base),
                                   (UC_X86_REG_EBP, m.stack + 256), (UC_X86_REG_ESP, m.stack)]:
                        m.cpu.reg_write(reg, v)
                    m.cpu.emu_start(0x6775AE, 0x677614, count=100)
                    self.assertEqual(calls, [(20, 0, level)] if turning and level else [])
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EBX),
                                     (base * extra // 100 if turning and level else base) - 100)

    def test_critical_sources(self):
        """6FF1D0 → 6FDBD0 实际执行武器、增益、类型和本体状态门及浮点乘法。"""
        m = OriginalGameWindows()
        actor, effect, other = m.manager + 0x1000, m.manager + 0x6000, m.manager + 0x7000
        m.write(actor, m.manager)
        m.write(effect, m.manager)
        for slot, offset in [(0x644, 0x100), (0x68, 0x200), (0x23c, 0x300)]:
            m.write(m.manager + slot, m.stop + offset)
            m.cpu.mem_write(m.stop + offset, b'\xc3')
        m.cpu.mem_write(0xc5ba03, b'\xc3')
        # 原 +34D0 和装备计算器返回单精度。调用者在返回处把 ST(0) 写入内存供断言。
        m.cpu.mem_write(0x4bd4f0, b'\xd9\x05' + struct.pack('<I', other) + bytes.fromhex('c20800'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        m.cpu.mem_write(m.stop + 0x500, b'\xd9\x1d' + struct.pack('<I', other + 4))

        def read(cpu, pc, size, user):
            """只替换多态查询与 RTTI 边界，两个原版类型地址由调用指令提供。"""
            if pc == 0xc5ba03:
                dst = m.read(cpu.reg_read(UC_X86_REG_ESP) + 16)
                cpu.reg_write(UC_X86_REG_EAX, other if dst == cls else 0)
            elif pc in (m.stop + 0x100, m.stop + 0x200, m.stop + 0x300):
                cpu.reg_write(UC_X86_REG_EAX, {0x100: gun, 0x200: active, 0x300: state}[pc - m.stop])

        m.cpu.hook_add(UC_HOOK_CODE, read)
        for gun in (0, 1):
            for active in (0, 1):
                for src, cls, state, applies in [(other, 0xfdf468, 0, True), (other, 0xfe42e4, 0, True),
                                                  (other, 0, 40, False), (actor, 0, 25, False), (actor, 0, 40, True)]:
                    for gear, bonus in [(1., 1.17), (1.3, 1.39)]:
                        m.write(actor + 0x34cc, effect)
                        m.cpu.mem_write(actor + 0x34d0, struct.pack('<f', bonus))
                        m.cpu.mem_write(other, struct.pack('<f', gear))
                        m.write(m.stack, m.stop + 0x500, src, 0)
                        m.cpu.reg_write(UC_X86_REG_ECX, actor)
                        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                        m.cpu.emu_start(0x6ff1d0, m.stop + 0x506, count=500)
                        result = struct.unpack('<f', m.cpu.mem_read(other + 4, 4))[0]
                        multiplier = single(bonus) if applies and active and not gun else 1.
                        self.assertEqual(result, single(single(gear) * multiplier))

    def test_scope_and_resources(self):
        """逐条对照原 SKL 和实际打包 IMG 正文，含觉醒列及跨职业入口。"""
        output = ROOT / 'dnf-client'
        client = load_sources()['client']
        original, local = original_pvf(), Archive.open(output / 'Script.pvf')
        evidence = audit(original, local)
        self.assertEqual(evidence, json.loads(EVIDENCE.read_bytes()))
        rows = evidence['skills']
        self.assertEqual(len(rows), 65)
        self.assertEqual({r['id'] for r in rows if not r['maximum'][1]}, {64, 66})
        self.assertEqual({r['id'] for r in rows if r['steal'] and 1 not in r['fitness']}, {2, 40, 42})
        images, scripts, sounds = collect(original, local, output)
        manifest = json.loads((output / (GROUP + '-resources.json')).read_bytes())
        self.assertEqual(manifest['scripts'], scripts)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        checked = set()
        for pack in manifest['packages']:
            path, src = output / pack['output'], client / pack['source']
            self.assertEqual(sha(path.read_bytes()), pack['sha256'])
            with src.open('rb') as f, path.open('rb') as g:
                table = {e['path'].lower(): e for e in read_index(f, src.stat().st_size, key)}
                for entry in read_index(g, path.stat().st_size, key):
                    name = entry['path'].lower()
                    self.assertNotIn(name, checked)
                    checked.add(name)
                    original_entry = table[name]
                    f.seek(original_entry['offset'])
                    g.seek(entry['offset'])
                    self.assertEqual(sha(f.read(original_entry['bytes'])), sha(g.read(entry['bytes'])))
        self.assertEqual(checked, images)
        audio = json.loads((output / (GROUP + '-audio.json')).read_bytes())
        self.assertEqual(set(audio['roots']), sounds)
        for pack in audio['packages']:
            self.assertEqual(sha((output / pack['path']).read_bytes()), pack['sha256'])

    def test_runtime(self):
        """通过正式输入和两端战斗、宽屏画布和混音器回放。"""
        env = dict(os.environ, RUST_MIN_STACK='16777216')
        for key in ('DNF_GUNNER_FRAMES', 'DNF_AT_GUNNER_FRAMES'):
            if key not in env:
                env[key] = self.enterContext(tempfile.TemporaryDirectory())
            else:
                directory = ROOT / env[key]
                directory.mkdir(parents=True, exist_ok=True)
                # Canvas::save 独占创建，复测保留上一轮截图，避免新旧时点混用。
                if any(directory.iterdir()):
                    env[key] = tempfile.mkdtemp(prefix='ranger-', dir=directory)
                print(f'{key}={env[key]}', flush=True)
        bins = [env.get(f'DNF_RANGER_{kind}_BINARY') for kind in ('GAME', 'CLIENT')]
        if any(bins):
            self.assertTrue(all(bins), '请同时提供游戏和客户端的测试程序')
            commands = [[binary] for binary in bins]
        else:
            cmd = ['cargo']
            for package in ('dnf-game', 'dnf-client'):
                for key in ('opt-level', 'debug'):
                    cmd.extend(['--config', f'profile.test.package.{package}.{key}=0'])
            commands = [cmd + ['test', '--locked', '--offline', '--no-fail-fast', '-j', '2',
                               '-p', 'dnf-game', '-p', 'dnf-client', '--lib', '--']]
        outputs = []
        for cmd in commands:
            result = subprocess.run(cmd + ['gunner_ranger_', 'at_ranger_dance_render',
                                           'at_ranger_sonic_widescreen', '--test-threads=2'], cwd=ROOT, env=env,
                                    text=True, stdout=subprocess.PIPE)
            self.assertEqual(result.returncode, 0, result.stdout)
            outputs.append(result.stdout)
        report = '\n'.join(outputs)
        for name in ('learning', 'room_entry', 'cross_crisis', 'turning_shot', 'death_by_revolver',
                     'awakening_peer', 'awakening_death_peer', 'awakening_weapon', 'hawk_counter',
                     'awakening_apc_death', 'awakening_touch', 'rapid_walk_peer', 'rapid_multi_peer',
                     'rapid_touch_walk', 'rapid_touch_multi', 'hawk_touch', 'multi_duel',
                     'touch_shot', 'touch_triple', 'shot_audio', 'hawk_party_hits', 'rapid_multi_party'):
            self.assertIn('gunner_ranger_' + name + ' ... ok', report)
        for job, key in ((2, 'DNF_GUNNER_FRAMES'), (5, 'DNF_AT_GUNNER_FRAMES')):
            self.check_frames(job, ROOT / env[key])

    def check_frames(self, job, folder):
        """从实际回放逐个读取两向及下射样本，核对宽屏画幅、按键生效、对象与图层回收。"""
        ids = (5, 9, 10, 11, 15, 20, 26, 51, 60, 72) + ((64,) if job == 2 else ())
        if job == 2:
            path = next(s['path'] for s in json.loads(EVIDENCE.read_bytes())['skills'] if s['id'] == 64)
            text = decode(Archive.open(ROOT / 'dnf-client/Script.pvf').read(path))[1]
            width, *levels = vector(text, 'level info')
            self.assertGreater(width, 7)
            # 走射连按两轮，空中停止连按。使用当前一级 SKL 的实战列，不在测试复制弹数。
            shots = 2 * levels[3] + levels[6]
        for skill in ids:
            for kind in range(1 if skill in (10, 26, 51) else 5):
                if kind == 3 and skill in (64, 72):
                    continue
                for right in (0, 1):
                    for suffix in (('', '-down') if skill in (11, 20) else ('',)):
                        base = f'{skill}-{kind}-0-{right}{suffix}'
                        data = json.loads((folder / (base + '.json')).read_bytes())
                        self.assertEqual([data[k] for k in ('job', 'skill', 'kind', 'right')],
                                         [job, skill, kind, right], base)
                        if skill == 51:
                            self.assertEqual(len(data['objects']['22254']), 2, base)
                        if skill == 64:
                            self.assertEqual(sum(map(len, data['objects'].values())), shots, base)
                        self.assertEqual(data['end'], [0] * 4, base)
                        self.assertEqual((data['layers_end'], data['generators_end']), (0, 0), base)
                        times = [f['t'] for f in data['frames']]
                        self.assertIn(data['focus'], times, base)
                        self.assertGreater(times[-1], data['focus'], base)
                        for time in times:
                            path = folder / f'{base}-{time}.png'
                            with path.open('rb') as stream:
                                header = stream.read(24)
                            self.assertEqual(struct.unpack('>II', header[16:]), (854, 480), path)


if __name__ == '__main__':
    unittest.main()
