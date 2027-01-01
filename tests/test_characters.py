"""用独立 Python 协议、MySQL 及像素读取器验证角色页面与真实 Rust 服务端。"""
from __future__ import annotations
from functools import cache
import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import mysql_database
import pymysql
import struct
import subprocess
import tempfile
import time
import unittest
from contextlib import closing
from cryptography.hazmat.primitives.ciphers import Cipher,algorithms,modes
from test_ui_runtime import png
from reference_characters import Reference, region
from viewport import HEIGHT, INSET, SIZE, UI_WIDTH, check_frame
from cryptography.hazmat.primitives import serialization

# 仅使用本次测试进程临时生成的密钥，不读取开发目录和部署证书。
FIXTURE_PASSWORD = secrets.token_hex(16)
_TLS = tempfile.TemporaryDirectory(prefix='dnf-test-tls-')
TLS_DIR = Path(_TLS.name)
os.environ['DNF_DEV_TLS_DIR'] = _TLS.name
os.environ['DNF_SERVER_LOG_DIR'] = str(TLS_DIR/'logs')
for setting in ('DNF_TLS_CA', 'DNF_TLS_CERT', 'DNF_TLS_KEY'):
    os.environ.pop(setting, None)


@cache
def pvf_digest():
    """独立计算实际发行文件摘要，多个连接共用，避免每个机器人反复读盘。"""
    with (ROOT/'dnf-client/Script.pvf').open('rb') as archive:
        return hashlib.file_digest(archive, 'sha256').digest()


def tls_exact(sock, count):
    """按协议字段长度读取，截断挑战、结果和票据都不得继续。"""
    result = bytearray()
    while len(result) < count:
        chunk = sock.recv(count - len(result))
        if not chunk:
            raise EOFError('incomplete TLS channel handshake')
        result.extend(chunk)
    return bytes(result)


def tls_connect(address, role='dnf-channel/2', timeout=5):
    """用独立 OpenSSL 栈验证测试服务的证书、地址和 TLS 应用协议。"""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.set_alpn_protocols([role])
    ctx.load_verify_locations(cadata=ssl.DER_cert_to_PEM_cert((TLS_DIR/'server.der').read_bytes()))
    sock = ctx.wrap_socket(socket.create_connection(address, timeout), server_hostname=address[0])
    assert sock.selected_alpn_protocol() == role
    return sock


def tls_proxy(listener, address):
    """隔离测试的两段 TLS 逐字段透传 PVF 握手和票据，再处理原始游戏帧。"""
    pem = TLS_DIR/'fixture.pem'
    key = serialization.load_der_private_key((TLS_DIR/'server.key.der').read_bytes(), password=None)
    pem.write_bytes(ssl.DER_cert_to_PEM_cert((TLS_DIR/'server.der').read_bytes()).encode()
                    + key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
                                        serialization.NoEncryption()))
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_3
    ctx.set_alpn_protocols(['dnf-channel/2'])
    ctx.load_cert_chain(str(pem))
    ctx.num_tickets = 0
    client = ctx.wrap_socket(listener.accept()[0], server_side=True)
    server = tls_connect(address)
    client.sendall(tls_exact(server, 32))
    server.sendall(tls_exact(client, 32))
    status = tls_exact(server, 1)
    client.sendall(status)
    if status == b'\x01':
        client.sendall(tls_exact(server, 32))
    return client, server

ROOT=Path(__file__).resolve().parents[1]
SERVER=Path(os.environ.get('DNF_TEST_SERVER',ROOT/'target/debug'/('dnf-server.exe' if os.name=='nt' else 'dnf-server')))
CLIENT=Path(os.environ.get('DNF_TEST_CLIENT',ROOT/'target/debug'/('dnf-client.exe' if os.name=='nt' else 'dnf-client')))


def key():
    """按参考服务端静态表独立派生客户端零号会话密钥。"""
    strings=[b'0214799992158780',b'1214670882044781',b'2214528773140782',b'3214398662149783',b'4214278552191784',b'5219178442142785',b'6214978332143986',b'7314078222145287',b'8204478112146708',b'9215878002147999',b'0214238552191784',b'8219148442132785',b'7214928332123986',b'6314018222115287',b'1204488112196708',b'2215898002167999']
    offsets=[9,40,71,102,133,164,195,226,257,288,325,356,387,418,449,480]
    additions=[5,2,4,2,0,7,2,6,3,2,2,0,7,2,6,3]
    return bytes(((strings[o//32][o%32] if o%32<16 else 0)+a)&255 for o,a in zip(offsets,additions))


def wire_string(text):
    """独立构造中文客户端四字节长度字符串。"""
    raw=text.encode('gbk')
    return struct.pack('<I',len(raw))+raw


WELCOME = (ROOT/'config/welcome.str').read_text(encoding='utf-8-sig').rstrip('\r\n')
WELCOME_FRAME = (0, 12, bytes(3) + wire_string(WELCOME))


class Peer:
    """独立 Python 客户端，不调用 Rust 编解码器。"""
    def __init__(self,address,login=True):
        """连接测试实例并读取两个频道握手通知。"""
        self.sock=tls_connect(address)
        self.sock.settimeout(float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '5')))
        self.sequence=0
        self.auction_results = []
        self.sock.sendall(hmac.digest(pvf_digest(), self.exact(32), 'sha256'))
        assert self.exact(1) == b'\x01'
        self.ticket=self.exact(32)
        initial=self.receive();assert initial[:2]==(0,1);self.channel_info=initial[2]
        assert self.receive()==(0,0,b'KRDNF60-LOCAL123')
        if login:
            self.send(0)
            self.send(1,b'\0\0'+wire_string('test')+wire_string(FIXTURE_PASSWORD))
            reply=self.receive();assert reply[:2]==(1,1) and reply[2][:6]==bytes([1,0,4,2,1,0])
            self.login_info=reply[2]
            assert struct.unpack_from('<I',self.login_info,6)[0]>0
            host_length=struct.unpack_from('<I',self.login_info,10)[0]
            assert len(self.login_info)==14+host_length+16 and self.login_info[-8:]==bytes(8)

    def relay(self, address, ticket=None):
        """在验证中继身份后提交本频道的独立票据。"""
        sock=tls_connect(address, 'dnf-relay/1')
        sock.sendall(self.ticket if ticket is None else ticket)
        return sock

    def exact(self,count):
        """接收精确长度，EOF 与超时始终视为失败。"""
        return tls_exact(self.sock, count)

    def send(self,opcode,body=b''):
        """采用 OpenSSL AES 实现发送原生十三字节头命令。"""
        padded=body+bytes((-len(body))%16)
        cipher=Cipher(algorithms.AES(key()),modes.ECB()).encryptor()
        body=cipher.update(padded)+cipher.finalize()
        raw=struct.pack('<BHIIH',1,opcode,13+len(body),0,self.sequence&65535)+body
        self.sock.sendall(raw)
        self.sequence+=1

    def receive(self):
        """单独核对入城服务开关，保留后续业务通知的严格顺序。"""
        frame = self.receive_frame()
        while frame[:2] == (0, 181):
            # 436E80 的拍卖结算通知可能早于下一条同步应答。
            result = struct.unpack('<BIh', frame[2])
            assert result[0] <= 5 and result[1] and result[2] >= 0
            self.auction_results.append(result)
            frame = self.receive_frame()
        if frame[:2] == (0, 56):
            # 4306BA 的首次入城好友表有独立的 42 字节行，不能吞掉决斗场同号命令。
            self.friend_list = frame[2]
            assert self.friend_list[0] <= 32 and len(self.friend_list) == 1 + 42 * self.friend_list[0]
            frame = self.receive_frame()
        if frame[:2] == (0, 197):
            assert frame[2] in (b'\x00', b'\x01')
            self.auction_service = frame[2] == b'\x01'
            frame = self.receive_frame()
        if frame[:2] == (0, 87):
            # 普通频道的完整战场列表。增量及入座通知仍由战场回归按顺序读取。
            self.war_rooms = frame[2]
            assert len(self.war_rooms) == 2 + 32 * struct.unpack_from('<H', self.war_rooms)[0]
            frame = self.receive_frame()
        if frame == (0, 84, b'\x00'):
            # 区域名册结束前的空个人商店列表，非空列表交给商店回归逐字段校验。
            self.private_store_list = frame[2]
            frame = self.receive_frame()
            assert frame[:2] == (0, 24)
        return frame

    def receive_frame(self):
        """独立核对服务端帧头、旋转异或和通知零尾部。"""
        kind,opcode,size=struct.unpack('<BHI',self.exact(7))
        assert 7<=size<=4*1024*1024
        body=bytes((((b<<6)|(b>>2))&255)^0xb5 for b in self.exact(size-7))
        if kind==0:
            assert body[-4:]==bytes(4)
            body=body[:-4]
        return kind,opcode,body

    def read_player_sync(self):
        """严格消费选择成功后的背包、本机身份、进度、详情和第一棵技能树。"""
        packets=[]
        self.creature_list = None
        for space in [0,1,2,7]:
            kind,opcode,body=self.receive()
            if space == 0 and (kind, opcode) == (0, 105):
                self.creature_list = body
                kind,opcode,body=self.receive()
            assert (kind,opcode,body[0])==(0,13,space)
            packets.append((opcode,body))
        kind,opcode,body=self.receive();assert (kind,opcode,body[0])==(0,2,0);packets.append((opcode,body))
        kind,opcode,body=self.receive();assert (kind,opcode,len(body))==(0,37,23);packets.append((opcode,body))
        kind,opcode,body=self.receive();assert (kind,opcode,body[0])==(0,2,1);packets.append((opcode,body))
        kind,opcode,body=self.receive();assert (kind,opcode)==(0,19)
        assert len(body)==4+3*body[2]+3*body[3+3*body[2]]
        packets.append((opcode,body))
        if packets[5][1][0] >= 20:
            # 赠礼系统开放后先收完整好感度表，再收全局心情。
            self.npc_favor, self.npc_mood = {}, {}
            for code, fmt, target in [(208,'<HH',self.npc_favor),(209,'<HB',self.npc_mood)]:
                kind,opcode,body=self.receive()
                assert (kind,opcode)==(0,code)
                target.update(struct.iter_unpack(fmt,body[2:]))
                assert len(target)==struct.unpack_from('<H',body)[0]==38
        return packets

    def change_channel(self, number):
        """切换成功时核对新的票据、频道名、编号和 LOGIN_OK。"""
        self.send(65534, bytes([number]))
        kind, op, data = self.receive()
        assert (kind, op, len(data), data[0]) == (1, 65534, 33, 1)
        assert self.ticket != data[1:]
        self.ticket = data[1:]
        kind, op, self.channel_info = self.receive()
        assert (kind, op) == (0, 1)
        end = 20 + struct.unpack_from('<I', self.channel_info, 16)[0]
        assert self.channel_info[end+8:end+10] == bytes([0, number])
        kind, op, self.login_info = self.receive()
        assert (kind, op, self.login_info[0]) == (1, 1, 1)
        return self.channel_info[20:end].decode('gbk')

    def roster(self):
        """主动请求列表，核对每条十四字节外观记录及十二字节尾部。"""
        self.send(8,b'\0\0\2')
        roster = self.read_roster()
        kind, opcode, self.options = self.receive()
        assert (kind, opcode, len(self.options)) == (0, 187, 222)
        return roster

    def read_roster(self):
        """按实际线字段解码角色列表，确保全部正文被消耗。"""
        kind,opcode,body=self.receive()
        assert (kind,opcode,body[0])==(0,2,2)
        count=struct.unpack_from('<H',body,1)[0]
        at=3
        result=[]
        for _ in range(count):
            slot,length=struct.unpack_from('<HI',body,at)
            at+=6
            name=body[at:at+length].decode('gbk')
            at+=length
            job,growth,level,pvp,unknown,looks=body[at:at+6]
            at+=6
            appearance=[]
            for _ in range(looks):
                appearance.append(struct.unpack_from('<BIBII',body,at))
                at+=14
            tail=body[at:at+12]
            at+=12
            assert tail==bytes([0,0,0,0,0,1,0,0,0,0,0,0])
            result.append(dict(slot=slot,name=name,job=job,level=level,appearance=appearance))
        assert at==len(body)
        return result

    def create(self,name,job=0):
        """创建成功后消费服务端推送列表，失败保留原列表。"""
        self.send(5,bytes([job])+wire_string(name))
        reply=self.receive()
        assert reply[:2]==(1,5)
        return reply[2],self.read_roster() if reply[2]==b'\1' else None

    def close(self):
        """仅释放测试自己创建的连接。"""
        self.sock.close()


def register_fixture(address):
    """为角色测试显式注册临时账号，避免产品代码内置测试凭据。"""
    with closing(Peer(address, False)) as peer:
        peer.send(0)
        peer.send(0xffff, bytes(2) + wire_string('test') + wire_string(FIXTURE_PASSWORD))
        assert peer.receive() == (1, 0xffff, bytes([1]))


class CharacterTests(unittest.TestCase):
    """覆盖真实 TCP 服务、数据持久化和两页实际公共输入路径。"""
    @classmethod
    def setUpClass(cls):
        """要求先构建程序与本地素材，不在测试中下载或修改素材。"""
        if not SERVER.exists() or not CLIENT.exists():
            raise unittest.SkipTest('build Rust client and server first')

    def setUp(self):
        """在工作区内创建独占临时数据库，检查清理边界后启动测试实例。"""
        folder=ROOT/'artifacts/characters'
        folder.mkdir(parents=True,exist_ok=True)
        self.temp=tempfile.TemporaryDirectory(prefix='session-',dir=folder)
        self.root=Path(self.temp.name).resolve()
        assert self.root.is_relative_to(folder.resolve())
        self.peers=[]
        self.process=None
        # setUp 抛错时 unittest 不会调用 tearDown，必须先释放服务端持有的数据库。
        try:
            # 既有加载校验固定了初始物品槽。验证每日发放时显式使用未领过的角色。
            mysql_database.setup(self, tutorial_completed=not getattr(self, 'opening', False),
                                 daily_items_claimed=getattr(self, 'daily_items_claimed', True))
            self.start()
            register_fixture(self.address)
        except BaseException:
            CharacterTests.tearDown(self)
            raise

    def start(self, *server_options, cwd=ROOT):
        """监听随机空闲端口，避免接触用户已有游戏服务。"""
        self.process=subprocess.Popen([str(SERVER),'--listen','127.0.0.1:0','--database',str(self.root/'characters.json'),*server_options],cwd=cwd,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf-8')
        ready=json.loads(self.process.stdout.readline())
        host,port=ready['listening'].rsplit(':',1)
        self.address=host,int(port)

    def stop(self):
        """终止并回收当前测试持有的唯一进程。"""
        if self.process:
            self.process.terminate()
            self.process.wait(timeout=10)
            self.process.stdout.close()
            self.process=None

    def tearDown(self):
        """关闭测试连接后回收实例与已检查边界的独占目录。"""
        for peer in self.peers:
            peer.close()
        try:
            self.stop()
        finally:
            if getattr(self, 'mysql', None) is not None:
                self.mysql.close()
                self.mysql = None
            self.temp.cleanup()

    def peer(self,login=True):
        """登记连接所有权，保证失败路径也会清理。"""
        peer=Peer(self.address,login)
        self.peers.append(peer)
        return peer

    def test_create_restart_delete_and_lease(self):
        """验证中文姓名、职业限制、全服重名、重启持久化和角色独占租约。"""
        peer=self.peer()
        self.assertEqual(peer.roster(),[])
        self.assertEqual(peer.create('越界职业',6),(b'\0\2',None))
        for name in ['Bad Name',"Bad'Name",'GM']:
            self.assertEqual(peer.create(name),(b'\0\2',None))
        response,roster=peer.create('阿拉德鬼剑士')
        self.assertEqual(response,b'\1')
        self.assertEqual(roster[0]['name'],'阿拉德鬼剑士')
        self.assertEqual([r[1] for r in roster[0]['appearance']],[39400,40600,41000,41800,42200,27900])
        self.assertEqual(peer.create('阿拉德鬼剑士')[0],b'\0\x12')
        peer.send(4,b'\0')
        selected=peer.receive()
        self.assertEqual(selected[:2],(1,4))
        self.assertEqual(selected[2][0],1)
        self.assertEqual(len(selected[2]),91)
        self.assertEqual(selected[2][83:87],bytes([1,0,1,30]))
        peer.read_player_sync()
        other=self.peer()
        self.assertEqual(len(other.roster()),1)
        other.send(4,b'\0')
        self.assertEqual(other.receive(),(1,4,b'\0\x13'))
        other.send(6,b'\0'+wire_string('阿拉德鬼剑士'))
        self.assertEqual(other.receive(),(1,6,b'\0\x13'))
        peer.send(7)
        self.assertEqual(peer.receive(),(1,7,b'\1\0'))
        other.send(4,b'\0')
        self.assertEqual(other.receive()[2][0],1)
        other.read_player_sync()
        self.stop()
        self.start()
        recovered=self.peer()
        self.assertEqual(recovered.roster(),roster)
        recovered.send(6,b'\0'+wire_string('错误角色名'))
        self.assertEqual(recovered.receive(),(1,6,b'\0\x15'))
        recovered.send(6,b'\0'+wire_string('阿拉德鬼剑士'))
        self.assertEqual(recovered.receive(),(1,6,b'\1'))
        self.assertEqual(recovered.read_roster(),[])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM characters').fetchone()[0],0)
            self.assertTrue(db.execute('SELECT password FROM accounts').fetchone()[0].startswith('$pbkdf2-sha256$'))

    def test_initial_win_points(self):
        """建角立即发放一次胜点和出生技能，重启、旧角色首次选角均不补发。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('新建角色')[0], b'\1')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT win_points FROM character_progress').fetchall(), [(10000,)])
            skills = dict(db.execute('SELECT skill_id,level FROM character_skills'))
            self.assertTrue(skills)
            with db:
                db.execute("INSERT INTO characters(account_id,slot_index,name,job,tutorial_completed) "
                           "SELECT account_id,1,'旧角色',job,1 FROM characters WHERE slot_index=0")
            for slot, balance in [(0, 10000), (1, 0), (0, 9300)]:
                if balance == 9300:
                    with db:
                        db.execute('UPDATE character_progress SET win_points=9300 WHERE win_points=10000')
                    self.stop()
                    self.start()
                    peer = self.peer()
                peer.roster()
                peer.send(4, bytes([slot]))
                self.assertEqual(peer.receive()[2][0], 1)
                frames = peer.read_player_sync()
                self.assertEqual(struct.unpack_from('<I', frames[5][1], 15)[0], balance)
                self.assertEqual(dict(db.execute('SELECT skill_id,character_skills.level FROM character_skills '
                                                'JOIN characters USING(character_id) WHERE slot_index=?', (slot,))), skills)
                peer.send(7)
                self.assertEqual(peer.receive(), (1, 7, b'\1\0'))

    def test_twenty_slots_and_reuse(self):
        """核对二十槽、第五行选角、满员拒建和删除后只复用空槽。"""
        peer=self.peer()
        expected={i:f'Hero{i:02}' for i in range(20)}
        for slot,name in expected.items():
            reply,roster=peer.create(name)
            self.assertEqual(reply,b'\1')
            self.assertEqual([(r['slot'],r['name']) for r in roster],list(expected.items())[:slot+1])
        self.assertEqual(peer.create('Hero20'),(b'\0\2',None))
        self.assertEqual(peer.roster(),roster)
        report,_=self.ui([dict(type='wait_server'),dict(type='pointer',x=579,y=78),
            dict(type='mouse',down=True),dict(type='pointer',x=579,y=230),dict(type='checkpoint',name='dragged'),
            dict(type='pointer',x=620,y=450),dict(type='checkpoint',name='bottom'),
            dict(type='pointer',x=620,y=60),dict(type='mouse',down=False)],'roster-scroll')
        self.assertEqual(report['checkpoints']['dragged']['flow']['scroll'],1)
        bottom=report['checkpoints']['bottom']
        self.assertEqual(bottom['flow']['scroll'],3)
        self.assertIn('character-19',bottom['control_names'])
        self.assertNotIn('character-20',bottom['control_names'])
        self.assertTrue(bottom['ui']['states'][bottom['control_names'].index('create-character')]['disabled'])
        self.assertEqual(report['flow']['scroll'],0)
        report,_=self.ui([dict(type='wait_server'),dict(type='pointer',x=579,y=78),
            dict(type='mouse',down=True),dict(type='pointer',x=579,y=450),dict(type='mouse',down=False),
            dict(type='click',control='character-19'),dict(type='click',control='enter-game'),
            dict(type='wait_server')],'roster-last')
        self.assertEqual(report['flow']['page'],'town')
        self.assertEqual(report['flow']['selected'],19)
        self.assertEqual(report['flow']['characters'][19]['name'],'Hero19')
        peer.send(6,b'\3'+wire_string('Hero03'))
        self.assertEqual(peer.receive(),(1,6,b'\1'))
        del expected[3]
        self.assertEqual([(r['slot'],r['name']) for r in peer.read_roster()],list(expected.items()))
        reply,roster=peer.create('Replacement')
        self.assertEqual(reply,b'\1')
        expected[3]='Replacement'
        self.assertEqual([(r['slot'],r['name']) for r in roster],sorted(expected.items()))
        self.assertEqual(peer.create('Hero20'),(b'\0\2',None))

    def test_reject_unauthenticated_and_malformed(self):
        """未认证写入、无效块填充和超长线帧均不得触及角色表。"""
        peer=self.peer(False)
        peer.send(5,b'\0'+wire_string('Attack'))
        with self.assertRaises((EOFError,ConnectionError)):
            peer.receive()
        other=self.peer()
        other.send(5,b'\0'+wire_string('BadPadding')+b'\1')
        with self.assertRaises((EOFError,ConnectionError)):
            other.receive()
        oversized=self.peer()
        oversized.sock.sendall(struct.pack('<BHIIH',1,5,0xffffffff,0,oversized.sequence))
        with self.assertRaises((EOFError,ConnectionError)):
            oversized.receive()
        self.assertEqual(self.peer().roster(),[])

    def ui(self,commands,name='screen'):
        """执行离屏公共输入回放，并保存可复核像素及业务状态。"""
        events=self.root/(name+'.events.json')
        events.write_text(json.dumps(commands,ensure_ascii=False),encoding='utf-8')
        output=self.root/(name+'.png')
        timeout=float(os.environ.get('DNF_TEST_UI_TIMEOUT', '35'))
        result=subprocess.run([str(CLIENT),'--characters','--account','test','--server',f'{self.address[0]}:{self.address[1]}','--events',str(events),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=timeout,env=dict(os.environ,DNF_PASSWORD=FIXTURE_PASSWORD,DNF_CONFIG_DIR=str(self.root)))
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        check_frame(output)
        for command in commands:
            if command.get('type') == 'checkpoint' and command.get('screenshot'):
                check_frame(ROOT / command['screenshot'])
        return json.loads(result.stdout),output

    def test_job_mysql_restart(self):
        """确认 MySQL 重启后保留主键、位置外键、锁定触发器和删除过的编号。"""
        self.stop()
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db:
            db.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job,level,grow_type,pvp_grade,tutorial_completed,created_at) SELECT 10,account_id,0,'old',0,1,0,0,0,1 FROM accounts LIMIT 1")
            db.execute('INSERT INTO character_area VALUES(10,1,2,3,4,0)')
            db.execute('INSERT INTO character_completed_quests VALUES(10,4414)')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) VALUES(10,0,9,27000,721,35)')
            db.execute('INSERT INTO character_item_locks VALUES(10,0,9,0)')
            db.execute("INSERT INTO characters(character_id,account_id,slot_index,name,job) SELECT 20,account_id,1,'deleted',0 FROM accounts LIMIT 1")
            db.execute('DELETE FROM characters WHERE character_id=20')
            db.commit()
        self.start()
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT version FROM schema_version').fetchone(),(3,))
            self.assertEqual(db.execute('SELECT name,x,y FROM characters JOIN character_area USING(character_id)').fetchall(),[('old',3,4)])
            with self.assertRaises(pymysql.IntegrityError):
                db.execute('INSERT INTO character_area VALUES(20,1,2,3,4,0)')
            self.assertEqual(db.execute('SELECT * FROM character_completed_quests').fetchall(),[(10,4414)])
            with mysql_database.admin(path) as admin, admin.cursor() as cur:
                cur.execute("SELECT COUNT(*) FROM information_schema.triggers WHERE trigger_schema=DATABASE() "
                            "AND trigger_name IN ('protect_locked_item_delete','protect_locked_item_update')")
                self.assertEqual(cur.fetchone(), (2,))
            with self.assertRaisesRegex(pymysql.MySQLError, 'item is locked'):
                db.execute('DELETE FROM character_items WHERE character_id=10 AND space=0 AND slot=9')
            with self.assertRaisesRegex(pymysql.MySQLError, 'item is locked'):
                db.execute('UPDATE character_items SET enhance_type=128 WHERE character_id=10 AND space=0 AND slot=9')
            db.execute("INSERT INTO characters(account_id,slot_index,name,job) SELECT account_id,1,'new',5 FROM accounts LIMIT 1")
            self.assertEqual(db.execute("SELECT character_id FROM characters WHERE name='new'").fetchone(),(21,))
            with self.assertRaises(pymysql.MySQLError) as err:
                db.execute("INSERT INTO characters(account_id,slot_index,name,job) SELECT account_id,2,'invalid',6 FROM accounts LIMIT 1")
            self.assertEqual(err.exception.args[0], 3819)

    def test_all_jobs_create_and_enter(self):
        """点击各职业建立角色，重连后按对应槽位进入私人房间。"""
        def click(name):
            """按控件名经过真实点击和模态输入。"""
            return dict(type='click',control=name)
        wait=dict(type='wait_server')
        for job in range(6):
            # 中途重启测试实例核对持久化，避免同一账号短时间连续登录超过开发频道配额。
            if job==3:
                self.stop()
                self.start()
            with self.subTest(job=job):
                report,_=self.ui([wait,click('create-character'),click(f'job-{job}'),click('confirm-job'),
                    dict(type='commit',text=f'JobTest{job}'),dict(type='key',key='Enter'),wait],f'job{job}')
                self.assertEqual(report['flow']['characters'][job]['job'],job)
                report,_=self.ui([wait,click(f'character-{job}'),click('enter-game'),wait],f'room{job}')
                self.assertEqual(report['flow']['page'],'town')
                self.assertEqual(report['flow']['selected'],job)
                self.assertTrue(any(n.startswith('appearance-') for n in report['control_names']))

    def test_ui_creation_reconnect_selection_and_delete(self):
        """实际鼠标和输入法提交创建鬼剑士，重连后显示分层人物，再选择与删除。"""
        click=lambda name:dict(type='click',control=name)
        commands=[dict(type='wait_server'),click('create-character'),dict(type='checkpoint',name='creation'),click('job-1'),dict(type='checkpoint',name='fighter'),click('job-0'),click('confirm-job'),dict(type='preedit',text='鬼剑',cursor=[6,6]),dict(type='commit',text='鬼剑士测试'),dict(type='key',key='Enter'),dict(type='wait_server')]
        report,output=self.ui(commands,'created')
        self.assertEqual(report['flow']['page'],'select')
        self.assertEqual(report['flow']['characters'][0]['name'],'鬼剑士测试')
        self.assertEqual(report['flow']['characters'][0]['job'],0)
        before=report['checkpoints']['creation']
        after=report['checkpoints']['fighter']
        self.assertEqual(before['flow']['creation_job'],0)
        self.assertEqual(after['flow']['creation_job'],1)
        layers=[s for name,s in zip(report['control_names'],report['ui']['states']) if name.startswith('appearance-')]
        self.assertEqual(len(layers),9)
        self.assertTrue(all(s['animation'] is not None for s in layers))
        channel=report['ui']['states'][report['control_names'].index('choose-channel')]
        self.assertFalse(channel['disabled'])
        self.assertEqual(png(output)[:2], SIZE)
        reference=Reference()
        reference.selection(actor=True)
        self.assertEqual(region(b''.join(png(output)[2]),(56,54,129,147)),region(reference.canvas,(56,54,129,147)))
        frames={region(reference.canvas,(75,70,100,120))}
        for index in range(1,4):
            report,frame=self.ui([dict(type='wait_server'),dict(type='tick',milliseconds=600*index)],f'idle-{index}')
            reference.selection(elapsed=600*index,actor=True)
            actual=b''.join(png(frame)[2])
            self.assertEqual(region(actual,(56,54,129,147)),region(reference.canvas,(56,54,129,147)))
            frames.add(region(actual,(75,70,100,120)))
        self.assertGreater(len(frames),1)
        reconnect,_=self.ui([dict(type='wait_server'),dict(type='key',key='Enter'),dict(type='wait_server')],'selected')
        self.assertEqual(reconnect['flow']['character_session'][0],1)
        final,_=self.ui([dict(type='wait_server'),click('delete-character'),dict(type='text',text='立即删除'),dict(type='key',key='Enter'),dict(type='wait_server')],'deleted')
        self.assertEqual(final['flow']['characters'],[])
        self.assertEqual(final['flow']['modal'],dict(type='notice',message='删除角色成功'))

    def test_delete_confirmation_cancel_and_bound_character(self):
        """错误确认词、预编辑、取消和关闭不能删除，确认只删除弹窗绑定的角色。"""
        self.peer().create('保留角色')
        self.peer().create('删除目标')
        click=lambda name:dict(type='click',control=name)
        checkpoint=lambda name:dict(type='checkpoint',name=name)
        report,_=self.ui([dict(type='wait_server'),click('character-1'),click('delete-character'),
            checkpoint('opened'),dict(type='commit',text='删除目标'),dict(type='key',key='Enter'),
            click('dialog-ok'),checkpoint('wrong'),click('delete-confirmation'),dict(type='key',key='SelectAll'),
            dict(type='key',key='Backspace'),dict(type='preedit',text='立即删除',cursor=[12,12]),
            checkpoint('composing'),dict(type='commit',text='立即删除'),checkpoint('ready'),
            click('dialog-cancel'),checkpoint('cancelled'),click('delete-character'),click('dialog-close'),
            checkpoint('closed'),click('delete-character'),dict(type='text',text='立即删除'),
            click('dialog-ok'),dict(type='wait_server')],'delete-flow')
        states=report['checkpoints']
        for name in ['opened','wrong','composing','ready']:
            self.assertEqual(states[name]['flow']['modal']['type'],'delete',name)
            self.assertEqual(len(states[name]['flow']['characters']),2,name)
        for name,disabled in [('opened',True),('wrong',True),('composing',True),('ready',False)]:
            check=states[name]
            self.assertEqual(check['ui']['states'][check['control_names'].index('dialog-ok')]['disabled'],disabled,name)
        for name in ['cancelled','closed']:
            self.assertIsNone(states[name]['flow']['modal'])
            self.assertEqual(len(states[name]['flow']['characters']),2)
        opened=states['opened']
        self.assertEqual(opened['flow']['modal']['name'],'删除目标')
        editor=opened['ui']['states'][opened['control_names'].index('delete-confirmation')]['editor']
        self.assertEqual(editor['max_units'],10)
        self.assertEqual(editor['pixel_limit'],124)
        self.assertEqual(editor['text'],'')
        self.assertEqual([row['name'] for row in report['flow']['characters']],['保留角色'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT name FROM characters').fetchall(),[('保留角色',)])

    def test_delete_in_use_keeps_roster_and_shows_native_notice(self):
        """服务端拒绝正在使用的角色时，原 690 号提示显示且名单与存档保持完整。"""
        owner=self.peer()
        owner.create('使用中的角色')
        owner.send(4,b'\0')
        self.assertEqual(owner.receive()[2][0],1)
        owner.read_player_sync()
        report,_=self.ui([dict(type='wait_server'),dict(type='click',control='delete-character'),
            dict(type='text',text='立即删除'),dict(type='key',key='Enter'),dict(type='wait_server')],'delete-denied')
        self.assertFalse(report['flow']['pending'])
        self.assertEqual([row['name'] for row in report['flow']['characters']],['使用中的角色'])
        self.assertEqual(report['flow']['modal'],dict(type='notice',message='无法删除正在使用中的角色'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT name FROM characters').fetchall(),[('使用中的角色',)])


class CharacterPixels(unittest.TestCase):
    """独立像素组合验证两页主要区域，不将字体测试等同于全页面官方验收。"""
    @classmethod
    def setUpClass(cls):
        """复用只读原素材解码结果。"""
        cls.reference=Reference()

    def render(self,folder,page,elapsed=0):
        """离线渲染确定帧，不需要服务端，也不操作桌面。"""
        events=folder/'events.json'
        events.write_text(json.dumps([dict(type='tick',milliseconds=elapsed)]),encoding='utf-8')
        output=folder/f'{page}-{elapsed}.png'
        result=subprocess.run([str(CLIENT),'--characters','--offline','--character-page',page,'--events',str(events),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        check_frame(output)
        return json.loads(result.stdout),b''.join(png(output)[2])

    def test_creation_original_art_and_enabled_classes(self):
        """逐像素核对立绘、加法徽标、六张彩色职业头像，检查可用范围。"""
        with tempfile.TemporaryDirectory() as folder:
            report,actual=self.render(Path(folder),'create')
        expected=self.reference.creation()
        sides = [(-INSET, 0, INSET, HEIGHT), (UI_WIDTH, 0, INSET, HEIGHT)]
        for rect in sides+[(0,0,289,390),(320,0,270,97)]+[(33+96*i,390,84,55) for i in range(6)]:
            self.assertEqual(region(actual,rect),region(expected,rect),rect)
        for job in [1,2,3,4,5]:
            self.assertFalse(report['ui']['states'][report['control_names'].index(f'job-{job}')]['disabled'])

    def test_description_wheel_and_continuous_drag(self):
        """在真实页面跨多次重绘拖动、越界往返，检查滚轮范围与模态隔离。"""
        checkpoint=lambda name:dict(type='checkpoint',name=name)
        pointer=lambda x,y:dict(type='pointer',x=x,y=y)
        commands=[checkpoint('initial'),pointer(400,230),dict(type='wheel',lines=-2),checkpoint('wheel'),
            pointer(100,100),dict(type='wheel',lines=-2),checkpoint('outside'),
            pointer(400,230),dict(type='wheel',lines=100),pointer(579,211),dict(type='mouse',down=True),
            pointer(579,232),checkpoint('drag1'),pointer(579,268),checkpoint('drag2'),
            pointer(620,400),checkpoint('bottom'),pointer(620,180),checkpoint('top'),
            dict(type='mouse',down=False),pointer(579,290),checkpoint('released'),
            dict(type='click',control='confirm-job'),pointer(400,230),dict(type='wheel',lines=-3),
            checkpoint('modal'),dict(type='click',control='dialog-cancel'),
            pointer(400,230),dict(type='wheel',lines=-3),checkpoint('resumed'),
            dict(type='click',control='job-1'),checkpoint('job-changed')]
        with tempfile.TemporaryDirectory() as folder:
            source=Path(folder)/'input.json'
            source.write_text(json.dumps(commands),encoding='utf-8')
            result=subprocess.run([str(CLIENT),'--characters','--offline','--character-page','create',
                '--events',str(source),'--inspect'],cwd=ROOT,capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        states=json.loads(result.stdout)['checkpoints']
        modal=states['modal']
        prompt=modal['ui']['states'][modal['control_names'].index('name-prompt')]
        self.assertEqual(prompt['text'],'请输入名字')
        positions={name:check['flow']['description_scroll'] for name,check in states.items()}
        self.assertEqual(positions['wheel'],2)
        self.assertEqual(positions['outside'],2)
        self.assertGreater(positions['drag1'],0)
        self.assertGreater(positions['drag2'],positions['drag1'])
        initial=states['initial']
        maximum=initial['ui']['states'][initial['control_names'].index('description-scroll')]['range_max']
        self.assertEqual(positions['bottom'],maximum)
        for name in ['top','released','modal','job-changed']:
            self.assertEqual(positions[name],0,name)
        self.assertEqual(positions['resumed'],3)
        before=[s['text'] for n,s in zip(initial['control_names'],initial['ui']['states']) if n.startswith('description-') and s['text'] is not None]
        after=states['wheel']
        after=[s['text'] for n,s in zip(after['control_names'],after['ui']['states']) if n.startswith('description-') and s['text'] is not None]
        self.assertEqual(before[2:],after[:-2])

    def test_selection_effects_and_empty_slots(self):
        """逐像素核对空角色面板、八个光圈和六秒周期内四个时刻的原始光效。"""
        with tempfile.TemporaryDirectory() as folder:
            for elapsed in [0,1501,3000,4501]:
                _,actual=self.render(Path(folder),'select',elapsed)
                expected=self.reference.selection(elapsed)
                for rect in [(-INSET,0,INSET,HEIGHT),(50,55,520,345),(UI_WIDTH,0,INSET,HEIGHT)]:
                    self.assertEqual(region(actual,rect),region(expected,rect),(elapsed,rect))


if __name__=='__main__':
    unittest.main()
