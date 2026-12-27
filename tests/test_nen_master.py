"""核验气功师本职、觉醒、分身派生与附加效果。仅使用当前工作区的 Citris-60。"""
import hashlib
import json
import re
import struct
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_ECX
from test_fighter_common import FighterOracle, Archive, ROOT


def skill_table(pvf):
    """第一转和二次转职分别检查可学上限及适用列，排除四十一和其他职业的偷师项。"""
    result = {}
    for key, name in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('skill/fighterskill.lst')):
        key = int(key)
        if key >= 169:
            continue
        raw = pvf.read('skill/' + name.decode('ascii')).decode('cp949', 'replace').replace('\r', '')
        tags = {k: [int(s) for s in v.split() if s.isdecimal()]
                for k, v in re.findall(r'^\[([^/\]]+)\]([^\[]*)', raw, re.M)}
        ranks = tags.get('growtype maximum level', [])
        awake = tags.get('second growtype maximum level', [])
        if len(ranks) > 1 and not ranks[0] and ranks[1] and 1 in tags.get('skill fitness growtype', []):
            result[key] = ranks[1]
        elif len(awake) > 2 and awake[2] and 1 in tags.get('skill fitness second growtype', []):
            result[key] = awake[2]
    return result


class NenMaster(unittest.TestCase):
    """原入口寄存器、资源绑定、激活期限与实际 Rust 集成分别验证。"""

    def test_native_illusion(self):
        """6F783D 令技能 69 把等级放在 +2DC 的第十五个参数，方向与半径仍来自分身。"""
        oracle = FighterOracle()
        for right in (False, True):
            for level in (1, 3, 20):
                oracle.controls = True
                oracle.facing = int(right)
                oracle.level = level
                oracle.values = [4, 8000, 90]
                oracle.m.write(oracle.actor + 0x2cf0, 1)
                oracle.m.write(oracle.actor + 0x2cfc, 69)
                oracle.run_block(0x6f783d, 0x6f79f7, edi=oracle.actor + 0x2cfc)
                records = [args for slot, args in oracle.calls if slot == '2DC']
                self.assertEqual(len(records), 4)
                dx = 90 if right else -90
                for (x, y), args in zip([(380 + dx, 180), (380, 206), (380 - dx, 180), (380, 154)], records):
                    self.assertEqual(args, [60040, 3, 32, x, y, 0, int(right), 0, 0, 0, 65535, 0, 1, 0, level, 0])

    def test_native_tiger_reduction(self):
        """5CC270 的乘除顺序会影响低伤害，取不同整数边界交叉验证。"""
        oracle = FighterOracle()
        m = oracle.m
        for reduction in (10, 12, 15, 25):
            m.write(oracle.actor + 0x70, reduction)
            for damage in (1, 9, 10, 99, 100, 101, 29123):
                m.write(oracle.buff, damage)
                m.write(m.stack + 4, oracle.buff)
                m.cpu.reg_write(UC_X86_REG_ECX, oracle.actor)
                oracle.run_block(0x5cc270, 0x5cc298)
                self.assertEqual(m.read(oracle.buff), damage - damage * reduction // 100)

    def test_classes_and_resources(self):
        """检验职业表、物件、粒子、资源差集、实际产物及缺失原音清单。"""
        folder = ROOT / 'dnf-client'
        pvf = Archive.open(folder / 'Script.pvf')
        self.assertEqual(skill_table(pvf), {11:20,15:20,16:20,21:1,29:1,30:10,31:10,35:1,36:10,
                                            40:20,42:20,58:20,67:20,69:20,72:10,78:1,79:20,90:20,97:1})
        sys.path.insert(0, str(ROOT / 'tools'))
        try:
            from nen_skill_resources import collect
            images, scripts, sounds = collect(folder)
        finally:
            sys.path.pop(0)
        graphics = json.loads((folder / 'nen-skill-resources.json').read_text('utf8'))
        audio = json.loads((folder / 'nen-skill-audio.json').read_text('utf8'))
        self.assertEqual(scripts, graphics['scripts'])
        self.assertEqual(images, set(graphics['image_candidates']))
        self.assertEqual(sounds, set(audio['roots']) | set(audio.get('missing_roots', [])))
        self.assertEqual(set(audio.get('missing_roots', [])),
                         {'BUFF_FASTFIST', 'BUFF_SUNCURTAIN', 'BUFF_SPIRAL_NEN', 'NEN_RIGERATK_FIN'})
        paths = {s['path'] for s in scripts}
        for name in ['nenflower.mob', 'fighterillusionbomb.mob', 'nenflowerblast.obj', 'lightexplosion.obj',
                     'nenguard.obj', 'lightningdragonhead.obj', 'spiralnen.ptl', 'nenflowerdisappear.ptl']:
            self.assertTrue(any(p.endswith('/' + name) for p in paths), name)
        for pack in graphics['packages'] + audio['packages']:
            name = pack.get('output') or pack['path']
            self.assertEqual(hashlib.sha256((folder / name).read_bytes()).hexdigest(), pack['sha256'], name)


if __name__ == '__main__':
    unittest.main()
