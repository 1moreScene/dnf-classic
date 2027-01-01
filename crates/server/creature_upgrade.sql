-- 已有 MySQL 角色库在停服后执行一次，保留所有原实例和绑定任务。
ALTER TABLE character_creatures ADD COLUMN name VARCHAR(30) NOT NULL DEFAULT '';
CREATE TABLE IF NOT EXISTS creature_feed_effects (
    creature_uid BIGINT PRIMARY KEY,
    item_id BIGINT NOT NULL,
    expires_at_ms BIGINT NOT NULL,
    cooldown_until_ms BIGINT NOT NULL,
    charge_rate BIGINT NOT NULL,
    FOREIGN KEY (creature_uid) REFERENCES character_creatures (creature_uid) ON DELETE CASCADE
) ENGINE=InnoDB;
