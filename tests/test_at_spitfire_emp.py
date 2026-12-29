"""战争女神 98 的被动对象证据。使用本地固定版本映像和脚本。"""
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from at_spitfire_emp_evidence import OUTPUT, evidence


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
