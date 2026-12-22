"""隔离验证 483C40 → 4C73F0 的物品资格、遮罩帧和图层顺序。"""
from collections import Counter
import hashlib
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_equipment_wear_exe import OriginalWear
from reference_npk import parse_img, decode_pixels, resolve
from npk_img_probe import ROOT, filename_key, read_index


class OriginalItemIcon(OriginalWear):
    """从原物品虚表执行绘制，截取实际绘制调用，保留角色判断和分支。"""

    def __init__(self):
        """只隔离渲染、时钟及脚本注册表查询，提供可识别的图像指针。"""
        super().__init__()
        self.write_i(0x108E3EC, 0x123456)
        for address in (0x483C8B, 0x483C97, 0x483CA3, 0x483CAF, 0x483CF6,
                        0x483D06, 0x483D11, 0x483D1A, 0x47D7B0):
            self.cpu.hook_add(UC_HOOK_CODE, self.draw_call, begin=address, end=address)

    def external(self, cpu, address, size, data):
        """原测试装备的 RTTI 另加当前 STK 类型，角色转换仍沿用原测试。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xC5BA03 and self.kind and self.read_i(stack + 4) == self.item:
            target = self.read_i(stack + 16)
            value = self.item if target == self.kind else 0
            cpu.reg_write(UC_X86_REG_EAX, value)
            cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack))
            cpu.reg_write(UC_X86_REG_ESP, stack + 4)
            return
        super().external(cpu, address, size, data)

    def draw_call(self, cpu, address, size, data):
        """记录坐标、图像和调制参数。冷却入口由原调用者清栈。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x47D7B0:
            cpu.reg_write(UC_X86_REG_EAX, self.declaration)
            cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack))
            cpu.reg_write(UC_X86_REG_ESP, stack + 4)
            return
        if address == 0x483CF6:
            self.overlay = struct.unpack('<9I', cpu.mem_read(stack, 36))
        self.calls.append(address)
        count = {0x483CF6: 9, 0x483D06: 0, 0x483D11: 0, 0x483D1A: 0}.get(address, 2)
        cpu.reg_write(UC_X86_REG_ESP, stack + 4 * count)
        cpu.reg_write(UC_X86_REG_EIP, address + size)

    def draw(self, *, stk=None, enabled=True, pet=False, pause=0, local=True,
             minimum=5, level=5, jobs=(0,), skill=None, skills=None, cooling=True,
             maximum=0, durability=0):
        """安装原格式的实例和模板，在同一绘制调用中读取当前角色与技能。"""
        self.kind = None
        self.evaluate(skill, skills or {}, minimum=minimum, level=level, jobs=jobs)
        if not stk:
            self.protect(self.item + 0x130, maximum)
            self.protect(self.item + 0x700, durability)
        if stk:
            item_id, main_type, vtable = stk
            self.kind = self.read_i(self.read_i(vtable - 4) + 12)
            self.declaration = self.allocate(0x260)
            self.cpu.mem_write(self.declaration + 0x24C, bytes([enabled]))
            self.write_i(self.item, vtable)
            self.write_i(self.item + 4, 1)
            self.write_i(self.item + 0x10, item_id)
            self.write_i(self.item + 0xF4, main_type)
        self.write_i(self.actor + 0x184, pause)
        self.write_i(0x20C5000 + 19 * 4, int(pet))
        self.write_i(0x10DC134, self.actor if local else 0)
        self.calls, self.overlay = [], None
        self.call(self.read_i(self.read_i(self.item) + 12), [41, 52, 0, int(cooling)], self.item)
        return self.overlay


class ItemIconEligibility(unittest.TestCase):
    """以原程序和本地 IMG 独立核对游戏运行时。"""

    def test_native(self):
        """资格失败不取决于冷却开关，覆盖层位于装饰之后、冷却之前。"""
        native = OriginalItemIcon()
        overlay = (41, 52, 0x123456, 0x3F800000, 0x3F800000, 0, 0x4DFFFFFF,
                   0x4F800000, 0x4F800000)
        self.assertEqual(native.draw(level=4), overlay)
        self.assertEqual(native.calls, [0x483C8B, 0x483C97, 0x483CA3, 0x483CAF,
                                        0x483CF6, 0x483D06, 0x483D11, 0x483D1A])
        self.assertEqual(native.draw(jobs=(1,), cooling=False), overlay)
        self.assertEqual(native.calls[-1], 0x483CF6)
        self.assertIsNone(native.draw())
        self.assertIsNone(native.draw(level=4, local=False))
        self.assertIsNone(native.draw(pause=1))
        self.assertEqual(native.draw(pause=2), overlay)
        self.assertEqual(native.draw(skill=33), overlay)
        self.assertIsNone(native.draw(skill=33, skills={33: (1, 1)}))
        regular = (1004, 0, 0xD20D0C)
        self.assertEqual(native.draw(stk=regular, level=4), overlay)
        self.assertEqual(native.draw(stk=regular, enabled=False), overlay)
        self.assertIsNone(native.draw(stk=(5001, 3, 0xD37634), level=1))
        for stk in ((24, 10, 0xD377D4), (25, 9, 0xD373C4)):
            self.assertEqual(native.draw(stk=stk), overlay)
            self.assertIsNone(native.draw(stk=stk, pet=True))

    def test_pixels(self):
        """直接读挂载包，确认原红色帧及透明角，没有裁切和偏移。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        path = ROOT / 'dnf-client/ImagePacks2/game_ui_sprite_interface.npk'
        with path.open('rb') as stream:
            entry, = (e for e in read_index(stream, path.stat().st_size, key)
                      if e['path'].lower() == 'sprite/interface/iteminventorywindow.img')
            stream.seek(entry['offset'])
            data = stream.read(entry['bytes'])
        self.assertEqual(hashlib.sha256(data).hexdigest(),
                         'e3a91b52da6762da3784619806f706f482a751b10dc66632a29aff643be26a61')
        img = parse_img(data)
        _, frame = resolve(img, 4)
        self.assertEqual(frame['raw_fields'], [14, 6, 28, 28, 29, 0, 0, 28, 28])
        _, raw = decode_pixels(data, img, 4)
        pixels = struct.unpack('<784H', raw)
        self.assertEqual(Counter(pixels), {0xE800: 780, 0: 4})
        self.assertEqual([i for i, p in enumerate(pixels) if not p], [0, 27, 756, 783])

    def test_runtime(self):
        """真实注册表、场景物品格、暂停恢复、数量和冷却的离屏比较。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client',
                        '--lib', 'item_icon_eligibility', '--', '--ignored'],
                       cwd=ROOT, check=True, timeout=900)

    def test_native_durability(self):
        """原版 +118 判损坏，+45C 不据此拒绝或加遮罩。项目额外限制由回环测试验证。"""
        native = OriginalItemIcon()
        for maximum, current, broken in [(0, 0, 0), (25, 1, 0), (25, 0, 1)]:
            args = dict(maximum=maximum, durability=current)
            self.assertIsNone(native.draw(**args))
            check = native.read_i(native.read_i(native.item) + 0x118)
            self.assertEqual(check, 0x4F7A10)
            self.assertEqual(native.call(check, [], native.item), broken)
            self.assertEqual(native.request(0, False, 1, **args), 'continue')
            self.assertEqual(native.call(check, [], native.item), broken)
