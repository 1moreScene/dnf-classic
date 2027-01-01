CREATE TABLE schema_version (
    version BIGINT NOT NULL
) ENGINE=InnoDB;

CREATE TABLE accounts (
    account_id BIGINT PRIMARY KEY AUTO_INCREMENT,
    account_name VARCHAR(255) NOT NULL UNIQUE,
    password TEXT NOT NULL,
    gm_enabled BIGINT NOT NULL DEFAULT 0 CHECK(gm_enabled IN (0,1))
) ENGINE=InnoDB;

CREATE TABLE account_currency (
    account_id BIGINT PRIMARY KEY,
    cera BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE characters (
    character_id BIGINT PRIMARY KEY AUTO_INCREMENT,
    account_id BIGINT NOT NULL,
    slot_index BIGINT NOT NULL CONSTRAINT characters_slot_capacity CHECK(slot_index BETWEEN 0 AND 19),
    name VARCHAR(255) NOT NULL UNIQUE,
    job BIGINT NOT NULL CHECK(job BETWEEN 0 AND 5),
    level BIGINT NOT NULL DEFAULT 1,
    grow_type BIGINT NOT NULL DEFAULT 0,
    pvp_grade BIGINT NOT NULL DEFAULT 0,
    tutorial_completed BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL DEFAULT (UNIX_TIMESTAMP()),
    used_fatigue BIGINT NOT NULL DEFAULT 0,
    max_fatigue BIGINT NOT NULL DEFAULT 156,
    cumulative_fatigue BIGINT NOT NULL DEFAULT 0,
    fatigue_day BIGINT NOT NULL DEFAULT 0,
    fatigue_buff BIGINT NOT NULL DEFAULT 0,
    pvp_exp BIGINT NOT NULL DEFAULT 0 CHECK(pvp_exp BETWEEN 0 AND 2147483647),
    UNIQUE(account_id,slot_index),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id)
) ENGINE=InnoDB;

CREATE TABLE character_presence (
    character_id BIGINT PRIMARY KEY,
    login_at BIGINT NOT NULL DEFAULT 0,
    logout_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE mentor_activity (
    character_id BIGINT PRIMARY KEY,
    registered_at BIGINT NOT NULL DEFAULT 0,
    deleted_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE mentor_relations (
    student_id BIGINT PRIMARY KEY,
    mentor_id BIGINT NOT NULL,
    experience BIGINT NOT NULL DEFAULT 0 CHECK(experience BETWEEN 0 AND 2147483647),
    joined_at BIGINT NOT NULL DEFAULT (UNIX_TIMESTAMP()),
    CHECK(student_id<>mentor_id),
    INDEX mentor_relations_parent(mentor_id),
    FOREIGN KEY (student_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (mentor_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE mentor_contributions (
    student_id BIGINT PRIMARY KEY,
    mentor_id BIGINT NOT NULL,
    gold BIGINT NOT NULL DEFAULT 0 CHECK(gold BETWEEN 0 AND 2147483647),
    fatigue BIGINT NOT NULL DEFAULT 0 CHECK(fatigue BETWEEN 0 AND 2147483647),
    FOREIGN KEY (student_id) REFERENCES mentor_relations (student_id) ON DELETE CASCADE,
    FOREIGN KEY (mentor_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE mentor_daily_fatigue (
    character_id BIGINT PRIMARY KEY,
    day BIGINT NOT NULL,
    amount BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE mentor_account_fatigue (
    account_id BIGINT PRIMARY KEY,
    day BIGINT NOT NULL,
    amount BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_friends (
    character_id BIGINT NOT NULL,
    friend_id BIGINT NOT NULL,
    PRIMARY KEY(character_id,friend_id),
    CHECK(character_id<>friend_id),
    INDEX friends_by_target(friend_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (friend_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE account_blacklist (
    account_id BIGINT NOT NULL,
    target_character BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY(account_id,target_character),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE,
    FOREIGN KEY (target_character) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_blacklist_reputation (
    character_id BIGINT PRIMARY KEY,
    black_point BIGINT NOT NULL DEFAULT 0,
    offset_point BIGINT NOT NULL DEFAULT 0,
    problem_child_time BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE game_options (
    account_id BIGINT PRIMARY KEY,
    settings BLOB CHECK(length(settings)=84),
    `keys` BLOB CHECK(length(`keys`)=130),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE tower_records (
    character_id BIGINT NOT NULL,
    dungeon BIGINT NOT NULL,
    floor BIGINT NOT NULL,
    milliseconds BIGINT NOT NULL,
    PRIMARY KEY(character_id,dungeon),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE tower_reward_runs (
    run BIGINT PRIMARY KEY AUTO_INCREMENT,
    character_id BIGINT NOT NULL,
    dungeon BIGINT NOT NULL,
    awarded BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE dungeon_permissions (
    character_id BIGINT NOT NULL,
    dungeon_id BIGINT NOT NULL,
    difficulty BIGINT NOT NULL,
    PRIMARY KEY(character_id,dungeon_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_entry_usage (
    character_id BIGINT NOT NULL,
    entry_group BIGINT NOT NULL CHECK(entry_group>0),
    game_day BIGINT NOT NULL,
    used_count BIGINT NOT NULL CHECK(used_count>=0),
    PRIMARY KEY(character_id,entry_group),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_completed_quests (
    character_id BIGINT NOT NULL,
    quest_id BIGINT NOT NULL,
    PRIMARY KEY(character_id,quest_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_timed_items (
    character_id BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    kind BIGINT NOT NULL,
    group_id BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    PRIMARY KEY(character_id,item_id,kind),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_expert_giveups (
    character_id BIGINT PRIMARY KEY,
    count BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_expert_jobs (
    character_id BIGINT PRIMARY KEY,
    job BIGINT NOT NULL,
    experience BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_disjoint_machines (
    character_id BIGINT PRIMARY KEY,
    level BIGINT NOT NULL,
    endurance BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES character_expert_jobs (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_expert_recipes (
    character_id BIGINT NOT NULL,
    recipe BIGINT NOT NULL,
    PRIMARY KEY(character_id,recipe),
    FOREIGN KEY (character_id) REFERENCES character_expert_jobs (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guilds (
    guild_id BIGINT PRIMARY KEY AUTO_INCREMENT,
    name VARCHAR(255) UNIQUE NOT NULL
) ENGINE=InnoDB;

CREATE TABLE guild_state (
    guild_id BIGINT PRIMARY KEY,
    master BIGINT NOT NULL,
    level BIGINT NOT NULL DEFAULT 0,
    experience BIGINT NOT NULL DEFAULT 0,
    skill_points BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (master) REFERENCES characters (character_id),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_power (
    guild_id BIGINT PRIMARY KEY,
    power BIGINT NOT NULL DEFAULT 0 CHECK(power BETWEEN 0 AND 4),
    points BIGINT NOT NULL DEFAULT 0 CHECK(points>=0),
    seceded_at BIGINT,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_rounds (
    channel BIGINT PRIMARY KEY,
    starts_at BIGINT NOT NULL,
    ends_at BIGINT NOT NULL,
    phase BIGINT NOT NULL CHECK(phase BETWEEN 0 AND 2),
    winner BIGINT NOT NULL DEFAULT 0 CHECK(winner BETWEEN 0 AND 2),
    CHECK(ends_at>starts_at)
) ENGINE=InnoDB;

CREATE TABLE power_war_members (
    channel BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    guild_id BIGINT NOT NULL,
    side BIGINT NOT NULL CHECK(side IN (1,2)),
    kills BIGINT NOT NULL DEFAULT 0 CHECK(kills>=0),
    streak BIGINT NOT NULL DEFAULT 0 CHECK(streak>=0),
    PRIMARY KEY(channel,character_id),
    FOREIGN KEY (channel) REFERENCES power_war_rounds (channel) ON DELETE CASCADE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_hp (
    channel BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    hp_percent BIGINT NOT NULL CHECK(hp_percent BETWEEN 0 AND 100),
    PRIMARY KEY(channel,character_id),
    FOREIGN KEY (channel,character_id) REFERENCES power_war_members (channel,character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_ranking (
    channel BIGINT PRIMARY KEY,
    winner BIGINT NOT NULL CHECK(winner BETWEEN 0 AND 2),
    first_id BIGINT NOT NULL,
    second_id BIGINT NOT NULL,
    third_id BIGINT NOT NULL,
    appearance BLOB NOT NULL
) ENGINE=InnoDB;

CREATE TABLE power_war_messages (
    channel BIGINT NOT NULL,
    place TINYINT UNSIGNED NOT NULL CHECK(place BETWEEN 1 AND 3),
    message VARCHAR(255) NOT NULL,
    PRIMARY KEY(channel, place),
    FOREIGN KEY (channel) REFERENCES power_war_ranking (channel) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_bonus (
    channel BIGINT PRIMARY KEY,
    kind TINYINT UNSIGNED NOT NULL CHECK(kind BETWEEN 0 AND 7),
    grade TINYINT UNSIGNED NOT NULL CHECK(grade BETWEEN 1 AND 4)
) ENGINE=InnoDB;

CREATE TABLE character_power (
    character_id BIGINT PRIMARY KEY,
    points BIGINT NOT NULL DEFAULT 0 CHECK(points>=0),
    rejoin_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_guild_ranks (
    channel BIGINT NOT NULL,
    guild_id BIGINT NOT NULL,
    place TINYINT UNSIGNED NOT NULL CHECK(place BETWEEN 1 AND 100),
    PRIMARY KEY(channel,guild_id),
    FOREIGN KEY (channel) REFERENCES power_war_ranking (channel) ON DELETE CASCADE,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE power_war_ghosts (
    character_id BIGINT PRIMARY KEY,
    channel BIGINT NOT NULL,
    revive_at BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (channel) REFERENCES power_war_rounds (channel) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_power_status (
    character_id BIGINT PRIMARY KEY,
    banned_until BIGINT NOT NULL DEFAULT 0,
    points_day BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_agit (
    guild_id BIGINT PRIMARY KEY,
    stage BIGINT NOT NULL CHECK(stage>0),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_storage (
    guild_id BIGINT PRIMARY KEY,
    stage BIGINT NOT NULL DEFAULT 0 CHECK(stage BETWEEN 0 AND 5),
    gold BIGINT NOT NULL DEFAULT 0 CHECK(gold BETWEEN 0 AND 4294967295),
    revision BIGINT NOT NULL DEFAULT 0 CHECK(revision BETWEEN 0 AND 4294967295),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_storage_items (
    guild_id BIGINT NOT NULL,
    slot BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    additional BIGINT NOT NULL,
    attribute BIGINT NOT NULL,
    durability BIGINT NOT NULL,
    sealed BIGINT NOT NULL,
    enchant BIGINT NOT NULL,
    enhance_type BIGINT NOT NULL,
    enhance_value BIGINT NOT NULL,
    avatar_sockets BLOB NOT NULL,
    expires_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY(guild_id,slot),
    FOREIGN KEY (guild_id) REFERENCES guild_storage (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_storage_log (
    guild_id BIGINT NOT NULL,
    revision BIGINT NOT NULL,
    recorded_at BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    name VARCHAR(255) NOT NULL,
    deposit BIGINT NOT NULL CHECK(deposit IN (0,1)),
    item_id BIGINT NOT NULL,
    amount BIGINT NOT NULL CHECK(amount>0),
    PRIMARY KEY(guild_id,revision),
    FOREIGN KEY (guild_id) REFERENCES guild_storage (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_members (
    character_id BIGINT PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    grade BIGINT NOT NULL CHECK(grade BETWEEN 0 AND 4),
    joined_at BIGINT NOT NULL DEFAULT 0 INVISIBLE,
    memo VARCHAR(20) NOT NULL DEFAULT '' INVISIBLE,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_messages (
    guild_id BIGINT PRIMARY KEY,
    message TEXT NOT NULL,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE guild_skills (
    guild_id BIGINT NOT NULL,
    skill_id BIGINT NOT NULL,
    skill_level BIGINT NOT NULL,
    PRIMARY KEY(guild_id,skill_id),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_guild_run (
    character_id BIGINT PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    experience BIGINT NOT NULL,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_quests (
    character_id BIGINT NOT NULL,
    quest_id BIGINT NOT NULL,
    progress BIGINT NOT NULL,
    PRIMARY KEY(character_id,quest_id),
    rowid BIGINT NOT NULL AUTO_INCREMENT INVISIBLE UNIQUE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    INDEX quest_order (character_id,rowid)
) ENGINE=InnoDB;

CREATE TABLE character_daily_refresh (
    character_id BIGINT PRIMARY KEY,
    quest_day BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_daily_items (
    character_id BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    refresh_day BIGINT NOT NULL,
    PRIMARY KEY(character_id,item_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_creatures (
    creature_uid BIGINT PRIMARY KEY AUTO_INCREMENT,
    character_id BIGINT NOT NULL,
    item_key BIGINT NOT NULL,
    experience BIGINT NOT NULL,
    level BIGINT NOT NULL,
    stomach DOUBLE NOT NULL,
    name VARCHAR(30) NOT NULL DEFAULT '',
    no_charge BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE creature_feed_effects (
    creature_uid BIGINT PRIMARY KEY,
    item_id BIGINT NOT NULL,
    expires_at_ms BIGINT NOT NULL,
    cooldown_until_ms BIGINT NOT NULL,
    charge_rate BIGINT NOT NULL,
    FOREIGN KEY (creature_uid) REFERENCES character_creatures (creature_uid) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE creature_quests (
    character_id BIGINT NOT NULL,
    quest_id BIGINT NOT NULL,
    creature_uid BIGINT NOT NULL,
    PRIMARY KEY(character_id,quest_id),
    FOREIGN KEY (character_id,quest_id) REFERENCES character_quests (character_id,quest_id) ON DELETE CASCADE,
    FOREIGN KEY (creature_uid) REFERENCES character_creatures (creature_uid) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE account_premiums (
    account_id BIGINT NOT NULL,
    service_id BIGINT NOT NULL CHECK(service_id BETWEEN 1 AND 256),
    expires_at BIGINT NOT NULL CHECK(expires_at>=0),
    PRIMARY KEY(account_id,service_id),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_premium_effects (
    character_id BIGINT NOT NULL,
    service_id BIGINT NOT NULL,
    active BIGINT NOT NULL CHECK(active IN (0,1)),
    PRIMARY KEY(character_id,service_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_mail (
    id BIGINT PRIMARY KEY AUTO_INCREMENT,
    character_id BIGINT NOT NULL,
    sender TEXT NOT NULL,
    body TEXT NOT NULL,
    gold BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    additional BIGINT NOT NULL,
    attribute BIGINT NOT NULL,
    durability BIGINT NOT NULL,
    sealed BIGINT NOT NULL,
    enchant BIGINT NOT NULL,
    enhance_type BIGINT NOT NULL,
    enhance_value BIGINT NOT NULL,
    avatar_sockets BLOB NOT NULL,
    created_at BIGINT NOT NULL DEFAULT (UNIX_TIMESTAMP()),
    claimed BIGINT NOT NULL DEFAULT 0,
    is_read BIGINT NOT NULL DEFAULT 0,
    kept BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    INDEX mail_owner (character_id,id),
    INDEX mail_deadline (character_id,created_at)
) ENGINE=InnoDB;

CREATE TABLE auction_escrow (
    id BIGINT PRIMARY KEY AUTO_INCREMENT,
    seller BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    closed BIGINT NOT NULL DEFAULT 0 CHECK(closed IN (0,1)),
    space BIGINT NOT NULL,
    slot BIGINT NOT NULL,
    item BIGINT NOT NULL,
    count BIGINT NOT NULL CHECK(count>0),
    durability BIGINT NOT NULL,
    enhance_type BIGINT NOT NULL,
    enhance_value BIGINT NOT NULL,
    sealed BIGINT NOT NULL,
    attr BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    creature_uid BIGINT NOT NULL DEFAULT 0 CHECK(creature_uid=0),
    bid BIGINT NOT NULL CHECK(bid>0),
    buyout BIGINT NOT NULL CHECK(buyout>0),
    avatar_sockets BLOB NOT NULL,
    quality_seed BIGINT NOT NULL,
    enchant_card BIGINT NOT NULL,
    deadline BIGINT NOT NULL,
    bidder BIGINT NOT NULL DEFAULT 0,
    highest_bid BIGINT NOT NULL DEFAULT 0,
    revision BIGINT NOT NULL DEFAULT 0,
    fee_percent BIGINT NOT NULL CHECK(fee_percent IN (3,5)),
    settlement BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (seller) REFERENCES characters (character_id) ON DELETE CASCADE,
    INDEX auction_due (closed,deadline,id),
    INDEX auction_item_due (closed,expires_at,id),
    INDEX auction_seller (seller,closed,id),
    INDEX auction_bidder (bidder,closed,id),
    INDEX auction_average (item,settlement,attr)
) ENGINE=InnoDB;

CREATE TABLE auction_mail (
    mail_id BIGINT PRIMARY KEY,
    expires_at BIGINT NOT NULL,
    FOREIGN KEY (mail_id) REFERENCES character_mail (id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE account_cash_purchase_limits (
    account_id BIGINT NOT NULL,
    limit_group BIGINT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (CAST(CURRENT_TIMESTAMP AS CHAR)),
    PRIMARY KEY(account_id,limit_group),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE cash_gifts (
    mail_id BIGINT PRIMARY KEY,
    expires_at BIGINT NOT NULL,
    FOREIGN KEY (mail_id) REFERENCES character_mail (id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_npc_favor (
    character_id BIGINT NOT NULL,
    npc_id BIGINT NOT NULL,
    favor BIGINT NOT NULL,
    gift_day BIGINT NOT NULL DEFAULT -1,
    gift_count BIGINT NOT NULL DEFAULT 0,
    version BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY(character_id,npc_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE npc_mood (
    npc_id BIGINT PRIMARY KEY,
    cycle_index BIGINT NOT NULL,
    deadline BIGINT NOT NULL
) ENGINE=InnoDB;

CREATE TABLE character_tutorial_modules (
    character_id BIGINT NOT NULL,
    module BIGINT NOT NULL CHECK(module BETWEEN 0 AND 65),
    PRIMARY KEY(character_id,module),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE pvp_record (
    character_id BIGINT PRIMARY KEY,
    wins BIGINT NOT NULL DEFAULT 0,
    losses BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE dnf_event_log (
    event_type BIGINT PRIMARY KEY CHECK(event_type BETWEEN 1 AND 65535 AND event_type<>9),parameter1 BIGINT NOT NULL DEFAULT -1 CHECK(parameter1 BETWEEN -1 AND 65535),parameter2 BIGINT NOT NULL DEFAULT 0 CHECK(parameter2 BETWEEN 0 AND 65535),
    start_time BIGINT NOT NULL DEFAULT 0 CHECK(start_time>=0),
    end_time BIGINT NOT NULL DEFAULT 0 CHECK(end_time>=0)
) ENGINE=InnoDB;

CREATE TABLE character_permanent_items (
    character_id BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    effect BIGINT NOT NULL,
    amount BIGINT NOT NULL CHECK(amount>0),
    used_count BIGINT NOT NULL CHECK(used_count>0),
    PRIMARY KEY(character_id,item_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE gm_repeat_rewards (
    character_id BIGINT NOT NULL,
    quest_id BIGINT NOT NULL,
    PRIMARY KEY(character_id,quest_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_lethe (
    character_id BIGINT PRIMARY KEY,
    job BIGINT NOT NULL,
    grow_type BIGINT NOT NULL,
    level BIGINT NOT NULL,
    sp BIGINT NOT NULL,
    permanent_sp BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE lethe_skills (
    character_id BIGINT,
    skill_id BIGINT,
    level BIGINT,
    slot_index BIGINT,
    PRIMARY KEY(character_id,skill_id),
    FOREIGN KEY (character_id) REFERENCES character_lethe (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE lethe_costs (
    character_id BIGINT,
    skill_id BIGINT,
    skill_level BIGINT,
    required_level BIGINT,
    sp_cost BIGINT,
    PRIMARY KEY(character_id,skill_id,skill_level),
    FOREIGN KEY (character_id) REFERENCES character_lethe (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_pending_returns (
    character_id BIGINT,
    item_id BIGINT,
    additional BIGINT,
    attribute BIGINT,
    durability BIGINT,
    sealed BIGINT,
    enchant BIGINT,
    enhance_type BIGINT,
    enhance_value BIGINT,
    avatar_sockets BLOB,
    look BIGINT,
    acquired_at BIGINT,
    expires_at BIGINT,
    unlock_at BIGINT,
    rowid BIGINT NOT NULL AUTO_INCREMENT INVISIBLE UNIQUE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_area (
    character_id BIGINT PRIMARY KEY,
    town BIGINT NOT NULL,
    area BIGINT NOT NULL,
    x BIGINT NOT NULL,
    y BIGINT NOT NULL,
    direction BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_progress (
    character_id BIGINT PRIMARY KEY,
    experience BIGINT NOT NULL DEFAULT 0,
    gold BIGINT NOT NULL DEFAULT 0,
    revival_coins BIGINT NOT NULL DEFAULT 0,
    win_points BIGINT NOT NULL DEFAULT 0,
    skill_points BIGINT NOT NULL DEFAULT 0,
    stamina BIGINT NOT NULL DEFAULT 100,
    cargo_capacity BIGINT NOT NULL DEFAULT 8,
    sp_awarded_level BIGINT NOT NULL DEFAULT 0,
    stamina_updated_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_items (
    character_id BIGINT NOT NULL,
    space BIGINT NOT NULL,
    slot BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    additional BIGINT NOT NULL DEFAULT 1,
    attribute BIGINT NOT NULL DEFAULT 0,
    durability BIGINT NOT NULL DEFAULT 0,
    sealed BIGINT NOT NULL DEFAULT 0,
    enchant BIGINT NOT NULL DEFAULT 0,
    enhance_type BIGINT NOT NULL DEFAULT 0,
    enhance_value BIGINT NOT NULL DEFAULT 0,
    avatar_sockets BLOB NOT NULL DEFAULT (X''),
    look BIGINT NOT NULL DEFAULT 0,
    acquired_at BIGINT NOT NULL DEFAULT 0,
    expires_at BIGINT NOT NULL DEFAULT 0,
    creature_uid BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY(character_id,space,slot),
    rowid BIGINT NOT NULL AUTO_INCREMENT INVISIBLE UNIQUE,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    INDEX item_deadline (character_id,expires_at)
) ENGINE=InnoDB;

CREATE TABLE private_store_items (
    -- 个人商店非营业时只留待恢复的寄售实例。停服升级后，启动时在同一事务退回邮件。
    character_id BIGINT NOT NULL,
    store_slot BIGINT NOT NULL,
    price BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    additional BIGINT NOT NULL,
    attribute BIGINT NOT NULL,
    durability BIGINT NOT NULL,
    sealed BIGINT NOT NULL,
    enchant BIGINT NOT NULL,
    enhance_type BIGINT NOT NULL,
    enhance_value BIGINT NOT NULL,
    avatar_sockets BLOB NOT NULL,
    expires_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY(character_id,store_slot),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_skills (
    character_id BIGINT NOT NULL,
    skill_id BIGINT NOT NULL,
    level BIGINT NOT NULL,
    PRIMARY KEY(character_id,skill_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_skill_slots (
    character_id BIGINT NOT NULL,
    skill_id BIGINT NOT NULL,
    slot_index BIGINT NOT NULL,
    PRIMARY KEY(character_id,skill_id),
    UNIQUE(character_id,slot_index),
    FOREIGN KEY (character_id,skill_id) REFERENCES character_skills (character_id,skill_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_item_locks (
    character_id BIGINT NOT NULL,
    item_space BIGINT NOT NULL,
    slot_index BIGINT NOT NULL,
    unlock_at BIGINT NOT NULL CHECK(unlock_at>=0),
    PRIMARY KEY(character_id,item_space,slot_index),
    FOREIGN KEY (character_id,item_space,slot_index) REFERENCES character_items (character_id,space,slot) ON UPDATE CASCADE ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE quest_letters (
    mail_id BIGINT PRIMARY KEY,
    quest_id BIGINT NOT NULL,
    title TEXT NOT NULL,
    attachment BIGINT NOT NULL,
    amount BIGINT NOT NULL,
    FOREIGN KEY (mail_id) REFERENCES character_mail (id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE character_premium_skills (
    character_id BIGINT NOT NULL,
    skill_id BIGINT NOT NULL,
    skill_level BIGINT NOT NULL,
    required_level BIGINT NOT NULL,
    sp_cost BIGINT NOT NULL,
    PRIMARY KEY(character_id,skill_id,skill_level),
    FOREIGN KEY (character_id,skill_id) REFERENCES character_skills (character_id,skill_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TRIGGER item_acquired BEFORE INSERT ON character_items FOR EACH ROW
SET NEW.acquired_at = IF(NEW.acquired_at=0, UNIX_TIMESTAMP(), NEW.acquired_at);

CREATE TRIGGER protect_locked_item_delete BEFORE DELETE ON character_items FOR EACH ROW
BEGIN
    IF (OLD.expires_at=0 OR OLD.expires_at>UNIX_TIMESTAMP())
        AND EXISTS(SELECT 1 FROM characters WHERE character_id=OLD.character_id)
        AND EXISTS(SELECT 1 FROM character_item_locks WHERE character_id=OLD.character_id
            AND item_space=OLD.space AND slot_index=OLD.slot AND (unlock_at=0 OR unlock_at>UNIX_TIMESTAMP())) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='item is locked';
    END IF;
END;

CREATE TRIGGER protect_locked_item_update BEFORE UPDATE ON character_items FOR EACH ROW
BEGIN
    IF (NEW.character_id<>OLD.character_id OR NEW.item_id<>OLD.item_id OR NEW.additional<>OLD.additional
            OR NEW.enhance_type<>OLD.enhance_type OR NEW.enhance_value<>OLD.enhance_value
            OR NEW.attribute<>OLD.attribute OR NEW.enchant<>OLD.enchant OR NEW.avatar_sockets<>OLD.avatar_sockets
            OR (NEW.sealed<>OLD.sealed AND NOT(OLD.sealed=1 AND NEW.sealed=0 AND NEW.space=3))
            OR (NEW.space<>OLD.space AND NOT ((OLD.space=0 AND NEW.space=2) OR (OLD.space=2 AND NEW.space=0)
                OR (OLD.space IN (0,1,7) AND NEW.space=3) OR (OLD.space=3 AND NEW.space IN (0,1,7)))))
        AND EXISTS(SELECT 1 FROM character_item_locks WHERE character_id=OLD.character_id
            AND item_space=OLD.space AND slot_index=OLD.slot AND (unlock_at=0 OR unlock_at>UNIX_TIMESTAMP())) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='item is locked';
    END IF;
END;
