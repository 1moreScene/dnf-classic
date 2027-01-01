"""六职业实际键盘回放、原 EXE 取消绘制参数、霸体门、命中与同屏压力验证。"""
import hashlib
import json
import os
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from reference_ani import parse
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills, UC_HOOK_CODE, UC_X86_REG_ESP
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI
from test_job_actions import ROOT, Replay, play, tap
from test_combat_audio import commands


class OriginalEffects(OriginalSkills):
    """只提供时钟、当前帧、日志和显卡接口，缩放及颜色由 4DCF60 实际计算。"""
    def __init__(self):
        """保留角色原虚表，设置可复用的主体和原保护值。"""
        super().__init__()
        self.frame = self.allocate(0x100)
        self.write_i(self.actor, 0xdf1844)
        self.protect(self.actor + 0x1e18, 0)
        self.write_i(self.actor + 0xd8, self.obj)
        self.write_i(self.obj + 0xf8, -1)
        self.write_i(self.obj + 0x104, 0x42c80000)
        self.write_i(self.actor + 0x21d0, 1)
        self.write_i(self.actor + 0x2f98, self.frame)
        self.write_i(0x1164310, 0)
        self.write_i(0x1164314, 0)
        self.cpu.mem_write(0xb8e410, bytes.fromhex('c21000'))
        self.cpu.mem_write(0xad5da0, bytes.fromhex('c23000'))
        self.cpu.hook_add(UC_HOOK_CODE, self.draw, begin=0xad5da0, end=0xad5da0)

    def draw(self, cpu, _address, _size, _data):
        """截取临时倍率被还原之前传递到 AD5DA0 的原参数。"""
        args = struct.unpack('<12I', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4, 48))
        if args[4:7] != (self.frame, 2, 1):
            raise AssertionError(args)
        scale = []
        for offset in (0x10, 0x14):
            at = self.frame + offset
            scale.append(struct.unpack('<f', struct.pack('<I', (self.read_i(at)-at) & 0xffffffff))[0])
        if scale[0] != scale[1] or args[7] & 0xffffff != (args[7] & 255) * 0x010101:
            raise AssertionError((scale, args))
        self.result = dict(scale=scale[0], brightness=args[7] & 255, alpha=args[8] >> 24)

    def cancel(self, age):
        """首帧按原零哨兵初始化，外层 4E6B1F 在计时达到 600 时不再调用。"""
        self.result = None
        self.write_i(0x20c7020, age+1)
        self.call(0x4dcf60, [0, 100, 80, 0, 600, 1], receiver=self.actor)
        return self.result

    def load_frames(self, kinds):
        """原 AE0AA0 初始化每条 0x8C 帧。未声明类型时保留实际默认值。"""
        start = self.allocate(len(kinds)*0x8c)
        self.write_i(self.obj+0xf8, -1)
        self.write_i(self.obj+0x60, start)
        self.write_i(self.obj+0x64, start+len(kinds)*0x8c)
        for i, kind in enumerate(kinds):
            frame = start+i*0x8c
            self.call(0xae0aa0, [], receiver=frame)
            if kind is not None:
                self.write_i(frame+0x30, frame+0x30+kind)

    def armor(self, index, override):
        """执行原选帧、完整视觉帧复制、类别查询与普通存活主体绘制门。"""
        self.call(0xada280, [index], receiver=self.obj)
        raw = self.call(0x4a6c80, [], receiver=self.actor)
        self.write_i(self.actor+0x49e, 0)
        self.call(0x4f8d60, [int(override), int(override)], receiver=self.actor)
        return raw, bool(self.call(0x4baf30, [], receiver=self.actor) & 255)


class ActionEffectsTests(unittest.TestCase):
    """同版本来源、最终外观和有界对象生命周期。"""

    def cancel_fixture(self):
        """给原接收分支提供技能查找、时钟、声音出口和两帧主体。"""
        o = OriginalEffects()
        o.load_frames([None, 1])
        o.write_i(o.actor+0x2f98, 0)
        skill = o.allocate(0x150)
        o.cpu.mem_write(o.code+0xb80, b'\xb8'+struct.pack('<I', skill)+b'\xc2\x04\x00')
        o.write_i(0xdf1844+0x6a0, o.code+0xb80)
        o.cpu.mem_write(0x4498c0, b'\xc3')
        o.cpu.mem_write(0xbd05e0, b'\x31\xc0\xc3')
        for offset in (8,16,24,32,40):
            o.protect(o.actor+0x2f60+offset, int(offset==16))
        return o, skill

    def receive_cancel(self, o, skill, index, state, kind, frame):
        """从自动冷却之后执行公共接收分支，读取职业收尾之前的取消标志。"""
        o.protect(o.actor+0x1e20, state)
        o.protect(skill+0x68, kind)
        o.write_i(o.obj+0xf8, frame)
        o.write_i(0x200f008, index)
        o.cpu.reg_write(UC_X86_REG_ESP, 0x200ef00)
        o.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        o.cpu.reg_write(UC_X86_REG_ESI, o.actor)
        o.cpu.emu_start(0x4e9e79, 0x4e9e93, count=10000)
        self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), 0x4e9e93)
        return o.read_i(o.actor+0x2f9c) & 255

    def test_native_cancel_entry(self):
        """核对公共接收分支的状态、技能类型、期限和旧帧重入保护。"""
        o, skill = self.cancel_fixture()
        for state, kind, frame, active in [(0,0,0,False),(8,1,0,False),(8,0,1,True),(8,0,0,True)]:
            self.assertEqual(self.receive_cancel(o, skill, 1, state, kind, frame), active)
            self.assertEqual(o.call(0x402180, [], receiver=o.actor+0x2f88), 600 if active else 0)
            # 重入时当前帧已换成零，仍应保留前一次主动技能触发时的第一号帧。
            self.assertEqual(o.read_i(o.actor+0x2f98), o.read_i(o.obj+0x60)+0x8c if active else 0)

    def test_native_swordman_cancel(self):
        """鬼剑士收尾时里鬼清除新旧取消标志，上挑保留，最后验证旧主体是否提交绘制。"""
        for index in (67, 46):
            for state, existing in ((0, False), (8, False), (8, True), (0, True)):
                with self.subTest(index=index, state=state, existing=existing):
                    o, skill = self.cancel_fixture()
                    if existing:
                        self.assertEqual(self.receive_cancel(o, skill, 46, 8, 0, 1), 1)
                        o.write_i(o.actor+0x2f90, 1)
                    pending = existing or state == 8
                    self.assertEqual(self.receive_cancel(o, skill, index, state, 0, 0), pending)
                    # 77DA84 接在公共接收返回之后。77DAE3 比较技能号，77DAE9 仅清 +2F9C。
                    o.cpu.reg_write(UC_X86_REG_EDI, index)
                    o.cpu.reg_write(UC_X86_REG_ESI, o.actor)
                    o.cpu.reg_write(UC_X86_REG_ESP, 0x200ef00)
                    o.write_i(0x200ef00+12, o.stop)  # EDI、ESI、EBP 之后的返回地址
                    o.cpu.emu_start(0x77da84, o.stop, count=40)
                    self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), o.stop)
                    visible = pending and index == 46
                    self.assertEqual(o.read_i(o.actor+0x2f9c) & 255, visible)
                    self.assertEqual(o.read_i(o.actor+0x2f90), 1 if existing else 0)
                    o.frame = o.read_i(o.actor+0x2f98)
                    saved = o.read_i(o.obj+0x60) + (0x8c if existing else 0)
                    self.assertEqual(o.frame, saved if pending else 0)
                    # 保留原计时比较、4E6B21 和 4DCF60，复用 AD5DA0 的提交记录。
                    o.result = None
                    o.write_i(0x20c7020, 2)
                    o.cpu.reg_write(UC_X86_REG_ESI, o.actor)
                    o.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
                    o.cpu.reg_write(UC_X86_REG_ESP, 0x200ef00)
                    o.cpu.emu_start(0x4e6af9, 0x4e6b8f, count=10000)
                    self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), 0x4e6b8f)
                    self.assertEqual(o.result is not None, visible)

    def test_evidence(self):
        """逐段核对来源文件、函数范围、虚表、路径和浮点常量。"""
        doc = json.loads((ROOT/'docs/resources/evidence/character-action-effects-exe.json').read_text())
        self.assertEqual(hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(), doc['sha256'])
        cpu = OriginalSkills().cpu
        for ranges in doc['ranges'].values():
            for row in ranges:
                at = int(row['start'], 16)
                code = cpu.mem_read(at, int(row['end_exclusive'], 16)-at)
                self.assertEqual(hashlib.sha256(code).hexdigest(), row['sha256'], row['start'])
        for offset, value in doc['vtable_df1844'].items():
            self.assertEqual(struct.unpack('<I', cpu.mem_read(0xdf1844+int(offset, 16), 4))[0], int(value, 16))
        for addr, value in doc['strings'].items():
            self.assertEqual(cpu.mem_read(int(addr, 16), len(value)*2), value.encode('utf-16le'))
        for addr, value in doc['floats'].items():
            self.assertEqual(struct.unpack('<f', cpu.mem_read(int(addr, 16), 4))[0], value)

    def test_cancel_and_armor(self):
        """逐帧对比实际选中主体的声明、生效类别、绘制门和原取消插值。"""
        pvf = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        native = OriginalEffects()
        ages = sorted(set(range(0, 1001, 16)) | {1,75,150,200,201,225,300,449,450,599,600})
        expected = {age: native.cancel(age) for age in ages if age < 600}
        for job in range(6):
            with self.subTest(job=job):
                r = Replay()
                tap(r,'KeyX')
                r.tick(112)
                r.checkpoint('old')
                tap(r,'KeyZ')
                previous = 0
                for age in ages:
                    r.tick(age-previous)
                    r.checkpoint(str(age))
                    previous = age
                states = play(job, r)
                self.assertEqual(states['old']['state'], 8)
                self.assertIsNone(states['old']['cancel_frame'])
                path = states['0']['motion']
                frames = parse(pvf.read(path))['frames']
                kinds = [next((p['value']['value'] for p in reversed(f['parameters'])
                               if p['code']==13), None) for f in frames]
                native.load_frames(kinds)
                seen = set()
                for age in ages:
                    state = states[str(age)]
                    if age < 600:
                        self.assertEqual(state['cancel_frame'], dict(expected[age], frame=states['old']['frame']))
                    else:
                        self.assertIsNone(state['cancel_frame'])
                    if state['motion'] != path:
                        self.assertFalse(state['super_armor'])
                        self.assertIsNone(state['armor_frame'])
                        continue
                    index = state['frame']
                    seen.add(index)
                    override = job == 0 and index <= 1
                    raw, visible = native.armor(index, override)
                    self.assertEqual(state['frame_damage_type'], raw)
                    self.assertEqual(state['super_armor'], raw == 1 or override)
                    armor = state['armor_frame']
                    self.assertEqual(armor is not None, visible)
                    if armor:
                        green = native.call(0x4a2510, [-100, 200, state['now_ms'], 250])
                        self.assertEqual(armor['color'], [255, max(0, green), 0])
                        self.assertIsNone(armor['hit_offset'])
                        if age == 0:
                            self.assertEqual(armor['scale_delta'], 0.5 if raw==1 else 0.)
                        if age >= 200:
                            self.assertEqual(armor['scale_delta'], 0.)
                self.assertEqual(seen, set(range(len(frames))))

    def test_trigger(self):
        """直接施放、只按普通攻击均不触发，普通攻击接后跳也复用取消帧，音频不新增取消请求。"""
        direct = Replay()
        direct.tick(112)
        tap(direct, 'KeyZ')
        direct.checkpoint('direct')
        self.assertIsNone(play(0,direct)['direct']['cancel_frame'])
        back = Replay()
        tap(back,'KeyX')
        back.tick(112)
        back.key('ArrowDown')
        tap(back,'KeyC')
        back.checkpoint('back')
        result = play(0,back)['back']
        self.assertEqual(result['jump_mode'], 1)
        self.assertIsNotNone(result['cancel_frame'])
        self.assertNotIn('CANCEL_EFFECT', [c['tag'] for c in commands(0, back)])

    def test_render_and_crowd(self):
        """用实际绘制器对比像素和命中，再测 64 个独立角色的峰值、回收及各阶段分位数。"""
        target = ROOT/'artifacts/action-effects'
        target.mkdir(parents=True, exist_ok=True)
        cmd = ['cargo','test','--offline','-p','dnf-client','--lib']
        with tempfile.TemporaryDirectory() as folder:
            screenshot = Path(folder)/'armor-hit.png'
            subprocess.run([*cmd,'--','action_effects_test::','armor_outline_pixels','--test-threads=1'],
                           cwd=ROOT, env=dict(os.environ,DNF_ARMOR_SCREENSHOT=str(screenshot)),
                           check=True, timeout=300)
            (target/screenshot.name).write_bytes(screenshot.read_bytes())
            path = Path(folder)/'report.json'
            subprocess.run([*cmd,'action_effects_test::armor_crowd','--','--ignored','--nocapture'],
                           cwd=ROOT, env=dict(os.environ,DNF_ARMOR_REPORT=str(path)), check=True, timeout=300)
            report = json.loads(path.read_bytes())
        self.assertEqual(report['actors'], 64)
        self.assertEqual(report['peak_particles'], 64*6)
        self.assertEqual(report['hit_packets'], 64*120)
        self.assertEqual(len(report['bursts']), 3)
        (target/'perf.json').write_text(json.dumps(report, indent=2), encoding='utf-8')


if __name__ == '__main__':
    unittest.main()
