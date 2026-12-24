"""核对诺伊佩拉的原档闭包、原指令和当前 Rust 战斗回放。"""
from pathlib import Path
import json
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from noirpera_audit import collect
from noirpera_evidence import original_empty_proc, original_proc_gate, original_proc_route, original_map_destroy_report
from noirpera_native_evidence import collect as native_collect
from reference_pvf import Archive
from verify_client_resources import DUNGEON_IMAGES
from reference_npk import filename_key, read_index, sha256
from version_manifest import load_sources
import hashlib
import xml.etree.ElementTree as ET


class Noirpera(unittest.TestCase):
    """原档缺失与安装版缺失分开验证，不用构造动画填补原版断链。"""

    def test_scripts(self):
        """从原档重新递归全部声明，并核对已提交的逐文件摘要与引用边。"""
        report = collect(Archive.open(ROOT / 'dnf-client/Script.pvf'))
        stored = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
        self.assertEqual(json.loads(json.dumps(report)), stored)
        self.assertEqual(len(report['maps']), 8)
        self.assertEqual(len(report['monsters']), 28)
        self.assertEqual(len(report['objects']), 64)
        self.assertEqual(len(set(report['objects'].values())), 63)
        self.assertEqual(report['objects'][265], report['objects'][40003])
        for parent, child in [(30500, 30501), (30501, 40003), (30501, 30503), (30503, 30506)]:
            self.assertIn([report['objects'][parent], report['objects'][child]], stored['edges'])
        self.assertIn([report['monsters'][1050], 'passiveobject/common/particle/shootingstarpath.ptl'], stored['edges'])
        self.assertEqual(report['missing'], [
            'monster/newmonsters/grim_priest/grim_priest_1_2/animation/priest2_angry.ani',
            'passiveobject/monster/cosmofiend/particle/barreldestroy.ptl'])
        self.assertEqual(list(report['rejected_animations']), [
            'monster/newmonsters/ancient/infected_ghoulc/animation/scream_base.ani'])

    def test_event_sources(self):
        """复核两个原声明和同版参考服源码覆盖范围，避免把第二段套用活动 36。"""
        from noirpera_evidence import event_references
        stored = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-exe.json').read_text())
        refs = stored['event_references']
        source = ROOT.parent.parent.parent / 'Downloads/源码' / refs['filename']
        self.assertEqual(event_references(source), refs)
        self.assertEqual(refs['files'], 164)
        self.assertEqual(len(refs['event_monster']), 6)
        self.assertEqual(refs['event_monster2'], {})
        self.assertEqual(refs['declared_61459'], {})
        scripts = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
        self.assertEqual(scripts['event_monsters'], {
            'event monster': [1, 6000, 61728, 1, 300, 80, 1],
            'event monster2': [1, 6000, 61459, 1, 300, 1, 1],
        })

    def test_original_proc(self):
        """原装配不为无 MOTION 脚本制造动画，原 33 的 13 类分派给独立动作。"""
        self.assertEqual(original_empty_proc(), {'loaded': 1, 'animation': 0, 'frame_callbacks': []})
        self.assertEqual(original_proc_route(), [(True, 0)])
        self.assertEqual(original_proc_gate(True), [(True, 2)])
        self.assertEqual(original_proc_gate(False), [])
        self.assertEqual(original_map_destroy_report(), {'commands': [42], 'fields': [[7, 0], [255, 255]]})

    def test_original_resident_feedback(self):
        """受击视觉共同尾段及两个原职业尾回调保留 STUCK 参数与重复发射门。"""
        from reference_noirpera_resident_feedback_exe import evidence
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-resident-feedback.json').read_text())
        self.assertEqual(evidence(),stored)
        self.assertEqual(len(stored['visual']),8)
        self.assertEqual(len(stored['tail']),4)

    def test_original_generator_aura(self):
        """30503使用原扫描容器与两条异常虚接口，重复解除请求仍发送且接收不回发。"""
        from reference_noirpera_generator_aura_exe import evidence
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-generator-aura.json').read_text())
        self.assertEqual(evidence(),stored)
        self.assertEqual(len(stored['parameters']),9)
        self.assertEqual(len(stored['requests']),3)

    def test_original_fire_aura(self):
        """原火抗附加按目标去重，严格超过1500ms且仅控制席挂-50火抗，退出按真实类别解除。"""
        from reference_noirpera_fire_aura_exe import evidence
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-fire-aura.json').read_text())
        self.assertEqual(evidence(),stored)
        self.assertEqual([row['created'] for row in stored['enter']],[1,0])

    def test_resident_closure(self):
        """七个常驻根独立限定，并回读每份 PVF 原字节；不把深渊成员混作常驻验收。"""
        from noirpera_resident_audit import collect
        stored=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-residents.json').read_text())
        self.assertEqual(collect(),stored)
        self.assertEqual(len(stored['rooms']),7)
        self.assertEqual(len(stored['all_monsters']),15)
        self.assertEqual(len(stored['objects']),30)
        self.assertEqual(stored['counts']['act'],189)

    def test_native_original(self):
        """原生类、同类工厂参数和隔离执行的范围/销毁门与固定版本证据一致。"""
        stored = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-native.json').read_text())
        self.assertEqual(json.loads(json.dumps(native_collect())), stored)
        from monster_targeting_evidence import collect as targeting_collect
        self.assertEqual(json.loads(json.dumps(targeting_collect())), json.loads(
            (ROOT / 'docs/pvf-script/evidence/monster-targeting.json').read_text()))
        from pvf_paths import relative
        for owner, name, expected in stored['original_resource_paths']:
            self.assertEqual(relative(owner, name), expected)
        from monster_getup_evidence import collect as getup_collect, source as getup_source
        getup = getup_collect()
        self.assertEqual(getup, json.loads((ROOT / 'docs/pvf-script/evidence/monster-get-up.json').read_text()))
        self.assertEqual(getup_source(getup), (ROOT / 'crates/game/src/dungeon/battle/get_up/factory.rs').read_text())
        from monster_native_types import collect as types_collect, source as types_source
        types = types_collect()
        self.assertEqual(json.loads(json.dumps(types)), json.loads((ROOT / 'docs/pvf-script/evidence/monster-native-types.json').read_text()))
        self.assertEqual(types_source(types), (ROOT / 'crates/game/src/passive_object/native_rtti/factory.rs').read_text())
        from noirpera_ador_evidence import collect as ador_collect
        self.assertEqual(json.loads(json.dumps(ador_collect())), json.loads(
            (ROOT / 'docs/pvf-script/evidence/noirpera-ador.json').read_text()))
        report = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
        self.assertLessEqual(set(report['objects']), set(stored['passive_objects']))
        sources = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-native-sources.json').read_text())
        equipment = {r['file'] for r in sources['resources'] if r['owner'].endswith('/incompletegoliath.mob')}
        self.assertTrue({f'equipment/monster/magma/incompletegoliath/incgoliath{part}.equ'
                         for part in ['head', 'belly', 'arm', 'leg1', 'leg2']} <= equipment)

    def test_resources(self):
        """闭包每张 IMG 都在正式挂载表；所有增量图逐字节等于原包条目，不复制全包。"""
        report = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
        manifests = set(DUNGEON_IMAGES) | {'dungeon-entry', 'dungeon-devices', 'dungeon-mechanism',
                                           'dungeon-monster-sources', 'dungeon-starfish'}
        mounted = {row['path'] for n in manifests
                   for pack in json.loads((ROOT / 'dnf-client' / f'{n}-resources.json').read_text())['packages']
                   for row in pack['entries']}
        # 原档宇宙恶魔 down.ani 的两帧写入同版原包也不存在的 Monster/CosmoFiend/v。
        self.assertEqual(set(report['images']) - mounted, {'sprite/monster/cosmofiend/v'})
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        added = json.loads((ROOT / 'dnf-client/dungeon-event-resources.json').read_text())
        self.assertGreaterEqual(sum(len(p['entries']) for p in added['packages']), 38)
        for pack in added['packages']:
            target = ROOT / 'dnf-client' / pack['output']
            self.assertEqual(sha256(target), pack['sha256'])
            with target.open('rb') as installed:
                packed = {e['path']: e for e in read_index(installed, target.stat().st_size, key)}
                for row in pack['entries']:
                    candidates = added['image_candidates'][row['path']]
                    for candidate in candidates:
                        source = load_sources()['client'] / candidate['source']
                        with source.open('rb') as stream:
                            original = {e['path']: e for e in read_index(stream, source.stat().st_size, key)}
                            entry = original[row['path']]
                            stream.seek(entry['offset'])
                            raw = stream.read(entry['bytes'])
                            self.assertEqual(hashlib.sha256(raw).hexdigest(), candidate['sha256'])
                            installed.seek(packed[row['path']]['offset'])
                            self.assertEqual(installed.read(packed[row['path']]['bytes']), raw)
        audio = json.loads((ROOT / 'dnf-client/noirpera-audio.json').read_text())
        self.assertEqual(audio['missing_roots'], ['DIRE_SPIN', 'MILITIAN_ATK02', 'R_BOMB_HITT', 'R_DIRE_DIE', 'R_IGHOULC_SKILL', 'R_MUMMY_SKILL'])
        self.assertEqual(set(report['sound_tags']) - set(audio['tags']), set(audio['missing_roots']))
        native_audio = json.loads((ROOT / 'dnf-client/noirpera-native-audio.json').read_text())
        self.assertEqual(set(report['native_sound_tags']) - set(report['sound_tags']) - set(native_audio['tags']),
                         set(native_audio.get('missing_roots', [])))
        for pack in native_audio['packages']:
            source = load_sources()['client'] / pack['source']
            target = ROOT / 'dnf-client' / pack['path']
            self.assertEqual(sha256(source), pack['source_sha256'])
            self.assertEqual(sha256(target), pack['sha256'])
            with source.open('rb') as original, target.open('rb') as installed:
                src = {e['path']: e for e in read_index(original, source.stat().st_size, key)}
                dst = {e['path']: e for e in read_index(installed, target.stat().st_size, key)}
                self.assertEqual(set(dst), set(pack['entries']))
                for name in pack['entries']:
                    original.seek(src[name]['offset'])
                    installed.seek(dst[name]['offset'])
                    self.assertEqual(installed.read(dst[name]['bytes']), original.read(src[name]['bytes']))
        tags = {node.attrib['ID']: node for node in ET.fromstring((ROOT / 'dnf-client/audio.xml').read_bytes())}
        samples = {row for file in (ROOT / 'dnf-client').glob('*audio*.json')
                   for pack in json.loads(file.read_text()).get('packages', []) for row in pack['entries']}
        for tag in set(audio['tags']) | set(native_audio['tags']):
            if 'FILE' in tags[tag].attrib and tags[tag].tag != 'MUSIC':
                self.assertIn(tags[tag].attrib['FILE'].lower().replace('\\', '/'), samples)

    def test_battle(self):
        """通过 Python 调用当前工作区，检查回调、牵引、黑幕和吞噬后的朝向及释放。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', 'noirpera'], cwd=ROOT, check=True)

        rooms = json.loads((ROOT / 'artifacts/noirpera/room-contacts.json').read_text())
        self.assertEqual(len(rooms), 12)
        self.assertEqual({r['map'] for r in rooms}, set(range(7101, 7108)) | {60036})
        self.assertEqual(sum(len(r['combat']) for r in rooms), 98)
        for r in rooms:
            slots = r['audit']['slots']
            self.assertEqual(r['audit']['case'][:4], [1502, r['map'], r['row'], r['monster']])
            self.assertCountEqual([(c['slot'], c['right']) for c in r['combat']],
                                  [(s['slot'], right) for s in slots for right in (False, True)])
            for s in slots:
                self.assertEqual([p['exited'] for p in s['plays']], [True, True], (r['map'], s))
                expected = {
                    (56000, 3): [61003, 61003],
                    (61004, 2): [61422], (61004, 3): [61422, 61422], (61004, 4): [61422, 61422],
                    (61001, 10): [61002], (61001, 11): [61002], (61001, 12): [61002, 61002],
                }.get((r['monster'], s['slot']))
                if expected:
                    for play in s['plays']:
                        self.assertEqual(play['summoned'], expected)
                        if r['monster'] == 56000:
                            self.assertEqual(play['circles'], 2)
            for c in r['combat']:
                self.assertIsNotNone(c['exit_ms'], (r['map'], c))
                self.assertGreater(c['end_hp'], 0, (r['map'], c))
                if (r['map'], c['slot']) in ((7101, 0), (7107, 6)):
                    self.assertIsNotNone(c['first_hp_drop_ms'], c)

    def test_server(self):
        """临时活动数据库验证计划、出生、掉落次数和清房存活表，不触碰开发服。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-server', 'noirpera'], cwd=ROOT, check=True)

    def test_native_render(self):
        """在正式客户端的软件画布输出左右朝向、起手/持续/回收，保留每个物件自己的像素差。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
                        '--', 'noirpera_native_objects_scene', 'noirpera_pathgate_obstacles',
                        'noirpera_resident_hit_feedback_canvas', 'noirpera_fallen_actual_seal_canvas',
                        'noirpera_captain_summon_canvas',
                        'noirpera_fire_resistance_aura_canvas', 'noirpera_darksteel_visible_draw_gate'],
                       cwd=ROOT, check=True)
        maps = json.loads((ROOT / 'artifacts/noirpera/pathgates.json').read_text())
        self.assertEqual([m['map'] for m in maps], [*range(7101, 7108), 60036])
        self.assertTrue(all(m['raised'] > 0 for m in maps))
        gates = [g for m in maps for g in m['gates']]
        self.assertCountEqual([g['object'] for g in gates],
                              [443, 444, 441, 446, 449, 443, 444, 447, 441, 446,
                               447, 443, 444, 449, 441, 445, 442, 446, 441, 445])
        for g in gates:
            self.assertEqual(g['closed'] == g['open'], g['destination'] is None)
        path = ROOT / 'artifacts/noirpera/render'
        summons = json.loads((path / 'captain/summons.json').read_text())
        self.assertCountEqual([(s['right'], s['stage']) for s in summons],
                              [(right, stage) for right in (False, True) for stage in (0, 1)])
        for s in summons:
            self.assertEqual(len(s['pixels']), 2)
            self.assertTrue(all(n > 0 for n in s['pixels']), s)
        rows = json.loads((path / 'native-objects.json').read_text())
        self.assertEqual(len(rows), 12)
        for index in (30351, 30069):
            for right in (False, True):
                actual = [r for r in rows if r['index'] == index and r['right'] == right]
                self.assertTrue(any(r['visible_pixels'] > 0 for r in actual))
                self.assertEqual({r['phase'] for r in actual}, {'start', 'active', 'end'})

    def test_ador_render(self):
        """普通1Dh建立真正世界图形，移动和源注销后仍独立绘制，结束无残留。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib',
                        'noirpera_ador_command_scene'],cwd=ROOT,check=True)
        rows=json.loads((ROOT/'artifacts/noirpera/render/ador/command.json').read_text())
        self.assertEqual(len(rows),8)
        for right in (False,True):
            actual={r['phase']:r for r in rows if r['right']==right}
            self.assertGreater(actual['active']['visible_pixels'],0)
            self.assertGreater(actual['retired']['visible_pixels'],0)
            self.assertEqual(actual['end']['visible_pixels'],0)


if __name__ == '__main__':
    unittest.main()
