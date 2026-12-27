"""城主宫殿的 MAP 全量摆放、Citris-60 派生入口和 Rust 战斗回放。"""
from collections import Counter
import json
import os
import re
import struct
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry
from test_sky_dragon import scene
from audit_skycastle_expellers import load_inputs, monster_rows
from reference_pvf import Archive
from reference_ani import parse

COUNTS = {33:3, 34:3, 37:6, 38:6, 39:2, 50:14, 51:13, 70:8, 72:2, 75:10, 78:1,
          80:4, 81:5, 82:4, 83:4, 84:6, 700:39, 701:24, 1100:3, 3000:1, 50006:1, 50007:2, 50094:3}
CARGO = ['cargo','--config','profile.dev.package.dnf-game.opt-level=0',
         '--config','profile.dev.package.dnf-client.opt-level=0','test','--locked','--offline',
         '-p','dnf-game','--lib']


class Palace(unittest.TestCase):
    """先从同版地图独立生成目录，再检查运行时记录。"""

    @classmethod
    def setUpClass(cls):
        """保留每个实际摆放行，两个迷宫共有的地图只算一次。"""
        example = ROOT / 'target/debug/examples/dungeon_object_audit.exe'
        cls.pvf, census = load_inputs(example if example.exists() else None)
        # 直接读 MOB 第四列，不能以项目实际装入的技能反推应测槽号。
        monsters = registry(cls.pvf, 'monster')
        cls.attacks = {}
        for index in COUNTS:
            script = ' '.join(cls.pvf.read(monsters[index]).decode('cp949','replace').split())
            kinds = script.split('[attack kind]')[1].split('[/attack kind]')[0].split()
            motions = re.findall(r"`([^`]*)`",script.split('[attack motion]')[1].split('[/attack motion]')[0])
            if len(kinds) != 12*len(motions):
                raise ValueError((index,kinds,motions))
            cls.attacks[index] = [(bool(int(flag)),bool(path)) for flag,path in zip(kinds[3::12],motions)]
        cls.layout = census['dungeons']['15']
        cls.rooms = set(cls.layout['rooms'] + cls.layout['specified'] + cls.layout['seals'])
        cls.cases, cls.objects = [], Counter()
        for room in sorted(cls.rooms):
            record = census['maps'][str(room)]
            raw = cls.pvf.read(record['path']).decode('cp949','replace')
            cls.objects.update(row[0] for row in record['regular'])
            cls.objects.update(row['index'] for row in record['special'])
            if room==60005:
                cls.seal=next(row for row in record['special'] if row['index']==30507)
            for n, (index, _, scaled, level, _, kind) in enumerate(monster_rows(raw)):
                cls.cases.append([15,room,n,index,level + (28 if scaled else 0),
                                  {'[normal]':0,'[boss]':3}[kind]])

    def test_maps(self):
        """固定领主行、普通休斯、八盏灯、封印图和风扇的缺席。"""
        self.assertFalse(self.layout['errors'])
        self.assertEqual(self.rooms,set(range(2401,2422))|{60005})
        self.assertEqual(Counter(row[3] for row in self.cases),COUNTS)
        self.assertEqual([row for row in self.cases if row[5]],[[15,2408,4,3000,30,3]])
        self.assertEqual([(r[1],r[2],r[5]) for r in self.cases if r[3]==50007],[(2409,2,0),(2416,8,0)])
        self.assertEqual((self.objects[1053],self.objects[269],self.objects[1020]),(8,0,0))
        self.assertEqual(self.objects[30507],1)
        self.assertEqual(self.seal['contents'],[{'HellParty':[[i,50,1] for i in (1,5,6,7,8,9,10,61,62,63,64)]}])

    def test_installed_rows(self):
        """用原版逐字节复核本地包的怪物、物件、APC 和活动行，地砖和通道坐标另由宽屏测试覆盖。"""
        live = Archive.open(ROOT/'dnf-client/Script.pvf')
        for family, ids in [('dungeon', [15]), ('aicharacter', [202]),
                            ('monster', [*COUNTS, 61727, 61459]),
                            ('passiveobject', [*self.objects, *self.layout['gates'], 46003, 48029, 48001, 30072])]:
            source, installed = registry(self.pvf, family), registry(live, family)
            for index in ids:
                path = source[index]
                self.assertEqual(installed[index], path)
                self.assertEqual(live.read(path), self.pvf.read(path), path)
        maps = registry(self.pvf, 'map')
        for room in self.rooms:
            path = maps[room]
            original, actual = self.pvf.read(path), live.read(path)
            for tag in (b'monster', b'monster specific AI', b'passive object', b'NPC', b'dungeon',
                        b'special passive object', b'ai character', b'event monster position',
                        b'background animation', b'animation', b'sound'):
                block = rb'\['+tag+rb'\](.*?)\[/'+tag+rb'\]'
                source_rows = re.findall(block, original, re.S)
                self.assertEqual(bool(source_rows), b'['+tag+b']' in original, (room, tag))
                self.assertEqual(re.findall(block, actual, re.S), source_rows, (room, tag))
        self.assertIn(b'[ai character]\r\n202\r\n954\r\n300\r\n0\r\n`[character]`', live.read(maps[2421]))

    def test_factories(self):
        """执行工厂并抽查派生虚表，防止把休斯当作普通鲁卡斯。"""
        image = Constructors()
        for index, table, update, switch, ai in [
                (80,'e75914','8170c0','817660','817100'), (81,'e7602c','8171e0','8176f0','8171f0'),
                (82,'e76744','817770','8178f0','817290'), (83,'e76e5c','817430','817990','817440'),
                (84,'e751fc','817010','8174f0','817020'), (50007,'e1bf0c','7fd150','7fe190','7fe170'),
                (3000,'e1ccfc','809b30','808e70','809350')]:
            self.assertEqual(dispatch(image,index)[2:],[table,update,switch,ai])

    def test_lord_audio(self):
        """809130 写入的随机受击音及 8084D0 的悬浮音须随受击声增量包挂载，逐项核实原 WAV。"""
        from reference_npk import filename_key
        from test_hellparty_resources import entries
        from version_manifest import load_sources
        import xml.etree.ElementTree as ET
        source, installed = load_sources()['client'], ROOT/'dnf-client'
        xml = {n.attrib['ID']: n for n in ET.fromstring((source/'audio.xml').read_bytes())}
        children = [n.attrib['TAG'] for n in xml['R_ZIEG_DMG']]
        self.assertEqual(children, ['ZIEG_DMG_01', 'ZIEG_DMG_02'])
        names = [*children, 'ZIEG_FLOAT_LOOP', 'ZIEG_DIE_VOICE']
        files = {xml[tag].attrib['FILE'].lower().replace('\\', '/') for tag in names}
        manifest = json.loads((installed/'monster-hit-audio.json').read_bytes())
        self.assertLessEqual({'R_ZIEG_DMG', *names}, set(manifest['tags']))
        package, = [p for p in manifest['packages'] if files <= set(p['entries'])]
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        original = dict(entries(source/'SoundPacks/sounds_mon_act2.npk', key, files))
        self.assertEqual(set(original), files)
        self.assertEqual(dict(entries(installed/package['path'], key, files)), original)

    def test_attack_gate(self):
        """执行 50B789 的逐槽过滤，隔离字段读取和 +62C 的后续距离与概率判定。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m, obj, _, calls, stub = scene()
        table, base = 0x2020000, 0x2030000
        m.write(obj, table)
        m.write(table+0x62c,0x2040000)
        m.cpu.mem_write(0x402180,bytes.fromhex('8b01 c3'))
        stub(0x2040000,1,1)
        stub(0x407070,1)
        for index, slots in self.attacks.items():
            calls.clear()
            m.write(obj+0x2610,base,base+96*len(slots))
            for i,(enabled, _) in enumerate(slots):
                m.write(base+96*i,int(enabled))
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI,obj)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.cpu.emu_start(0x50b789,0x50b7f1,count=500)
            self.assertEqual([c[1] for c in calls if c[0]==0x2040000],
                             [i for i,(enabled, _) in enumerate(slots) if enabled],index)
        self.assertEqual([(m,i) for m,row in self.attacks.items() for i,(_,body) in enumerate(row) if not body],[(70,1)])

    def test_copy_gate(self):
        """隔离 8084D0 和 809130，保留控制者、类型、分身哨兵和任务表查询。"""
        m, obj, _, calls, stub = scene()
        vt, actor, book, rows, quest = 0xe1ccfc, 0x2020000, 0x2030000, 0x2040000, 0x2050000
        m.write(obj, vt)
        for address, count in [(0x506f50,0),(m.read(vt+0x118),4),(m.read(vt+0x618),1),
                               (0xbc3b90,0),(0x808240,0),(0xc5abcd,0),(0x403410,2)]:
            stub(address, count)
        stub(m.read(vt+0x16c),0,actor)
        for local in (0, actor):
            m.write(0x10dc134, local)
            for kind in (0, 1, 3, 8):
                m.write(obj+0x2268, kind)
                for copy in (0, actor, 0xcdcdcdcd):
                    calls.clear()
                    m.write(obj+0x3030, copy)
                    m.call(m.read(vt+0x17c), obj)
                    self.assertEqual(calls.count((0x808240,)), int(bool(local) and kind in (3,8) and not copy))
                    self.assertIn((m.read(vt+0x118), 0xe6bc74, 0xb1fe, 0, 0), calls)
                    self.assertIn((m.read(vt+0x618), 15), calls)
        self.assertEqual(m.cpu.mem_read(0xe6bc74, 30).decode('utf-16-le'), 'ZIEG_FLOAT_LOOP')
        self.assertEqual(m.cpu.mem_read(0xe6bd08, 20).decode('utf-16-le'), 'R_ZIEG_DMG')
        self.assertEqual(m.cpu.mem_read(0xe6bce8, 28).decode('utf-16-le'), 'ZIEG_DIE_VOICE')
        m.write(0x108c70c, book)
        m.write(book+8,rows,rows+12)
        m.write(rows,quest)
        for index in (19,20,21,4312):
            m.write(quest,index)
            m.call(0x809130,obj)
            self.assertEqual(m.read(obj+0x302c)&255,int(index!=20))
        self.assertEqual(m.cpu.mem_read(0xe6bed8,12).decode('utf-16-le'),'......')

    def test_lord_attack_rate(self):
        """执行状态八的三个分支，记录 4C8F20 入参，再交给原移动辅助链验证实际动画速度。"""
        from reference_movement_control_exe import OriginalMovementControl
        from test_character_movement_control import source
        m, obj, _, calls, stub = scene()
        vt, args, words = 0xe1ccfc, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(args+4, words)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for addr, size in [(0x50ef20,4),(0x4c8f20,6),(0x808430,0),(0xad9bc0,1)]:
            stub(addr, size)
        for offset, size in [(0x118,4),(0x11c,1),(0x3b0,1),(0x104,10)]:
            stub(m.read(vt+offset), size)
        self.assertEqual(m.read(vt+0x4bc), 0x4c8f20)
        movement = OriginalMovementControl()
        for slot, name, frame, ms in [(0,'attack',3,760),(1,'cast',2,200),(1,'cast',5,650),
                                      (1,'cast',6,800),(2,'donova',3,1000),(2,'donova',4,1080)]:
            m.write(words+4, slot)
            m.write(obj+0x20dc, slot)
            calls.clear()
            m.call(m.read(vt+0x238), obj, 8, args, 0, 0)
            rates, = [c[1:] for c in calls if c[0] == 0x4c8f20]
            case = source()
            case['rates']['2'] = 800
            case['operations'] = [dict(kind='rates', sources=rates[:2], fixed_rates=rates[2:4],
                                       multipliers=struct.unpack('<ff',struct.pack('<II',*rates[4:])))]
            actual, = movement.run_movement(case)
            self.assertEqual(actual['movement']['animation_rate'], 1000)
            ani = parse(self.pvf.read(f'monster/lordoflight/lol/{name}.ani'))
            self.assertEqual(sum(p['value']['value'] for f in ani['frames'][:frame]
                                 for p in f['parameters'] if p['tag']=='[DELAY]'), ms)
        for name, ms in [('ef_laserwind',480),('ef_laserring',320)]:
            ani = parse(self.pvf.read(f'monster/lordoflight/lol/{name}.ani'))
            self.assertEqual(sum(p['value']['value'] for f in ani['frames']
                                 for p in f['parameters'] if p['tag']=='[DELAY]'), ms)
        calls.clear()
        m.call(m.read(vt+0x238), obj, 5, args, 0, 0)
        self.assertEqual([c[1] for c in calls if c[0] == m.read(vt+0x11c)], [0xb1fe,0xb1ff,0xb200])

    def test_guard_callback(self):
        """保留 +274 原分派，替换分配器和场景接口，核对护盾生成顺序、相对坐标和 STUCK。"""
        m, obj, _, calls, stub = scene()
        vt, effect, table = 0xe1ccfc, 0x2020000, 0xd248f4
        m.write(obj, vt)
        self.assertEqual(m.read(vt+0x274), 0x8098d0)
        for offset, value in [(0x98,410), (0x9c,260), (0xa0,20), (0xcc,1)]:
            stub(m.read(vt+offset), 0, value)
        for offset, args in [(0xc8,1), (0x8c,3), (0x4c,0)]:
            stub(m.read(table+offset), args, effect)
        for addr, args in [(0x401e80,0), (0xade260,3), (0x4a1690,3), (0x51f090,7),
                           (0x521b70,1), (0x50a220,3)]:
            stub(addr, args, effect)
        for shield in (0,1):
            for stuck in (0,1):
                m.write(obj+0x3034, shield)
                calls.clear()
                m.call(m.read(vt+0x274), obj, 0, 0, stuck)
                self.assertEqual(calls[-1], (0x50a220,0,0,stuck))
                self.assertEqual(calls.count((m.read(table+0x8c),410,261,20)), shield)
                self.assertEqual(calls.count((0x521b70,obj)), shield)

    def test_copy_removal(self):
        """809A00 的来源、分身有效性、任务快照、控制权和 48001 模式均由原指令判定。"""
        m, obj, _, calls, stub = scene()
        vt, copy, actor = 0xe1ccfc, 0x2020000, 0x2030000
        m.write(obj,vt)
        m.write(copy,vt)
        m.write(obj+0x1f0,20)
        m.write(obj+0x2268,3)
        for address, count, result in [(0x505d10,1,0),(0x809610,0,0),(0x539a70,4,0),
                                        (0x4a5d00,3,0),(0x4a5d70,1,0),(0x4a5db0,0,1),
                                        (0x408480,0,460),(0x408490,0,280),(0x4a7760,0,copy),
                                        (0x4bb110,0,actor),(0x4fa8f0,13,0)]:
            stub(address,count,result)
        for ref in (0,0xcdcdcdcd,copy):
            for reveal in (0,1):
                for local in (0,actor):
                    calls.clear()
                    m.write(0x10dc134,local)
                    m.write(obj+0x302c,reveal,ref)
                    m.call(m.read(vt+0x168),obj,obj)
                    visible = ref == copy and reveal == 1
                    self.assertEqual((0x809610,) in calls,not visible)
                    self.assertEqual((0x4a5d00,460,280,20) in calls,visible)
                    self.assertEqual((0x539a70,0xe6bed8,1,10000,0) in calls,visible)
                    self.assertEqual([c[1:3] for c in calls if c[0]==0x4fa8f0],
                                     [(48001,1)] if visible and local else [])

    def test_appendage_order(self):
        """运行 57A020 的插入和 7FD610 的选择，停止于力量计算之前。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESI
        m, sius, _, calls, stub = scene()
        target, bag, data = 0x2020000, 0x2030000, 0x2040000
        entries = [0x2050000, 0x2051000, 0x2052000]
        vt, effect = 0xe1bf0c, 0xd201ec
        m.write(sius, vt)
        m.write(target, vt)
        m.write(target+0x1b90,bag)
        m.write(bag+4,data,data,data+16)
        stub(m.read(effect+0x5c),1)
        stub(m.read(effect+0x64),1)
        stub(m.read(vt+0x2c),1,1)
        stub(m.read(vt+0x56c),2)
        stub(m.read(vt+0x53c))
        stub(m.read(vt+0x434),1,1)
        chosen = []
        def observe(cpu, address, size, user):
            """观察 +64(0) 的实例和 +430 的状态编号。"""
            if address == 0x7fd7f1:
                chosen.append(cpu.reg_read(UC_X86_REG_ECX))
            else:
                chosen.append(cpu.reg_read(UC_X86_REG_ESI))
                cpu.emu_stop()
        for pc in (0x7fd7f1,0x7fd81d):
            m.cpu.hook_add(UC_HOOK_CODE, observe, begin=pc, end=pc)
        for i, entry in enumerate(entries):
            m.write(entry,effect)
            m.write(entry+0x52,int(i!=0))
            m.call(0x57a020,bag,entry,0)
        self.assertEqual([m.read(data+4*i) for i in range(3)],entries)
        for first, second in [entries[1:],entries[:0:-1]]:
            m.write(data+4,first,second)
            chosen.clear()
            m.call(0x7fd610,sius,target,0,0)
            self.assertEqual(chosen,[first,12])
        self.assertEqual([i for i in range(17) if m.call(0x523c10,0,i)==17],[12,13,14])

    def test_percentage(self):
        """隔离公共防御，保留虚表 +32C、x87 单精度乘数和原向零截断。"""
        for table, offset, flag, expected in [(0xe1ccfc,0x3034,1,69),(0xe75914,0x304d,0,0)]:
            m, obj, _, _, stub = scene()
            src, atk, out = 0x2020000,0x2030000,0x2040000
            m.write(obj,table)
            m.write(src,table)
            stub(0x5067a0,2,0)
            stub(m.read(table+0x1a8),0,atk)
            m.write(obj+offset,flag)
            m.write(out,100)
            m.call(m.read(table+0x32c),obj,out,src)
            self.assertEqual(m.read(out),expected)

    def test_rising_clock(self):
        """8091A0 的严格大于和空目标时也更新基准。"""
        m, obj, _, calls, stub = scene()
        m.write(obj,0xe1ccfc)
        m.write(obj+0x3018,100)
        m.write(obj+0x2430,0)
        stub(m.read(0xe1ccfc+0x23c),0,0)
        stub(0xbc3b90,0,15100)
        m.call(0x8091a0,obj)
        self.assertEqual(m.read(obj+0x3018),100)
        m.write(obj+0x3018,99)
        m.call(0x8091a0,obj)
        self.assertEqual(m.read(obj+0x3018),15100)

    def test_scene(self):
        """检查两套布局与事件投放，再通过正式绘制器核对像素。"""
        subprocess.run(CARGO[:-2]+['dnf-server','--','palace_layout_and_seal','palace_escort'],cwd=ROOT,check=True)
        subprocess.run(CARGO[:-2]+['dnf-client','--lib','--','palace_pixels','palace_jol_pixels',
                                  'palace_jol_identity','character_statue_pixels','palace_object_audio'],cwd=ROOT,check=True)

    def test_runtime(self):
        """按真实摆放验证两向攻击和独立自然回放，后者只统计实际发动过的槽。"""
        subprocess.run(CARGO+['--','::palace::','::palace_'],cwd=ROOT,check=True)
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            # 参考服 AppendEventMonsters 借用普通摆放行并使用基准等级。第二类只模拟通知。
            events=[[15,2401,0,index,28,0] for index in (61727,61459)]
            (folder/'cases.json').write_text(json.dumps(self.cases+events))
            subprocess.run(CARGO+['monster_action_audit','--','--ignored'],cwd=ROOT,
                           env=dict(os.environ,MONSTER_AUDIT=temp,PALACE_PROBES="1"),check=True)
            rows=list(map(json.loads,(folder/'combat.jsonl').read_text(encoding='utf-8').splitlines()))
        self.assertEqual([r['case'] for r in rows],self.cases+events)
        rows,extra=rows[:-2],rows[-2:]
        self.assertEqual([len(r['slots']) for r in extra],[1,0])
        self.assertTrue(all(p['exited'] for p in extra[0]['slots'][0]['plays']))
        self.assertEqual(sum(len(r['slots']) for r in rows),318)
        enabled, disabled, seen = set(), set(), set()
        for row in rows:
            index = row['case'][3]
            states = {i for probe in [row['natural'], *row['probes']] for i in probe['states']}
            seen.update((index, i) for i in states)
            expected_slots = {i:flag for i,(flag,body) in enumerate(self.attacks[index]) if body}
            self.assertEqual({s['slot']:s['enabled'] for s in row['slots']}, expected_slots, row['case'])
            self.assertEqual(states, {i for i,flag in expected_slots.items() if flag}, row['case'])
            for slot in row['slots']:
                (enabled if slot['enabled'] else disabled).add((index, slot['slot']))
                self.assertEqual(len(slot['plays']),2)
                self.assertTrue(all(p['exited'] for p in slot['plays']),row['case'])
                expected={(81,0):{30549},(82,0):{23008,23016},(3000,1):{46003,48029}}
                for play in slot['plays']:
                    objects={o[0] for o in play['objects']}
                    self.assertLessEqual(expected.get((row['case'][3],slot['slot']),set()),objects)
        self.assertEqual(disabled, {(50, 1), (72, 1), (72, 2)})
        self.assertEqual(len(enabled), 39)
        self.assertEqual(sum(slot['enabled'] for row in rows for slot in row['slots']), 300)
        self.assertEqual({index for index, _ in enabled}, set(COUNTS))
        self.assertEqual(seen, enabled)
        self.assertTrue(any(probe['states'] for probe in [extra[0]['natural'], *extra[0]['probes']]))


if __name__=='__main__':
    unittest.main()
