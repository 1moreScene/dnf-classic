"""串行验证魔道学者及关联技能，避免分项脚本分别建立 Rust 目标目录。"""
import argparse
import os
import unittest

from test_witch import ROOT


def main():
    """离线重跑原指令和资源核验，可选再执行真实游戏、房间和宽屏对照。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--sources-only', action='store_true', help='只执行 Python 核验')
    args = parser.parse_args()
    os.environ.setdefault('CARGO_BUILD_JOBS', '1')
    os.environ.setdefault('CARGO_TARGET_DIR', str(ROOT/'target/witch'))
    checks = [
        'test_witch_broom.WitchBroomTests.test_original',
        'test_witch_devices.WitchDevices.test_original',
        'test_witch_enhanced',
        'test_witch_potions.TestWitchPotions.test_native',
        'test_witch_potions.TestWitchPotions.test_weapon_costs',
        'test_witch_rasa', 'test_witch_rasa_render', 'test_witch_factory', 'test_witch_pluto',
        'test_witch.WitchTests.test_sources', 'test_witch.WitchTests.test_packages',
    ]
    if not args.sources_only:
        checks.append('test_witch.WitchTests.test_game')
    suite = unittest.defaultTestLoader.loadTestsFromNames(checks)
    if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
        raise SystemExit(1)
    if not args.sources_only:
        from witch_frames import main as frames
        frames()


if __name__ == '__main__':
    main()
