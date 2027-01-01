"""势力战的同版命令、入场资格、分区和结算回归。"""
import os
import struct
import unittest

from reference_skill_exe import OriginalSkills


class NativePowerWar(unittest.TestCase):
    """使用同版客户端映像，包记录器只接管网络写出和接收器的回收。"""

    def test_join_and_transfer(self):
        """执行确认、放弃和双方换区函数，避免把申请编号 3 和 4 当成已转正的势力。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalSkills()
        m.write_i(0x108C6BC, m.owner)
        m.write_i(m.owner + 0x2C, m.actor)
        packets = []

        def observe(cpu, address, size, data):
            """保存传给原封包器的命令号和原始字节。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == 0xB3CA20:
                packets.append((m.read_i(args), bytearray()))
            else:
                ptr, count = struct.unpack('<II', cpu.mem_read(args, 8))
                packets[-1][1].extend(cpu.mem_read(ptr, count))

        for ip, stub in ((0xB3CA20, 'c20400'), (0xB3CB00, 'c20800')):
            m.cpu.mem_write(ip, bytes.fromhex(stub))
            m.cpu.hook_add(UC_HOOK_CODE, observe, begin=ip, end=ip)
        for ip in (0xB3DB10, 0xC5ABE3):
            m.cpu.mem_write(ip, b'\xc3')
        m.call(0x57F550, [0])
        self.assertFalse(packets)
        m.call(0x57F550, [1])
        for side in (1, 2):
            m.write_i(m.actor + 0x20C, side)
            m.call(0x57F930, [])
        m.call(0x57EFC0, [])
        m.call(0x57FA70, [])
        self.assertEqual(packets, [
            (205, b'\1'), (38, struct.pack('<BBHHB', 7, 0, 597, 400, 5)),
            (38, struct.pack('<BBHHB', 7, 4, 313, 384, 5)), (205, b'\0'),
            (38, struct.pack('<BBHHB', 2, 0, 272, 272, 5))])

    def test_errors(self):
        """执行 57F180，追踪每个失败码到数字词条，分别覆盖弹窗和消息分支。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = OriginalSkills()
        m.write_i(0x108C6F0, m.owner)
        seen = []

        def capture(cpu, address, size, data):
            """两条路径各截取一次词条编号。"""
            seen.append(m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4))

        for ip in (0xB2EB90, 0x57EF00):
            m.cpu.mem_write(ip, b'\xc3')
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=ip, end=ip)
        m.cpu.mem_write(0x951100, bytes.fromhex('c20c00'))
        for code in (100, 125, 128, 130, 126, 14, 95):
            m.call(0x57F180, [code])
        self.assertEqual(seen, [19140, 19148, 19149, 19179, 19193, 19194, 19195])


class ChannelPowerWar(unittest.TestCase):
    """两个不同账号从资格申请、穿过战区、实际死亡命令到战果入账。"""

    def test_round(self):
        """旧余额、首次参战转正、敌方安全区、重复击杀和重复停战的隔离频道验证。"""
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_pvp import request, until
        from test_town_presence import position
        import time

        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            def console(command):
                """只向本测试进程的标准输入发送指令。"""
                t.process.stdin.write("power " + command + "\n")
                t.process.stdin.flush()
                return t.process.stdout.readline().strip()

            def change(p, town, area, x, y, valid=True):
                """传送和地图通路共用命令 38 的实际坐标。"""
                body = struct.pack('<BBHHB', town, area, x, y, 5)
                self.assertEqual(request(p, 38, body), bytes([0, int(not valid)]))
                if valid:
                    until(p, 0, 24)

            b.t = t
            b.register(1)
            a, other = b.authenticate(0), b.authenticate(1)
            for i, p in enumerate((a, other), 1):
                p.roster()
                self.assertEqual(p.create('战团' + '甲乙'[i-1])[0], b'\1')
                cur.execute('UPDATE characters SET level=40 WHERE character_id=%s', (i,))
                t.select(p, 0)
                cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (i, '盟' + str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(%s,%s,5)', (i,i))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,1)', (i,i))
                cur.execute('INSERT IGNORE INTO character_completed_quests(character_id,quest_id) VALUES(%s,101)',(i,))
                self.assertEqual(request(p,187,bytes([i])),bytes([1,i+2]))
                until(p,0,70)
                self.assertEqual(request(p,205,b'\1'),bytes([0,125]))
            self.assertEqual(console('approve 盟1'), 'approved=1')
            self.assertTrue(console('approve 盟1').startswith('error='))
            until(a,0,70)
            at=int(time.time())+3
            self.assertTrue(console(f'schedule 1 {at} {at+180}').startswith('channel=1 '))
            date=until(a,0,173)
            self.assertEqual(request(a,243)[-4:],date)
            self.assertEqual(until(a,0,171),b'')
            self.assertEqual(until(other,0,171),b'')
            change(a,7,0,597,400,False)
            for p in (a,other):
                self.assertEqual(request(p,205,b'\2'),b'\0\1')
                self.assertEqual(request(p,205,b'\1'),b'\1\1')
                until(p,0,70)
                self.assertEqual(request(p,188),bytes([0,125]))
            cur.execute("SELECT power FROM guild_power ORDER BY guild_id")
            self.assertEqual(cur.fetchall(),((1,),(2,)))
            change(a,7,4,313,384,False)
            change(a,7,0,597,400)
            change(other,7,4,313,384)
            attack=struct.pack('<HBI',other.actor,5,0)
            self.assertEqual(request(a,10,attack),bytes([0,19,5]))
            for p, gate, dest in [
                (a,(870,200),(1,16,257)), (a,(1100,200),(2,11,291)),
                (other,(11,200),(5,873,262)), (other,(10,200),(3,873,262)),
                (other,(10,200),(2,883,215)),
            ]:
                p.send(37,position(*gate))
                change(p,7,*dest)
            a.send(37,position(420,240))
            other.send(37,position(430,240))
            self.assertEqual(request(a,10,attack),bytes([0,19,5]))
            self.assertEqual(request(a,10,struct.pack('<HBI',other.actor,0,0)),bytes([0,19,0]))
            time.sleep(10.1)
            self.assertEqual(request(a,10,attack),b'\1')
            for p in (a,other):
                move=until(p,0,140)
                self.assertEqual(struct.unpack_from('<BBHHB',move,4),(7,2,a.actor,other.actor,2))
                p.send(155)
            for p in (a,other):
                until(p,0,142)
                self.assertEqual(until(p,0,45)[1],1)
            self.assertEqual(request(other,157,b'\1'),bytes([0,19]))
            earliest = int(time.time())
            self.assertEqual(request(other,157,b'\0'),b'\1')
            self.assertEqual(until(a,0,143), struct.pack('<H',other.actor))
            cur.execute('SELECT character_id,channel,revive_at FROM power_war_ghosts')
            victim, origin, deadline = cur.fetchone()
            self.assertEqual((victim,origin),(2,1))
            self.assertLessEqual(earliest+30,deadline)
            self.assertLessEqual(deadline,int(time.time())+30)
            self.assertEqual(until(a,0,214),b'\1')
            for peer in a,other:
                until(peer,0,144)
                self.assertEqual(until(peer,0,41),bytes(2))
                self.assertEqual(until(peer,0,215),struct.pack('<5I',1,0,1,1,1) if peer==a else struct.pack('<5I',1,0,0,0,0))
                peer.send(258)
                until(peer,0,24)
            self.assertEqual(request(other,157,b'\0'),bytes([0,19]))
            # 第一发 158 只校准时间，不能复活或延长。双方交换攻守都仍受状态 5 限制。
            reply = request(other,158)
            self.assertEqual(reply[:2],bytes([0,22]))
            self.assertIn(struct.unpack('<I',reply[2:])[0], range(1,31))
            self.assertEqual(request(other,158,b'\1'),bytes([0,19,0,0,0,0]))
            self.assertEqual(request(a,10,attack),bytes([0,19,5]))
            self.assertEqual(request(other,10,struct.pack('<HBI',a.actor,5,0)),bytes([0,19,5]))
            cur.execute('SELECT revive_at FROM power_war_ghosts WHERE character_id=2')
            self.assertEqual(cur.fetchone(),(deadline,))
            self.assertEqual(console('stop 1'),'stopped=1')
            for peer in (a,other):
                self.assertEqual(until(peer,0,145),struct.pack('<H',other.actor))
            cur.execute('SELECT COUNT(*) FROM power_war_ghosts')
            self.assertEqual(cur.fetchone(),(0,))
            self.assertEqual(until(a,0,236),struct.pack('<B6I',1,1,1,1,500,1,100))
            self.assertEqual(until(other,0,236),bytes(25))
            for p in (a,other):
                ranking=until(p,0,196)
                self.assertEqual(ranking[0],1)
                self.assertEqual(until(p,0,65530),struct.pack('<IIB',1,1,1))
                self.assertEqual(until(p,0,206),bytes(2))
                self.assertEqual(until(p,0,172)[:3],bytes([1,2,0]))
                self.assertEqual(until(p,0,4),b'\x64')
                change(p,2,0,272,272)
            self.assertTrue(console('stop 1').startswith('error='))
            cur.execute('SELECT points FROM guild_power ORDER BY guild_id')
            self.assertEqual(cur.fetchall(),((601,),(0,)))
            cur.execute('SELECT points FROM character_power ORDER BY character_id')
            self.assertEqual(cur.fetchall(),((1,),(0,)))
            cur.execute('SELECT first_id,second_id,third_id,winner,appearance FROM power_war_ranking')
            self.assertEqual(cur.fetchone(),(1,0,0,1,ranking))
            cur.execute("INSERT INTO power_war_messages VALUES(1,1,'胜利')")
            self.assertTrue(console('start 1 2').startswith('channel=1 '))
            cur.execute('SELECT message FROM power_war_messages')
            self.assertEqual(cur.fetchone(),('胜利',))
            self.assertEqual(request(a,205,b'\1'),b'\1\1')
            change(a,7,0,597,400)
            self.assertEqual(request(a,205,b'\0'),b'\1\0')
            change(a,2,0,272,272)
            self.assertEqual(request(a,205,b'\1'),bytes([0,130]))
            self.assertEqual(console('stop 1'),'stopped=1')
            self.assertEqual(until(a,0,65530),bytes(4))
            cur.execute('SELECT COUNT(*) FROM power_war_messages')
            self.assertEqual(cur.fetchone(),(0,))
            cur.execute('SELECT first_id,second_id,third_id,winner,appearance FROM power_war_ranking')
            self.assertEqual(cur.fetchone(),(0,0,0,0,b'\0'))


class WarDesktop(unittest.TestCase):
    """在独立频道回放正式客户端选择、参战确认和战区加载。"""

    def prepare(self, t, cur):
        """创建第一名会长，保留待批身份以核实参战时转正。"""
        p=t.peer()
        p.roster()
        self.assertEqual(p.create('突袭甲')[0],b'\1')
        p.close()
        cur.execute('UPDATE characters SET level=40')
        cur.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
        cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)')
        cur.execute('INSERT INTO guild_members VALUES(1,1,1)')
        cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(1,3)')
        cur.execute('INSERT INTO character_area SELECT character_id,2,0,474,234,5 FROM characters')
        cur.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')

    def enter(self, t, cur):
        """从赫顿玛尔走到维尔，取消一次后再按原菜单点击。"""
        import test_npc
        from test_town_presence import enter_street, walk
        t.process.stdin.write('power start 1 30\n')
        t.process.stdin.flush()
        self.assertTrue(t.process.stdout.readline().startswith('channel=1 '))
        events=test_npc.ENTER+enter_street()+walk('Down',550)+walk('Left',1300)+walk('Down',640)
        events+=[dict(type='tick',milliseconds=6000)]+walk('Down',650)+walk('Right',6100)
        click=test_npc.click(225,218)+[dict(type='click',control='npc:power-war')]
        events+=click+[dict(type='checkpoint',name='confirm'),dict(type='click',control='service:cancel')]
        events+=click+[dict(type='click',control='service:accept'),dict(type='wait_server'),
                      dict(type='tick',milliseconds=6000),dict(type='checkpoint',name='inside')]
        return events

    def test_entry(self):
        """两地维尔的参战和退出菜单共用 142。取消不换图，确认后才回到赫顿玛尔。"""
        from mysql_fixture import isolated, connect
        import test_npc
        import test_characters
        from test_town_presence import walk
        with isolated(console=True) as t, connect(t.config,autocommit=True) as db, db.cursor() as cur:
            self.prepare(t,cur)
            events=self.enter(t,cur)
            # Warfare00.map 的 NPC 98 使用 [power war] 4。宽屏截图的 x=277 对应界面 x=170。
            events+=walk('Left',1300)+walk('Up',1050)
            quit_menu=test_npc.click(170,175)
            events+=quit_menu+[dict(type='checkpoint',name='exit_menu'),
                               dict(type='click',control='npc:power-war'),dict(type='checkpoint',name='quit'),
                               dict(type='click',control='service:cancel'),dict(type='checkpoint',name='remain')]
            events+=quit_menu+[dict(type='click',control='npc:power-war'),dict(type='click',control='service:accept'),
                               dict(type='wait_server'),dict(type='tick',milliseconds=6000),
                               dict(type='checkpoint',name='outside')]
            state,shot=test_characters.CharacterTests.ui(t,events,'power-war')
            self.assertIn('service:accept',state['checkpoints']['confirm']['control_names'])
            here=state['checkpoints']['inside']['town']['entry']
            self.assertEqual((here['town'],here['area']),(7,0))
            points=state['checkpoints']
            self.assertIn('npc:power-war', points['exit_menu']['control_names'])
            self.assertNotIn('npc:power', points['exit_menu']['control_names'])
            self.assertIn('service:accept',points['quit']['control_names'])
            self.assertEqual(points['remain']['town']['entry']['town'],7)
            back=points['outside']['town']['entry']
            self.assertEqual((back['town'],back['area'],back['position']),(2,0,[272,272]))
            cur.execute('SELECT power FROM guild_power')
            self.assertEqual(cur.fetchone(),(1,))

    def test_assault(self):
        """实测上局 HP 在街道和两个战斗席位的使用、幸存补报、返城、成绩和雕像。"""
        import json
        import select
        import subprocess
        import time
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_characters import CLIENT, ROOT, FIXTURE_PASSWORD, check_frame
        from test_pvp import request, until
        from test_town_presence import position

        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            self.prepare(t, cur)
            b.t = t
            b.register(1)
            stream = dict(type='stream_inputs')
            events = self.enter(t, cur) + [stream, dict(type='checkpoint', name='returned'), stream]
            # 在同一场势力战中模拟上一局存活，实际选角、入场、切区和返回走正式协议。
            cur.execute("INSERT INTO power_war_members(channel,character_id,guild_id,side) VALUES(1,1,1,1)")
            cur.execute("INSERT INTO power_war_hp VALUES(1,1,63)")
            path = t.root / 'power-assault.json'
            path.write_text(json.dumps(events), encoding='utf8')
            args = [str(CLIENT), '--characters', '--account', 'test', '--server', '%s:%d' % t.address,
                    '--events', str(path), '--inspect']
            env = dict(os.environ, DNF_PASSWORD=FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(t.root))
            timeout = float(os.environ.get('DNF_TEST_UI_TIMEOUT', '180'))
            log = t.root / 'power-assault.log'
            with log.open('w', encoding='utf8') as err, subprocess.Popen(
                args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, text=True,
                cwd=ROOT, env=env,
            ) as client:
                def tick(ms=60, **event):
                    """只从标准输入发按键、鼠标和时间，检查进程输出的客观场景状态。"""
                    client.stdin.write(json.dumps(dict(ms=ms, **event)) + '\n')
                    client.stdin.flush()
                    self.assertTrue(select.select([client.stdout], [], [], timeout)[0], '回放没有返回')
                    line = client.stdout.readline()
                    self.assertTrue(line, log.read_text('utf8')[-1500:])
                    return json.loads(line)

                def pump(n):
                    """允许本机网络线程发布到达的异步帧。"""
                    for _ in range(n):
                        time.sleep(.06)
                        tick(100)

                def walk(key, ms):
                    """按照客户端的方向键输入在两张原图中移动。"""
                    key = 'Arrow' + key
                    tick(10, keys={key: True})
                    tick(ms)
                    tick(10, keys={key: False})
                    pump(12)

                def view(name):
                    """按真实画布核查截图，同时读取区域、房间及可点击控件。"""
                    image = t.root / (name + '.png')
                    state = tick(inspect_waiting=True, screenshot=str(image))
                    check_frame(image)
                    if folder := os.environ.get('DNF_ASSAULT_FRAMES'):
                        from pathlib import Path
                        target = Path(folder)
                        target.mkdir(parents=True, exist_ok=True)
                        (target / ('hp-' + name + '.png')).write_bytes(image.read_bytes())
                    return state

                def area(index, x, y):
                    """对方走本阵营的入口与通道。"""
                    body = struct.pack('<BBHHB', 7, index, x, y, 5)
                    self.assertEqual(request(other, 38, body), b'\0\0')
                    until(other, 0, 24)

                try:
                    self.assertEqual(view('spawn')['town']['entry']['area'], 0)
                    # 街道加载完成后再接入对手，避免冷启动期间空闲连接提前过期。
                    other = b.authenticate(1)
                    other.roster()
                    self.assertEqual(other.create('突袭乙')[0], b'\1')
                    cur.execute("UPDATE characters SET level=40 WHERE character_id=2")
                    t.select(other, 0)
                    cur.execute("INSERT INTO guilds(guild_id,name) VALUES(2,'Citris2')")
                    cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(2,2,5)')
                    cur.execute('INSERT INTO guild_members VALUES(2,2,1)')
                    cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(2,2)')
                    cur.execute("INSERT INTO power_war_members(channel,character_id,guild_id,side) VALUES(1,2,2,2)")
                    cur.execute("INSERT INTO power_war_hp VALUES(1,2,47)")
                    self.assertEqual(request(other, 205, b'\1'), b'\1\1')
                    until(other, 0, 70)
                    area(4, 313, 384)
                    for gate, dest in [((11,200),(5,873,262)), ((10,200),(3,873,262)), ((10,200),(2,883,215))]:
                        other.send(37, position(*gate))
                        area(*dest)
                    other.send(37, position(160, 280))
                    entered = time.monotonic()
                    walk('Up', 1200)
                    walk('Right', 2600)
                    pump(20)
                    walk('Down', 260)
                    pump(14)
                    walk('Right', 6500)
                    pump(12)
                    self.assertEqual(view('street')['town']['entry']['area'], 2)
                    time.sleep(max(0, entered + 10.1 - time.monotonic()))
                    # 宽屏画布 x=160 对应界面居中坐标 x=53。
                    tick(click=[53, 277])
                    self.assertIn('party-assault', view('target')['controls'])
                    tick(click=[105, 307])
                    pump(6)
                    other.sock.settimeout(float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '15')))
                    move = until(other, 0, 140)
                    self.assertEqual(move[4:6], bytes([7, 2]))
                    survivor, = struct.unpack_from('<H', move, 6)
                    other.send(155)
                    until(other, 0, 45)
                    pump(15)
                    tick(5500)
                    combat = tick()
                    self.assertTrue(combat['pvp']['playing'])
                    self.assertEqual(combat['hp'], combat['max_hp'] * 63 // 100)
                    opponent, = combat['others']
                    self.assertEqual(opponent['hp'], opponent['max_hp'] * 47 // 100)
                    self.assertEqual(view('fight')['room_mode'], 1)
                    self.assertEqual(request(other, 157, b'\0'), b'\1')
                    pump(15)
                    back = view('back')
                    self.assertEqual(back['town']['entry']['area'], 2)
                    self.assertTrue(back['town']['players'])
                    self.assertIsNone(back['room_mode'])
                    self.assertNotIn('pvp:create', back['controls'])
                    # 144 后的 148 是真实客户端补报的回显。期间无人受伤，不应因重复取整掉到 62%。
                    until(other, 0, 144)
                    self.assertEqual(until(other, 0, 148), struct.pack('<HI', survivor, 63))
                    cur.execute('SELECT character_id,hp_percent FROM power_war_hp')
                    self.assertEqual(cur.fetchall(), ((1,63),))
                    client.stdin.write('null\n')
                    tick()
                    t.process.stdin.write('power stop 1\n')
                    t.process.stdin.flush()
                    self.assertEqual(t.process.stdout.readline().strip(), 'stopped=1')
                    pump(20)
                    tick(6500)
                    result = view('results')
                    self.assertEqual(result['town']['entry']['position'], [272,272])
                    self.assertIn('power-statue:1-name', result['controls'])
                    self.assertIn('power-result-panel', result['controls'])
                    cur.execute('SELECT COUNT(*) FROM power_war_hp')
                    self.assertEqual(cur.fetchone(), (0,))
                    raw, _ = client.communicate('null\n', timeout=timeout)
                    self.assertEqual(client.returncode, 0, log.read_text('utf8')[-1500:])
                    checkpoints = json.loads(raw)['checkpoints']
                    for key in ('inside', 'returned'):
                        self.assertEqual(checkpoints[key]['game_ui']['hud']['hp_clip'], [0,21,56,35])
                finally:
                    if client.poll() is None:
                        client.terminate()


class PowerDungeonParty(unittest.TestCase):
    """验证南部溪谷门口检查之后、选定地下城之前发生的个人资格变化。"""

    def test_admission(self):
        """第二席失去归属或点数不足时全队不扣疲劳，成功后不扣个人战点。"""
        from mysql_fixture import isolated, connect
        from test_channel_mysql import b
        from test_pvp import request, until
        from test_town_presence import position

        with isolated() as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            b.t = t
            b.register(1)
            peers = []
            for i in range(2):
                p = b.authenticate(i)
                p.roster()
                self.assertEqual(p.create('溪谷' + '甲乙'[i])[0], b'\1')
                cur.execute('UPDATE characters SET level=40 WHERE character_id=%s', (i+1,))
                cur.execute('INSERT INTO dungeon_permissions VALUES(%s,2,1)', (i+1,))
                # 这个角色的已通关列表非空，选角同步中还会出现通知 5。
                selected = request(p,4,b'\0')
                self.assertEqual(selected[0],1)
                p.actor = struct.unpack_from('<H',selected,9)[0]
                p.read_player_sync()
                p.send(37,position(474,234,speed=0))
                until(p,0,24)
                p.sock.settimeout(float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '30')))
                peers.append(p)
                cur.execute("INSERT INTO guilds(guild_id,name) VALUES(%s,%s)",(i+1,'溪谷盟'+str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(%s,%s,1)', (i+1,i+1))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,1)', (i+1,i+1))
                cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(%s,1)', (i+1,))
                cur.execute('INSERT INTO character_power(character_id,points) VALUES(%s,10)', (i+1,))
            cur.execute("INSERT INTO power_war_ranking VALUES(1,1,0,0,0,X'00')")
            a, other = peers
            self.assertEqual(request(a,10,struct.pack('<HBI',other.actor,0,0)),b'\1')
            until(other,0,7)
            self.assertEqual(request(other,11,struct.pack('<HBI',a.actor,0,0))[0],1)
            for p in peers:
                until(p,0,9)
                for x,y,town,area,dx,dy in [(474,326,1,0,785,158), (13,252,2,1,3787,277),
                                            (16,270,2,7,1113,235)]:
                    p.send(37,position(x,y))
                    self.assertEqual(request(p,38,struct.pack('<BBHHB',town,area,dx,dy,5)),bytes(2))
                    until(p,0,24)
            a.send(37,position(15,210))
            self.assertEqual(request(a,15), b'\1')
            for p in peers:
                until(p,0,27)
            enter = struct.pack('<HBB',100,0,0)
            cur.execute('UPDATE guild_power SET power=3 WHERE guild_id=2')
            self.assertEqual(request(a,16,enter), bytes([0,0xbb,1]))
            cur.execute('UPDATE guild_power SET power=1 WHERE guild_id=2')
            cur.execute('UPDATE character_power SET points=9 WHERE character_id=2')
            self.assertEqual(request(a,16,enter), bytes([0,0xb2,1]))
            cur.execute('SELECT used_fatigue FROM characters ORDER BY character_id')
            self.assertEqual(cur.fetchall(), ((0,), (0,)))
            cur.execute('UPDATE character_power SET points=10 WHERE character_id=2')
            self.assertEqual(request(a,16,enter), b'\1')
            infos = [until(p,0,28) for p in peers]
            self.assertEqual(infos[0],infos[1])
            self.assertEqual(struct.unpack_from('<H',infos[0])[0],100)
            cur.execute('SELECT points FROM character_power ORDER BY character_id')
            self.assertEqual(cur.fetchall(), ((10,), (10,)))
