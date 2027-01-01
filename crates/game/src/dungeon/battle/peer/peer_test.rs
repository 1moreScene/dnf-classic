//! 组队战斗的测试登记与分组，保留原有按完整名称运行的入口。
use super::*;
mod candidate_test;
#[path = "tests/attack_cancel_test.rs"]
mod attack_cancel;
#[path = "tests/zepplin_test.rs"]
mod zepplin_test;
#[path = "tests/zepplin_hover_test.rs"]
mod zepplin_hover;
#[path = "tests/zepplin_unload_test.rs"]
mod zepplin_unload_test;
#[path = "tests/zepplin_cannon_test.rs"]
mod zepplin_cannon_test;
use dnf_protocol::dungeon::{MapCreateInfo, StartMap};
#[path = "tests/champion_combat_test.rs"]
mod champion_combat;
#[path = "tests/status_projection_test.rs"]
mod status_projection;
#[path = "tests/priest_awakening_test.rs"]
mod priest_awakening;
#[path = "tests/will_driver_test.rs"]
mod will_driver;
#[path = "tests/exorcist_field_test.rs"]
mod exorcist_field;
#[path = "tests/exorcist_magic_test.rs"]
mod exorcist_magic;
#[path = "tests/charnak_test.rs"]
mod charnak;
#[path = "tests/charnak_slots_test.rs"]
mod charnak_slots;
#[path = "tests/jungle_lugaru_test.rs"]
mod jungle_lugaru;
#[path = "tests/purgatory_test.rs"]
mod purgatory;
#[path = "tests/temple_catapult_test.rs"]
mod temple_catapult;
#[path = "tests/spine_test.rs"]
mod spine;
#[path = "tests/spine_jungle_test.rs"]
mod spine_jungle;
#[path = "tests/spine_natural_test.rs"]
mod spine_natural;
#[path = "tests/temple_spirits_test.rs"]
mod temple_spirits;
#[path = "tests/pvp_field_test.rs"]
mod pvp_field;
#[path = "tests/device_death_test.rs"]
mod device_death;
#[path = "tests/come_in_test.rs"]
mod come_in;
#[path = "tests/screaming_cave_test.rs"]
mod screaming_cave;
#[path = "tests/epidemic_rasa_test.rs"]
mod epidemic_rasa;
#[path = "tests/dark_moon_test.rs"]
mod dark_moon;
#[path = "tests/ghost_step_test.rs"]
mod ghost_step;
#[path = "tests/blache_test.rs"]
mod blache;
#[path = "tests/ghost_drive_test.rs"]
mod ghost_drive;
#[path = "tests/stun_test.rs"]
mod stun;
#[path = "tests/status_reaction_test.rs"]
mod status_reaction;
#[path = "tests/stand_alone_wave_test.rs"]
mod stand_alone_wave_tests;
#[path = "tests/object_pass_list_test.rs"]
mod object_pass_list;
#[path = "tests/vilmark_test.rs"]
mod vilmark;
#[path = "tests/hell_party_test.rs"]
mod hell_party;
#[path = "tests/city_hall_test.rs"]
mod city_hall;
#[path = "tests/last_actions_test.rs"]
mod last_actions;
#[path = "tests/scasa_test.rs"]
mod scasa;
#[path = "tests/ridge_test.rs"]
mod ridge_test;
#[path = "tests/ice_palace_test.rs"]
mod ice_palace;
#[path = "tests/drake_test.rs"]
mod drake;
#[path = "tests/native_behavior_test.rs"]
mod native_behavior;
#[path = "tests/monster_object_contact_test.rs"]
mod monster_object_contact;
#[path = "tests/monster_object_afterlife_test.rs"]
mod monster_object_afterlife;
#[path = "tests/monster_scale_test.rs"]
mod monster_scale;
#[path = "tests/monster_frame_audio_test.rs"]
mod monster_frame_audio;
#[path = "tests/monster_sound_test.rs"]
mod monster_sound;
#[path = "tests/hakudo_test.rs"]
mod hakudo;
#[path = "tests/monster_audit_test.rs"]
mod monster_audit;
#[path = "tests/piper_landing_test.rs"]
mod piper_landing;
#[path = "tests/spine_lotus_test.rs"]
mod spine_lotus;
#[path = "tests/fortress_ai_test.rs"]
mod fortress_ai;
#[path = "tests/grozni_test.rs"]
mod grozni;
#[path = "tests/odesa_test.rs"]
mod odesa;
#[path = "tests/antberr_test.rs"]
mod antberr;

#[path = "tests/gent_outer_test.rs"]
mod gent_outer;
#[path = "tests/kagel_bomb_test.rs"]
mod kagel_bomb;
#[path = "tests/throw_item_test.rs"]
mod throw_item;
#[path = "tests/goblin_cannon_test.rs"]
mod goblin_cannon;
#[path = "tests/bentinck_burn_test.rs"]
mod bentinck_burn;
#[path = "tests/goblin_trap_test.rs"]
mod goblin_trap;
#[path = "tests/spirit_hunter_test.rs"]
mod spirit_hunter;
#[path = "tests/statue_grenade_test.rs"]
mod statue_grenade;
#[path = "tests/gent_east_test.rs"]
mod gent_east;
#[path = "tests/gunner_ordnance_test.rs"]
mod gunner_ordnance;
#[path = "tests/launcher_satellite_test.rs"]
mod launcher_satellite;
#[path = "tests/priest_area_test.rs"]
mod priest_area;
#[path = "tests/launcher_laser_test.rs"]
mod launcher_laser;
#[path = "tests/launcher_heavy_test.rs"]
mod launcher_heavy;
#[path = "tests/at_mechanic_air_test.rs"]
mod at_mechanic_air;
#[path = "tests/at_mechanic_hit_test.rs"]
mod at_mechanic_hit;
#[path = "../../../../../../tests/skill_architecture/skills/game_test.rs"]
mod skills_test;
#[path = "tests/mechanic_awakening_test.rs"]
mod mechanic_awakening;
#[path = "tests/mechanic_ground_test.rs"]
mod mechanic_ground;
#[path = "tests/mechanic_air_test.rs"]
mod mechanic_air;
#[path = "tests/at_launcher_test.rs"]
mod at_launcher;
#[path = "tests/gunner_ammo_test.rs"]
mod gunner_ammo;
#[path = "tests/at_spitfire_test.rs"]
mod at_spitfire;
#[path = "tests/at_ranger_dance_test.rs"]
mod at_ranger_dance;
#[path = "tests/at_ranger_twin_party_test.rs"]
mod at_ranger_twin_party;
#[path = "tests/at_ranger_crisis_test.rs"]
mod at_ranger_crisis;
#[path = "tests/gent_south_test.rs"]
mod gent_south;
#[path = "tests/gbl_laboratory_test.rs"]
mod gbl_laboratory;
#[path = "tests/gbl_hatchery_test.rs"]
mod gbl_hatchery;
#[path = "tests/gbl_branch_test.rs"]
mod gbl_branch;
#[path = "tests/gbl_natural_test.rs"]
mod gbl_natural;
#[path = "tests/get_up_waves_test.rs"]
mod get_up_waves;
#[path = "tests/act_runtime_test.rs"]
mod act_runtime;
#[path = "tests/underfoot_test.rs"]
mod underfoot;
#[path = "tests/expeller_test.rs"]
mod expeller;
#[path = "tests/floating_castle_test.rs"]
mod floating_castle;
#[path = "tests/night_vision_test.rs"]
mod night_vision;
#[path = "tests/young_spider_test.rs"]
mod young_spider;
#[path = "tests/cold_boy_test.rs"]
mod cold_boy;
#[path = "tests/fighter_test.rs"]
mod fighter;
#[path = "tests/fighter_striker_test.rs"]
mod fighter_striker;
#[path = "tests/charnak_goblin_alert_test.rs"]
mod charnak_goblin_alert;
#[path = "tests/rebirth_zealot_test.rs"]
mod rebirth_zealot;
#[path = "tests/temple_starfish_test.rs"]
mod temple_starfish;
#[path = "tests/spine_starfish_test.rs"]
mod spine_starfish;
#[path = "tests/purgatory_zombie_test.rs"]
mod purgatory_zombie;
#[path = "tests/jungle_hunter_test.rs"]
mod jungle_hunter;
#[path = "tests/purgatory_hunter_test.rs"]
mod purgatory_hunter;
#[path = "tests/revival_actors_test.rs"]
mod revival_actors;
#[path = "tests/noirpera_test.rs"]
mod noirpera;
#[path = "tests/noirpera_vapor_peer_test.rs"]
mod noirpera_vapor_peer;
#[path = "tests/noirpera_apc_objects_test.rs"]
mod noirpera_apc_objects;
#[path = "tests/overgrowth_test.rs"]
mod overgrowth;
#[path = "tests/darksteel_test.rs"]
mod darksteel;
#[path = "tests/doll_test.rs"]
mod doll;
#[path = "tests/skill_effect_test.rs"]
mod skill_effect_test;
#[path = "tests/mage_summons_test.rs"]
mod mage_summons;
#[path = "tests/battle_mage_chaser_test.rs"]
mod battle_mage_chaser;
#[path = "tests/battle_mage_teana_test.rs"]
mod battle_mage_teana;
#[path = "tests/summoner_support_test.rs"]
mod summoner_support;
#[path = "tests/summoner_test.rs"]
mod summoner;
#[path = "tests/witch_potions_test.rs"]
mod witch_potions;
#[path = "tests/witch_enhanced_test.rs"]
mod witch_enhanced;
#[path = "tests/witch_broom_test.rs"]
mod witch_broom;
#[path = "tests/witch_fusion_test.rs"]
mod witch_fusion;
#[path = "tests/witch_devices_test.rs"]
mod witch_devices;
#[path = "tests/summoner_monsters_test.rs"]
mod summoner_monsters;
#[path = "tests/summoner_contract_test.rs"]
mod summoner_contract;
#[path = "tests/mage_magic_test.rs"]
mod mage_magic;
#[path = "tests/mage_dark_test.rs"]
mod mage_dark;
#[path = "tests/mage_melee_test.rs"]
mod mage_melee;
#[path = "tests/battle_mage_test.rs"]
mod battle_mage;
#[path = "tests/doll_master_test.rs"]
mod doll_master;
#[path = "tests/golem_test.rs"]
mod golem;
#[path = "tests/sky_dragon_test.rs"]
mod sky_dragon;
#[path = "tests/jol_test.rs"]
mod jol;
#[path = "tests/palace_test.rs"]
mod palace;
#[path = "tests/temple_test.rs"]
mod temple;
#[path = "tests/jungle_test.rs"]
mod jungle;
#[path = "tests/jungle_plants_test.rs"]
mod jungle_plants;
#[path = "tests/bloodhell_test.rs"]
mod bloodhell;
#[path = "tests/asura_runtime_test.rs"]
mod asura_runtime;
#[path = "tests/reflect_guard_test.rs"]
mod reflect_guard;
#[path = "tests/wave_area_test.rs"]
mod wave_area;
#[path = "tests/fighter_suplex_test.rs"]
mod fighter_suplex;
#[path = "tests/priest_physical_test.rs"]
mod priest_physical;
#[path = "tests/smasher_dash_test.rs"]
mod smasher_dash_test;
#[path = "tests/exorcist_test.rs"]
mod exorcist;
#[path = "tests/monk_apparition_test.rs"]
mod monk_apparition;
#[path = "tests/exorcist_mastery_test.rs"]
mod exorcist_mastery;
#[path = "tests/ranger_awakening_test.rs"]
mod ranger_awakening;
#[path = "tests/ranger_rapid_test.rs"]
mod ranger_rapid;
#[path = "tests/ranger_hawk_test.rs"]
mod ranger_hawk;
#[path = "tests/fighter_grappler_test.rs"]
mod fighter_grappler;
#[path = "tests/fighter_brawler_grab_test.rs"]
mod fighter_brawler_grab;
#[path = "tests/fighter_brawler_buffs_test.rs"]
mod fighter_brawler_buffs;
#[path = "tests/fighter_brawler_strikes_test.rs"]
mod fighter_brawler_strikes;
#[path = "tests/fighter_brawler_venom_test.rs"]
mod fighter_brawler_venom;
#[path = "tests/fighter_nen_guard_test.rs"]
mod fighter_nen_guard;
include!("battle_monster_test.rs");
include!("battle_support_test.rs");
include!("battle_contacts_test.rs");
include!("battle_swordman_test.rs");
include!("battle_equipment_test.rs");
include!("battle_summons_test.rs");
include!("battle_ownership_test.rs");
include!("battle_goblin_test.rs");
#[path = "tests/kinol_speech_test.rs"]
mod kinol_speech;
