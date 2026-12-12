"""对照原 EXE 参数编解码，并独立检查状态正文及请求队列生命周期。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest

from reference_state_exe import OriginalStateArguments
from test_pvf import ROOT

PEER_PROBE = Path(os.environ.get('PEER_PROBE', ROOT / 'target/town-review/debug/examples/peer_probe.exe'))
COMMAND_PROBE = Path(os.environ.get('GAME_COMMAND_PROBE', ROOT / 'target/town-review/debug/examples/command_probe.exe'))


def call_probe(binary, inputs, ok=True):
    """批量调用真正 Rust 消费者，错误时保留诊断而非触发 panic。"""
    result = subprocess.run([str(binary)], input=json.dumps(inputs).encode(), capture_output=True, timeout=30)
    if ok and result.returncode:
        raise AssertionError(result.stderr.decode())
    if not ok:
        if result.returncode == 0 or b'panicked' in result.stderr:
            raise AssertionError(result.stderr.decode())
        return None
    return json.loads(result.stdout)


class CharacterStateProtocolTests(unittest.TestCase):
    """状态报文与频道创建报文编号重合，必须各自编解码并保持对象身份。"""
    @classmethod
    def setUpClass(cls):
        """固定原代码版本，在无系统接口的隔离 CPU 中调用原函数。"""
        cls.original = OriginalStateArguments()

    def test_original_parameter_group_boundaries(self):
        """覆盖每个七位边界及负数位模式，期待字节由原函数直接产生。"""
        values = [-2147483648, -1, 0, 1, 126, 127, 128, 129, 16383, 16384,
                  2097151, 2097152, 268435455, 268435456, 2147483647]
        rng = random.Random(0x4fc6c0)
        values += [rng.randint(-2147483648, 2147483647) for _ in range(512)]
        actual = call_probe(PEER_PROBE, [dict(arguments=values)])[0]['bytes']
        expected = self.original.encode(values)
        self.assertEqual(bytes(actual), expected)
        self.assertEqual(self.original.decode(expected), values)
        self.assertEqual(self.original.encode([-1]), bytes.fromhex('8fffffff7f'))

    def test_original_packet_body_field_order_and_length(self):
        """正文由两项 u16 身份、状态字节、u16 参数字节数及原参数序列组成。"""
        packet = dict(network_id=0x1234, object_id=0xabcd, state=8, arguments=[0, 46, -1, 10000])
        encoded = self.original.encode(packet['arguments'])
        expected = struct.pack('<HHBH', packet['network_id'], packet['object_id'], packet['state'], len(encoded)) + encoded
        result = call_probe(PEER_PROBE, [dict(packet=packet)])[0]
        self.assertEqual(bytes(result['body']), expected)
        self.assertEqual(result['packet'], packet)
        self.assertEqual(call_probe(PEER_PROBE, [dict(body=list(expected))])[0]['packet'], packet)

    def test_malformed_lengths_trailing_data_and_unterminated_values_fail(self):
        """有界网络入口拒绝截断、未终止参数和超出 u32 的串，不将无效请求送给角色。"""
        prefix = struct.pack('<HHB', 1, 2, 8)
        for data in (b'', prefix, prefix+b'\x02\x00\x01', prefix+b'\x01\x00\x80',
                     prefix+b'\x06\x00'+bytes.fromhex('818080808000'), prefix+b'\x05\x00'+bytes.fromhex('9080808000'),
                     prefix+b'\x00\x00\x00'):
            call_probe(PEER_PROBE, [dict(body=list(data))], ok=False)

    def test_priority_control_and_death_request_gates(self):
        """对应 0x4FC5B0 的所有门限：控制权、强制位、允许位、优先级及 0x211 类型死亡状态。"""
        inputs = []
        expected = []
        for flags, enabled, controlling, force, previous, priority in itertools.product(
                [0x111, 0x211], [False, True], [False, True], [False, True], [None, 0, 5], [-1, 0, 1]):
            initial = None if previous is None else dict(state=previous, arguments=[9], priority=0, sent=True)
            request = dict(kind='request', state=8, arguments=[1, 2], priority=priority, controlling=controlling, force=force)
            inputs.append(dict(kind='state_queue', object_flags=flags, enabled=enabled, initial=initial, operations=[request]))
            allowed = enabled and (controlling or force) and not (previous == 5 and flags == 0x211) and (previous is None or priority >= 0)
            pending = dict(state=8, arguments=[1, 2], priority=priority, sent=False) if allowed else initial
            expected.append([dict(accepted=allowed, pending=pending)])
        self.assertEqual(call_probe(COMMAND_PROBE, inputs), expected)

    def test_sent_and_acknowledged_request_lifecycle(self):
        """发送不提前执行或移除请求；同优先级替换需重新发送，不同状态回包不能清掉新请求。"""
        ops = [dict(kind='request', state=6, arguments=[0, 0, 0], priority=1, controlling=True, force=False),
               dict(kind='sent'), dict(kind='acknowledge', state=8),
               dict(kind='request', state=8, arguments=[0], priority=1, controlling=True, force=False),
               dict(kind='acknowledge', state=6), dict(kind='sent'), dict(kind='acknowledge', state=8)]
        trace = call_probe(COMMAND_PROBE, [dict(kind='state_queue', object_flags=0x111, enabled=True, initial=None, operations=ops)])[0]
        self.assertTrue(trace[1]['pending']['sent'])
        self.assertEqual(trace[2]['pending']['state'], 6)
        self.assertFalse(trace[3]['pending']['sent'])
        self.assertEqual(trace[4]['pending']['state'], 8)
        self.assertIsNone(trace[-1]['pending'])
