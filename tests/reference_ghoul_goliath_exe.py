"""执行 CNGhoul/CNIncompleteGoliath 的派生策略和条件回调，公共 50B180 另有原指令回归。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


def ai_modes():
    """只替换公共基类更新及外部状态提交，保留原派生跳转、随机门和目标检查。"""
    m = OriginalGameWindows()
    table, obj, control, random = (m.manager + n for n in (0, 0x1000, 0x6000, 0x7000))
    m.write(obj, table)
    m.cpu.mem_write(0x50B180, b'\xc3')
    m.cpu.mem_write(0x4A8E70, b'\xa1' + control.to_bytes(4, 'little') + b'\xc3')
    m.cpu.mem_write(0x92B830, b'\xa1' + random.to_bytes(4, 'little') + b'\xc3')
    m.write(table + 0x618, m.stop + 0x100)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('8b4424048981dc220000c20400'))
    m.write(table + 0x6DC, m.stop + 0x200)
    m.cpu.mem_write(m.stop + 0x200, b'\xc3')
    calls = []

    def record(cpu, address, size, user):
        """初始选择以独立标记记录，不在本回归替代普通/领主的原公共初始化证明。"""
        if address == m.stop + 0x200:
            calls.append('initialize')
        elif address == 0x92B830:
            calls.append('random')

    m.cpu.hook_add(UC_HOOK_CODE, record)
    rows = []
    for entry, name in ((0x7E5440, 'CNGhoul'), (0x7DD600, 'CNIncompleteGoliath')):
        for mode in (0, 1, 4, 5, 13, 14, 15, 27):
            for target in (False, True):
                for controls in (False, True):
                    for roll in (0, 9, 10, 99):
                        calls.clear()
                        m.write(obj + 0x22DC, mode)
                        m.write(obj + 0x2430, 0x1234 if target else 0)
                        m.write(obj + 0x3008, 1)
                        m.write(obj + 0x2268, 0)
                        m.write(control, int(controls))
                        m.write(random, roll)
                        m.call(entry, obj)
                        rows.append(dict(class_name=name, mode=mode, target=target, controls=controls,
                                         roll=roll, after=m.read(obj + 0x22DC), calls=list(calls)))
    return rows


def goliath_condition():
    """执行真实 7DC0A0 的全参数区清零；传入的是条件差值，绝非攻击动作编号。"""
    m = OriginalGameWindows()
    obj = m.manager + 0x1000
    rows = []
    for allies in (-2, 0, 1, 2):
        for hp in (-2, 0, 2):
            m.cpu.mem_write(obj + 0x2572, b'\x7f' * (0x25B8 - 0x2572))
            m.call(0x7DC0A0, obj, allies, hp)
            rows.append(dict(allies=allies, hp=hp,
                             bytes=bytes(m.cpu.mem_read(obj + 0x2572, 0x25B8 - 0x2572)).hex()))
    return rows


def goliath_feedback():
    """公共状态提交返回后读取 +118 的原宽字面量，核对同状态重入也能播放。"""
    m = OriginalGameWindows()
    table, obj = m.manager, m.manager + 0x1000
    m.write(obj, table)
    m.write(table + 0x23C, m.stop + 0x100)
    m.write(table + 0x118, m.stop + 0x200)
    m.cpu.mem_write(m.stop + 0x100, b'\x33\xc0\xc3')
    m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('c21000'))
    m.cpu.mem_write(0x50EF20, bytes.fromhex('c21000'))
    m.cpu.mem_write(0x402180, b'\x33\xc0\xc3')
    sounds = []

    def record(cpu, address, size, user):
        """保存实际声音文本，不依据动画名称选择替代音效。"""
        pointer = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        sounds.append(bytes(cpu.mem_read(pointer, 160)).decode('utf-16le').split('\0')[0])

    m.cpu.hook_add(UC_HOOK_CODE, record, begin=m.stop + 0x200, end=m.stop + 0x200)
    rows = []
    for state in (0, 1, 2, 4, 5, 8):
        sounds.clear()
        m.call(0x7DC400, obj, state, 0, 0, 0)
        rows.append(dict(state=state, sounds=list(sounds)))
    return rows


if __name__ == '__main__':
    import json
    print(json.dumps(dict(ai=ai_modes(), condition=goliath_condition(), feedback=goliath_feedback()),
                     ensure_ascii=False, indent=2))
