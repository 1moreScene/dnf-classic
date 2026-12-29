"""真实 TCP/UDP/中继及活动对象，使用隔离账号和 MySQL，不操作桌面或正式角色。"""
from contextlib import closing
import json
import os
from pathlib import Path
import mysql_database
import subprocess
import unittest
import test_characters as characters

TARGET=Path(os.environ.get('DNF_SESSION_TARGET',characters.ROOT/'target/session-nudp/debug'))
PROBE=TARGET/'examples'/('peer_session_probe.exe' if os.name=='nt' else 'peer_session_probe')


class CharacterSession(unittest.TestCase):
    """原通道鉴权、真实套接字和同一角色 HP/MP 接收消费者。"""
    setUp=characters.CharacterTests.setUp
    start=characters.CharacterTests.start
    stop=characters.CharacterTests.stop
    tearDown=characters.CharacterTests.tearDown
    peer=characters.CharacterTests.peer

    def prepare(self):
        """只在测试拥有的数据库中添加第二账号，不改用户数据库或运行服务。"""
        peer=self.peer();peer.roster();peer.create('网络甲');peer.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as database:
            with database:
                database.execute("INSERT INTO accounts(account_name,password) SELECT 'peer-test',password FROM accounts WHERE account_name='test'")
        second=characters.Peer(self.address,login=False);self.peers.append(second)
        second.send(0);second.send(1,b'\0\0'+characters.wire_string('peer-test')+characters.wire_string(characters.FIXTURE_PASSWORD))
        self.assertEqual(second.receive()[:2],(1,1))
        second.roster();second.create('网络乙');second.close()

    def run_network(self, mode):
        """验证实际消费、确认清队列、重装详情不治疗和 UI 借用同一角色。"""
        self.prepare()
        result=subprocess.run([str(PROBE),f'{self.address[0]}:{self.address[1]}',mode],cwd=characters.ROOT,capture_output=True,timeout=75,env=dict(os.environ,DNF_TEST_PASSWORD=characters.FIXTURE_PASSWORD))
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        report=json.loads(result.stdout)
        self.assertEqual([row['packet']['opcode'] for row in report['received']],[12,13])
        self.assertEqual(report['owner']['hp'],report['replica']['hp'])
        self.assertEqual(report['owner']['mp']['value'],report['replica']['mp']['value'])
        self.assertTrue(all(network['pending']==0 for network in report['networks']))
        routes=[network['peers'][0]['route'] for network in report['networks']]
        if mode.startswith('relay'):self.assertEqual(routes,['relay','relay'])
        else:self.assertTrue(all(route in ('inner','outer') for route in routes),routes)
        states=dict(zip(report['control_names'],report['ui']['states']))
        hp=report['replica']['hp']['value'];mp=report['replica']['mp']['value']
        self.assertTrue(states['personal:attribute-value:0']['text'].startswith(f'{hp}/'))
        self.assertTrue(states['personal:attribute-value:1']['text'].startswith(f'{mp}/'))
        self.assertIn('hud:hp',states);self.assertIn('hud:mp',states)
        output=characters.ROOT/'artifacts/character-session';output.mkdir(parents=True,exist_ok=True)
        (output/(mode+'.json')).write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')

    def test_udp(self):
        """内外网直接 UDP 路径实际传送 HP/MP。"""
        self.run_network('udp')

    def test_relay(self):
        """将探测发往测试吸收端口，验证 TCP 中继真实回退与确认。"""
        self.run_network('relay')
    def test_relay_reconnects_after_native_idle_timeout(self):
        """两端空闲超过原三十秒后自动重连，可靠序号和活动 HP/MP 继续有效。"""
        self.run_network('relay-idle')



if __name__=='__main__':unittest.main()
