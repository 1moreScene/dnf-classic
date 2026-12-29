"""按本地角色输入回放滑铲、跳射和地形接触，并用同版原指令校验速度和积分。"""
from viewport import INSET
from pathlib import Path
import re
import tempfile
import unittest
from reference_physics_exe import OriginalPhysics
from reference_pvf import Archive
from test_character_motion_player import source_clip
from test_job_actions import ROOT, Replay, play, tap
from test_ui_runtime import png
from test_character_movement_control import source
from reference_movement_control_exe import OriginalMovementControl, DIRECTIONS
from unicorn.x86_const import (UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP, UC_X86_REG_ESP,
                               UC_X86_REG_EIP, UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EBX)
import struct

def original_slide(speed, duration, rate, base, factor, direction, later):
    """按帧执行 70D215 的速度采样、71C6D9 的修正及 71C72F 的轴写入，外部提供资源、当前速度和朝向。"""
    p = OriginalMovementControl()
    c = source()
    c['movement']['directions'][0] = direction
    # 保持奔跑中的横向输入门开启，让原 +4B0 自行关闭。公共前冲入口已关闭纵轴。
    c['movement']['axes'][1]['accept_direction_input'] = False
    c['physics']['axes'][0]['velocity'] = speed
    p.configure_movement(c)
    cpu = p.cpu
    p.write_i(p.actor_table + 0x4bc, 0x4c8f20)
    p.write_i(p.actor_table + 0xcc, p.code + 0xa100)
    cpu.mem_write(p.code + 0xa100, b'\xb8' + struct.pack('<I', DIRECTIONS.index(direction)) + b'\xc3')
    cpu.reg_write(UC_X86_REG_ESI, p.actor)
    cpu.reg_write(UC_X86_REG_EAX, duration)
    cpu.reg_write(UC_X86_REG_EBP, 0x200ee00)
    cpu.reg_write(UC_X86_REG_ESP, 0x200e800)
    def execute(start, end):
        """要求每段到达指定出口，避免错把未执行完的内存当作预期值。"""
        cpu.emu_start(start, end, count=100000)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
    execute(0x70d215, 0x70d2ae)
    assert p.snapshot_control(c['physics'])['state']['axes'][0]['velocity'] == 0
    p.protect(0x10dd61c, struct.unpack('<I', struct.pack('<f', factor))[0])
    cpu.reg_write(UC_X86_REG_ECX, 0x10dd61c)
    cpu.reg_write(UC_X86_REG_EDI, rate)
    cpu.reg_write(UC_X86_REG_EBX, base)
    cpu.reg_write(UC_X86_REG_ESI, p.actor)
    cpu.reg_write(UC_X86_REG_EBP, 0x200ee00)
    cpu.reg_write(UC_X86_REG_ESP, 0x200e800)
    execute(0x71c6d9, 0x71c70f)
    execute(0x71c72f, 0x71c765)
    assert not p.cpu.mem_read(p.actor + 0x1eba, 1)[0]
    p.current_input = [later, 'Stopped']
    p.call(0x4dafb0, [], receiver=p.actor)
    return p.snapshot_control(c['physics'])['state']['axes'][0]


def slide(job, direction, mode):
    """起跑时预置斜向或直行，到达跑步第一帧后按攻击。两边都避开墙。"""
    r = Replay()
    key = 'Arrow' + direction
    reverse = 'Left' if direction == 'Right' else 'Right'
    r.events.append(dict(type='place', position=[410 if direction == 'Right' else 710, 234, 0]))
    if mode == 'diagonal':
        # 朝下斜跑避开房间北侧的障碍，单独核对无阻挡时的原积分。
        r.key('ArrowDown')
    r.key(key)
    r.tick(64)
    r.key(key, False)
    r.tick(48)
    r.key(key)
    r.tick(112)
    if mode == 'vertical':
        r.key('ArrowUp')
        r.key(key, False)
    r.checkpoint('run')
    tap(r, 'KeyX')
    if mode != 'vertical':
        r.key(key, False)
    r.tick(149)
    r.checkpoint('hold')
    r.tick(1)
    r.checkpoint('start')
    if mode == 'reverse':
        r.key('Arrow' + reverse)
    for frame in range(1, 46):
        r.tick(16)
        r.checkpoint(str(frame))
    r.tick(500)
    r.checkpoint('end')
    return play(job, r)


class GunnerMotion(unittest.TestCase):
    """只以初装和非决斗场为本组测试的输入范围。"""

    def test_slide(self):
        """两性、左右方向、斜向和松开水平键的每一帧沿用原轴写入和物理积分。"""
        a = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        jobs = dict(re.findall(r'(\d+)\s+`([^`]+)`', a.read('character/character.lst').decode('cp949', 'replace')))
        speeds = a.read('etc/etcparameter.etc').decode('cp949', 'replace').split('[gunner dash attack speed revision]')[1].split()
        physics = OriginalPhysics()
        for job in (2, 5):
            doc = a.read('character/'+jobs[str(job)].lower()).decode('cp949', 'replace')
            rate = int(doc.split('[initial value]')[1].split('[move speed]')[1].split()[0])
            path = doc.split('[dashattack motion]')[1].split('`')[1].lower()
            frames = source_clip(a.read('character/gunner/'+path))['frames']
            duration = sum(f['delay_ms'] for f in frames[:8])
            distances = {}
            for mode, direction in [('normal', 'Right'), ('diagonal', 'Right'), ('vertical', 'Right'), ('reverse', 'Left')]:
                with self.subTest(job=job, mode=mode):
                    s = slide(job, direction, mode)
                    run, hold, start = s['run'], s['hold'], s['start']
                    self.assertEqual([run['state'], hold['state'], start['state'], s['end']['state']], [11,12,12,0])
                    self.assertEqual((run['motion'],run['frame']), (hold['motion'],hold['frame']))
                    self.assertEqual(hold['velocity'][:2], [0,0])
                    self.assertEqual(run['position'][:2], start['position'][:2])
                    self.assertFalse(hold['world_effects'] or hold['following'] or hold['attack_boxes'])
                    self.assertTrue(start['motion'].endswith('/dashattack.ani'))
                    self.assertTrue(start['world_effects'][0]['path'].endswith('/dashattackdust1.ani'))
                    self.assertTrue(start['following'][0]['path'].endswith('/dashattackdust2.ani'))
                    self.assertEqual(start['world_effects'][0]['mirrored'], direction == 'Left')
                    self.assertEqual(s['25']['following'][-1]['frame'], 0)
                    self.assertFalse(s['end']['world_effects'] or s['end']['following'])
                    axis = original_slide(run['velocity'][0], duration, rate, int(speeds[int(job==5)]),
                                          float(speeds[2]), direction, 'Right' if mode == 'reverse' else 'Stopped')
                    self.assertEqual(start['velocity'][0], axis['velocity'])
                    axis['position'] = start['position'][0]
                    for frame in range(1,46):
                        axis = physics.advance(dict(axis=axis,elapsed_ms=16))['axis']
                        self.assertAlmostEqual(s[str(frame)]['position'][0], axis['position'], places=3)
                        self.assertEqual(s[str(frame)]['position'][1], start['position'][1])
                    distances[mode] = abs(axis['position'] - start['position'][0])
            if len(distances) == 4:
                self.assertLess(distances['vertical'], distances['diagonal'])
                self.assertLess(distances['diagonal'], distances['normal'])
                self.assertAlmostEqual(distances['normal'], distances['reverse'], places=3)

    def test_world_effect_pixels(self):
        """实际绘制并检查远离人物的区域，在碰撞帧有像素，独立 ANI 结束后消失。"""
        for floor, x, at in [(True, 390, 648), (False, 474, 460)]:
            with self.subTest(floor=floor), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                r.events.append(dict(type='place',position=[x,234,0],facing_right=floor))
                if floor:
                    r.key('ArrowDown')
                tap(r,'KeyX')
                r.tick(at)
                r.checkpoint('contact', Path(folder)/'contact.png')
                r.tick(320)
                r.checkpoint('after', Path(folder)/'after.png')
                states = play(2,r)
                self.assertEqual(len(states['contact']['world_effects']), 1)
                self.assertFalse(states['after']['world_effects'])
                for key in ('contact','after'):
                    width, _, rows = png(Path(folder)/(key+'.png'))
                    pixels = range(INSET + 500, width) if floor else range(0, INSET + 250)
                    background = rows[0][:3]
                    count = sum(row[i*3:i*3+3] != background for row in rows for i in pixels)
                    self.assertEqual(count > 0, key == 'contact')

    def test_impacts(self):
        """两性三种初装子弹在地面、左右墙、超时、命中目标时只进入对应的回调。"""
        for job in (2,5):
            # 固定时钟下，X=474 的右射会在碰墙前到期；保留该组，并从更接近右墙处验证碰撞。
            # 较晚的男枪跳射同样会先耗尽 PTL 寿命，不能把自然到期当成命中地面。
            cases = [('down',474,'floor'), ('jump',400,'floor'), ('left',474,'wall'),
                     ('right',614,'wall'), ('right_timeout',474,None), ('timeout',338,None), ('hit',474,None)]
            if job == 2:
                cases.append(('jump_timeout',400,None))
            for mode, x, effect in cases:
                with self.subTest(job=job, mode=mode):
                    r = Replay()
                    r.events.append(dict(type='place',position=[x,234,0],facing_right=mode!='left'))
                    if mode == 'down':
                        r.key('ArrowDown')
                    if mode in ('jump','jump_timeout'):
                        tap(r,'KeyC')
                        r.tick(112 if mode == 'jump' else 160)
                    target = mode in ('hit','right','right_timeout')
                    if target:
                        r.events.append(dict(type='place',target=True,position=[630 if mode=='hit' else 935,234,0]))
                    tap(r,'KeyX')
                    for step in range(68):
                        r.tick(16)
                        r.checkpoint(str(step))
                    states = play(job, r, target)
                    samples = [states[str(i)] for i in range(68)]
                    flying = [i for i,s in enumerate(samples) if s['objects']]
                    self.assertTrue(flying)
                    self.assertFalse(samples[-1]['objects'])
                    if target:
                        self.assertEqual(len(samples[-1]['target']['hits']), int(mode=='hit'))
                    visible = [(i,e) for i,s in enumerate(samples) for e in s['world_effects']]
                    if effect is None:
                        self.assertFalse(visible)
                        continue
                    self.assertTrue(visible, (job, mode, samples[flying[-1]]['objects']))
                    self.assertEqual(visible[0][0], flying[-1]+1)
                    self.assertEqual(len(visible), 15)
                    self.assertEqual({e['frame'] for _,e in visible}, {0,1,2,3})
                    self.assertEqual(len({tuple(e['position']) for _,e in visible}), 1)
                    for _,e in visible:
                        self.assertTrue(e['path'].endswith('/collision'+effect+'.ani'))
                        self.assertEqual(e['mirrored'], mode=='left')
                        self.assertEqual(e['position'][2] <= 0, effect=='floor')
