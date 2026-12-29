"""Citris-60 柔道家和暴风眼的可学表、物件资源、抓取状态和原指令回归。"""
import hashlib
import json
import re
import sys
import unittest
from html import escape
from pathlib import Path
from test_fighter_suplex import Archive, ROOT, SuplexOracle

FOLDER = ROOT / "dnf-client"
EVIDENCE = ROOT / "docs/pvf-script/evidence/fighter-grappler.json"


def render_index(folder, groups):
    """只引用本轮通过验证的原图，按技能与时刻左右并排，保留原始分辨率链接。"""
    names = {s['id']: escape(s['name']) for s in json.loads(EVIDENCE.read_text('utf8'))['skills']}
    skills = sorted({s for s, _, _ in groups})
    count = sum(map(len, groups.values()))
    page = ['''<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<title>柔道家和暴风眼 · 宽屏回归</title>
<style>
body{max-width:1740px;margin:auto;padding:24px;background:#121821;color:#e9e8df;font:16px/1.6 system-ui}
a{color:#87dbc3;text-decoration:none}nav{display:flex;gap:20px;flex-wrap:wrap}
main{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px 20px}
figure{margin:0;background:#1b2431}figcaption{padding:4px 12px}img{width:100%;height:auto;display:block}
h2{border-top:1px solid #415165;padding-top:12px}small{color:#b9c6d6}
</style><body><header id="top"><h1>柔道家和暴风眼 · 宽屏回归</h1>''',
            f'<p>{len(skills)} 个技能 · {count} 张 854×480 离屏帧 · 选图可打开原图。'
            '左列向左，右列向右。画质档以客户端档号表示。计数依次为物件、场景粒子和物件特效。</p>',
            '<nav>' + ''.join(f'<a href="#s{s}">{names[s]}</a>' for s in skills) +
            '<a href="report.json">帧记录</a><a href="sha256.json">SHA-256</a></nav></header>']
    for s in skills:
        page.append(f'<h2 id="s{s}">{names[s]}　<small>{s} · <a href="#top">目录</a></small></h2>')
        for quality in sorted({q for sid, _, q in groups if sid == s}):
            page.append(f'<h3>画质 {quality}</h3><main>')
            directions = [{r['time']: r for r in groups[s, d, quality]} for d in (False, True)]
            for t in sorted(set(directions[0]) | set(directions[1])):
                for rows in directions:
                    if t not in rows:
                        page.append('<div></div>')
                        continue
                    r = rows[t]
                    path = escape(r['file'])
                    counts = ' / '.join(map(str, r['counts']))
                    page.append(f'<figure><a href="{path}"><img loading="lazy" src="{path}" '
                                f'width="854" height="480" alt="{path}"></a><figcaption>{t} ms · '
                                f'{escape(r["state"])} · {counts}</figcaption></figure>')
            page.append('</main>')
    (folder / 'index.html').write_text('\n'.join(page + ['</body></html>']), 'utf8')


def text_table(name):
    """读取当前客户端中文词条，不以 LST 的英文文件名推断技能含义。"""
    lines = (FOLDER / 'Strings' / name).read_text('gbk', 'replace').splitlines()
    return dict(row.split('>', 1) for row in lines if '>' in row)


def skill_table(archive):
    """保留五列上限及二次成长第八列，同时区分适用类型、偷师和未开放技能。"""
    names = text_table('skill.txt')
    result = []
    for key, path in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', archive.read('skill/fighterskill.lst')):
        path = 'skill/' + path.decode('ascii').lower()
        body = archive.read(path).decode('cp949', 'replace').replace('\r', '')
        tags = {k: [int(s) for s in v.split() if s.isdecimal()]
                for k, v in re.findall(r'^\[([^/\]]+)\]([^\[]*)', body, re.M)}
        ranks, awake = tags.get('growtype maximum level', []), tags.get('second growtype maximum level', [])
        primary = ranks[4] if len(ranks) > 4 else 0
        second = awake[8] if len(awake) > 8 else 0
        fit = tags.get('skill fitness growtype', [])
        fit2 = tags.get('skill fitness second growtype', [])
        if second and 1 in fit2:
            group = '觉醒'
        elif primary and 4 in fit:
            group = '通用' if int(key) >= 169 else '转职前' if ranks[0] else '共享' if len(fit) > 1 else '本职'
        elif primary:
            group = '其他职业适用'
        else:
            group = '上限为零'
        name = re.search(r'\[name\]\s+<12::([^>]+)>', body)
        result.append(dict(id=int(key), name=names.get(name[1], '') if name else '', path=path,
                           group=group, type='主动' if '[active]' in body else '被动',
                           level=tags.get('required level', []), prerequisites=tags.get('pre required skill', []),
                           maximum=ranks, second=second, fitness=fit, second_fitness=fit2,
                           second_maximum=awake, steal=tags.get('steel learning skill', [])))
    return sorted(result, key=lambda row: row['id'])


def original():
    """在隔离的 EXE 内执行 5CD7E0、6D8E00、6D8EF0。技能列与坐标接口由测试桩提供。"""
    oracle = SuplexOracle()
    m = oracle.m
    m.write(oracle.effect + 0x74, 1)
    positions = []
    for height in (40, 105, 155):
        for face in (0, 1):
            positions.extend(oracle.trajectory(105, height, face))
            for frame in (5, 6):
                m.write(oracle.animation + 0xf8, frame)
                oracle.point = None
                m.call(0x5cd7e0, oracle.effect)
                positions.append([105, height, face, frame, *oracle.point])
    oracle.values = [30, 5]
    powers = []
    for active in (0, 1):
        m.write(oracle.actor + 0x3605, active)
        for back in (0, 1):
            m.write(oracle.actor + 0x3490, back)
            for area in (0, 1):
                value = m.call(0x6d8e00, oracle.actor, 233, area, 1, 1)
                powers.append([active, back, area, value])
    oracle.values = [105]
    return dict(positions=positions, powers=powers, range=m.call(0x6d8ef0, oracle.actor, 119, 1),
                states={str(i): [hex(m.read(0x6f8890+4*(i-19))),
                                 hex(m.read(0x6ec8f8+4*m.cpu.mem_read(0x6ec974+i-10, 1)[0]))]
                        for i in [22, 23, 24, 25, 33, 36, 37, 38, 39, 50, 52, 57, 58, 59]})


def samples():
    """保存脚本清单和本版本的间接分派地址，供 Rust 测试对照。"""
    archive = Archive.open(FOLDER / 'Script.pvf')
    return dict(skills=skill_table(archive), native=original())


class Grappler(unittest.TestCase):
    """资源、输入数据和原生分派分开核验。"""

    def test_effect_arguments(self):
        """在原映像上执行传参指令，核对播放、停声、首批岩石和两段行进间隔。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ECX
        import struct

        m = OriginalGameWindows()
        xml = (FOLDER / 'audio.xml').read_bytes()
        for start, end, group, tag in (
            (0x6e63a6, 0x6e63ad, 18, 'SPIRE_UP'),
            (0x6e64b1, 0x6e64b8, 19, 'SPIRE_SPIN_LOOP'),
            (0x657ad4, 0x657ade, 10000, 'GIGANTIC_TYPHOON_LOOP'),
        ):
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(start, end)
            address = m.read(m.stack - 8)
            self.assertEqual(m.read(m.stack - 4), group)
            self.assertEqual(m.cpu.mem_read(address, 2 * len(tag) + 2), tag.encode('utf-16le') + bytes(2))
            line = next(line for line in xml.splitlines() if f'ID="{tag}"'.encode() in line)
            self.assertEqual(b'LOOP_DELAY="0"' in line, group != 18)
        for start, group in ((0x6e64a1, 18), (0x6e665d, 19), (0x6ed1fd, 18), (0x6ed209, 19),
                             (0x657a1f, 10000), (0x658a3f, 10000)):
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(start, start + (5 if group == 10000 else 2))
            self.assertEqual(m.read(m.stack - 4), group)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.emu_start(0x6f4857, 0x6f490b)
        points = list(struct.iter_unpack('<ii', m.cpu.mem_read(m.stack - 0xc8, 9 * 8)))
        self.assertEqual(points, [(-54, -17), (-34, -33), (-2, -38), (41, -27), (67, -20),
                                  (-63, 26), (-26, 40), (12, 30), (48, 34)])
        for start, end, step in ((0x6e4e5e, 0x6e4e61, 25), (0x6e4ea8, 0x6e4eae, 130)):
            m.cpu.reg_write(UC_X86_REG_ECX, 0)
            m.cpu.emu_start(start, end)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), step)

    def test_original_and_skills(self):
        """直接核对原指令输出和成长列，不能把其他职业的上限当成可学项。"""
        data = samples()
        self.assertEqual(data, json.loads(EVIDENCE.read_text('utf8')))
        names = text_table('character.txt')
        self.assertEqual([names['growtype_name_'+k] for k in ('20', '21')], ['柔道家', '暴风眼'])
        groups = {g: [r['id'] for r in data['skills'] if r['group'] == g] for g in ('本职', '共享', '觉醒', '其他职业适用')}
        self.assertEqual(groups['本职'], [10, 18, 22, 28, 49, 50, 51, 53, 54, 55, 57, 62, 81, 87, 88, 89, 92, 95])
        self.assertEqual(groups['共享'], [58])
        self.assertEqual(groups['觉醒'], [63, 66])
        self.assertEqual(groups['其他职业适用'], [11, 38, 80])
        self.assertEqual([r['id'] for r in data['skills'] if r['steal'] == [1, 50, 200, 4]], [11, 38, 80, 81])
        self.assertEqual(data['native']['range'], 124)

    @unittest.skipUnless('--render' in sys.argv, '显式传入 --render 时核验本地离屏报告')
    def test_render(self):
        """检查客户端输出的真实宽屏 PNG、命中和结束时的物件、粒子、附层及像素残留。"""
        folder = ROOT / 'artifacts/fighter-grappler/render'
        frames = json.loads((folder / 'report.json').read_text('utf8'))
        expected = {(skill, right, quality)
                    for skill in (9, 18, 49, 54, 62, 63, 81, 87, 88, 89)
                    for right in (False, True)
                    for quality in range(3 if skill in (9, 63, 88) else 1)}
        groups = {}
        hashes = {}
        for frame in frames:
            data = (folder / frame['file']).read_bytes()
            self.assertTrue(data.startswith(b'\x89PNG\r\n\x1a\n'))
            self.assertEqual([int.from_bytes(data[i:i+4], 'big') for i in (16, 20)], [854, 480])
            self.assertNotIn(frame['file'], hashes)
            hashes[frame['file']] = hashlib.sha256(data).hexdigest()
            groups.setdefault((frame['skill'], frame['right'], frame['quality']), []).append(frame)
        self.assertEqual(set(groups), expected)
        for (skill, _, quality), rows in groups.items():
            phases = {int(row['file'][-5]): row for row in rows}
            self.assertTrue({0, 1, 2, 3}.issubset(phases))
            self.assertTrue(any(row['pixels'] for row in rows))
            if skill in (18, 88):
                for phase in (5, 6, 8):
                    self.assertGreater(phases[phase]['changed'], 0)
                self.assertEqual((phases[3]['rolls'], phases[3]['trail']), ([], [0, 0, 0]))
            if skill == 18:
                self.assertEqual(phases[6]['rolls'], [[-1, 1.5], [1, 1.5]])
                self.assertFalse(phases[8]['rolls'])
            if skill == 88:
                self.assertEqual(phases[5]['trail'], [9, 1, 0])
                rocks, floors, _ = phases[6]['trail']
                self.assertGreater(rocks, 9)
                self.assertGreaterEqual(floors, 2)
                self.assertGreater(phases[8]['trail'][2], 0)
                self.assertGreater(phases[9]['pixels'], 0)
                slots = phases[7]['spike_layers']
                self.assertEqual([s[0] for s in slots], list(range(1, 5 if quality > 1 else 4)))
                if quality > 1:
                    self.assertEqual(slots[-1][1], 4)
            if skill == 89:
                self.assertGreater(phases[8]['counts'][0], 0)
                self.assertGreater(phases[8]['pixels'], 0)
            end = phases[3]
            self.assertEqual((end['state'], end['pixels'], end['counts']), ('Standing', 0, [0, 0, 0]))
            if skill in (9, 18, 49, 62, 63, 87, 88, 89):
                self.assertTrue(end['touched'] and end['peak'] > 0)
        (folder / 'sha256.json').write_text(json.dumps(hashes, sort_keys=True, indent=2), 'utf8')
        render_index(folder, groups)

    @unittest.skipUnless('--weapons' in sys.argv, '显式传入 --weapons 时核验本地换装报告')
    def test_weapons(self):
        """核验装备样本覆盖率、动作来源和当前技能各自的 MP、CD、攻击帧与速度记录。"""
        records = json.loads((ROOT / 'artifacts/fighter-grappler/weapons.json').read_text('utf8'))
        kinds = {0: 0, 29018: 0, 29320: 1, 29640: 2, 29938: 5, 30212: 3}
        motions = {9: 4, 18: 12, 49: 44, 54: 17, 62: 20, 63: 23, 81: 55, 87: 67, 88: 70, 89: 74}
        samples = {(r['equipment'], r['skill']): r for r in records}
        self.assertEqual(len(samples), len(records))
        self.assertEqual(set(samples), {(i, s) for i in kinds for s in motions})
        for (equipment, skill), row in samples.items():
            self.assertEqual(row['sub_type'], kinds[equipment])
            self.assertEqual(row['motion'], motions[skill])
            self.assertTrue(row['frames'] and row['speed'] > 0)
            self.assertTrue(row['mp'] > 0 and row['cooldown'] > 0)
            self.assertTrue(row['animation'].lower().endswith('.ani'))
        for i, params in zip(kinds, [(18, 6299, 85), (18, 6299, 85), (24, 7700, 120),
                                     (20, 7000, 70), (18, 7000, 90), (20, 6299, 80)]):
            row = samples[i, 81]
            self.assertEqual((row['mp'], row['cooldown'], row['pause']), params)
            self.assertEqual(row['damage_bonus'], 200)
            self.assertGreater(row['attack_boxes'], 0)
        self.assertGreater(samples[29018, 81]['attack_speed'], samples[29320, 81]['attack_speed'])

    def test_resources(self):
        """从实际装载清单重算差集，检查每个 NPK 文件及未命中的原始标签。"""
        sys.path.insert(0, str(ROOT / 'tools'))
        try:
            from grappler_resources import collect
            images, scripts, sounds = collect(FOLDER)
        finally:
            sys.path.pop(0)
        graphics, audio = [json.loads((FOLDER / f'grappler-{tag}.json').read_text('utf8'))
                           for tag in ('resources', 'audio')]
        layers = json.loads((FOLDER / 'grappler-storm-resources.json').read_text('utf8'))
        self.assertFalse(set(graphics['image_candidates']) & set(layers['image_candidates']))
        self.assertEqual(set(graphics['image_candidates']) | set(layers['image_candidates']), images)
        self.assertEqual(sorted(graphics['scripts'] + layers['scripts'], key=lambda row: row['path']), scripts)
        self.assertEqual(sounds, set(audio['roots']) | set(audio.get('missing_roots', [])))
        for pack in graphics['packages'] + layers['packages'] + audio['packages']:
            path = FOLDER / (pack.get('output') or pack['path'])
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), pack['sha256'])


if __name__ == '__main__':
    if '--write-evidence' in sys.argv:
        EVIDENCE.write_text(json.dumps(samples(), ensure_ascii=False, indent=2) + '\n', 'utf8')
    else:
        unittest.main(argv=[arg for arg in sys.argv if arg not in ('--render', '--weapons')])
