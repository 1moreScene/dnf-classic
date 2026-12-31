/// 以同一基准种子和双席输入时刻产生每帧的公共随机起点。此处不读取怪物、按键或碰撞结果。
pub(super) fn start_frame(player: &mut PlayerCharacter) -> Result<()> {
    use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, room_random};
    use std::io::Write;
    let ms = tick()?;
    let seed = room_random(INITIAL_GLOBAL_RANDOM_SEED, ms.try_into()?, 0);
    let mut rng = player.runtime.damage.random.borrow_mut();
    let path = std::path::PathBuf::from(std::env::var_os("DNF_H_TICK").unwrap());
    let log = path.with_file_name(format!("frames-{}.tsv", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    writeln!(f, "{}\t{:p}\t{}\t{}", ms, &*rng, rng.seed, seed)?;
    rng.seed = seed;
    Ok(())
}
