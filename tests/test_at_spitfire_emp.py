"""战争女神 98 的被动对象证据。使用本地固定版本映像和脚本。"""
import json
from pathlib import Path
import sys
import unittest
from capstone import Cs, CS_ARCH_X86, CS_MODE_32

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from at_spitfire_emp_evidence import OUTPUT, evidence
from gunner_common_evidence import ROOT, load_pe, original_pvf
from reference_ani import parse


class EmpObjects(unittest.TestCase):
    """原始指令与 Rust 测试使用同一组可辨认的输入。"""

    @classmethod
    def setUpClass(cls):
        """全组只打开一次本地 PVF 和中继源码。"""
        cls.actual = evidence()

    def test_files(self):
        """检查源文件、虚表、脚本路径和隔离执行没有漂移。"""
        self.assertEqual(self.actual, json.loads(OUTPUT.read_text()))

    def test_child_packets(self):
        """检验 4FA3A0 的实际参数而非临时全局区，涵盖控制与观察席。"""
        observer, right, left = self.actual['launches']
        self.assertEqual(observer['children'], [])
        for direction, sample in enumerate([left, right]):
            self.assertEqual(int.from_bytes(bytes.fromhex(sample['staged']), 'little'), sample['duration'] * 2)
            children = sample['children']
            self.assertEqual([c['index'] for c in children], [22279, 22280, 22281])
            self.assertEqual([c['parameter'] for c in children], [223, 449, 337])
            self.assertEqual([c['size'] for c in children], [0, 0, 12])
            self.assertEqual([c['position'] for c in children], [[325, 245, z] for z in (600, 0, 0)])
            self.assertEqual([c['direction'] for c in children], [direction] * 3)

    def test_timer(self):
        """区分构造器默认计时器和显式调用 665BB0 的对照。"""
        self.assertFalse(any(self.actual['timers']['no_data'].values()))
        self.assertEqual([t for t, fired in self.actual['timers']['simulated_40000'].items() if fired], ['40000'])

    def test_discharge(self):
        """确认上盖位置、首次起算、十六次放电与 ETC 34 安装边界。"""
        phases = self.actual['discharge']
        self.assertEqual([row[1] for row in phases[:5]], [0, -71, -95, -90, -90])
        self.assertEqual([row[2] for row in phases], [0] * 5 + list(range(1, 17)))
        self.assertEqual([row[0] for row in phases if row[3]], [3281])

    def test_discharge_graphics(self):
        """补查计时回放跳过的放电分支及图形资源，区分初次电场、放电和爆炸。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        decoder = Cs(CS_ARCH_X86, CS_MODE_32)

        def calls(start, end):
            """保留所有直接调用和虚表槽，检查物件与特效实际走的入口。"""
            code = raw[offset(start):offset(end)]
            return [i.op_str.split(' + ')[-1].rstrip(']') for i in decoder.disasm(code, start)
                    if i.mnemonic == 'call']

        self.assertEqual(calls(0x665068, 0x665314), [
            '0x198', '0x600f60', '0x548e20', '0x118', '0x92b830',
            '0x401e80', '0xb305f0', '0xade330', '0x401e80', '0x4a1690',
            '0x9c', '0x98', '0x8c', '0xcc', '0xc8', '0x51f090',
            '0x401e80', '0xb305f0', '0xade330', '0xcc', '0x401e80', '0x4a1690',
            '0xa0', '0x9c', '0x98', '0x8c', '0xcc', '0xc8', '0x51f090',
        ])
        self.assertEqual(calls(0x663D40, 0x663D76), ['0x4aae90', '0x170'])
        source = original_pvf()

        def boxes(name):
            """读取每帧攻击框数，独立放电图形不可重复触发母体命中。"""
            data = source.read(f'passiveobject/character/gunner/animation/empstorm/{name}.ani')
            return [sum(b['tag'] == '[ATTACK BOX]' for b in f['boxes']) for f in parse(data)['frames']]

        self.assertEqual(boxes('emp_bomb_bottom1'), [0]*4 + [1]*4 + [0]*5)
        self.assertEqual(boxes('emp_bomb_sub'), [3]*10)
        for name in ['elec_floor_dodge'] + [f'elec_dodge{i}' for i in range(1, 9)]:
            self.assertFalse(any(boxes(name)), name)

    def test_detach(self):
        """直接来源、同根另一母弹、其他角色三种情形分别覆盖控制和观察席。"""
        for row in self.actual['detach']:
            self.assertEqual(row['reparent'], row['source'] == 'parent')
            self.assertEqual(row['destroy'], row['control'] and row['source'] != 'other' and row['index'] == 22280)

    def test_impact(self):
        """核验非 STUCK 取对方半高与 51F090 参照，STUCK 不请求同一图形。"""
        hit, miss = self.actual['hits']
        self.assertEqual(hit['position'], [427, 245, 73])
        self.assertEqual(hit['direction'], [0])
        self.assertIsNone(miss['position'])


if __name__ == '__main__':
    unittest.main()
