"""从固定 EXE 和本地中继源码复查 ACT、被动对象工厂和收发入口，不修改客户端。"""
from collections import defaultdict
from pathlib import Path
import argparse
import json
import struct
import sys
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe
from equipment_effect_evidence import EXE_HASH, digest
from version_manifest import load_sources

sys.path.insert(0, str(ROOT/'tests'))
from reference_pvf import Archive

OUTPUT = ROOT/'docs/pvf-script/evidence/passive-lifecycle-exe.json'
RELAY = ROOT/'references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs'
RANGES = {
    'obj_act_slot': (0x4AC9EF,0x4ACB94),
    'obj_act_constructor': (0x4B0D20,0x4B0E86),
    'obj_act_open': (0xAE8AE0,0xAE8BF0),
    'obj_atk_missing': (0x4ACC34,0x4ACD41),
    'obj_ani_error': (0xADDF90,0xADE165),
    'obj_ani_cache': (0xADE330,0xADE3E4),
    'obj_ani_binary': (0xADB420,0xADC181),
    'obj_path_stack': (0xB33BB0,0xB33D53),
    'obj_map_row': (0x51FC3E,0x520066),
    'obj_stationary_network': (0x4FA519,0x4FA55F),
    'obj_moving_network': (0x4FA7E2,0x4FA811),
    'obj_summon_network': (0x4FAD87,0x4FADD0),
    'obj_actor_network': (0x7A7E60,0x7A7E6C),
    'obj_map_parent': (0x4A9980,0x4A99A4),
    'obj_map_domain': (0x4083A0,0x4083C7),
    'obj_map_id': (0x408880,0x40888B),
    'obj_hp_root': (0x43EE00,0x43EE28),
    'obj_hp_owner': (0x4F95E7,0x4F9631),
    'obj_fire_stuck': (0x46F2F0,0x46F362),
    'obj_hp_vector': (0x4AC370,0x4AC51B),
    'obj_hp_state': (0x4AA9E0,0x4AAABA),
    'obj_hp_zero': (0x4A9ED0,0x4A9F0E),
    'obj_defense': (0x43E550,0x43E561),
    'obj_room_snapshot': (0x42E275,0x42E320),
    'obj_room_snapshot_alt': (0x42E5D4,0x42E610),
    'obj_ani_scale': (0xADDAC0,0xADDC32),
    'obj_box_scale': (0x6FA1E0,0x6FA3A0),
    'obj_path_push': (0xB48BE0,0xB48C65),
    'obj_fire_data': (0x6B8AE0,0x6B8C7C),
    'obj_timer': (0xB2FA10,0xB2FB19),
    'obj_declaration': (0x900679,0x901882),
    'obj_defaults': (0x90DBB8,0x90DD66),
    'obj_modes': (0x4AC73C,0x4AC776),
    'obj_tournament': (0x440150,0x44015F),
    'obj_school': (0x4401D0,0x4401E6),
    'obj_observer_message': (0x42E8BD,0x42EA5B),
    'obj_observer_seat': (0x56BDB0,0x56BF67),
    'obj_observer_alt_seat': (0x57AEE0,0x57B092),
    'obj_observer_flag': (0x4DF210,0x4DF287),
    'obj_observer_clear': (0x4DB0F0,0x4DB100),
    'obj_observer': (0x4AB760,0x4AB7E6),
    'obj_observer_install': (0x4ACED0,0x4ACF2C),
    'obj_observer_modes': (0x441A70,0x441AB6),
    'obj_quest_install': (0x4ACD9D,0x4ACDAE),
    'obj_quest_clear': (0x51C2F9,0x51C41A),
    'obj_hit_filter': (0x4FED50,0x4FEE44),
    'obj_hit_tolerance': (0x4F97C0,0x4F9839),
    'obj_trap_map': (0x51FC50,0x520044),
    'obj_hp_damage': (0x4AC520,0x4AC6E0),
    'obj_parent_release': (0x4ADDB8,0x4ADE10),
    'obj_install': (0x4AD2EE,0x4AD9F4),
    'obj_particles': (0x4ABD60,0x4ABF76),
    'obj_destroy_control': (0x4A8E70,0x4A8E8F),
    'obj_destroy_tick': (0x4AAB70,0x4AAE8B),
    'obj_destroy_hit': (0x4AA6D0,0x4AA888),
    'obj_destroy_remove': (0x4ADC4F,0x4ADDC2),
    'obj_homing_init': (0x522C60,0x522D32),
    'obj_homing_target': (0x4AAF80,0x4AB28B),
    'obj_homing_peer': (0x944F9E,0x944FF1),
    'obj_homing_step': (0x522D60,0x523178),
    'obj_homing_speed': (0x5227B0,0x522895),
    'obj_homing_sin_cos': (0xBD3000,0xBD306C),
    'obj_homing_angle': (0x4085D0,0x408618),
    'obj_homing_angle_xy': (0x4A60D0,0x4A612A),
    'obj_homing_rotation': (0xAD7AA0,0xAD7B1F),
    'factory_selector': (0x610710,0x6107C0),
    'obj_int_data': (0x43E640,0x43E674),
    'obj_level_default': (0x4AC163,0x4AC190),
    'obj_level_parent': (0x4AA36A,0x4AA3C3),
    'obj_level_read': (0x43ED60,0x43ED67),
    'obj_interpolate': (0xBC7400,0xBC742A),
    'obj_install_attack': (0x4AC2F0,0x4AC30F),
    'obj_attack_copy': (0x4FD250,0x4FD28C),
    'obj_create_sound': (0x4AAE90,0x4AAED8),
    'obj_shake': (0x548E20,0x548F01),
    'obj_trigger_shake': (0xAF07D2,0xAF0830),
    'obj_thunder_ctor': (0x5EF040,0x5EF0A1),
    'obj_fire_ctor': (0x5EEDC0,0x5EEE1D),
    'obj_gas_ctor': (0x5EF3D0,0x5EF431),
    'obj_gas': (0x6B7170,0x6B75F0),
    'obj_emitter_finished': (0x450DB0,0x450DB7),
    'obj_emitter_start': (0x93D4E0,0x93D53F),
    'obj_emitter_count': (0x93DCE0,0x93DE75),
    'obj_earthquake': (0x6B7A90,0x6B7C44),
    'obj_void_init': (0x5EC810,0x5EC8A3),
    'obj_void': (0x5F51A0,0x5F53BB),
    'obj_dendroid': (0x605470,0x60550B),
    'obj_lotus': (0x6CCB80,0x6CCCCB),
    'obj_ice_wave': (0x6CB000,0x6CB304),
    'obj_hunter_spittle': (0x6CAB30,0x6CAD32),
    'obj_add_effect_parser': (0x9011B9,0x901234),
    'obj_add_effect_install': (0x4AD476,0x4AD684),
    'obj_add_effect_ctor': (0xADE330,0xADE3F5),
    'obj_animation_null': (0xADDF90,0xADE04C),
    'obj_animation_attachment': (0x4A8C30,0x4A8D61),
    'obj_red_rock_constructor': (0x5F07B0,0x5F0810),
    'obj_red_rock': (0x6BB8F0,0x6BBC20),
    'obj_launch_jol_constructor': (0x5F46F0,0x5F4750),
    'obj_launch_jol_data': (0x69ADA0,0x69AF38),
    'obj_launch_jol_hit': (0x69B030,0x69B100),
    'obj_launch_jol_move': (0x69B7A0,0x69BAC9),
    'obj_launch_jol_fire': (0x69BDD0,0x69BE19),
    'obj_motion_09': (0x943511,0x943668),
    'obj_motion_block': (0x4A2350,0x4A2354),
    'obj_motion_parameters': (0x912F74,0x912FD2),
    'obj_motion_reset': (0x93C890,0x93C90B),
    'obj_motion_gravity': (0x93D415,0x93D48E),
    'obj_mount_sub_constructor': (0x5FAC70,0x5FACD0),
    'obj_mount_sub': (0x650EB0,0x65140B),
    'obj_vine_constructor': (0x60B310,0x60B380),
    'obj_vine_frame': (0x6272F0,0x627305),
    'obj_vine_removal': (0x6275B0,0x62779B),
    'obj_vine_update': (0x6277A0,0x6279DC),
    'obj_vine_hit': (0x627A80,0x627C54),
    'obj_vine_status_limit': (0x937F00,0x937FE4),
    'obj_spittle_ctor': (0x604610,0x604670),
    'obj_piercing_declaration': (0x900828,0x90086B),
    'obj_piercing_install': (0x4AC84F,0x4AC879),
    'obj_spittle_motion': (0x4A9E60,0x4A9E82),
    'obj_skull_ctor': (0x605810,0x605873),
    'obj_skull_sub_ctor': (0x6BAAD0,0x6BAB29),
    'obj_skull_bomb': (0x6BA2C0,0x6BA421),
    'obj_skull_sub': (0x6BA490,0x6BA740),
    'obj_ice_niddle': (0x6BAFA0,0x6BB339),
    'obj_meteor_ctor': (0x5EF730,0x5EF77A),
    'obj_meteor_data': (0x6BBDB0,0x6BBF1C),
    'obj_meteor_explosion': (0x6BBF20,0x6BC2FB),
    'act_compile_root': (0xAF4320,0xAF4352),
    'act_sound_probabilities': (0xAF49DB,0xAF4B93),
    'act_behavior_exit': (0xAFA4AD,0xAFA51D),
    'act_trigger_exit': (0xAFC33C,0xAFC40C),
    'act_selector_exit': (0xAFADCD,0xAFAE4B),
    'act_sound_draw': (0xAE49D9,0xAE4B23),
    'act_end_map': (0xAFFF36,0xAFFF5A),
    'act_proc_gate': (0xAE5175,0xAE51F0),
    'act_leave_callback': (0xAE6C70,0xAE6F18),
    'act_count_gate': (0xAEB69C,0xAEB6D7),
    'act_attack_input': (0xAF6CC5,0xAF6DE2),
    'act_action_dispatch': (0xAED61C,0xAED638),
    'act_message_input': (0xAF6DE5,0xAF6FD0),
    'act_message_output': (0xAEDB44,0xAEDF8D),
    'act_message_receive': (0x943177,0x943215),
    'act_message_monster': (0x7AC510,0x7AC784),
    'act_message_cases': (0x7AC550,0x7AC561),
    'act_message_controller': (0x4F90D0,0x4F911C),
    'act_message_rise': (0x7AB710,0x7AB756),
    'act_message_etc': (0x7AB880,0x7AB9D7),
    'act_message_die_remove': (0x50B870,0x50BE26),
    'act_message_die_hp': (0x507180,0x5072A2),
    'act_message_dead_flag': (0x4C3A30,0x4C3B15),
    'act_summon_equipment': (0x46DEED,0x46E3CA),
    'act_summon_source': (0xAEBD44,0xAEBDF3),
    'act_summon_apc_flag': (0xAF1874,0xAF192E),
    'act_summon_passive_stats': (0x4AC163,0x4AC196),
    'act_summon_actor_stats': (0x7A6C30,0x7A6CC2),
    'act_summon_index': (0x51E7F0,0x51E88A),
    'act_summon_monster': (0x4FAB70,0x4FAF49),
    'act_summon_circle': (0x6BE180,0x6BE4E9),
    'act_summon_apc': (0x4F8420,0x4F85DD),
    'act_summon_apc_receive': (0x9450DC,0x94542A),
    'act_monster_slot': (0x7A6B90,0x7A6BC3),
    'act_jump_input': (0xAF5636,0xAF5821),
    'act_jump_pack': (0xAEBDF3,0xAEBEE9),
    'act_jump_send': (0xAEC122,0xAEC1C3),
    'act_jump_receive': (0x945597,0x94592C),
    'act_jump_copy': (0x500BB0,0x500C44),
    'act_jump_first_update': (0x50095B,0x500981),
    'act_jump_launch': (0x500C50,0x500D1A),
    'act_apc_parameters': (0xAF173C,0xAF17D8),
    'act_apc_request': (0xAF192E,0xAF1975),
    'act_z_acceleration': (0xAEC72B,0xAEC7C5),
    'act_color_record': (0xAEFC79,0xAEFCC7),
    'act_animation_color': (0xAE3300,0xAE33AF),
    'act_color_change': (0xAF20B8,0xAF24E3),
    'act_color_defaults': (0x5AB570,0x5AB590),
    'act_color_draw': (0x5AB910,0x5ABACA),
    'act_color_install': (0xAD7F30,0xAD8018),
    'act_hold_down': (0xAF1A73,0xAF1B43),
    'act_camouflage': (0xAF0E12,0xAF0ED6),
    'act_control_receiver': (0xAF070C,0xAF07D2),
    'act_control_start': (0x4DD390,0x4DD43C),
    'act_control_gate': (0x4EEC60,0x4EECAF),
    'act_control_end': (0x4EE8C9,0x4EE90F),
    'obj_sound_fields': (0x901020,0x90107B),
    'atk_integer_token': (0x899580,0x899610),
    'atk_float_token': (0x899610,0x8996A9),
    'atk_root_continue': (0x8A2BED,0x8A2C34),
    'atk_hit_info_values': (0x8A2930,0x8A2A42),
    'ani_box_skip': (0xADB748,0xADB774),
    'ani_box_bound': (0xADB918,0xADB967),
    'ani_frame_loop': (0xADBEBA,0xADBEDF),
    'use_target_team': (0xAEB850, 0xAEBCD7),
    'target_team_send': (0x4FA41B, 0x4FA55F),
    'pass_exception_insert': (0x620686, 0x620763),
    'dragon_projectile_exception': (0x625DD4, 0x625E3A),
    'freezing_luna_exception': (0x6298E0, 0x62991B),
    'space_fish_lair_exception': (0x62F7C0, 0x62F7FB),
    'parse_check_distance': (0xAFAF0E, 0xAFAF3B),
    'parse_second_distance': (0xAFBE5D, 0xAFBE81),
    'act_parameter_read': (0x544B50, 0x544B7B),
    'act_check_distance': (0xAFF621, 0xAFF6A1),
    'room_distance': (0x4FC970, 0x4FCAE1),
    'enemy_check': (0x4FB700, 0x4FB7E7),
    'master_active': (0x43EE30, 0x43EE58),
    'active_type_mask': (0x4A5CA0, 0x4A5CB7),
    'active_dead': (0x7A6F80, 0x7A6F92),
    'parse_direction_hp': (0xAF672E, 0xAF69D9),
    'set_direction_hp': (0xAED0FB, 0xAED4F0),
    'target_monster': (0x7AB3F0, 0x7AB438),
    'parse_trigger_slot': (0xAF6032, 0xAF6284),
    'parse_trigger_check': (0xAFBAA0, 0xAFBCB2),
    'trigger_check': (0xB002EF, 0xB00695),
    'trigger_size': (0xAF2F90, 0xAF2FBA),
    'trigger_get_set_reset': (0xAE3620, 0xAE3711),
    'trigger_control_source': (0xAEC970, 0xAECB8A),
    'trigger_count': (0xAE37F0, 0xAE3834),
    'trigger_entry': (0xAE8C00, 0xAE8C5D),
    'custom_action_slot': (0x43EED0, 0x43EF62),
    'target_apc': (0x4CD6B0, 0x4CD6E0),
    'hp_passive': (0x43EE70, 0x43EEA7),
    'hp_initial': (0x4ACEA6, 0x4ACEBB),
    'hp_character': (0x4CF2A0, 0x4CF2F0),
    'hp_assign': (0x4C3A30, 0x4C3B57),
    'collision_history_lookup': (0x4FC030, 0x4FC0AC),
    'collision_history_write': (0x4FEC00, 0x4FEC84),
    'collision_history_success': (0x4F9350, 0x4F93B0),
    'collision_pass_list': (0x4FB560, 0x4FB5A9),
    'collision_pass_insert': (0x4FC910, 0x4FC962),
    'collision_pass_remove': (0x4FBC00, 0x4FBC6A),
    'collision_clear': (0x4FEAF0, 0x4FEBF1),
    'destroy_select': (0xAFAD6F, 0xAFAD9C),
    'parse_destroy_event': (0xAFAF90, 0xAFAFEC),
    'destroy_event': (0xAE5B70, 0xAE5ED4),
    'destroy_event_control': (0xAE6BE7, 0xAE6C11),
    'attack_success_behaviors': (0xAE5900, 0xAE5B56),
    'parse_delete_appendage': (0xAF898B, 0xAF8AE9),
    'delete_appendage': (0xAF0A50, 0xAF0D0A),
    'parse_appendage': (0xAF7B9B, 0xAF7D07),
    'attribute_table': (0x92B1A0, 0x92B4C1),
    'change_status': (0xAEF38F, 0xAEF63F),
    'find_change': (0x5B1900, 0x5B1C20),
    'install_change': (0x5B5FC0, 0x5B6050),
    'expire_change': (0x578DA0, 0x578FA0),
    'parse_pull': (0xAF8468, 0xAF8511),
    'attach_pull': (0xAEFFB3, 0xAF01F2),
    'pull_timer': (0xAF3510, 0xAF3610),
    'pull_anchor': (0x5BBE90, 0x5BBF36),
    'mob_width_height_category': (0x903E15, 0x903F80),
    'category_writer': (0x8FF422, 0x8FF467),
    'pull_step': (0x5BC0A0, 0x5BC25A),
    'parse_mind_control': (0xAF85CF, 0xAF8665),
    'attach_mind_control': (0xAF05BB, 0xAF070C),
    'mind_control_constructor': (0xA65D70, 0xA65DDA),
    'mind_control_time': (0x5BEFF0, 0x5BF050),
    'mind_control_direction': (0x5BF050, 0x5BF140),
    'mind_control_effect': (0x5BF140, 0x5BF290),
    'mind_control_expiry': (0x5BF290, 0x5BF2E0),
    'appendage_initial_receiver': (0x471180, 0x4711A4),
    'appendage_base': (0x4725A0, 0x4725F0),
    'appendage_timer_init': (0x578D60, 0x578D84),
    'appendage_registered': (0x578F40, 0x5790C6),
    'appendage_timer_enable': (0x578DC0, 0x578DF3),
    'appendage_timer_event': (0x578F00, 0x578F33),
    'command_history_insert': (0xB47680, 0xB476BD),
    'parse_disease': (0xAF4DFC, 0xAF4EBA),
    'attach_disease': (0xAF2C2D, 0xAF2DC9),
    'make_host': (0xAF3750, 0xAF37D1),
    'disease_effect': (0x5B6A10, 0x5B6A55),
    'disease_hp': (0x5B6A80, 0x5B6C60),
    'disease_spread': (0x5B6D10, 0x5B7180),
    'parse_down': (0xAF6AAE, 0xAF6C05),
    'parse_hold': (0xAF6C95, 0xAF6CC5),
    'active_state': (0xAED4F0, 0xAEDA34),
    'state_table': (0xAF2EC0, 0xAF2EE4),
    'release_on_remove': (0xAE6890, 0xAE6C00),
    'release_on_action_end': (0xAE6C70, 0xAE6F18),
    'parse_force': (0xAF77DB, 0xAF7B9B),
    'bind_force': (0xAEF97B, 0xAEFC76),
    'apply_force': (0xAE3F10, 0xAE4506),
    'frame_time': (0xAE3100, 0xAE3150),
    'force_tick': (0xAE78D0, 0xAE7930),
    'gravity': (0x4C9380, 0x4C9430),
    'grab_gate': (0x4BC280, 0x4BC2DD),
    'acceleration_integer': (0x4D9B30, 0x4D9B5D),
    'force_curves': (0xBC7400, 0xBC74F0),
    'parse_damage_box': (0xAF9148, 0xAF9210),
    'set_damage_box': (0xAF145B, 0xAF1512),
    'damage_box_flag': (0x43E4A0, 0x43E4C0),
    'get_damage_box': (0x4F91C9, 0x4F9230),
    'intersect_boxes': (0x4FA046, 0x4FA0FE),
    'parse_move_collision': (0xAFB09C, 0xAFB100),
    'passive_ctor': (0x43EC39, 0x43EC53),
    'passive_defaults': (0x43D840, 0x43D89E),
    'parse_vanish': (0x900A32, 0x900A5F),
    'apply_vanish': (0x4AD85A, 0x4AD86A),
    'axis_collision': (0x520DF0, 0x520F0E),
    'test_placement': (0x4F81E0, 0x4F82D7),
    'moving_objects': (0x51C640, 0x51C6D8),
    'pass_types': (0x4FBA80, 0x4FBC00),
    'contact_relation': (0x4FC030, 0x4FC0AD),
    'move_collision': (0x4AB330, 0x4AB770),
    'collision_dispatch': (0x4F9130, 0x4F91C9),
    'collision_event': (0xAE73A0, 0xAE73F0),
    'master': (0x43ED20, 0x43ED27),
    'set_parent': (0x4AA360, 0x4AA427),
    'trigger_control': (0xAECB8A, 0xAECC73),
    'dispatch': (0xAE4FA0, 0xAE5300),
    'ani_playback_entry': (0xADE0FE, 0xADE151),
    'ani_loop_and_return': (0xADC0E4, 0xADC181),
    'damage': (0xAE5320, 0xAE581C),
    'parse_damage_checks': (0xAFBCE0, 0xAFBE3B),
    'passive_damage': (0x4AC520, 0x4AC6D4),
    'damage_dispatch': (0x4FB830, 0x4FBA73),
    'damage_attack_info': (0x43E3B0, 0x43E3B7),
    'damage_elements': (0x472480, 0x4724DC),
    'damage_has_element': (0x936650, 0x936699),
    'parse_save': (0xAFBE81, 0xAFBFD7),
    'remove_saved_target': (0x4A8780, 0x4A87BF),
    'target_default': (0xAF4C9B, 0xAF4D25),
    'attack_success': (0xAE5820, 0xAE5902),
    'parse_which': (0xAFAAD7, 0xAFAE46),
    'parse_behavior': (0xAFA744, 0xAFA8E3),
    'parse_velocity': (0xAFA63C, 0xAFA73E),
    'comparison_operator': (0xAF3C40, 0xAF3D87),
    'motion_component': (0x4083D0, 0x4083D7),
    'speed_comparison': (0x58C700, 0x58C794),
    'parse_front_index': (0xAFB21B, 0xAFB2ED),
    'front_position': (0x408680, 0x4086D4),
    'parse_types': (0xAFB3A5, 0xAFB5F9),
    'parse_append_hit': (0xAF771A, 0xAF77DB),
    'append_hit': (0xAEF7E1, 0xAEF97B),
    'contact_init': (0x46FD60, 0x46FE00),
    'contact_position': (0x46FFF0, 0x4700C9),
    'parse_get_target': (0xAFB888, 0xAFBA60),
    'which': (0xAFDFE0, 0xAFE990),
    'save_target': (0xAFE990, 0xAFED60),
    'load': (0x4A8220, 0x4A825A),
    'save': (0x4A86C0, 0x4A871F),
    'checks': (0xAFED70, 0xB00680),
    'parse_create': (0xAF5050, 0xAF53B9),
    'parse_summon_monster_teleport': (0xAF5435, 0xAF5B95),
    'parse_summon_apc': (0xAF925E, 0xAF9740),
    'create_summon_monster_teleport': (0xAEB670, 0xAEC4BF),
    'summon_apc': (0xAF16F0, 0xAF1978),
    'restore': (0xAECC73, 0xAECE83),
    'send_do_behavior': (0xAED018, 0xAED0FB),
    'destinations': (0xAFDB50, 0xAFDFC4),
    'send_33': (0xAFD450, 0xAFD72D),
    'receive_33': (0x946928, 0x946A74),
    'send_05': (0x4FD040, 0x4FD115),
    'receive_05': (0x942C54, 0x942D40),
    'state': (0x4AA9E0, 0x4AAB61),
    'send_17': (0x4A5DD0, 0x4A5E5A),
    'receive_17': (0x9459A1, 0x9459F9),
    'remove': (0x4ADA00, 0x4ADB66),
    'act_fixed_direction': (0xAF51E0, 0xAF5284),
    'act_creation_origin': (0xAEB98A, 0xAEBCBB),
    'direction_object_dispatch': (0x4A5D90, 0x4A5DC6),
    'direction_write': (0x521C80, 0x521C9F),
    'direction_default': (0x52262D, 0x52265E),
    'particle_defaults': (0x4496A0, 0x449700),
    'particle_input': (0x912CEB, 0x9130CB),
    'particle_compress': (0x93CFE0, 0x93D25C),
    'particle_decompress': (0x93CDB0, 0x93CFE0),
    'act_create_motion': (0x4FB5F0, 0x4FB6F4),
    'warning_mode1': (0x46DC73, 0x46DD38),
    'equipment_create_motion': (0x46DDA8, 0x46DEB2),
    'send_motion_15': (0x4FA610, 0x4FA8E1),
    'send_15': (0x4FA3A0, 0x4FA610),
    'receive_15': (0x944CEE, 0x9450E0),
    'warning': (0x4FAA40, 0x4FAB60),
    'warning_mode2': (0x46DD44, 0x46DDA8),
    'warning_update_motion_data': (0x6CBD60, 0x6CC0CB),
    'speed': (0xADE170, 0xADE256),
    'relative_create': (0x4FA8F0, 0x4FAA3E),
    'snow_constructor': (0x6BCA70, 0x6BCABF),
    'explosion_init': (0x6B8610, 0x6B862F),
    'explosion_update': (0x6B8940, 0x6B8A97),
    'explosion_payload': (0x6B8AC0, 0x6B91A8),
    'explosion_generators': (0x6B91C0, 0x6B938D),
    'thunder': (0x6BEEA0, 0x6BF5A5),
    'snow': (0x6BC930, 0x6BCA69),
    'meteor': (0x6BBC50, 0x6BBD91),
    'temporary_hit': (0x6BE880, 0x6BE8B3),
    'temporary_hit_data': (0x6BE9D0, 0x6BEA47),
}


def original_pvf():
    """工厂证据只使用 Citris-60 原始归档，项目安装的宽屏版由 Rust 运行探针读取。"""
    return Archive.open(load_sources()['client'] / 'Script.pvf')


def registered_constructors(pvf=None):
    """执行 610710 到首个分配后的构造器，保留共用尾跳转和第三实参。"""
    from unicorn import UC_HOOK_CODE
    from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EIP, UC_X86_REG_ESP
    from item_script_research import registry
    from reference_passive_action import PassiveActionMachine
    if pvf is None:
        pvf = original_pvf()
    if digest(pvf.data) != '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230':
        raise ValueError('被动对象工厂需要 Citris-60 原始 Script.pvf，不能使用项目修改版')
    m = PassiveActionMachine()
    records = defaultdict(list)
    index = None
    allocated = False

    def dispatch(cpu, pc, size, data):
        """隔离分配和已注册资源的可用性检查，保留比较、跳转表和栈写入。"""
        nonlocal allocated
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if pc == 0x439ea0:
            cpu.reg_write(UC_X86_REG_EAX, 1)
            cpu.reg_write(UC_X86_REG_ESP, sp+8)
            cpu.reg_write(UC_X86_REG_EIP, m.read(sp))
        elif pc == 0x401e80:
            cpu.reg_write(UC_X86_REG_EAX, m.obj + 0x15000)
            cpu.reg_write(UC_X86_REG_EIP, m.read(sp))
            allocated = True
        elif not 0x610710 <= pc < 0x61a050:
            if allocated:
                key = hex(pc)
                if pc in (0x5ef040, 0x5ef810, 0x5ef3d0):
                    key += '/' + str(m.read(sp+12))
                records[key].append(index)
            cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, dispatch)
    registered = registry(pvf, 'passiveobject/passiveobject.lst')
    for item in registered:
        index = item['id']
        allocated = False
        m.write(m.stack, m.stop, index, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x610710, m.stop, count=200)
    assert sorted(i for group in records.values() for i in group) == sorted(item['id'] for item in registered)
    assert 48059 in records['0x5ef040/1'] and 48058 in records['0x5ef3d0/0']
    return {k:sorted(v) for k,v in records.items()}


def evidence(relay):
    """散列各区间，提取工厂跳转表、构造函数、RTTI、更新和命中虚函数。"""
    raw, _, _, off = load_pe(ROOT/'raw-exe/DNF.exe')
    assert digest(raw) == EXE_HASH
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True

    def word(va):
        """按虚地址读取一个小端双字。"""
        return struct.unpack_from('<I', raw, off(va))[0]

    def instructions(va, size):
        """只反汇编当前验证区间，不扫描其他版本。"""
        return engine.disasm_lite(raw[off(va):off(va)+size], va)

    # 8FF44B、903F38 的类别表与 5BC0C0 的排除值对应。
    index = raw[off(0x5BC0C2)]
    name = raw[off(word(0xFECC90+index*4)):][:64].decode('utf-16le').split(chr(0))[0]
    assert index == 24 and name == '[fixture]'
    ranges = {}
    for name, (start, end) in RANGES.items():
        ranges[name] = dict(start=hex(start), end_exclusive=hex(end),
                            sha256=digest(raw[off(start):off(end)]),
                            calls={hex(a): o for a, _, m, o in instructions(start, end-start)
                                   if m == 'call'})
    classes = defaultdict(dict)
    for index in range(48028, 48071):
        entry = word(0x61B3B4 + 4*raw[off(0x61B414+index-48028)])
        calls = [int(o, 16) for _, _, m, o in instructions(entry, 0x50)
                 if m == 'call' and o.startswith('0x')]
        if len(calls) < 2 or calls[0] != 0x401E80:
            continue
        ctor = calls[1]
        tables = [int(o.split(', ')[1], 16) for _, _, m, o in instructions(ctor, 0x72)
                  if m == 'mov' and '[esi], 0x' in o]
        if not tables:
            continue
        table = tables[0]
        rtti = off(word(word(table-4)+12)+8)
        name = raw[rtti:rtti+100].split(b'\0')[0].decode('ascii')
        classes[name][str(index)] = dict(entry=hex(entry), ctor=hex(ctor), vtable=hex(table),
                                         update=hex(word(table+0x194)), hit=hex(word(table+0x268)))
    assert classes['.?AVCNTemporaryHit@@']['48033']['hit'] == '0x6be880'
    assert classes['.?AVCNSnowFall@@']['48049']['update'] == '0x6bc930'
    pvf = original_pvf()
    return dict(exe_sha256=EXE_HASH, pvf_sha256=digest(pvf.data),
                relay_sha256=digest(relay.read_bytes()), ranges=ranges, classes=classes,
                allocated_constructors=registered_constructors(pvf))


def main():
    """生成或逐字节校验证据，允许指定同一版本的中继文件路径。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--relay', type=Path, default=RELAY)
    args = parser.parse_args()
    report = evidence(args.relay)
    data = (json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True)+'\n').encode()
    if args.check:
        assert OUTPUT.read_bytes() == data
    else:
        OUTPUT.write_bytes(data)
    print(len(report['ranges']), 'ranges', len(report['classes']), 'classes')


if __name__ == '__main__':
    main()
