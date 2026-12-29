"""执行 7050AF、67E940 等原版片段，隔离窗口、贴图和虚表资源，不创建原进程。"""
import json
import struct
from gunner_common_evidence import (
    OriginalGameWindows, ROOT, load_pe, sha, UC_HOOK_CODE,
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EIP,
    UC_X86_REG_ESI, UC_X86_REG_ESP,
)

REPORT = ROOT / 'docs/pvf-script/evidence/at_spitfire_hud.json'


def rig():
    """保留 EXE 的 x87 计算、条件分支和压栈顺序。对象指针用隔离映像中的临时地址。"""
    m = OriginalGameWindows()
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b01c3'))
    m.write(m.manager, m.manager + 0x10000)
    return m


def ints(cpu, num):
    """由真实调用栈读取调用方传递的有符号参数。"""
    sp = cpu.reg_read(UC_X86_REG_ESP)
    return list(struct.unpack('<' + 'i' * num, cpu.mem_read(sp + 4, num * 4)))


def c4():
    """直接截取 +6AC 的八个参数，附加对象时钟、剩余量和期限分别给不同值。"""
    m = rig()
    p = m.manager
    fx = p + 0x5000
    m.write(p + 0x3A9C, fx)
    m.write(fx, p + 0x10000)
    m.write(fx + 8, 654)
    m.write(fx + 0x3C, 4521)
    m.write(p + 0x10068, p + 0x12000)
    m.write(p + 0x10058, p + 0x12010)
    m.write(p + 0x106AC, p + 0x12020)
    m.cpu.mem_write(p + 0x12000, bytes.fromhex('b801000000c3'))
    m.cpu.mem_write(p + 0x12010, bytes.fromhex('8bc1c3'))
    m.cpu.mem_write(p + 0x12020, bytes.fromhex('c22000'))
    calls = []

    def draw(cpu, address, size, data):
        """+6AC 尚未消费前记录一次绘制。"""
        calls.append(ints(cpu, 8))

    m.cpu.hook_add(UC_HOOK_CODE, draw, begin=p + 0x12020, end=p + 0x12020)
    for slot, stock in ((0, 5), (1, 2), (3, 0)):
        m.write(p + 0x3AA0, stock)
        for reg, val in [(UC_X86_REG_ESI, p), (UC_X86_REG_EBX, slot), (UC_X86_REG_EBP, m.stack + 0x100),
                         (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(0x7050AF, 0x7051AD, count=1000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x7051AD
    return calls


def scope():
    """模拟投影接口和当前动画时钟，保留遮罩比例、位置、余量、时限、淡出及两处分支。"""
    m = rig()
    p = m.manager
    m.write(0x10DD36C, 400, 1, 1, 2)
    for idx, off in enumerate((0x98, 0x9C, 0xA0)):
        m.write(p + 0x10000 + off, p + 0x12000 + idx * 16)
        m.cpu.mem_write(p + 0x12000 + idx * 16, b'\x8b\x41' + bytes([0x20 + idx * 4]) + b'\xc3')
    for address, code in [(0x4A8550, 'c21000'), (0x54A6C0, 'c3'), (0x51BE10, '8b442404c20800'),
                          (0x51BE50, '8b442404c21000'), (0x67E5E0, 'c21400'), (0x67E730, 'c21400')]:
        m.cpu.mem_write(address, bytes.fromhex(code))

    def record(cpu, address, size, data):
        """记录公共缩放接口及两个专用绘制器收到的实参。"""
        if address == 0x54A6C0:
            x, y, image, w, h, _, argb, *_ = ints(cpu, 10)
            scales = struct.unpack('<ff', struct.pack('<ii', w, h))
            row['mask'].append([x, y, image, *[round(s, 3) for s in scales], (argb >> 24) & 255])
        else:
            row['gauge' if address == 0x67E5E0 else 'bullet'] = ints(cpu, 5)

    for address in (0x54A6C0, 0x67E5E0, 0x67E730):
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
    cases = []
    for remote, state, age, x, y, count, deadline in [
        (1, 3, 400, 320, 150, 0, 0), (0, 2, 0, 0, 150, 0, 0),
        (0, 2, 240, 160, 180, 0, 0), (0, 2, 360, 320, 150, 0, 0),
        (0, 3, 400, 320, 150, 0, 0), (0, 4, 550, 500, 365, 1, 850),
        (0, 5, 920, 510, 180, 5, 0),
    ]:
        row = dict(remote=remote, state=state, age=age, x=x, y=y, count=count, deadline=deadline, mask=[])
        m.write(p + 0x20, x, y, 0)
        m.write(p + 0x50, age)
        m.write(p + 0x7F4, state)
        m.write(p + 0x87C, count, 0, 5, 0, 600)
        m.write(p + 0x8A8, 0, remote)
        m.write(p + 0x8B8, deadline, 213)
        m.call(0x67E940, p, 1, x, y, 0)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        cases.append(row)
    return cases


def widgets():
    """执行 67E5E0、67E730，记录镜像参数、裁剪端点及每个子弹 IMG 的真实帧号。"""
    m = rig()
    p = m.manager
    m.write(0x10DD360, 1, 2, 3)
    m.write(0x116A524, p + 0x1000)
    for address, code in [(0xBAC6E0, '8b442404c20400'), (0xBCBD10, 'c22800'),
                          (0xBCBBE0, 'c22400'), (0x4012D0, 'c3')]:
        m.cpu.mem_write(address, bytes.fromhex(code))
    # ETC 动画走单独的 67E7CE…67E927。这里只记录绘制前的帧数组。
    m.cpu.mem_write(0x67E7C3, b'\xe9' + struct.pack('<i', 0x67E92C - 0x67E7C8))

    def draw(cpu, address, size, data):
        """BCBD10 的第 8 参为水平锚点，第 10 参为镜像位。"""
        if address == 0xBCBD10:
            x, y, frame, _, _, _, rgba, anchor, _, flip = ints(cpu, 10)
            row['frames'].append([x, y, frame, (rgba >> 24) & 255,
                                  int(struct.unpack('<f', struct.pack('<i', anchor))[0]), flip])
        elif stage == 'bullet':
            row['bullets'].append(ints(cpu, 3))
        else:
            row['tiles'].append(ints(cpu, 3)[0])

    for address in (0xBCBD10, 0xBCBBE0):
        m.cpu.hook_add(UC_HOOK_CODE, draw, begin=address, end=address)
    cases = []
    for elapsed, count in ((0, 0), (300, 1), (600, 5)):
        row = dict(frames=[], bullets=[], tiles=[])
        stage = 'gauge'
        m.call(0x67E5E0, p, 166, 415, elapsed, 600, 213)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        row['width'] = m.read(p + 0x102C) % 65536 - 171
        stage = 'bullet'
        m.call(0x67E730, p, 560, 200, count, 5, 213)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        cases.append(row)
    return cases


def collect():
    """固定同一 PE32 的地址区间和结果，以便比较不同机器的复核结果。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    calls = [(0x7050AF, 0x7051AD), (0x67E5E0, 0x67E729), (0x67E730, 0x67E935),
             (0x67E940, 0x67EDB6), (0x67F280, 0x67F42F), (0x712DF9, 0x712F60),
             (0x708BBB, 0x708C19), (0x725192, 0x725490), (0x718770, 0x718851)]
    return dict(exe_sha256=sha(raw), c4=c4(), scope=scope(), widgets=widgets(),
                ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a, b in calls})


if __name__ == '__main__':
    result = collect()
    REPORT.write_text(json.dumps(result, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(result['c4'], result['scope'])
