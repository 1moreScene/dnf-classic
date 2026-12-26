"""树精丛林。原始 MAP/MOB、隔离执行的虚表和 Rust 战斗互为独立检查。"""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry
from test_dungeon import EXT, PVF, TOOL
from test_sky_dragon import scene
from audit_skycastle_expellers import load_inputs, monster_rows
from reference_npk import filename_key, read_index, sha256
from version_manifest import load_sources


COUNTS = {500: 133, 501: 48, 502: 2, 5001: 16, 5002: 33, 5003: 15, 50000: 75,
          200: 70, 201: 6, 50095: 6, 263: 6, 50011: 1}
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         'test', '--offline', '--locked', '-p', 'dnf-game', '--lib']


class Jungle(unittest.TestCase):
    """按地图行保留原槽与等级，不根据 Rust 的过滤结果反推应有怪物。"""

    @classmethod
    def setUpClass(cls):
        """合并指定图、封印图和普通图，去重的是地图号。"""
        tool = ROOT / ('target/debug/examples/dungeon_object_audit' + EXT)
        cls.pvf, census = load_inputs(tool if tool.exists() else None)
        layout = census['dungeons']['22']
        cls.rooms = set(layout['rooms'] + layout['specified'] + layout['seals'])
        cls.cases, cls.slots = [], {}
        dgn = cls.pvf.read(registry(cls.pvf, 'dungeon')[22])
        basis = int(re.search(rb'\[basis level\]\s*(\d+)', dgn)[1])
        for room in sorted(cls.rooms):
            script = cls.pvf.read(census['maps'][str(room)]['path']).decode('cp949', 'replace')
            for n, (index, _, scaled, level, _, kind) in enumerate(monster_rows(script)):
                cls.cases.append([22, room, n, index, level + (basis if scaled else 0),
                                  {'[normal]': 0, '[boss]': 3}[kind]])
        mobs = registry(cls.pvf, 'monster')
        for index in COUNTS:
            raw = ' '.join(cls.pvf.read(mobs[index]).decode('cp949', 'replace').split())
            kinds = raw.split('[attack kind]')[1].split('[/attack kind]')[0].split()
            paths = re.findall(r'`([^`]*)`', raw.split('[attack motion]')[1].split('[/attack motion]')[0])
            cls.slots[index] = {i: bool(int(kinds[i*12+3])) for i, path in enumerate(paths) if path}

    def test_rooms(self):
        """两张领主图和黄昏传道师独立检查，防止遗漏任务替换。"""
        self.assertEqual(self.rooms, set(range(3201, 3253)) | {3255, 60009})
        self.assertEqual(Counter(c[3] for c in self.cases), COUNTS)
        self.assertEqual([c[1:] for c in self.cases if c[-1]],
                         [[n, 6, 502, 32, 3] for n in (3251, 3252)])
        self.assertIn([22, 3255, 7, 50011, 33, 0], self.cases)

    def test_classes(self):
        """7C22C0、610710 实际分派。261 要查的是被动对象工厂。"""
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        for index, table, update, change, mode in [
            (500, 0xe30114, 0x819840, 0x81b750, 0x81b630),
            (501, 0xe3081c, 0x81a730, 0x81b750, 0x81b650),
            (502, 0xe30f24, 0x819840, 0x81ba00, 0x81b6b0),
        ]:
            self.assertEqual([int(x, 16) for x in dispatch(image, index)[2:]], [table, update, change, mode])
            self.assertEqual([image.read(table + n) for n in (0x268, 0x28c, 0x2cc, 0x2d0)],
                             [0x81b170, 0x818c30, 0x4fa8f0, 0x4faa40])
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61a03c)
        for n, ctor in {261: 0x609db0, 30030: 0x605290, 30031: 0x605290, 30032: 0x604860,
                        30033: 0x49c040, 30038: 0x605470, 30039: 0x605470, 30040: 0x605470,
                        30051: 0x5ef640, 30052: 0x5ef640}.items():
            image.call(0x610710, 0, n, 0)
            self.assertEqual(image.selected[1], ctor, n)

    def test_blast_lifetime(self):
        """90DB30 的默认条件为 -1。4AAB70 不把这种对象的透明终帧解释成注销。"""
        m, obj, _, calls, stub = scene()
        m.write(obj, 0xd11ad4)
        self.assertEqual(m.read(0xd11ad4 + 0x194), 0x4aae90)
        stub(0x403680)
        m.call(0x90db30, obj + 0x554)
        self.assertEqual(m.read(obj + 0x554), 0xffffffff)
        m.write(0xd0128c, 0x2050000)
        stub(0x2050000, 0, 7000)
        stub(m.read(0xd11ad4 + 0x170), 1)
        calls.clear()
        m.call(0x4aab70, obj)
        self.assertEqual(calls, [(0x2050000,)])
        self.assertEqual(m.read(obj+0x5bc), 7000)
        self.assertNotIn(b'[object destroy condition]', self.pvf.read(registry(self.pvf,'passiveobject')[30033]))

    def test_tree_gates(self):
        """运行 81B540，保留 300 取余、距离、剩余次数与状态守卫。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe30114
        m.write(obj, vt)
        m.write(obj+0x2430, obj+0x4000)
        stub(0x4a8e70, 0, 1)
        stub(m.read(vt+0x23c), 0, 0)
        stub(0x407070, 1)
        stub(0x557bf0, 0)
        stub(m.read(vt+0x2a0), 5)
        stub(m.read(vt+0x2a4), 0)
        m.cpu.mem_write(0x92b830, bytes.fromhex('a1 00000502 c3'))
        m.cpu.mem_write(m.read(vt+8), bytes.fromhex('a1 04000502 c20800'))
        for charges, mode in [(0, 4), (1, 4), (1, 12)]:
            for distance in (199, 200):
                for roll in (29, 30, 299, 300, 329):
                    calls.clear()
                    m.write(0x2050000, roll, distance)
                    m.write(obj+0x3038, charges)
                    m.write(obj+0x22dc, mode)
                    m.call(0x81b540, obj, 1, 30)
                    self.assertEqual(any(c[0] == m.read(vt+0x2a0) and c[1] == 19 for c in calls),
                                     charges and mode != 12 and distance < 200 and roll % 300 < 30)

    def test_unroot(self):
        """818E30 在两个朝向下对同一 X、前方和背后的分支不同。"""
        for right in [0, 1]:
            m, obj, _, calls, stub = scene()
            vt, target = 0xe30114, 0x2030000
            m.write(obj, vt, 500)
            m.write(obj+0x2430, target)
            m.write(obj+0x3008, 1)
            stub(0x4a8e70, 0, 1)
            for slot, count, val in [(0x23c,0,0), (0xcc,0,right), (0x2a0,5,0), (0x2a4,0,0)]:
                stub(m.read(vt+slot), count, val)
            # 两个场景对象从各自的 +4 返回横坐标，仅随机调用读取固定测试值。
            m.cpu.mem_write(m.read(vt+0x98), bytes.fromhex('8b 41 04 c3'))
            m.cpu.mem_write(0x92b830, bytes.fromhex('a1 00000502 c3'))
            for x in (499, 500, 501):
                m.write(target, vt, x)
                for draw in (0, 49, 50, 299, 349):
                    calls.clear()
                    m.write(0x2050000, draw)
                    m.call(0x818e30, obj, 50, 0)
                    self.assertEqual(any(c[0]==m.read(vt+0x2a0) and c[1]==20 for c in calls),
                                     x <= 500 and draw%300 < 50 if right else x > 500)

    def test_gardener(self):
        """7B4270 仅取更新前的成功次数，第四次仍发命令但不再创建 OBJ。"""
        m, obj, _, calls, stub = scene()
        vt = 0xdf96cc
        m.write(obj, vt)
        m.write(obj+0x3028, 0)
        for slot, count, val in [(0xa0,0,0), (0x400,0,0), (0x2cc,13,0), (0x118,4,0)]:
            stub(m.read(vt+slot), count, val)
        stub(0x4a8e70, 0, 1)
        stub(0x4c3370, 2)
        stub(0x50a220, 3)
        m.cpu.mem_write(0x93f9d0, bytes.fromhex('a1 00000502 c20800'))
        for draw in (10, 9, 0, 0, 9):
            m.write(0x2050000, draw)
            m.call(0x7b4270, obj, 0, 0, 0)
        self.assertEqual(m.read(obj+0x3028), 4)
        self.assertEqual(sum(c[0]==0x4c3370 for c in calls), 4)
        self.assertEqual([c[1:] for c in calls if c[0]==m.read(vt+0x2cc)],
                         [(261, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0)]*3)

    def test_rodinglo(self):
        """原版 +6EC 读取目标，四次调用 +2D0 只锁定首个坐标。"""
        for right in (0, 1):
            m, obj, _, calls, stub = scene()
            vt, target, ani = 0xe30f24, 0x2030000, 0x2040000
            m.write(obj, vt)
            m.write(obj+0x2430, target)
            m.write(obj+0x3060, 0xffffffff, 0xffffffff)
            m.write(obj+0x304c, 30040)
            m.write(target, vt)
            stub(0x4a8e70, 0, 1)
            for offset, n, result in [(0x100, 0, ani), (0xcc, 0, right), (0x98, 0, 450),
                                      (0x9c, 0, 250), (0x118, 4, 0), (0x2d0, 14, 0)]:
                stub(m.read(vt+offset), n, result)
            for frame in range(9):
                m.write(ani+0xf8, frame)
                m.call(0x819360, obj)
            shots = [c[1:] for c in calls if c[0] == 0x4faa40]
            self.assertEqual(len(shots), 4)
            self.assertEqual(sum(c[0] == m.read(vt+0x98) for c in calls), 1)
            for i, shot in enumerate(shots):
                x = 450 + (i-1)*(50 if right else -50)
                self.assertEqual(shot, (x, 250, 0, x, 250, 30040, 0, 0, right, 100*(i+1), 1, 0, 0, 0))

    def test_resources(self):
        """核对原 NPK 与重打包正文，同时通过 Rust 只读工具复核目录。"""
        manifest = json.loads((PVF.parent / 'dungeon-jungle-resources.json').read_bytes())
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(self.pvf.read(path)).hexdigest(), digest)
        for package in manifest['packages']:
            path = PVF.parent / package['output']
            self.assertEqual(sha256(path), package['sha256'])
            rows = json.loads(subprocess.check_output([TOOL.with_name('npk-tool'+EXT), 'list', path]))
            self.assertEqual({r['path'] for r in rows}, {e['path'] for e in package['entries']})
            for entry in package['entries']:
                for pack in [path, load_sources()['client'] / 'ImagePacks2' / entry['source']]:
                    with pack.open('rb') as stream:
                        row, = [r for r in read_index(stream, pack.stat().st_size, key) if r['path'] == entry['path']]
                        stream.seek(row['offset'])
                        self.assertEqual(hashlib.sha256(stream.read(row['bytes'])).hexdigest(), entry['sha256'])

    def test_pixels(self):
        """进图后解码地刺、种子、爆炸和抓取，再检查 04、05 驱动的左右主体和恢复附层。"""
        subprocess.run(CARGO[:6]+['-p','dnf-client','--lib','jungle_tree_pixels'], cwd=ROOT, check=True)

    def test_runtime(self):
        """每个实际摆放行独立建房，检查左右两个朝向和实际 PVF 技能槽。"""
        subprocess.run(CARGO+['jungle_tree_'], cwd=ROOT, check=True)
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder/'cases.json').write_text(json.dumps(self.cases))
            subprocess.run(CARGO+['monster_action_audit', '--', '--ignored'],
                           cwd=ROOT, env=dict(os.environ, MONSTER_AUDIT=temp), check=True)
            rows = list(map(json.loads, (folder/'combat.jsonl').read_text(encoding='utf-8').splitlines()))
        self.assertEqual([r['case'] for r in rows], self.cases)
        self.assertEqual(sum(len(s['plays']) for r in rows for s in r['slots']), 3380)
        moving = set()
        for row in rows:
            index = row['case'][3]
            self.assertEqual({s['slot']:s['enabled'] for s in row['slots']}, self.slots[index], row['case'])
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    self.assertTrue(play['exited'], (row['case'],slot['slot']))
                    if index in (500,501,502) and slot['slot']==3:
                        seed = 30031 if index == 502 else 30030
                        self.assertIn(len(play['emitted']),range(4,9),row['case'])
                        self.assertEqual(set(play['emitted']),{seed},row['case'])
                        if seed in play['moving']:
                            moving.add(index)
        self.assertEqual(moving,{500,501,502})


if __name__ == '__main__':
    unittest.main()
