"""静态核对 Citris-60 的噬灵鬼斩取值、对象和命中帧，再驱动本地 Rust 角色。"""
import itertools
import json
from pathlib import Path
import struct
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESI,
    UC_X86_REG_ESP,
)
from reference_physics_exe import OriginalPhysics
from reference_ani import parse
from swordman_evidence import Archive, EXE_HASH, load_pe, sha


class GhostDrive(unittest.TestCase):
    """从同版 EXE 的短整型写入点和 PVF 动作表逐项核对，不启动原客户端。"""

    def test_native(self):
        """校验角色保存的鬼神、每组三个状态列及两处派生类虚函数。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha(raw), EXE_HASH)
        for pc, skill in [(0x77F488, 25), (0x79E4C1, 25), (0x79E54B, 36), (0x79E5D5, 41)]:
            self.assertEqual(raw[offset(pc):offset(pc)+9], bytes.fromhex('66 c7 86 a2 37 00 00') + struct.pack('<H', skill))
        for slot, address in [(0x194, 0x640540), (0x374, 0x640D80)]:
            self.assertEqual(struct.unpack_from('<I', raw, offset(0xD5EE3C+slot))[0], address)
        for pcs, columns in [
                ((0x794996, 0x7949BF, 0x7949E8, 0x794A11), (1, 4, 5, 6)),
                ((0x794A49, 0x794A72, 0x794A9B, 0x794AC4), (2, 7, 8, 9)),
                ((0x794AFC, 0x794B25, 0x794B4E, 0x794B77), (3, 10, 11, 12))]:
            self.assertEqual([struct.unpack_from('<BB', raw, offset(pc)) for pc in pcs],
                             [(0x6A, col) for col in columns])
        self.assertEqual(struct.unpack_from('<BI', raw, offset(0x794BAE)), (0x68, 20023))
        manifest = json.loads((ROOT / 'dnf-client/swordman-skill-audio.json').read_bytes())
        for pc, tag in [(0x794977, 'KHAZAN'), (0x794A2A, 'SAYA'), (0x794ADD, 'BREMEN')]:
            address = struct.unpack_from('<I', raw, offset(pc)+1)[0]
            name = 'GHOST_DRIVE_' + tag
            self.assertTrue(raw.startswith((name+'\0').encode('utf-16le'), offset(address)))
            self.assertIn(name, manifest['tags'])
        self.assertIn('GHOST_DRIVE_HIT', manifest['tags'])

    def test_monster_sleep(self):
        """执行怪物公用的起身、命中前唤醒及命中后计时分支，仅替代属性查询和状态写入。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha(raw), EXE_HASH)
        for table in (0xDF48A4, 0xDFC77C, 0xDFCE74):
            for slot, address in [(0x5B8, 0x7A6B50), (0x5A0, 0x4C0150), (0x428, 0x4BF9E0)]:
                self.assertEqual(struct.unpack_from('<I', raw, offset(table + slot))[0], address)
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        # +400 返回死亡标志，+434 按状态号读表，+23C 取当前动作，+428 写一次解除记录。
        for i, (slot, code) in enumerate([
                (0x400, '8b4104 c3'), (0x434, '8b442404 8b448110 c20400'),
                (0x23c, '8b4108 c3'), (0x428, '8b442404 89410c c21c00'),
                (0x14, '8b4104 c20400')]):
            stub = m.code + 0x500 + 32*i
            m.write_i(m.table + slot, stub)
            cpu.mem_write(stub, bytes.fromhex(code))
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        stack = m.vector - 0x400
        m.write_i(stack, m.stop)
        for dead, stun, sleep in itertools.product(range(2), repeat=3):
            for field, value in [(4, dead), (0x1c, stun), (0x30, sleep)]:
                m.write_i(m.obj + field, value)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.emu_start(0x7a6b50, m.stop, count=50)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EAX), int(not (dead or stun or sleep)))
        for sleep, state, phase, reaction in itertools.product(range(2), (3, 4), range(3), (0, 2)):
            for field, value in [(0x30, sleep), (8, state), (0x1fd4, phase), (12, 0)]:
                m.write_i(m.obj + field, value)
            m.write_i(m.owner + 0xec, reaction)
            cpu.reg_write(UC_X86_REG_EBX, m.obj)
            cpu.reg_write(UC_X86_REG_ESI, m.owner)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.emu_start(0x4c01bc, 0x4c020d, count=60)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4c020d)
            self.assertEqual(m.read_i(m.obj + 12), 8 if sleep and state == 4 and phase == 2 and reaction else 0)
        for elapsed in (199, 200, 201):
            m.write_i(m.obj + 4, elapsed)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.emu_start(0x526d53, 0x526d67, count=8)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x526d67 if elapsed > 200 else 0x52716c)

    def test_motion(self):
        """每组五帧，前四帧只由主体贡献一个攻击框，末帧和附层无攻击框。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        self.assertEqual(archive.version, 50325)
        for name in ('khazan', 'saya', 'bremen'):
            for layer in ('down', 'up'):
                path = f'passiveobject/character/swordman/animation/hardattackcharge/{name}-{layer}.ani'
                frames = parse(archive.read(path))['frames']
                self.assertEqual([p['value']['value'] for f in frames for p in f['parameters']
                                  if p['tag'] == '[DELAY]'], [85]*5)
                self.assertEqual([sum(b['tag'] == '[ATTACK BOX]' for b in f['boxes']) for f in frames],
                                 [1, 1, 1, 1, 0] if layer == 'down' else [0]*5)

    def test_players(self):
        """控制端和接收端使用原技能、对象、攻击与动画资料。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
                                 'ghost_drive', '--', '--nocapture'], cwd=ROOT, check=True,
                                stdout=subprocess.PIPE, text=True, encoding='utf8')
        for name in ('ghost_drive', 'ghost_drive_bremen_landing', 'ghost_drive_sleep_wake_order'):
            self.assertIn(name + ' ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
