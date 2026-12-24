"""世界地图 11 暗黑城四副本的来源、资源、原生工厂、逐槽回放和岩浆接触回归。"""
import json
import csv
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from audit_underfoot import DUNGEONS, audit, run_example
from reference_pvf import Archive


class KnightMotion(unittest.TestCase):
    """从固定版本的骑士虚表和原逐轴函数复核攻击减速，独立于房间回放。"""

    def test_original_charge_collision(self):
        """保留 520B50 的逐点通行和速度积分，隔离所有者回调，比较受阻与畅通的运动记录。"""
        from reference_physics_exe import OriginalPhysics
        original = OriginalPhysics()
        native = json.loads((ROOT / 'docs/pvf-script/evidence/underfoot-native.json').read_bytes())
        for index in (50064, 50065, 50066, 50067, 50068, 711):
            table = int(native['monsters'][str(index)]['vtable'], 16)
            for slot, address in [(0x288, 0x4c8a70), (0x4b0, 0x4c9040), (0x4c0, 0x4c8c80)]:
                self.assertEqual(original.read_i(table + slot), address, index)
        # 810F2B 的瞬移经风守卫的 +5EC、+84 把位置写回正在使用的物理记录。
        wind = int(native['monsters']['50065']['vtable'], 16)
        self.assertEqual(original.read_i(wind + 0x5ec), 0x80a720)
        self.assertEqual(original.read_i(wind + 0x84), 0x4a5cc0)
        for call in (0x4a5cd2, 0x4a5ce3, 0x4a5cf4):
            self.assertEqual(original.cpu.mem_read(call, 1), b'\xe8')
            self.assertEqual(call + 5 + original.read_i(call + 1), 0x522090)
        # 80D540 的两个初速和 80F1D0 的两个加速度均从原指令的立即数读取。
        for speed_at, accel_at in [(0x80d5a1, 0x80f23c), (0x80d5ae, 0x80f25c)]:
            speed = original.read_i(speed_at)
            accel = original.read_i(accel_at)
            for sign in (-1, 1):
                axis = dict(position=0., velocity=sign * speed, acceleration=sign * accel,
                            acceleration_remaining_ms=speed * 1000 // -accel)
                blocked = 0
                for _ in range((axis['acceleration_remaining_ms'] + 15) // 16):
                    case = dict(axis=axis, elapsed_ms=16)
                    free = original.advance(case)['axis']
                    result = original.advance(dict(case, allowed=[-60, 60]))
                    axis = result['axis']
                    for key in ('velocity', 'acceleration', 'acceleration_remaining_ms'):
                        self.assertEqual(axis[key], free[key])
                    if result['state'] == 4:
                        self.assertEqual(axis['position'], sign * 60)
                        blocked += 1
                self.assertGreater(blocked, 1)
                self.assertEqual(axis['acceleration_remaining_ms'], 0)


class Underfoot(unittest.TestCase):
    """固定四副本范围，使用当前正式解析器与战斗代码，不复用旧二进制作为验收。"""

    @classmethod
    def setUpClass(cls):
        """同一轮建房、静态依赖和战斗回放共享一份解析快照。"""
        cls.out = ROOT / 'artifacts/underfoot'
        cls.out.mkdir(parents=True, exist_ok=True)
        cls.census = run_example('dungeon_object_audit')
        cls.catalog = run_example('dungeon_catalog', 'dnf-client/Script.pvf', '--battle', '--all-quests')
        cls.report = audit(cls.census, cls.catalog)
        (cls.out / 'audit.json').write_text(json.dumps(cls.report, ensure_ascii=False, indent=2) + '\n', encoding='utf8')

    def test_world_and_resources(self):
        """副本来自 underfoot2.wdm；缺失脚本与未挂载 IMG 分别断言，路径模板另列。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        text = archive.read('worldmap/underfoot2.wdm').decode('cp949')
        body = re.search(r'\[dungeon\](.*?)\[/dungeon\]', text, re.S)[1].split()
        self.assertEqual(tuple(map(int, body[::2])), DUNGEONS)
        self.assertEqual(set(self.report['dungeons']), set(DUNGEONS))
        self.assertTrue(all(not row['layout_errors'] for row in self.report['dungeons'].values()))
        self.assertEqual(self.report['unmounted_images'], [])
        self.assertEqual(self.report['missing'], ['passiveobject/monster/cosmofiend/particle/barreldestroy.ptl'])
        self.assertTrue(self.census['objects']['1056']['dynamic'])

    def test_original_swamp(self):
        """执行原工厂并查父构造、虚表和 RTTI，不能仅按岩浆 OBJ 名推断继承和免疫。"""
        from dungeon_object_audit import original
        from test_monster_slot_evidence import dispatch
        from monster_reaction_evidence import Constructors
        constructors, describe, word = original()
        self.assertEqual(constructors[1056], '0x60ad50')
        name, _, table = describe(constructors[1056])
        self.assertEqual((name, table), ('CNMagmaSwamp', 0xda2a1c))
        self.assertEqual(word(table + 0x194), 0x632080)
        self.assertEqual(word(table + 0x3cc), 0x631600)
        self.assertEqual(word(0xda226c + 0x3cc), 0x6316c0)
        image = Constructors()
        self.assertIn((0x60ad68, 'call', '0x60abd0'), image.code(0x60ad50))
        self.assertEqual(dispatch(image, 50033)[0], 'CNBurningHela')
        self.assertEqual(bytes(image.cpu.mem_read(0xfe627c + 8, 22)).split(b'\0')[0], b'.?AVCNBurningHela@@')

    def test_original_guard_response(self):
        """只替换公共前置和虚调用，执行原 80A090 的完整算术，保留 x87 的 0.35f 截断边界。"""
        import struct
        from reference_game_windows_exe import OriginalGameWindows
        m = OriginalGameWindows()
        obj, vt = m.manager, m.manager + 0x6000
        target, tvt, atk, percent = [m.manager + n for n in (0x7000, 0x8000, 0x9000, 0xa000)]
        m.write(obj, vt)
        m.write(target, tvt)
        m.cpu.mem_write(0x5067a0, bytes.fromhex('31c0c20800'))
        m.cpu.mem_write(m.stop + 0x20, bytes.fromhex('b811000000c3'))
        m.cpu.mem_write(m.stop + 0x30, b'\xb8' + struct.pack('<I', atk) + b'\xc3')
        m.write(vt + 0x23c, m.stop + 0x20)
        m.write(tvt + 0x1a8, m.stop + 0x30)
        for awake in (0, 1):
            m.cpu.mem_write(obj + 0x304d, bytes([awake]))
            for magic, kind, expected in ((0, 0, 34), (0, 1, 25), (0, 2, 100), (1, 0, 50)):
                m.write(atk + 0x18, magic)
                m.write(atk + 0x178, kind)
                m.write(percent, 100)
                self.assertEqual(m.call(0x80a090, obj, percent, target), 2 if awake else 0)
                self.assertEqual(m.read(percent), expected if awake else 0)

    def test_original_dingo_guard(self):
        """只隔离父类伤害与状态查询，执行 7E1710 原算术及 x87 截断。"""
        import struct
        from reference_game_windows_exe import OriginalGameWindows
        m = OriginalGameWindows()
        m.cpu.mem_write(0x402180, b'\xa1' + struct.pack('<I', m.manager) + b'\xc3')
        m.cpu.mem_write(0x5074e0, b'\xa1' + struct.pack('<I', m.manager + 4) + b'\xc2\x18\x00')
        for state in (0, 17):
            for damage, guarded in ((1, 0), (4, 0), (5, 1), (99, 19), (100, 20), (104, 20)):
                m.write(m.manager, state, damage)
                self.assertEqual(m.call(0x7e1710, m.manager, *[0] * 6), guarded if state == 17 else damage)

    def test_original_mechanisms(self):
        """重导出原指令、构造赋值、精确字符串和网络正文，与登记证据逐项比较。"""
        from underfoot_evidence import collect
        actual = collect(self.out / 'mechanisms-exe.json')
        expected = json.loads((ROOT / 'docs/pvf-script/evidence/underfoot-mechanisms-exe.json').read_bytes())
        self.assertEqual(actual, expected)
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-q', '-p', 'dnf-protocol',
                        '--lib', 'monster_message_words'], cwd=ROOT, check=True)

    def test_client_scene(self):
        """核对各房间机关、障碍物、双向离屏帧和岩浆逐帧入口。"""
        rooms = []
        for dungeon, info in self.report['dungeons'].items():
            for room in info['maps']:
                m = self.census['maps'][str(room)]
                ids = [r[0] for r in m['regular']] + [r['index'] for r in m['special']]
                dynamic = sorted(i for i in ids if self.census['objects'][str(i)]['dynamic'])
                rooms.append(' '.join(map(str, [dungeon, room, *dynamic])))
        path = self.out / 'map-objects.txt'
        path.write_text('\n'.join(rooms) + '\n')
        for image in (self.out / 'render').glob('*.png'):
            if re.fullmatch(r'\d+(-blue)?-(left|right)\.png', image.name):
                image.unlink()
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-q', '-p', 'dnf-client',
                        '--lib', 'underfoot_'], cwd=ROOT, check=True, env={**os.environ, 'UNDERFOOT_ROOMS': str(path)})
        frames = {p.name for p in (self.out / 'render').glob('*.png')}
        expected = {f'{index}-{face}.png'
                    for index in (50065, 50066, 50067, 50064, 50068, 711, 760, 761, 762, 50033, 50034, 1081, 1098)
                    for face in ('left', 'right')}
        expected.update(f'50066-blue-{face}.png' for face in ('left', 'right'))
        self.assertFalse(expected - frames, f'缺少正式客户端离屏帧：{sorted(expected - frames)}')

    def check_natural(self, results):
        """按原槽核对固定目标和六组变距采样，不读强制播放记录。"""
        observed = {row['case'][3]: set(row['natural']['states']).union(
            *(probe['states'] for probe in row['probes'])) for row in results}
        self.assertFalse([i for i, attacks in observed.items() if not attacks])
        self.assertIn(0, observed[1098])
        # 905223 每行十二列。普通冰奈斯原槽 2 对玩家和无目标的概率均为零，
        # 第三列只供陷阱使用。纯角色场景仍须自然出现近击和冰波两槽。
        water = Archive.open(ROOT / 'dnf-client/Script.pvf').read('monster/spirit/waterspirit.mob').decode('cp949')
        kinds = water.split('[attack kind]', 1)[1].split('[/attack kind]', 1)[0].split()
        self.assertEqual(list(map(float, kinds[24:28])), [0, 0, 1, 1])
        self.assertEqual(observed[600], {0, 1})
        self.assertEqual({s['slot'] for r in results if r['case'][3] == 600 for s in r['slots']}, {0, 1, 2})
        self.assertFalse({3, 4} & observed[711])
        self.assertFalse({2, 3} & observed[50069])
        self.assertFalse({4, 5, 6} & observed[1081])
        # 固定种子下逐模板检查原槽，防止只剩一个普通攻击也通过。
        # 跳过零概率、初始关闭和另有条件用例的槽，强制回放不得补作自然选招。
        conditional = {600: {2}, 711: {3, 4}, 50069: {2, 3}, 1094: {4}, 1081: {4, 5, 6}, 50096: {3}}
        inactive = {601: {1}, 602: {1}, 603: {1}, 50069: {1}, 50098: {1}, 1094: {1, 2}, 1081: {3}}
        for row in results:
            index = row['case'][3]
            expected = {slot['slot'] for slot in row['slots']}
            expected.difference_update(conditional.get(index, ()), inactive.get(index, ()))
            self.assertFalse(expected - observed[index], f'MOB {index} 缺少自然选招 {expected - observed[index]}')
        return observed

    def test_playback_and_contacts(self):
        """自然选招和指定原槽分开记录，另跑实际角色与怪物的场地接触。"""
        cases = {}
        for room, (dungeon, groups) in self.catalog['spawns'].items():
            if dungeon not in DUNGEONS:
                continue
            for rows in groups:
                for line, index, level, kind in rows:
                    if kind != 5:
                        cases.setdefault((index, kind), [dungeon, int(room), line, index, level, kind])
        (self.out / 'cases.json').write_text(json.dumps(list(cases.values())), encoding='utf8')
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-q', '-p', 'dnf-game', '--lib', '--',
                        '--include-ignored', 'monster_action_audit', 'underfoot_', 'pvp_field::swamp',
                        'monster_salvo_peer', 'monster_salvo_seal', 'monster_salvo_dispel'],
                       cwd=ROOT, env={**os.environ, 'MONSTER_AUDIT': str(self.out), 'UNDERFOOT_PROBES': '1'}, check=True)
        results = [json.loads(line) for line in (self.out / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([row['case'] for row in results], list(cases.values()))
        self.assertFalse([row for row in results if 'error' in row])
        observed = self.check_natural(results)
        self.assertTrue(all(len(slot['plays']) == 2 for row in results for slot in row['slots']))
        self.assertTrue(all(play['exited'] for row in results for slot in row['slots'] for play in slot['plays']))
        names = {i: name for d in self.report['dungeons'].values() for _, i, name in d['monsters']}
        with (self.out / 'attacks.tsv').open('w', encoding='utf-8-sig', newline='') as file:
            out = csv.writer(file, delimiter='\t')
            out.writerow(['副本', 'MAP', '编号', '原名', '原槽', '初始开启', '朝向', '主体',
                          '自然原槽', '位移', '攻击框', 'OBJ', '图形粒子峰值', '召唤阵', '召唤MOB'])
            for row in results:
                dungeon, room, _, index, _, _ = row['case']
                for slot in row['slots']:
                    for face, play in zip(('左', '右'), slot['plays'], strict=True):
                        out.writerow([dungeon, room, index, names[index], slot['slot'], slot['enabled'],
                                      face, slot['body'], sorted(observed[index]), play['delta'],
                                      play['attack_boxes'], [o[0] for o in play['objects']],
                                      play['graphics'], play['circles'], play['summoned']])
        print(len(results), '种摆放样本', sum(len(r['slots']) for r in results), '个原攻击槽')


if __name__ == '__main__':
    unittest.main()
