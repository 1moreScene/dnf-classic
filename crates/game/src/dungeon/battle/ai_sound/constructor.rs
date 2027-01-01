//! 由 tools/monster_audio.py 读取 Citris-60 的 7C22C0 构造链生成。
//! 注释为原版字符串压栈地址。空槽、被派生类覆盖的名称及未启动的计时器不发声。
use super::{Slots, EMPTY};

/// 同一原生类可对应多个模板，只有完整声音配置一致才共用一个分支。
#[rustfmt::skip]
pub(super) fn for_id(id: u16) -> &'static Slots {
    match id {
        // 846F5D、846F7B、846F99、84810F、84812D、84814B、84A0BB、84A0D9、84A0F7、84B60A、84B628、84B646、84C8F6、84C914、84C932、84DC1F、84DC3D、84DC5B、84E3AA、84E3C8、84E3E6、8503C6、8503E4、850402、851A76、851A94、851AB2、852FBF、852FDD、852FFB
        1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 23 | 24 | 25 | 60 | 61 | 63 | 64 | 65 | 900 | 907 | 1021 | 1100 | 40001 | 40002 | 40003 | 40004 | 41001 | 41002 | 41003 | 42001 | 43001 | 43002 | 50003 | 50004 | 50062 | 55001 | 55002 | 55022 | 60005 => &Slots {
            entry: Some("R_GOBLIN_TALK"),
            damage: Some("R_GOBLIN_DMG"),
            die: Some("R_GOBLIN_DIE"),
            ..EMPTY
        },
        // 83DBDE、83DBFC、83DC1A、83E860、83E87E、83E89C、83F16F、83F18D、83F1AB、842450、84246E、84248C、8460ED、84610B、846129
        11 | 12 | 13 | 14 | 15 | 16 | 908 | 10001 | 50002 => &Slots {
            entry: Some("R_TAU_TALK"),
            damage: Some("R_TAU_DMG"),
            die: Some("TAU_DIE"),
            ..EMPTY
        },
        // 844BF0、844C0E、844C2C
        17 => &Slots {
            entry: Some("R_TAU_TALK"),
            damage: Some("R_HYPER_TAU_DMG"),
            die: Some("R_HYPER_TAU_DIE"),
            ..EMPTY
        },
        // 83AC1F、83AC3D、83AC5B、83AC79
        21 | 3014 | 50024 | 60104 => &Slots {
            damage: Some("R_KERA_DMG"),
            die: Some("R_KERA_DIE"),
            attack: Some("R_KERA_ATK"),
            appear: Some("SOR_APPEAR"),
            ..EMPTY
        },
        // 83D1FF、83D21D、83D23B、83D259
        22 | 3013 | 50023 => &Slots {
            damage: Some("R_VINO_DMG"),
            die: Some("R_VINO_DIE"),
            attack: Some("R_VINO_ATK"),
            appear: Some("SOR_APPEAR"),
            ..EMPTY
        },
        // 806634、806652、806670
        31 | 32 | 33 | 34 | 35 | 77 | 3001 | 50008 | 61123 | 61124 | 61140 => &Slots {
            damage: Some("GOLEM_DMG"),
            die: Some("GOLEM_DIE"),
            appear: Some("R_GOLEM_AMB"),
            ..EMPTY
        },
        // 7FC540、7FC55E、7FC727
        37 | 38 | 39 | 40 | 50006 | 50094 | 56109 => &Slots {
            damage: Some("DOLL_DMG"),
            die: Some("DOLL_DIE"),
            ambient: Some("R_DOLL_AMB"),
            ..EMPTY
        },
        // 803150、80316E、80318C、8031E6
        50 | 51 | 52 | 50005 | 60110 => &Slots {
            damage: Some("FLYDRAGON_DMG"),
            die: Some("FLYDRAGON_DIE"),
            attack: Some("FLYDRAGON_HIT"),
            ambient: Some("FLYDRAGON_CRY"),
            ..EMPTY
        },
        // 8035FA、803618、803636
        53 => &Slots {
            damage: Some("FLYDRAGON_DMG"),
            die: Some("FDRG_DIE"),
            attack: Some("FLYDRAGON_HIT"),
            ..EMPTY
        },
        // 7FDAB6、7FDAD4、7FDAF2
        70 | 71 | 72 | 50007 | 55023 => &Slots {
            damage: Some("DRAGONMAN_DMG"),
            die: Some("DRAGONMAN_DIE"),
            appear: Some("DRAGONMAN_FIND"),
            ..EMPTY
        },
        // 81002B、810049、810067、810298、810446、810563、817E6B、817E89、817EA7
        80 | 81 | 82 | 83 | 84 | 700 | 701 | 702 | 704 | 705 | 711 | 901 | 50063 | 50064 | 50065 | 50067 | 50068 | 60108 => &Slots {
            damage: Some("AMOR_HIT"),
            wake: Some("R_EXPELLER_ALIVE"),
            pursuit: Some("R_EXPELLER_AMB_LOOP"),
            ..EMPTY
        },
        // 81D305、81D323、81D341、81D35F
        200 | 201 | 202 | 906 | 3015 | 10004 | 41004 | 42002 | 42003 | 43003 | 55014 => &Slots {
            damage: Some("HUNTER_DMG"),
            die: Some("HUNTER_DIE"),
            attack: Some("HUNTER_ATK"),
            appear: Some("HUNTER_FIND"),
            ..EMPTY
        },
        // 838BBB、838BD9、838BF7、838C15
        210 | 211 | 212 | 50001 | 50033 | 50501 | 55003 | 55011 | 60114 => &Slots {
            damage: Some("ZOMBIE_DMG"),
            die: Some("ZOMBIE_DIE"),
            attack: Some("ZOMBIE_ATK"),
            appear: Some("ZOMBIE_FIND"),
            ..EMPTY
        },
        // 816341、81635F、81637D、81639B
        220 | 221 | 222 | 55028 => &Slots {
            damage: Some("SFISH_DMG"),
            die: Some("SFISH_DIE"),
            attack: Some("SFISH_BITE"),
            appear: Some("SFISH_FIND"),
            ..EMPTY
        },
        // 82ED38
        250 | 251 | 252 | 253 | 60100 => &Slots {
            die: Some("ZGM_DIE"),
            ..EMPTY
        },
        // 82337D、82339B、8233B9、8233D7、835016、835034、835052、835070
        260 | 261 | 262 | 263 | 264 | 265 | 266 | 1040 | 1041 | 1042 | 50009 | 50010 | 50011 | 50012 | 55008 | 55024 | 56414 | 56415 | 56416 | 56417 | 60102 | 61433 | 61434 => &Slots {
            damage: Some("BELIEVER_DMG"),
            die: Some("BELIEVER_DIE"),
            attack: Some("KNIFE_HIT"),
            appear: Some("BELIEVER_FIND"),
            ..EMPTY
        },
        // 832271
        270 | 271 | 272 | 273 | 41005 | 42004 => &Slots {
            die: Some("DRGCANNON_BREAK"),
            ..EMPTY
        },
        // 7E8641、7E865F、7E867D、7E869B
        400 | 401 | 402 | 403 | 404 | 405 | 406 | 407 | 408 | 409 | 3016 | 3017 | 50034 => &Slots {
            damage: Some("R_GHOUL_DMG"),
            die: Some("R_GHOUL_DIE"),
            attack: Some("R_GHOUL_ATK"),
            appear: Some("R_GHOUL"),
            ..EMPTY
        },
        // 7F62FA、7F6318、7F6336、7F6354
        410 | 411 | 1091 | 50077 | 50509 => &Slots {
            damage: Some("R_WRAITH_DMG"),
            die: Some("R_WRAITH_DIE"),
            attack: Some("WRAITH_ATK"),
            appear: Some("R_WRAITH"),
            ..EMPTY
        },
        // 7DD500、7DD51E、7DD53C、7DD55A、7DD5A9
        413 | 760 | 761 | 762 | 50030 | 50031 | 50032 | 60105 | 60106 | 60107 => &Slots {
            damage: Some("R_GIANT_DMG"),
            die: Some("R_GIANT_DIE"),
            attack: Some("R_GIANT_ATK"),
            appear: Some("R_GIANT_ROAR"),
            ambient: Some("R_GOLEM_AMB"),
            ..EMPTY
        },
        // 7F0D7B、7F0D99、7F0DB7、7F0DD5
        420 | 3012 => &Slots {
            damage: Some("R_SPIDER_DMG"),
            die: Some("SPIDER_DIE"),
            attack: Some("R_SPIDER_ATK"),
            appear: Some("R_SPIDER"),
            ..EMPTY
        },
        // 7F0E3C、7F0E5A、7F0E78、7F0E96
        421 | 1092 | 10002 => &Slots {
            damage: Some("R_SPIDER_DMG"),
            die: Some("PSPIDER_DIE"),
            attack: Some("R_SPIDER_ATK"),
            appear: Some("R_PSPIDER"),
            ..EMPTY
        },
        // 7F0EFA、7F0F18、7F0F36、7F0F54
        422 | 55027 => &Slots {
            damage: Some("R_KSPIDER_DMG"),
            die: Some("KSPIDER_DIE"),
            attack: Some("KSPIDER_ATK"),
            appear: Some("R_KSPIDER"),
            ..EMPTY
        },
        // 81B0F1、81B10F
        500 | 501 | 502 => &Slots {
            damage: Some("R_DENDROID_DMG"),
            die: Some("DENDROID_DIE"),
            ..EMPTY
        },
        // 82A61E、82A63C
        600 | 1022 | 50078 | 50502 | 55018 | 60006 | 60103 => &Slots {
            damage: Some("WATERSOUL_DMG"),
            die: Some("WATERSOUL_DIE"),
            ..EMPTY
        },
        // 82A83E、82A85C、82AA9E、82AABC
        601 | 610 | 50069 | 50507 | 55020 | 60007 | 60112 => &Slots {
            damage: Some("FIRESOUL_DMG"),
            die: Some("FIRESOUL_DIE"),
            ..EMPTY
        },
        // 82ACFE、82AD1C
        602 | 50098 | 55019 | 60008 | 60113 => &Slots {
            damage: Some("DARKSOUL_DMG"),
            die: Some("DARKSOUL_DIE"),
            ..EMPTY
        },
        // 82AFCE、82AFEC
        603 | 55017 | 60009 | 60115 => &Slots {
            damage: Some("LIGHTSOUL_DIE"),
            die: Some("LIGHTSOUL_DMG"),
            ..EMPTY
        },
        // 8004A6、8004C4、8004E2、80050E
        750 | 751 | 752 | 55021 => &Slots {
            damage: Some("EVIL_DMG"),
            die: Some("EVIL_SHOUT"),
            appear: Some("EVIL_SHOUT"),
            ambient: Some("EYE_WRIGGLE"),
            ..EMPTY
        },
        // 83C5F6、83C614、83C632、83C650
        902 => &Slots {
            damage: Some("R_LUIS_DMG"),
            die: Some("R_LUIS_DIE"),
            attack: Some("R_LUIS_ATK"),
            appear: Some("SOR_APPEAR"),
            ..EMPTY
        },
        // 7F3D6B、7F3D89
        904 => &Slots {
            damage: Some("R_ECHEVERRA_DMG"),
            die: Some("ECHEVERRA_DIE"),
            ..EMPTY
        },
        // 7D912A、7D9148、7D9166、7D9184、7D91A2、7DBE53、7DBE71、7DBE8F、7DBEAD、7DBECB
        1000 | 1006 | 1094 | 10003 | 55004 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_CEMETARY_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_CEMETARY_SKELETON_ATK"),
            appear: Some("R_CEMETARY_SKELETON"),
            ..EMPTY
        },
        // 7D912A、7D9166、7D92BD、7D92DB、7D92F9
        1001 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_CEMETARY_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_STONE_SKELETON_ATK"),
            appear: Some("R_STONE_SKELETON"),
            ..EMPTY
        },
        // 7E4F2B、7E4F49、7E4F67、7E4F85
        1010 => &Slots {
            damage: Some("R_DEATH_DRAGON_DMG"),
            die: Some("DEATH_DRAGON_DIE"),
            attack: Some("R_DEATH_DRAGON_ATK"),
            appear: Some("DEATH_DRAGON"),
            ..EMPTY
        },
        // 866895、8668B3、8668D1、8668EF
        1012 | 55009 => &Slots {
            damage: Some("R_BANTU_DMG"),
            die: Some("R_BANTU_DIE"),
            attack: Some("R_BANTU_ATK"),
            appear: Some("R_BANTU_AMB"),
            ..EMPTY
        },
        // 8614C1、8614DF、8614FD、86151B
        1013 | 55010 => &Slots {
            damage: Some("R_AMAZONES_DMG"),
            die: Some("AMAZONES_DIE"),
            attack: Some("R_AMAZONES_ATK"),
            appear: Some("R_AMAZONES"),
            ..EMPTY
        },
        // 862F4F、862F6D、862F8B、8668D1
        1014 => &Slots {
            damage: Some("R_LOOGER_DMG"),
            die: Some("R_LOOGER_DIE "),
            attack: Some("R_BANTU_ATK"),
            appear: Some("R_LOOGER"),
            ..EMPTY
        },
        // 86C585、86C5A3、86C5C1、86C5DF、86C621
        1016 | 1017 | 10000 | 50086 | 60111 => &Slots {
            damage: Some("R_ICETIGER_DMG"),
            die: Some("ICETIGER_DIE"),
            attack: Some("R_ICETIGER_ATK"),
            appear: Some("R_ICETIGER"),
            ..EMPTY
        },
        // 8695A9、8695C7、8695E5
        1030 => &Slots {
            damage: Some("COLDBOY_DMG"),
            die: Some("COLDBOY_DIE"),
            attack: Some("COLDBOY_ATK"),
            ..EMPTY
        },
        // 86DF81、86DF9F、86DFBD、86DFDB
        1031 => &Slots {
            damage: Some("R_CHEAPTOY_DMG"),
            die: Some("R_CHEAPTOY_DIE"),
            attack: Some("R_CHEAPTOY_ATK"),
            appear: Some("R_CHEAPTOY"),
            ..EMPTY
        },
        // 86DF21、86DF3F、86DF5D
        1032 => &Slots {
            damage: Some("R_NORMALTOY_DMG"),
            die: Some("R_NORMALTOY_DIE"),
            appear: Some("R_NORMALTOY"),
            ..EMPTY
        },
        // 86E001、86E01F、86E03D
        1033 | 55005 => &Slots {
            damage: Some("R_EXPENTOY_DMG"),
            die: Some("EXPENTOY_DIE"),
            appear: Some("EXPENTOY"),
            ..EMPTY
        },
        // 8220C4、8220E2、822100
        1038 => &Slots {
            damage: Some("BELIEVER_DMG"),
            die: Some("BELIEVER_DIE"),
            appear: Some("BELIEVER_FIND"),
            ..EMPTY
        },
        // 82404F、82406D、82408B、8240A9
        1043 => &Slots {
            damage: Some("R_B_RELIGION_DMG"),
            die: Some("B_RELIGION_DIE"),
            attack: Some("R_KATANAA_HIT"),
            appear: Some("B_RELIGION_01"),
            ..EMPTY
        },
        // 872C38
        1060 | 1061 => &Slots {
            create: Some("SUCCUBUS_01"),
            ..EMPTY
        },
        // 87AFC6
        1069 => &Slots {
            appear: Some("R_MAD_THIEF_MEET"),
            ..EMPTY
        },
        // 87B10A、87B128、87B146
        1070 => &Slots {
            damage: Some("R_THIEF_HIT"),
            die: Some("R_THIEF_DIE"),
            appear: Some("R_THIEF_MEET"),
            ..EMPTY
        },
        // 87B007、87B025、87B043
        1071 => &Slots {
            damage: Some("R_WTHIEF_HIT"),
            die: Some("WTHIEF_DIE"),
            appear: Some("R_WTHIEF_MEET"),
            ..EMPTY
        },
        // 87D8B4、87D8D2、87D8F0、87D90E
        1072 | 55012 => &Slots {
            damage: Some("R_MYOJIN_HIT"),
            die: Some("MYOJIN_DIE"),
            attack: Some("R_THIEF_KNIFE_HIT"),
            appear: Some("R_MYOJIN_MEET"),
            ..EMPTY
        },
        // 875516、875534、875552、8756C4
        1073 | 1074 | 1075 | 1076 | 55006 => &Slots {
            damage: Some("R_DOG_DMG"),
            die: Some("R_DOG_DIE"),
            appear: Some("R_DOG_MEET"),
            create: Some("DOG_MINDCONTROL"),
            ..EMPTY
        },
        // 877561、87757F、87759D、8775BB
        1077 | 1078 | 1096 => &Slots {
            damage: Some("R_PETER_HIT"),
            die: Some("PETER_DIE"),
            attack: Some("R_PIPE_ATK"),
            appear: Some("PETER_MEET"),
            ..EMPTY
        },
        // 873AB5、873AD3
        1079 | 1097 | 1101 => &Slots {
            damage: Some("R_MOUSE_HIT"),
            die: Some("MOUSE_DIE"),
            ..EMPTY
        },
        // 7E9935、7E9953、7E9971
        1081 => &Slots {
            damage: Some("R_B_HEADLESS_DMG"),
            die: Some("R_B_HEADLESS_DIE"),
            appear: Some("R_B_HEADLESS_AMB"),
            ..EMPTY
        },
        // 87612F、87614D、87616B、876189
        1082 => &Slots {
            damage: Some("R_STATUE_HIT"),
            die: Some("STATUE_CRASH"),
            attack: Some("STATUE_ATK"),
            appear: Some("STATUE_MEET"),
            ..EMPTY
        },
        // 7EB9A8、7EB9C6
        1083 => &Slots {
            attack: Some("LARVA_ATK"),
            appear: Some("R_LARVA"),
            ..EMPTY
        },
        // 7EE4B9
        1084 => &Slots {
            appear: Some("R_IMAGO"),
            ..EMPTY
        },
        // 7EE4B9、7EE537
        1085 => &Slots {
            appear: Some("R_IMAGO"),
            create: Some("R_B_IMAGO"),
            ..EMPTY
        },
        // 7E0B3B、7E0B59、7E0B77
        1086 => &Slots {
            damage: Some("R_ATI_DMG"),
            die: Some("ATI_DIE"),
            appear: Some("ATI_MEET"),
            ..EMPTY
        },
        // 7DFA81、7DFA9F、7DFABD、7DFADB
        1087 | 55016 => &Slots {
            damage: Some("R_B_ROBBER_DMG"),
            die: Some("B_ROBBER_DIE"),
            attack: Some("R_B_ROBBER_ATK"),
            appear: Some("ROBBER_MEET"),
            ..EMPTY
        },
        // 7DF9C1、7DF9DF、7DF9FD
        1088 | 55015 => &Slots {
            die: Some("R_ROBBER_DIE"),
            attack: Some("R_ROBBER_ATK"),
            appear: Some("ROBBER_MEET"),
            ..EMPTY
        },
        // 7D912A、7D9628、7D9646、7D9664、7D9682
        1090 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_SKEL_DMG"),
            die: Some("R_SKEL_DIE"),
            attack: Some("R_SKEL_ATK"),
            appear: Some("SKEL_MEET"),
            ..EMPTY
        },
        // 874728、874746
        1093 => &Slots {
            die: Some("DOOR_CRASH"),
            appear: Some("R_DOOR_VOICE"),
            ..EMPTY
        },
        // 7E136B、7E1389、7E13A7、7E13EB、7E1409、7E1427
        1095 | 1098 | 55013 => &Slots {
            damage: Some("R_JACO_DMG"),
            die: Some("R_JACO_DIE"),
            appear: Some("JACO_MEET"),
            ..EMPTY
        },
        // 809141、80915F
        3000 => &Slots {
            damage: Some("R_ZIEG_DMG"),
            die: Some("ZIEG_DIE_VOICE"),
            ..EMPTY
        },
        // 820AAA、820AC8
        3002 => &Slots {
            damage: Some("LOTUS_DMG"),
            appear: Some("LOTUS_LAUGH"),
            ..EMPTY
        },
        // 7D73A1
        3010 | 3011 => &Slots {
            damage: Some("BUNKER_HIT"),
            ..EMPTY
        },
        // 85439B、8543B9、8543D7、85C5A6、85C5C4、85C5E2、85E2BF、85E2DD、85E2FB、85F31B、85F339、85F357
        5001 | 5002 | 5003 | 5004 | 50000 => &Slots {
            entry: Some("R_FOX_TALK"),
            damage: Some("R_FOX_DMG"),
            die: Some("FOX_DIE"),
            ..EMPTY
        },
        // 855F5B、855F79、855F97
        5005 => &Slots {
            entry: Some("R_FOX_TALK"),
            damage: Some("R_BLOODGARU_DMG"),
            die: Some("FOX_DIE"),
            ..EMPTY
        },
        // 84A0BB、84A0F7、84AD2A
        5006 | 50070 | 60101 => &Slots {
            entry: Some("R_GOBLIN_TALK"),
            damage: Some("R_SUICIDAL_GOBLIN_DMG"),
            die: Some("R_GOBLIN_DIE"),
            ..EMPTY
        },
        // 858720、85873E、85875C
        5007 => &Slots {
            entry: Some("R_FOX_TALK"),
            damage: Some("R_WHIM_CIEL_DMG"),
            die: Some("FOX_DIE"),
            ..EMPTY
        },
        // 810185、8101A3、8101C1、8101DF
        50066 | 60109 => &Slots {
            damage: Some("R_DEFEN_GUARD_DMG"),
            die: Some("R_DEFEN_GUARD_DIE"),
            wake: Some("R_DEFEN_GUARD_ALIVE"),
            pursuit: Some("R_DEFEN_GUARD_AMB"),
            ..EMPTY
        },
        // 840BFE、840C1C、840C3A
        50071 => &Slots {
            entry: Some("R_TAU_TALK"),
            damage: Some("R_CAPTAIN_TAU_DMG"),
            die: Some("TAU_DIE"),
            ..EMPTY
        },
        // 85A92F、85A94D、85A96B
        50072 => &Slots {
            entry: Some("R_FOX_TALK"),
            damage: Some("R_HEARTNECK_DMG"),
            die: Some("FOX_DIE"),
            ..EMPTY
        },
        // 7D912A、7D9346、7D9364、7D9382、7D93A0
        50073 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_CEMETARY_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_CEMETARY_SKELETON_ATK"),
            appear: Some("HYDE_SKELETON"),
            ..EMPTY
        },
        // 7D912A、7D93F6、7D9414、7D9432、7D9450
        50074 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_CEMETARY_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_CEMETARY_SKELETON_ATK"),
            appear: Some("SZAK_SKELETON"),
            ..EMPTY
        },
        // 7D912A、7D94C0、7D94DE、7D94FC、7D951A
        50075 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_STONE_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_STONE_SKELETON_ATK"),
            appear: Some("ZAKASIYA_SKELETON"),
            ..EMPTY
        },
        // 7D912A、7D9576、7D9594、7D95B2、7D95D0
        50076 => &Slots {
            entry: Some("R_SKELETON"),
            damage: Some("R_STONE_SKELETON_DMG"),
            die: Some("R_SKELETON_DIE"),
            attack: Some("R_STONE_SKELETON_ATK"),
            appear: Some("CULAD_SKELETON"),
            ..EMPTY
        },
        // 8616C1、8616DF、8616FD、86171B、862DF9、862E17、862E35、862E53
        50079 | 50085 | 50088 | 50089 | 50503 => &Slots {
            damage: Some("R_LABINA_DMG"),
            die: Some("R_LABINA_DIE"),
            attack: Some("R_LABINA_ATK"),
            appear: Some("R_LABINA"),
            ..EMPTY
        },
        // 86B0AC、86B0CA、86B0E8
        50080 => &Slots {
            damage: Some("HIDDEN_A_DMG"),
            die: Some("HIDDEN_A_DIE"),
            attack: Some("HIDDEN_A_ATK"),
            ..EMPTY
        },
        // 86B2DB、86B2F9、86B317
        50081 | 50504 => &Slots {
            damage: Some("HIDDEN_B_DMG"),
            die: Some("HIDDEN_B_DIE"),
            attack: Some("HIDDEN_B_ATK"),
            ..EMPTY
        },
        // 86B341、86B35F、86B37D
        50082 => &Slots {
            damage: Some("HIDDEN_C_DMG"),
            die: Some("HIDDEN_C_DIE"),
            attack: Some("HIDDEN_C_ATK"),
            ..EMPTY
        },
        // 86B3A1、86B3BF、86B3DD
        50083 | 50508 => &Slots {
            damage: Some("HIDDEN_D_DMG"),
            die: Some("HIDDEN_D_DIE"),
            attack: Some("HIDDEN_D_ATK"),
            ..EMPTY
        },
        // 878EE4、878F02、878F20、878F3E
        50084 | 50505 => &Slots {
            damage: Some("R_HAKUDO_HIT"),
            die: Some("HAKUDO_DIE"),
            attack: Some("R_THIEF_KNIFE_HIT"),
            appear: Some("HAKUDO_MEET"),
            ..EMPTY
        },
        // 87B18D、87B1AB、87B1C9
        50087 => &Slots {
            damage: Some("R_SHAKI_HIT"),
            die: Some("SHAKI_DIE"),
            appear: Some("R_SHAKI_MEET"),
            ..EMPTY
        },
        // 7E2593、7E25B1、7E25CF、7EA6E1、7EA6FF、7EA71D
        50090 | 50096 | 55026 => &Slots {
            damage: Some("R_DINGO_DMG"),
            die: Some("R_DINGO_DIE"),
            appear: Some("DINGO_01"),
            ..EMPTY
        },
        // 7E2611、7E262F、7E264D
        50091 => &Slots {
            damage: Some("R_HUMFRI_DMG"),
            die: Some("R_HUMFRI_DIE"),
            appear: Some("HUMFRI_01"),
            ..EMPTY
        },
        // 87B231、87B24F、87B26D
        50092 | 50506 => &Slots {
            damage: Some("R_SUE_DMG"),
            die: Some("R_SUE_DIE"),
            appear: Some("R_SHU"),
            ..EMPTY
        },
        // 87B2D6、87B2F4、87B312
        50093 => &Slots {
            damage: Some("R_ROCKSHA_DMG"),
            die: Some("ROCKSHA_DIE"),
            appear: Some("R_ROCKSHA"),
            ..EMPTY
        },
        // 81D305、81D323、81D341、81E129
        50095 => &Slots {
            damage: Some("HUNTER_DMG"),
            die: Some("HUNTER_DIE"),
            attack: Some("AUPPER_HIT"),
            appear: Some("HUNTER_FIND"),
            ..EMPTY
        },
        // 7D0152
        60018 | 60041 => &Slots {
            damage: Some("R_TEMPESTER_DMG"),
            ..EMPTY
        },
        // 860ADC、860AFA
        60030 => &Slots {
            die: Some("R_BIRD_CRY_F"),
            appear: Some("R_BIRD_CRY_E"),
            ..EMPTY
        },
        _ => &EMPTY,
    }
}
