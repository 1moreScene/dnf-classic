"""固定 Citris-60 的 35 命中窗口、周期与倒地列；Rust 和宽屏测试从真实职业入口重放。"""
from pathlib import Path
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_EIP)
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_skill_resources import Archive, sha, filename_key, read_index, load_sources, parse
from gunner_common_evidence import original_pvf


def entries(path, key, selected):
    """从实际 NPK 目录查内容，返回选择范围内的原始正文摘要。"""
    with path.open('rb') as stream:
        result = {}
        for item in read_index(stream, path.stat().st_size, key):
            name = item['path'].lower().replace('\\', '/')
            if selected is not None and name not in selected:
                continue
            stream.seek(item['offset'])
            assert name not in result
            result[name] = sha(stream.read(item['bytes']))
        return result


class NativeRaid(OriginalGameWindows):
    """共享函数输入输出在 ABI 边界注入，分支、列选择和实际 B2FA40/70/A0 指令保持原样。"""

    def __init__(self):
        """设置独立对象与虚表，固定角色、技能、动画和受击向量的记录器。"""
        super().__init__()
        self.actor = self.manager
        self.skill = self.manager + 0x5000
        self.body = self.manager + 0x6000
        self.table = self.manager + 0x7000
        self.write(self.actor, self.table)
        self.write(self.actor + 0xd8, self.body)
        self.write(self.table + 0x6a0, 0x2070000)
        self.write(self.table + 0x670, 0x2070010)
        self.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        self.cpu.mem_write(0x4a8e70, b'\x8b\x41\x04\xc3')
        self.cpu.mem_write(0x2070000, b'\xb8'+struct.pack('<I', self.skill)+b'\xc2\x04\x00')
        self.cpu.mem_write(0x2070010, b'\xb8\x09\x00\x00\x00\xc2\x04\x00')
        self.calls = []
        for fn, n in [(0x5619d0, 1), (0x562570, 2), (0x562690, 8),
                      (0xad8720, 1), (0x407070, 1), (0x2070000, 1), (0x2070010, 1)]:
            if fn < 0x2000000:
                self.cpu.mem_write(fn, b'\x8b\x01\xc2'+struct.pack('<H', 4*n))
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, n, begin=fn, end=fn)

    def observe(self, cpu, fn, size, n):
        """只记录调用点 this 与原栈参数，不修改角色标志。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.calls.append((fn, cpu.reg_read(UC_X86_REG_ECX),
                           [self.read(sp + 4 + i * 4) for i in range(n)]))

    def run_block(self, start, end, ebx=0):
        """保持 this、栈帧和局部变量分开，检查原指令片段准确停在下个基本块。"""
        self.calls.clear()
        for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBX, ebx),
                           (UC_X86_REG_EBP, self.stack+0x1000), (UC_X86_REG_ESP, self.stack)):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, end, count=1000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        assert self.cpu.reg_read(UC_X86_REG_ESP) == self.stack


class NativeTest(unittest.TestCase):
    """以 60 客户端的原始 PE 映像为参照。"""

    def test_body_windows(self):
        """逐帧区分受击框缺失、普通防御和防具判定，保留男女主体形状差异。"""
        pvf = original_pvf()
        for folder in ('animation', 'atanimation'):
            at = folder == 'atanimation'
            for name, times, attack, damage, armor in [
                ('airraid', [320] if at else [100]*4, [1] if at else [1]*4, [2] if at else [2]*4, None),
                ('bulletguard', [60,440], [0,0], [1,1] if at else [5,5], None),
                ('countershootready', [500], [0], [0], None),
                ('countershootshoot', [70,70,70,140,160], [0,1,2,2,0], [1]*5 if at else [4]*5, 1),
                ('doublegunhawkthrow', [70,70,300], [0]*3, [1]*3 if at else [1,2,2], None),
                ('doublegunhawkcatch', [70,70,500], [0]*3, [1]*3, None),
            ]:
                body = parse(pvf.read(f'character/gunner/{folder}/{name}.ani'))
                self.assertFalse(body['global_parameters'])
                for frame, ms, a, d in zip(body['frames'], times, attack, damage, strict=True):
                    params = {p['tag']: p['value']['value'] for p in frame['parameters']
                              if p['tag'] in ('[DELAY]', '[DAMAGE TYPE]', '[FLIP TYPE]')}
                    self.assertEqual(params['[DELAY]'], ms)
                    self.assertEqual(params.get('[DAMAGE TYPE]'), armor)
                    self.assertNotIn('[FLIP TYPE]', params)
                    boxes = [b['tag'] for b in frame['boxes']]
                    self.assertEqual(boxes.count('[ATTACK BOX]'), a)
                    self.assertEqual(boxes.count('[DAMAGE BOX]'), d)

    def test_resources(self):
        """按清单核对安装脚本、重包后全量目录和原始 IMG、音频正文。"""
        root = ROOT / 'dnf-client'
        original = load_sources()['client']
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        images = json.loads((root/'at_ranger_sonic-resources.json').read_text())
        audio = json.loads((root/'at_ranger_sonic-audio.json').read_text())
        self.assertEqual(images['exe_sha256'], sha((ROOT/'raw-exe/DNF.exe').read_bytes()))
        pvf, installed = original_pvf(), Archive.open(root/'Script.pvf')
        for script in images['scripts']:
            before = pvf.read(script['path'])
            self.assertEqual(before, installed.read(script['path']))
            self.assertEqual(script['sha256'], sha(before))
        expected = images['image_candidates']
        self.assertEqual(len(expected), 4)
        package, = images['packages']
        self.assertEqual(package['sha256'], sha((root/package['output']).read_bytes()))
        actual = entries(root/package['output'], key, None)
        self.assertEqual(actual, {name: source[0]['sha256'] for name, source in expected.items()})
        sources = {source[0]['source'] for source in expected.values()}
        for source in sources:
            names = {name for name, record in expected.items() if record[0]['source'] == source}
            self.assertEqual(entries(original/source, key, names), {n: actual[n] for n in names})
        self.assertEqual(len(audio['packages']), 3)
        originals = {sha(p.read_bytes()): p for p in (original/'SoundPacks').glob('*')
                     if p.name.lower().startswith(('sounds_char_gunner.', 'sounds_char_gunner_f.',
                                                   'sounds_char_priest_weapon.'))}
        for package in audio['packages']:
            target = root/package['path']
            self.assertEqual(package['sha256'], sha(target.read_bytes()))
            names = set(package['entries'])
            actual = entries(target, key, None)
            self.assertEqual(names, actual.keys())
            self.assertEqual(actual, entries(originals[package['source_sha256']], key, names))

    def test_air_raid(self):
        """验证状态分派、受体开窗、按动作总时长取整、累计计数与首轮/后续的 SKL 列。"""
        m = NativeRaid()
        self.assertEqual(m.read(0x71a1c8+4*(38-7)), 0x70c82c)
        self.assertEqual(m.read(0x71a28c+4*(38-6)), 0x71297f)
        self.assertEqual(m.read(0x72868c+4*(m.read(0x728700+38)&255)), 0x71f8ac)
        self.assertEqual(m.read(0xdf2844+0x268), 0x70a2b0)
        self.assertEqual(m.read(0xdf2844+0x26c), 0x7080d0)
        for state, stuck, control in ((19,0,1), (19,1,1), (19,0,0), (23,0,1)):
            m.write(m.actor+0x1e20, state)
            m.write(m.actor+4, control)
            m.write(m.stack+0x1010, stuck)
            m.run_block(0x70a7c5, 0x70a7fc)
            self.assertEqual(m.calls, [(0x2070000, m.actor, [35]), (0x5619d0, m.skill, [1])]
                             if state == 19 and not stuck and control else [])
        timer = m.actor+0x3a70
        for n, duration in ((3,320), (2,240), (5,251), (1,170)):
            m.write(m.skill, n)
            m.write(m.body, duration)
            m.run_block(0x712c19, 0x712c54, m.skill)
            self.assertEqual(m.calls, [(0x562570,m.skill,[0,m.actor]), (0xad8720,m.body,[0])])
            self.assertEqual([m.read(timer+i) for i in (0,4,12,16)], [duration//n,n-1,0,0])
            count = 0
            for t in [0,duration//n-1,duration//n]+[duration]*(n+1):
                step = int(t >= (count+1)*(duration//n) and count < n-1)
                self.assertEqual(m.call(0xb2faa0,timer,t)&255, step)
                count += step
                self.assertEqual(m.read(timer+16), count)
                m.run_block(0x7081eb, 0x70826e)
                columns = [(fn,a) for fn,_,a in m.calls if fn in (0x562570,0x562690)]
                self.assertEqual(columns, [(0x562570,[5+(count!=0),m.actor]),
                    (0x562690,[3+(count!=0),9,m.actor,0xffffffff,0xffffffff,13,0,0])])


class ReplayTest(unittest.TestCase):
    """先走公共动作与联机接收，再走真实宽屏场景。"""

    def assert_frames(self, folder):
        """校验左右桌面与手机投影的十五组起手、持续和退出图，拒绝只输出站立帧。"""
        for job, skill in ((2, 35), (5, 35), (5, 10), (5, 26), (5, 51)):
            for face, width in (('false', 854), ('true', 854), ('true', 1067)):
                key = f'{job}-{skill}-{face}-{width}-'
                frames = sorted(folder.glob(key+'*.png'))
                self.assertGreaterEqual(len(frames), 3, key)
                hashes = set()
                for frame in frames:
                    raw = frame.read_bytes()
                    self.assertEqual(struct.unpack('>II',raw[16:24]), (width, 480), frame)
                    hashes.add(sha(raw))
                self.assertGreater(len(hashes), 1, key)

    def test_replay(self):
        """复用已构建的同版测试或本机离线编译，确认包含所需的每项回放。"""
        frames = self.enterContext(tempfile.TemporaryDirectory())
        for kind, names in (('game', ('columns', 'hit', 'peer', 'pvp_exit', 'hawk_offsets', 'interrupt')),
                            ('client', ('widescreen',))):
            binary = os.getenv('DNF_AT_RANGER_' + kind.upper() + '_BINARY')
            cmd = [binary] if binary else ['cargo','test','--offline','--locked',
                                          '-p','dnf-'+kind,'--lib','--']
            output = subprocess.run(cmd+['at_ranger_sonic', '--test-threads=1'], cwd=ROOT,
                                    text=True, stdout=subprocess.PIPE,
                                    env=dict(os.environ, RUST_MIN_STACK='16777216',
                                             DNF_AT_RANGER_SONIC_FRAMES=frames))
            self.assertEqual(output.returncode, 0, output.stdout)
            for name in names:
                self.assertIn('at_ranger_sonic_'+name+' ... ok', output.stdout)
            if kind == 'game':
                for name in ('cancel', 'clock_swap', 'buff_swap'):
                    self.assertIn('at_ranger_shared_'+name+' ... ok', output.stdout)
        self.assert_frames(Path(frames))


if __name__ == '__main__':
    unittest.main()
