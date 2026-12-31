"""验证全局入口、原有游戏消费者、宽屏裁剪与快捷栏。双端基线回放由 run.py 单独采集。"""
import argparse
import os
import subprocess
from run import ROOT, cargo


def main():
    """沿用基线的工具链与线程栈，检查各类入口的测试均有执行。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", action="store_true", help="另核对 109 条 BUFF 清单与站立允许位")
    options = parser.parse_args()
    groups = {
        "game": ("global::tests::", "particle_scene::tests::", "noirpera_apc_frame_afterimages_native_sampling", "character::active_status::", "character::motion_player::",
                 "character::damage::", "character::runtime::", "combat::", "jobs::common::common_skill_passives_and_throw",
                 "skill_status_cast", "skill_status_common_six_jobs", "skill_status_foreign_clock",
                 "skill_status_mind_flash_dispel", "skill_status_personal_categories", "skill_status_registration",
                 "jobs::player::", "action::playback_tests::", "passive_object::khazan::",
                 "fast_knee_followup_priority", "fast_knee_shortcut_priority", "fast_knee_reentry_and_modifiers",
                 "noirpera_apc_fastknee", "noirpera_apc_triple_clutch", "noirpera_enhanced_", "common_cancel_inputs_five_weapons",
                 "gunner_common_melee_weapons", "rising_windmill_inputs_five_weapons",
                 "fighter_striker_strongest_charge", "fighter_brawler_command_and_cooldown",
                 "flash_mine_packet_and_contact", "underfoot_charge_collision",
                 "dungeon::battle::apc::tests::", "warning", "native_behavior_variants",
                 "gunner_ordnance_grab_flag", "gunner_ordnance_grenade_peer", "gunner_ordnance_grenade_attack",
                 "gunner_ordnance_spitfire_grenade_peer", "battle_mage_spear_release_gate", "exorcist_home_run_cross_seat",
                 "fighter_strikes_shortcuts", "fighter_striker_combo_shortcuts", "mage_melee_whip_monster",
                 "gunner_ranger_rapid_", "gunner_launcher_laser_charge", "gunner_mechanic_gseries_"),
        "client": ("global::tests::", "game_ui::active_status::", "town::draw_order::", "flash_origin", "dungeon::result::", "animation::", "dungeon::counted_gauge::", "game_ui::quickslot::",
                   "pending_skill_purchase"),
    }
    if options.inventory:
        groups["game"] += ("skill_status_command_inventory",)
    failures = []
    for name, filters in groups.items():
        # 粒子寿命探针通常跳过，本轮要覆盖隐藏与成批发射后的回收。
        extra = ["--include-ignored"] if name == "game" else []
        result = subprocess.run(
            [*cargo("test"), "-p", "dnf-" + name, "--lib", "--", "--test-threads=2", *extra, *filters],
            cwd=ROOT, env=dict(os.environ, RUST_MIN_STACK=str(32 << 20)),
            stdout=subprocess.PIPE, text=True,
        )
        print(result.stdout, flush=True)
        if result.returncode:
            failures.append(name)
            continue
        passed = [line for line in result.stdout.splitlines() if line.startswith("test ") and line.endswith(" ... ok")]
        required = (*filters, "particle_scene_lifetime_probe") if name == "game" else filters
        for group in required:
            if not any(group in line for line in passed):
                failures.append(f"{name} 缺少测试 {group}")
    if failures:
        raise RuntimeError(f"回归未通过 {failures}")


if __name__ == "__main__":
    main()
