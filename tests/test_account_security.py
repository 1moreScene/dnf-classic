"""只使用独立开发证书、回环端口和临时账号库，验证认证边界。"""
import hashlib
import hmac
import json
import os
import shutil
import socket
import ssl
import subprocess
import time
import unittest

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from datetime import datetime, timedelta, timezone
from ipaddress import ip_address

import test_account as account
import test_characters as characters
from test_peer_services import exact, packet, relay_endpoint


def identity(folder, name):
    """签发仅供本用例使用的独立测试证书，控制受信任根和地址。"""
    key = ec.generate_private_key(ec.SECP256R1())
    issuer = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, name)])
    now = datetime.now(timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(issuer).issuer_name(issuer)
            .public_key(key.public_key()).serial_number(x509.random_serial_number())
            .not_valid_before(now - timedelta(minutes=1)).not_valid_after(now + timedelta(days=1))
            .add_extension(x509.SubjectAlternativeName([x509.IPAddress(ip_address(name))]), False)
            .sign(key, hashes.SHA256()))
    public = folder / (name + '.der')
    private = folder / (name + '.key.der')
    public.write_bytes(cert.public_bytes(serialization.Encoding.DER))
    private.write_bytes(key.private_bytes(serialization.Encoding.DER,
                        serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    return str(public), str(private)


class Security(unittest.TestCase):
    """测试进程只共享当前测试模块的临时信任目录。"""
    setUp = account.AccountTests.setUp
    stop = account.AccountTests.stop
    start = account.AccountTests.start
    tearDown = account.AccountTests.tearDown
    accounts = account.AccountTests.accounts
    request = account.AccountTests.request
    peer = account.AccountTests.peer
    replay = account.AccountTests.replay

    def test_pvf_challenge_before_ticket(self):
        """旧频道协议、错误摘要和跨连接重放均不能得到票据或任何频道帧。"""
        with self.assertRaises((ssl.SSLError, ConnectionError)):
            characters.tls_connect(self.address, 'dnf-channel/1')
        with characters.tls_connect(self.address) as first:
            challenge = exact(first, 32)
            proof = hmac.digest(characters.pvf_digest(), challenge, 'sha256')
            first.sendall(proof[:8])
            first.sendall(proof[8:])
            self.assertEqual(exact(first, 1), b'\x01')
            self.assertEqual(len(exact(first, 32)), 32)
        for replay in (False, True):
            with characters.tls_connect(self.address) as other:
                nonce = exact(other, 32)
                self.assertNotEqual(challenge, nonce)
                other.sendall(proof if replay else hmac.digest(bytes(32), nonce, 'sha256'))
                self.assertEqual(exact(other, 1), b'\x00')
                self.assertEqual(other.recv(1), b'')
        self.assertEqual(self.accounts(), {})
        self.peer(False)

    def test_pvf_snapshot_and_version_notice(self):
        """服务端挂载另一个合法归档，目录和条目未变，注册和登录均触发原版版本提示。"""
        self.stop()
        root = characters.ROOT / 'dnf-client'
        pvf = self.root / 'Script.pvf'
        shutil.copyfile(root / pvf.name, pvf)
        with pvf.open('ab') as file:
            file.write(b'\x00')
        (self.root / 'Strings').mkdir()
        for name in ('etc.txt', 'stackable.txt', 'quest.txt'):
            shutil.copyfile(root/'Strings'/name, self.root/'Strings'/name)
        with pvf.open('rb') as file:
            digest = hashlib.file_digest(file, 'sha256').digest()
        self.assertNotEqual(digest, characters.pvf_digest())
        self.start('--pvf', str(pvf))
        # 服务端已持有内存快照。替换磁盘文件不会改变本次实例接受的版本。
        shutil.copyfile(root / pvf.name, pvf)
        with characters.tls_connect(self.address) as sock:
            sock.sendall(hmac.digest(digest, exact(sock, 32), 'sha256'))
            self.assertEqual(exact(sock, 1), b'\x01')
            self.assertEqual(len(exact(sock, 32)), 32)
        strings = (root/'native/ui-numbered-zh.str').read_text(encoding='gbk').splitlines()
        notice = next(line.split('>', 1)[1] for line in strings if line.startswith('159>'))
        for register in (False, True):
            events = [account.click('open-register')] if register else []
            events += [account.text('PvfTest'), account.TAB, account.text(account.SECRET)]
            if register:
                events += [account.TAB, account.text(account.SECRET)]
            flow = self.replay(events + [account.ENTER, account.WAIT])['flow']
            self.assertFalse(flow['connected'])
            self.assertEqual(flow['page'], 'register' if register else 'login')
            self.assertEqual(flow['modal']['message'], notice)
            self.assertEqual(self.accounts(), {})
        self.stop()
        self.start('--pvf', str(pvf))
        self.assertEqual(self.request(account.REGISTER, 'PvfTest', account.SECRET), b'\x01')
        self.assertEqual(self.request(account.LOGIN, 'PvfTest', account.SECRET)[0], 1)

    def test_tls_required_and_persisted(self):
        """无 TLS 不下发频道通知，开发证书重启保持不变，角色协议在 TLS 内工作。"""
        original = (characters.TLS_DIR/'server.der').read_bytes()
        with socket.create_connection(self.address, timeout=2) as raw:
            raw.sendall(bytes(13))
            response = bytearray()
            try:
                while chunk := raw.recv(64):
                    response.extend(chunk)
                    self.assertLessEqual(len(response), 7)
            except ConnectionResetError:
                pass
            # rustls 可先发送长度为二的致命 TLS Alert 再关闭，绝不能返回频道帧。
            if response:
                self.assertEqual(len(response), 7)
                self.assertEqual(response[0], 21)
                self.assertEqual(response[3:6], bytes([0, 2, 2]))
        self.stop()
        self.start()
        self.assertEqual(original, (characters.TLS_DIR/'server.der').read_bytes())
        peer = self.peer(False)
        self.assertEqual(peer.sock.version(), 'TLSv1.3')
        self.assertEqual(self.accounts(), {})

    def test_citris_channel_start(self):
        """复现参考端 Citris2009Client 构造时的读首包顺序，再在同一端口验证项目的 TLS 接入。"""
        with socket.create_connection(self.address, timeout=15) as peer:
            # Citris60-Server/tests/test_citris60_e2e.py 116…125 先读通知 1、0，在此之前不发送数据。
            try:
                first = peer.recv(7)
            except ConnectionResetError:
                first = b''
            self.assertEqual(first, b'', '客户端等待通知时收到意外的原始频道数据')
        # 该夹具在 PVF 校验后精确读满票据，依次核对通知 1、0。两条连接均不发送登录凭据。
        current = self.peer(False)
        self.assertEqual(current.sock.version(), 'TLSv1.3')
        self.assertEqual(current.sock.selected_alpn_protocol(), 'dnf-channel/2')
        self.assertEqual(len(current.ticket),32)
        self.assertTrue(current.channel_info)

    def test_rust_client_trust(self):
        """真实客户端拒绝陌生证书和受信任但地址不符的证书，正确配置才允许注册。"""
        self.stop()
        right, key = identity(self.root, '127.0.0.1')
        other, other_key = identity(self.root, '127.0.0.2')
        events = self.root/'register.json'
        events.write_text(json.dumps([account.click('open-register'), account.text('Trust'),
            account.TAB, account.text(account.SECRET), account.TAB, account.text(account.SECRET),
            account.ENTER, account.WAIT]), encoding='utf8')
        for cert, private, ca, accepted in [(right, key, other, False),
                                            (other, other_key, other, False),
                                            (right, key, right, True)]:
            with self.subTest(accepted=accepted, ca=ca, cert=cert):
                self.process = subprocess.Popen([str(characters.SERVER), '--listen', '127.0.0.1:0',
                    '--database', str(self.root/'characters.sqlite')], cwd=characters.ROOT,
                    env=dict(os.environ, DNF_TLS_CERT=cert, DNF_TLS_KEY=private),
                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
                endpoint = json.loads(self.process.stdout.readline())['listening']
                result = subprocess.run([str(characters.CLIENT), '--characters', '--server', endpoint,
                    '--events', str(events), '--inspect'], env=dict(os.environ, DNF_TLS_CA=ca),
                    cwd=characters.ROOT, capture_output=True, timeout=30)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertNotIn(account.SECRET.encode(), result.stdout + result.stderr)
                self.assertEqual(set(self.accounts()), {'Trust'} if accepted else set())
                self.stop()

    def test_pending_released(self):
        """待认证名额有界，释放后新握手恢复。"""
        pending = [self.peer(False) for _ in range(8)]
        with self.assertRaises((ssl.SSLError, ConnectionError)):
            characters.tls_connect(self.address)
        pending.pop().close()
        deadline = time.monotonic() + 3
        while True:
            try:
                self.peer(False)
                break
            except (ssl.SSLError, ConnectionError):
                if time.monotonic() >= deadline:
                    raise
                time.sleep(.05)

    def test_pending_deadline_and_protocol(self):
        """频道禁止中继协议，缺一个应答字节和已通过校验的连接共用原认证期限。"""
        with self.assertRaises((ssl.SSLError, ConnectionError)):
            characters.tls_connect(self.address, 'dnf-relay/1')
        with characters.tls_connect(self.address) as incomplete:
            incomplete.settimeout(15)
            proof = hmac.digest(characters.pvf_digest(), exact(incomplete, 32), 'sha256')
            incomplete.sendall(proof[:-1])
            peer = self.peer(False)
            peer.sock.settimeout(15)
            peer.send(0)
            self.assertEqual(incomplete.recv(1), b'')
            self.assertEqual(peer.sock.recv(1), b'')
        self.peer(False)

    def test_rate_across_connections(self):
        """不涉及任何真实口令，格式错误请求计入来源配额，达到上限后不能注册。"""
        for _ in range(20):
            self.assertEqual(self.request(account.LOGIN, '', ''), bytes([0, 1]))
        self.assertEqual(self.request(account.REGISTER, 'Limited', account.SECRET), bytes([0, 3]))
        self.assertEqual(self.accounts(), {})

    def test_lease_bound_to_channel(self):
        """同账号的第二条登录不能延长首条授权，未登录的票据无法登记中继。"""
        characters.register_fixture(self.address)
        first = self.peer()
        second = self.peer()
        pending = self.peer(False)
        self.assertNotEqual(first.ticket, second.ticket)
        user, address = relay_endpoint(first.login_info)
        register = packet(0, user, user)
        data = packet(1, user, user, b'check')
        expected = packet(3, user, user, b'check')
        with pending.relay(address) as denied:
            denied.sendall(register + data)
            self.assertEqual(denied.recv(1), b'')
        with first.relay(address) as active:
            active.sendall(register + data)
            self.assertEqual(exact(active, len(expected)), expected)
            first.close()
            self.assertEqual(active.recv(1), b'')
        with first.relay(address) as expired:
            expired.sendall(register + data)
            self.assertEqual(expired.recv(1), b'')
        with second.relay(address) as valid:
            valid.sendall(register + data)
            self.assertEqual(exact(valid, len(expected)), expected)

    def test_two_accounts_have_separate_grants(self):
        """两个临时账号同时在线时，票据必须与本次登录的账号一致。"""
        characters.register_fixture(self.address)
        self.assertEqual(self.request(account.REGISTER, 'Other', account.SECRET), bytes([1]))
        first = self.peer()
        second = self.peer(False)
        second.send(0)
        second.send(account.LOGIN, account.credentials('Other', account.SECRET))
        other, address = relay_endpoint(second.receive()[2])
        user, _ = relay_endpoint(first.login_info)
        self.assertNotEqual(user, other)
        with first.relay(address) as denied:
            denied.sendall(packet(0, other, other))
            self.assertEqual(denied.recv(1), b'')
        with second.relay(address) as valid:
            valid.sendall(packet(0, other, other) + packet(1, other, other, b'ok'))
            self.assertEqual(exact(valid, 14), packet(3, other, other, b'ok'))
