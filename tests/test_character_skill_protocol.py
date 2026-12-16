"""技能入口与 P2P 接收字段对照，区分频道命令与对象生命周期报文。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest
from test_pvf import ROOT
from reference_game_windows_exe import OriginalGameWindows

PROBE = Path(os.environ.get('PEER_PROBE', ROOT / 'target/debug/examples' /
                            ('peer_probe.exe' if os.name == 'nt' else 'peer_probe')))


class CharacterSkillProtocolTests(unittest.TestCase):
    """按原 4EE9E0 与 942550 case 0x19 的字段顺序独立构造正文。"""
    def test_passive_creation(self):
        """实际执行 93CFE0 压缩直线运动，按 4FA610 的其余字段构造单对象通知。"""
        machine = OriginalGameWindows()
        # 只略过入口的非空缓冲区断言，不改写字段、掩码及长度的计算。
        machine.cpu.mem_write(0xb8e410, b'\xc2\x10\0')
        source = machine.manager
        output, size = source+256, source+512
        cases, expected = [], []
        # 93B820 和 4FA610 调用同一压缩器。覆盖无轴、带俯仰、三轴旋转、单轴零速和两种空归属。
        for index, right, yaw, pitch, roll, speed in [
                (22010, True, 0, 0, 0, [0,0]),
                (22002, True, -3, -23, 0, [800,800]),
                (22003, False, 0, -45, 0, [800,800]),
                (22001, False, -2, 4, -6, [800,800]),
                (23007, True, 0, 0, 0, [400,400]),
                (23007, False, -50, 0, 0, [400,400]),
                (23007, True, 30, 0, 0, [400,0]),
                (23007, False, 0, 0, 0, [0,400])]:
            position = [518,234,60]
            straight_x = any(speed)
            missile = index == 23007
            life = 700 if missile else 500 if straight_x else 300
            machine.write(source, *position, int(straight_x))
            machine.write(source+0x12, *speed)
            machine.write(source+0x4c, yaw, pitch, roll)
            machine.write(source+0x58, int(not right))
            machine.write(source+0x59, life)
            machine.write(source+0x5f, 100, 100)
            mask = machine.call(0x93cfe0, source, output, size)
            movement = machine.cpu.mem_read(output, machine.read(size))
            data = struct.pack('<iB',65,70) if missile else b''
            secondary = [0xffff, 0 if missile else 0xffff]
            parameter = -28 if missile else 0
            body = (struct.pack('<B6Hi2HBI',0,0x111,2,*secondary,1,index,parameter,0xf001,1,1,mask)
                    + movement + struct.pack('<iI',0,len(data)) + data + bytes(3))
            packet = dict(owner=[0x111,2], secondary=secondary, identity=[0xf001,1], index=index, parameter=parameter,
                          motion=dict(position=position, right=right, yaw=yaw, pitch=pitch, roll=roll,
                                      straight_x=straight_x, speed=speed, life=life, alpha=[100,100]), data=list(data))
            cases.extend([dict(passive=packet), dict(passive_body=list(body))])
            expected.extend([dict(passive=packet, body=list(body)), dict(passive=packet)])
        actual = subprocess.check_output([PROBE], input=json.dumps(cases).encode(), timeout=10)
        self.assertEqual(json.loads(actual), expected)
        malformed = [body[:i] for i in (0,21,24,36,len(body)-1)]
        malformed.extend([body+b'!', body[:19]+b'\xff\xff'+body[21:],
                          body[:-12]+struct.pack('<I',0xffffffff)+body[-8:]])
        invalid = [dict(passive_body=list(data)) for data in malformed]
        invalid.append(dict(passive=dict(packet, identity=[0xf001,0xffff])))
        for case in invalid:
            result = subprocess.run([PROBE], input=json.dumps([case]).encode(), capture_output=True,
                                    timeout=10)
            self.assertNotEqual(result.returncode, 0, case)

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
