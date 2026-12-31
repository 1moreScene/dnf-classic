use super::*;
/// 原有序容器的实际键值和音频分派记录同时核验，包含七号重复覆盖及六号引用计数。
#[test]
fn noirpera_darksteel_original_bgm_priority()->anyhow::Result<()> {
    let evidence:serde_json::Value=serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"),"/../../docs/pvf-script/evidence/noirpera-darksteel.json"))?)?;
    for sequence in evidence["bgm_priority"].as_array().unwrap() {
        let mut player=CNRDBgmPlayer::default();
        for row in sequence.as_array().unwrap() {
            let kind=row["kind"].as_i64().unwrap() as i32;
            let refresh=player.change(kind,row["add"].as_bool().unwrap().then(||vec![format!("{kind}")]));
            let played=row["events"].as_array().unwrap().iter().any(|e|e[0]=="play");assert_eq!(refresh,played,"{row}");
            assert_eq!(player.selected().unwrap().0,row["selected"].as_i64().unwrap() as i32,"{row}");
            let entries=player.active.iter().map(|(&key,&(count,_))|[key,count]).collect::<Vec<_>>();
            let expected=row["entries"].as_array().unwrap().iter().map(|v|[v[0].as_i64().unwrap() as i32,v[1].as_i64().unwrap() as i32]).collect::<Vec<_>>();
            assert_eq!(entries,expected,"{row}");
        }
    }Ok(())
}
