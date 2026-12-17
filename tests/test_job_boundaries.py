"""只检查本次审阅发现的跨模块边界；原指令读取同一份本地 EXE。"""
import json
import os
import re
import sqlite3
import struct
import subprocess
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

from reference_animation_exe import OriginalAnimation
from reference_pvf import Archive, fixture
from test_character_motion_player import source_clip
from test_job_actions import CLIENT, ROOT, Replay, play, tap
from reference_physics_exe import OriginalPhysics
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from unicorn import UC_HOOK_CODE


def shot(mode, index, base_bonus=0):
    """在原职业虚表上调用实际状态、普攻序号读取和加法，入口仅预置普通弹与父对象字段。"""
    p = OriginalPhysics()
    cpu = p.cpu
    p.write_i(p.owner, 0xdf2844)
    p.write_i(0x1298bc8, p.vector)
    p.write_i(0x1298bcc, 0)
    fields = [(p.obj+0x244, base_bonus), (p.owner+0x1e20, 7 if mode == 2 else 8), (p.owner+0x20dc, index)]
    for slot, (address, value) in enumerate(fields):
        p.write_i(address, address+slot)
        p.write_i(address+4, slot)
        for offset in (0x44, 0x48):
            data = p.vector + offset*16
            p.write_i(p.vector+offset, data)
            key = data+slot*4
            p.write_i(key, key ^ value)
    p.write_i(p.obj+0x87c, mode)
    p.write_i(p.obj+0x888, -1)
    p.write_i(p.obj+0x320, 1)
    cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
    cpu.reg_write(UC_X86_REG_EBP, 0x200f100)
    cpu.reg_write(UC_X86_REG_ESI, p.obj)
    cpu.reg_write(UC_X86_REG_EDI, p.owner)
    for start, end in [(0x677543, 0x677558), (0x677a6a, 0x677ac7)]:
        cpu.emu_start(start, end, count=500)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
    key = p.read_i(p.vector+0x44)
    return p.read_i(p.obj+0x3a8), p.read_i(key) ^ key, p.read_i(p.obj+0x320)


def piercing(stuck):
    """执行控制端普通对象分支，替代前置回调、宿主接口、随机数和销毁出口。"""
    p = OriginalPhysics()
    cpu = p.cpu
    for address, code in [(0x4f9350, 'c20c00'), (0x4a8e70, 'b001c3'), (p.code, '31c0c3'),
                          (p.code+10, 'b8'+struct.pack('<I', p.vector).hex()+'c3'),
                          (p.code+20, 'c20400'), (0x92b830, 'b8c4090000c3')]:
        cpu.mem_write(address, bytes.fromhex(code))
    for address, value in [(p.obj, p.table), (p.table+0x2c0, p.code), (p.table+0x35c, p.code+10),
                           (p.table+0x170, p.code+20), (p.vector+0x14, 25)]:
        p.write_i(address, value)
    stack = 0x200f000
    cpu.mem_write(stack, struct.pack('<IIII', p.stop, 0, 0, stuck))
    cpu.reg_write(UC_X86_REG_ECX, p.obj)
    cpu.reg_write(UC_X86_REG_ESP, stack)
    calls = []
    names = {0x4f97c0: 'check', 0x92b830: 'draw', p.code+20: 'destroy'}

    def trace(_cpu, address, _size, _data):
        """记录原分支实际经过的接口。"""
        if address in names:
            calls.append(names[address])

    cpu.hook_add(UC_HOOK_CODE, trace)
    cpu.emu_start(0x4aa6d0, 0x4aa764, count=300)
    assert cpu.reg_read(UC_X86_REG_EIP) == 0x4aa764
    return calls


def fire(job,mode):
    """地面直射、下射和跳射使用相同的按键间隔，以实际生成的独立对象分组。"""
    r = Replay()
    # 下射时把测试目标放进六发都能到达的范围，保留直射和跳射的原坐标。
    r.events.append(dict(type='place', target=True, position=[575 if mode == 1 else 630,234,0]))
    if mode == 1:
        r.key('ArrowDown')
    if mode == 2:
        tap(r, 'KeyC')
        r.tick(96)
    for i in range(80 if mode == 2 else 130):
        if i % 5 == 0 and i < (60 if mode == 2 else 120):
            tap(r, 'KeyX')
        r.tick(16)
        r.checkpoint(f'{i:03}')
    states = play(job, r, True)
    shots, hits = {}, {}
    for sample in states.values():
        for obj in sample['objects']:
            shots.setdefault(obj['id'], (obj['attack_direction'], obj['damage_bonus'], obj['damage_reaction']))
        target = sample['target']
        if target['hits']:
            hits.setdefault(len(target['hits']), target['state'])
    return list(shots.values()), list(hits.values())


def probe(name, cases=None):
    """从指定客户端对应的构建目录运行无窗口探针。"""
    path = CLIENT.parent / 'examples' / (name + CLIENT.suffix)
    result = subprocess.run([path], cwd=ROOT, input=json.dumps(cases).encode(),
                            stdout=subprocess.PIPE, check=True, timeout=20)
    return json.loads(result.stdout)


class JobBoundaries(unittest.TestCase):
    """原片段和 Rust 的覆盖范围分别断言，避免把预置字段当作完整实机证据。"""

    def test_attack_layers(self):
        """圣职者首击的主体框只出现一次，另三种首击须保留装备层提供的框。"""
        archive = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        for job in (0, 1, 3, 4):
            with self.subTest(job=job):
                replay = Replay()
                tap(replay, 'KeyX')
                for i in range(30):
                    replay.tick(16)
                    replay.checkpoint(str(i))
                samples = [v for v in play(job, replay).values() if v['state'] == 8 and v['attack_boxes']]
                self.assertTrue(samples)
                frames = source_clip(archive.read(samples[0]['motion']))['frames']
                for sample in samples:
                    body = frames[sample['frame']]['attack_boxes']
                    if job == 4:
                        self.assertEqual(sample['attack_boxes'], body)
                    else:
                        self.assertEqual(body, [])

    def test_shots(self):
        """每种射击姿态对照攻击方向、额外伤害、受击类型，再检查实际目标状态。"""
        self.assertEqual(shot(0, 1, 7), (1, 207, 2))
        # 与 test_job_actions.test_combos 相同的初始装备 31300。独立从原档读取子类 1 的次数。
        pvf = Archive.open(ROOT/'dnf-client/Script.pvf')
        raw = pvf.read('etc/gunnerdefaultguninfo.etc')
        row = re.search(rb'\[sub type\]\s*1\s*\[integer\]\s*(\d+)\s+(\d+)', raw)
        ground, jump = map(int, row.groups())
        self.assertEqual((ground, jump), (6, 5))
        for mode in range(3):
            count = jump if mode == 2 else ground
            expected = [shot(mode, 0)] * (count - 1) + [shot(mode, 1)]
            for job in (2, 5):
                with self.subTest(job=job, mode=mode):
                    objects, hits = fire(job, mode)
                    self.assertEqual(objects, expected)
                    if mode != 2:
                        self.assertEqual(hits, [3] * (ground - 1) + [4])

    def test_object_boundaries(self):
        """贯穿与成功事件分离，跳帧只进入目标帧，输出保留发出时的位置和朝向。"""
        for stuck in (0, 1):
            self.assertEqual(piercing(stuck), ['check', 'draw', 'destroy'])
        data = probe('object_boundary_probe')
        for key, local in [('local', True), ('remote', False)]:
            self.assertEqual(data[key], dict(received=True, callbacks=6, destroyed=local,
                                             again=not local, no_damage=True))
        self.assertEqual(data['box'], dict(live=0, events=[
            'BIGGOLEM_ATK_01', dict(index=19509, origin=[17, 35, 0], right=False),
            [10, 300], 'SERIA_STORAGE_CRASH', 'passiveobject/actionobject/event/particle/boxdestroy.ptl']))
        self.assertEqual(data['dend']['live'], 0)
        self.assertEqual([e['index'] for e in data['dend']['events']], [9905])
        self.assertTrue(data['rejected_skills'])
        # 80 毫秒时已推进过一次，原指令按这一批的时间差从当前时间回推。
        from reference_particle import OriginalParticle
        ages = OriginalParticle().ages(3, 6000 - 80)
        self.assertEqual(data['emitters'], [1, 1, 1, [[6000 - age, age > 0] for age in ages]])
        self.assertEqual(data['stop'], [[0, 0, 0]] * 2)
        self.assertEqual(data['slide'], [[300, 0, 0]] * 2)

    def test_same_frame_loop(self):
        """用原指令核对小循环，再验证 i32 上界不重放帧、不随次数分配内存。"""
        first = dict(delay_ms=10, loop_target=0, loop_repetitions=3,
                     attack_boxes=[], damage_boxes=[])
        second = dict(first, delay_ms=20, loop_target=None, loop_repetitions=-1)
        case = dict(clip=dict(frames=[first, second], looping=False), speed=100, times=[0, 10, 30])
        target = OriginalAnimation().replay(case)
        self.assertEqual(probe('animation_probe', [case])[0], target)
        first['loop_repetitions'] = 2147483647
        self.assertEqual(probe('animation_probe', [case])[0][1:], target[1:])
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)/'repeat.pvf'
            raw = (b'[FRAME MAX] 2 [FRAME000] [LOOP START] [DELAY] 10 '
                   b'[LOOP END] 2147483647 [FRAME001] [DELAY] 20')
            path.write_bytes(fixture([('a.ani', raw)], citris=True))
            cases = [dict(path='a.ani', game_clock=game, visible=True, pvf_path=str(path),
                          operations=[dict(kind='advance', milliseconds=10)]) for game in (True, False)]
            result = probe('scene_game_animation_probe', cases)
            self.assertEqual([r['trace'][0]['animation']['frame'] for r in result], [1, 1])

    def test_reordered_schema(self):
        """在临时旧库中交换等级、转职的声明顺序，空表也保留已删除编号。"""
        server = Path(os.environ.get('DNF_TEST_SERVER', CLIENT.with_name('dnf-server' + CLIENT.suffix)))
        for empty in (False, True):
            with self.subTest(empty=empty), tempfile.TemporaryDirectory() as root:
                dbfile = Path(root)/'characters.sqlite'
                with closing(sqlite3.connect(dbfile)) as db:
                    db.executescript("""
                        CREATE TABLE schema_version(version INTEGER NOT NULL);
                        INSERT INTO schema_version VALUES(1);
                        CREATE TABLE accounts(account_id INTEGER PRIMARY KEY,
                            account_name TEXT NOT NULL UNIQUE, password TEXT NOT NULL);
                        INSERT INTO accounts VALUES(1,'test','test');
                        CREATE TABLE characters(character_id INTEGER PRIMARY KEY AUTOINCREMENT,
                            account_id INTEGER REFERENCES accounts(account_id),slot_index INTEGER,
                            name TEXT,job INTEGER CHECK(job=0),grow_type INTEGER,level INTEGER,
                            pvp_grade INTEGER,tutorial_completed INTEGER,created_at INTEGER);
                        INSERT INTO characters VALUES(72,1,0,'old',0,2,35,4,1,1234);
                    """)
                    if empty:
                        db.execute('DELETE FROM characters')
                    db.commit()
                with subprocess.Popen([server, '--listen', '127.0.0.1:0', '--database', dbfile],
                                      cwd=ROOT, stdout=subprocess.PIPE) as proc:
                    try:
                        self.assertIn('listening', json.loads(proc.stdout.readline()))
                        with closing(sqlite3.connect(dbfile)) as db:
                            rows = db.execute('SELECT level,grow_type FROM characters').fetchall()
                            self.assertEqual(rows, [] if empty else [(35, 2)])
                            seq = db.execute("SELECT seq FROM sqlite_sequence WHERE name='characters'")
                            self.assertEqual(seq.fetchone(), (72,))
                    finally:
                        proc.terminate()
                        proc.wait(timeout=10)


if __name__ == '__main__':
    unittest.main()
