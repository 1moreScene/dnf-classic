-- 已有三列 guild_members 的版本 3 旧库仅执行一次。零表示旧记录没有可考的入会时刻。
ALTER TABLE guild_members
    ADD COLUMN joined_at BIGINT NOT NULL DEFAULT 0 INVISIBLE,
    ADD COLUMN memo VARCHAR(20) NOT NULL DEFAULT '' INVISIBLE;
