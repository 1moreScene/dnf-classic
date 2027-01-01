"""同版 Citris 60 的参战血球、帮助、损失回退和街上独立头顶血条条件。"""
import json
import os
import struct
import subprocess
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP,
                                UC_X86_REG_FPCW)
from test_hud_gauges import NativeGauges, ROOT

EVIDENCE = ROOT / 'docs/pvf-script/evidence/power-hp-ui.json'


class AssaultHud(NativeGauges):
    """复用公共 MainHUD 夹具。56E250 只提供测试用本地角色，其余判断、取值和裁剪走原指令。"""

    hp_start = 0xa4ef38
    stack = 0x20ff000 - 0x300

    def __init__(self):
        """安装当前频道与 CNUser，使用同一角色检查个人血球和城镇姓名两条路径。"""
        super().__init__()
        self.channel = self.allocate(0x500)
        self.user = self.allocate(0x300)
        manager = self.allocate(0x40)
        self.write_i(0x108bdd8, self.channel)
        self.write_i(0x108c6bc, manager)
        self.write_i(manager + 0x2c, self.user)
        self.write_i(self.actor + 0x1d0, self.user)
        self.protect(0x10dc180, 9)
        self.cpu.mem_write(0x56e250, b'\xb8' + struct.pack('<I', self.user) + b'\xc2\x04\0')
        getter = self.allocate(8)
        self.write_i(self.actor_table + 0x44, getter)
        self.cpu.mem_write(getter, bytes.fromhex('b809000000c3'))

    def state(self, joined, activity, percent):
        """参战标志和活动号相互独立，+214 只由角色记录提供。"""
        self.write_i(self.user + 0x210, int(joined))
        self.write_i(self.user + 0x2c, activity)
        self.protect(self.user + 0x214, percent)

    def execute_part(self, start, stop):
        """提供原函数的栈帧与入口寄存器，确认确实走到预期提交位置。"""
        bp = 0x20ff000
        for reg, value in [(UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBP, bp),
                           (UC_X86_REG_EBX, self.hud), (UC_X86_REG_ECX, self.actor),
                           (UC_X86_REG_FPCW, 0x27f)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, stop, count=1500)
        if self.cpu.reg_read(UC_X86_REG_EIP) != stop:
            raise RuntimeError(f'未到达预期提交位置 {stop:x}')


def frames():
    """在同一 MainHUD 上切换进入、受伤、恢复、战内、幽灵、复活及离开后的绘制来源。"""
    hud = AssaultHud()
    # 时间、参战、活动、通知百分比、实际 HP、实际 MP、中毒。两项上限均为 100。
    inputs = [
        (0, False, 0, 37, 100, 80, False),
        (1, True, 0, 100, 100, 80, False),
        (100, True, 0, 37, 100, 80, False),
        (300, True, 0, 37, 100, 80, False),
        (599, True, 0, 37, 100, 80, False),
        (600, True, 0, 37, 100, 80, False),
        (900, True, 0, 37, 100, 80, False),
        (1200, True, 0, 37, 100, 80, False),
        (1300, True, 7, 83, 61, 80, True),
        (1400, True, 1, 83, 54, 73, False),
        (1500, True, 6, 23, 58, 73, False),
        (1600, True, 0, 23, 100, 100, False),
        (1700, True, 5, 0, 100, 100, False),
        (1800, True, 0, 100, 100, 100, False),
        (1900, True, 0, 1, 100, 100, False),
        (1901, True, 0, 0, 100, 100, False),
        (2000, False, 0, 0, 100, 100, False),
    ]
    out = []
    for row in inputs:
        time, joined, activity, percent, hp, mp, poisoned = row
        hud.state(joined, activity, percent)
        out.append([list(row), hud.sample(time, hp, mp, poisoned)])
    return out


class PowerHp(unittest.TestCase):
    """比对客户端读取的原始记录及适用条件。"""

    def test_frames(self):
        """原裁剪上下沿、IMG 帧号、颜色情况及损失时间序列。"""
        self.assertEqual(frames(), json.loads(EVIDENCE.read_text()))

    def test_percentage(self):
        """逐个百分数核对 43F720 的取整，活动 0 和 7 以外仍读人物 HP。"""
        hud = AssaultHud()
        hud.write_i(hud.vector, 79)
        hud.write_i(hud.vector + 8, 100)
        for joined in (False, True):
            for activity in range(8):
                for percent in range(101):
                    hud.state(joined, activity, percent)
                    hud.execute_part(hud.hp_start, 0xa4f009)
                    current = percent if joined and activity in (0, 7) else 79
                    self.assertEqual(hud.cpu.reg_read(UC_X86_REG_EAX), current * 56 // 100,
                                     (joined, activity, percent))

    def test_hover(self):
        """命中血球时原说明数字仍取实际 HP 和上限。"""
        hud = AssaultHud()
        hud.state(True, 0, 37)
        hud.write_i(hud.vector, 173)
        hud.write_i(hud.vector + 8, 211)
        hud.execute_part(0xa551d9, 0xa55206)
        args = hud.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<3I', hud.cpu.mem_read(args + 8, 12)), (0xebb6cc, 173, 211))

    def test_street(self):
        """4B1940 的独立 74 像素头顶条只允许频道类型 1、活动 6、未参加势力战。"""
        hud = AssaultHud()
        for channel in (1, 4, 7):
            hud.write_i(hud.channel + 0x4e8, channel)
            for activity in (0, 5, 6, 7):
                for joined in (False, True):
                    hud.state(joined, activity, 37)
                    visible = channel == 1 and activity == 6 and not joined
                    hud.execute_part(0x4b1940, 0x4b1998 if visible else 0x4b1a7c)

    def test_town_fight_effect(self):
        """4B1A90 始终更新 +768，只有活动 6 的下降值才投递计时和音效。"""
        hud = AssaultHud()
        sound = hud.allocate(8)
        hud.write_i(hud.actor_table + 0x118, sound)
        calls = []

        def observe(cpu, address, _size, _data):
            """在外部时钟和声音接口入口记录接收的实参。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            calls.append((address, hud.read_i(args)))

        for address, size in [(0xbc3cb0, 4), (0xbc3c70, 0), (0xbc3bf0, 8), (sound, 16)]:
            hud.cpu.mem_write(address, b'\xc2' + struct.pack('<H', size))
        for address in (0xbc3bf0, sound):
            hud.cpu.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)
        for channel in (1, 7):
            hud.write_i(hud.channel + 0x4e8, channel)
            for activity in (0, 5, 6, 7):
                for percent in (40, 50, 60):
                    calls.clear()
                    hud.state(True, activity, percent)
                    hud.write_i(hud.actor + 0x768, 50)
                    hud.write_i(hud.stack, hud.stop)
                    hud.write_i(hud.stack + 4, percent)
                    hud.execute_part(0x4b1a90, hud.stop)
                    self.assertEqual(hud.read_i(hud.actor + 0x768), percent)
                    active = channel == 1 and activity == 6 and percent < 50
                    self.assertEqual(calls, [(0xbc3bf0, 300), (sound, 0xd24220)] if active else [])

    @unittest.skipUnless(os.getenv('DNF_GUILD_CLIENT_TEST'), '需要指定预编译的客户端测试程序')
    def test_rust_gauge(self):
        """在宽屏公共渲染器逐帧运行势力战及普通血球回归。"""
        binary = Path(os.environ['DNF_GUILD_CLIENT_TEST']).resolve()
        env = dict(os.environ, RUST_MIN_STACK='33554432')
        if folder := env.get('DNF_GUILD_FRAMES'):
            target = Path(folder).resolve()
            target.mkdir(parents=True, exist_ok=True)
            env['DNF_GUILD_FRAMES'] = str(target)
        run = subprocess.run([str(binary), 'native_gauge_frames', 'assault_hp_gauge'],
                             cwd=ROOT / 'crates/client', text=True, capture_output=True,
                             env=env)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        print(run.stdout, end='', flush=True)
        for name in ('native_gauge_frames', 'assault_hp_gauge'):
            self.assertIn(f'::{name} ... ok', run.stdout)
        if folder:
            for row, _ in json.loads(EVIDENCE.read_text()):
                image = (target / f'power-hp-{row[0]}.png').read_bytes()
                self.assertEqual(struct.unpack_from('>II', image, 16), (854, 480))


if __name__ == '__main__':
    unittest.main()
