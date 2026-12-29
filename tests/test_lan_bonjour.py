"""模拟 Mac 换网，验证手机入口与信任根不随服务地址变化。"""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
import lan_bonjour as lan


class BonjourTests(unittest.TestCase):
    """只在临时目录签发测试证书，不改本机网络和实际游戏配置。"""

    def test_interfaces(self):
        """VPN 优先时仍选实体网卡，拒绝链路本地和公网地址。"""
        state = ' utun4 : flags\n en0 : flags\n en1 : flags\n en0 : flags\n'
        with patch.object(subprocess, 'check_output', return_value=state), \
                patch.object(subprocess, 'run') as read:
            read.side_effect = [subprocess.CompletedProcess([], 0, value) for value in
                                ['169.254.1.2', '10.1.2.3', '8.8.8.8', '127.0.0.1']]
            self.assertEqual(lan.lan_address(), '10.1.2.3')
            self.assertIsNone(lan.lan_address())
            self.assertEqual([call.args[0][-1] for call in read.call_args_list],
                             ['en0', 'en1', 'en0', 'en1'])

    def test_network_change(self):
        """切换 IP 只重签叶证书，离线不改配置，主机名改变须显式重新启用。"""
        from cryptography import x509
        with tempfile.TemporaryDirectory() as tmp, patch.object(lan, 'local_name', return_value='Mac.local') as name, \
                patch.object(lan, 'lan_address') as address:
            directory = Path(tmp)
            keys = lan.certificates(directory, '192.168.1.2')
            for filename, data in keys.items():
                (directory/filename).write_bytes(data)
            profile = directory/'connection.json'
            profile.write_text(json.dumps(dict(address='192.168.1.2:18002', ca_der=list(keys['ca.der']))))
            address.return_value = '192.168.1.2'
            self.assertEqual(lan.prepare(directory, True), '192.168.1.2:18002')
            config = profile.read_bytes()
            self.assertEqual(json.loads(config)['address'], 'Mac.local:18002')
            address.return_value = '10.1.2.3'
            self.assertEqual(lan.prepare(directory, False), '10.1.2.3:18002')
            leaf = (directory/'server.der').read_bytes()
            cert = x509.load_der_x509_certificate(leaf)
            names = cert.extensions.get_extension_for_class(x509.SubjectAlternativeName).value
            self.assertEqual(names.get_values_for_type(x509.DNSName), ['Mac.local'])
            self.assertEqual(list(map(str, names.get_values_for_type(x509.IPAddress))), ['10.1.2.3'])
            self.assertEqual(lan.prepare(directory, False), '10.1.2.3:18002')
            address.return_value = None
            self.assertIsNone(lan.prepare(directory, False))
            name.return_value = 'Another.local'
            with self.assertRaisesRegex(ValueError, '主机名'):
                lan.prepare(directory, False)
            self.assertEqual(profile.read_bytes(), config)
            self.assertEqual((directory/'server.der').read_bytes(), leaf)
            for filename in ['ca.der', 'ca.key.der', 'server.key.der']:
                self.assertEqual((directory/filename).read_bytes(), keys[filename])
