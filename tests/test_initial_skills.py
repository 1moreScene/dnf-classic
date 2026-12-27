"""六职业初始快捷栏中新增的六个施放入口，使用原 PVF 与实际离屏客户端。"""
from viewport import SIZE
import json
from pathlib import Path
import shutil
import struct
import tempfile
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_regeneration_exe import OriginalRegenerationClock
from reference_movement_control_exe import OriginalMovementControl, DIRECTIONS
from test_character_movement_control import source
import unittest

import test_characters as characters
from test_skill_quickslot import bar, drag, gate_events, key
from reference_npk import decode_pixels, filename_key, parse_img, read_index, sha256
from reference_pvf import Archive
from test_combat_audio import tags
from test_job_actions import Replay, ROOT, play, tap
from test_ui_runtime import png
from version_manifest import load_sources


# job、技能号、原键位、请求后实际状态、职业 SKL、攻击取样时间、原语音。
CASES = [
    (0, 5, 'KeyA', 20, 'swordman/hardattack', 224, 'R_SM_GUE'),
    (1, 46, 'KeyS', 48, 'fighter/singlekick', 112, 'FT_HAMMER_KICK'),
    (2, 47, 'KeyS', 8, 'gunner/liftshot', 304, 'R_GN_RISING_SHOT'),
    (5, 47, 'KeyS', 8, 'atgunner/liftshot', 224, 'FG_RISINGSHOT'),
]


def attack_data(archive, job, path):
    """从各自的地下城等级一记录读取，独立按原指令的列顺序换算。"""
    text = archive.read('skill/'+path+'.skl').decode('cp949', 'replace')
    fields = text.split('[dungeon]', 1)[1].split('[level info]', 1)[1].split()
    row = list(map(int, fields[1:1+int(fields[0])]))
    if job == 0:
        percent, fixed = row
        atk = archive.read('character/swordman/attackinfo/hardattack.atk')
        push = int(atk.split(b'[push aside]')[1].split()[0])
        lift = int(atk.split(b'[lift up]')[1].split()[0])
    elif job == 1:
        push, lift, percent, fixed = row
    else:
        lift, push, percent, fixed = row
    return dict(bonus=percent-100, fixed=fixed*100//percent, push=push, lift=lift)


def original_kick(archive, direction):
    """执行 6F2673..6F26DA 的原轴、倍率、朝向调用。外部提供 SKL 列、初始 CHR 属性与输入。"""
    text = archive.read('skill/fighter/singlekick.skl').decode('cp949', 'replace')
    values = text.split('[dungeon]', 1)[1].split('[static data]', 1)[1].split()
    start = 0 if direction == 'Stopped' else 2
    speed, acceleration = map(int, values[start:start+2])
    chr_data = archive.read('character/fighter/fighter.chr')
    case = source()
    case['movement']['directions'][0] = direction
    case['input_directions'][0] = direction
    case['movement']['movement_rate'] = int(chr_data.split(b'[move speed]')[1].split()[0])
    # 4DABF0 的 29000 为格斗家空栏装备。按 EQU 千分单位换算后传入原动作。
    default = archive.read('equipment/character/fighter/weapon/knuckle/glove_default.equ')
    bonus = int(default.split(b'[attack speed]')[1].split()[0])
    case['rates']['2'] = int(chr_data.split(b'[attack speed]')[1].split()[0]) * (1000+bonus) // 1000
    p = OriginalMovementControl()
    p.configure_movement(case)
    p.write_i(p.actor_table+0x4bc, 0x4c8f20)
    p.write_i(p.actor_table+0xcc, p.code+0xa100)
    facing = 'Right' if direction == 'Stopped' else direction
    p.cpu.mem_write(p.code+0xa100, bytes([0xb8])+struct.pack('<I', DIRECTIONS.index(facing))+bytes([0xc3]))
    p.cpu.reg_write(UC_X86_REG_ESI, p.actor)
    p.cpu.reg_write(UC_X86_REG_EBX, speed)
    p.cpu.reg_write(UC_X86_REG_EBP, 0x200ee00)
    p.cpu.reg_write(UC_X86_REG_ESP, 0x200e800)
    p.write_i(0x200ee00-0x18, acceleration)
    p.cpu.emu_start(0x6f2673, 0x6f26da, count=100000)
    assert p.cpu.reg_read(UC_X86_REG_EIP) == 0x6f26da
    return p.snapshot_control(case['physics'])['state']['axes'][0]['velocity']


class InitialSkills(unittest.TestCase):
    """快捷键、组合指令和输入冲突均经过正式技能管理器。"""

    def test_hit_and_recovery(self):
        """逐项检查攻击副本、可见图层、命中、浮空、冷却拒绝和恢复后再次使用。"""
        archive = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        for job, skill, key, state, path, sample, _ in CASES:
            with self.subTest(job=job), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                gunner = job in (2, 5)
                picture = Path(folder)/'action.png'
                r.events.append(dict(type='place', target=True, position=[702 if gunner else 551, 234, 0]))
                r.tick(32)
                r.checkpoint('start')
                tap(r, key)
                r.checkpoint('press')
                r.tick(sample)
                r.checkpoint('attack', picture)
                r.tick(288)
                r.checkpoint('hit')
                r.tick(1280)
                r.checkpoint('end')
                tap(r, key)
                r.checkpoint('retry')
                r.tick(4800)
                r.checkpoint('ready')
                tap(r, key)
                r.checkpoint('again')
                s = play(job, r, True)
                self.assertEqual(s['press']['state'], state)
                self.assertEqual(set(s['press']['cooldowns']), {str(skill)})
                self.assertLess(s['press']['mp'], s['start']['mp'])
                self.assertEqual(png(picture)[:2], SIZE)
                attack = s['attack']
                if gunner:
                    self.assertEqual(s['press']['frame'], 2)
                    bullet, = attack['objects']
                    self.assertEqual(bullet['index'], 22004)
                    self.assertEqual(bullet['attached'], ['character/gunner/effect/animation/bullet/liftshot.ani'])
                    self.assertTrue(any(f['path'].endswith('/liftshotup.ani') for f in attack['following']))
                    data = bullet['attack_data']
                else:
                    self.assertTrue(attack['motion'].endswith('/'+path.split('/')[1]+'.ani'))
                    layers = [e for e in attack['effects'] if e['attached']]
                    self.assertEqual(len(layers), 2 if job == 0 else 1)
                    self.assertTrue(all(e['speed'] == attack['speed'] for e in layers))
                    data = attack['attack_data']
                self.assertEqual(data, attack_data(archive, job, path))
                self.assertGreater(s['hit']['target']['position'][2], 0)
                target = s['end']['target']
                self.assertEqual(len(target['hits']), 1)
                self.assertLess(target['hp']['value'], target['maximum_hp'])
                self.assertEqual(s['end']['state'], 0)
                self.assertFalse(s['end']['objects'])
                self.assertFalse(any(e['attached'] for e in s['end']['effects']))
                self.assertEqual(s['retry']['mp'], s['press']['mp'])
                self.assertEqual(s['retry']['cooldowns'], s['press']['cooldowns'])
                self.assertEqual(s['ready']['cooldowns'], {})
                self.assertLess(s['again']['mp'], s['retry']['mp'])
                self.assertEqual(s['again']['state'], state)

    def test_commands(self):
        """多键指令优先于单独的 Z，不会再消耗上挑、上勾拳、膝撞或后撩踢。"""
        for job, skill, _, state, _, _, sound in CASES:
            with self.subTest(job=job):
                r = Replay()
                direction = 'ArrowUp' if job in (0, 1) else 'ArrowRight'
                r.key(direction)
                r.tick(32)
                tap(r, 'KeyZ')
                r.key(direction, False)
                r.checkpoint('used')
                r.tick(1600)
                used = play(job, r)['used']
                self.assertEqual(used['state'], state)
                self.assertEqual(set(used['cooldowns']), {str(skill)})
                self.assertFalse(used['z_cooling'])
                self.assertEqual(tags(job, r).count(sound), 1)

    def test_kick_motion(self):
        """比较无输入和按前的起步速度。转身后方向相反，大小仍按同一张静态表计算。"""
        archive = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        actual = []
        for direction in (None, 'ArrowRight', 'ArrowLeft'):
            r = Replay()
            if direction:
                r.key(direction)
            r.tick(48)
            tap(r, 'KeyS')
            r.checkpoint('kick')
            state = play(1, r)['kick']
            self.assertEqual(state['state'], 48)
            expected = original_kick(archive, direction[5:] if direction else 'Stopped')
            self.assertEqual(state['velocity'][0], expected)
            actual.append(expected)
        self.assertGreater(actual[0], 0)
        self.assertGreater(actual[1], actual[0])
        self.assertAlmostEqual(actual[2], -actual[1])

    def test_shooting_stages(self):
        """技能拔枪和实际下射均关闭强制，收招后下一颗普通弹不继承技能。"""
        for job, _, key, _, _, sample, _ in CASES[2:]:
            with self.subTest(job=job):
                r = Replay()
                r.tick(32)
                r.key('ArrowDown')
                tap(r, key)
                r.tick(32)
                tap(r, 'KeyD')
                r.tick(sample-32)
                tap(r, 'KeyZ')
                r.checkpoint('fire')
                r.key('ArrowDown', False)
                r.tick(1000)
                tap(r, 'KeyX')
                r.tick(304 if job == 2 else 272)
                r.checkpoint('normal')
                s = play(job, r)
                self.assertEqual(set(s['fire']['cooldowns']), {'47'})
                self.assertEqual(s['fire']['objects'][0]['index'], 22005)
                self.assertTrue(any(f['path'].endswith('/liftshotdown.ani') for f in s['fire']['following']))
                normal, = s['normal']['objects']
                self.assertEqual(normal['index'], 22004)
                self.assertFalse(normal['attached'])
                self.assertNotEqual(normal['damage_bonus'], s['fire']['objects'][0]['damage_bonus'])

    def test_casting_gauge_original(self):
        """执行原准备时长换算、登记与绘制分支，在创建动画或绘制底图前停止。"""
        m = OriginalRegenerationClock()
        m.write_i(m.actor, 0xdf304c)
        timer = m.actor + 0x50
        for offset in (8, 0x10, 0x18, 0x20, 0x28):
            m.protect(timer + offset, int(offset == 0x10))
        m.write_i(m.clock_data, 0)
        m.call(0xbc3bf0, [0, 0], receiver=timer)
        bp = 0x200e000
        for time, speed, expected in [(0, 1000, 0), (1, 1250, 0), (420, 1000, 420), (500, 1250, 400)]:
            with self.subTest(time=time, speed=speed):
                m.write_i(m.clock_data, 100)
                m.protect(m.actor + 0x1ed4, speed)
                m.protect(m.actor + 0x2d04, time)
                m.write_i(bp - 0x1c, 4)
                m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
                m.cpu.reg_write(UC_X86_REG_EDI, m.actor + 0x2d04)
                m.cpu.reg_write(UC_X86_REG_EBP, bp)
                m.cpu.reg_write(UC_X86_REG_ESP, bp - 0x400)
                m.cpu.emu_start(0x4e8c51, 0x4e8c96, count=100000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4e8c96)
                self.assertEqual(m.read_i(m.actor + 0x212c), expected)
                self.assertEqual(m.call(0x7a6b20, [], receiver=m.actor), 1)
                samples = [(0, 0), (expected - 1, 49)] if expected else []
                for elapsed, width in samples + [(expected, 50)]:
                    m.write_i(m.clock_data, 100 + elapsed)
                    m.cpu.reg_write(UC_X86_REG_ECX, m.actor)
                    m.cpu.reg_write(UC_X86_REG_EBP, bp)
                    m.cpu.reg_write(UC_X86_REG_ESP, bp - 0x400)
                    stop = 0x4c2954 if width == 50 else 0x4c2a4a
                    m.cpu.emu_start(0x4c292a, stop, count=100000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), stop)
                    self.assertEqual(m.read_i(bp - 0x10), width)
                m.call(0x7a6b10, [], receiver=m.actor)
                self.assertEqual(m.call(0x7a6b20, [], receiver=m.actor), 0)

    def test_casting_gauge(self):
        """从原包取得蓝条与游标颜色，按 SKL 和 CHR 时间逐行核对左右朝向的实际截图。"""
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        skill = archive.read('skill/mage/magicmissile.skl')
        character = archive.read('character/mage/mage.chr')
        duration = int(skill.split(b'[casting time]')[1].split()[0]) * 1000 // int(
            character.split(b'[cast speed]')[1].split()[0])
        pack = load_sources()['client']/'ImagePacks2/sprite_common_etc.NPK'
        with pack.open('rb') as stream:
            entries = read_index(stream, pack.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
            entry, = [e for e in entries if e['path'].lower() == 'sprite/common/etc/castinggage.img']
            stream.seek(entry['offset'])
            body = stream.read(entry['bytes'])
        image = parse_img(body)

        def rgb(index):
            """独立展开原 A1R5G5B5 的不透明像素。"""
            self.assertEqual(image['frames'][index]['color'], 14)
            pixels = decode_pixels(body, image, index)[1]
            return bytes(v * 8 + (v >> 2) for p, in struct.iter_unpack('<H', pixels)
                         for v in ((p >> 10) & 31, (p >> 5) & 31, p & 31))

        base, fill, tip = rgb(0), rgb(1), rgb(3)
        stride = image['frames'][0]['width'] * 3
        width = image['frames'][1]['width']
        for right in (True, False):
            with self.subTest(right=right), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                r.events.append(dict(type='place', position=[474, 234, 0], facing_right=right))
                r.tick(32)
                tap(r, 'KeyA')
                previous = 0
                times = (0, duration//2, duration-1, duration)
                for ms in times:
                    r.tick(ms - previous)
                    r.checkpoint(str(ms), Path(folder)/f'{ms}.png')
                    previous = ms
                states = play(3, r)
                origin = None
                for ms in times:
                    _, _, rows = png(Path(folder)/f'{ms}.png')
                    markers = [(x, y) for y, row in enumerate(rows[:-3])
                               if (x := row.find(tip[:3])) >= 0 and x % 3 == 0
                               and b''.join(line[x:x+3] for line in rows[y:y+4]) == tip]
                    if ms == duration:
                        self.assertEqual(markers, [])
                        effect, = states[str(ms)]['following']
                        self.assertEqual(effect['path'], 'common/etc/animation/endofcasting.ani')
                        continue
                    self.assertEqual(len(markers), 1)
                    extent = width * ms // duration
                    x, y = markers[0]
                    if origin is None:
                        origin = x, y
                    self.assertEqual((x, y), (origin[0] + 3*extent, origin[1]))
                    for line in range(2):
                        start = line * width * 3
                        # 裁剪右侧须保留第 0 帧的底色，不能让整条填充藏在移动游标后面。
                        interior = (line+1)*stride + 3
                        expected = (fill[start:start+3*extent] + tip[line*3:line*3+3]
                                    + base[interior+3*(extent+1):interior+3*width])
                        self.assertEqual(rows[y+line][origin[0]:origin[0]+3*width], expected)

    def test_magic_missile(self):
        """施法时重按、出手时刻、独立飞行、一次命中与回收。"""
        r = Replay()
        r.events.append(dict(type='place', target=True, position=[650, 234, 0]))
        r.tick(32)
        r.checkpoint('start')
        tap(r, 'KeyA')
        r.checkpoint('prepare')
        r.tick(400)
        tap(r, 'KeyA')
        r.checkpoint('retry')
        r.tick(32)
        r.checkpoint('fire')
        r.tick(272)
        with tempfile.TemporaryDirectory() as folder:
            image = Path(folder)/'flight.png'
            r.checkpoint('hit', image)
            r.tick(416)
            r.checkpoint('last')
            r.tick(16)
            r.checkpoint('expired')
            tap(r, 'KeyA')
            r.checkpoint('again')
            s = play(3, r, True)
            self.assertEqual(png(image)[:2], SIZE)
        self.assertEqual(s['prepare']['state'], 10)
        self.assertTrue(s['prepare']['motion'].endswith('/onehandthrow1.ani'))
        self.assertEqual(set(s['prepare']['cooldowns']), {'11'})
        self.assertLess(s['prepare']['mp'], s['start']['mp'])
        self.assertEqual(s['retry']['mp'], s['prepare']['mp'])
        self.assertFalse(s['retry']['objects'])
        self.assertTrue(s['fire']['motion'].endswith('/onehandthrow2.ani'))
        missile, = s['fire']['objects']
        self.assertEqual(missile['index'], 23007)
        self.assertEqual(missile['position'], [518, 234, 60])
        self.assertEqual(missile['velocity'], [400, 0, 0])
        self.assertEqual(missile['attack_data'], dict(bonus=-28, fixed=90, push=100, lift=50))
        self.assertEqual(s['hit']['objects'][0]['tail'], 7)
        self.assertEqual(len(s['expired']['target']['hits']), 1)
        self.assertLess(s['hit']['target']['hp']['value'], s['start']['target']['hp']['value'])
        self.assertEqual(s['last']['state'], 0)
        self.assertEqual(len(s['last']['objects']), 1)
        self.assertFalse(s['expired']['objects'])
        self.assertEqual(s['again']['state'], 10)

    def test_missile_directions(self):
        """双向斜射在出手首帧即采用世界纵深比例，下一帧不重复缩放。"""
        import math
        for right, keys, angle in [(True, ('ArrowUp',), -50), (True, ('ArrowRight','ArrowDown'), 30),
                                   (False, ('ArrowLeft','ArrowDown'), 30)]:
            with self.subTest(keys=keys):
                r = Replay()
                r.events.append(dict(type='place', position=[474,234,0], facing_right=right))
                r.tick(32)
                tap(r, 'KeyA')
                r.tick(320)
                for key_name in keys:
                    r.key(key_name)
                r.tick(99)
                r.checkpoint('before')
                r.tick(1)
                r.checkpoint('release')
                r.tick(92)
                r.checkpoint('fly')
                states = play(3, r)
                self.assertFalse(states['before']['objects'])
                first, = states['release']['objects']
                obj, = states['fly']['objects']
                self.assertEqual(first['velocity'], obj['velocity'])
                vx = (400 if right else -400)*math.cos(math.radians(angle))
                vy = 116*math.sin(math.radians(angle))
                self.assertAlmostEqual(obj['velocity'][0], vx, places=3)
                self.assertAlmostEqual(obj['velocity'][1], vy, places=3)
                self.assertEqual(obj['position'], [x+int(v*0.092) for x,v in zip(first['position'], (vx,vy,0))])

    def test_seal_during_command_cooldown(self):
        """945CDB 在本次冷却生效后清除优惠，立即封印也不能把优惠带给下次快捷键。"""
        r = Replay()
        r.events.append(dict(type='place', target=True, position=[800,234,0]))
        r.tick(32)
        r.checkpoint('start')
        tap(r, 'KeyS')
        r.checkpoint('shortcut')
        r.tick(5500)
        for k in ('ArrowRight','ArrowDown'):
            tap(r,k)
            r.tick(32)
        r.checkpoint('before')
        tap(r,'KeyZ')
        r.checkpoint('command')
        r.events.extend([dict(type='pointer', x=420, y=451), dict(type='right_mouse', down=True),
                         dict(type='right_mouse', down=False), dict(type='pointer_leave')])
        r.tick(5500)
        r.checkpoint('ready')
        tap(r,'KeyS')
        r.checkpoint('sealed')
        s = play(4, r, True)
        cost = s['start']['mp'] - s['shortcut']['mp']
        self.assertGreater(cost, s['before']['mp'] - s['command']['mp'])
        self.assertEqual(s['ready']['mp'] - s['sealed']['mp'], cost)
        self.assertTrue(s['sealed']['skill_slots'][1]['icon']['command_blocked'])
        durations = [s[k]['cooldowns']['8'] - s[k]['now_ms'] for k in ('shortcut','command','sealed')]
        self.assertLess(durations[1], durations[0])
        self.assertEqual(durations[2], durations[0])

    def test_smasher(self):
        """按真实帧检查抓取、带动、抛出、被抛物体和倒地恢复。"""
        for time, bonus in [(544, 65), (656, 98), (768, 65)]:
            with self.subTest(time=time), tempfile.TemporaryDirectory() as folder:
                r = Replay()
                r.events.append(dict(type='place', target=True, position=[530,234,0]))
                r.tick(32)
                r.checkpoint('start')
                tap(r, 'KeyS')
                r.checkpoint('catch')
                r.tick(160)
                r.checkpoint('behind')
                r.tick(384)
                image = Path(folder)/'dash.png'
                r.checkpoint('dash', image)
                r.tick(time-544)
                if time < 768:
                    tap(r, 'KeyX')
                r.checkpoint('throw')
                r.tick(2400)
                r.checkpoint('end')
                s = play(4, r, True)
                self.assertEqual(png(image)[:2], SIZE)
                self.assertEqual(s['catch']['state'], 25)
                self.assertEqual(s['catch']['target']['state'], 9)
                self.assertEqual(set(s['catch']['cooldowns']), {'8'})
                self.assertEqual(s['start']['mp']-s['throw']['mp'], 12)
                self.assertGreater(s['catch']['target']['position'][0], s['catch']['position'][0])
                self.assertLess(s['behind']['target']['position'][0], s['behind']['position'][0])
                self.assertEqual(s['dash']['target']['hp'], s['start']['target']['hp'])
                self.assertEqual(s['dash']['attack_data']['bonus'], -34)
                self.assertGreater(s['dash']['position'][0], s['start']['position'][0])
                self.assertEqual(s['throw']['attack_data']['bonus'], bonus)
                self.assertEqual(s['throw']['frame'], 1)
                self.assertEqual(s['throw']['target']['state'], 4)
                body, = s['throw']['objects']
                self.assertEqual(body['index'], 24031)
                self.assertEqual(body['hits'], [2])
                self.assertEqual(body['damage_bonus'], -17)
                self.assertEqual(len(s['throw']['world_effects']), 2 if bonus==98 else 1)
                self.assertEqual(len(s['end']['target']['hits']), 2)
                self.assertLess(s['end']['target']['hp']['value'], s['start']['target']['hp']['value'])
                self.assertEqual(s['end']['target']['state'], 0)
                self.assertEqual(s['end']['state'], 0)
                self.assertFalse(s['end']['objects'])
                self.assertFalse(any(e['attached'] for e in s['end']['effects']))

    def test_smasher_wall(self):
        """右墙前抓取。跟随阶段允许越过墙边，抛出时按角色足迹校正。"""
        r = Replay()
        for target, x in [(False, 760), (True, 816)]:
            r.events.append(dict(type='place', target=target, position=[x, 234, 0]))
        r.tick(32)
        tap(r, 'KeyS')
        r.tick(672)
        r.checkpoint('dash')
        r.tick(96)
        r.checkpoint('throw')
        s = play(4, r, True)
        wall = s['throw']['position'][0]
        self.assertEqual(s['dash']['target']['state'], 9)
        self.assertGreater(s['dash']['target']['position'][0], wall)
        self.assertEqual(s['throw']['target']['state'], 4)
        self.assertLessEqual(s['throw']['target']['position'][0], wall)
        self.assertGreater(s['throw']['target']['position'][0], 816)
        self.assertEqual(s['throw']['target']['position'][1], s['dash']['target']['position'][1])

    def test_smasher_miss_and_command(self):
        """指令空抓不冲刺、不生成碰撞对象，冷却期按快捷键无效。"""
        r = Replay()
        r.tick(32)
        for k in ('ArrowRight','ArrowDown','KeyZ'):
            tap(r,k)
            r.tick(32)
        r.checkpoint('try')
        r.tick(400)
        tap(r,'KeyS')
        r.checkpoint('miss')
        s = play(4,r)
        self.assertTrue(s['try']['motion'].endswith('/smashertrygrab.ani'))
        self.assertEqual(set(s['try']['cooldowns']), {'8'})
        self.assertEqual(s['miss']['state'], 0)
        self.assertFalse(s['miss']['objects'])
        self.assertEqual(s['try']['mp'], s['miss']['mp'])

    def test_resources(self):
        """用独立目录读取器核对重打包的每个原始 IMG。"""
        source = load_sources()['client']
        dest = ROOT/'dnf-client'
        for name in ('initial-skill-resources.json','throw-resources.json'):
            self.check_packages(source, dest, json.loads((dest/name).read_bytes()))

    def test_refresh_skill_manifests(self):
        """在临时目录复核默认拒绝、两份技能清单刷新与素材正文保护。"""
        from job_resources import skill_resources
        source = load_sources()['client']
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            shutil.copyfile(ROOT/'dnf-client/Script.pvf', output/'Script.pvf')
            names = ['throw-resources.json', 'initial-skill-resources.json']
            for name in names:
                (output/name).write_bytes(b'{}')
            with self.assertRaisesRegex(ValueError, 'throw-resources.json'):
                skill_resources(source, output)
            skill_resources(source, output, refresh_manifest=True)
            for name in names:
                report = json.loads((output/name).read_bytes())
                self.assertTrue(report['packages'])
                self.check_packages(source, output, report)
            path = output/report['packages'][0]['output']
            path.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'existing output differs'):
                skill_resources(source, output, refresh_manifest=True)
            self.assertEqual(path.read_bytes(), b'changed')

    def check_packages(self, source, dest, manifest):
        """逐项独立比对原包和派生包。"""
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        self.assertEqual(sha256(ROOT/'raw-exe/DNF.exe'), manifest['exe_sha256'])
        for package in manifest['packages']:
            original, repacked = source/package['source'], dest/package['output']
            self.assertEqual(sha256(original), package['source_sha256'])
            self.assertEqual(sha256(repacked), package['sha256'])
            with original.open('rb') as before, repacked.open('rb') as after:
                index = {e['path']: e for e in read_index(before, original.stat().st_size, key)}
                entries = read_index(after, repacked.stat().st_size, key)
                self.assertEqual(len(entries), len(package['entries']))
                for e in entries:
                    src = index[e['path']]
                    before.seek(src['offset'])
                    after.seek(e['offset'])
                    self.assertEqual(before.read(src['bytes']), after.read(e['bytes']))


class DungeonShortcut(unittest.TestCase):
    """正式角色换位后，进图使用服务端返回的槽位。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_move_hard_attack(self):
        """将鬼斩由 A 移至 Q，原快捷键不再扣蓝，Q 走地下城正式状态接收。"""
        peer = self.peer()
        peer.roster()
        peer.create('鬼斩换位')
        peer.close()
        events = gate_events()
        events[3:3] = drag((390, 451), (390, 415))
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                   dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                   dict(type='tick', milliseconds=32), dict(type='checkpoint', name='start'),
                   key('KeyA', True), key('KeyA', False), dict(type='checkpoint', name='old'),
                   key('KeyQ', True), key('KeyQ', False), dict(type='tick', milliseconds=208),
                   dict(type='checkpoint', name='new')]
        result, _ = self.ui(events)
        samples = result['checkpoints']
        self.assertEqual(bar(samples['new']), {1: 46, 2: 169, 216: 5})
        dungeon = {k: v['dungeon'] for k, v in samples.items() if k != 'gate'}
        self.assertEqual(dungeon['start']['mp'], dungeon['old']['mp'])
        self.assertLess(dungeon['new']['mp'], dungeon['old']['mp'])
        self.assertFalse(dungeon['new']['z_cooling'])
        self.assertTrue(dungeon['new']['motion'].endswith('/hardattack.ani'))


if __name__ == '__main__':
    unittest.main()
