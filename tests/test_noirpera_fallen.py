"""诺伊佩拉封印房1006/30504原指令、工厂边界及实际脚本闭包的独立核对。"""
import json
import sys
import unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
from noirpera_fallen_evidence import collect
from reference_pvf import Archive
from audit_death_actions import registry
from version_manifest import load_sources


class FallenGuardian(unittest.TestCase):
    """原CPU输出与当前Rust分离；实际命中和绘制由同名Noire正式Game/Client回归覆盖。"""

    def test_original(self):
        """固定EXE/PVF摘要、真入口范围与192组原执行逐项比对，保留各外部边界。"""
        evidence=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-fallen-guardian.json').read_text())
        self.assertEqual(collect(),evidence)
        self.assertEqual(evidence['hit_sounds'], [
            ['R_SKELETON_DMG', 0xffffffff, 0, 0], ['base', 0],
            ['R_SKELETON_DMG', 0xffffffff, 0, 0], ['base', 1],
        ])
        self.assertEqual([len(evidence[k]) for k in ('constructor_and_damage','sleep_producer','burrow_targets','stick_damage_callback','stick_parameters')],[12,8,5,12,3])
        self.assertEqual(len(evidence['ai_modes']),144)
        for row in evidence['zero_level_status_gate']:
            self.assertEqual(bool(row['callbacks']),row['level']!=0 and (row['control'] or row['force']))
        for row in evidence['constructor_and_damage']:
            self.assertEqual(row['initial'],100)
            if row['stage'] in (None,100):
                self.assertEqual(row['result'],row['damage'])
                self.assertFalse(row['hp_writes'])
        for row in evidence['sleep_producer']:
            self.assertEqual(row['queries'],[[200,100]])
            self.assertEqual(len(row['creations']),sum(not t[2] for t in row['targets']))
            for args in row['creations']:
                self.assertEqual(args[1:3],[30505,0])
                self.assertEqual(len(args),12)

    def test_reachable_resources(self):
        """只取1502声明的60036原封印房、1006投掷和30504原PTL，不虚构普通摆放。"""
        pvf=Archive.open(ROOT/'dnf-client/Script.pvf');maps=registry(pvf,'map');mobs=registry(pvf,'monster');objects=registry(pvf,'passiveobject')
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        for category, ids in [('dungeon', [1502]), ('map', [60036]), ('monster', [1006]),
                              ('passiveobject', [30504, 30505])]:
            expected, installed = registry(original, category), registry(pvf, category)
            for index in ids:
                self.assertEqual(installed[index], expected[index])
                self.assertEqual(pvf.read(installed[index]), original.read(expected[index]), expected[index])
        dungeon=pvf.read(registry(pvf,'dungeon')[1502]).decode('cp949')
        self.assertIn('[seal door map index]\r\n60036',dungeon)
        self.assertIn('30528',pvf.read(maps[60036]).decode('cp949'))
        mob=pvf.read(mobs[1006]).decode('cp949')
        self.assertIn('`[passive object index]`\r\n30504',mob)
        self.assertIn('Particle/MagicStick.ptl',mob)
        obj=pvf.read(objects[30504]).decode('cp949')
        self.assertIn('`[time limite]`\r\n10000',obj)
        self.assertIn('Animation/MagicStickLayer.ani',obj)


if __name__=='__main__':unittest.main()
