"""隔离执行物品栏命中、悬停绘制、详情开关和定位，记录同版本来源与指令区间。"""
import argparse
import hashlib
import json
import re
import struct
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from exe_disasm import ROOT, load_pe
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_game_windows_exe import OriginalGameWindows
from reference_npk import parse_img, decode_pixels, resolve
from reference_pvf import Archive
from test_pvf import TOKEN_RE, decode

REPORT = ROOT / 'docs/resources/evidence/item-hover.json'
RANGES = {
    '旧装备属性表': (0x44B0F9,0x44B346), '装备品级取值': (0x468E14,0x468FD4),
    '补抽旧表零项': (0x4693EA,0x469BC8), '装备品级分档': (0x459D00,0x459D4F),
    '品级文字与颜色': (0x45A870,0x45A8B2), '品级色表': (0xD1FACC,0xD1FAE0),
    '重量组行': (0x9CAB92,0x9CAC1D), '售价组行': (0x9CAF9B,0x9CB09D),
    '装备限制与品级': (0x9CB694,0x9CBCB1), '价格表路径': (0x44DE70,0x44DE84),
    '出售资格': (0x483F70,0x483FF4), '附着类型检查': (0x484070,0x4840D7),
    '装备积分价格': (0x8DC1A6,0x8DC1CC), '堆叠积分价格': (0x8D8B75,0x8D8B9B),
    '价格表读取': (0x8D12A0,0x8D14B8), '出售单价': (0x4843F0,0x484488),
    '耐久折价': (0x484F50,0x484F86), '装备价格': (0x8DC137,0x8DC180),
    '装备价值回退': (0x8DE581,0x8DE5A6), '堆叠价格': (0x8D8B2C,0x8D8B75),
    '堆叠价值回退': (0x8D9E1C,0x8D9E28),
    '宠物初始等级': (0x902065,0x902107), '宠物技能文字': (0x9029B3,0x902A92),
    '宠物技能说明': (0x9C7D40,0x9C9D50), '宠物等级插值': (0x532870,0x5328A5),
    '宠物装备属性': (0x9C0FB0,0x9C104F), '武器技能倍率': (0x9CB261,0x9CB4EC),
    '装备实例更新': (0x46BC10,0x46BF33), '公共属性变化': (0x466FB0,0x46885C),
    '属性随机参数': (0x44D3AE,0x44D3E6), '单项属性变化': (0x45B5B0,0x45B6BF),
    '原显式随机数': (0x92B830,0x92B89B), '原浮点插值': (0xBC7400,0xBC7429),
    '原舍入': (0x449F70,0x44A019), '攻速档位': (0x9BEF00,0x9BEF84),
    '宠物栏页签': (0x97274A,0x972942), '宠物栏页容量': (0xEAE860,0xEAE86C),
    '套装声明': (0x8DDAEE,0x8DDE25), '套装来源': (0x465310,0x465388),
    '套装查询': (0x9D3A40,0x9D3BE3), '整套激活': (0x4669D0,0x466B4B),
    '装备损坏': (0x4F7A10,0x4F7A3C), '耐久声明': (0x8DBE4F,0x8DBE81),
    '耐久颜色': (0x9CB62C,0x9CB687), '计件效果': (0x9D6910,0x9D6AB0),
    '计件标题括号': (0xD245D8,0xD245E0), '整套属性': (0x9D3CA0,0x9D6910),
    '光环声明': (0x8D718A,0x8D760D), '光环整套': (0x9D2690,0x9D28D5),
    '光环单件': (0x9BF6E0,0x9BF931), '城镇速度': (0x8D7B62,0x8D7B98),
    '套装组行': (0x9D6AB0,0x9D81E0), '作用范围': (0x9C1360,0x9C1420),
    'ImageManager': (0x440520, 0x440540), 'IMG': (0x484B57, 0x484B79),
    '颜色': (0x483960, 0x4839B3), '物品名称颜色': (0x483AF0, 0x483B3D),
    '格子高亮': (0x4839E0, 0x483A16), '部位名称': (0xCFC1E0, 0xCFC340),
    '物品栏命中': (0x974920, 0x9749F8), '页起点': (0x974B10, 0x974B68),
    '穿戴命中': (0x974C30, 0x974CA6), '穿戴坐标': (0xEAE990, 0xEAE9E0),
    '物品栏更新': (0x974EC0, 0x97523A), '空穿戴位': (0x976270, 0x976303),
    '提示子控件': (0x976C48, 0x976C7D), '物品栏绘制': (0x977040, 0x977780),
    '装扮命中': (0x968630, 0x9687EA), '装扮取物': (0x968EC0, 0x968F33),
    '装扮更新': (0x9690E1, 0x96924C), '装扮绘制': (0x969CA0, 0x96A02F),
    '宠物命中': (0x970360, 0x970496), '宠物更新': (0x970B0D, 0x970C89),
    '宠物绘制': (0x971A50, 0x971EFD), '快捷物品控件': (0xA4BEEA, 0xA4BF59),
    '快捷物品更新': (0xA516CD, 0xA51805), '快捷物品绘制': (0xA53CEA, 0xA53E8F),
    '公共提示': (0xA52420, 0xA52777), '弹窗打开': (0x951100, 0x9512C0),
    'CNRDItemInfoWindow': (0xEB3944, 0xEB39AC), '打开': (0x9CEF90, 0x9CF1F8),
    '关闭': (0x9C0C70, 0x9C0CCF), '定位': (0x9C0CD0, 0x9C0FB0),
    '定位分派': (0x9C1730, 0x9C1749), '组行': (0x9CA440, 0x9CEC40),
    '属性': (0x9C3E70, 0x9C7C20), '说明': (0x9C3D30, 0x9C3E70),
    '添加记录': (0x9C7C20, 0x9C7D40), '绘制': (0x9CECA0, 0x9CEF87),
    'EQU': (0x8DB3F2, 0x8DB7FE), 'EQU实例': (0x469D70, 0x46A056),
    '物品公共数据': (0x48BE20, 0x48BE24), '名称': (0x460B10, 0x460D10),
    '物品类型': (0x483810, 0x483824), '可堆叠物品名称': (0x46F050, 0x46F058),
    '宽度': (0x99FA70, 0x99FA7B), '高度': (0x99FF30, 0x99FF3A),
    '装扮坐标': (0xEAE2A0, 0xEAE2E8), '宠物坐标': (0xEAE830, 0xEAE850),
    '默认说明键': (0x44F665, 0x44F673), '设置读取': (0xB47940, 0xB47976),
    '说明键名指针': (0x107F260, 0x107F264), '键名': (0xEAB434, 0xEAB438),
    '套装判定': (0x45ABC0, 0x45AC06), '套装说明': (0x9D81E0, 0x9D8280),
    '等级读取': (0x484490, 0x4844BE), '添加行': (0x9D0780, 0x9D0802),
    '装扮帮助': (0x968BF0, 0x968EC0), '宠物帮助': (0x971640, 0x971A50),
    '技能两排': (0xA53E8F, 0xA5406C), '详情工厂': (0x992425, 0x99245D),
    '普通提示背景': (0xA41240, 0xA41300), '详情背景': (0x98FEC0, 0x990615),
    '详情尺寸设置': (0x991360, 0x991460), '详情样式设置': (0x991460, 0x9914B0),
    '等级修正': (0x4841F0, 0x484286), '套装切换': (0x9D37D0, 0x9D38F0),
    '物品栏提示回调': (0x975D50, 0x976270), 'HUD更新前置判断': (0xA50FD0, 0xA510C3),
    '装备最低等级': (0x8DBA44, 0x8DBA67), 'STK最低等级': (0x8D8904, 0x8D8928),
    'STK': (0x8D8102, 0x8D82EC), 'STK实例': (0x48041C, 0x480620),
    'CNRDEquipment': (0xD29DFC, 0xD29E80), 'CNRDStackable': (0xD20D0C, 0xD20D90),
}


def digest(data):
    """计算原始字节摘要。"""
    return hashlib.sha256(data).hexdigest()


class Hover(OriginalGameWindows):
    """只在私有 CPU 中构造对象，保留原命中、分支、取槽、绘图参数和窗口定位。"""

    def __init__(self):
        """控件坐标设为非零值，构造一个物品、角色及可以记录调用的设备边界。"""
        super().__init__()
        # 公共焦点复核会清空测试管理器，必须先于写入指针对象执行。
        assert not self.focus_on_open(42)
        assert self.popup_group(42) == 2
        self.window, self.ctrl, self.info = 0x2020000, 0x2021000, 0x2022000
        self.actor, self.item, self.cells = 0x2030000, 0x2032000, 0x2034000
        self.hud, self.inventory = 0x2040000, 0x2050000
        self.control(self.ctrl, (100, 40, 240, 364))
        self.write(self.window + 4, self.ctrl, self.manager)
        self.write(0x107F0A0, -1, -1, self.ctrl)
        self.write(0x10DC134, self.actor)
        self.write(self.actor, self.actor + 0x100)
        self.write(self.actor + 0x54C, self.stop + 0x100)
        self.write(self.item, self.item + 0x100)
        self.write(self.item + 0x10C, self.stop + 0x200)
        self.write(0x108C6F4, self.inventory)
        self.write(self.inventory + 0x20, self.cells)
        self.write(0x108E3F0, self.stop + 0x300)
        self.write(self.info, 0xEB3944)
        self.write(self.info + 8, self.info + 0x200)
        self.write(self.info + 0x10, self.manager, 14, 6, 1)
        self.write(self.manager + 0x199C, self.manager + 0x2000)
        self.device = 0x2060000
        self.write(0x116A524, self.device)
        self.write(self.device, self.device+0x100)
        self.write(self.device+0x14C, self.stop+0x400, self.stop+0x500)
        self.write(self.device+0x158, self.stop+0x600)
        self.write(self.hud + 4, self.manager)
        self.equipped = 0
        self.events = []
        # 物品数组上限由测试提供，保留原索引、比较与物品指针读取。
        for addr, pop in [(0x402180, 0), (self.stop+0x100, 4), (self.stop+0x200, 16),
                          (0x951100, 12), (0x951000, 4), (0xBA9E40, 0), (0xBA9EB0, 0),
                          (0xBCBAF0, 12), (0xB2EB90, 0), (0x401CD0, 0), (0xA52420, 0),
                          (self.stop+0x400, 4), (self.stop+0x500, 0), (self.stop+0x600, 0)]:
            self.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=addr, end=addr)
        self.call(0xCFC1E0, 0)

    def record(self, cpu, address, size, user):
        """记录原调用栈，字符串指针以原编号代替，格式化仅检查参数。"""
        sp = cpu.reg_read(UC_X86_REG_ESP) + 4
        args = struct.unpack('<11I', cpu.mem_read(sp, 44))
        if address == 0x402180:
            cpu.reg_write(UC_X86_REG_EAX, 232)
        elif address == self.stop + 0x100:
            cpu.reg_write(UC_X86_REG_EAX, self.equipped)
        elif address == 0xB2EB90:
            cpu.reg_write(UC_X86_REG_EAX, args[0])
        elif address == 0x401CD0:
            self.events.append(('format', *args[2:4]))
        elif address == 0xA52420:
            self.events.append(('help', *args[:5], *args[6:]))
        elif address == 0x951100:
            self.events.append(('open', *args[:3]))
            cpu.reg_write(UC_X86_REG_EAX, self.info)
        else:
            name, count = {0x951000: ('close', 1), 0xBA9E40: ('begin', 2),
                           0xBA9EB0: ('end', 1), 0xBCBAF0: ('sprite', 3),
                           self.stop+0x400: ('style', 1), self.stop+0x500: ('restore', 0),
                           self.stop+0x600: ('text', 5),
                           self.stop+0x200: ('icon', 4)}[address]
            self.events.append((name, *args[:count]))

    def run_block(self, start, end, x, y, hud=False, slot=None):
        """准备原栈帧，执行片段至下一业务边界，检查指令没有超限退出。"""
        self.events.clear()
        self.write(0x12907C4, x, y)
        self.write(self.stack + 4, self.stop, self.ctrl)
        self.write(self.stack - 8, self.hud)
        self.write(self.stack - 16, self.hud)
        for reg, value in [(UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack-0x1000),
                           (UC_X86_REG_ESI, self.window), (UC_X86_REG_EBX, self.hud if hud else 0)]:
            self.cpu.reg_write(reg, value)
        if slot is not None:
            # A51788 之前已算出物品槽和数组上限，继续执行原取物、开关及锚点传递。
            self.write(self.stack - 0x18, slot)
            self.write(self.stack - 0xC, self.inventory)
            self.cpu.reg_write(UC_X86_REG_EDI, 232)
        self.cpu.emu_start(start, end, count=50000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        return self.events.copy()

    def highlight(self, x, y):
        """返回公共绘制入口应该向设备提交的顺序及贴图标识。"""
        return [('begin', 2, 0), ('sprite', x-1, y-1, self.stop+0x300), ('end', 2)]

    def verify_slots(self, strings):
        """逐格执行三个常驻栏位的原命中，验证边界、滚动偏移和十个部位的提示实参。"""
        names = []
        for first, count, table, entry in [(0, 9, 0xEAE2A0, 0x968780),
                                            (9, 10, 0xEAE990, 0x974C30),
                                            (19, 4, 0xEAE830, 0x970420)]:
            for i in range(count):
                dx = self.read(table+i*4)
                dy = self.read(table+(count+i)*4)
                x, y = 100+dx, 40+dy
                for offset, expected in [(0, first+i), (27, first+i), (28, 23)]:
                    self.write(0x12907C4, x+offset, y+offset)
                    assert self.call(entry, self.window) == expected
                begin, end = {0:(0x969D7D,0x969E7C), 9:(0x977137,0x977217),
                              19:(0x971C07,0x971CF3)}[first]
                assert self.run_block(begin, end, x, y) == self.highlight(x, y)
                if first != 9:
                    continue
                expected = [('format', 0xDF, 0x3E2+i),
                            ('help', x+14, y, 0xFFFFFFFF, 0xFF000000, 2, 0, 0, 1600, 0, 0)]
                assert self.run_block(0x976270, 0x9762FC, x, y) == expected
                self.equipped = self.item
                assert not self.run_block(0x976270, 0x9762FC, x, y)
                self.equipped = 0
                names.append([first+i, dx, dy, hex(0x3E2+i), strings[0xDF] % strings[0x3E2+i]])
        self.write(self.window+0x110, 28)
        self.write(self.window+0x108, 2)
        self.write(self.window+0x11C, 1)
        for entry, count, cols, left, top, scroll in [(0x974920,32,8,0,166,0),
                (0x9686A0,28,7,10,231,14), (0x970360,28,7,10,207,7)]:
            for i in range(count):
                x, y = 100+left+30*(i%cols), 40+top+30*(i//cols)
                for delta in (0, 27, 28, 29):
                    self.write(0x12907C4, x+delta, y+delta)
                    assert self.call(entry, self.window, 1) == (i+scroll if delta<28 else 0xFFFFFFFF)
                begin, end = {0x974920:(0x977375,0x977408), 0x9686A0:(0x969FAF,0x96A032),
                              0x970360:(0x971E80,0x971F00)}[entry]
                assert self.run_block(begin, end, x, y) == self.highlight(x, y)
                assert not self.run_block(begin, end, x+28, y)
        starts = [self.call(0x974B10, 0, i) for i in range(6)]
        assert starts == [9, 41, 73, 137, 105, 232]
        return dict(equipment=names, page_start=starts)

    def verify_pages(self):
        """带滚动偏移核对装扮、徽章、宠物三页的取物和各自的窗口上下文。"""
        self.write(self.window+0x114, self.actor)
        self.write(self.window+0x108, 2, 2, 28)
        self.write(self.window+0x11C, 1, 1, 1)
        self.write(0x108C700, self.inventory, self.inventory)
        for context, page_field, begin, end, y, slots in [
            (2, 0x104, 0x9690E1, 0x96924C, 271, [14, 183]),
            (3, 0x118, 0x970B0D, 0x970C89, 247, [7, 147, 196]),
        ]:
            self.write(0x104A048, context)
            for page, slot in enumerate(slots):
                self.write(self.window+page_field, page)
                assert self.run_block(begin, end, 110, y) == [('close',42)]
                self.write(self.cells+4*slot, self.item)
                assert self.run_block(begin, end, 110, y) == [('open',42,self.item,context)]
                self.write(self.cells+4*slot, 0)

    def verify_hover(self):
        """执行普通栏和 HUD 的空槽、有物、去重及上下文退出；窗口打开边界返回测试窗口。"""
        self.write(0x104A048, 1)
        assert self.run_block(0x977375, 0x977408, 100, 206) == self.highlight(100, 206)
        assert not self.run_block(0x977375, 0x977408, 128, 206)
        assert self.run_block(0x9750C7, self.stop, 100, 206) == [('close', 42)]
        self.write(0x104A048, 0)
        assert not self.run_block(0x9750C7, self.stop, 100, 206)
        for page, base in enumerate([9, 41, 73, 137, 105]):
            self.write(self.window+0xF0, page)
            self.write(self.cells+4*base, self.item)
            assert self.run_block(0x9750C7, self.stop, 100, 206) == [('open',42,self.item,1)]
            assert self.run_block(0x977375, 0x977408, 100, 206) == self.highlight(100, 206)
        self.write(0x104A048, 1)
        for addr in (0x1160D90, 0x1160D94):
            self.write(addr, self.item)
            assert not self.run_block(0x9750C7, self.stop, 100, 206)
            self.write(addr, 0)
        for state in (1, 2):
            self.write(self.manager+0x19A0, state)
            assert self.run_block(0x9750C7, self.stop, 100, 206) == [('close',42)]
        self.write(self.manager+0x19A0, 0)
        self.equipped = self.item
        assert self.run_block(0x9750C7, self.stop, 275, 118) == [('open',42,self.item,1)]
        self.write(0x107F0A8, -1)
        assert not self.run_block(0x977375, 0x977408, 100, 206)
        for i in range(6):
            ctrl, x = self.hud+0x100+i*0x100, 84+i*30
            self.write(self.hud+12+i*4, ctrl)
            self.control(ctrl, (x, 441, 28, 28))
        self.write(0x104A048, 0)
        for i in range(6):
            ctrl, x = self.hud+0x100+i*0x100, 84+i*30
            self.write(0x107F0A8, ctrl)
            assert self.run_block(0xA53CEA, 0xA53E8F, x, 441, True) == self.highlight(x,441)
            assert self.run_block(0xA51788, 0xA51805, x, 441, True, i+3) == [('close',42)]
            self.write(self.cells+(i+3)*4, self.item)
            assert self.run_block(0xA53CEA, 0xA53E8F, x, 441, True) == [
                ('icon', x, 441, 0, 1), *self.highlight(x,441)]
            assert self.run_block(0xA51788, 0xA51805, x, 441, True, i+3) == [('open',42,self.item,0)]
            assert self.read(self.info+0x214) == x-76 and self.read(self.info+0x218) == 351
            self.write(self.cells+(i+3)*4, 0)
        self.events.clear()
        self.write(0x1160D90, self.item, self.item)
        self.write(self.info+0x140, 0x0101)
        self.write(self.manager+0x2050, 120)
        self.call(0x9C0C70, self.info)
        assert self.events == [('close', 119)]
        assert self.read(0x1160D90) == self.read(0x1160D94) == self.read(self.info+0x140) == 0
        assert self.read(0x104A048) == 25 and self.read(self.manager+0x2050) == 255

    def verify_position(self):
        """从原虚表进入普通详情定位，核对上方、下方、两侧和占满高度的情况。"""
        samples = []
        for x, y, rows, left, top in [(84,441,6,8,351), (100,40,6,24,68),
                                       (5,46,6,0,74), (575,46,6,460,74), (300,200,36,224,0)]:
            self.write(self.info+0x18, rows)
            self.call(self.read(0xEB3944+0x48), self.info, x, y, 28, 28)
            rect = [self.read(self.info+0x214), self.read(self.info+0x218),
                    self.call(0x99FA70, self.info), self.call(0x99FF30, self.info)]
            assert rect == [left, top, 180, 13*rows+12], rect
            samples.append(dict(slot=[x,y], rows=rows, rect=rect))
        return samples

    def verify_rows(self):
        """给原绘制循环提供合成行，记录跨列坐标和鼠标透明度，不替代原组行算法。"""
        records = self.info + 0x400
        self.write(self.info+0x214, 100, 0)
        self.write(self.info+0xF4, 348, 480)
        self.write(self.info+0xD4, records, records+120)
        expected = []
        for i, (row, x, y) in enumerate([(0,107,7), (35,107,462), (36,287,46)]):
            address = records + i*40
            self.write(address, row, 0x104A064, 0xFFEDD568)
            self.write(address+0x10, 65, 0, 0, 0, 1, 7)
            expected.extend([('style',0x104A064),
                             ('text',self.device,x,y,0xFFEDD568,address+0x10), ('restore',)])
        for x, y, alpha in [(100,20,255), (101,450,255), (101,449,120), (448,11,255)]:
            self.write(self.manager+0x2050, 255)
            self.cpu.reg_write(UC_X86_REG_EDI, self.info)
            assert self.run_block(0x9CEE00, 0x9CEF53, x, y) == expected
            assert self.read(self.manager+0x2050) == alpha


def pvf_samples(client):
    """用本地 PVF 注册表定位三份样本，按 string.lst 核对中文键，保留原脚本格式。"""
    archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
    result = dict(version=archive.version, sha256=digest(archive.data), samples=[])
    tables = dict(re.findall(r'(\d+)\s+`([^`]+)`', decode(archive.read('string.lst'))[1]))
    for group, ids in [('equipment', (27000, 10034)), ('stackable', (1000,))]:
        listing = decode(archive.read(f'{group}/{group}.lst'))[1]
        paths = {int(i): group+'/'+name.lower().replace('\\', '/')
                 for i, name in re.findall(r'(\d+)\s+`([^`]+)`', listing)}
        body = (client / 'Strings' / (group+'.txt')).read_bytes()
        result[group+'.txt'] = digest(body)
        words = dict(line.split('>', 1) for line in body.decode('gbk').splitlines() if '>' in line)
        for item in ids:
            raw = archive.read(paths[item])
            tokens = [m.group() for m in TOKEN_RE.finditer(decode(raw)[1])
                      if m.lastgroup in ('quoted', 'tag', 'atom')]
            fields = {}
            for i, tag in enumerate(tokens):
                if tag in ('[name]', '[name2]', '[flavor text]', '[basic explain]', '[detail explain]', '[explain]'):
                    ref = tokens[i+1]
                    table, key = re.fullmatch(r'<(\d+)::([^>]+)>', ref).groups()
                    assert tables[table].lower() == f'{group}/{group}.kor.str'
                    fields[tag] = [ref, words[key]]
                elif tag in ('[rarity]', '[minimum level]', '[durability]'):
                    fields[tag] = int(tokens[i+1])
                elif tag == '[hp recovery]':
                    fields[tag] = tokens[i+1:i+5]
            result['samples'].append(dict(id=item, path=paths[item], sha256=digest(raw), fields=fields))
    return result


def image_evidence():
    """仅解码现有重打包中的高亮帧，核对 IMG 正文及原始像素分布。"""
    root = ROOT / 'dnf-client'
    manifest = json.loads((root/'game-ui-resources.json').read_text(encoding='utf-8'))
    (package, entry), = [(p, e) for p in manifest['packages'] for e in p['entries']
                         if e['path'] == 'sprite/interface/iteminventorywindow.img']
    with (root/package['output']).open('rb') as stream:
        stream.seek(entry['offset'])
        data = stream.read(entry['bytes'])
    assert digest(data) == entry['sha256']
    img = parse_img(data)
    index, frame = resolve(img, 6)
    _, pixels = decode_pixels(data, img, 6)
    assert (index, frame['color'], frame['width'], frame['height']) == (6,14,30,30)
    values = struct.unpack('<900H', pixels)
    return dict(path=entry['path'], sha256=digest(data), index=index, frame=frame,
                pixels_sha256=digest(pixels), distinct=len(set(values)), black=values.count(0x8000),
                mean_rgb5=[round(sum((v >> shift) & 31 for v in values)/900, 3) for shift in (10,5,0)])


def variation_machine():
    """初始化 45B5B0 使用的原浮点常量，仅替换受保护浮点读取。"""
    cpu = OriginalGameWindows()
    cpu.write(0x108E118, 1)
    cpu.write(0x108D90C, 1)
    cpu.write(0x108E110, 0x42C80000)
    cpu.write(0x108D904, 0x3F000000)
    cpu.cpu.mem_write(0x438B60, bytes.fromhex('D9 01 C3'))
    return cpu


def verify_quality():
    """隔离执行 45B5B0 及其随机、插值和舍入调用。"""
    cpu = variation_machine()
    result = []
    for seed in (0, 1, 0x12345678, 0xffffffff):
        cpu.write(cpu.manager, seed)
        values = [cpu.call(0x45B5B0, 0, n, cpu.manager, rate, cap, 9)
                  for n, rate, cap in [(0, 10, 10), (13, 20, 5), (13, 20, 5),
                                       (420, 5, 8), (-5, 20, 5), (15, 20, 5), (20, 20, 5)]]
        result.append(dict(seed=seed, values=[v if v < 2**31 else v-2**32 for v in values],
                           final_seed=cpu.read(cpu.manager)))
    return result


def verify_grade_and_price(strings):
    """原分档与颜色函数使用内存中的装备实例，折价函数读取 PVF 首个倍率。"""
    archive = Archive.open(load_sources()['client']/'Script.pvf')
    price = archive.read('equipment/pricetable.tbl')
    old = archive.read('equipment/oldequipmentstatinfolist.dat')
    ratios = list(map(int, price.split()[1:4]))
    numbers = list(map(int, old.split()))
    assert len(numbers) == 18432*34 and ratios == [200, 150, 225]
    start = numbers[::34].index(11307)*34
    row = numbers[start+1:start+34]
    assert row[:10] == [0, 0, 22, 13, 0, 0, 0, 2736, 0, 0]
    cpu = variation_machine()
    samples = []
    for grade, seed in enumerate((0, 2, 1, 4, 11)):
        cpu.write(cpu.manager, seed)
        stats = [cpu.call(0x45B5B0, 0, row[index], cpu.manager, rate, cap, 11)
                 for index, rate, cap in [(2, 20, 5), (3, 20, 5), (7, 5, 8)]]
        assert cpu.call(0x459D00, 0, row[7], stats[2], 8) == grade
        samples.append(dict(seed=seed, stats=stats))
    assert samples[2]['stats'] == [24, 15, 2736]
    # 只替换受保护数值的读取，保留原虚表、分档、颜色查表和整数折价。
    cpu.cpu.mem_write(0x402180, bytes.fromhex('8B 01 C3'))
    cpu.write(0x114B670, ratios[0])
    cpu.write(cpu.manager, 0xD29DFC)
    grades = [cpu.call(0x459D00, 0, 2736, actual, 8) for actual in range(2728, 2745)]
    assert grades == [0]*2 + [1]*4 + [2]*5 + [3]*4 + [4]*2
    assert cpu.call(0x459D00, 0, 13, 5, 8) == cpu.call(0x459D00, 0, 7, 8, 8) == 2
    colors = []
    for i in range(5):
        cpu.write(cpu.manager+0x170, i)
        colors.append(cpu.call(0x45A890, cpu.manager))
    prices = [cpu.call(0x484F50, 0, 42400, n, 40) for n in (0, 1, 40, 20, 40)]
    assert prices == [0, 212, 8480, 4240, 8480]
    # CNRDStackable 转装备的 RTTI 边界返回空，保留原虚表的可售性检查和单价计算。
    cpu.cpu.mem_write(0xC5BA03, bytes.fromhex('31 C0 C3'))
    cpu.write(cpu.manager, 0xD20D0C, 1)
    stack_prices = []
    for attach, points in ((0, 0), (1, 0), (2, 0), (0, 1)):
        cpu.write(cpu.manager+0x2C, attach)
        cpu.write(cpu.manager+0x44, 100, points)
        stack_prices.append(cpu.call(0x4843F0, cpu.manager))
    assert stack_prices == [20, 20, 0, 0]
    return dict(stack_prices=stack_prices, price_sha256=digest(price), old_sha256=digest(old), ratios=ratios,
                old_11307=row, samples=samples, defense_2728_2744=grades, colors=colors,
                labels=[strings[1750+i] for i in range(5)], prices=prices)


def report():
    """生成静态地址摘要与隔离执行记录，地址区间右端不含。"""
    if not __debug__:
        raise RuntimeError('复核需要启用 Python 断言')
    cpu = Hover()
    raw, base, sections, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    lang = (ROOT/'dnf-client/native/ui-numbered-zh.str').read_bytes()
    strings = {int(k):v for line in lang.decode('gbk').splitlines() if '>' in line
               for k,v in [line.split('>',1)] if k.isdecimal()}
    slots = cpu.verify_slots(strings)
    cpu.verify_pages()
    cpu.verify_hover()
    samples = cpu.verify_position()
    cpu.verify_rows()
    ranges = {name: dict(begin=hex(a), end=hex(b), sha256=digest(raw[offset(a):offset(b)]))
              for name,(a,b) in RANGES.items()}
    _, _, rva, length, start = sections[0]
    calls = []
    for m in re.finditer(b'\xe8', raw[start:start+length-4]):
        va = base+rva+m.start()
        if va+5+struct.unpack_from('<i', raw, start+m.start()+1)[0] == 0x4839E0:
            calls.append(hex(va))
    assert len(calls) == 21
    return dict(exe_sha256=digest(raw), image_base=hex(base), ranges=ranges, calls_4839e0=calls,
                language_sha256=digest(lang), template=strings[0xDF], slots=slots, positions=samples,
                quality=verify_quality(), grade_and_price=verify_grade_and_price(strings),
                image=image_evidence(), pvf=pvf_samples(load_sources()['client']),
                scope='隔离执行原命中、三栏和快捷物品开关及绘图分支、空穿戴提示实参、关闭、定位及合成行绘制。'
                      '物品数量上限、穿戴查询、格式化、窗口开关与绘制设备为测试边界。正文组行和材质混合按静态证据核对。')


def main():
    """默认导出报告，--check 在内存中重新生成并逐项核对。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    data = report()
    if args.check:
        if json.loads(REPORT.read_text(encoding='utf-8')) != data:
            raise ValueError('本地记录与来源或执行结果不一致')
    else:
        REPORT.write_text(json.dumps(data, indent=2, ensure_ascii=False)+'\n', encoding='utf-8')
    print('复核完成', len(data['ranges']), '个区间，', len(data['calls_4839e0']), '处高亮调用')


if __name__ == '__main__':
    main()
