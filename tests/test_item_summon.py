"""用原 PVF、临时角色和独立频道校验物品召唤、扣料和通关经验。"""
from contextlib import closing
import json
import os
import mysql_database
import struct
import subprocess
import unittest

import test_consumable_recovery as recovery
import test_dungeon_battle
from test_characters import ROOT
from reference_dungeon_exe import DungeonMachine, loading_data


class Channel(unittest.TestCase):
    """只使用临时频道与临时角色，结束时回收本用例数据库。"""
    for method in ('setUp','start','stop','tearDown','peer','create','ui','loading_peer'):
        locals()[method] = getattr(recovery.RecoveryChannel,method)

    def test_shortcuts(self):
        """同一局由快捷键实际使用怪物、人偶、德利拉和经验药，核对客户端与频道。"""
        self.create()
        rows=[(3,1015,1),(4,1145,1),(5,2600154,1),(6,7559,1),(73,3035,1)]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=50')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters',rows)
        events=recovery.dungeon.gate_events()
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        for number in range(1,5):
            name='Digit'+str(number)
            events += [recovery.key(name, True), recovery.key(name, False), dict(type='wait_server'),
                       dict(type='tick', milliseconds=32)]
        events += [dict(type='tick', milliseconds=1700),dict(type='wait_server'),
                   dict(type='tick', milliseconds=280),dict(type='checkpoint', name='used')]
        used=self.ui(events,'summon')[0]['checkpoints']['used']
        bag=used['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual({int(i):v['additional'] for i,v in bag.items() if int(i)>=3},{4:1})
        room=used['dungeon']
        self.assertEqual(sorted(v['index'] for v in room['summons']),[1,5603])
        self.assertEqual(len(room['field_npcs']),1)
        self.assertEqual(room['experience_percent'],100)
        self.assertTrue(all(v['network'] for v in room['summons']))
        self.assertEqual([v['index'] for v in room['apcs']],[5603])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id FROM character_timed_items WHERE kind=1').fetchall(),[(7559,)])

    def test_apc_room_credit(self):
        """真实频道按原 2E 记录人偶，换图后认可击杀，17 退场后拒绝继续使用同一身份。"""
        from reference_nudp_exe import OriginalNudp
        peer, values = self.loading_peer(materials=[(3, 7302, 1)])
        peer.send(40, values)
        self.assertEqual(peer.receive(), (0, 30, b''))
        peer.send(47, struct.pack('<HB', 3, 0) + values[:4])
        self.assertEqual(peer.receive(), (1, 47, bytes([1, 3, 0, 0])))
        self.assertEqual(peer.receive()[:2], (0, 14))
        native = OriginalNudp()
        apc = 0x4321
        body = struct.pack('<HHBHhhhBBHH3xhBBBBi', 15401, 0, 1, apc, 280, 180, 0, 1, 0,
                           0x111, self.dungeon_actor, 120, 1, 1, 2, 0, 300000)
        peer.sock.sendall(native.message(2, 0x2e, body))
        room, rows, _, _ = self.first_room

        def kill(uid):
            """以 APC 为击杀者，实际提交人为地图控制席位。"""
            peer.send(42, struct.pack('<HH25x', uid, apc))
            kind, opcode, packet = peer.receive()
            self.assertEqual((kind, opcode, struct.unpack_from('<H', packet)[0]), (0, 38, uid))
            self.assertEqual(peer.receive()[:2], (0, 37))

        for row in rows:
            kill(row[2])
        other, gate = ((1, 0), (1070, 216)) if room == 3 else ((0, 0), (48, 233))
        peer.send(48, struct.pack('<BBII28x', *other, *gate))
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, tuple(body[:2])), (0, 29, other))
        rows = list(struct.iter_unpack('<HBHHBBBB', body[11:11+11*body[10]]))
        currency, skills = loading_data(self.root, '加载校验')
        peer.send(40, DungeonMachine().loading(currency, skills, 0x5566))
        self.assertEqual(peer.receive(), (0, 30, b''))
        kill(rows[0][2])
        peer.sock.sendall(native.message(2, 0x17, struct.pack('<HH', 0x111, apc)))
        peer.send(42, struct.pack('<HH25x', rows[1][2], apc))
        peer.send(48, struct.pack('<BBII28x', 0, 0, 0, 0))
        self.assertEqual(peer.receive(), (1, 48, bytes([0, 0x14])))

    def test_resume(self):
        """使用同一角色两次登录，确认剩余药效经过城镇进入房间，截止时不再恢复。"""
        self.create()
        events=recovery.dungeon.gate_events()
        events += [dict(type='click',control='worldmap-dungeon-0'),dict(type='wait_server'),
                   dict(type='tick',milliseconds=1000),dict(type='wait_server'),
                   dict(type='tick',milliseconds=2400),dict(type='tick',milliseconds=16),
                   dict(type='wait_server'),dict(type='tick',milliseconds=300),
                   dict(type='checkpoint',name='entered')]
        for left,percent in [(600,100),(0,None)]:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('REPLACE INTO character_timed_items(character_id,item_id,kind,group_id,expires_at) '
                           'SELECT character_id,7559,1,?,UNIX_TIMESTAMP()+? FROM characters',((1<<32)|99,left))
            entered=self.ui(events,'resume'+str(left))[0]['checkpoints']['entered']
            self.assertEqual(entered['dungeon']['experience_percent'],percent)
            self.stop()
            self.start()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_timed_items').fetchone(),(0,))

    def test_potion(self):
        """真实首房使用、换图、通关、通知 35、总经验和落库均来自同一局。"""
        test_dungeon_battle.DungeonBattle.settlement(self, None, 10, potion=True)

    def test_unlimited(self):
        """核对原文声明的一枚白色小晶块与无限本体，验证材料用尽后的库存。"""
        rows=[(3,1125,1),(73,3034,1)]
        peer,values=self.loading_peer(materials=rows, level=30)
        peer.send(40,values)
        self.assertEqual(peer.receive(),(0,30,b''))
        currency,_=loading_data(self.root,'加载校验')
        check=DungeonMachine().inventory(currency,[],[(*r,None,0) for r in rows],0x5566)
        peer.send(47,struct.pack('<HBI',3,0,check))
        self.assertEqual(peer.receive(),(1,47,bytes([1,3,0,0])))
        self.assertEqual(peer.receive()[:2],(0,14))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3').fetchall(),rows[:1])

    def test_expiration(self):
        """同时核对绝对截止、领用三天和仍在期限内的库存。"""
        peer=self.peer()
        peer.roster()
        peer.create('到期验证')
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,acquired_at) '
                           'SELECT character_id,0,?,?,1,UNIX_TIMESTAMP()-? FROM characters',
                           [(3,7583,3*86400),(4,7584,1),(5,7378,0),(6,7607,0)])
        peer.send(4,bytes(1))
        self.assertEqual(peer.receive()[:2],(1,4))
        peer.read_player_sync()
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id FROM character_items WHERE space=0 AND slot>=3').fetchall(),[(4,7584)])

    def test_costs(self):
        """验证材料不足不扣件，跨堆扣料、无限本体、禁用模板和持久冷却。"""
        rows = [(3,1143,1),(4,1144,1),(5,7440,1),(6,7559,2),(7,1198,1),
                (73,3037,4),(74,3037,6),(75,3036,1)]
        p, values = self.loading_peer(materials=rows,level=56)
        p.send(40,values)
        self.assertEqual(p.receive(),(0,30,b''))
        currency,_ = loading_data(self.root,'加载校验')
        db_path=self.root/'characters.json'

        def use(slot):
            """每次使用之前从数据库快照重新计算库存校验。"""
            with closing(mysql_database.Session(db_path)) as db:
                bag=db.execute('SELECT slot,item_id,additional,NULL,0 FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall()
            check=DungeonMachine().inventory(currency,[],bag,0x5566)
            p.send(47,struct.pack('<HBI',slot,0,check))
            return p.receive()

        denied=(1,47,bytes([0,19,0]))
        self.assertEqual(use(3),denied)
        self.assertEqual(use(5),denied)
        self.assertEqual(use(7),(1,47,bytes([1,7,0,0])))
        kind,opcode,body=p.receive()
        self.assertEqual((kind,opcode,body[:3]),(0,14,bytes([0,2,0])))
        self.assertEqual(use(4),denied)
        self.assertEqual(use(6),(1,47,bytes([1,6,0,0])))
        self.assertEqual(p.receive()[:2],(0,14))
        self.assertEqual(use(6),denied)
        with closing(mysql_database.Session(db_path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall(),rows[:3]+[(6,7559,1),rows[4],rows[-1]])
            self.assertEqual(db.execute('SELECT kind FROM character_timed_items WHERE item_id=7559 AND expires_at>UNIX_TIMESTAMP() ORDER BY kind').fetchall(),[(0,),(1,)])
        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,b'\0')
        self.assertEqual(p.receive()[:2],(1,4))
        p.read_player_sync()
        for code in (185,188):
            kind,op,body=p.receive()
            self.assertEqual((kind,op),(0,code))
            count,id,left=struct.unpack('<BII',body)
            self.assertEqual((count,id),(1,7559))
            self.assertTrue(0<left<=600)


class Templates(unittest.TestCase):
    """启动实际角色和战斗对象，独立检查资源包。"""
    def test_runtime(self):
        """检查召唤模板、受阻落点、组队过门和敌方 APC 受击血条。"""
        subprocess.run(['cargo','--config','profile.dev.package.dnf-game.opt-level=0',
                        '--config','profile.dev.package.dnf-client.opt-level=0','test','--offline',
                        '-p','dnf-client','--lib','consumable_summons','--','--ignored','--nocapture'],
                       cwd=ROOT,check=True)

    def test_apc_position_exe(self):
        """执行 2Eh 收包落点和 4A61A0 的原轮廓搜索，分别检查有效、受阻和无解分支。"""
        from unicorn.x86_const import UC_X86_REG_ESP
        machine = DungeonMachine()
        cpu = machine.cpu
        code = machine.code + 0x600
        machine.write_i(machine.obj, machine.table)
        machine.write_i(machine.owner, machine.owner_table)
        machine.write_i(machine.table + 0xb8, code)
        machine.write_i(machine.owner_table + 0x98, code + 32)
        machine.write_i(machine.owner_table + 0x9c, code + 48)
        machine.write_i(0x107f5ac, code + 64)
        for offset, v in [(32, 249), (48, 402)]:
            cpu.mem_write(code + offset, bytes([0xb8]) + struct.pack('<I', v) + bytes([0xc3]))
        cpu.mem_write(code + 64, bytes.fromhex('c3'))
        cpu.mem_write(code + 80, bytes.fromhex('31c0 c21c00'))
        # +B8 只让 X 为 321 的候选通过。无解用例在 +BC 直接返回失败。
        cpu.mem_write(code, bytes.fromhex('817c2404 41010000 0f94c0 c20c00'))
        for x, source, search, expected in [
            (321, machine.owner, True, 321), (324, machine.owner, True, 321),
            (324, machine.owner, False, 249), (324, 0, False, 324),
        ]:
            machine.write_i(machine.table + 0xbc, machine.read_i(0xdf1844 + 0xbc) if search else code + 80)
            for offset, value in [(0x1c, x), (0x2c, 402), (0x58, 12), (0x28, source)]:
                machine.write_i(machine.bp - offset, value)
            machine.run(0x945329, 0x9453ab, edi=machine.obj)
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(struct.unpack('<iii', cpu.mem_read(sp, 12)), (expected, 402, 12))

    def test_apc_gauge_exe(self):
        """执行原 4DA140 和 4CE3D0，用固定角色、投影和图像接口记录帧号与裁剪右界。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
        machine = DungeonMachine()
        cpu = machine.cpu
        machine.write_i(machine.obj, machine.table)
        machine.write_i(machine.obj + 0x3114, machine.vector)
        machine.write_i(0x10dc134, machine.owner)
        machine.write_i(machine.owner, machine.owner_table)
        machine.write_i(machine.table + 0x594, machine.read_i(0xdf1844 + 0x594))
        self.assertEqual(machine.read_i(0xdf1844 + 0x598), 0x4da140)
        # +240 与 +244 相隔四字节，函数桩分开存放。
        for i, (slot, value) in enumerate([(0x34, 1), (0x1d0, 0), (0xf0, 100), (0x244, 100),
                                           (0x240, 50), (0x420, 90), (0x41c, 30)]):
            addr = machine.code + 0x400 + i * 16
            machine.write_i(machine.table + slot, addr)
            cpu.mem_write(addr, bytes([0xb8]) + struct.pack('<I', value) + bytes([0xc3]))
        machine.write_i(machine.owner_table + 0x1d0, machine.read_i(machine.table + 0x1d0))
        cpu.mem_write(0x440150, bytes.fromhex('31c0 c3'))
        cpu.mem_write(0x548f70, bytes([0xc3]))
        cpu.mem_write(0xbb1b10, bytes.fromhex('c20400'))
        cpu.mem_write(0xbac6e0, bytes([0xb8])+struct.pack('<I', machine.vector)+bytes.fromhex('c20400'))
        machine.write_i(machine.vector + 0x1c, 71)
        cpu.mem_write(0xbcbbe0, bytes.fromhex('c22400'))
        cpu.mem_write(0xbcbaf0, bytes.fromhex('c20c00'))
        cpu.mem_write(0x401280, bytes([0xc3]))
        cpu.mem_write(0x4012d0, bytes([0xc3]))
        calls = []

        def record(cpu, address, size, data):
            """保留原参数顺序，截获资源管理器、底图、前景与裁剪栈。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((address, machine.read_i(stack+4), machine.read_i(stack+8),
                          machine.read_i(stack+12)))

        for addr in (0xbb1b10, 0xbac6e0, 0xbcbbe0, 0xbcbaf0, 0x401280):
            cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        for team, override, show in [(0, 0, True), (100, 0, False), (100, 1, True)]:
            machine.write_i(machine.vector + 0xb44, override)
            addr = machine.code + 0x500 + team
            cpu.mem_write(addr, bytes([0xb8]) + struct.pack('<I', team) + bytes([0xc3]))
            machine.write_i(machine.table + 0x1d0, addr)
            calls.clear()
            sp = machine.bp - 0x2000
            machine.write_i(sp+4, 320)
            machine.write_i(sp+8, 250)
            cpu.reg_write(UC_X86_REG_ECX, machine.obj)
            machine.run(0x4da140, 0x4da345)
            if not show:
                self.assertEqual(calls, [])
                continue
            self.assertEqual([x for a,x,_,_ in calls if a == 0xbb1b10], [67]*6)
            self.assertEqual([x for a,x,_,_ in calls if a == 0xbac6e0], [0,0,1,2,2,3])
            self.assertEqual([(x,y) for a,x,y,_ in calls if a == 0xbcbaf0], [(285,128),(285,132)])
            self.assertEqual([z for a,_,_,z in calls if a == 0x401280], [320,309])

    def test_images(self):
        """从原目录独立核对重封条目和 Rust 图像读取器的解码结果。"""
        from reference_npk import filename_key,read_index,parse_img,decode_pixels,hashlib
        from version_manifest import load_sources
        root=ROOT/'dnf-client'
        key=filename_key(ROOT/'raw-exe/DNF.exe')
        tool=ROOT/'target/debug'/('npk-tool.exe' if os.name=='nt' else 'npk-tool')
        report=json.loads((root/'item-summon-resources.json').read_bytes())
        gauges=json.loads((root/'apc-gauge-resources.json').read_bytes())
        self.assertEqual(list(gauges['image_candidates']), ['sprite/interface/apcgage.img'])
        for pkg in report['packages'] + gauges['packages']:
            output=root/pkg['output']
            source=load_sources()['client']/pkg['source']
            with source.open('rb') as original,output.open('rb') as packed:
                refs={v['path']:v for v in read_index(original,source.stat().st_size,key)}
                entries=read_index(packed,output.stat().st_size,key)
                self.assertEqual(len(entries),len(pkg['entries']))
                for row in entries:
                    ref=refs[row['path']]
                    original.seek(ref['offset'])
                    packed.seek(row['offset'])
                    data=packed.read(row['bytes'])
                    self.assertEqual(data,original.read(ref['bytes']))
                    img=parse_img(data)
                    for i in range(len(img['frames'])):
                        _,pixels=decode_pixels(data,img,i)
                        if pixels:
                            result=json.loads(subprocess.check_output([tool,'frame',output,row['path'],str(i)]))
                            self.assertEqual(hashlib.sha256(pixels).hexdigest(),result['pixel_sha256'])
                            if row['path'] != 'sprite/interface/apcgage.img':
                                break
