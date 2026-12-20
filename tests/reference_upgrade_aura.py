"""仅在隔离映像中运行原版的强化行选择、光晕层顺序、位置和颜色计算。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP,
                              UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_characters import Reference
from reference_physics_exe import OriginalPhysics


class WeaponReference(Reference):
    """把原版 AD5DA0 的绘制参数交给独立的 IMG 栅格器。"""

    def __init__(self):
        """从原脚本填充两张原生表，替代容器分配、时钟和图形设备接口。"""
        super().__init__()
        self.machine = m = OriginalPhysics()
        source = self.pvf.read('etc/etcparameter.etc').decode('cp949')
        address = m.owner
        for tag, table, stride in [('upgrade effect', 0x108dfa8, 20), ('season2 upgrade effect', 0x108dfb8, 36)]:
            section = source.split('[' + tag + ']')[1].split('[/')[0].split('`[aura]`')
            header = list(map(int, section[0].split()))
            if stride == 36:
                self.vector(0x108dfc8, m.owner_table, header[0] * 4)
                for i, value in enumerate(header[1:-1]):
                    m.write_i(m.owner_table + 4*i, value)
            base = table - 0x108dfa8
            start = m.table + base*256
            self.vector(table, start, (len(section) - 1)*stride)
            for i, line in enumerate(section[1:]):
                count, half, *values = map(int, line.split())
                row = start + i*stride
                m.write_i(row, half)
                self.vector(row + 4, address, count*20)
                for j in range(count):
                    r,g,b,a,d,front,high,low = values[j*8:j*8+8]
                    m.cpu.mem_write(address, struct.pack('<4B4i',r,g,b,a,d,int(bool(front)),high,low))
                    address += 20
        m.write_i(0x114f90c, 2)
        m.cpu.mem_write(0xbc3b90, b'\xa1' + struct.pack('<I', m.obj+0x20) + b'\xc3')
        for pc, size in [(0xad9fa0,4),(0xada060,4),(0xada1b0,40),(0xad5c70,20),(0xad5da0,48)]:
            m.cpu.mem_write(pc, b'\xc2' + struct.pack('<H', size))
            m.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=pc, end=pc)

    def vector(self, base, start, length):
        """原容器的 begin、end、capacity。"""
        self.machine.cpu.mem_write(base+4, struct.pack('<3I',start,start+length,start+length))

    def capture(self, cpu, pc, size, data):
        """保留 45E580 向动画传递的全部参数，记录 AD9230 的提交顺序。"""
        m = self.machine
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if pc == 0xad9fa0:
            m.write_i(m.obj, m.vector if m.read_i(args) else 0)
            self.vector(m.vector+4, m.vector+256, 0)
        elif pc == 0xada060:
            m.write_i(m.vector+20, m.read_i(args))
        elif pc == 0xada1b0:
            end = m.read_i(m.vector+12)
            cpu.mem_write(end, bytes(cpu.mem_read(args, 40)))
            m.write_i(m.vector+12, end+40)
        elif pc == 0xad5c70:
            self.draws.append(None)
        else:
            _,x,y,_,_,mode,mono,rgba,tint = struct.unpack('<9I',cpu.mem_read(args,36))
            assert mode == 2 and mono and rgba >> 24 == tint >> 24
            self.draws.append((x-320,y-240,rgba.to_bytes(4,'little')))

    def sample(self, level, amp, elapsed):
        """注入等级、增幅位和当前 ANI 时间，原函数计算所有单色层。"""
        m = self.machine
        cpu = m.cpu
        self.draws = []
        bp = m.obj+4096
        cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        cpu.reg_write(UC_X86_REG_ESP, bp-256)
        cpu.mem_write(bp-256,struct.pack('<4I',m.stop,m.obj,level,amp))
        cpu.emu_start(0x45e580,m.stop,count=2000)
        assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
        cpu.reg_write(UC_X86_REG_EBX, m.obj)
        cpu.reg_write(UC_X86_REG_EBP, bp)
        cpu.mem_write(bp+8,struct.pack('<4I',0,320,240,0))
        m.write_i(m.obj+0x20, elapsed)
        cpu.emu_start(0xad93db,0xad979c,count=5000)
        assert cpu.reg_read(UC_X86_REG_EIP) == 0xad979c

    def sprite(self, path, index, position=(0,0), effect=0, alpha=255, *args, **kwargs):
        """武器各层按原提交顺序绘制，本体及其余装备仍走公共参考实现。"""
        if '/weapon/' not in path.lower():
            return super().sprite(path,index,position,effect,alpha,*args,**kwargs)
        for draw in self.draws:
            if draw is None:
                super().sprite(path,index,position,effect,alpha,*args,**kwargs)
            else:
                dx,dy,rgba = draw
                super().sprite(path,index,(position[0]+dx,position[1]+dy),2,rgba[3],mono=rgba[:3])
