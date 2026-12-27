"""从本地 Citris-60 的 6F1DD2、6E41C0、6F3872 等原指令读取散打连击参数。"""
import hashlib
import json
import math
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESP)

from test_fighter_common import Archive, FighterOracle, ROOT
from test_fighter_striker import equalized, load_sources, parse, read


def table(body, tag):
    """保留 SKL 的作用域，决斗场只继承未覆盖的地下城列。"""
    match = re.search(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', body, re.S)
    return list(map(int, match[1].split())) if match else None


def weapons(original, pvf):
    """从原 EQU 的两份 LAY 分开读取攻击及额外动作，保存每帧武器最远攻击点。"""
    equipment = dict(re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', read(original, 'equipment/equipment.lst')))
    samples = {}
    for number in (29000, 29018, 29320, 29640, 29938, 30212):
        path = 'equipment/' + equipment[str(number)]
        assert original.read(path) == pvf.read(path)
        layers = re.findall(r'\[layer variation\]\n\d+\n\x60([^\x60]+)\x60\n<include> \x60([^\x60]+)\x60',
                            read(original, path))
        assert len(layers) == 2
        samples[number] = {}
        for folder, lay in layers:
            assert original.read(lay) == pvf.read(lay)
            for group, indices in [('attack', (3,)), ('etc', (3, *range(56, 62)))]:
                motions = read(original, lay).split('[' + group + ' motion]')[1].split('[/')[0]
                names = re.findall(r'\x60%s/([^/\x60]+\.ani)\x60', motions, re.I)
                for index in indices:
                    name = names[index].lower()
                    extra = path.rsplit('/', 1)[0] + '/' + folder + '/' + name
                    data = original.read(extra)
                    assert data == pvf.read(extra)
                    body = 'character/fighter/animation/' + name
                    assert original.read(body) == pvf.read(body)
                    owner = struct.unpack_from('<H', original.read(body))[0]
                    frames = parse(data)['frames']
                    # AD8030 在主体帧 3 没有对应武器攻击框，活动衣装的视觉缓存单独核对。
                    if (group, index) == ('etc', 58):
                        assert (owner, len(frames)) == (4, 3)
                    else:
                        assert owner == len(frames)
                    reach = samples[number].setdefault(group + str(index), [0] * len(frames))
                    for n, frame in enumerate(frames):
                        for box in frame['boxes']:
                            if box['tag'] == '[ATTACK BOX]':
                                x, _, _, width, _, _ = box['value']['value']
                                reach[n] = max(reach[n], x + width)
    return samples


class ComboOracle(FighterOracle):
    """沿用公共外部资源、角色虚表和安全字段桩，执行参数选择及计算本身。"""

    def rotation(self):
        """调用 4BA080 写三帧和当前缓存，执行 54A6C0 全部递归，停在投影前。"""
        m, ani = self.m, self.animation
        begin = ani + 0x400
        m.write(ani + 0x60, begin, begin + 3 * 0x8C)
        m.write(ani + 0xF8, 1)
        entries = []

        def capture(cpu, address, size, user):
            """读取递归参数，跳过显卡资源访问并执行正常退栈。"""
            fp = cpu.reg_read(UC_X86_REG_EBP)
            angle = struct.unpack('<f', cpu.mem_read(fp + 0x1C, 4))[0]
            entries.append([angle, m.read(fp + 0x2C)])
            cpu.reg_write(UC_X86_REG_EIP, 0x54AAAD)

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x54A780, end=0x54A780)
        results = {}
        for flip in range(6):
            m.call(0x4BA080, ani, flip)
            assert [m.read(begin + i * 0x8C + 0x54) for i in range(3)] == [flip] * 3
            assert m.read(ani + 0xC0) == flip
            entries.clear()
            m.call(0x54A6C0, 0, 100, 100, 1, 0x3F800000, 0x3F800000,
                   0x3E800000, 0, 0, 0, m.read(ani + 0xC0))
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
            results[flip] = list(entries)
        return results

    def attack(self, number, values, static, level):
        """实际写入攻击倍率、升空力和次数；1A 与末拳仍执行 43F720。"""
        m, r = self.m, self.actor
        frame = m.stack + 0x400
        m.write(frame - 0x1C, self.skill, level, level)
        self.values, self.static = values, static
        if number == 68:
            self.run_block(0x6F1DD2, 0x6F1E19, edi=self.skill)
            assert self.calls[0] == ['1A4', [19]]
            self.run_block(0x6F1F3B, 0x6F1F84, edi=self.skill)
            return [m.read(r + 0x390C), self.percent(), m.read(r + 0x3910), m.read(r + 0x3914)]
        if number == 83:
            self.run_block(0x6F3872, 0x6F38E6, edi=self.skill)
            assert self.calls[0] == ['1A4', [29]]
            self.run_block(0x6F3524, 0x6F356E, edi=self.skill)
            rate = self.calls[0][1]
            assert rate[:4] == [2, 2, 1000, 1000] and rate[4] == rate[5]
            return [self.percent(), m.read(r + 0x32C), rate[4]]
        self.run_block(0x6F3083, 0x6F30FC, edi=self.skill, ebx=self.table)
        assert self.calls[0] == ['1A4', [26]]
        scale = struct.unpack('<f', m.cpu.mem_read(r + 0x3BC, 4))[0]
        result = [self.percent(), scale]
        for count in range(static[3] + 1):
            m.write(r + 0x3700, count)
            self.run_block(0x6F32D7, 0x6F3349)
            result.append(self.percent())
        return result

    def percent(self):
        """+244 是减去百分之百后的有符号值。"""
        return 100 + struct.unpack('<i', self.m.cpu.mem_read(self.actor + 0x244, 4))[0]

    def rate(self, n):
        """6E41C0 读取速率及连踢下限和上限，输出同一帧 1A 的两个参数。"""
        self.run_block(0x6E41C0, 0x6E4223, esi=self.skill, ebx=self.actor, eax=n)
        return [self.m.read(self.m.stack + 0x400 - 0x1C), self.m.cpu.reg_read(UC_X86_REG_EDI)]

    def trail(self, x, y, begin_empty, end_empty):
        """从 6E19FE 运行到格式化路径前，读取原脚本编号和 fpatan 写回的角度。"""
        m = self.m
        m.write(m.stack + 0x408, 400, 230, 0, begin_empty, x, y, 0, end_empty)
        m.cpu.reg_write(UC_X86_REG_ECX, self.actor)
        self.run_block(0x6E19FE, 0x6E1AD1)
        slot = m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 12)
        angle = struct.unpack('<f', m.cpu.mem_read(self.actor + 0x3940, 4))[0]
        return [slot, angle]


class StrikerCombo(unittest.TestCase):
    """不依赖运行中的游戏，独立验证资源列和 EXE 分支。"""

    def test_turn_layers(self):
        """逐一核对原 PVF 与项目 PVF 中的主体及全部时装层转身帧和时长。"""
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def frames(path):
            """只读取图像索引和延迟，不根据帧数推断穿戴层是否可见。"""
            self.assertEqual(original.read(path), pvf.read(path), path)
            return [(f['image_frame'], next(p['value']['value'] for p in f['parameters']
                                            if p['tag'] == '[DELAY]'))
                    for f in parse(original.read(path))['frames']]

        body = 'character/fighter/animation/randomkickend.ani'
        self.assertEqual(frames(body), [(147, 100), (17, 100), (29, 100), (29, 100)])
        layers = [p for p in original.by_path if p.startswith('equipment/character/fighter/avatar/')
                  and p.endswith('/randomkickend.ani')]
        self.assertEqual(len(layers), 53)
        for path in layers:
            self.assertEqual(frames(path), [(147, 100), (17, 100), (29, 200)], path)

    def test_original(self):
        """对两套 SKL 表逐等级运算，额外覆盖轨迹长度分档、左右方向及转身角度。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        q = ComboOracle()
        sha = hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest()
        self.assertEqual(sha, '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        report = dict(exe=sha, pvf=hashlib.sha256(pvf.data).hexdigest(), rows=[], rates=[], trails=[])
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        report['original'] = hashlib.sha256(original.data).hexdigest()
        report['weapons'] = weapons(original, pvf)
        self.assertEqual(report['weapons'][29000]['attack3'], [0, 120, 120, 0, 0, 0, 0])
        for number, motions in report['weapons'].items():
            for key, reach in motions.items():
                if number != 29000 or key != 'attack3':
                    self.assertEqual(reach, [0] * len(reach))
        report['rotations'] = q.rotation()
        for flip, passes in report['rotations'].items():
            expected = {4: [2], 5: [1, 2, 3]}.get(flip, [])
            self.assertEqual([v[1] for v in passes], [0] * len(expected) + [flip])
            for (angle, _), quarter in zip(passes, expected + [0]):
                self.assertAlmostEqual(angle, 0.25 + math.pi / 2 * quarter, places=6)
        paths = dict((int(n), 'skill/' + path.decode('ascii')) for n, path in
                     re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('skill/fighterskill.lst')))
        for number in (68, 82, 83):
            script = pvf.read(paths[number]).decode('cp949')
            static = None
            for scene in ('dungeon', 'pvp'):
                body = re.search(r'\[' + scene + r'\](.*?)\[/' + scene + r'\]', script, re.S)[1]
                static = table(body, 'static data') or static
                width, *cells = table(body, 'level info')
                self.assertEqual(len(cells) % width, 0)
                for i in range(0, len(cells), width):
                    values = cells[i:i + width]
                    out = q.attack(number, values, static, i // width + 1)
                    if number == 68:
                        self.assertEqual(out, values + static[:2])
                    elif number == 83:
                        self.assertEqual(out[:2], values[1:3])
                        self.assertAlmostEqual(struct.unpack('<f', struct.pack('<I', out[2]))[0],
                                               1 + values[3] * 0.01, places=6)
                    else:
                        self.assertEqual(out[:2], [values[0], static[10] / 1000])
                        self.assertEqual(out[2:], [int(values[1] + (values[2] - values[1]) * n / static[3])
                                                   for n in range(static[3] + 1)])
                    report['rows'].append([number, scene, i // width + 1, values, out])
                if number == 82:
                    for n in (0, 1, 1000, 3666, 6999, 7000, 9999):
                        rate = q.rate(n)
                        t = min(n / (static[0] * 1000), 1)
                        self.assertEqual(rate, [int(100 + (static[1] - 100) * t),
                                                int(static[2] + (static[3] - static[2]) * t)])
                        report['rates'].append([scene, n, rate])
        report['equalized'] = equalized(pvf, paths, {68: [1], 82: [0, 1, 2], 83: [1]})
        self.assertEqual(report['equalized'], {68: [66], 82: [41, 167, 250], 83: [123]})
        for dx in (29, 30, 109, 110, 189, 190, -30, -150):
            for start, end in ((0, 0), (0, 1), (1, 0)):
                slot, angle = q.trail(400 + dx, 230, start, end)
                screen = [dx + (20 if dx > 0 else -20) * 2, (end - start) * 30]
                self.assertEqual(slot, 1 + sum(math.hypot(*screen) >= n for n in (70, 150, 230)))
                self.assertAlmostEqual(angle, math.atan2(screen[1], screen[0]), places=6)
                report['trails'].append([dx, start, end, slot, angle])
        destination = ROOT / 'artifacts/striker/combo.json'
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(json.dumps(report, ensure_ascii=False, indent=2), 'utf8')


if __name__ == '__main__':
    unittest.main()
