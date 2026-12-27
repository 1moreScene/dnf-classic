"""在隔离 CPU 中执行同版本的 PTL 运动和生成指令，不启动客户端。"""
import struct
from reference_game_windows_exe import OriginalGameWindows


class OriginalParticle(OriginalGameWindows):
    """替换计时器与整数存储访问，保留运动函数和全部 x87 转换。"""

    def motion(self, block, age):
        """用 103 字节的运动声明调用 93D260，读回世界坐标和透明度百分比。"""
        obj = self.manager
        self.cpu.mem_write(obj, bytes(0xb4))
        self.write(obj, 0xd22d94)
        self.cpu.mem_write(obj + 4, bytes(block))
        self.cpu.mem_write(obj + 0xa0, bytes(block[:12]))
        self.cpu.mem_write(0xbc3b90, b'\xb8' + struct.pack('<I', age) + b'\xc3')
        self.cpu.mem_write(0x402180, b'\xb8' + bytes(block[0x59:0x5d]) + b'\xc3')
        self.cpu.ctl_flush_tb()
        self.call(0x93d260, obj)
        return struct.unpack('<iiif', self.cpu.mem_read(obj + 0xa0, 16))

    def batches(self, quality, times, scores=None):
        """执行 93DCE0 到分配实例前的数量计算，保留原版小数余额和完成位。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
        obj = self.manager
        self.cpu.mem_write(obj, bytes(0x130))
        self.write(obj, 0xd1bd24)
        self.write(0x114f90c, quality)
        self.write(obj + 0xc4, 50, 75, 100)
        self.write(obj + 0x110, 0x3f800000, 0x3f800000)
        self.write(obj + 0x94, 501)
        self.cpu.mem_write(obj + 0x88, struct.pack('<f', 20))
        self.cpu.mem_write(0xbc3bf0, b'\xc2\x08\x00')
        self.cpu.mem_write(0x402180, b'\x31\xc0\xc3')
        if scores is not None:
            from unicorn.x86_const import UC_X86_REG_ESI
            self.write(obj+0x94, 0)
            self.write(obj+0x79, 3000)
            self.write(0xd015f8, 0x2008000)
            self.cpu.mem_write(0x2008000, b"\xb8" + struct.pack("<I",77) + b"\xc3")
            self.write(0x108c6e8, 0x2020000)
            self.write(0x2020000, 0x2021000)
            self.write(0x202108c, 0x2022000)
            self.cpu.mem_write(0x2022000,b"\x31\xc0\xc3")
            self.cpu.reg_write(UC_X86_REG_ESI,obj)
            self.cpu.reg_write(UC_X86_REG_ESP,self.stack)
            self.cpu.emu_start(0x93b301,0x93b32c,count=200)
        result = []
        for i,at in enumerate(times):
            if scores is not None:
                self.write(0x108c754,scores[i])
                if self.call(0xb2faa0,obj+0x168,at) & 255:
                    self.call(0x93b3a0,obj)
            self.cpu.mem_write(0xbc3b90, b'\xb8' + struct.pack('<I', at) + b'\xc3')
            self.cpu.ctl_flush_tb()
            self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
            self.cpu.reg_write(UC_X86_REG_ECX, obj)
            self.cpu.emu_start(0x93dce0, 0x93debe, count=2000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x93debe
            n = self.cpu.reg_read(UC_X86_REG_EAX)
            result.append((n, bool(self.read(obj+0x118) & 255)))
            if n:
                self.cpu.emu_start(0x93debe, 0x93defc, count=50)
        return result

    def ages(self, count, delta):
        """直接执行补发年龄分支，不以旧的等间隔时刻代替。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESP
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.mem_write(self.stack-0x1c, struct.pack('<3f',count,0,delta))
        ages = []
        for i in range(count):
            self.write(self.stack-0x10,i)
            self.cpu.emu_start(0x93df4b,0x93df59,count=100)
            ages.append(self.cpu.reg_read(UC_X86_REG_EAX))
        return ages

    def grades(self, rows):
        """运行 44B480 与 BB7E30，只跳过无关的十样本统计列表和帧通知。"""
        stub, timer = 0x2008000, 0x2009000
        self.write(0xd015f8, stub)
        self.write(0xd0128c, stub)
        self.cpu.mem_write(stub, b'\xa1' + struct.pack('<I',timer) + b'\xc3')
        self.cpu.mem_write(0x44b5e4, b'\xa1\x48\xc7\x08\x01\xe9'+struct.pack('<i',0x44b6bc-0x44b5ee))
        self.cpu.mem_write(0xb771c0,b'\xc2\x08\x00')
        previous = None
        for now, option, *_ in rows:
            self.write(timer,now)
            if option != previous:
                self.write(self.manager+12,int(option==3))
                self.write(0x114f90c,option)
                previous = option
            self.call(0x44b480,0)
            self.call(0xbb7e30,self.manager)
            yield self.read(0x108c754), self.read(0x114f90c)

    def samples(self, rows):
        """执行 93B340 刷新间隔、93D680 整批运动和 93BF40 对象抽取。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_ESP, UC_X86_REG_EDX
        import math
        cpu = self.cpu
        obj, block, emitter = self.manager, 0x2020000, 0x2030000
        timer, stub = 0x2009000, 0x2008000
        self.write(timer,0xfffffff0)
        self.write(0xd015f8,stub)
        cpu.mem_write(stub,b'\x83\x05'+struct.pack('<I',timer)+b'\x03\xa1'+struct.pack('<I',timer)+b'\xc3')
        self.write(obj,0xd22d94)
        self.write(emitter,0xd1bd24)
        self.write(0x1291afc,0x2040000,0x2041000)
        for i,fn in enumerate([math.sin,math.cos]):
            cpu.mem_write(0x2040000+i*4096,struct.pack('<360f',*(fn(math.radians(k)) for k in range(360))))
        self.write(0x114f914,0x2042000)
        total = 0
        for i,x in enumerate(struct.unpack('<181f',cpu.mem_read(0x2040000,724))):
            total += int(x*1000)
            self.write(0x2042000+4*i,total)
        for circle,*_ in rows:
            cpu.reg_write(UC_X86_REG_ESI,emitter)
            cpu.reg_write(UC_X86_REG_ESP,self.stack)
            cpu.emu_start(0x93b351,0x93b37c,count=200)
            cpu.mem_write(block,struct.pack("<3i3H12iiH4iBiH2i",20,200,400,1,2,3,
                340,60,100,180,100,40,0,0,310,550,600,370,500,1,25,37,15,-27,0,3000,0,90,10))
            self.write(block+0x78,11,50,21,0,0,0,int(circle),100,37,30)
            batch = []
            for _ in range(3):
                self.call(0x93d680,0,obj,block,block+0x68)
                batch.append(bytes(cpu.mem_read(obj+4,103)))
            chosen = []
            for _ in batch:
                cpu.reg_write(UC_X86_REG_ESP,self.stack)
                cpu.reg_write(UC_X86_REG_ESI,3)
                cpu.reg_write(UC_X86_REG_EDI,emitter)
                cpu.emu_start(0x93bf40,0x93bf4d,count=100)
                chosen.append(cpu.reg_read(UC_X86_REG_EDX))
            yield self.read(timer),self.read(0x10285e8),batch,chosen

    def burst(self, grade, score, low, count, x, local, *, medium=80, life=1000):
        """映射无卷动地图，直接执行 93B3A0 与 93DCE0 的单批数量分支。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
        cpu,obj = self.cpu,self.manager
        self.write(0x108c6e8,0x2020000)
        self.write(0x2020000,0x2021000)
        self.write(0x202108c,0x2022000)
        cpu.mem_write(0x2022000,b'\xb8\x00\x30\x02\x02\xc3')
        self.write(0x2023090,0x2024000)
        self.write(0x10dc134,0x2025000)
        self.write(0x108c754,score)
        self.write(0x114f90c,grade)
        self.write(obj,0xd1bd24)
        self.write(obj+0x128,0x2025000 if local else 0)
        self.write(obj+0x20,x)
        self.write(obj+0x79,life)
        self.write(obj+0x88,0xbf800000)
        self.write(obj+0xc4,low,medium,100,1)
        self.write(obj+0x110,0x3f800000,0x3f800000,0)
        cpu.mem_write(0xbc3bf0,b'\xc2\x08\x00')
        cpu.mem_write(0xbc3b90,b'\x31\xc0\xc3')
        # 同一整数访问器也读取全局一秒计时器的状态，按接收者分别提供原值。
        self.write(obj+0x8c,count)
        self.write(0x114f8d8+0x10,0)
        cpu.mem_write(0x402180,b'\x8b\x01\xc3')
        cpu.ctl_flush_tb()
        self.call(0x93b3a0,obj)
        if not self.read(obj+0x114):
            return 0
        cpu.reg_write(UC_X86_REG_ECX,obj)
        cpu.reg_write(UC_X86_REG_ESP,self.stack)
        # 93DD81 的档位为零时直接清空返回列表，不经过 93DEBE 的非零批次数量路径。
        hook = cpu.hook_add(UC_HOOK_CODE, lambda uc, *_: uc.emu_stop(), begin=0x93dd8a, end=0x93dd8a)
        try:
            cpu.emu_start(0x93dce0,0x93debe,count=2000)
        finally:
            cpu.hook_del(hook)
        if cpu.reg_read(UC_X86_REG_EIP) == 0x93dd8a:
            assert not self.read(obj + 0x118) & 255
            return 0
        assert cpu.reg_read(UC_X86_REG_EIP)==0x93debe
        return cpu.reg_read(UC_X86_REG_EAX)

    def empty_animation(self):
        """模拟缓存复制后的零帧对象，保留 checkCurrentFrame 的检测、告警和结束位写回。"""
        obj = self.manager
        self.write(obj+0x104,0x3f800000)
        self.write(0x107f5ac,0x2008000)
        self.cpu.mem_write(0x2008000,b'\xc3')
        self.cpu.mem_write(0xad9070,b'\xc2\x04\x00')
        self.cpu.mem_write(0xada6a0,b'\xc3')
        self.call(0xada970,obj)
        return self.read(obj+0x168)

