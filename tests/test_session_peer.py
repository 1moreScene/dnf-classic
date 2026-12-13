"""独立原字节对端经真实中继更新正式 CharacterFlow 的 HP/MP。"""
from contextlib import closing,contextmanager
import json
import select
import socket
import struct
import threading
import unittest
from cryptography.hazmat.primitives.ciphers import Cipher,algorithms,modes
import test_characters as characters
import test_character_session as sessions
from test_session_status import frame
from reference_nudp_exe import OriginalNudp


@contextmanager
def peer_updates(address):
    """第二账号保有频道授权；代理仅给测试客户端送原成员通知，HP/MP 走实际中继。"""
    remote=characters.Peer(address,login=False)
    remote.send(0);remote.send(1,b'\0\0'+characters.wire_string('peer-test')+characters.wire_string(characters.FIXTURE_PASSWORD))
    login=remote.receive()[2];remote_account=struct.unpack_from('<I',login,6)[0]
    length=struct.unpack_from('<I',login,10)[0];host=login[14:14+length].decode('ascii');port=struct.unpack_from('<I',login,14+length)[0]
    remote.roster();remote.send(4,b'\0');remote_actor=struct.unpack_from('<H',remote.receive()[2],9)[0];remote.read_player_sync()
    transport=remote.relay((host,port))
    transport.sendall(struct.pack('<HHII',0,12,remote_account,remote_account))
    stopped=threading.Event();connections=[remote.sock,transport];errors=[];observed=[]
    native=OriginalNudp()
    with closing(socket.socket()) as listener,closing(socket.socket(socket.AF_INET,socket.SOCK_DGRAM)) as sink:
        sink.bind(('127.0.0.1',0));listener.bind(('127.0.0.1',0));listener.listen();listener.settimeout(5)

        def relay():
            """频道只安装拓扑；对端编码由原 EXE 执行，生产客户端负责全部接收消费者。"""
            try:
                client,server=characters.tls_proxy(listener,address);connections.extend([client,server])
                channel_in=bytearray();channel_out=bytearray();peer_in=bytearray();local_login=None;local_actor=None;registration=None;published=False;sent=False;sequence=0

                def send_peer(blocks):
                    """原十二字节中继头，注册账号不能替换为游戏 actor_id。"""
                    transport.sendall(struct.pack('<HHII',1,12+len(blocks),remote_account,struct.unpack_from('<I',local_login,6)[0])+blocks)

                while not stopped.is_set():
                    for connection in select.select([client,server,transport],[],[],0.1)[0]:
                        raw=connection.recv(65536)
                        if not raw:return
                        if connection is client:
                            server.sendall(raw);channel_in.extend(raw)
                            while len(channel_in)>=13:
                                _,opcode,size=struct.unpack_from('<BHI',channel_in)
                                if len(channel_in)<size:break
                                command=bytes(channel_in[:size]);del channel_in[:size]
                                if opcode==2:
                                    cipher=Cipher(algorithms.AES(characters.key()),modes.ECB()).decryptor();registration=cipher.update(command[13:])+cipher.finalize()
                        elif connection is server:
                            channel_out.extend(raw)
                            while len(channel_out)>=7:
                                kind,opcode,size=struct.unpack_from('<BHI',channel_out)
                                if len(channel_out)<size:break
                                packet=bytes(channel_out[:size]);del channel_out[:size]
                                body=bytes((((byte<<6)|(byte>>2))&255)^0xb5 for byte in packet[7:])
                                if kind==1 and opcode==1:local_login=body
                                if kind==1 and opcode==4:local_actor=struct.unpack_from('<H',body,9)[0]
                                client.sendall(packet)
                        else:
                            peer_in.extend(raw)
                            while len(peer_in)>=4:
                                kind,size,source,target=struct.unpack_from('<HHII',peer_in) if len(peer_in)>=12 else (0,0,0,0)
                                if not size or len(peer_in)<size:break
                                blocks=bytes(peer_in[12:size]);del peer_in[:size]
                                assert kind==3 and target==remote_account
                                at=0
                                while at<len(blocks):
                                    block_type=blocks[at]
                                    if block_type==0:
                                        count=blocks[at+6];at+=8+count//8;continue
                                    block_sequence,length,sender,tag=struct.unpack_from('<IHBB',blocks,at+1);payload=blocks[at+9:at+9+length];at+=9+length
                                    assert sender==0
                                    messages=[]
                                    if block_type==1:
                                        send_peer(native.ack(1,block_sequence+1,[]));offset=0
                                        while offset<len(payload):
                                            count=struct.unpack_from('<H',payload,offset)[0];offset+=2;messages.append(payload[offset:offset+count]);offset+=count
                                    else:messages=[payload]
                                    for message in messages:
                                        opcode=struct.unpack_from('<H',message,1)[0]
                                        body=bytes((((byte<<3)|(byte>>5))&255)^4 for byte in message[7:]);observed.append(opcode)
                                        if opcode!=0:continue
                                        if body[1]==0:
                                            response=native.message(0,0,bytes([1,1,body[2]]))
                                            send_peer(native.block(False,sequence,1,0,response));sequence+=1
                                        elif body[1]==2 and not sent:
                                            hp=native.message(1,12,struct.pack('<HHii',0x111,local_actor,70,1))
                                            mp=native.message(1,13,struct.pack('<HHi',0x111,local_actor,20))
                                            payload=struct.pack('<H',len(hp))+hp+struct.pack('<H',len(mp))+mp
                                            send_peer(native.block(True,0,1,0,payload));sent=True
                    if not published and local_login is not None and local_actor is not None and registration is not None:
                        own=struct.pack('<H',local_actor)+registration[1:11]+local_login[6:10]+registration[:1]+registration[11:15]+b'\x64'
                        other=struct.pack('<H',remote_actor)+socket.inet_aton('127.0.0.1')*2+struct.pack('>H',sink.getsockname()[1])+struct.pack('<I',remote_account)+b'\1'+struct.pack('<I',742)+b'\x64'
                        members=struct.pack('<HHB',1,1,2)+b''.join(struct.pack('<HB',actor,1 if actor!=65535 else 255) for actor in [local_actor,remote_actor,65535,65535])+b'\0'
                        client.sendall(frame(11,b'\2'+own+other)+frame(9,members));published=True
            except Exception as error:
                if not stopped.is_set():errors.append(error)

        worker=threading.Thread(target=relay,daemon=True);worker.start()
        try:yield listener.getsockname(),observed
        finally:
            stopped.set()
            for connection in connections:connection.close()
            worker.join(timeout=10);assert not worker.is_alive();assert not errors,errors


class SessionPeer(unittest.TestCase):
    """真实后台 Network→NUDP→活动对象→HUD/个人信息的完整接线。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer
    ui=characters.CharacterTests.ui
    prepare=sessions.CharacterSession.prepare

    def test_live_peer_updates_formal_hud(self):
        """控制端收到原机器码生成的 HP/MP 通知后，不回送、不回满，窗口读取同一活动状态。"""
        self.prepare();original=self.address
        with peer_updates(original) as (proxy,observed):
            self.address=proxy
            try:
                report,_=self.ui([dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server'),dict(type='wait_status',hp=70,mp=20),dict(type='key',key='M'),dict(type='checkpoint',name='received'),dict(type='key',key='M'),dict(type='key',key='M'),dict(type='checkpoint',name='reopened')],'live-peer-status')
            finally:self.address=original
        point=report['checkpoints']['received'];status=point['game_ui']['status']
        self.assertEqual((status['hp']['value'],status['mp']['value']),(70,20));self.assertEqual(status,point['active_character']['status'])
        self.assertEqual(report['checkpoints']['reopened']['game_ui']['status'],status)
        states=dict(zip(point['control_names'],point['ui']['states']))
        self.assertTrue(states['personal:attribute-value:0']['text'].startswith('70/'));self.assertTrue(states['personal:attribute-value:1']['text'].startswith('20/'))
        self.assertTrue(observed and set(observed)=={0},observed)
        output=characters.ROOT/'artifacts/character-session';output.mkdir(parents=True,exist_ok=True)
        (output/'formal-peer.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':unittest.main()
