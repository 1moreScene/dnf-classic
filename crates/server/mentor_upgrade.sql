CREATE TABLE IF NOT EXISTS mentor_activity (
    character_id BIGINT PRIMARY KEY,
    registered_at BIGINT NOT NULL DEFAULT 0,
    deleted_at BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS mentor_relations (
    student_id BIGINT PRIMARY KEY,
    mentor_id BIGINT NOT NULL,
    experience BIGINT NOT NULL DEFAULT 0 CHECK(experience BETWEEN 0 AND 2147483647),
    joined_at BIGINT NOT NULL DEFAULT (UNIX_TIMESTAMP()),
    CHECK(student_id<>mentor_id),
    INDEX mentor_relations_parent(mentor_id),
    FOREIGN KEY (student_id) REFERENCES characters (character_id) ON DELETE CASCADE,
    FOREIGN KEY (mentor_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS mentor_contributions (
    student_id BIGINT PRIMARY KEY,
    mentor_id BIGINT NOT NULL,
    gold BIGINT NOT NULL DEFAULT 0 CHECK(gold BETWEEN 0 AND 2147483647),
    fatigue BIGINT NOT NULL DEFAULT 0 CHECK(fatigue BETWEEN 0 AND 2147483647),
    FOREIGN KEY (student_id) REFERENCES mentor_relations (student_id) ON DELETE CASCADE,
    FOREIGN KEY (mentor_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS mentor_daily_fatigue (
    character_id BIGINT PRIMARY KEY,
    day BIGINT NOT NULL,
    amount BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (character_id) REFERENCES characters (character_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS mentor_account_fatigue (
    account_id BIGINT PRIMARY KEY,
    day BIGINT NOT NULL,
    amount BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (account_id) REFERENCES accounts (account_id) ON DELETE CASCADE
) ENGINE=InnoDB;
