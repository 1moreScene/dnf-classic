"""原机器码逐字节比较与 NUDPCore 的丢包、乱序、重复、超时和清理回归。"""
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_nudp_exe import OriginalNudp

ROOT=Path(__file__).resolve().parents[1]
PROBE=Path(os.environ.get('DNF_SESSION_TARGET',ROOT/'target/session-nudp/debug'))/'examples'/('nudp_probe.exe' if os.name=='nt' else 'nudp_probe')


def probe(cases):
    """只调用生产协议例程，期待值由原 EXE 或明确的传输事件语义给出。"""
    result=subprocess.run([str(PROBE)],cwd=ROOT,input=''.join(json.dumps(case)+'\n' for case in cases),text=True,capture_output=True,timeout=30)
    if result.returncode:raise AssertionError(result.stderr)
    return [json.loads(line) for line in result.stdout.splitlines()]


class Nudp(unittest.TestCase):
    """同版本原字节与实际有状态消费者分别验证，不能把 codec 往返当成原版一致。"""
    def test_native_messages_and_data_blocks(self):
        """覆盖 HP/MP、原非标准校验、零种子密钥、三类头以及长度边界。"""
        native=OriginalNudp();rng=random.Random(60);cases=[];expected=[]
        for index in range(64):
            body=rng.randbytes(index*3);kind=index%3;opcode=[0,5,12,13,19,25][index%6]
            cases.append(dict(op='message',message=dict(kind=kind,opcode=opcode,body=list(body))))
            expected.append(native.message(kind,opcode,body))
        for reliable in [False,True]:
            for length in [0,1,7,8,19,127,255,1024,2048]:
                payload=rng.randbytes(length);sender=5;tag=17;sequence=0x10203040
                cases.append(dict(op='block',block=dict(Data=dict(reliable=reliable,sequence=sequence,sender=sender,tag=tag,payload=list(payload)))))
                expected.append(native.block(reliable,sequence,sender,tag,payload))
        for actual,expected in zip(probe(cases),expected):self.assertEqual(bytes(actual['bytes']),expected)

    def test_native_ack_bitmap_and_consumers(self):
        """零位、整八位、稀疏乱序和二百四十五位上限均执行原生成与接收。"""
        native=OriginalNudp();cases=[];expected=[];records=[]
        for next_sequence in [0,7,200]:
            for count in [0,1,7,8,9,31,64,244,245,300]:
                received=[next_sequence+offset for offset in range(count) if offset%3!=0]
                if count:received.append(next_sequence+count-1)
                raw=native.ack(3,next_sequence,received);expected.append(raw)
                sender,next_value,size=struct.unpack_from('<BIB',raw,1)
                cases.append(dict(op='block',block=dict(Ack=dict(sender=sender,next=next_value,count=size,bits=list(raw[7:])))))
                consumed,ack=native.receive_ack(raw,0)
                self.assertEqual(consumed,len(raw))
                selected=[[sequence,0] for sequence in range(next_sequence)]+[[sequence,1] for sequence in range(next_sequence,next_sequence+size) if sequence in received]
                self.assertEqual(ack,selected);records.append(dict(next=next_sequence,count=count,bytes=list(raw),acknowledged=ack))
        for actual,expected in zip(probe(cases),expected):self.assertEqual(bytes(actual['bytes']),expected)
        output=ROOT/'artifacts/character-session';output.mkdir(parents=True,exist_ok=True)
        (output/'native-ack.json').write_text(json.dumps(records,indent=2)+'\n',encoding='utf-8')

    def test_loss_reorder_duplicate_and_lifecycle(self):
        """可靠 1 先到、0 后到只按序交付一次；旧非可靠包丢弃，重发边界严格超过六百毫秒。"""
        def data(sequence,payload,reliable=True):
            """明确刺激原外层九字节块，不复用待测 Rust 编码器生成输入。"""
            if reliable:payload=struct.pack('<H',len(payload))+payload
            return list(struct.pack('<BIHBB',1 if reliable else 2,sequence,len(payload),1,0)+payload)
        events=[dict(type='receive',slot=1,bytes=data(1,b'b')),dict(type='receive',slot=1,bytes=data(0,b'a')),
                dict(type='receive',slot=1,bytes=data(0,b'a')),dict(type='receive',slot=1,bytes=data(3,b'new',False)),dict(type='receive',slot=1,bytes=data(2,b'old',False)),
                dict(type='send',slot=1,bytes=[7],now=0),dict(type='update',now=60),dict(type='update',now=61),dict(type='update',now=661),dict(type='update',now=662),
                dict(type='receive',slot=1,bytes=list(struct.pack('<BBIBB',0,1,1,0,0))),dict(type='remove',slot=1),dict(type='register',slot=1),dict(type='receive',slot=1,bytes=data(0,b'again'))]
        trace=probe([dict(op='core',local=0,peers=[1],events=events)])[0]['trace']
        self.assertEqual(trace[0]['deliveries'],[]);self.assertEqual(trace[1]['deliveries'],[[1,[97]],[1,[98]]]);self.assertEqual(trace[2]['deliveries'],[])
        self.assertEqual(trace[3]['deliveries'],[[1,list(b'new')]]);self.assertEqual(trace[4]['deliveries'],[])
        self.assertEqual(trace[6]['result']['value'],[]);self.assertEqual(len(trace[7]['result']['value']),1)
        self.assertEqual(trace[8]['result']['value'],[]);self.assertEqual(len(trace[9]['result']['value']),1);self.assertEqual(trace[10]['pending'],0)
        self.assertEqual(trace[-1]['deliveries'],[[1,list(b'again')]])

    def test_malformed_block_does_not_consume_sequence(self):
        """坏长度和错误来源槽位均拒绝，随后同序号的有效数据仍能交付。"""
        bad=list(struct.pack('<BIHBB',1,0,3,1,0)+b'\x10\0x')
        good=list(struct.pack('<BIHBB',1,0,3,1,0)+b'\1\0x')
        foreign=good.copy();foreign[7]=2
        events=[dict(type='receive',slot=1,bytes=bad),dict(type='receive',slot=1,bytes=foreign),dict(type='receive',slot=1,bytes=good)]
        trace=probe([dict(op='core',local=0,peers=[1],events=events)])[0]['trace']
        self.assertIn('error',trace[0]['result']);self.assertIn('error',trace[1]['result']);self.assertEqual(trace[2]['deliveries'],[[1,[120]]])

    def test_native_resend_clock_and_ack_piggyback(self):
        """严格六百毫秒边界、计时器回绕和新包捎带旧包的时钟刷新。"""
        native=OriginalNudp();cases=[];expected=[]
        for sent,now in [(61,661),(61,662),(500,1100),(500,1101),(0xfffffff0,0xfffffff1),(0xfffffff0,0x100),(0xfffffff0,0x258)]:
            expected.append(native.resend_due(sent,now))
            cases.append(dict(op='core',local=0,peers=[1],events=[dict(type='send',slot=1,bytes=[7],now=sent),dict(type='update',now=sent),dict(type='update',now=now)]))
        for actual,expected in zip(probe(cases),expected):self.assertEqual(bool(actual['trace'][-1]['result']['value']),expected)
        received=struct.pack('<BIHBB',1,0,3,1,0)+b'\1\0b'
        events=[dict(type='receive',slot=1,bytes=list(received)),dict(type='send',slot=1,bytes=[7],now=60),dict(type='update',now=61),dict(type='send',slot=1,bytes=[8],now=90),dict(type='update',now=122),dict(type='update',now=722),dict(type='update',now=723)]
        trace=probe([dict(op='core',local=0,peers=[1],events=events)])[0]['trace']
        ack=native.ack(0,1,[])
        expected=ack+native.block(True,1,0,0,b'\1\0\x08')+native.block(True,0,0,0,b'\1\0\x07')
        self.assertEqual(bytes(trace[4]['result']['value'][0][1]),expected)
        self.assertEqual(trace[5]['result']['value'],[])
        self.assertEqual(bytes(trace[6]['result']['value'][0][1]),ack+native.block(True,0,0,0,b'\1\0\x07'))

    def test_native_mtu_aggregation_boundaries(self):
        """原聚合上限不计新消息的二字节头；双方 MTU 下限以及 1024 封顶均走实际队列。"""
        native=OriginalNudp();cases=[];expected=[]
        for mtu in [740,750,768,1024,1280,1472]:
            limit=min(mtu,1024)
            for length in [limit-3,limit-2,limit-1,limit]:
                first=b'a'*length;second=b'z'
                admitted=native.aggregate(mtu,[first,second]);flushed=not admitted[1][0]
                events=[dict(type='mtu',slot=1,mtu=mtu),dict(type='send',slot=1,bytes=list(first)),dict(type='send',slot=1,bytes=list(second)),dict(type='update',now=61)]
                cases.append(dict(op='core',local=0,peers=[1],events=events));expected.append((admitted,flushed))
        for actual,(admitted,flushed) in zip(probe(cases),expected):
            trace=actual['trace'];self.assertEqual(bool(trace[2]['result']['value']),flushed)
            packets=trace[2]['result']['value'] if flushed else trace[3]['result']['value']
            # 首次发出的块无旧包捎带，正文须等于原聚合结果。
            packet=bytes(packets[0] if flushed else packets[0][1])
            self.assertEqual(packet[9:],admitted[0][1] if flushed else admitted[1][1])


if __name__=='__main__':unittest.main()
