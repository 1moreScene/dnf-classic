-- 旧角色没有可信的最后离线时刻，在实际进出频道时才登记，重复执行不改动已有时间。
CREATE TABLE IF NOT EXISTS character_presence (
    character_id BIGINT PRIMARY KEY,
    login_at BIGINT NOT NULL DEFAULT 0,
    logout_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;
