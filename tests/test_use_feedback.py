"""原 EXE 失败计时器、离屏角色、频道正文和真实 PVF 材料的联合验证。"""
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW, UC_X86_REG_EIP
from reference_dungeon_exe import DungeonMachine
from test_job_actions import Replay, CLIENT, ROOT, tap
from use_feedback_evidence import evidence


class FeedbackMachine(DungeonMachine):
    """使用原 4E2470、4A2510、BC7400、4A6A60，隔离计时器读写。"""

    def item_record(self, entry, group, remaining):
        """只替换数值保护读取、时钟和容器寻址，截取原代码实际选表、键及写入内容。"""
        self.fixed_clock(7000)
        self.write_i(self.owner + 0x10, 1004)
        self.write_i(self.owner + 0x5c, 10000)
        self.write_i(self.owner + 0xf8, group)
        self.cpu.mem_write(self.owner + 0x108, bytes([1, 0, 1]))
        self.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        # 容器查找记录 ECX 和键值，返回独立的记录地址。
        self.cpu.mem_write(0x482f60, b'\xb8' + struct.pack('<I', self.vector)
                           + bytes.fromhex("89480c 8b4c2404 8b09 894810 c20400"))
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        self.cpu.reg_write(UC_X86_REG_ESP, self.bp)
        self.write_i(self.bp, self.stop)
        self.write_i(self.bp + 4, remaining)
        self.cpu.emu_start(entry, self.stop, count=500)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return struct.unpack('<ii3BxII', self.cpu.mem_read(self.vector, 20))

    def offsets(self, samples):
        """外部仅给当前毫秒及持续时间，检查峰值不改写和到期清零。"""
        self.cpu.mem_write(0x402180, bytes.fromhex("b82c010000c3"))
        self.cpu.mem_write(0xBC3CB0, bytes.fromhex("c20400"))
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.write_i(self.owner + 0x1c0, 0)
        for elapsed in samples:
            self.fixed_clock(elapsed)
            self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
            self.cpu.reg_write(UC_X86_REG_ESP, self.bp)
            self.write_i(self.bp, self.stop)
            self.cpu.emu_start(0x4e2470, self.stop, count=1500)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
            yield self.read_i(self.owner + 0x1c0)


class UseFeedback(unittest.TestCase):
    """从实际按键进入冷却失败，不改技能时钟或 UI 内容。"""

    def test_evidence(self):
        """校验固定映像、虚表、词条和每段代码的摘要。"""
        self.assertEqual(evidence(), json.loads((ROOT / 'docs/resources/evidence/use-feedback-exe.json').read_bytes()))

    def test_item_record(self):
        """核对无组和同组的两个写入口、余量大于初始值以及三个维持位。"""
        machine = FeedbackMachine()
        for group, table, key in ((-1, 0x108e360, 1004), (1, 0x108e388, 1)):
            for entry, ms, total in ((0x47fc20, 10000, 10000), (0x47fcf0, 3000, 10000),
                                     (0x47fcf0, 20000, 20000)):
                self.assertEqual(machine.item_record(entry, group, ms),
                                 (total, 7000 + ms, 1, 0, 1, table, key))

    def test_replay(self):
        """取原代码逐帧偏移，检查重复失败、语音归属、局部消息和物理位置。"""
        ticks = (0, 18, 19, 37, 38, 55, 56, 74, 111, 222, 299, 300)
        expected = list(FeedbackMachine().offsets(ticks))
        replay = Replay()
        replay.events.append(dict(type="place", target=True, position=[280, 234, 0]))
        tap(replay, "KeyZ")
        replay.tick(704)
        replay.checkpoint("before")
        prefix = len(replay.events)
        tap(replay, "KeyZ")
        previous = 0
        for ms in ticks:
            if ms == 74:
                tap(replay, "KeyZ")
            if ms > previous:
                replay.events.append(dict(type="tick", milliseconds=ms-previous))
            replay.checkpoint(str(ms))
            previous = ms
        with tempfile.TemporaryDirectory() as folder:
            events = Path(folder) / "events.json"
            def run(inputs):
                """保留同样的物理步长，用没有再次施放的时间线作对照。"""
                events.write_text(json.dumps(inputs), encoding="utf8")
                return json.loads(subprocess.check_output(
                    [CLIENT, "--hit-test", "--deterministic", "--job", "0",
                     "--events", events, "--inspect"], cwd=ROOT, timeout=120))

            result = run(replay.events)
            control = run(replay.events[:prefix] + [
                event for event in replay.events[prefix:] if event["type"] != "key_state"
            ])["checkpoints"]
        points = result["checkpoints"]
        self.assertEqual([points[str(k)]["failure_offset_x"] for k in ticks], expected)
        strings = (ROOT / 'dnf-client/native/ui-numbered-zh.str').read_text("gbk").splitlines()
        text = next(line.split(">", 1)[1] for line in strings if line.startswith("853>"))
        for ms in ticks:
            p = points[str(ms)]
            self.assertEqual(p["last_line"], text)
            for key in ("position", "mp", "z_cool_end"):
                self.assertEqual(p[key], control[str(ms)][key], (ms, key))
        sounds = [row["Play"] for row in result["audio"]["commands"] if "Play" in row]
        cues = [(p["tag"], p["group"]) for p in sounds if p["tag"] in ("ALERT_1", "SM_NOMANA")]
        self.assertEqual(cues, [("ALERT_1", "Interface"), ("SM_NOMANA", {"Object": [0, -1]})] * 2)

    def test_consumers(self):
        """运行使用真实数据的 Rust 测试，含两堆材料、事务门及 STK 快捷格。"""
        subprocess.run(["cargo", "test", "--locked", "-p", "dnf-client", "--lib", "use_feedback",
                        "--", "--include-ignored"], cwd=ROOT, check=True, timeout=900)


if __name__ == "__main__":
    unittest.main()
