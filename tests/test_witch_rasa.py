"""逐次执行 23062 原指令，检查发包顺序、控制权、接触点与状态时钟。"""
import json
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from witch_rasa_evidence import OUT, build


class WitchRasaTests(unittest.TestCase):
    """在同一个 PE 会话里依次交付生产和消费的数据。"""

    @classmethod
    def setUpClass(cls):
        """每次测试均从原始 EXE 和 PVF 重建，独立于存档结果。"""
        cls.trace = build()

    def test_inputs(self):
        """校验脚本与指令范围以及本次全部观测的可复现性。"""
        self.assertEqual(self.trace, json.loads(OUT.read_text(encoding='utf-8')))
        self.assertEqual(self.trace['pvf_version'], 50325)
        self.assertEqual(self.trace['pvf_sha256'],
                         'a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697')

    def test_data(self):
        """等级 2 需保留单精度常量乘积，覆盖前后等级两端。"""
        examples = ['f4013200000048423300dc050000', 'f401320067665242350011060000',
                    'f40132000000c8425900c4090000']
        for row, expected in zip(self.trace['create'], examples, strict=True):
            self.assertEqual(row['obj_id'], 23062)
            self.assertEqual(row['data'], expected)
            self.assertEqual(row['attack'], row['columns'][0])
            self.assertEqual(row['fields'], [500, 50, 16])
            self.assertEqual(row['status'], list(struct.unpack('<HHfHI', bytes.fromhex(expected))[2:]))

    def test_targets(self):
        """核对 type 0 的有序 DWORD、两边控制权、空和已登记候选的行为。"""
        selection = self.trace['selection']
        for k in ('remote', 'no_scene', 'rejected'):
            self.assertEqual(selection[k], [])
        ids = [0x220009, 0x10002, 0x20005]
        self.assertEqual(selection['ordered'], [
            dict(header=[0x1A, 2], words=[0x1234, 0x5678], byte=0, size=14,
                 payload=struct.pack('<H3I', 3, *ids).hex(), dispatch=[1, -1, '23062', 3])])
        self.assertEqual(self.trace['receipt'], dict(queries=ids, consumed=14, counts=[0, 0],
                         attached=[[i, 500, 0, 0, 0, -1, 0] for i in ids[::2]]))

    def test_status(self):
        """检查首个非 STUCK 才使用 100，未登记目标恢复原概率。"""
        self.assertEqual(self.trace['status'], [[True, 1, 8, 0], [True, 0, 100, 1],
                         [True, 1, 100, 1], [True, 0, 50, 2], [False, 0, 50, 2]])

    def test_clock(self):
        """选敌从实际触发时刻计时，结束的雷电各自消费两次随机数。"""
        d = self.trace['dynamic']
        self.assertEqual(d['interval'], 250)
        self.assertEqual(d['scans'], [11, 261, 690, 940])
        self.assertEqual(d['packets'], [])
        self.assertEqual(d['offsets'], [[11, 350], [12, 0], [13, 140]])
        self.assertEqual([row[2] for row in d['added']], [1, 1, 2, 2, 3, 3, 3, 3, 3])
        self.assertEqual(d['removed'], [[260, 11], [690, 12], [690, 13]])
        self.assertEqual([row[3:5] for row in d['added'][-3:]], [[-126, 25], [162, 47], [173, -28]])
        self.assertEqual(d['audio'], [['FCRAFT_CIRCLE_LOOP', 10000, 0, 0]])

    def test_hold(self):
        """验证高矮分组、受体半高、六幅前后层、首帧和状态 4 的迟延移除。"""
        h = self.trace['hold']
        self.assertEqual([self.trace['delays'][f'hold{i}-1'][0] for i in [1, 2, 3]], [70] * 3)
        self.assertEqual(h['initial'], -430)
        self.assertEqual(h['groups'], [[g, j] for g in (1, 2, 3, 2) for j in range(1, 7)])
        self.assertEqual(h['draws'], [[i, 240, 250, 0] for i in range(6)])
        self.assertEqual(h['restarts'], [[500, i, 1] for i in range(6)])
        self.assertEqual(h['removed'], [170, 170])

    def test_direct(self):
        """原 +308、STUCK 和 13h 序列化沿同一接触点依次执行。"""
        h = self.trace['hold']
        self.assertEqual(h['gates'], [570, 1070, 2070, 2070, 70])
        self.assertEqual(h['points'], [[t, 172, 231, 100, 1, 1] for t in h['gates']])
        self.assertEqual(h['received'], [[1070, 1, 8, 0], [2070, 0, 100, 1],
                                        [2070, 0, 50, 2], [70, 0, 50, 3]])
        self.assertEqual([pkt['byte'] for pkt in h['packets']], [1, 0, 0])
        for pkt in h['packets']:
            self.assertEqual(pkt['header'], [0x13, 2])
            self.assertEqual(pkt['words'], [0x1234, 0x5678, 3, 9, 0xABCD])
            self.assertEqual(b''.join(map(bytes.fromhex, pkt['fields'])),
                             struct.pack('<f5h', 172, 231, 100, 0, 0, 0))

    def test_exit(self):
        """发射器推进由夹具提供，检查原循环双向层次、延迟组和 200 边界。"""
        result = self.trace['exit']
        self.assertEqual(result['removed'], [350, 350])
        self.assertEqual(result['layer_2'], len(result['coords']))
        self.assertEqual([round(x, 2) for x in result['scales']], [1.1, 1.2, 1.3, 1.4])
        self.assertEqual(result['audio'], [[10000], ['ANTIGRAVITY_EXP', -1]] * 2)
        for direction, sign in enumerate((-1, 1)):
            rows = result['coords'][direction * 85:direction * 85 + 85]
            self.assertEqual(rows[0], [0, 0, 172, 231, 80, 0])
            for i, (t, x, y) in enumerate([(150, 130, 30), (100, 20, -50),
                                           (0, -130, -20), (50, -20, 45)]):
                for j in range(4):
                    slot = 1 + 4 * i + j
                    first = next(r for r in rows if r[1] == slot)
                    self.assertEqual(first, [t, slot, 172 + sign * x, 231 + y, 60, 1 - direction])


if __name__ == '__main__':
    unittest.main()
