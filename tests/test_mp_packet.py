"""MP 0x0D 编解码与原发送调用字段比较，严格拒绝不完整或过长正文。"""
from __future__ import annotations

import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_mp_exe import OriginalMp
from test_character_mp import fixture

ROOT=Path(__file__).resolve().parents[1]
PROBE=Path(os.environ.get('MP_PACKET_PROBE', ROOT/'target/debug/examples'/('mp_packet_probe.exe' if os.name=='nt' else 'mp_packet_probe')))


def probe(queries):
    """调用生产正文编解码器，不创建套接字。"""
    result=subprocess.run([str(PROBE)],input=json.dumps(queries),text=True,capture_output=True,cwd=ROOT,check=True)
    return json.loads(result.stdout)


class MpPacketTests(unittest.TestCase):
    """正文布局、值位模式和解析边界独立于请求状态机验收。"""

    def test_sender_layout_and_signed_body(self):
        """对照原 4BEC30 的两次 u16 和一次 i32 写入，包含有符号及标识边界。"""
        native=OriginalMp();rng=random.Random(0x0d4bec30)
        queries=[];expected=[]
        for _ in range(200):
            identity=[rng.randrange(65536),rng.randrange(65536)]
            value=rng.choice([-2147483648,-1,0,1,2147483647,rng.randrange(-300000,300000)])
            # 原请求先钳制；负上限上下文专门让有符号位模式到达原立即发送器。
            case=fixture();case['environment'].update(identity=identity,maximum_mp=[value])
            case['operations']=[dict(kind='request',value=2147483647,immediate=True)]
            native.run(case)
            self.assertEqual(len(native.sent_bodies),1)
            expected.append(native.sent_bodies[0]);queries.append(dict(packet=dict(identity=identity,value=value)))
        result=probe(queries)
        for query,actual,body in zip(queries,result,expected,strict=True):
            self.assertEqual(actual,dict(type=13,packet=query['packet'],body=body))

    def test_decoder_boundaries_and_no_normalization(self):
        """接收保留 i32 全部位模式；八字节以外均失败，不静默忽略尾部。"""
        values=[-2147483648,-1,0,1,2147483647]
        queries=[dict(body=list(struct.pack('<HHi',65535,32768,value))) for value in values]
        result=probe(queries)
        self.assertEqual([v['packet']['value'] for v in result],values)
        malformed=[dict(body=[0]*length) for length in [0,1,2,3,4,5,6,7,9,10,12,16]]
        self.assertTrue(all('error' in item for item in probe(malformed)))


if __name__=='__main__':
    unittest.main()
