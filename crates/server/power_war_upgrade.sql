CREATE TABLE IF NOT EXISTS power_war_rounds (
    channel BIGINT PRIMARY KEY,
    starts_at BIGINT NOT NULL,
    ends_at BIGINT NOT NULL,
    phase BIGINT NOT NULL CHECK(phase BETWEEN 0 AND 2),
    winner BIGINT NOT NULL DEFAULT 0 CHECK(winner BETWEEN 0 AND 2),
    CHECK(ends_at>starts_at)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_members (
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

CREATE TABLE IF NOT EXISTS power_war_hp (
    channel BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    hp_percent BIGINT NOT NULL CHECK(hp_percent BETWEEN 0 AND 100),
    PRIMARY KEY(channel,character_id),
    FOREIGN KEY (channel,character_id) REFERENCES power_war_members (channel,character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_ranking (
    channel BIGINT PRIMARY KEY,
    winner BIGINT NOT NULL CHECK(winner BETWEEN 0 AND 2),
    first_id BIGINT NOT NULL,
    second_id BIGINT NOT NULL,
    third_id BIGINT NOT NULL,
    appearance BLOB NOT NULL
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_messages (
    channel BIGINT NOT NULL,
    place TINYINT UNSIGNED NOT NULL CHECK(place BETWEEN 1 AND 3),
    message VARCHAR(255) NOT NULL,
    PRIMARY KEY(channel, place),
    FOREIGN KEY (channel) REFERENCES power_war_ranking (channel) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_bonus (
    channel BIGINT PRIMARY KEY,
    kind TINYINT UNSIGNED NOT NULL CHECK(kind BETWEEN 0 AND 7),
    grade TINYINT UNSIGNED NOT NULL CHECK(grade BETWEEN 1 AND 4)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS character_power (
    character_id BIGINT PRIMARY KEY,
    points BIGINT NOT NULL DEFAULT 0 CHECK(points>=0),
    rejoin_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_guild_ranks (
    channel BIGINT NOT NULL,
    guild_id BIGINT NOT NULL,
    place TINYINT UNSIGNED NOT NULL CHECK(place BETWEEN 1 AND 100),
    PRIMARY KEY(channel,guild_id),
    FOREIGN KEY (channel) REFERENCES power_war_ranking (channel) ON DELETE CASCADE,
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS power_war_ghosts (
    character_id BIGINT PRIMARY KEY,
    channel BIGINT NOT NULL,
    revive_at BIGINT NOT NULL,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (channel) REFERENCES power_war_rounds (channel) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS character_power_status (
    character_id BIGINT PRIMARY KEY,
    banned_until BIGINT NOT NULL DEFAULT 0,
    points_day BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;
