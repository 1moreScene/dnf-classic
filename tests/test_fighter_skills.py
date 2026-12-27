"""重跑 CNFighter 原指令参数及真实角色、APC 命中、网络和正式资源绘制。"""
from pathlib import Path
import hashlib
import json
import subprocess
import unittest
from reference_pvf import scene_revisions
from reference_fighter_skills_exe import collect
from reference_temporary_equipment_exe import evidence as equipment_evidence
from reference_fighter_buff_exe import evidence as buff_evidence
from reference_monster_attributes_exe import evidence as monster_attributes_evidence
from reference_fighter_whirl_exe import evidence as whirl_evidence
from reference_interval_timer_exe import evidence as timer_evidence
from reference_fighter_armor_exe import evidence as armor_evidence
from reference_super_armor_lifecycle_exe import (
    evidence as armor_lifecycle_evidence, execution_evidence, split_room_evidence,
)

ROOT=Path(__file__).resolve().parents[1]


class FighterSkills(unittest.TestCase):
    """原参数执行与实际公共消费者分别核验，不把局部入口对照称作十一项技能完成。"""

    def assert_fighter_evidence(self, actual, stored):
        """宽屏版只改场景。保留已核验的两份归档限制，其他原始输入和输出逐项相等。"""
        self.assertIn(actual['pvf_sha256'], scene_revisions(stored['pvf_sha256']))
        self.assertEqual(actual, {**stored, 'pvf_sha256': actual['pvf_sha256']})

    def test_original(self):
        """所有期待来自原指令；断言实际创建、移动及回调均非空。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/fighter-melee.json').read_text())
        self.assert_fighter_evidence(collect(),stored)
        self.assertEqual(len(stored['entries']),180)
        self.assertEqual(len(stored['dash_movement']),216)
        self.assertEqual(len(stored['dash_hits']),4)
        self.assertEqual(len(stored['change_status_30']),24)
        self.assertEqual(len(stored['attack_hit_pause']),36)
        self.assertEqual(len(stored['equipment_hit_pause']),20)
        self.assertEqual(stored['attribute_358_reset']['value'],1.)

    def test_equipment_original(self):
        """双列表实际原函数及十二组长短帧配对保留独立期待。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/fighter-temporary-equipment.json').read_text())
        self.assertEqual(equipment_evidence(),stored)
        self.assertEqual(len(stored['lifecycle']),4)
        self.assertEqual(len(stored['paired_delays']),12)
        self.assertEqual(len(stored['hidden_layers']),16)

    def test_buff_original(self):
        """完整原强拳成功分支二十级，真实资源帧六与类别五均由原实参验证。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/fighter-buff.json').read_text())
        self.assert_fighter_evidence(buff_evidence(),stored)
        self.assertEqual(len(stored['strong_fist']),20)
        self.assertTrue(all(row['icon']==6 and row['category']==5 for row in stored['strong_fist']))

    def test_monster_attributes_original(self):
        """怪物与角色的安装入口分别取证，恢复三十四号不能与独立三十号合并。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/monster-attributes.json').read_text())
        self.assertEqual(monster_attributes_evidence(),stored)
        self.assertEqual(len(stored['recovery_changes']),16)
        self.assertEqual(len(stored['attack_installer']['rows']),36)
        self.assertEqual(len(stored['attack_installer']['entries']['4BEBD0']),655)

    def test_whirl_original(self):
        """实际原旋风腿入口、三动画重启和状态向量独立于项目消费者。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/fighter-whirl.json').read_text())
        self.assert_fighter_evidence(whirl_evidence(),stored)
        self.assertEqual(len(stored['entries']),270)
        self.assertEqual(len(stored['updates']),24)
        self.assertEqual(timer_evidence(),json.loads((ROOT/'docs/pvf-script/evidence/interval-timer.json').read_text()))

    def test_super_armor_original(self):
        """四十组原成功参数、脉冲与解除门，以及八组完整公共列表原执行分别复核。"""
        stored=json.loads((ROOT/'docs/pvf-script/evidence/fighter-armor.json').read_text())
        self.assert_fighter_evidence(armor_evidence(),stored)
        self.assertEqual(len(stored['skills']),40)
        self.assertEqual(len(stored['deactivation']),24)
        lifecycle=json.loads((ROOT/'docs/pvf-script/evidence/super-armor-lifecycle.json').read_text())
        # 历史合并稿在场时严格按原 17 项比对，摘要不符时不能退回另一份导出。
        if (ROOT/'artifacts/noirpera/native/c/004d3ce0.c').is_file():
            self.assertEqual(armor_lifecycle_evidence(),lifecycle)
        else:
            self.assertEqual(execution_evidence(), {k:v for k,v in lifecycle.items() if k != 'room_function_sources'})
            entry=json.loads((ROOT/'docs/pvf-script/evidence/super-armor-room-entry.json').read_bytes())
            self.assertEqual(entry['exe_sha256'],lifecycle['exe_sha256'])
            code, sources=split_room_evidence()
            self.assertEqual(code,entry['functions'])
            # 4D3CE0 和 4E5C50 分开导出，另 16 项逐字节使用原记录。
            self.assertEqual(len(sources),16)
            self.assertEqual(sources,{k:v for k,v in lifecycle['room_function_sources'].items() if k!='004d3ce0'})
            for key, digest in sources.items():
                previous = ROOT / 'artifacts/noirpera/native/c' / f'{key}.c'
                if previous.is_file():
                    self.assertEqual(hashlib.sha256(previous.read_bytes()).hexdigest(), digest, key)
        self.assertEqual(len(lifecycle['scenarios']),8)

    def test_runtime(self):
        """实际 PlayerCharacter 安装、首帧移动、装备来源、停顿及撤销使用生产入口。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','noirpera_fighter_'],cwd=ROOT,check=True)
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','noirpera_equipment_monster_inline'],cwd=ROOT,check=True)

    def test_client(self):
        """真实 AIC、两席Party可靠重投、技能生命周期及正式资源左右阶段帧。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib','noirpera_fighter_'],cwd=ROOT,check=True)
        rows=json.loads((ROOT/'artifacts/noirpera/render/fighter/dash.json').read_text())
        self.assertEqual(len(rows),12)
        for row in rows:
            if row['phase']=='hit':
                self.assertGreater(row['effect_pixels'],0)
                self.assertEqual(len(row['attached']),2 if row['stuck'] else 3)
            else:
                self.assertEqual(row['effect_pixels'],0)
        for right in (False,True):
            for stuck in (False,True):
                phases=[r for r in rows if r['right']==right and r['stuck']==stuck]
                self.assertEqual([r['phase'] for r in phases],['start','hit','end'])
                self.assertEqual(phases[0]['hp']==phases[-1]['hp'],stuck)
                self.assertEqual(phases[-1]['attached'],[])

        equipment=json.loads((ROOT/'artifacts/noirpera/render/fighter/temporary-equipment.json').read_text())
        self.assertEqual(len(equipment),8)
        for row in equipment:
            self.assertGreater(row['pixels'],0) if row['phase'] in ('active','restored') else self.assertEqual(row['pixels'],0)
        whirl=json.loads((ROOT/'artifacts/noirpera/render/fighter/whirl.json').read_text())
        self.assertEqual(len(whirl),12)
        for right in (False,True):
            for stuck in (False,True):
                phases=[row for row in whirl if row['right']==right and row['stuck']==stuck]
                self.assertEqual([row['phase'] for row in phases],['start','last','end'])
                self.assertEqual(phases[-1]['hits'],4)
                self.assertEqual(phases[0]['hp']==phases[-1]['hp'],stuck)
                self.assertGreater(phases[0]['effect_pixels'],0)
                self.assertGreater(phases[1]['effect_pixels'],0)
                self.assertEqual(phases[-1]['effect_pixels'],0)
        armor=json.loads((ROOT/'artifacts/noirpera/render/fighter/armor.json').read_text())
        self.assertEqual(len(armor),20)
        for right in (False,True):
            for stuck in (False,True):
                phases=[r for r in armor if r['right']==right and r['stuck']==stuck]
                self.assertEqual([r['phase'] for r in phases],['start','hold','hit','end','clean'])
                for row in phases[:-1]:self.assertGreater(row['pixels'],0)
                self.assertEqual(phases[-1]['pixels'],0)


if __name__=='__main__':
    unittest.main()
