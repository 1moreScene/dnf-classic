CREATE TABLE IF NOT EXISTS character_friends (
    character_id BIGINT NOT NULL,
    friend_id BIGINT NOT NULL,
    PRIMARY KEY(character_id,friend_id),
    CHECK(character_id<>friend_id),
    INDEX friends_by_target(friend_id),
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (friend_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS account_blacklist (
    account_id BIGINT NOT NULL,
    target_character BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY(account_id,target_character),
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE,
    FOREIGN KEY (target_character) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS character_blacklist_reputation (
    character_id BIGINT PRIMARY KEY,
    black_point BIGINT NOT NULL DEFAULT 0,
    offset_point BIGINT NOT NULL DEFAULT 0,
    problem_child_time BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;
