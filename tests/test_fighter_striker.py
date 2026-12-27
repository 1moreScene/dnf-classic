"""只读本机 Citris-60，用原指令、原技能表、资源摘要和正式回放核对散打、武神。"""
import hashlib
import json
import re
import struct
import sys
import unittest
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from test_fighter_strikes import StrikeOracle, ROOT, Archive
from test_pvp_balance import OriginalSkills, native

sys.path.insert(0, str(ROOT / 'tools'))
import counted_gauge_resources
from striker_skill_resources import collect, load_sources
from fighter_skill_resources import parse
sys.path.pop(0)

FOLDER = ROOT / 'dnf-client'
REPORT = ROOT / 'docs/pvf-script/evidence/striker.json'


def digest(path):
    """按二进制内容取摘要，不读取 Windows 的文件版本资源。"""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def lookup(file):
    """读取当前运行目录 GBK 中文表，按首个分隔符切开。"""
    return dict(line.split('>', 1) for line in (FOLDER / 'Strings' / file).read_text(
        'gbk', 'replace').splitlines() if '>' in line)


def read(archive, path):
    """脚本的注册表、标签及参数均用 ASCII 子集。"""
    return archive.read(path).decode('cp949', 'replace').replace('\r', '')


def numbers(script, tag):
    """保留原声明顺序和负号，缺失的段不补虚拟列。"""
    part = re.search(r'^\[' + tag + r'\]\s*([^\[]*)', script, re.M)
    return [int(v) for v in re.findall(r'-?\d+', part[1])] if part else []


def equalized(pvf, paths, selected):
    """复用普通频道的 562760 原指令环境，验证 60 级、技能一级的百分比。"""
    etc = read(pvf, 'etc/etcparameter.etc')
    data = list(map(float, etc.split('[PVP equalization]')[1].split('[/PVP equalization]')[0].split()))
    rows = [data[i:i + 13] for i in range(0, len(data), 13)]
    rate = float(etc.split('[PVP skill damage equalization rate]')[1].split()[0])
    x = OriginalSkills()
    result = {}
    for skill, cols in selected.items():
        script = read(pvf, paths[skill])
        duel = script.rsplit('[pvp]', 1)[1].split('[/pvp]')[0]
        width, *cells = numbers(duel, 'level info')
        req = int(script.split('[required level]')[1].split()[0])
        step = int(script.split('[required level range]')[1].split()[0])
        cap = numbers(script, 'growtype maximum level')[2]
        maximum = numbers(script, 'maximum level')[0]
        result[skill] = [native(x, rows, rate, cells[col::width], 60, 1, 13, cap, maximum, req, step)
                         for col in cols]
    return result


def skills(archive):
    """按 2 和 2×2 选择成长上限，另行检查两项适用列。保留未开放技能。"""
    names = lookup('skill.txt')
    rows = []
    for i, filename in re.findall(r'(\d+)\s+`([^`]+)`', read(archive, 'skill/fighterskill.lst')):
        index = int(i)
        path = 'skill/' + filename.lower()
        s = read(archive, path)
        caps = numbers(s, 'growtype maximum level')
        caps2 = numbers(s, 'second growtype maximum level')
        fit = numbers(s, 'skill fitness growtype')
        fit2 = numbers(s, 'skill fitness second growtype')
        first = caps[2] if len(caps) > 2 else 0
        second = caps2[4] if len(caps2) > 4 else 0
        steel = numbers(s, 'steel learning skill')
        if second and 1 in fit2:
            group = '觉醒'
        elif first and 2 in fit:
            group = '通用' if index >= 169 else '转职前' if caps[0] else '共享' if len(fit) > 1 else '散打'
        elif first and steel:
            group = '偷师'
        else:
            group = '上限为零'
        token = re.search(r'\[name\]\s+<12::([^>]+)>', s)[1]
        rows.append(dict(id=index, name=names[token], path=path, group=group,
                         type='主动' if '[active]' in s else '被动', level=numbers(s, 'required level'),
                         requires=numbers(s, 'pre required skill'), maximum=caps, second=caps2,
                         fitness=fit, second_fitness=fit2, steel=steel))
    return sorted(rows, key=lambda row: row['id'])


class StrikerOracle(StrikeOracle):
    """运行 21、29、47 的原状态入口。外部数组和安全字段仅观察参数。"""

    def __init__(self):
        """跳过已有 ANI 的资源分配，给出已加载的上下两层。"""
        super().__init__()
        self.params = []
        for address, code in [(0x43A310, 'c3'), (0x402320, '8b4424048b108911c20400'),
                              (0x476490, 'c20400'), (0x4020F0, 'c3'), (0x40E890, 'c20400'),
                              (0xBC3C70, 'c3'), (0xBC3BF0, 'c20800')]:
            self.m.cpu.mem_write(address, bytes.fromhex(code))
        self.m.write(self.actor + 0x3368, self.animation)
        self.m.write(self.actor + 0x3350, self.animation, self.animation + 4)

    def record(self, cpu, address, size, user):
        """在向量写入之前记录碎骨第五、六列的原取整结果。"""
        super().record(cpu, address, size, user)
        if address == 0x476490:
            self.params.append(self.m.read(self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

    def zoom(self):
        """执行 54A540，仅屏蔽外部时钟清零和启动。"""
        m = self.m
        m.write(0xFD1768, 0x3F800000)
        m.write(self.actor + 0x700, 0)
        samples = []
        for hold in (600, 300, 800):
            m.write(m.stack, m.stop, 0x3FC00000, 100, hold, 433, 230, 60, 1, 1, 1)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, self.actor)
            m.cpu.emu_start(0x54A540, m.stop, count=1000)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
            samples.append([m.read(self.actor + i) for i in range(0x6E4, 0x704, 4)])
        return samples

    def entry(self, i, level, row, static):
        """三段原入口直到共同收尾。寸拳使用本地 1111 的攻速输入以检查非整数舍入。"""
        self.values, self.level, self.static = row + [0], level, static
        self.params.clear()
        if i == 19:
            result = self.enter(29, 19, level, row, 1111)
            return [result['percent'], next(args[3] for slot, args in self.calls if slot == '4BC')]
        result = self.run({1: 0x6F2319, 4: 0x6EDE72}[i], 0x6F5D64, i)
        if i == 1:
            return [result['percent'], self.m.read(self.actor + 0x3348) + 100,
                    self.m.read(self.actor + 0x3340), result['movement'][1],
                    struct.unpack('<i', struct.pack('<I', result['movement'][4]))[0]]
        return [result['percent'], self.m.read(self.actor + 0x288), self.m.read(self.actor + 0x2A0),
                self.m.read(self.actor + 0x2D0), *self.params, result['rate'][4]]


def matrix(oracle, archive, rows):
    """决斗场仅覆盖显式提供的等级和静态段。每项跑至成长列上限。"""
    result = {}
    for i in (1, 4, 19):
        skill = next(r for r in rows if r['id'] == i)
        s = read(archive, skill['path'])
        result[i] = {}
        for name in ('dungeon', 'pvp'):
            # 碎骨有两个 pvp 段，覆盖数据在 warroom 后的第二段。
            body = s.rsplit('[' + name + ']', 1)[1].split('[/' + name + ']')[0]
            if name == 'dungeon':
                base = numbers(body, 'static data')
            static = numbers(body, 'static data') or base
            width, *values = numbers(body, 'level info')
            result[i][name] = [oracle.entry(i, n + 1, values[n*width:(n+1)*width], static)
                               for n in range(skill['maximum'][2])]
    return result


def equipment(archive):
    """统计所有拳套的真实门槛。六套 EQU 按 LAY 的路径展开双层并核对 CHR 帧数。"""
    table = dict(re.findall(r'(\d+)\s+`([^`]+)`', read(archive, 'equipment/equipment.lst')))
    gloves = []
    for i, path in table.items():
        if 'fighter/weapon/' in path.lower():
            script = read(archive, 'equipment/' + path)
            if numbers(script, 'sub type') == [3]:
                assert numbers(script, 'required skill') == [34], path
                gloves.append(int(i))
    samples = []
    for i in (29000, 29018, 29320, 29640, 29938, 30212):
        path = 'equipment/' + table[str(i)]
        script = read(archive, path)
        layers = re.findall(r'\[layer variation\]\n\d+\n`([^`]+)`\n<include> `([^`]+)`', script)
        assert len(layers) == 2
        counts = {}
        extents = {}
        for folder, lay in layers:
            names = re.findall(r'`%s/([^/`]+\.ani)`', read(archive, lay).split('[etc motion]')[1], re.I)
            counts[folder] = {}
            for index in (1, 15, 41):
                name = names[index].lower()
                base = archive.read('character/fighter/animation/' + name)
                extra = archive.read(path.rsplit('/', 1)[0] + '/' + folder + '/' + name)
                assert base[:2] == extra[:2]
                counts[folder][index] = struct.unpack_from('<H', base)[0]
                frames = parse(extra)['frames']
                reach = extents.setdefault(index, [0]*len(frames))
                for n, frame in enumerate(frames):
                    for box in frame['boxes']:
                        if box['tag'] == '[ATTACK BOX]':
                            x, _, _, width, _, _ = box['value']['value']
                            reach[n] = max(reach[n], x + width)
        samples.append(dict(id=i, kind=numbers(script, 'sub type')[0], layers=counts, extents=extents,
                            speed=numbers(script, 'attack speed'), requires=numbers(script, 'required skill')))
    return dict(gloves=sorted(gloves), samples=samples)


class FighterStriker(unittest.TestCase):
    """原版数据、机器码和重包结果各自独立校验。"""

    def test_original(self):
        """记录完整技能表及可重放的地址和原指令输出。"""
        source = load_sources()['client']
        original = Archive.open(source / 'Script.pvf')
        archive = Archive.open(FOLDER / 'Script.pvf')
        jobs = lookup('character.txt')
        self.assertEqual([jobs['growtype_name_' + str(i)] for i in (10, 11)], ['散打', '武神'])
        rows = skills(archive)
        self.assertEqual(len(rows), 125)
        for group, expected in [('散打', [1, 4, 19, 20, 24, 26, 34, 37, 39, 56, 59, 68, 80, 82, 83, 85, 91, 93, 94]),
                                ('共享', [58]), ('觉醒', [70, 71]), ('偷师', [11, 38, 81])]:
            self.assertEqual([r['id'] for r in rows if r['group'] == group], expected)
        chr_path = 'character/fighter/fighter.chr'
        chr_text = read(archive, chr_path)
        granted = [list(map(int, r.split())) for r in re.findall(r'\[skill\](.*?)\[/skill\]', chr_text, re.S)][2]
        promoted = [list(map(int, r.split())) for r in re.findall(
            r'\[awakening skill\](.*?)\[/awakening skill\]', chr_text, re.S)][2]
        self.assertEqual(granted, [34, 1, 56, 1, 12, 1, 13, 1, 17, 1, 9, 1])
        self.assertEqual(promoted, [70, 1])
        gfx = json.loads((FOLDER / 'striker-skill-resources.json').read_bytes())
        for path in [chr_path, 'skill/fighterskill.lst', *(r['path'] for r in rows), *(r['path'] for r in gfx['scripts'])]:
            self.assertEqual(archive.read(path), original.read(path), path)
        o = StrikerOracle()
        self.assertEqual([o.m.read(0xDF2044 + i) for i in (0x238, 0x264, 0x268)], [0x6EC9B0, 0x6DEF90, 0x6DF460])
        pairs = [[o.m.read(0xDCEC58 + n), o.m.read(0xDCEC5C + n)] for n in range(0, 18*8, 8)]
        for pair in [[6, 24], [4, 24], [19, 26], [1, 94], [58, 59], [80, 93]]:
            self.assertIn(pair, pairs)
        entries = {k: hex(o.m.read(0x6F8890 + (k-19)*4)) for k in [21, 29, 47, 42, 53, 54, 61]}
        results = matrix(o, archive, rows)
        self.assertEqual(results[1]['dungeon'][0], [430, 473, 50, 800, -2500])
        self.assertEqual(results[4]['pvp'][0][2:6], [26, 5000, 10, 3])
        self.assertEqual(results[19]['dungeon'][0], [850, 1111])
        balanced = equalized(original, {s['id']: s['path'] for s in rows}, {1: [0], 4: [1], 19: [0, 2]})
        self.assertEqual([balanced[k][0] for k in (1, 4, 19)], [166, 149, 410])
        zoom = o.zoom()
        self.assertEqual([r[2] for r in zoom], [600, 600, 800])
        self.assertEqual(zoom[0][3:], [433, 230, 60, 257, 1])
        weapons = equipment(archive)
        self.assertEqual(len(weapons['gloves']), 109)
        report = dict(exe=digest(ROOT / 'raw-exe/DNF.exe'), original=digest(source / 'Script.pvf'),
                      runtime=digest(FOLDER / 'Script.pvf'), skills=rows, granted=granted, awakening=promoted,
                      cancel=pairs, entries=entries, levels=results, pvp60=balanced, zoom=zoom, weapons=weapons)
        self.assertEqual(report['exe'], '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        if '--write' in sys.argv:
            REPORT.write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n', 'utf8')
        self.assertEqual(json.loads(REPORT.read_bytes()), json.loads(json.dumps(report)))

    def test_packages(self):
        """只校验运行入口挂载的职业增量，缺音保留原标签。"""
        images, scripts, sounds = collect(FOLDER)
        gfx = json.loads((FOLDER / 'striker-skill-resources.json').read_bytes())
        audio = json.loads((FOLDER / 'striker-skill-audio.json').read_bytes())
        self.assertEqual(images, set(gfx['image_candidates']))
        self.assertEqual(scripts, gfx['scripts'])
        self.assertEqual(sounds, set(audio['roots']) | set(audio['missing_roots']))
        self.assertEqual(set(audio['missing_roots']), {'BUFF_FATAL_POINT', 'CANCEL_EFFECT', 'ONE_INCH_PUNCH', 'R_STRONG_LOWKICK_LOOP'})
        ui = json.loads((FOLDER / counted_gauge_resources.MANIFEST).read_bytes())
        self.assertEqual(set(ui['image_candidates']), counted_gauge_resources.IMAGES)
        self.assertTrue(images.isdisjoint(counted_gauge_resources.IMAGES))
        for pack in gfx['packages'] + audio['packages'] + ui['packages']:
            file = pack.get('output') or pack['path']
            self.assertEqual(digest(FOLDER / file), pack['sha256'], file)
            if 'source' in pack:
                self.assertEqual(digest(load_sources()['client'] / pack['source']), pack['source_sha256'])


if __name__ == '__main__':
    unittest.main(argv=[s for s in sys.argv if s != '--write'])
