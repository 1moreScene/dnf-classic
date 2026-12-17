"""以归档中的 APC 伤害倍率复核公共伤害入口，沿用 test_character_damage 的探针路径。"""
import itertools
import re
import unittest

from reference_pvf import Archive
import test_character_damage as damage


class ApcDamage(unittest.TestCase):
    """选取本体倍率和召唤怪物第二项，覆盖普通、暴击、破招组合。"""

    def test_apc_damage_rates(self):
        """直接从 PVF 抽取倍率，向 Rust 探针和 9373F0 提交同一组攻击记录。"""
        archive = Archive.open(damage.ROOT / "dnf-client/Script.pvf")
        rates = set()
        for path in archive.by_path:
            if not path.endswith(".aic"):
                continue
            raw = archive.read(path)
            for tag, column in ((b"attack damage rate", 0), (b"summon monster status rate", 1)):
                for body in re.findall(rb"\[" + tag + rb"\]([^\[]*)", raw):
                    values = body.split()
                    if len(values) > column:
                        rates.add(float(values[column]))
        self.assertEqual(len(rates), 39)
        comparison = damage.CharacterDamageTests()
        comparison.setUpClass()
        cases = []
        for rate, critical, counter in itertools.product(sorted(rates), (0, 100), (False, True)):
            case = damage.fixture(comparison.attack)
            case["input"]["attacker"].update(
                final_damage_multiplier=rate, critical_hit=[critical, critical])
            case["input"]["event"]["counter_attack"] = counter
            cases.append(case)
        comparison.compare(cases)


if __name__ == "__main__":
    unittest.main()
