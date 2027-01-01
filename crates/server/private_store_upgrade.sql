-- 个人商店非营业时只留待恢复的寄售实例。停服升级后，启动时在同一事务退回邮件。
CREATE TABLE IF NOT EXISTS private_store_items (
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
