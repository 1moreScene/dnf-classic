"""真实 CharacterFlow 的后续频道通知、动态属性、成长与 HUD/个人信息状态归属。"""
from contextlib import closing,contextmanager
import json
import select
import socket
import struct
import threading
import time
import unittest
from cryptography.hazmat.primitives.ciphers import Cipher,algorithms,modes
import test_characters as characters


def frame(opcode,body):
    """独立构造原频道通知，只用于测试拥有的透明代理。"""
    encoded=bytes((((byte^0xb5)>>6)|((byte^0xb5)<<2))&255 for byte in body+bytes(4))
    return struct.pack('<BHI',0,opcode,7+len(encoded))+encoded


@contextmanager
def updates_after_movement(address):
    """初次入场原样转发，后续移动触发本机详情与成长通知，并故意切开 TCP 帧。"""
    stop=threading.Event();connections=[];errors=[];sent=[]
    with closing(socket.socket()) as listener:
        listener.bind(('127.0.0.1',0));listener.listen();listener.settimeout(5)

        def relay():
            """只观察完整双向线帧；数值更新来自后续 USERINFO1，绝不改 UI 检查点。"""
            try:
                client,server=characters.tls_proxy(listener,address);connections.extend([client,server])
                upstream=bytearray();downstream=bytearray();details=None;progress=None;movements=0
                while not stop.is_set():
                    ready,_,_=select.select([client,server],[],[],0.1)
                    for connection in ready:
                        raw=connection.recv(65536)
                        if not raw:return
                        if connection is client:
                            server.sendall(raw);upstream.extend(raw)
                            while len(upstream)>=13:
                                kind,opcode,size=struct.unpack_from('<BHI',upstream)
                                if len(upstream)<size:break
                                command=bytes(upstream[:size]);del upstream[:size]
                                if opcode!=37:continue
                                movements+=1
                                if movements!=2:continue
                                assert details is not None and progress is not None
                                cipher=Cipher(algorithms.AES(characters.key()),modes.ECB()).decryptor()
                                position=cipher.update(command[13:])+cipher.finalize();assert len(position)==16
                                changed=bytearray(details)
                                struct.pack_into('<I',changed,13,10000);struct.pack_into('<I',changed,17,20000)
                                struct.pack_into('<H',changed,21,3450);struct.pack_into('<I',changed,13+0x42,22220)
                                growth=bytes([5])+progress[1:]
                                packet=frame(37,growth)+frame(2,changed)
                                for first,last in [(0,3),(3,8),(8,17),(17,len(packet))]:
                                    client.sendall(packet[first:last]);time.sleep(0.01)
                                sent.append(dict(details=list(changed),progress=list(growth)))
                        else:
                            downstream.extend(raw)
                            while len(downstream)>=7:
                                kind,opcode,size=struct.unpack_from('<BHI',downstream)
                                if len(downstream)<size:break
                                packet=bytes(downstream[:size]);del downstream[:size]
                                body=bytes((((byte<<6)|(byte>>2))&255)^0xb5 for byte in packet[7:])
                                if kind==0:
                                    assert body[-4:]==bytes(4);body=body[:-4]
                                    if opcode==2 and body[0]==1:details=body
                                    if opcode==37:progress=body
                                client.sendall(packet)
            except Exception as error:
                if not stop.is_set():errors.append(error)

        worker=threading.Thread(target=relay,daemon=True);worker.start()
        try:yield listener.getsockname(),sent
        finally:
            stop.set()
            for connection in connections:connection.close()
            worker.join(timeout=10)
            assert not worker.is_alive(),'dynamic notification proxy did not stop'
            assert not errors,errors


class SessionStatus(unittest.TestCase):
    """正式界面不持有状态副本，重建窗口、成长重算和角色切换都验证实际数据。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer
    ui=characters.CharacterTests.ui

    def test_live_details_growth_consumers_and_reentry(self):
        """真实 TCP 后续通知刷新活动消费者；当前 HP/MP 不回满，关闭重开只创建窗口。"""
        peer=self.peer();peer.roster();peer.create('状态甲');peer.close()
        events=[dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='checkpoint',name='entry'),
                dict(type='key_state',key='ArrowRight',down=True),dict(type='tick',milliseconds=100),dict(type='key_state',key='ArrowRight',down=False),
                dict(type='wait_status',tag='[physical attack]',value=345,level=5),dict(type='key',key='M'),dict(type='checkpoint',name='updated'),
                dict(type='key',key='M'),dict(type='key',key='M'),dict(type='checkpoint',name='reopened'),dict(type='key',key='Escape'),dict(type='key',key='Escape'),
                dict(type='wait_server'),dict(type='checkpoint',name='returned'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='checkpoint',name='reentered')]
        original=self.address
        with updates_after_movement(original) as (proxy,sent):
            self.address=proxy
            try:report,_=self.ui(events,'dynamic-session')
            finally:self.address=original
        self.assertEqual(len(sent),1)
        points=report['checkpoints'];entry=points['entry'];updated=points['updated'];status=updated['game_ui']['status']
        self.assertEqual(status,updated['active_character']['status'])
        self.assertEqual(status['attributes']['level'],5)
        self.assertEqual(updated['active_character']['movement_speed'],2222)
        self.assertEqual(status['attributes']['values']['[physical attack]']['base'],345)
        self.assertEqual(status['attributes']['values']['[hp max]']['base'],1000)
        self.assertEqual(status['attributes']['values']['[mp max]']['base'],2000)
        self.assertEqual(status['hp']['value'],entry['game_ui']['status']['hp']['value'])
        self.assertEqual(status['mp']['value'],entry['game_ui']['status']['mp']['value'])
        states=dict(zip(updated['control_names'],updated['ui']['states']))
        self.assertEqual(states['personal:attribute-value:0']['text'],f'{status["hp"]["value"]}/1000')
        self.assertEqual(states['personal:attribute-value:1']['text'],f'{status["mp"]["value"]}/2000')
        self.assertEqual(states['personal:attribute-value:2']['text'],'345')
        self.assertEqual(points['reopened']['game_ui']['status'],status)
        self.assertIsNone(points['returned']['active_character']);self.assertIsNone(points['returned']['game_ui']['status'])
        self.assertEqual(points['reentered']['game_ui']['status'],entry['game_ui']['status'])
        output=characters.ROOT/'artifacts/character-session';output.mkdir(parents=True,exist_ok=True)
        (output/'formal-session.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':unittest.main()
