"""隔离执行斯卡萨吐息的原版闪屏分支并回放宽屏画面。"""
import re
import subprocess
import unittest
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_passive_action import PassiveActionMachine
from audit_death_actions import registry
from reference_pvf import Archive
from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1]


class ScasaVisual(unittest.TestCase):
    """核对吸气第 7 帧、底层闪屏、角色和怪物在不同镜头下的像素。"""

    def test_flash_layer(self):
        """执行 AF0ED6、600F60 和 601090。替身投影始终在视口外，保留原参数和分支。"""
        path = 'monster/newmonsters/dragon/scasa/action/breath_1_airin.act'
        raw = Archive.open(load_sources()['client'] / 'Script.pvf').read(path)
        self.assertEqual(Archive.open(ROOT / 'dnf-client/Script.pvf').read(path), raw)
        body = ' '.join(raw.decode('cp949').split())
        self.assertIn('[FRAME] 7 7 [DO BEHAVIOR] [ME] 3', body)
        values = re.search(r'\[FLASH SCREEN\] ((?:\d+ ){6}\d+)', body)
        args = list(map(int, values.group(1).split()))
        self.assertEqual(args, [1500, 6000, 2000, 150, 0, 0, 0])

        m = PassiveActionMachine()
        command, data = m.custom, m.last
        flash, animation, frames = m.obj + 0x9000, m.obj + 0x9400, m.obj + 0x9800
        m.write(command + 0x28, data, data + 4 * len(args))
        m.write(data, *args)
        m.write(m.stack - 0x24, m.action)
        # 仅替换场景、屏幕投影、分配器、基类构造、ANI 装载和帧指针。
        m.stub(m.read(m.read(m.obj) + 0x60), 0, result=m.slots)
        m.stub(0x51BE10, 2, 2, result=-1000)
        m.stub(0x51BE50, 4, 4, result=-1000)
        m.stub(0x401E80, 0, 1, result={0x1D4: flash, 0x170: animation})
        m.stub(0x408250, 0, receiver=True)
        m.stub(0xADE260, 3, receiver=True)
        m.stub(0xAD8030, 1, 1, result={i: frames + i * 0x100 for i in range(4)})
        m.stub(0x51F090, 7, 7)
        m.cpu.reg_write(UC_X86_REG_EAX, 0x35)
        m.cpu.reg_write(UC_X86_REG_EBX, 0)
        m.cpu.reg_write(UC_X86_REG_ESI, command)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
        m.run(0xAF0ED6, 0xAF0F50)
        self.assertEqual([a for pc, _, a in m.log if pc == 0x51F090],
                         [[m.obj, 2, 0, flash, 0, 0, 0]])
        self.assertEqual(m.read(flash + 0xC4), 2)
        self.assertEqual(m.read(flash + 0x1D0), animation)
        for i, alpha in enumerate((0, 150, 150, 0)):
            frame = frames + 0x100 * i
            self.assertEqual(m.read(frame + 0x1C), alpha << 24)
            self.assertEqual(m.read(frame + 0x24), 0)

    def test_fire_draw_order(self):
        """吸气后吐出底层火焰。执行 520160 登记、51F171 选层尾插和 51C590 绘制遍历。"""
        pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        base = 'monster/newmonsters/dragon/scasa/'
        air = ' '.join(pvf.read(base + 'action/breath_2_airout.act').decode('cp949').split())
        self.assertIn('[FRAME] 0 0 [DO BEHAVIOR] [ME] 0', air)
        self.assertIn('[PARTICLE] `../particle/Breath.ptl` 80 0 -90', air)
        ptl = ' '.join(pvf.read(base + 'particle/breath.ptl').decode('cp949').split())
        self.assertIn('[layer] `[bottom]`', ptl)
        self.assertIn('[object] `../Animation/Scasa_Breath_Fire.ani` -1', ptl)
        m = PassiveActionMachine()
        flash, fire, vtable, queue = (m.obj + n for n in (0x9000, 0x9400, 0x9800, 0x9900))
        m.stub(0x51F090, 7, 7)
        m.write(m.custom + 4, m.last, m.last + 4)
        m.write(m.last, fire)
        m.call(0x520160, m.slots, m.obj, 2, 0, m.custom, 0)
        self.assertEqual([a for pc, _, a in m.log if pc == 0x51F090],
                         [[m.obj, 2, 0, fire, 0, 0, 0]])
        # 预分配两个位置，隔离两次实际图形提交，保留原版 +28、原版写入和遍历顺序。
        m.write(vtable + 0x14, m.stop + 0x400, m.stop + 0x404)
        m.stub(m.stop + 0x400, 0)
        m.stub(m.stop + 0x404, 0)
        m.write(vtable + 0x28, 0x4083A0)
        m.write(m.slots + 0x40, queue, queue, queue + 8)
        for instance in (flash, fire):
            m.write(instance, vtable)
            m.write(instance + 0xC4, 2)
            m.write(m.stack + 0x14, instance, 0)
            m.cpu.reg_write(UC_X86_REG_EBX, m.slots)
            m.cpu.reg_write(UC_X86_REG_ESI, instance)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.run(0x51F171, 0x51F1FB)
        m.call(0x51C590, m.slots, 2)
        self.assertEqual([obj for pc, obj, _ in m.log if pc == m.stop + 0x404], [flash, fire])

    def test_object_layer(self):
        """执行原 OBJ 的层表、模板赋值与场景登记选层，比较同一脚下的冲击波和判定物件。"""
        m = PassiveActionMachine()
        original = Archive.open(load_sources()['client'] / 'Script.pvf')
        client = Archive.open(ROOT / 'dnf-client/Script.pvf')
        objects = registry(original, 'passiveobject')
        for index, layer in [(8700, 2), (8147, 1), (8148, 1), (8142, 1)]:
            path = objects[index]
            raw = original.read(path)
            self.assertEqual(client.read(path), raw)
            value = re.search(r'\[layer\]\s+`([^`]+)`', raw.decode('cp949')).group(1)
            m.cpu.mem_write(m.last, (value + '\0').encode('utf-16le'))
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x100)
            m.cpu.reg_write(UC_X86_REG_EAX, m.last)
            m.cpu.reg_write(UC_X86_REG_ESI, m.custom)
            m.run(0x900761, 0x90076A)
            self.assertEqual(m.read(m.custom + 0x14), layer)
            m.cpu.reg_write(UC_X86_REG_EDI, m.custom)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.run(0x4AC846, 0x4AC84F)
            self.assertEqual(m.read(m.obj + 0xC4), layer)
            m.cpu.reg_write(UC_X86_REG_EBX, m.slots)
            m.run(0x51F171, 0x51F18F)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), m.slots + 0x1C + layer * 16)

    def test_stomping_shake(self):
        """执行踩地行为的 25h 分支和原相机时钟，确认重复落脚重新计时，满 1000 毫秒解除。"""
        raw = Archive.open(load_sources()['client'] / 'Script.pvf').read(
            'monster/newmonsters/dragon/scasa/action/stomping3.act')
        body = ' '.join(raw.decode('cp949').split())
        self.assertIn('[FRAME] 8 8 [DIRECT DO BEHAVIOR] [ME] 0', body)
        self.assertIn('[LIMIT] 2 [FRAME] 9 9 [DO BEHAVIOR] [ME] 1', body)
        self.assertIn('[SHAKING] 1 1000', body)
        for elapsed in (999, 1000):
            m = PassiveActionMachine()
            camera = m.obj + 0x9000
            m.stub(m.read(m.read(m.obj) + 0x60), 0, result=m.slots)
            m.write(m.slots + 0x114, camera)
            m.write(m.custom + 0x28, m.last, m.last + 8)
            m.write(m.last, 1, 1000)
            m.stub(0xBC3C70, 0)
            m.stub(0xBC3BF0, 2)
            m.stub(0xBC3B90, 0, result=elapsed)
            m.stub(0x92B830, 0, result=2)
            for _ in range(3):
                m.cpu.reg_write(UC_X86_REG_EAX, 0x25)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_EDI, m.action)
                m.cpu.reg_write(UC_X86_REG_ESI, m.custom)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
                m.run(0xAF07D2, 0xAF082B)
            self.assertEqual([obj for pc, obj, _ in m.log if pc == 0xBC3C70], [camera + 0xF4] * 3)
            self.assertEqual([m.read(camera + n) for n in (0xEC, 0xF0)], [1, 1000])
            m.call(0x548E70, camera)
            value = int(elapsed < 1000)
            self.assertEqual([m.read(camera + n) for n in (0xEC, 0x124, 0x128)], [value] * 3)

    def test_render(self):
        """用真实房间、实际处理链和新版宽屏检查两个镜头。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib',
                        '--', 'scasa_visual', 'jungle_effect_objects', 'town::draw_order::',
                        'wide_effects_test::flash_', '--test-threads=1'], cwd=ROOT, check=True)
