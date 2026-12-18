//! 输出索引中每项任务的结构数据，供独立 Python 脚本逐项核对。
use dnf_pvf::{Archive, KeyMaterial, quest::QuestDefinition};
/// 读取本地客户端原始 PVF，遇到任何缺失索引或格式错误均返回失败。
fn main() -> anyhow::Result<()> {
    let archive = Archive::open("dnf-client/Script.pvf", &KeyMaterial::default())?;
    let table = dnf_pvf::quest::Quest::catalog(&archive)?;
    eprintln!("NPC {}", table.len());
    let audit = std::env::args().any(|arg| arg == "--missing");
    for (id, q) in QuestDefinition::catalog(&archive)? {
        if audit {
            if q.exposed != Some(false) && q.event != Some(true) && !table.contains_key(&id) {
                println!("{id} {:?} {:?} {:?}", q.kind, q.reward_type, q.data);
            }
            continue;
        }
        let _objective =
            dnf_pvf::quest::Objective::read(&q).map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
        println!(
            "{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            id,
            q.grade.unwrap() as u8,
            q.kind.unwrap() as u8,
            q.reward_type as u8,
            q.data.len(),
            q.reward_data.len(),
            q.choices.len(),
            q.prerequisites.len(),
            q.dialogs.len(),
            q.monster_items.len(),
            q.enemy_items.len(),
            q.clear_items.len(),
            q.acceptance.len(),
            q.targets.len()
        );
    }
    Ok(())
}
