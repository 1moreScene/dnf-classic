"""在 Citris-60 原 PE32 中连接 XML 解析、对象通知、EFFECT、NPK 索引查询与播放门。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows


class OriginalSound(OriginalGameWindows):
    """保持实际虚表和路径消费者。仅为系统接口、设备和已经扫描的原包目录准备隔离输入。"""

    def allocate(self, cpu, address, size, user):
        """按实际尺寸分配。BEA640 的指针表占 0x40000 字节。"""
        amount = self.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        cpu.reg_write(UC_X86_REG_EAX, self.cursor)
        self.cursor += (amount + 15) & ~15
        assert self.cursor < 0x2200000

    def wide(self, ptr):
        """读取测试 XML 中原始 ASCII 字符对应的 UTF-16 字串，保留空格。"""
        return bytes(self.cpu.mem_read(ptr, 512)).decode('utf-16le', 'replace').split('\0')[0]

    def put(self, ptr, text):
        """向私有地址写入以零结束的 UTF-16 字串。"""
        self.cpu.mem_write(ptr, (text + '\0').encode('utf-16le'))

    def external(self, where, ret, count, function):
        """只提供外部调用返回值与栈约定，不替代查表、名称转换、权限或失败分支。"""
        def invoke(cpu, entry, size, data):
            """按栈序读取参数，并回填系统调用的结果。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            args = [self.read(sp + 4 * (i + 1)) for i in range(count)]
            cpu.reg_write(UC_X86_REG_EAX, int(function(*args) or 0))
        self.cpu.mem_write(where, bytes([0xc2, ret, 0]) if ret else b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, invoke, begin=where, end=where)

    def __init__(self):
        """准备同一版本的 CRT、Windows 字符转换和 BSTR 接口。"""
        super().__init__()
        self.cursor = 0x2100000
        self.cpu.mem_map(self.cursor, 0x100000)
        for addr in (0x401E80, 0xC5C918):
            self.cpu.mem_write(addr, b'\xc3')
            self.cpu.hook_add(UC_HOOK_CODE, self.allocate, begin=addr, end=addr)
        self.cpu.mem_write(0xC5B6DA, b'\xc3')
        for addr, fn in [(0xC602D2, lambda c: chr(c).isspace()), (0xC601A6, lambda c: chr(c).isalpha()),
                         (0xC6030C, lambda c: chr(c).isalnum()), (0xC5C239, lambda c: ord(chr(c).lower())),
                         (0xC5F2A9, lambda c: ord(chr(c).lower()))]:
            self.external(addr, 0, 1, fn)

        def convert(cp, flags, src, length, dst, capacity):
            """原始 XML 行均是 ASCII，按原程序传入的字节数转换，包括结尾零。"""
            raw = bytes(self.cpu.mem_read(src, length))
            assert cp == flags == 0 and raw.isascii() and raw.endswith(b'\0')
            if dst:
                assert capacity >= length
                self.cpu.mem_write(dst, raw.decode('ascii').encode('utf-16le'))
            return length

        def narrow(cp, flags, src, length, dst, capacity, fallback, used):
            """在 B71110 的线程缓存内按系统接口约定写入原包名。"""
            raw = self.wide(src).encode('ascii') + b'\0'
            assert length == 0xffffffff and len(raw) <= capacity
            self.cpu.mem_write(dst, raw)
            return len(raw)

        def bstr(src):
            """保留 BSTR 尾空格及原始长度。"""
            text = self.wide(src)
            adr = self.cursor
            self.cursor += 512
            self.write(adr, len(text) * 2)
            self.put(adr + 4, text)
            return adr + 4

        def clear(dst):
            """为本次隔离调用提供零初始化的 VARIANT。"""
            self.cpu.mem_write(dst, bytes(16))

        for i, (slot, n, fn) in enumerate([
                (0xD01434, 1, clear), (0xD0142C, 1, clear), (0xD01414, 1, lambda ref: 0),
                (0xD01440, 1, lambda ptr: 0), (0xD01430, 1, bstr),
                (0xD011D4, 1, lambda p: bytes(self.cpu.mem_read(p, 256)).index(b'\0')),
                (0xD01384, 6, convert), (0xD01388, 8, narrow)]):
            adr = self.stop + 0x100 + i * 16
            self.write(slot, adr)
            self.external(adr, n * 4, n, fn)

        self.write(0x2c, 0x2028000)
        self.write(0x2028000, 0x2050000)
        self.write(0x12C4934, self.manager)
        self.write(self.manager + 0x1A9C, 1, 0x116A6E0, 1)
        self.write(self.manager + 0x1A68, 7)
        self.write(0x12C4940, 0x2024000)
        self.write(0x116A71C, 1)

    def register(self, row):
        """BF02C0 解析原行，BEC410 读 FILE，BE9D03 至 BE9E08 按 ID 登记原 EFFECT。"""
        doc, text, self.tag = 0x2020000, 0x2021000, 0x2022000
        self.cpu.mem_write(text, row + b'\0')
        self.call(0xBEE440, doc)
        self.call(self.read(self.read(doc) + 8), doc, text, 0, 0)
        element = self.read(doc + 0x18)
        self.call(0xBEC170, self.tag)
        self.call(self.read(self.read(self.tag) + 0xc), self.tag, element)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        frame = self.stack - 0x100
        self.write(frame - 0x40, self.manager)
        self.write(frame - 0x18, 0, 7)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x80)
        self.cpu.reg_write(UC_X86_REG_ESI, element)
        self.cpu.reg_write(UC_X86_REG_EDI, self.tag)
        self.cpu.emu_start(0xBE9D03, 0xBE9E08, count=200000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xBE9E08
        key = self.read(frame - 0x28)
        node = self.call(0xBEA420, self.manager + 0x1A88, key)
        assert node and self.read(self.read(node + 0x10)) == self.tag
        return self.wide(key), self.wide(self.read(self.tag + 0x2c))

    def mount(self, name, package, offset, size, total):
        """用原索引中的一项构成 B83190、B83090 的单节点目录，保留实际偏移和长度。"""
        def node(slot, loc, key, pos):
            """按原表记录文件索引及所属包名。"""
            h = 0x1505
            for c in key + '\0':
                h = (h * 33 + ord(c)) & 0xffffffff
            self.write(slot, loc)
            item, ptr = loc + 0x100, loc + 0x200
            self.write(loc + 0x10, item)
            self.put(ptr, key)
            self.write(item + pos, h, ptr)
            return item

        meta = node(0x116A708, 0x2030000, name, 0x24)
        info = node(0x116A700, 0x2031000, package, 4)
        self.write(meta, offset, size)
        self.call(0x403410, meta + 8, self.read(info + 8), len(package))
        self.write(info, 1)
        # 文件系统和播放设备不在私有 CPU 内运行。保留 BEB050 对文件边界的全部检查。
        self.external(0xC5CD13, 0, 2, lambda path, mode: int(self.wide(path) == package))
        self.external(0xC5D9F3, 0, 3, lambda f, n, whence: 0)
        self.external(0xC5D923, 0, 1, lambda f: total)
        self.external(0xC5CC66, 0, 1, lambda f: 0)

        def sample(index, file, mode, start, length):
            """只接受原装载模式和与实包条目一致的包名、偏移和长度。"""
            assert (index, mode) == (0xffffffff, 0x80000)
            raw = bytes(self.cpu.mem_read(file, 256)).split(b'\0')[0]
            assert raw == package.encode('ascii') and (start, length) == (offset, size)
            return 1

        self.external(0xCA2F3C, 20, 5, sample)
        self.external(0xBE8A90, 20, 5, lambda *args: 0)

    def trigger(self, start, end, table, *, indirect=False):
        """从实际调用点执行到 +118 返回，按顺序截取被调用的入口与所用字符串。"""
        actor, aux = 0x2040000, 0x2048000
        self.write(actor, table)
        assert self.read(table + 0x118) == 0x4A5F60
        self.write(actor + 0x168, 1)
        self.write(aux + 4, actor)
        # 408890 从对象读取身份，测试对象只替代受保护整数的取值。
        self.external(0x402180, 0, 0, lambda: 1)
        path = []
        trace = dict(path=path)

        def observe(cpu, addr, size, data):
            """名称在 +118 处观测，归档虚拟路径在原规范化后观测。"""
            path.append(f'{addr:06X}')
            if addr == 0x4A5F60:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                assert [self.read(sp + i) for i in (8, 12, 16)] == [0xffffffff, 0, 0]
            if addr in (0x4A5F60, 0xB83190):
                field = 'key' if addr == 0x4A5F60 else 'file'
                trace[field] = self.wide(self.read(cpu.reg_read(UC_X86_REG_ESP) + 4))
        for addr in (0x4A5F60, 0xBEA100, 0xBEA420, 0xBEA000, 0xBEBE50, 0xBEAD70, 0xBEB050,
                     0xB82A20, 0xB82210, 0xB83190, 0xB83090, 0xCA2F3C, 0xBE81B0, 0xBE8A90):
            self.cpu.hook_add(UC_HOOK_CODE, observe, begin=addr, end=addr)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, actor)
        self.cpu.reg_write(UC_X86_REG_ESI, aux if indirect else actor)
        self.cpu.emu_start(start, end, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        trace['result'] = self.read(self.manager + 0x1A4C)
        return trace
