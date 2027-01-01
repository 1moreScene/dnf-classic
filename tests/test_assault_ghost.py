"""同版幽灵复活读取和轮询，加上隔离频道的角色租约及宽屏恢复。"""
import json
import os
import select
import struct
import subprocess
import time
import unittest

from reference_dungeon_exe import DungeonMachine


class NativeAssaultGhost(unittest.TestCase):
    """在同版客户端中实际执行收发、状态写入和秒数换算。"""

    def test_lifetime(self):
        """只替换外部角色检索、日志、底层计时、属性写入和发包提交。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
        m = DungeonMachine()
        m.write_i(0x107F5AC, 0xB3DB10)
        m.write_i(0x10DC138, m.owner)
        m.cpu.mem_write(0xB3DB10, b'\xc3')
        m.cpu.mem_write(0x56E250, b'\xb8' + struct.pack('<I', m.table) + bytes.fromhex('c20400'))
        m.cpu.mem_write(0x404540, bytes.fromhex('c20400'))
        m.cpu.mem_write(0xBC3C70, b'\xc3')
        m.cpu.mem_write(0xBC3BF0, bytes.fromhex('c20800'))
        seen, clocks, restored = [], [], []

        def observe(cpu, address, size, data):
            """记录实际查询的角色号、虚拟角色定时器、复活后写入的独立属性。"""
            arg = m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
            this = cpu.reg_read(UC_X86_REG_ECX)
            if address == 0x56E250:
                seen.append(arg)
            elif address == 0xBC3BF0:
                clocks.append((this,arg))
            else:
                restored.append((this,m.read_i(arg)))

        for address in [0x56E250,0xBC3BF0,0x404540]:
            m.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)

        def receive(start, end, body):
            """原 BC82xx 读取器必须逐字节消费完整正文。"""
            m.cpu.mem_write(m.vector,body)
            m.write_i(0x118C750,m.vector)
            m.write_i(0x118C754,len(body))
            m.run(start,end)
            self.assertEqual(m.read_i(0x118C754),0)

        actor = struct.pack('<H',0x2410)
        receive(0x435A23,0x435A71,actor)
        self.assertEqual(m.read_i(m.table+0x2C),5)
        m.parts = []
        m.run(0x4B2AB2,0x4B2AE7)
        self.assertEqual(m.read_i(m.owner+0x258),1)
        m.write_i(m.bp+12,0)
        receive(0x41D8FA,0x41D97B,struct.pack('<BI',22,17))
        self.assertEqual(m.read_i(m.owner+0x258),2)
        m.write_i(m.obj+0x21C,0)  # 首次 B3DB10 提交后释放命令缓冲区。
        m.run(0x4B74AF,0x4B74DF,edi=m.owner+0x228)
        self.assertEqual(m.read_i(m.owner+0x258),3)
        self.assertEqual(clocks,[(m.owner+0x228,t) for t in (30000,17000,30000)])
        self.assertEqual(m.parts,[struct.pack('<BH10x',1,158)]*2)
        receive(0x435A96,0x435AF6,actor)
        self.assertEqual(seen,[0x2410,0x2410])
        self.assertEqual(m.read_i(m.table+0x2C),0)
        self.assertEqual(restored,[(m.table+0x214,100)])
        # 148 的更改写向与 145 完全相同的 +214，且不改活动状态。
        m.write_i(m.table+0x284,0)
        receive(0x435FE4,0x43606C,actor+struct.pack('<I',61))
        self.assertEqual(restored[-1],(m.table+0x214,61))
        self.assertEqual(m.read_i(m.table+0x2C),0)

    def test_change_hp(self):
        """普通街斗 4359D9 的强制上报只写整数百分比。势力战不走这个开局分支。"""
        m = DungeonMachine()
        m.write_i(0x1163A80,1)
        m.write_i(m.bp+8,217)
        m.write_i(m.bp+12,313)
        m.write_i(m.bp+16,1)
        m.parts=[]
        m.run(0xB013C3,0xB01455)
        self.assertEqual(m.parts,[struct.pack('<BH10x',1,159),struct.pack('<I',69)])

    def test_refresh_identity(self):
        """通知 148 写入的 +214 在 USERINFO0 更新同一个人时保留，命令 159 不读应答。"""
        m = DungeonMachine()
        self.assertEqual(m.read_i(0x438438 + 148 * 4), 0x435fe4)
        dispatch, = m.cpu.mem_read(0x4202b8 + 159 - 1, 1)
        self.assertEqual(m.read_i(0x41fff0 + 4 * dispatch), 0x41ffd5)
        # 仅替换外部的属性复制函数，保留空对象判断、来源地址和新公开资料的目标字段。
        m.cpu.mem_write(0x404590, bytes.fromhex('8b442404 8b00 8901 c20400'))
        for existing, hp in [(True, 63), (True, 0), (False, 41)]:
            m.write_i(m.owner + 0x214, hp)
            m.write_i(m.bp - 0xd38, 100)
            m.run(0x424d83, 0x424dac, esi=m.owner if existing else 0)
            self.assertEqual(m.read_i(m.bp - 0xd38), hp if existing else 100)


class ChannelAssaultGhost(unittest.TestCase):
    """只在独占 MySQL 夹具内恢复已落库的阵亡状态，测试重登和自然、提前结束。"""

    def power(self, t, command):
        """本次专用服务端的控制台，不连接任何已有实例。"""
        t.process.stdin.write('power '+command+'\n')
        t.process.stdin.flush()
        return t.process.stdout.readline().strip()

    def fixture(self, t, cur):
        """初始场次与合格成员。真实阵亡入库另由 ChannelPowerWar.test_round 覆盖。"""
        p = t.peer()
        p.roster()
        self.assertEqual(p.create('复活甲')[0],b'\1')
        p.close()
        cur.execute('UPDATE characters SET level=40 WHERE character_id=1')
        cur.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'复活公会')")
        cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)')
        cur.execute('INSERT INTO guild_members VALUES(1,1,1)')
        cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(1,1)')
        cur.execute('INSERT IGNORE INTO character_completed_quests(character_id,quest_id) VALUES(1,101)')
        self.assertTrue(self.power(t,'start 1 10').startswith('channel=1 '))

    def login(self, t, channel):
        """以新连接建立角色租约，不传递先前的 ActorId。"""
        p = t.peer()
        if channel != 1:
            p.change_channel(channel)
        p.roster()
        return p

    def enter(self, p):
        """公会及 NPC 亲密度均可在首次街道通知前到达，按协议号等本人的 3。"""
        from test_pvp import request, until
        from test_town_presence import position
        reply = request(p,4,b'\0')
        self.assertEqual(reply[0],1)
        p.actor, = struct.unpack_from('<H',reply,9)
        p.send(37,position(474,234,speed=0))
        self.assertEqual(until(p,0,3),struct.pack('<BHB',1,p.actor,5))
        until(p,0,24)
        return p

    def test_reconnect(self):
        """换频道仍禁战，异地停战和自然到期各只复活一次，不改账户体力。"""
        from mysql_fixture import isolated, connect
        from test_pvp import request, until
        from test_town_presence import position
        with isolated(console=True) as t, connect(t.config,autocommit=True) as db, db.cursor() as cur:
            self.fixture(t,cur)
            self.assertTrue(self.power(t,'start 10 10').startswith('channel=10 '))
            p = self.login(t,1)
            deadline = int(time.time())+30
            cur.execute('INSERT INTO power_war_ghosts VALUES(1,1,%s)',(deadline,))
            self.enter(p)
            first = request(p,158)
            self.assertEqual(first[:2],bytes([0,22]))
            self.assertIn(struct.unpack('<I',first[2:])[0],range(1,31))
            self.assertEqual(request(p,7),b'\1\0')
            p.close()
            other = self.enter(self.login(t,10))
            before = int(time.time())
            second = request(other,158)
            self.assertEqual(second[:2],bytes([0,22]))
            remaining, = struct.unpack('<I',second[2:])
            self.assertLessEqual(remaining,deadline-before)
            self.assertGreaterEqual(remaining,deadline-int(time.time()))
            self.assertEqual(request(other,205,b'\1'),b'\0\1')
            other.send(37,position(474,380))
            self.assertEqual(request(other,38,struct.pack('<BBHHB',1,0,785,230,5)),bytes([0,19]))
            self.assertEqual(self.power(t,'stop 1'),'stopped=1')
            self.assertEqual(until(other,0,145),struct.pack('<H',other.actor))
            self.assertEqual(request(other,158),b'\1')
            self.assertEqual(request(other,205,b'\1'),b'\1\1')
            self.assertEqual(request(other,7),b'\1\0')
            other.close()
            cur.execute('SELECT COUNT(*) FROM power_war_ghosts')
            self.assertEqual(cur.fetchone(),(0,))
            # 模拟在本频道还剩数秒的角色。即使没有 158，场次线程也应主动下发 145。
            again = self.login(t,10)
            deadline = int(time.time())+8
            cur.execute('INSERT INTO power_war_ghosts VALUES(1,10,%s)',(deadline,))
            self.enter(again)
            cur.execute('SELECT stamina FROM character_progress WHERE character_id=1')
            stamina = cur.fetchone()
            self.assertEqual(until(again,0,145),struct.pack('<H',again.actor))
            self.assertGreaterEqual(int(time.time()),deadline)
            self.assertEqual(request(again,158),b'\1')
            cur.execute('SELECT COUNT(*) FROM power_war_ghosts')
            self.assertEqual(cur.fetchone(),(0,))
            cur.execute('SELECT stamina FROM character_progress WHERE character_id=1')
            self.assertEqual(cur.fetchone(),stamina)

    def test_desktop(self):
        """在宽屏正式客户端恢复幽灵，核对原倒计时、按键拦截、曲目切换及停战后的角色。"""
        from mysql_fixture import isolated,connect
        from test_characters import CLIENT, ROOT, FIXTURE_PASSWORD, check_frame
        from test_npc import ENTER
        with isolated(console=True) as t, connect(t.config,autocommit=True) as db, db.cursor() as cur:
            self.fixture(t,cur)
            stream = dict(type='stream_inputs')
            # 客户端在选角页确认连接后再登记到期秒，首轮资源装载不占 30 秒。
            events = ENTER[:1]+[stream]+ENTER[1:]+[stream,dict(type='checkpoint',name='ghost'),stream,dict(type='checkpoint',name='alive')]
            path = t.root/'ghost.json'
            path.write_text(json.dumps(events),encoding='utf8')
            args = [str(CLIENT),'--characters','--account','test','--server','%s:%d'%t.address,
                    '--events',str(path),'--inspect']
            env = dict(os.environ,DNF_PASSWORD=FIXTURE_PASSWORD,DNF_CONFIG_DIR=str(t.root))
            timeout = float(os.environ.get('DNF_TEST_UI_TIMEOUT','180'))
            log = t.root/'ghost.log'
            with log.open('w',encoding='utf8') as err, subprocess.Popen(
                args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, text=True,
                cwd=ROOT, env=env,
            ) as client:
                def tick(ms=60, **event):
                    """用普通输入推进离屏客户端，读取可见控件和当前音轨。"""
                    client.stdin.write(json.dumps(dict(ms=ms,inspect_waiting=True,**event))+'\n')
                    client.stdin.flush()
                    self.assertTrue(select.select([client.stdout],[],[],timeout)[0])
                    line = client.stdout.readline()
                    self.assertTrue(line,log.read_text('utf8')[-1400:])
                    return json.loads(line)

                def shot(name):
                    """使用桌面宽屏截图校验真实绘制。"""
                    image=t.root/(name+'.png')
                    state=tick(screenshot=str(image))
                    check_frame(image)
                    if folder := os.environ.get('DNF_GHOST_SCREENSHOTS'):
                        from pathlib import Path
                        (Path(folder)/image.name).write_bytes(image.read_bytes())
                    return state

                try:
                    tick()
                    cur.execute('INSERT INTO power_war_ghosts VALUES(1,1,%s)',(int(time.time())+30,))
                    client.stdin.write('null\n')
                    before = tick()
                    self.assertIn('assault-revival',before['controls'])
                    self.assertEqual(before['stage'],['M_TOWN_GHOST'])
                    tick(keys={'ArrowRight':True})
                    tick(520)
                    tick(keys={'ArrowRight':False})
                    for _ in range(10):
                        time.sleep(.06)
                        tick()
                    ghost=shot('ghost')
                    self.assertIn('town-player-ghost-0',ghost['controls'])
                    self.assertIn('town-player-ghost-1',ghost['controls'])
                    self.assertEqual(ghost['town']['player']['previous_position'],before['town']['player']['previous_position'])
                    client.stdin.write('null\n')
                    tick()
                    self.assertEqual(self.power(t,'stop 1'),'stopped=1')
                    for _ in range(60):
                        time.sleep(.06)
                        if 'assault-revival' not in tick()['controls']:
                            break
                    alive=shot('alive')
                    self.assertNotIn('assault-revival',alive['controls'])
                    self.assertNotIn('town-player-ghost-0',alive['controls'])
                    self.assertNotIn('M_TOWN_GHOST',alive['stage'])
                    tick(keys={'ArrowRight':True})
                    tick(320)
                    moved=tick(keys={'ArrowRight':False})
                    self.assertNotEqual(moved['town']['player']['previous_position'],before['town']['player']['previous_position'])
                    raw,_=client.communicate('null\n',timeout=timeout)
                    self.assertEqual(client.returncode,0,log.read_text('utf8')[-1400:])
                    page=json.loads(raw)['checkpoints']['ghost']
                    text=page['ui']['states'][page['control_names'].index('assault-revival')]['text']
                    self.assertRegex(text,r'^\d+秒后复活$')
                    self.assertTrue(1 <= int(text[:-4]) <= 31)
                finally:
                    if client.poll() is None:
                        client.terminate()
