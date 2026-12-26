"""神殿外围。直接核对同版 MOB、EXE 指令、NPK 来源、房间和控制席回放。"""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry
from test_dungeon import EXT, PVF, TOOL
from test_sky_dragon import scene
from audit_skycastle_expellers import load_inputs, monster_rows
from reference_npk import filename_key, read_index, sha256
from version_manifest import load_sources

COUNTS = {250: 56, 260: 78, 263: 2, 265: 3, 266: 3, 270: 60, 50009: 1}
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         'test', '--offline', '--locked', '-p']


class Temple(unittest.TestCase):
    """脚本给出每个攻击槽的期望，战斗回放只用于验证。"""

    @classmethod
    def setUpClass(cls):
        """读取神殿外围所有布局，保留任务、封印和领主的独立摆放行。"""
        tool = ROOT / ('target/debug/examples/dungeon_object_audit' + EXT)
        cls.pvf, census = load_inputs(tool if tool.exists() else None)
        layout = census['dungeons']['21']
        cls.rooms = set(layout['rooms'] + layout['specified'] + layout['seals'])
        cls.cases, cls.slots = [], {}
        dgn = cls.pvf.read('dungeon/act3/outerwall.dgn')
        basis = int(re.search(rb'\[basis level\]\s*(\d+)', dgn)[1])
        for room in sorted(cls.rooms):
            script = cls.pvf.read(census['maps'][str(room)]['path']).decode('cp949', 'replace')
            for n, (index, _, scaled, level, _, kind) in enumerate(monster_rows(script)):
                cls.cases.append([21, room, n, index, level + (basis if scaled else 0),
                                  {'[normal]': 0, '[boss]': 3}[kind]])
        scripts = registry(cls.pvf, 'monster')
        for index in COUNTS:
            raw = ' '.join(cls.pvf.read(scripts[index]).decode('cp949', 'replace').split())
            kinds = raw.split('[attack kind]')[1].split('[/attack kind]')[0].split()
            paths = re.findall(r'`([^`]*)`', raw.split('[attack motion]')[1].split('[/attack motion]')[0])
            cls.slots[index] = {i: bool(int(kinds[i*12+3])) for i, path in enumerate(paths) if path}

    def test_population(self):
        """校验三对领主、任务图传道师和原攻击槽空位。"""
        self.assertEqual(self.rooms, set(range(3001, 3026)) - {3007} | {60008})
        self.assertEqual(Counter(c[3] for c in self.cases), COUNTS)
        self.assertEqual([c[1:5] for c in self.cases if c[-1]], [
            [3022, 3, 265, 32], [3022, 4, 266, 32], [3023, 2, 265, 32],
            [3023, 4, 266, 32], [3024, 3, 266, 32], [3024, 6, 265, 32]])
        self.assertEqual([c[1:5] for c in self.cases if c[3] in (263, 50009)],
                         [[3025, 4, 263, 30], [3025, 5, 50009, 32], [3025, 6, 263, 30]])
        self.assertEqual(self.slots[263], {1: True, 2: True})
        self.assertEqual(self.slots[50009], self.slots[263])

    def test_factory(self):
        """工厂覆盖实际摆放以及牺牲、分裂、祈祷引入的模板。"""
        image = Constructors()
        for i, addresses in {
            250: 'e1efe4 82faa0 8308b0 82cd70', 252: 'e1f6ec 82faa0 8308b0 82cd70',
            260: 'e2131c 8336a0 834aa0 832f90', 263: 'e2213c 8336a0 8343b0 8356d0',
            265: 'e2284c 8336a0 8343b0 8356f0', 266: 'e22f5c 8336a0 8343b0 835710',
            270: 'e25994 832860 831900 831540', 50009: 'e2366c 8336a0 834b20 7b9d50',
            602: 'e33954 828080 82bc50 824f40', 603: 'e3405c 8289d0 82bca0 824f40',
        }.items():
            self.assertEqual(dispatch(image, i)[2:], addresses.split(), i)

    def test_aura_filter(self):
        """5E39A0 保留真实的类型、队伍比较，只替代两个 +1D0 查询。"""
        m, owner, _, _, _ = scene()
        target, vt, aura = 0x2020000, 0x2030000, 0x2040000
        m.write(aura-0x6c, owner)
        m.write(owner, vt, 101)
        m.write(vt+0x1d0, 0x2050000)
        m.cpu.mem_write(0x2050000, bytes.fromhex('8b4104 c3'))
        for index in (*COUNTS, 264, 602, 603):
            for team in (0, 101):
                m.write(target, vt, team)
                m.write(target+0x1d8, index)
                result = m.call(0x5e39a0, aura, target)
                self.assertEqual(result & 255, int(index in (260, 264) and team == 101))

    def test_sacrifice_gate(self):
        """运行 832E30 的屏障、狂暴、生命条件和 5/300 边界。"""
        m, obj, _, calls, stub = scene()
        vt = 0xe2131c
        m.write(obj, vt)
        stub(0x4a8e70, 0, 1)
        stub(m.read(vt+0x23c), 0, 0)
        request = m.read(vt+0x2a0)
        stub(request, 5, 1)
        m.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', 0x2050000) + b'\xc3')
        for roll in (4, 5, 304, 305):
            m.write(0x2050000, roll)
            for hp, barrier, berserk in [(0, 0, 0), (2, 0, 0), (0, 1, 0), (0, 0, 1)]:
                m.write(obj+0x261c, hp)
                m.write(obj+0x3060, barrier)
                m.write(obj+0x300f, berserk)
                calls.clear()
                m.call(0x832e30, obj)
                self.assertEqual((request, 17, 0, 0, 0, 0) in calls,
                                 not (hp or barrier or berserk) and roll % 300 < 5)

    def test_spirit_circle(self):
        """运行 4FAB70 和 6BE1D5，隔离网络发送和对象属性查询，读取实际十字节和最终 +2DC 参数。"""
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m, owner, _, calls, stub = scene()
        room, data, vt, circle, ani = 0x2020000, 0x2030000, 0x2040000, 0x2050000, 0x2060000
        m.write(owner, vt)
        m.write(owner+0xd4, room)
        m.write(room+0x114, 1)
        m.write(circle, vt)
        m.write(circle+0xd8, ani)
        stub(0x4fa3a0, 12)
        m.cpu.mem_write(0x4fa3a5, b'\xc3')
        for offset, value in [(0x198, owner), (0xcc, 1), (0x98, 480), (0x9c, 240), (0xa0, 0), (0x2dc, 0)]:
            target = 0x2070000+offset*4
            m.write(vt+offset, target)
            stub(target, 16 if offset == 0x2dc else 0, value)
        stub(0x4a8e70, 0, 1)
        for index, element in [(602, 3), (603, 4)]:
            calls.clear()
            m.write(data, element)
            m.call(0x4fab70, owner, index, 101, 32, 480, 240, 0, 1, 2, data, 1, 65535, 0, 0, 0, 0, 0)
            _, source, kind, arg, x, y, z, right, parent, size, payload, extra, more = calls[0]
            self.assertEqual((source,kind,arg,x,y,z,right,parent,size,extra,more),
                             (owner,48024,0,480,240,0,1,0,10,0,0))
            raw = bytes(m.cpu.mem_read(payload, size))
            self.assertEqual(raw, struct.pack('<BHHBHBB', element, index, 101, 32, 65535, 0, 0))
            m.call(0x6bd630, circle)
            self.assertEqual(m.read(circle+0x88c), 0xffffffff)
            m.cpu.mem_write(circle+0x87c, raw)
            # 6BDE6B 调 +FC 装好主体，下一条指令写入交付高度。单独运行这一条，不模拟图形设备。
            m.cpu.reg_write(UC_X86_REG_ESI, circle)
            m.cpu.emu_start(0x6bde71, 0x6bde7b, count=1)
            self.assertEqual(m.read(circle+0x898), 40)
            for finished in (0, 32):
                calls.clear()
                m.write(ani+0x168, finished)
                m.cpu.reg_write(UC_X86_REG_ESI, circle)
                m.cpu.reg_write(UC_X86_REG_EBX, 1)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
                m.cpu.emu_start(0x6be1d5, 0x6be2e3, count=200)
                requests = [row[1:] for row in calls if row[0] == m.read(vt+0x2dc)]
                self.assertEqual(requests, [(index,101,32,480,240,40,1,0,0,0,65535,0,0,0,0,0)] if finished else [])

    def test_assets(self):
        """核对音效标签。用 Rust 读新包目录，再对比原始 NPK 和重打包内逐张图像的字节摘要。"""
        hits = json.loads((PVF.parent / 'monster-hit-audio.json').read_bytes())
        vehicle = json.loads((PVF.parent / 'vehicle-audio.json').read_bytes())
        tags = set(hits['tags']) | set(vehicle['tags'])
        for name in ('DRGCANNON_SHOOT DRGCANNON_BREAK DRGCANNON_MOVE_LOOP KNIFE_STICK BELIEVER_COMMAND '
                     'BELIEVER_ATK SHIELD_FLASH THROW_STONE AURA_POWER_SET WINDSHIELD_LOOP SHIELD_ICE '
                     'ZGM_ATK HOLD ZGM_ATTACH ZGM_SPRING R_ZGM_HIT').split():
            self.assertIn(name, tags)
        for spirit in ('DARKSOUL', 'LIGHTSOUL'):
            for suffix in ('CREATE', '01_LOOP', 'ATK_1_READY', 'ATK_1', 'ATK_2_READY', 'ATK_2', 'DMG', 'DIE'):
                self.assertIn(f'{spirit}_{suffix}', tags)
        self.assertIn('ZGM_ATTACK', hits['missing_roots'])
        manifest = json.loads((PVF.parent / 'dungeon-zealot-resources.json').read_bytes())
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(self.pvf.read(path)).hexdigest(), digest)
        package, = manifest['packages']
        path = PVF.parent / package['output']
        self.assertEqual(sha256(path), package['sha256'])
        rows = json.loads(subprocess.check_output([TOOL.with_name('npk-tool'+EXT), 'list', path]))
        self.assertEqual({r['path'] for r in rows}, {e['path'] for e in package['entries']})
        self.assertEqual(len(rows), 4)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for entry in package['entries']:
            for pack in [path, load_sources()['client'] / 'ImagePacks2' / entry['source']]:
                with pack.open('rb') as stream:
                    row, = [r for r in read_index(stream, pack.stat().st_size, key) if r['path'] == entry['path']]
                    stream.seek(row['offset'])
                    self.assertEqual(hashlib.sha256(stream.read(row['bytes'])).hexdigest(), entry['sha256'])

    def test_runtime(self):
        """全量摆放逐槽双向回放并独立运行自然选技。动态召唤经实包测试，另测活动行。"""
        subprocess.run(CARGO+['dnf-game', '--lib', 'temple_'], cwd=ROOT, check=True)
        subprocess.run(CARGO+['dnf-server', 'temple_bosses_and_events'], cwd=ROOT, check=True)
        events = [[21, 3001, 0, i, 30, 0] for i in (61727, 61459)]
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder/'cases.json').write_text(json.dumps(self.cases+events))
            subprocess.run(CARGO+['dnf-game', '--lib', 'monster_action_audit', '--', '--ignored'],
                           cwd=ROOT, env=dict(os.environ, MONSTER_AUDIT=temp, PALACE_PROBES='1'), check=True)
            rows = list(map(json.loads, (folder/'combat.jsonl').read_text(encoding='utf-8').splitlines()))
        self.assertEqual([r['case'] for r in rows], self.cases+events)
        self.assertEqual([len(r['slots']) for r in rows[-2:]], [1, 0])
        self.assertTrue(all(p['exited'] for p in rows[-2]['slots'][0]['plays']))
        self.assertEqual(sum(len(row['slots']) for row in rows[:-2]), 322)
        for row in rows[:-2]:
            index = row['case'][3]
            states = {i for trial in [row['natural'], *row['probes']] for i in trial['states']}
            self.assertEqual(states, {i for i, flag in self.slots[index].items() if flag}, row['case'])
            self.assertEqual({s['slot']: s['enabled'] for s in row['slots']}, self.slots[index], row['case'])
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                if index == 270:
                    # 保留原出生点和地形。两向都要实际发射，每个摆放行的两槽都要能观察到飞行。
                    self.assertTrue(any(30034 in p['moving'] for p in slot['plays']), row['case'])
                for play in slot['plays']:
                    self.assertTrue(play['exited'], row['case'])
                    if index == 270:
                        self.assertIn(30034, play['throw_slots'], row['case'])
                    elif index in (263, 50009):
                        self.assertIn({263: 30014, 50009: 30041}[index], play['moving'], row['case'])


if __name__ == '__main__':
    unittest.main()
