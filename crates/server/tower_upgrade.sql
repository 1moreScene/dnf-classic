CREATE TABLE IF NOT EXISTS tower_records (
    character_id BIGINT NOT NULL,
    dungeon BIGINT NOT NULL,
    floor BIGINT NOT NULL,
    milliseconds BIGINT NOT NULL,
    PRIMARY KEY(character_id,dungeon),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS tower_reward_runs (
    run BIGINT PRIMARY KEY AUTO_INCREMENT,
    character_id BIGINT NOT NULL,
    dungeon BIGINT NOT NULL,
    awarded BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS character_daily_items (
    character_id BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    refresh_day BIGINT NOT NULL,
    PRIMARY KEY(character_id,item_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;
