"""城镇位置正文与参考服务端移动通知的独立字节及截断验证。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest
from test_pvf import ROOT

PROBE = Path(os.environ.get('PEER_PROBE', ROOT / 'target/town-review/debug/examples/peer_probe.exe'))


class TownMovementProtocolTests(unittest.TestCase):
    """固定字段宽度独立于 Rust 编码器，并覆盖原接收入口允许的全部方向字节。"""
    def test_positions_all_directions_and_speed_bit_patterns(self):
        """方向不限定九宫格，速度保留有符号百分比的原始十六位编码。"""
        values = [dict(position=position, direction=direction, speed=speed)
                  for position in ([0, 0], [65535, 32768])
                  for direction in range(256) for speed in (0, 100, 32767, 32768, 65535)]
        queries = [dict(town_position=value) for value in values]
        queries += [dict(town_move=dict(actor_id=actor, update=value))
                    for actor, value in zip((1, 65535), (values[0], values[-1]))]
        process = subprocess.run([str(PROBE)], input=json.dumps(queries).encode(), capture_output=True, timeout=20)
        self.assertEqual(process.returncode, 0, process.stderr.decode())
        output = json.loads(process.stdout)
        self.assertEqual(len(output), len(queries))
        for value, actual in zip(values, output):
            self.assertEqual(bytes(actual['body']), struct.pack('<HHBH', *value['position'], value['direction'], value['speed']))
            self.assertEqual(actual['town_position'], value)
        for query, actual in zip(queries[-2:], output[-2:]):
            value = query['town_move']
            update = value['update']
            self.assertEqual(bytes(actual['body']), struct.pack('<HHHBH', value['actor_id'], *update['position'], update['direction'], update['speed']))
            self.assertEqual(actual['town_move'], value)

    def test_short_and_trailing_bodies_are_rejected(self):
        """外层加密填充必须先移除，不允许残缺或拼接的移动正文进入场景。"""
        for field, valid in [('town_position_body', struct.pack('<HHBH', 300, 200, 5, 100)),
                             ('town_move_body', struct.pack('<HHHBH', 7, 300, 200, 5, 100))]:
            for raw in [valid[:size] for size in range(len(valid))] + [valid + b'\0']:
                process = subprocess.run([str(PROBE)], input=json.dumps([{field: list(raw)}]).encode(), capture_output=True, timeout=5)
                self.assertNotEqual(process.returncode, 0)
