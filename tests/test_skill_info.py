"""用本地原 EXE 的位置、类别分支和离屏登录回放检查技能说明。"""
from viewport import INSET
import os
import unittest
from unittest.mock import patch
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_EIP
import test_skill_quickslot as slots
from test_skill_quickslot import ENTER, pointer, key, drag, right
from reference_skill_quickslot import QuickSlotMachine
from test_dungeon_session import gate_events
from test_ui_runtime import png


def checkpoint(name):
    """保存本次绘制的窗口和真实角色状态。"""
    return dict(type='checkpoint', name=name)


def press(code):
    """发送完整物理键边沿。"""
    return [key(code, True), key(code, False)]


def texts(info):
    """保留同一行上的多个文本记录。"""
    return [e['text'] for e in info['entries']]


class NativeSkillInfo(QuickSlotMachine):
    """只为原方法准备对象和寄存器，位置和模式循环由原指令执行。"""
    def rect(self, x, y, rows):
        """执行 9D9360 及原宽高、控件移动虚调用。"""
        window = self.manager
        self.write(window, 0xeb38d4)
        self.write(window + 8, window + 0x200)
        self.write(window + 0x14, 14, rows, 1)
        self.call(0x9d9360, window, x, y, 28, 28)
        return [self.read(window+0x214), self.read(window+0x218),
                self.call(0x99fa70, window), self.call(0x99ff30, window)]

    def modes(self, available, count):
        """9DAA60 运行至获取预览技能之前，保留当前类别供下次切换。"""
        skill = self.manager + 0x1000
        self.write(0x1160f3c, skill)
        self.write(self.manager + 0x130, 3)
        self.cpu.mem_write(skill+0x2f0, bytes(int(i in available) for i in range(12)))
        for _ in range(count):
            self.write(self.stack, self.stop, 1)
            self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
            self.cpu.reg_write(UC_X86_REG_ECX, self.manager)
            self.cpu.emu_start(0x9daa60, 0x9daafd, count=500)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x9daafd
            yield self.cpu.reg_read(UC_X86_REG_EAX)


class SkillInfo(unittest.TestCase):
    """用独立临时账号、角色和服务端覆盖两排技能槽。"""
    setUp = slots.SkillSlots.setUp
    start = slots.SkillSlots.start
    stop = slots.SkillSlots.stop
    tearDown = slots.SkillSlots.tearDown
    peer = slots.SkillSlots.peer
    ui = slots.SkillSlots.ui

    def test_hover(self):
        """说明切换、按住去重、锁定刷新、拖拽、遮挡、失焦和离开。"""
        peer = self.peer()
        peer.roster()
        peer.create('技能说明')
        peer.close()
        events = ENTER + [pointer(420, 451), checkpoint('brief'),
                          key('F6', True), key('F6', True), checkpoint('detail'), key('F6', False)]
        for index in range(4):
            events += press('F7') + [checkpoint(str(index))]
        events += right(420, 451)[:-1] + [checkpoint('lock')]
        events += drag((420, 451), (540, 415), [checkpoint('drag')])
        events += [pointer(540, 415), checkpoint('upper'), dict(type='window_focus', value=False),
                   checkpoint('unfocused'), dict(type='window_focus', value=True),
                   pointer(420, 451), checkpoint('empty'), pointer(390, 451), checkpoint('changed'),
                   dict(type='pointer_leave'), checkpoint('left'), dict(type='key', key='I'),
                   pointer(440, 30), dict(type='mouse', down=True), pointer(440, 165),
                   dict(type='mouse', down=False), pointer(390, 451), checkpoint('covered'),
                   dict(type='key', key='I'), pointer(540, 415)]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            result, image = self.ui(events)
        states = result['checkpoints']
        info = {k: state['ui'].get('skill_info') for k, state in states.items()}
        native = NativeSkillInfo()
        self.assertEqual([info[str(i)]['mode'] for i in range(4)], list(native.modes([3,4,6,10],4)))
        for k, x, y in [('brief',408,441), ('detail',408,441), ('upper',528,405)]:
            self.assertEqual(info[k]['rect'], native.rect(x,y,info[k]['rows']))
        self.assertEqual(texts(info['brief'])[:6], ['上挑 Lv 1[地下城]', 'Upper Slash',
            '施放时间 : 瞬发', 'MP 6', '冷却时间 : 2.1秒', '操作指令 : Z'])
        self.assertIn('按(F6)键， 查看详细说明', texts(info['brief']))
        self.assertIn('浮空力比率 : 100%', texts(info['detail']))
        self.assertIn('物理攻击力 : 100% + 9', texts(info['detail']))
        self.assertIn('操作指令 : 已锁定', texts(info['lock']))
        self.assertIn('『点击鼠标右键可解除指令锁定』', texts(info['upper']))
        self.assertEqual(info['changed']['skill'], 5)
        for k in ['empty','left','drag','unfocused','covered']:
            self.assertIsNone(info[k], k)
        # 在锁定行和右键提示行直接核对 COLORREF 通道顺序，不能只验证记录中的颜色常量。
        _, _, pixels = png(image)
        upper = result['ui']['skill_info']
        x, y, width, _ = upper['rect']
        x += INSET
        for label, rgb in [('操作指令 : 已锁定', (255,50,50)),
                           ('『点击鼠标右键可解除指令锁定』', (94,182,250))]:
            row = next(e['row'] for e in upper['entries'] if e['text'] == label)
            top = y + 7 + row * 13
            self.assertTrue(any(bytes(rgb) in line[x*3:(x+width)*3] for line in pixels[top:top+13]), label)

    def test_jobs(self):
        """依次读取六种职业相同技能编号的不同 SKL，并验证空指令、单类别和静态参数。"""
        peer = self.peer()
        peer.roster()
        jobs = [('鬼斩','上挑'), ('上勾拳','前踢'), ('膝撞','浮空弹'),
                ('魔法星弹','天击'), ('空斩打','虎袭'), ('后撩踢','浮空弹')]
        for job in range(len(jobs)):
            peer.create('说明'+str(job), job)
        peer.close()
        for job, pair in enumerate(jobs):
            with self.subTest(job=job):
                events = ENTER[:1] + [dict(type='key', key='ArrowRight')]*job + ENTER[1:]
                events += [pointer(390,451)] + press('F6') + [checkpoint('a'), pointer(420,451),
                           checkpoint('b')] + press('F7') + [checkpoint('mode'), pointer(450,451)]
                events += press('F7') + [checkpoint('back')]
                states = self.ui(events, str(job))[0]['checkpoints']
                a,b,mode,back = [states[k]['ui']['skill_info'] for k in ['a','b','mode','back']]
                for name,info in zip((*pair,'后跳'), (a,b,back)):
                    self.assertEqual(texts(info)[0], name+' Lv 1[地下城]')
                    self.assertTrue(info['detailed'])
                    self.assertNotIn('%%', ''.join(texts(info)))
                    self.assertNotIn('<', ''.join(texts(info)))
                self.assertEqual(mode['mode'], 3 if job==3 else 4)
                if job == 3:
                    self.assertFalse(any('锁定' in t for t in texts(a)))
                    self.assertIn('基本穿刺力 : 70%', texts(a))
                    self.assertIn('施放时间 : 0.4秒', texts(a))
                if job in [2,5]:
                    self.assertNotEqual(texts(b)[4], texts(mode)[4])

    def test_dungeon(self):
        """悬停上排第四格时 R 仍施放，预览切换不影响真实 MP 及冷却。"""
        peer = self.peer()
        peer.roster()
        peer.create('说明施放')
        peer.close()
        events = gate_events()
        events[3:3] = drag((420,451),(480,415))
        events += [dict(type='click',control='worldmap-start'),dict(type='wait_server'),
                   dict(type='tick',milliseconds=1000),dict(type='wait_server'),
                   dict(type='tick',milliseconds=2400),dict(type='tick',milliseconds=32),
                   pointer(480,415),checkpoint('before')]
        events += press('F6') + press('F7') + [checkpoint('preview'),key('KeyR',True),checkpoint('cast')]
        states = self.ui(events)[0]['checkpoints']
        before, preview, cast = [states[k] for k in ('before','preview','cast')]
        self.assertEqual(before['dungeon']['mp'], preview['dungeon']['mp'])
        self.assertEqual(preview['ui']['skill_info']['mode'],4)
        self.assertTrue(preview['ui']['skill_info']['detailed'])
        self.assertTrue(cast['dungeon']['z_cooling'])
        self.assertLess(cast['dungeon']['mp'], before['dungeon']['mp'])
