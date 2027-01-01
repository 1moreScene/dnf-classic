-- 仅用于含旧 address 列的版本 3 存档。保留公会编号、名称、自增序列和全部外键。
ALTER TABLE guilds DROP COLUMN address;
