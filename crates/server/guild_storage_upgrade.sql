CREATE TABLE IF NOT EXISTS guild_storage (
    guild_id BIGINT PRIMARY KEY,
    stage BIGINT NOT NULL DEFAULT 0 CHECK(stage BETWEEN 0 AND 5),
    gold BIGINT NOT NULL DEFAULT 0 CHECK(gold BETWEEN 0 AND 4294967295),
    revision BIGINT NOT NULL DEFAULT 0 CHECK(revision BETWEEN 0 AND 4294967295),
    FOREIGN KEY (guild_id) REFERENCES guilds (guild_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS guild_storage_items (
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

CREATE TABLE IF NOT EXISTS guild_storage_log (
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
