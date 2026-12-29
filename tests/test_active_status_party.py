"""两进程、两条真实频道连接与 NUDP 回环。状态输入只编入 Rust 测试程序。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
import mysql_database
import subprocess
import unittest
import test_characters as characters
import test_party as party
from test_dungeon_session import gate_events, return_to_selection
import test_town_presence as town


def build_test_program():
    """从 Cargo 编译产物读取测试程序地址，避免选到旧哈希。"""
    result = subprocess.run(['cargo','test','--offline','--locked','-p','dnf-client','--lib',
                             '--no-run','--message-format=json'], cwd=characters.ROOT,
                            stdout=subprocess.PIPE, check=True)
    return next(row['executable'] for row in map(json.loads,result.stdout.splitlines())
                if row.get('executable') and row['target']['name']=='dnf_client')


class ActiveStatusParty(unittest.TestCase):
    """复用隔离的临时证书、端口和数据库。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    player = party.PartyTests.player

    @classmethod
    def setUpClass(cls):
        """先构建测试客户端，避免临时频道已启动后再等待 Cargo 编译。"""
        cls.program = build_test_program()

    def run_actor(self, program, account, events):
        """只有本机测试进程可运行附加输入，返回正式会话实际观察值。"""
        path=self.root/(account+'.json')
        path.write_text(json.dumps(events),encoding='utf8')
        args=['--characters','--account',account,'--server','%s:%d'%self.address,
              '--events',str(path),'--inspect']
        config = self.root / account
        config.mkdir(exist_ok=True)
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(config))
        if program:
            env['DNF_STATUS_TEST_ARGS']=json.dumps(args)
            command=[program,'--nocapture','--exact','characters::status_test::replay']
        else:
            command=[str(characters.CLIENT),*args]
        result=subprocess.run(command,cwd=characters.ROOT,env=env,capture_output=True,timeout=90)
        out=result.stdout.decode('utf8',errors='replace')
        self.assertEqual(result.returncode,0,result.stderr.decode('utf8',errors='replace')+out[-400:])
        return json.JSONDecoder().raw_decode(out[out.index('{'):])[0]['checkpoints']

    def room(self):
        """两端使用同一组入场事件，按服务端确认同步。"""
        sync=dict(type='wait_server')
        def wait(**fields):
            """只按活动对象的实际字段放行。"""
            return dict(type='wait_status',**fields)
        def shot(name):
            """记录对应客户端的现场。"""
            return dict(type='checkpoint',name=name)
        def status(index,remove=False):
            """测试入口只请求本人的状态，未接触对方对象。"""
            return dict(type='fixture_status',id=index,remove=remove)
        gate=gate_events()
        load=[wait(room=True),dict(type='tick',milliseconds=1000),sync,dict(type='tick',milliseconds=2400)]
        host=gate[:-6]+town.walk('Right',970)+[wait(town_player='城镇队员'),
            party.gate_pointer(224),party.gate_pointer(8),
            dict(type='mouse',down=True),dict(type='mouse',down=False),
            dict(type='click',control='party-request'),sync,wait(party_size=2,connected=True)]
        host+=gate[-6:]+[dict(type='click',control='worldmap-start'),sync]+load
        guest=gate[:-6]+[wait(invitation=True),dict(type='pointer',x=290,y=280),
            dict(type='mouse',down=True),dict(type='mouse',down=False),sync,
            wait(party_size=2,connected=True),wait(worldmap=True)]+load
        return gate, host, guest, wait, shot, status, sync

    def run_room(self, program, accounts, host, guest):
        """同步收集两端输出，保留出错一方的诊断。"""
        with ThreadPoolExecutor(max_workers=2) as pool:
            jobs=[pool.submit(self.run_actor,program,a,e) for a,e in zip(accounts,[host,guest])]
            errors=[str(j.exception()) for j in jobs if j.exception()]
            self.assertFalse(errors,errors)
            return [j.result() for j in jobs]

    def party_flask(self, item):
        """只有队长持有药水。队员就绪后队长用快捷键，两端各取本人的现场。"""
        from test_skill_quickslot import key
        accounts = [self.player(name, False) for name in ('城镇队长', '城镇队员')]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=50')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                       "SELECT character_id,0,3,?,1 FROM characters WHERE name='城镇队长'", (item,))
        _, host, guest, wait, shot, status, sync = self.room()
        tick = dict(type='tick', milliseconds=250)
        host += [wait(member_status='[haste]'), shot('before'), key('Digit1', True),
                 key('Digit1', False), sync, tick, shot('active'), status(13),
                 wait(party_size=1)]
        guest += [shot('before'), status(12), wait(member_status='[bless]'), tick,
                  shot('active'), *return_to_selection()]
        return self.run_room(self.program, accounts, host, guest)

    def test_weapon_circle(self):
        """火蜥蜴药水在双方的武器层只生成一次火属性效果。"""
        self.check_weapon_circle(1017, [255, 0, 0])

    def test_ice_circle(self):
        """雪杰克药水在双方的武器层只生成一次冰属性效果。"""
        self.check_weapon_circle(1018, [0, 0, 255])

    def check_weapon_circle(self, item, expected):
        """检查接收前后颜色和实例数，避免漏掉或重复处理同一命中。"""
        for state in self.party_flask(item):
            self.assertEqual(state['before']['dungeon']['weapon_colors'], [])
            self.assertEqual([color[:3] for _, color in state['active']['dungeon']['weapon_colors']],
                             [expected], state['active']['dungeon'].get('position'))

    def test_party_stats(self):
        """食人魔药水在队长和队员的属性面板各增加一次力量。"""
        for state in self.party_flask(1028):
            before, after = [state[page]['game_ui']['status']['attributes']['values']['[physical attack]']['base']
                             for page in ('before', 'active')]
            self.assertEqual(after, before + 15)

    def test_equipment_apc_sync(self):
        """只向穿戴 26116 的队长提供受击事件。队员必须从 2D、2E 恢复同一角色。"""
        accounts = [self.player('城镇队长', False, title=26116), self.player('城镇队员', False)]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=55')
        _, host, guest, wait, shot, status, sync = self.room()
        tick = dict(type='tick', milliseconds=16)
        host += [wait(member_status='[haste]'), dict(type='fixture_summon_hit'), tick, sync,
                 tick, dict(type='tick', milliseconds=5000), tick, shot('local'), wait(party_size=1)]
        guest += [status(12), wait(member_summon=20405), tick, shot('remote'), *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)
        ids = []
        for state, controlled in ((a['local'], True), (b['remote'], False)):
            dungeon = state['dungeon']
            summons = [s for s in dungeon['summons'] if s['index'] == 20405]
            actors = [m for m in dungeon['apcs'] if m['index'] == 20405]
            self.assertEqual((len(summons), len(actors)), (1, 1))
            actor = actors[0]
            self.assertEqual(actor['identity'], summons[0]['network'])
            self.assertEqual(actor['identity'][0], 0x111)
            self.assertEqual(actor['master'], summons[0]['owner'][1])
            self.assertEqual(actor['controlling'], controlled)
            self.assertTrue(actor['appearance_synced'])
            self.assertGreater(actor['hp'], 0)
            ids.append((actor['identity'], actor['master'], actor['max_hp'], actor['equipment']))
        self.assertEqual(*ids)

    def test_equipment_scripted_summons(self):
        """26233 的两条独立概率召唤都必须通过 15 和 16 到达另一端。"""
        accounts = [self.player('城镇队长', False, title=26233), self.player('城镇队员', False)]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=45')
        _, host, guest, wait, shot, status, sync = self.room()
        tick = dict(type='tick', milliseconds=16)
        host += [wait(member_status='[haste]'), dict(type='fixture_summon_hit', attack=True, count=2),
                 tick, sync, tick, dict(type='tick', milliseconds=5000), tick, shot('local'), wait(party_size=1)]
        guest += [status(12), wait(member_summon=61729), wait(member_summon=61730), tick,
                  shot('remote'), *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)
        pairs = []
        for state in (a['local'], b['remote']):
            room = state['dungeon']
            summons = sorted(room['summons'], key=lambda s: s['index'])
            self.assertEqual([s['index'] for s in summons], [61729, 61730])
            self.assertNotEqual(summons[0]['network'], summons[1]['network'])
            for s in summons:
                rows = [m for m in room['battle']['monsters'] if m['identity'] == s['network']]
                self.assertEqual(len(rows), 1)
                self.assertEqual((rows[0]['source'], rows[0]['index'], rows[0]['level'], rows[0]['team']),
                                 (s['owner'], s['index'], 45, 0))
                self.assertGreater(rows[0]['hp'], 0)
            pairs.append([(s['network'], s['owner']) for s in summons])
        self.assertEqual(*pairs)

    def test_summon_sync(self):
        """仅队长装备 14897。队员必须收到正式召唤阵和怪物对象号，不能靠本地时钟自行生成。"""
        accounts=[self.player(name,False) for name in ['城镇队长','城镇队员']]
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE characters SET level=45')
            db.executemany(
                'INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                "SELECT character_id,?,?,?,?,? FROM characters WHERE name='城镇队长'",
                [(3, 12, 14897, 0, 1), (0, 73, 3033, 20, 0)])
        _,host,guest,wait,shot,status,sync=self.room()
        host += [wait(member_status='[haste]'),dict(type='tick',milliseconds=16),sync,
                 dict(type='tick',milliseconds=16),dict(type='tick',milliseconds=5000),
                 shot('local'),wait(party_size=1)]
        guest += [status(12),wait(member_summon=1000),shot('remote'),*return_to_selection()]
        a,b=self.run_room(self.program,accounts,host,guest)
        summons=a['local']['dungeon']['summons']
        self.assertEqual(len(summons),1)
        self.assertEqual(summons,b['remote']['dungeon']['summons'])
        self.assertEqual(summons[0]['network'][0],0xf000)
        self.assertNotEqual(summons[0]['network'][1],0xffff)
        self.assertTrue(summons[0]['waiting'])
        # 两端都必须实际创建战斗对象，不能只收到召唤阵通知。
        for state in (a['local'], b['remote']):
            actors = [m for m in state['dungeon']['battle']['monsters']
                      if m['identity'] == summons[0]['network']]
            self.assertEqual(len(actors), 1)
            self.assertEqual(actors[0]['source'], summons[0]['owner'])
            self.assertEqual((actors[0]['index'], actors[0]['team']), (1000, 0))
            self.assertGreater(actors[0]['hp'], 0)

    def test_equipment_reduction_swordman(self):
        """核对鬼剑士两件武器的耐久请求。"""
        self.check_reduction(0, (27550, 27568))

    def test_equipment_reduction_fighter(self):
        """核对格斗家两件武器的耐久请求。"""
        self.check_reduction(1, (29362, 39393))

    def test_equipment_reduction_gunner(self):
        """核对神枪手两件武器的耐久请求。"""
        self.check_reduction(2, (32292, 32307))

    def test_equipment_reduction_priest(self):
        """核对圣职者两件武器的耐久请求。"""
        self.check_reduction(4, (36254, 36271))

    def check_reduction(self, job, items):
        """按职业隔离临时频道，进图注入攻击成功，核对同一冷却只扣一次。"""
        gate, _, _, wait, shot, _, sync = self.room()
        events = gate + [dict(type='click', control='worldmap-start'), wait(room=True),
                         dict(type='tick', milliseconds=1000), sync, dict(type='tick', milliseconds=2400),
                         wait(durability=2), dict(type='fixture_weapon_wear'),
                         dict(type='tick', milliseconds=16), wait(durability=1), shot('worn')]
        path = self.root / 'characters.json'
        for index, item in enumerate(items):
            with self.subTest(item=item):
                name = '磨损' + '甲乙'[index]
                account = self.player(name, False, job)
                with closing(mysql_database.Session(path)) as db, db:
                    db.execute('UPDATE characters SET level=60 WHERE name=?', (name,))
                    db.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                               'SELECT character_id,3,9,?,2 FROM characters WHERE name=?', (item, name))
                self.run_actor(self.program, account, events)
                with closing(mysql_database.Session(path)) as db:
                    self.assertEqual(db.execute('SELECT durability FROM character_items WHERE '
                                                'space=3 AND slot=9 AND item_id=?', (item,)).fetchall(), [(1,)])

    def test_consecutive_equipment_effects(self):
        """同帧发送两条 2D。以稍后的状态作为收包标记，两条 15 均须安装且不能重复创建。"""
        accounts = [self.player(name, False) for name in ['城镇队长', '城镇队员']]
        _, host, guest, wait, shot, status, sync = self.room()
        host += [wait(member_status='[haste]'), dict(type='fixture_equipment', send=True),
                 dict(type='tick', milliseconds=16), status(13), shot('local'), wait(party_size=1)]
        guest += [dict(type='fixture_equipment', send=False), status(12),
                  wait(member_status='[bless]'), shot('remote'), *return_to_selection()]
        a, b = self.run_room(self.program, accounts, host, guest)
        self.assertEqual(a['local']['dungeon']['passive_objects'], [30065, 30065])
        self.assertEqual(b['remote']['dungeon']['others'][0]['passive_objects'], [30065, 30065])
        self.assertEqual(b['remote']['dungeon']['passive_objects'], [])

    def test_object_sync(self):
        """双方只预置 8854，验证 33、17 和 15 确实跨两条 NUDP 连接传递。"""
        accounts=[self.player(name,False) for name in ['城镇队长','城镇队员']]
        _,host,guest,wait,shot,status,sync=self.room()
        host += [wait(member_status='[haste]'),dict(type='fixture_object',send=True),
                 dict(type='tick',milliseconds=16),dict(type='tick',milliseconds=16),
                 shot('local'),wait(party_size=1)]
        guest += [dict(type='fixture_object',send=False),shot('before'),status(12),
                  wait(member_object=30389),shot('remote'),*return_to_selection()]
        a,b=self.run_room(self.program,accounts,host,guest)
        self.assertEqual(b['before']['dungeon']['others'][0]['passive_objects'],[8854])
        self.assertEqual(a['local']['dungeon']['passive_objects'],[30389])
        self.assertEqual(b['remote']['dungeon']['others'][0]['passive_objects'],[30389])
        self.assertEqual(b['remote']['dungeon']['passive_objects'],[])

    def test_sync(self):
        """自控状态、远端显示、可靠耐久同步、数据库扣一次与重新登录。"""
        accounts=[self.player(name,False) for name in ['城镇队长','城镇队员']]
        dbpath=self.root/'characters.json'
        with closing(mysql_database.Session(dbpath)) as db,db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                       'SELECT character_id,3,9,27000,2 FROM characters')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           "SELECT character_id,3,?,?,1 FROM characters WHERE name='城镇队长'",
                           [(11, 10000), (12, 14000), (13, 12000), (14, 18000)])
        gate,host,guest,wait,shot,status,sync=self.room()
        shake = []
        for key in ['ArrowLeft', 'ArrowRight', 'KeyX']:
            for down in [True, False]:
                shake.extend([dict(type='key_state', key=key, down=down), dict(type='tick', milliseconds=16)])
        host += [wait(member_status='[haste]'),dict(type='fixture_hit',send=True),
                 wait(member_status='[slow]',member_damage=True),shot('attack'),
                 status(1),dict(type='tick',milliseconds=16),*shake,status(17),status(10),wait(durability=1),
                 shot('worn'),wait(member_status='[bless]'),status(1,True),status(11),
                 dict(type='tick',milliseconds=550),shot('blood'),status(2),wait(member_status='[confuse]'),
                 dict(type='fixture_status',id=7,level=1),dict(type='tick',milliseconds=1050),shot('stone'),wait(party_size=1)]
        guest += [dict(type='fixture_hit',send=False),shot('before'),status(12),
                  wait(member_status='[freeze]',member_state='Down'),wait(member_durability=1),
                  shot('worn'),status(13),wait(member_status='[bleeding]'),wait(member_status='[poison]'),shot('blood'),
                  status(15),wait(member_status_object=48011,member_damage=True),shot('stone'),
                  *return_to_selection()]
        a,b=self.run_room(self.program,accounts,host,guest)
        hit=a['attack']['dungeon']['others'][0]
        report=hit['damage_report']
        target=b['worn']['dungeon']
        self.assertEqual(report['hp'],target['hp'])
        self.assertEqual(report['hp'],hit['hp'])
        self.assertGreater(report['applied'],0)
        self.assertEqual(report['applied'],b['before']['dungeon']['hp']-target['hp'])
        self.assertIn('[slow]',target['statuses'])
        self.assertEqual(hit['statuses']['[slow]'][0]['source']['identity'],report['attacker'])
        remote=b['worn']['dungeon']['others'][0]
        local=a['worn']['dungeon']
        for actor in (local,remote):
            self.assertEqual(actor['state'],'Down')
            self.assertEqual(actor['statuses']['[freeze]'][0]['shake'],500)
        for k in ('[freeze]','[weapon break]','[armor break]'):
            for field in ('source','duration','parameters','level'):
                self.assertEqual(remote['statuses'][k][0][field],local['statuses'][k][0][field])
        self.assertNotIn('[freeze]',b['blood']['dungeon']['others'][0]['statuses'])
        for actor in (a['blood']['dungeon'], b['blood']['dungeon']['others'][0]):
            self.assertEqual(actor['status_layers'].count('common/activestatus/animation/bleeding.ani'), 1)
        self.assertLess(a['blood']['dungeon']['hp'],local['hp'])
        self.assertEqual(a['blood']['dungeon']['hp'],b['blood']['dungeon']['others'][0]['hp'])
        stone=b['stone']['dungeon']['others'][0]
        self.assertEqual(stone['status_object'],48011)
        self.assertEqual(stone['damage_report']['hp'],a['stone']['dungeon']['hp'])
        with closing(mysql_database.Session(dbpath)) as db:
            rows=db.execute('SELECT name,durability FROM character_items JOIN characters USING(character_id) '
                            'WHERE space=3 AND slot=9').fetchall()
            armor = dict(db.execute('SELECT slot, durability FROM character_items '
                                    'WHERE space=3 AND slot BETWEEN 11 AND 14'))
        self.assertEqual(dict(rows),{'城镇队长':1,'城镇队员':2})
        self.assertEqual(sorted(armor.values()), [0, 1, 1, 1])
        self.assertEqual(armor, {e['slot']:e['durability'] for e in remote['equipment']
                                 if 11 <= e['slot'] <= 14})
        self.run_actor(None,accounts[0],gate[:3]+[wait(durability=1),shot('login')])


if __name__=='__main__':
    unittest.main()
