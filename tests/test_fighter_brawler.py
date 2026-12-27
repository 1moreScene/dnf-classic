"""本地街霸和毒王的成长列、原指令、NPK、双端与离屏回归。"""
import hashlib
import html
import json
import os
import re
import struct
import subprocess
import sys
import unittest

from reference_passive_action import PassiveActionMachine
from test_fighter_common import FighterOracle, ROOT, Archive, dungeon_data

DATA = ROOT / 'docs/pvf-script/evidence/fighter-brawler.json'
CLIENT = ROOT / 'dnf-client'
OUT = ROOT / 'artifacts/fighter-brawler'
TARGET = ROOT / 'target/fighter-brawler'
EXE = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'


def digest(path):
    """使用整个文件的摘要而非路径或时间戳判定版本。"""
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def inventory(pvf):
    """普通列下标 3，觉醒二元列下标 6。保留零上限及非本职条目以便复查。"""
    names = dict(line.split('>', 1) for line in (CLIENT / 'Strings/skill.txt').read_text('gbk').splitlines() if '>' in line)
    rows = []
    for key, name in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('skill/fighterskill.lst')):
        i = int(key)
        path = 'skill/' + name.decode().lower()
        raw = pvf.read(path).decode('cp949', 'replace').replace('\r', '')
        tags = {k: ' '.join(v.split()) for k, v in re.findall(r'^\[([^/\]]+)\]([^\[]*)', raw, re.M)}

        def values(tag):
            """按声明顺序取整数，未出现的适用列表保留空表。"""
            return list(map(int, tags.get(tag, '').split()))

        grow = values('growtype maximum level')
        second = values('second growtype maximum level')
        fit = values('skill fitness growtype')
        fit2 = values('skill fitness second growtype')
        cap = grow[3] if len(grow) > 3 else 0
        awake = second[6] if len(second) > 6 else 0
        steal = values('steel learning skill')
        if 1 in fit2 and awake:
            group = '觉醒'
        elif not cap:
            group = '上限零'
        elif 3 in fit:
            group = ('公会' if i >= 200 else '通用') if i >= 169 else ('本职' if fit == [3] else '共享')
        else:
            group = '偷师候选' if steal and steal[0] else '其他'
        code = tags.get('name', '').split('::')[-1].rstrip('>')
        kind = re.search(r'\[type\]\s+\x60\[([^\]]+)\]', raw)
        rows.append(dict(id=i, path=path, name=names.get(code, code), group=group, cap=cap, awake=awake,
                         fit=fit, fit2=fit2, required=values('pre required skill'),
                         level=values('required level'), kind=kind[1] if kind else '',
                         command=''.join(re.findall(r'\((\w+)\)', tags.get('command', '')))))
    return sorted(rows, key=lambda r: r['id'])


def native(pvf):
    """执行控制流、参数选列、百分比计算和数组索引，虚表仅代替外部读写接口。"""
    oracle = FighterOracle()
    m = oracle.m
    m.write(oracle.actor + 0x3630, oracle.buff)
    output = m.read(oracle.buff + 0x200 + 0x98)
    oracle.virtual[output] = (0x1098, 8)
    m.cpu.mem_write(output, bytes.fromhex('c22000'))
    width, levels, _ = dungeon_data(pvf, 'skill/fighter/enchantpoison.skl')
    stride, mastery, static = dungeon_data(pvf, 'skill/fighter/poisonmastery.skl')
    poison = []
    for level in (1, 5, 10):
        oracle.values = levels[width * (level - 1):width * level]
        for rank in (0, 1, 6, 10):
            oracle.level = rank
            bonus = mastery[(rank - 1) * stride + 5] if rank else 0
            m.cpu.mem_write(0x562760, b'\xb8' + struct.pack('<I', bonus) + bytes.fromhex('c21800'))
            m.cpu.ctl_remove_cache(0x562760, 0x562768)
            oracle.run_block(0x6F98B4, 0x6F9A24, edi=oracle.skill, ebx=level)
            assert oracle.columns == [['562690', n] for n in range(5)]
            poison.append([level, rank, oracle.calls[-1][1]])
    slots = []
    for statuses in ([18] * 3, [2, 18, 18], [2, 11, 18], [2, 11, 1]):
        m.write(oracle.actor + 0x48, *statuses)
        m.write(oracle.buff + 0x70, 2)
        oracle.run_block(0x5B751F, 0x5B7545, ebx=oracle.buff)
        slots.append([statuses, [m.read(oracle.actor + 0x48 + i * 4) for i in range(3)]])
    chances = []
    for extra in (0, static[4]):
        for roll in (100, 101, 300, 301):
            m.write(oracle.buff + 0x80, mastery[0])
            m.write(oracle.buff + 0x88, extra)
            m.write(m.stack + 0x400 - 0x14, roll)
            oracle.run_block(0x5CC5D8, 0x5CC5FB, esi=oracle.buff + 0x88, edi=oracle.buff)
            chances.append([extra, roll, m.cpu.mem_read(m.stack + 0x40B, 1)[0]])
    times = []
    for prep, release in [(70, 300), (101, 233), (1, 1)]:
        m.write(oracle.actor + 0x2D04, prep, 0, release)
        oracle.run_block(0x6F666C, 0x6F66AC)
        times.append([prep, release, m.read(oracle.actor + 0x2D04), m.read(oracle.actor + 0x2D0C)])
    machine = PassiveActionMachine()
    factories = {str(i): f'{machine.factory(i):08X}' for i in [21013, 21014, 21018, 21019, 21020, *range(21024, 21030)]}
    return dict(enchant=poison, slots=slots, blood=chances, throw=times, factories=factories)


def evidence():
    """固定来源并保留职业列表全部条目，避免从已有的手写列表反推覆盖率。"""
    pvf = Archive.open(CLIENT / 'Script.pvf')
    return dict(exe=digest(ROOT / 'raw-exe/DNF.exe'), pvf=digest(CLIENT / 'Script.pvf'),
                skills=inventory(pvf), native=native(pvf))


def cargo(*args):
    """与其他转职隔离构建产物，使用相同的工作区和锁文件。"""
    config = ['--config', 'profile.test.package.dnf-game.opt-level=0',
              '--config', 'profile.test.package.dnf-server.opt-level=0',
              '--config', 'profile.test.package.dnf-client.opt-level=0']
    env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET), CARGO_PROFILE_TEST_DEBUG='0')
    subprocess.run(['cargo', *config, *args], cwd=ROOT, env=env, check=True)


def report(rows):
    """用真实宽屏文件生成按技能、朝向和画质分组的逐阶段本地报告。"""
    names = {r['id']: r['name'] for r in json.loads(DATA.read_text('utf8'))['skills']}
    ids = list(dict.fromkeys(row['skill'] for row in rows))
    links = ''.join(f'<a href="#skill{i}">{i} {html.escape(names[i])}</a>' for i in ids)
    clean = [r for r in rows if r['phase'] == 'clean' and r['pixels'] == 0 and not any(r['counts'])]
    body = ['<!DOCTYPE html><html lang=zh-CN><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">',
            '<title>街霸与毒王宽屏回放</title>',
            '<style>body{background:#13151a;color:#eee;font:15px/1.6 system-ui;margin:3%}a{color:#cdb5ff;text-decoration:none}nav{display:flex;gap:8px 22px;flex-wrap:wrap}section{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px}img{width:100%;display:block}figure{margin:0;background:#20232c}figcaption{padding:8px}h2{margin-top:2em;font-size:18px}h2 a{float:right;font-size:14px}strong{color:#7be1bc}p{max-width:70em}@media(max-width:1050px){section{grid-template-columns:1fr 1fr}}@media(max-width:640px){section{grid-template-columns:1fr}}</style>',
            '<h1 id="top">街霸与毒王 · 本地宽屏回放</h1>',
            f'<p><strong>{len(clean)} / {len(rows) // 4} 组结束时清空</strong>　{len(rows)} 帧　854×480　<a href="render/frames.json">技能记录</a>　<a href="render/grab.json">抓取记录</a></p>',
            '<p>图像来自本地正式绘制器，整帧和局部重绘逐像素核对。点击可查看原尺寸。方括号中依次为物件、粒子和独立动画数量。差分只移除效果层。受体参与碰撞，未绘入场景。未连接原客户端。</p>',
            f'<nav>{links}</nav>']
    seen = set()
    for i in range(0, len(rows), 4):
        batch = rows[i:i + 4]
        first = batch[0]
        side = '右' if first['right'] else '左'
        variant = ' · 大烟形成后引爆' if first.get('late') else ''
        skill = first['skill']
        anchor = '' if skill in seen else f' id="skill{skill}"'
        seen.add(skill)
        body.append(f'<h2{anchor}><a href="#top">返回目录 ↑</a>{skill} {html.escape(names[skill])}{variant} · 朝{side} · 画质 {first["quality"]}</h2><section>')
        for row, title in zip(batch, ['起手', '持续', '收尾', '回收']):
            file = 'render/' + row['file']
            w, h = struct.unpack('>II', (OUT / file).read_bytes()[16:24])
            assert (w, h) == (854, 480)
            body.append(f'<figure><a href="{file}"><img loading="lazy" width="854" style="aspect-ratio:854/480" alt="{html.escape(names[skill])} · {title}" src="{file}"></a><figcaption>{title} {row["time"]} ms · {row["counts"]} · 差分 {row["pixels"]} 像素</figcaption></figure>')
        body.append('</section>')
    body.append('</html>')
    (OUT / 'index.html').write_text('\n'.join(body), encoding='utf8')


class FighterBrawler(unittest.TestCase):
    """本地原程序、项目运行时与素材包各自独立验证。"""

    def test_original(self):
        """按同版本 EXE 指令生成值与受版本管理的结果复核。"""
        data = evidence()
        self.assertEqual(data['exe'], EXE)
        self.assertEqual(data, json.loads(DATA.read_text('utf8')))
        for group, ids in [('本职', [3, 14, 25, 32, 33, 38, 43, 44, 45, 48, 52, 60, 61, 73, 74, 75, 76, 77, 96]),
                           ('觉醒', [64, 65]), ('共享', [2, 5, 6, 7, 8, 9, 12, 13, 17, 23, 27, 46, 47, 58, 84, 86]),
                           ('偷师候选', [11, 80, 81])]:
            self.assertEqual([r['id'] for r in data['skills'] if r['group'] == group], ids)
        self.assertEqual(data['native']['enchant'][1], [1, 1, [2, 100, 23, 1, 60000, 1, 500, 53]])
        self.assertEqual([x[2] for x in data['native']['blood']], [1, 0, 0, 0, 1, 1, 1, 0])

    def test_blood_columns(self):
        """按 21020 三个字段与参数向量的写入边界采样，原程序决定每个列号和换算。"""
        oracle = FighterOracle()
        m = oracle.m
        width, levels, _ = dungeon_data(Archive.open(CLIENT / 'Script.pvf'), 'skill/fighter/poisonmastery.skl')
        # 每段在字段实际写入前停止，+1A8 只返回测试攻击结构。
        stub = m.stop + 0x5000
        m.write(oracle.table + 0x1A8, stub)
        m.cpu.mem_write(stub, b'\xb8' + struct.pack('<I', oracle.buff) + b'\xc3')
        m.cpu.mem_write(0x43A310, b'\xc3')
        frame = m.stack + 0x400
        for rank in (1, 5, 10):
            m.write(frame - 0x10, rank)
            row = levels[(rank - 1) * width:rank * width]
            oracle.values = row
            for start, end, columns in [(0x65265A, 0x652686, [1]), (0x6526DA, 0x652700, [2]),
                                        (0x652754, 0x652769, [3]), (0x6527BF, 0x65281D, [4, 5, 4])]:
                oracle.run_block(start, end, eax=oracle.buff, ebx=oracle.skill, edi=oracle.actor)
                self.assertEqual(oracle.columns, [['562690', c] for c in columns])
                if columns == [1]:
                    self.assertEqual(m.read(oracle.buff + 0x48), 2)
                    self.assertEqual(struct.unpack('<f', m.cpu.mem_read(frame - 0x14, 4))[0], row[1])
                elif columns == [2]:
                    self.assertEqual(m.read(frame - 0x14), row[2] // 10)
                elif columns == [3]:
                    self.assertEqual(m.read(frame - 0x14), row[3])
                else:
                    self.assertEqual(m.read(frame - 0x18), row[4])

    def test_death_appendages(self):
        """4CD500 按原顺序读有效位和死亡回调。38 和 43 均走空返回，失效项跳过。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP
        oracle = FighterOracle()
        m = oracle.m
        entries = oracle.buff + 0x800
        instances = [entries + i * 0x200 for i in (1, 2, 3)]
        m.write(oracle.buff + 4, entries, entries + 4 * len(instances))
        m.write(entries, *instances)
        for idx, (at, vtable) in enumerate(zip(instances, (0xDCFDBC, 0xD1FDAC, 0xDCFDBC))):
            self.assertEqual(m.read(vtable + 0x68), 0x4712B0)
            self.assertEqual(m.read(vtable + 0x40), 0x9A00B0)
            m.write(at, vtable)
            m.write(at + 0x50, int(idx != 2))
        invoked = []

        def observe(cpu, address, size, user):
            """仅记录实参，不干涉调用或返回。"""
            invoked.append(cpu.reg_read(UC_X86_REG_ECX))

        m.cpu.hook_add(UC_HOOK_CODE, observe, begin=0x9A00B0, end=0x9A00B0)
        m.call(0x4CD500, oracle.buff)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual(invoked, instances[:2])
        self.assertEqual([m.read(p + 0x50) for p in instances], [1, 1, 0])

    def test_throw_repeat(self):
        """执行 6E2E24 的物品虚调用和次数递增，并独立核对 CNThrowStackable 的两个原始入口。"""
        oracle = FighterOracle()
        m = oracle.m
        base = 0xD37624 - 0xC0
        for slot, expected, count in [(0x98, 0x47FC20, 1), (0xC0, 0x58B520, 3)]:
            self.assertEqual(m.read(base + slot), expected)
            stub = m.stop + 0x3000 + slot
            oracle.virtual[stub] = (slot + 0x1000, count)
            m.write(oracle.buff + 0x200 + slot, stub)
            m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count * 4))
        m.write(oracle.actor + 0x3564, 0)
        oracle.run_block(0x6E2E24, 0x6E2E4A, eax=oracle.buff, ebx=oracle.actor)
        self.assertEqual(oracle.calls, [['1098', [0]], ['10C0', [oracle.actor, 2, 0xFFFFFFFF]]])
        self.assertEqual(m.read(oracle.actor + 0x3564), 1)

    def test_poison_request(self):
        """复核角色异常请求的 x87 中间精度和整数截断，物件源不进入此分支。"""
        oracle = FighterOracle()
        duration = oracle.m.stack + 0x400 + 0x18
        for initial, expected in [(500, 499), (1000, 999)]:
            oracle.m.write(duration, initial)
            oracle.run_block(0x4BFA97, 0x4BFAB4, eax=0)
            self.assertEqual(oracle.m.read(duration), expected)

    def test_packages(self):
        """按实际挂载清单核对根、SHA256 和 Rust NPK 目录数量。"""
        sys.path.insert(0, str(ROOT / 'tools'))
        try:
            from brawler_skill_resources import collect, dependencies, load_sources
        finally:
            sys.path.pop(0)
        images, scripts, sounds = collect(CLIENT)
        original = load_sources()['client'] / 'Script.pvf'
        self.assertEqual(digest(original), '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230')
        source, running = Archive.open(original), Archive.open(CLIENT / 'Script.pvf')
        paths = {'skill/fighterskill.lst', 'npc/albert.npc', 'character/fighter/fighter.chr',
                 'data/skill/fighter.sd', 'etc/activestatustable_ex.etc', 'passiveobject/passiveobject.lst'}
        paths.update(r['path'] for r in inventory(source))
        paths.update(dependencies(running))
        for path in sorted(paths):
            self.assertEqual(source.read(path), running.read(path), path)
        gfx, audio = (json.loads((CLIENT / f'brawler-skill-{s}.json').read_text('utf8')) for s in ('resources', 'audio'))
        self.assertEqual(images, set(gfx['image_candidates']))
        self.assertEqual(scripts, gfx['scripts'])
        self.assertEqual(audio['missing_roots'], ['BUFF_POISON_SPREAD'])
        self.assertEqual(sounds, set(audio['roots']) | set(audio['missing_roots']))
        self.assertFalse(set(audio['missing_roots']) & set(audio['roots']))
        cargo('build', '--locked', '--offline', '-p', 'dnf-tools', '--bin', 'npk-tool')
        reader = TARGET / 'debug' / ('npk-tool.exe' if os.name == 'nt' else 'npk-tool')
        for pack in gfx['packages'] + audio['packages']:
            path = CLIENT / (pack.get('output') or pack['path'])
            self.assertEqual(digest(path), pack['sha256'], path)
            info = json.loads(subprocess.check_output([reader, 'info', path]))
            self.assertEqual(info['entries'], len(pack['entries']))

    def test_runtime(self):
        """动作、双席、物件与装备的 Rust 测试。"""
        cargo('test', '--locked', '--offline', '-p', 'dnf-game', '--lib', 'fighter_brawler')

    def test_channel(self):
        """双重投掷在相同物品原冷却内最多确认第二件。"""
        cargo('test', '--locked', '--offline', '-p', 'dnf-server', 'fighter_brawler_channel_throw')

    def test_render(self):
        """生产绘制器、局部重绘、三档粒子、收尾与残留。"""
        cargo('test', '--locked', '--offline', '-p', 'dnf-client', '--lib', 'fighter_brawler_')
        rows = json.loads((OUT / 'render/frames.json').read_text('utf8'))
        rows.extend(json.loads((OUT / 'render/grab.json').read_text('utf8')))
        cases = [(i, False) for i in (3, 14, 38, 43, 44, 52, 60, 64, 65, 74, 75, 76, 77)]
        for skill, late in cases + [(64, True)]:
            for side in (False, True):
                for grade in range(3 if skill in (3, 60, 64, 65) else 1):
                    group = [r for r in rows if (r['skill'], r['right'], r['quality'], r.get('late', False))
                             == (skill, side, grade, late)]
                    self.assertEqual([r['phase'] for r in group], ['start', 'active', 'end', 'clean'])
                    if skill == 52:
                        self.assertEqual(len({digest(OUT / 'render' / r['file']) for r in group[:3]}), 3)
                        self.assertTrue(group[-1]['hit'])
                    self.assertEqual(group[-1]['pixels'], 0)
                    self.assertEqual(group[-1]['counts'], [0, 0, 0])
        report(rows)


if __name__ == '__main__':
    unittest.main()
