"""技能入口与 P2P 接收字段对照，区分频道命令与对象生命周期报文。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest
from test_pvf import ROOT

PROBE = Path(os.environ.get('PEER_PROBE', ROOT / 'target/town-review/debug/examples/peer_probe.exe'))


class CharacterSkillProtocolTests(unittest.TestCase):
    """按原 4EE9E0 与 942550 case 0x19 的字段顺序独立构造正文。"""
    def test_identity_skill_level_mp_and_hook_fields(self):
        """覆盖原字节宽度、MP 有符号位模式及生命周期开关；不等于传输或技能消耗验收。"""
        packets = [dict(network_id=network, object_id=object_id, skill=skill, level=level, remaining_mp=mp, run_skill_hooks=hooks)
                   for network, object_id in ((1, 1), (65535, 65534)) for skill, level in ((46, 1), (255, 255))
                   for mp in (0, 180, -1, 2147483647, -2147483648) for hooks in (False, True)]
        process = subprocess.run([str(PROBE)], input=json.dumps([dict(use_skill=packet) for packet in packets]).encode(),
                                 capture_output=True, timeout=10)
        self.assertEqual(process.returncode, 0, process.stderr.decode())
        for source, actual in zip(packets, json.loads(process.stdout)):
            expected = struct.pack('<HHBBiB', source['network_id'], source['object_id'], source['skill'], source['level'], source['remaining_mp'], source['run_skill_hooks'])
            self.assertEqual(bytes(actual['body']), expected)
            self.assertEqual(actual['use_skill'], source)

    def test_truncated_and_trailing_rejected(self):
        """固定正文先校验长度，避免半条报文改变角色 MP 或技能状态。"""
        valid = struct.pack('<HHBBiB', 1, 2, 46, 1, 99, 1)
        for data in [valid[:size] for size in range(len(valid))] + [valid + b'\0']:
            process = subprocess.run([str(PROBE)], input=json.dumps([dict(use_skill_body=list(data))]).encode(),
                                     capture_output=True, timeout=5)
            self.assertNotEqual(process.returncode, 0)

    def test_original_receiver_interprets_every_nonzero_hook_byte_as_true(self):
        """原 942550 case 0x19 读取字节后与零比较；不能以自建测试限制只有零一。"""
        bodies=[struct.pack('<HHBBiB',1,2,46,1,99,value) for value in range(256)]
        process=subprocess.run([str(PROBE)],input=json.dumps([dict(use_skill_body=list(body)) for body in bodies]).encode(),capture_output=True,timeout=10)
        self.assertEqual(process.returncode,0,process.stderr.decode())
        self.assertEqual([item['use_skill']['run_skill_hooks'] for item in json.loads(process.stdout)],[bool(value) for value in range(256)])
