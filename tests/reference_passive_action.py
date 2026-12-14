"""在固定版本的私有 x86 映像中执行被动对象的工厂、动作请求和状态接收。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


class PassiveActionMachine(OriginalGameWindows):
    """保留原虚表、状态计算、边界检查和指针写入，隔离外部资源与网络。"""

    def __init__(self):
        """建立互不重叠的普通动作、末动作、额外动作表和数据区。"""
        super().__init__()
        self.obj = self.manager
        self.action = self.obj + 0x2000
        self.last = self.action + 0x400
        self.custom = self.last + 0x400
        self.slots = self.obj + 0x4000
        self.log = []
        self.packet = []
        self.write(self.obj, 0xd4cb04)
        self.write(self.obj + 0xb4, 0x21)
        self.write(self.obj + 0x11c, self.action, self.action, self.last)
        self.write(self.obj + 0x480, 1, -1)
        for i, action in enumerate((self.action, self.last, self.custom)):
            self.write(action, 0xd23fc4)
            self.write(action + 0x20, self.obj + 0x8000 + i*0x400)
            self.write(action + 0x7c, self.obj)
        # 直接执行 4AC22D 的默认状态基数初始化，后续读取走原 +36C。
        value = self.obj + 0x5000
        self.write(0x1298bc8, value, 0)
        self.write(value+0x44, value+0x100, value+0x200)
        self.write(self.obj+0x7f8, self.obj+0x7f8, 0)
        self.cpu.reg_write(UC_X86_REG_ESI, self.obj)
        self.run(0x4ac22d, 0x4ac26e)
        # 只记录日志参数，资源绑定、动画重置、进入退出回调及 ATK 消费在此隔离。
        self.write(0x107f5ac, self.stop+0x10)
        self.stub(self.stop+0x10, 0, 3)
        self.stub(0xae3870, 0, receiver=True)
        for address, count in [(0xae4d40, 0), (0xae3270, 1), (0xae6c30, 1), (0xae6c70, 1)]:
            self.stub(address, count)
        self.skip(0x4f9980, 0x4f99c1)
        # 使用实际的状态发送函数，替换网络接口的基本写入和提交方法。
        network = self.obj + 0x6000
        self.write(0x108c6e8, network)
        self.write(0x114f928, network)
        self.write(network, network+0x100)
        for offset, count in [(8, 2), (0x20, 1), (0x24, 1), (0x44, 4), (0xa0, 0)]:
            address = self.stop + 0x100 + offset
            self.write(network + 0x100 + offset, address)
            self.stub(address, count, count, result=1)
        for offset, identity in [(0x40, 0xf001), (0x44, 7)]:
            self.stub(self.read(0xd4cb04+offset), 0, result=identity)

    def run(self, start, end):
        """只允许执行到已核对的区间终点，超出指令预算即失败。"""
        self.cpu.emu_start(start, end, count=5000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def skip(self, address, target):
        """在不影响被测指针与状态的边界直接转到下一段。"""
        def jump(cpu, pc, size, data):
            """跳过该段的外部依赖。"""
            cpu.reg_write(UC_X86_REG_EIP, target)
        self.cpu.hook_add(UC_HOOK_CODE, jump, begin=address, end=address)

    def stub(self, address, count, record=0, *, receiver=False, result=0):
        """按原调用约定记录实参并模拟外部调用返回。"""
        def invoke(cpu, pc, size, data):
            """不执行网络或资源回调，保存其入口位置、接收者和栈参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            this = cpu.reg_read(UC_X86_REG_ECX)
            args = [self.read(sp+4+4*i) for i in range(record)]
            self.log.append((pc, this, args))
            if pc in (self.stop+0x108, self.stop+0x120, self.stop+0x124):
                self.packet.extend(args)
            value = result[args[0]] if isinstance(result, dict) else result
            cpu.reg_write(UC_X86_REG_EAX, this if receiver else value)
            cpu.reg_write(UC_X86_REG_ESP, sp+4+count*4)
            cpu.reg_write(UC_X86_REG_EIP, self.read(sp))
        self.cpu.hook_add(UC_HOOK_CODE, invoke, begin=address, end=address)

    def factory(self, index):
        """在分配处暂停，返回分配器调用的返回地址，区分通用对象与专用类。"""
        self.stub(0x439ea0, 1, result=1)
        self.write(self.stack, self.stop, index, 0)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.run(0x610710, 0x401e80)
        return self.read(self.cpu.reg_read(UC_X86_REG_ESP))

    def waterdrop(self, height, *, hit=False, controlling=True):
        """按原 ACT 词条装配两条触发器，从原帧或命中入口一直执行到两个通知的字段写入。"""
        self.write(0x10dc134, int(controlling))
        self.write(self.obj+0x158, 1)
        # 保留 +A0 到 +94(2) 的坐标访问，仅为外部位置对象提供测试高度。
        self.stub(self.read(0xd4cb04+0x94), 1, 1, result=height)
        triggers, behaviors = self.obj+0x11000, self.obj+0x12000
        self.write(self.action+0x90, triggers, triggers+2*0x1c)
        self.write(self.action+0xa0, behaviors, behaviors+2*0x1c)
        cursor = self.obj+0x13000

        def block(base, records):
            """AE4FA0、AEB670 每组步长 1C，组内指令步长 34，整数向量从 +28 开始。"""
            nonlocal cursor
            self.write(base+4, cursor, cursor+len(records)*0x34)
            self.write(base+0x18, 1)
            for code, *values in records:
                self.write(cursor, code)
                params = cursor+0x2000
                self.write(cursor+0x28, params, params+4*len(values))
                self.write(params, *values)
                cursor += 0x34

        # WHICH ME、CHECKUP、ZPOS <= 0、/CHECKUP、DO BEHAVIOR CHECKUP OBJECT 0。
        block(triggers, [(0x19, 0), (0x1a,), (5, 4, 0), (0x1a,), (0, 6, 0, 0)])
        # WHICH ME、ON ATTACKSUCCESS、DO BEHAVIOR ME 1。
        block(triggers+0x1c, [(0x19, 0), (9,), (0, 0, 0, 1)])
        for i in range(2):
            block(behaviors+i*0x1c, [(0x12, 10, 0, 0, 11)])
        if hit:
            self.call(0xae5820, self.action, self.obj, 0, 0)
        else:
            self.call(0xae4fa0, self.action, 0)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.packet

    def request(self, number, at_end=False, controlling=True, *, flags=0x20, auto_end=True):
        """从行为实参读取开始，执行状态请求、控制权检查和 SET_STATE 基本字段写入。"""
        frame, command = self.stack, self.obj+0x7000
        self.write(0x10dc134, int(controlling))
        self.write(frame-0x20, self.obj)
        self.write(frame-0x24, self.action)
        self.write(frame-0x44, 0)
        params = ([2] if number is None else [10, 0, number]) + [12 if at_end else 11]
        self.write(command+0x28, command+0x100, command+0x100+4*len(params))
        self.write(command+0x100, *params)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame-0x500)
        self.cpu.reg_write(UC_X86_REG_EBX, 0)
        self.cpu.reg_write(UC_X86_REG_EDI, 0)
        self.cpu.reg_write(UC_X86_REG_ESI, command)
        self.run(0xaed59e, 0xaedb07)
        if at_end:
            assert not self.packet
            self.write(self.action+0xad, int(auto_end))
            self.write(self.read(self.action+0x20)+0x168, flags)
            self.cpu.reg_write(UC_X86_REG_ESI, self.action)
            self.cpu.reg_write(UC_X86_REG_EBX, 0)
            self.run(0xae78f7, 0xae7a6f)
        return self.packet

    def receive(self, state, slots):
        """执行 +238 的完整动作分支，读取当前动作、主体动画、状态及诊断。"""
        self.log.clear()
        self.write(self.obj+0x130, self.slots, self.slots+len(slots)*4)
        self.write(self.slots, *slots)
        self.call(self.read(0xd4cb04+0x238), self.obj, state, 0, 0, 0)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        animation = self.call(self.read(0xd4cb04+0x100), self.obj)
        diagnostics = [args[2] for pc, _, args in self.log if pc == self.stop+0x10]
        return self.read(self.obj+0x11c), animation, self.read(self.obj+0x7f4), diagnostics

    def remove(self, position, facing):
        """从 +168 自身移除分支跟到独立对象构造、摆放及 +20 回收门。"""
        actor = self.obj+0xb000
        clip = actor+0x1800
        fresh = actor+0x1000
        self.write(fresh, 0xd23fc4)
        self.write(fresh+0x20, clip)
        self.write(self.obj+0x804, ord('x'))
        self.write(self.obj+0x814, 1, 7)
        # 分配器、资源读取和场景挂接与此处验证的对象构造分开。
        self.stub(0x401e80, 0, 1, result={0x2f0: fresh, 0x87c: actor, 0x13c: actor+0x2000})
        self.stub(0x4b0d20, 3, 3, receiver=True)
        for address, count in [(0x43ec10, 0), (0xbc3bf0, 2), (0x4a91e0, 1), (0x4a77d0, 1),
                               (0x51f090, 7), (0x4a5d00, 3), (0x4a5d70, 1)]:
            self.stub(address, count, count)
        for offset, value in zip((0x98, 0x9c, 0xa0, 0xcc), (*position, facing)):
            self.stub(self.read(0xd4cb04+offset), 0, result=value)
        self.write(self.stack, self.stop, self.obj)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.run(self.read(0xd4cb04+0x168), 0x4adb66)
        assert self.read(actor) == 0xd23c2c and self.read(actor+0x11c) == fresh
        args = {pc: values for pc, _, values in self.log}
        assert args[0x4b0d20] == [self.obj+0x21c, self.obj+0x804, 0]
        assert args[0x51f090][3] == actor
        assert args[0x4a5d00] == list(position) and args[0x4a5d70] == [facing]
        assert self.read(actor+0x158) & 0xff00 == 0x100
        self.cpu.mem_write(actor+0x158, b'\1')
        self.stub(0x4a8980, 0)
        active = []
        for flags in (0, 0x20):
            self.write(clip+0x168, flags)
            self.call(self.read(0xd23c2c+0x20), actor)
            active.append(self.read(actor+0x158) & 255)
        return active
