"""堕落之殿的原指令、正式客户端 MAP 与频道端破坏条件联合回归。"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


def original_report(index, random, controlling):
    """隔离网络提交与随机源，运行 4AA0F2 的控制端判断、命令选择和每次字段写入。"""
    m = PassiveActionMachine()
    m.write(m.obj + 0x874, index)
    m.stub(0x4A8E70, 0, result=int(controlling))
    m.stub(0xB3CA20, 1, 1)
    m.stub(0xBD3C60, 0, result=random)
    m.write(0x11646B0, m.obj + 0x18000)
    fields = []

    def capture(cpu, pc, size, data):
        """在 B3CB00 入口拷贝字段，防止调用返回后临时栈空间被复用。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        fields.append(bytes(cpu.mem_read(m.read(sp + 4), m.read(sp + 8))))

    m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0xB3CB00, end=0xB3CB00)
    m.stub(0xB3CB00, 2)
    m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
    m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x400)
    m.run(0x4AA0F2, 0x4AA214 if controlling else 0x4AA24A)
    return [args[0] for pc, _, args in m.log if pc == 0xB3CA20], b''.join(fields)


def original_count(kind, index, remaining, controlling):
    """只装配一行条件，由 4ABB35 执行类型、模板、剩余量与外发判断。"""
    m = PassiveActionMachine()
    table, rows, condition = m.obj+0x9000, m.obj+0x9100, m.obj+0x9200
    m.write(table+0x14, rows)
    m.write(rows+4, condition)
    m.write(condition, kind, 8500, remaining)
    m.write(m.obj+0x874, index)
    m.stub(0x402180, 0, result=0)
    m.stub(0x4A8E70, 0, result=int(controlling))
    m.stub(0x4AA090, 0)
    for reg, value in [(UC_X86_REG_ESI, table), (UC_X86_REG_EBX, m.obj), (UC_X86_REG_EDI, 0),
                       (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x400)]:
        m.cpu.reg_write(reg, value)
    m.run(0x4ABB35, 0x4ABBC4)
    return m.read(condition+8), sum(pc == 0x4AA090 for pc, _, _ in m.log)


def original_drop(draw, elapsed, finished):
    """执行 634C60 与 634CF0，调度使用原始余数、结束位与毫秒比较。"""
    m = PassiveActionMachine()
    m.stub(0x92B830, 0, result=draw)
    m.call(0x634C60, m.obj)
    first = m.read(m.obj + 0x87C)
    m.stub(0x4AAE90, 0)
    m.stub(m.read(0xD4CB04+0x100), 0, result=m.action)
    m.write(m.action + 0x168, 0x20 if finished else 0)
    m.stub(0xBC3B90, 0, result=elapsed)
    m.stub(0xAD9BC0, 1, 1)
    m.call(0x634CF0, m.obj)
    return first, m.read(m.obj+0x87C), m.read(m.obj+0x880), [args for pc, _, args in m.log if pc == 0xAD9BC0]


def run_tests(side, folder):
    """使用正式测试入口或同一构建刚生成的可执行文件，禁止零用例静默通过。"""
    env = dict(os.environ, DNF_GBL_TEST_DIR=folder)
    test = env.get('DNF_GBL_' + side.upper() + '_TEST')
    cases = (['fallen_map_rooms', 'fallen_bookcase_quest', 'fallen_bookcase_trap', 'fallen_waterway',
              'fallen_special_traps', 'fallen_altar_apcs', 'fallen_laboratory_natural_apcs',
              'gbl_entrance_pixels', 'fallen_gbl_audio']
             if side == 'client' else ['fallen_clear_condition', 'fallen_map_apcs'])
    command = [test] if test else ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-' + side, '--']
    proc = subprocess.run([*command, *cases, '--test-threads=1'], cwd=ROOT, env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if proc.returncode or any('::' + case + ' ... ok' not in proc.stdout for case in cases):
        raise AssertionError(proc.stdout)


class GBL(unittest.TestCase):
    def test_condition(self):
        """同屏两端都维护本地余量，仅控制端递交 42，错误模板或余量为零不触发。"""
        self.assertEqual(original_count(0, 8500, 1, True), (0, 1))
        self.assertEqual(original_count(0, 8500, 4, False), (3, 0))
        self.assertEqual(original_count(1, 8500, 4, True), (4, 0))
        self.assertEqual(original_count(0, 8550, 4, True), (4, 0))
        self.assertEqual(original_count(0, 8500, 0, True), (0, 0))
        self.assertEqual(original_report(8500, 0, False), ([], b''))
        self.assertEqual(original_report(8500, 0x4567, True),
                         ([42], (8500).to_bytes(2, 'little') + b'\xff\xff' + bytes(22) + b'\x01\x67\x45'))

    def test_water(self):
        """最短与最长等待、回绕、恰好到期及未结束的水滴。"""
        for draw, limit in [(0, 1000), (29, 6800), (30, 1000)]:
            self.assertEqual(original_drop(draw, limit+1, False), (limit, limit, 0, []))
            self.assertEqual(original_drop(draw, limit, True), (limit, limit, 0, []))
            self.assertEqual(original_drop(draw, limit+1, True), (limit, limit+1, limit, [[1]]))

    def test_resources(self):
        """逐项读取本地原 NPK 和按需重打包后的 IMG、WAV，检查正文和挂载目录。"""
        from reference_npk import filename_key, read_index, parse_img
        from version_manifest import load_sources
        from verify_client_resources import DUNGEON_AUDIO, DUNGEON_IMAGES
        source = load_sources()['client']
        client = ROOT / 'dnf-client'
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def selected(pack, names):
            """限制读取范围到清单中的资源，原目录可以包含同包的其他素材。"""
            rows = {}
            with pack.open('rb') as f:
                for item in read_index(f, pack.stat().st_size, key):
                    name = item['path'].replace('\\', '/').lower()
                    if name in names:
                        f.seek(item['offset'])
                        rows[name] = f.read(item['bytes'])
            self.assertEqual(rows.keys(), names, str(pack))
            return rows

        self.assertIn('dungeon-gbl', DUNGEON_IMAGES)
        self.assertIn('gbl-audio', DUNGEON_AUDIO)
        images = json.loads((client / 'dungeon-gbl-resources.json').read_bytes())
        self.assertTrue(images['packages'])
        for pack in images['packages']:
            names = {item['path'] for item in pack['entries']}
            packed = selected(client / pack['output'], names)
            for name, data in packed.items():
                original = source / images['image_candidates'][name][0]['source']
                self.assertEqual(data, selected(original, {name})[name], name)
                parse_img(data)
        audio = json.loads((client / 'gbl-audio.json').read_bytes())
        self.assertTrue(audio['packages'])
        self.assertFalse(audio['music'])
        for pack in audio['packages']:
            names = set(pack['entries'])
            target = client / pack['path']
            original = source / 'SoundPacks' / (target.stem.removeprefix('gbl_').rsplit('_', 1)[0] + '.npk')
            self.assertEqual(selected(original, names), selected(target, names), str(original))

    def test_scene(self):
        """破坏书柜跨房上报，逐字节对照原指令写出的正文，再交给频道端。"""
        with tempfile.TemporaryDirectory() as folder:
            run_tests('client', folder)
            for i in range(4):
                actual = (Path(folder) / f'{i}.42').read_bytes()
                value = int.from_bytes(actual[-2:], 'little')
                self.assertLess(value, 0x8000)
                self.assertEqual(original_report(8500, value, True), ([42], actual))
            run_tests('server', folder)


if __name__ == '__main__':
    unittest.main()
