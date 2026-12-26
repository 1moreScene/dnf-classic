"""隔离真实服务的 NUDP 中继鉴权、TCP 分帧和 NAT 双端口，不触及用户服务。"""
from contextlib import closing
import socket
import struct
import unittest
import test_characters as characters
import test_character_session as sessions


def relay_endpoint(login):
    """独立读取原 LOGIN_OK 中的账号、主机和中继 TCP 端口。"""
    account=struct.unpack_from('<I',login,6)[0];length=struct.unpack_from('<I',login,10)[0]
    return account,(login[14:14+length].decode('ascii'),struct.unpack_from('<I',login,14+length)[0])


def packet(kind,source,target,body=b''):
    """独立构造原十二字节中继头，正文故意保持不透明。"""
    return struct.pack('<HHII',kind,12+len(body),source,target)+body


def exact(connection,size):
    """半帧必须收齐，EOF 不当作成功或空消息。"""
    result=b''
    while len(result)<size:
        data=connection.recv(size-len(result))
        if not data:raise EOFError('relay disconnected')
        result+=data
    return result


class PeerServices(unittest.TestCase):
    """频道授权和中继生命周期共同覆盖；数字 HP/MP 结算不在中继中实现。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer
    prepare=sessions.CharacterSession.prepare

    def test_relay_fragments_spoof_and_channel_revocation(self):
        """真实两账号先注册，短帧和粘包不串线；伪造来源断开，频道断开撤销授权。"""
        self.prepare();first=self.peer();second=self.peer(False)
        second.send(0);second.send(1,b'\0\0'+characters.wire_string('peer-test')+characters.wire_string(characters.FIXTURE_PASSWORD))
        second_login=second.receive()[2]
        a,address=relay_endpoint(first.login_info);b,_=relay_endpoint(second_login)
        with closing(first.relay(address)) as left,closing(second.relay(address)) as right:
            left.sendall(packet(0,a,a));right.sendall(packet(0,b,b)+packet(1,b,a,b'barrier'))
            self.assertEqual(exact(left,19),packet(3,b,a,b'barrier'))
            wire=packet(1,a,b,b'opaque-native-blocks')
            left.sendall(wire[:5]);right.settimeout(.1)
            with self.assertRaises(socket.timeout):right.recv(1)
            right.settimeout(3);left.sendall(wire[5:]+packet(1,a,b,b'next'))
            self.assertEqual(exact(right,len(wire)+16),packet(3,a,b,b'opaque-native-blocks')+packet(3,a,b,b'next'))
            left.sendall(packet(1,b,b,b'spoof'))
            self.assertEqual(left.recv(1),b'')
            second.close()
            self.assertEqual(right.recv(1),b'')

    def test_relay_rejects_unknown_account_and_malformed_length(self):
        """裸 TCP 注册不能产生频道授权，非法总长度立即关闭独立连接。"""
        peer=self.peer();account,address=relay_endpoint(peer.login_info)
        for raw in [packet(0,0xfffffff0,0xfffffff0),struct.pack('<HH',0,11),packet(0,account,account,b'bad')]:
            with closing(peer.relay(address)) as connection:
                connection.sendall(raw)
                self.assertEqual(connection.recv(1),b'')

    def check_nat(self, body, udp):
        """读取当前频道公布的两端口，验证原请求 1 同端口和 5 交叉端口应答。"""
        at=16
        length=struct.unpack_from('<I',body,at)[0];at+=4+length+14
        count=struct.unpack_from('<I',body,at)[0];at+=4;hosts=[]
        for _ in range(count):
            length=struct.unpack_from('<I',body,at)[0];at+=4;hosts.append(body[at:at+length].decode('ascii'));at+=length
        ports=struct.unpack_from('<II',body,at)
        self.assertEqual(hosts, [self.address[0]])
        udp.bind(('127.0.0.1',0));udp.settimeout(3)
        for request,index in [(1,0),(1,1),(5,0),(5,1)]:
            udp.sendto(bytes([request]),(hosts[0],ports[index]));reply,source=udp.recvfrom(64)
            expected_port=ports[1-index] if request==5 else ports[index]
            self.assertEqual(source,(hosts[0],expected_port))
            self.assertEqual(reply,b'\2'+struct.pack('<IH',0x7f000001,udp.getsockname()[1]))
        return ports

    def test_all_channel_endpoints(self):
        """核对五个频道公布的独立 TCP 中继、UDP 探测地址及换线后的新票据。"""
        peer = self.peer()
        tcp, udp = {self.address}, set()
        for number in (1, 10, 51, 52, 53):
            with self.subTest(channel=number):
                if number != 1:
                    peer.change_channel(number)
                user, address = relay_endpoint(peer.login_info)
                self.assertEqual(address[0], self.address[0])
                tcp.add(address)
                with peer.relay(address) as relay:
                    relay.sendall(packet(0, user, user) + packet(1, user, user, b'check'))
                    expected = packet(3, user, user, b'check')
                    self.assertEqual(exact(relay, len(expected)), expected)
                with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
                    udp.update(self.check_nat(peer.channel_info, probe))
        self.assertEqual((len(tcp), len(udp)), (6, 10))

    def test_nat_same_and_alternate_port_and_set_ip(self):
        """SET_IP 使用同一个实际 UDP 接收端口。"""
        peer = self.peer()
        with closing(socket.socket(socket.AF_INET, socket.SOCK_DGRAM)) as udp:
            self.check_nat(peer.channel_info, udp)
            address=socket.inet_aton('127.0.0.1')
            peer.send(2,b'\1'+address*2+struct.pack('>H',udp.getsockname()[1])+struct.pack('<II',740,0))
            self.assertEqual(peer.receive(),(1,2,b'\1'))


if __name__=='__main__':unittest.main()
