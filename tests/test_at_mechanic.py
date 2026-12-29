"""女机械 G-0 的原指令和实际 Rust 回放。只读同版本用户提供的源文件。"""
from pathlib import Path
import hashlib
import os
import re
import struct
import subprocess
import sys
import unittest
import zipfile

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from gunner_common_evidence import OriginalGameWindows, original_pvf, registry, sha, Archive


class GZero(OriginalGameWindows):
    """只替换技能管理器和固定伤害查询边界，保留 5E0940、5C42C0 原正文写入器。"""

    def __init__(self):
        """映射技能查询、角色和原始缓冲，预留每次的 17 个附加字节。"""
        super().__init__()
        self.actor = self.manager + 0x1000
        self.out = self.manager + 0x9000
        self.write(self.actor, self.manager)
        self.write(0xFC5CAC, 64, self.out, 0)
        for offset, addr, code in [(0x6a0, self.stop+0x100, "c20400"),
                                   (0x670, self.stop+0x200, "c20400"),
                                   (0x1dc, self.stop+0x300, "c3")]:
            self.write(self.manager+offset, addr)
            self.cpu.mem_write(addr, bytes.fromhex(code))
        self.cpu.mem_write(0x562570, bytes.fromhex("c20800"))
        self.cpu.mem_write(0x562760, bytes.fromhex("c21800"))
        self.cpu.hook_add(UC_HOOK_CODE, self.capture)

    def capture(self, cpu, address, size, context):
        """记录 EXE 取列参数，不在桩内挑选技能或重排表列。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address in (self.stop+0x100, self.stop+0x200):
            assert self.read(sp+4) == 96
            value = 96 if address == self.stop+0x100 else self.rank
        elif address == self.stop+0x300:
            value = 60
        elif address == 0x562570:
            assert self.read(sp+8) == self.actor
            self.static_columns.append(self.read(sp+4))
            value = self.static[self.read(sp+4)]
        elif address == 0x562760:
            column, level, owner, attack, base, mode = struct.unpack("<6I", cpu.mem_read(sp+4, 24))
            assert (level, owner, attack, base, mode) == (self.rank, self.actor, 60, 60, 0)
            self.columns.append(column)
            value = self.row[column]
        else:
            return
        cpu.reg_write(UC_X86_REG_EAX, value)

    def trace(self, static, row, rank):
        """执行真实 727056 出手路径至 +2CC，再直接将同一正文传给 669574 处计时器。"""
        self.static, self.row, self.rank = static, row, rank
        self.columns, self.static_columns = [], []
        for k, v in [(UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBP, self.stack+256),
                     (UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBX, 0)]:
            self.cpu.reg_write(k, v)
        self.cpu.emu_start(0x727056, 0x727176, count=1600)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x727176
        p = self.cpu.reg_read(UC_X86_REG_ESP)
        args = struct.unpack("<13i", self.cpu.mem_read(p, 52))
        assert args[:11] == (22269, row[0], 0, 0, -110, 0, 60, 4, 0, 17, self.out)
        body = bytes(self.cpu.mem_read(self.out, 17))
        self.cpu.reg_write(UC_X86_REG_EDI, self.out)
        self.cpu.emu_start(0x669574, 0x66959f, count=200)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x66959f
        return body, struct.unpack("<iiBB", self.cpu.mem_read(self.actor+0x87c, 10))


class AtMechanic(unittest.TestCase):
    """用原数据、改列和真实消费者分别比较，避免把脚本描述当成运行数据。"""

    def test_at_mechanic_g0_character_limits(self):
        """运行角色登记、66A0A0 和 66D167 的原指令，虚表仅替换 211h 类型查询。"""
        m = OriginalGameWindows()
        actor, table, categories, cursor = (m.manager + i for i in (0, 0x4000, 0x5000, 0x6000))
        m.write(actor, table)
        m.write(table + 0x2c, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex("31c0c20400"))
        m.write(actor + 0x1f8, categories, categories, categories + 16)
        m.write(cursor + 0x1e8, 3, 7)

        def lock_limit(kind):
            """执行查表直到取得单目标上限，避免借用 Rust 的分档结果。"""
            m.write(actor + 0x2268, kind)
            m.write(m.stack, m.stop, actor)
            m.cpu.reg_write(UC_X86_REG_ECX, cursor)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x66D140, 0x66D16E, count=140)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x66D16E)
            return m.cpu.reg_read(UC_X86_REG_EAX)

        self.assertEqual([lock_limit(i) for i in (0, 3, 5, 8)], [3, 7, 3, 7])
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESI, actor)
        m.cpu.emu_start(0x4F1C63, 0x4F1CB6, count=60)
        self.assertEqual(m.read(actor + 0x1fc), categories + 4)
        self.assertEqual(m.read(categories), 18)
        self.assertEqual([lock_limit(i) for i in (0, 3, 5, 8)], [7, 7, 7, 7])

    def test_at_mechanic_original(self):
        """覆盖普通、决斗场、本职业两个等级和改变的输入，5 个攻击列只各读一次。"""
        source = original_pvf()
        self.assertEqual(sha(source.data), "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230")
        local = Archive.open(ROOT / "dnf-client/Script.pvf")
        path = next(t["path"] for t in registry(source, "skill/atgunnerskill.lst") if t["id"] == 96)
        raw = source.read(path)
        self.assertEqual(raw, local.read(path))
        text = raw.decode("cp949")
        static = list(map(int, re.search(r"\[static data\](.*?)\[/static data\]",text,re.S)[1].split()))
        levels = re.findall(r"\[level info\](.*?)\[/level info\]", text, re.S)
        self.assertEqual(len(levels), 2)
        cpu = GZero()
        for block in levels:
            width, *numbers = map(int, block.split())
            self.assertEqual(width, 5)
            for level in (1, 7):
                row = numbers[(level-1)*width:level*width]
                for count in (static[11], 7):
                    table = static.copy()
                    table[11] = count
                    body, timer = cpu.trace(table, row, level)
                    self.assertEqual(cpu.columns, [1, 2, 3, 4, 0])
                    self.assertEqual(cpu.static_columns, [11])
                    self.assertEqual(body, struct.pack("<B4i", count, *row[1:]))
                    self.assertEqual(timer, (4500//count, count+1, 0, 1))

    def test_at_mechanic_projectile(self):
        """用原 66BBE3 和 66C401 逐一求十二个激光编号的炮口槽、转折点与到达毫秒。"""
        m = OriginalGameWindows()
        m.write(m.manager, m.manager+0x2000)
        m.write(m.manager+0x2000+0xcc, m.stop+0x100)
        for right in (0,1):
            m.cpu.mem_write(m.stop+0x100, bytes([0xb8, right, 0, 0, 0, 0xc3]))
            m.cpu.ctl_remove_cache(m.stop+0x100, m.stop+0x106)
            for index in range(12):
                n = index%6
                m.write(m.stack+8, n)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.emu_start(0x66bbe3, 0x66bc01, count=30)
                self.assertEqual(m.read(m.stack-16), [0,0,1,2,2,3][n])
                m.write(m.manager+0x880, 500, 260, 240)
                for reg, value in [(UC_X86_REG_ESP, m.stack), (UC_X86_REG_ESI,m.manager),
                                   (UC_X86_REG_EAX,index), (UC_X86_REG_EDI,index)]:
                    m.cpu.reg_write(reg,value)
                m.cpu.emu_start(0x66c401,0x66c4a2,count=100)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP),0x66c4a2)
                self.assertEqual(struct.unpack("<4i",m.cpu.mem_read(m.manager+0x8b0,16)),
                                 (550,700,600,(n+12)*100+(150 if index<6 else 0)))
                dx, dy, dz = struct.unpack("<3i",m.cpu.mem_read(0xdc02f8+index*12,12))
                self.assertEqual(struct.unpack("<3i",m.cpu.mem_read(m.manager+0x88c,12)),
                                 (500+(dx if right else -dx),260+dy,240+dz))

    def test_at_mechanic_missile(self):
        """669DD1…669F6F 比较正反朝向 349、350 横距以及两种近距离升降顺序。"""
        m = OriginalGameWindows()
        vtable = m.manager + 0x2000
        m.write(m.manager, vtable)
        m.write(vtable + 0xcc, m.stop + 0x100)
        m.write(vtable + 0xe4, m.stop + 0x180)
        # 让起点和终点对应当前动作的面向，+E4 不要求掉头。
        m.cpu.mem_write(m.stop + 0x180, bytes.fromhex("31c0c20400"))
        for right in (0, 1):
            m.cpu.mem_write(m.stop + 0x100, bytes([0xb8, right, 0, 0, 0, 0xc3]))
            m.cpu.ctl_remove_cache(m.stop + 0x100, m.stop + 0x106)
            sign = right * 2 - 1
            for dx, dz in [(349, -160), (350, -160), (127, 200), (550, 45)]:
                target = (500 + dx * sign, 222, 240 + dz)
                m.write(m.manager + 0x880, 500, 260, 240)
                m.write(m.manager + 0x898, *target)
                m.write(m.manager + 0x8b0, 0, 0, 0)
                for reg, value in [(UC_X86_REG_EBP, m.stack+256), (UC_X86_REG_ESP, m.stack),
                                   (UC_X86_REG_ESI, m.manager), (UC_X86_REG_EAX, dx)]:
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x669dd1, 0x669f6f, count=200)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x669f6f)
                x = target[0] + 50 * sign if dx < 350 else (500 + target[0]) // 2
                at = (0, 0, 350) if dx >= 350 else (550, 0, 400) if dx > 38 + dz else (400, 0, 550)
                self.assertEqual(struct.unpack("<3i", m.cpu.mem_read(m.manager + 0x88c, 12)),
                                 (x, 241, max(240, target[2]) + 150))
                self.assertEqual(struct.unpack("<3i", m.cpu.mem_read(m.manager + 0x8b0, 12)), at)

    def test_at_mechanic_relay(self):
        """固定本机引用的原始中继版本并确认原样转发与队列限制。"""
        path = Path.home()/"Downloads/源码/Citris60-Server-src-20261206.zip"
        with zipfile.ZipFile(path) as z:
            relay=z.read("Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs")
        self.assertEqual(hashlib.sha256(relay).hexdigest(),"d280e3275d82076e7deb4e568e22e6ff334ba4eadee6a97a8186c24389c35d13")
        for term in (b"frame[..length].ToArray()", b"BufferCapacity - destination.Pending", b"destination.Output.Enqueue(forwarded)"):
            self.assertIn(term,relay)

    def test_at_mechanic_public(self):
        """经人物公开入口核验跨职攻击、空中召唤和觉醒中断。每个程序必须实际执行指定用例。"""
        cases = {
            "at_mechanic_cross": "at_mechanic_albert",
            "at_mechanic_air": "at_mechanic_air_command_and_key",
            "at_mechanic_interrupt": "at_mechanic_interrupt",
        }
        directory = os.getenv("DNF_AT_MECHANIC_TESTS")
        if directory:
            suffix = ".exe" if os.name == "nt" else ""
            commands = [[str(Path(directory) / (name + suffix))] for name in cases]
        else:
            args = [arg for name in cases for arg in ("--test", name)]
            commands = [["cargo", "test", "--offline", "--locked", "-p", "dnf-game", *args, "--"]]
        transcript = ""
        for command in commands:
            result = subprocess.run([*command, "--test-threads=1"], cwd=ROOT, text=True,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                    env={**os.environ, "RUST_MIN_STACK": "16777216"})
            self.assertEqual(result.returncode, 0, result.stdout)
            transcript += result.stdout
        for name in cases.values():
            self.assertIn(name + " ... ok", transcript)
        print(transcript)

    def test_at_mechanic_rust(self):
        """默认让 Cargo 按当前源码构建，显式传入同一构建的测试产物时可复用。"""
        binary=os.getenv("DNF_AT_MECHANIC_GAME_TEST")
        cmd=[binary] if binary else ["cargo","test","--offline","--locked","-p","dnf-game","--lib","--"]
        result=subprocess.run(cmd+["at_mechanic","--test-threads=1"], cwd=ROOT, text=True,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              env={**os.environ,"RUST_MIN_STACK":"16777216"})
        self.assertEqual(result.returncode,0,result.stdout)
        for name in ["at_mechanic_g0_input_and_lifecycle","at_mechanic_g0_projectiles_peer",
                     "at_mechanic_robots_and_voices","at_mechanic_gseries_assembly_peer",
                     "at_mechanic_controls_peer","at_mechanic_crisis_hit","at_mechanic_g0_damage_control",
                     "at_mechanic_air_delivery_and_owner","at_mechanic_mark_notification"]:
            self.assertIn(name+" ... ok",result.stdout)
        print(result.stdout)


if __name__=="__main__":
    unittest.main()
