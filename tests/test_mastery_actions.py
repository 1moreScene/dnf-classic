"""对照同版原动作表、隔离执行的列选择和 Citris 客户端图像。"""
import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_effect_evidence import Archive, decode
from mastery_actions_evidence import build, OUT
from mastery_action_resources import collect, sha, filename_key, read_index, load_sources


def native_column(machine, stage, count):
    """执行 7950E6..795138 原表选择，夹具只提供角色的段号、段数和栈帧。"""
    base = machine.vector
    machine.cpu.reg_write(UC_X86_REG_EBP, base)
    machine.cpu.reg_write(UC_X86_REG_ESI, machine.obj)
    machine.write_i(machine.obj+0x37b0, stage)
    machine.write_i(machine.obj+0x37b4, count)
    machine.write_i(base-0x18, -1)
    machine.cpu.emu_start(0x7950e6, 0x795138, count=30)
    return machine.read_i(base-0x18)


def entries(path, key):
    """用独立索引读回每张 IMG 并按载荷计算摘要。"""
    result = {}
    with path.open('rb') as stream:
        for entry in read_index(stream, path.stat().st_size, key):
            stream.seek(entry['offset'])
            result[entry['path'].lower()] = sha(stream.read(entry['bytes']))
    return result


class MasteryActions(unittest.TestCase):
    """对比实际安装的动作、攻击列，另测完整输入、对象生命周期与收包。"""

    def test_actions(self):
        """五种武器逐段执行，包含阈值两侧和重用同一主体的段。"""
        report = build()
        self.assertEqual(json.loads(OUT.read_bytes()), report)
        machine = OriginalPhysics()
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
             'mastery_actions', '--', '--nocapture', '--test-threads=1'],
            cwd=ROOT, env=dict(os.environ, DNF_MASTERY_COMPARE='1'),
            stdout=subprocess.PIPE, text=True, encoding='utf8', check=True)
        actual = [json.loads(x) for x in re.findall(r'combo (\[.*?\])', result.stdout)]
        tables = report['combo']
        expected = [[i//4, i % 4, m, tables['0xdea028'][i]]
                    for i, m in enumerate(tables['0xde9fc8']) if m >= 0]
        self.assertEqual(actual, expected)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def row(skill, level):
            """独立选择地下城技能行，不调用 Rust 的修正函数。"""
            text = decode(pvf.read(report['skills'][str(skill)][0]))[1]
            values = text.split('[level info]', 1)[1].split('[/level info]', 1)[0].split()
            width = int(values[0])
            return list(map(int, values[1+(level-1)*width:1+level*width]))

        observed = [json.loads(x) for x in re.findall(r'triple (\[.*?\])', result.stdout)]
        values = row(8, 1)
        order = []
        for kind, stage, bonus, damage, lift in observed:
            count = 5 if kind in (1, 5) else 3
            col = native_column(machine, stage, count)
            self.assertEqual((bonus, damage), (values[col]-100, values[col+3]*100//values[col]))
            if stage == 4:
                self.assertEqual(lift, row(13, 7)[2] if kind == 1 else row(4, 7)[3])
            order.append((kind, stage))
        self.assertEqual(order, [(k, n) for k, size in [(0, 3), (1, 5), (2, 3), (3, 3), (5, 5)]
                                 for n in range(size)])

    def test_resources(self):
        """按实际脚本枚举所需资源，核对新包和源包条目逐字节一致。"""
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        output = ROOT/'dnf-client'
        source = load_sources()['client']
        for prefix in ('mastery', 'masteryimpact', 'masteryblunt', 'masteryguard', 'masteryrush'):
            manifest = json.loads((output/(prefix+'-resources.json')).read_bytes())
            needed, paths = collect(prefix)
            self.assertEqual(paths, manifest['scripts'])
            seen = set()
            for pack in manifest['packages']:
                path = output/pack['output']
                original = source/pack['source']
                self.assertEqual(sha(original.read_bytes()), pack['source_sha256'])
                self.assertEqual(sha(path.read_bytes()), pack['sha256'])
                current = entries(path, key)
                previous = entries(original, key)
                self.assertFalse(seen.intersection(current))
                self.assertEqual(current, {name: previous[name] for name in current})
                seen.update(current)
            self.assertEqual(needed, seen)


if __name__ == '__main__':
    unittest.main()
