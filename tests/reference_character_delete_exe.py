"""隔离执行固定 EXE 的删除输入消费者，只替换 CRT、文本读取、网络及窗口管理边界。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


class OriginalCharacterDelete(OriginalGameWindows):
    """保留原条件跳转、确认词门、序号/姓名复核和请求参数压栈。"""

    def __init__(self):
        """分配独占窗口、CNEdit、名册和外部边界，不运行任何游戏进程。"""
        super().__init__()
        self.window, self.edit, self.ok, self.cancel = 0x2020000, 0x2021000, 0x2022000, 0x2023000
        self.page, self.roster, self.global_state = 0x2030000, 0x2040000, 0x2050000
        self.name, self.current_name, self.input, self.phrase = 0x2060000, 0x2061000, 0x2062000, 0x2063000
        self.edit_vtable, self.refocus = 0x2070000, 0x2071000
        self.cpu.mem_write(self.refocus, b'\xc3')
        self.write(self.edit_vtable+0x30, self.refocus)
        self.write(self.edit, self.edit_vtable)
        self.write(self.window, 0xEAFDEC)
        self.write(self.window+0xD0, self.ok, self.cancel, 0, self.edit)
        self.write(self.window+0xE4, self.name)
        self.write(self.window+0xF8, 32, 2)
        self.write(0x108BDD8, self.global_state)
        self.write(self.global_state+0x20, self.page)
        self.write(self.page+0x68, self.roster)
        self.write(0x107F0A0, 99)
        self.write(self.ok+0xC, 99)
        self.write(self.cancel+0xC, 98)
        self.utf16(self.phrase, '立即删除')
        self.commands, self.closed = [], False
        self.response_mode = False
        self.response_strings, self.notices = [], []
        for entry in (0x991800, 0xBA2CD0, 0xB2EB90, 0xC5BBED, 0xB30C10,
                      0xB3CA20, 0xB3CB00, 0x43F6B0, 0xB3DB10, 0x991AF0, 0x4498C0,
                      0xBC8210, 0x951100, 0x2072000):
            self.cpu.hook_add(UC_HOOK_CODE, self.boundary, begin=entry, end=entry)
        self.write(0x107F5AC, 0x2072000)
        self.write(0x107F5A8, 0x2072000)

    def utf16(self, address, value):
        """写入完整原生宽字符串及终止符。"""
        self.cpu.mem_write(address, value.encode('utf-16le')+b'\0\0')

    def wide(self, address):
        """有界读取 CRT 边界收到的 UTF-16LE 字符串。"""
        output = bytearray()
        while len(output) < 512:
            pair = bytes(self.cpu.mem_read(address+len(output), 2))
            if pair == b'\0\0':
                return output.decode('utf-16le')
            output.extend(pair)
        raise ValueError('unterminated fixture text')

    def boundary(self, cpu, address, size, user):
        """外部调用只记录实参或提供标准库/控件接口结果，原业务分支不替换。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        argument = lambda n: self.read(stack+4+4*n)
        count, result = 0, 0
        if address == 0xBA2CD0:
            assert cpu.reg_read(UC_X86_REG_ECX) == self.edit
            result = self.input
        elif address == 0xB2EB90:
            if self.response_mode:
                self.response_strings.append(argument(0))
            else:
                assert argument(0) == 0x1DC5
            result = self.phrase
        elif address == 0xBC8210:
            assert argument(1) == 1
            self.cpu.mem_write(argument(0), bytes([self.response_code]))
        elif address == 0x951100:
            assert argument(0) == 43
            self.notices.append(self.response_strings[-1])
            count = 3
        elif address == 0xC5BBED:
            result = int(self.wide(argument(0)) != self.wide(argument(1)))
        elif address == 0xB30C10:
            assert cpu.reg_read(UC_X86_REG_ECX) == self.roster + 2*0x234
            result = self.current_name
        elif address == 0xB3CA20:
            self.commands.append(('command', argument(0)))
            count = 1
        elif address == 0xB3CB00:
            pointer, length = argument(0), argument(1)
            self.commands.append(('index', bytes(cpu.mem_read(pointer, length)).hex()))
            count = 2
        elif address == 0x43F6B0:
            self.commands.append(('name', self.wide(argument(0))))
            count = 1
        elif address == 0xB3DB10:
            self.commands.append(('send',))
        elif address == 0x991AF0:
            self.closed = True
        cpu.reg_write(UC_X86_REG_EAX, result)
        cpu.reg_write(UC_X86_REG_ESP, stack+4+4*count)
        cpu.reg_write(UC_X86_REG_EIP, self.read(stack))

    def update(self, text, clicked=False, submitted=False, name='待删除角色', current_name=None):
        """执行 9A3250 的整条输入链，返回原指令写入的按钮、等待标记和网络实参。"""
        self.utf16(self.name, name)
        self.utf16(self.current_name, name if current_name is None else current_name)
        self.utf16(self.input, text)
        self.cpu.mem_write(self.ok+0x11, bytes([clicked]))
        self.cpu.mem_write(self.edit+0x7C, bytes([submitted]))
        self.call(0x9A3250, self.window)
        return dict(enabled=bool(self.cpu.mem_read(self.ok+0x11,1)[0]), closed=self.closed,
                    waiting=bool(self.cpu.mem_read(self.page+0x13C,1)[0]), commands=self.commands)

    def response(self, error=None):
        """执行原命令6应答分派及40FAB0清除等待，区分消息窗口和仅日志分支。"""
        self.response_mode = True
        self.response_code = 0 if error is None else error
        frame = self.stack-0x100
        self.cpu.mem_write(frame+0xC, bytes([error is None]))
        self.cpu.mem_write(self.page+0x13C, b'\1')
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0x41104C, 0x41FFD5, count=1000)
        return dict(strings=self.response_strings, notices=self.notices,
                    waiting=bool(self.cpu.mem_read(self.page+0x13C,1)[0]))
