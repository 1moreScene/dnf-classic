"""以临时频道队长发出死亡上报，由另一台正式客户端在队伍条上复活该席。"""
from contextlib import closing
import json
import os
import struct
import subprocess
import time
import unittest

import mysql_database
import test_characters as characters
import test_party as party
from test_revival import frame_folder
from viewport import check_frame


class RevivalParty(unittest.TestCase):
    """队长使用独立连接，付款人与队长为不同账号，均经正常创建角色进入洛兰。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'select', 'player', 'read', 'command', 'gate'):
        locals()[method] = getattr(party.PartyTests, method)

    def test_keyboard(self):
        """第一次按错席位不付款，第一席在 F9 被按下后复活。"""
        self.rescue(False)

    def test_touch(self):
        """第一次触摸提示气泡，第二次等待提示结束，仍可触摸头像救人。"""
        self.rescue(True)

    def rescue(self, touch):
        """消费 32/0 后检查同帧的实际提示、命中矩形和操作，最终校验两人的持币数。"""
        host = self.player('复活队长')
        account = self.player('复活队员', False)
        self.gate(host)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute("UPDATE character_progress SET revival_coins=2 WHERE character_id="
                       "(SELECT character_id FROM characters WHERE name='复活队员')")
        leader_balance = party.loading_data(self.root, '复活队长')[0][1]
        script = party.gate_events()[:-6] + [
            dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'),
            dict(type='wait_server'), dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000),
            dict(type='wait_server'), dict(type='tick', milliseconds=2400), dict(type='stream_inputs', render_frames=True)]
        path = self.root / 'revival-party.json'
        path.write_text(json.dumps(script), encoding='utf8')
        host.sock.settimeout(max(60, host.sock.gettimeout() or 0))
        destination = frame_folder(self.root, 'party-touch' if touch else 'party-keys')
        cmd = [str(characters.CLIENT), '--characters', '--account', account,
               '--server', '%s:%d' % self.address, '--events', str(path), '--inspect']
        if touch:
            cmd.append('--touch-pad')
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(self.root))
        with subprocess.Popen(cmd, cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=env, text=True, encoding='utf8') as guest:
            try:
                while True:
                    actor, town, area = struct.unpack_from('<HBB', self.read(host, 23))
                    if actor != host.actor and (town, area) == (1, 2):
                        break
                self.command(host, 10, struct.pack('<HBI', actor, 0, 7))
                for opcode in (8, 11, 9):
                    self.read(host, opcode)
                self.command(host, 15)
                self.read(host, 26)
                self.read(host, 27)
                self.command(host, 16, struct.pack('<HBB', 1, 0, 0))
                self.read(host, 28)
                self.read(host, 29)
                host.send(40, party.DungeonMachine().loading(*party.loading_data(self.root, '复活队长'), mask=0x5566))
                self.read(host, 30)

                def frame(ms=16, **options):
                    """每次按键或触点都走窗口路径，观察实际界面提供的目标。"""
                    guest.stdin.write(json.dumps(dict(ms=ms, inspect_hud=True, **options)) + '\n')
                    guest.stdin.flush()
                    line = guest.stdout.readline()
                    self.assertTrue(line, '队员客户端提前退出')
                    return json.loads(line)

                def wait(dead, paid):
                    """计数以付款应答为准，单人阵亡时不应进入全灭。"""
                    for _ in range(150):
                        state = frame()
                        life = state['revival']
                        self.assertIsNone(life['wipe_ms'])
                        if (life['deaths'][0] is not None) == dead and life['paid'] == paid:
                            self.assertEqual(state['others'][0]['hp'] == 0, dead)
                            return state
                        time.sleep(.01)
                    self.fail((life, state['revival_controls']))

                self.assertEqual(frame()['local_seat'], 1)
                for i in range(2 if touch else 1):
                    host.send(43, bytes(4))
                    self.assertEqual(self.read(host, 32), struct.pack('<HB', host.actor, 0))
                    wait(True, i)
                    image = destination / ('party-' + ('face' if i else 'touch' if touch else 'keys') + '.png')
                    state = frame(10_100 if i else 32, screenshot=str(image))
                    check_frame(image)
                    controls = {name: (text, rect) for name, text, rect in state['revival_controls']}
                    self.assertNotIn('revival-use', controls)
                    self.assertNotIn('revival-countdown', controls)
                    self.assertEqual('revival-party-0' in controls, i == 0)
                    if touch:
                        if not i:
                            self.assertNotIn('F9', controls['revival-key-0'][0])
                            self.assertEqual(controls['revival-member-0'][0], '复活队长')
                        x, y, w, h = controls['revive-face:0' if i else 'revive:0'][1]
                        taps = [dict(id=17, phase=p, x=x+w//2, y=y+h//2) for p in ('start', 'end')]
                        cancelled = frame(touches=[taps[0], dict(taps[1], phase='cancel')])
                        self.assertIsNone(cancelled['revival']['pending'])
                        self.assertEqual(cancelled['revival']['paid'], i)
                        frame(touches=taps)
                    else:
                        self.assertIn('F9', controls['revival-key-0'][0])
                        self.assertNotIn('revive:0', controls)
                        self.assertIsNone(frame(keys={'F10': True})['revival']['pending'])
                        frame(keys={'F10': False, 'F9': True})
                        frame(keys={'F9': False})
                    state = wait(False, i + 1)
                    self.assertEqual(state['revival']['revivals'], i + 1)
                    self.assertNotIn('revival-party-0', [c[0] for c in state['revival_controls']])
                    self.assertEqual(self.read(host, 32), struct.pack('<HB', host.actor, 1))
                guest.communicate('null\n', timeout=25)
                self.assertEqual(guest.returncode, 0)
            finally:
                if guest.poll() is None:
                    guest.kill()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual([row[0] for row in db.execute(
                'SELECT revival_coins FROM character_progress ORDER BY character_id')], [leader_balance, 0 if touch else 1])


if __name__ == '__main__':
    unittest.main()
