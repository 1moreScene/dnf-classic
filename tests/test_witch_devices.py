"""魔道装置独立核验，在项目根目录用 .venv/Scripts/python tests/test_witch_devices.py 执行。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/"tools"))
import witch_devices_evidence as exe


class WitchDevices(unittest.TestCase):
    """以同一份 EXE、PVF 和原技能表验证独立的 x86、Rust 和客户端场景。"""

    def test_original(self):
        """逐段核对摘要，并在隔离 PE32 重跑三档九组八枚随机落点。"""
        data = exe.build()
        self.assertEqual(data, json.loads(exe.OUT.read_bytes()))
        self.assertEqual(data["version"], 50325)
        self.assertEqual(data["tables"]["0xddc16c"], [0,1,2,4])
        self.assertEqual(data["tables"]["0xddc104"][-1], 15000)
        self.assertEqual(data["tables"]["0xdc4a1c"], [25,-109,29,-24,-29,-9,-39,-53,-15,-103])
        raw, _, _, offset = exe.load_pe(ROOT/"raw-exe"/"DNF.exe")
        for first,second in [(0x690502,0x69051A),(0x690029,0x690038),(0x69280C,0x69281B)]:
            for address,group in [(first,10000),(second,10001)]:
                start=offset(address)
                self.assertEqual(raw[start:start+5],b"\x68"+group.to_bytes(4,"little"))
        for address,tag in [(0xD4CA6C,"THUNDERC_LIGHTNING"),(0xDC4C50,"THUNDERC_ELEC_LOOP")]:
            start=offset(address)
            expected=(tag+"\0").encode("utf-16-le")
            self.assertEqual(raw[start:start+len(expected)],expected)
        self.assertEqual(len(data["motions"]), 14)
        self.assertEqual(len(data["stones"]["rows"]),9)
        self.assertEqual(len(data["control"]),21)
        self.assertEqual(len(data["drill"]),16)
        for row in data["drill"]:
            self.assertEqual(bool(row["pull"]),row["rate"]>=3)
            self.assertGreaterEqual(row["interval"],150)
            self.assertLessEqual(row["interval"],300)
        for row in data["control"]:
            self.assertEqual(len(bytes.fromhex(row["bytes"])),19)
            self.assertEqual(list(bytes.fromhex(row["bytes"])[-2:]),row["directions"])
        for group in data["stones"]["rows"]:
            self.assertEqual(len(group["data"]),8)
            for packet in group["data"]:
                raw = bytes.fromhex(packet)
                self.assertEqual(raw[0],group["grade"])
                self.assertEqual(len(raw),21 if raw[0] else 23)
                self.assertEqual(raw[-1],7)

    def run_cargo(self,package,target,*filters):
        """低并发离线测试，允许外部指定已有编译目录。"""
        env = os.environ.copy()
        env.setdefault("CARGO_TARGET_DIR",str(ROOT/"target"/"witch-devices"))
        env.setdefault("CARGO_PROFILE_TEST_DEBUG","0")
        env.setdefault("CARGO_PROFILE_DEV_DEBUG","0")
        args = ["cargo","test","--locked","--offline","--config","profile.test.package.dnf-game.opt-level=0",
                "-j","1","-p",package,*target,"--",*filters,"--test-threads=1"]
        subprocess.run(args,cwd=ROOT,env=env,check=True)

    def test_rust(self):
        """通过正式角色、设备、双方网络和原房间运行游戏侧检查。"""
        self.run_cargo("dnf-game",["--lib"],"witch_devices","witch_fusion_peer")

    def test_client(self):
        """与职业共用 Canvas::desktop() 的左右朝向、三档位和全绘、局部绘制比较。"""
        self.run_cargo("dnf-client",["--lib"],"witch_device_and_potion_frames","witch_gravity_rooms")


if __name__ == "__main__":
    unittest.main()
