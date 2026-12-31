/// 独立样本只保留 PCM 正文，释放不再需要的归档和元数据。
pub(super) fn wave(raw: &[u8]) -> Result<Pcm> {
    wave_from(raw, Bytes::copy_from_slice)
}

/// 来源缺项不覆盖漏挂载或歧义 XML，组合标签也不能伪装成一个不存在的样本。
#[test]
fn noirpera_audio_source_absence_gate()->Result<()> {
    let xml=br#"<AudioTagDatabase><EFFECT ID="A" FILE="a.wav"/><EFFECT ID="B" FILE="b.wav"/><EFFECT ID="B" FILE="b2.wav"/><GROUP ID="C"/><EFFECT ID="D"/></AudioTagDatabase>"#;
    let missing=["A","B","C","D","X"].into_iter().map(str::to_owned).collect();
    let selected=HashSet::new();
    assert_eq!(unavailable_samples(xml,&missing,&selected)?,["A".to_owned()].into_iter().collect());
    assert!(unavailable_samples(xml,&missing,&["A".to_owned()].into_iter().collect())?.is_empty());
    assert!(unavailable_samples(xml,&HashSet::new(),&selected)?.is_empty());
    Ok(())
}

/// 真正 XML 消费者保留第一组及其 ITEM；被拒绝记录的缺样本也不能阻断数据库加载。
#[test]
fn noirpera_audio_duplicate_registration()->Result<()> {
    let xml=br#"<AudioTagDatabase><GROUP ID="G"><ITEM TAG="A"/></GROUP><GROUP ID="G"><ITEM TAG="B"/></GROUP><EFFECT ID="A" FILE="a.wav"/><EFFECT ID="A" FILE="missing.wav"/></AudioTagDatabase>"#;
    let selected=["G".to_owned(),"A".to_owned()].into_iter().collect();
    let sample = {
        // 设备上的声明存储归档位置，不需要为 XML 重名测试构造临时文件。
        let (tags, _) = load(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client")))?;
        let Kind::Effect(source) = &tags["SHU_DIE"].kind else { panic!("SHU_DIE") };
        source.clone()
    };
    let samples=[("a.wav".to_owned(),sample)].into_iter().collect();
    let (tags,_)=parse_tags(xml,&selected,&HashSet::new(),&HashSet::new(),&samples,&HashMap::new())?;
    let Kind::Group(items)=&tags["G"].kind else {panic!("original first GROUP")};
    assert_eq!(items.len(),1);assert_eq!(items[0].tag,"A");
    let Kind::Effect(pcm)=&tags["A"].kind else {panic!("original first EFFECT")};
    assert!(pcm.read()?.len() > 0);
    Ok(())
}

/// 用原包逐帧核对共享切片，并验证释放归档后仍能安全混音。
#[test]
fn shared_wave_matches_owned_samples() -> Result<()> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client"));
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("audio-resources.json"))?)?;
    let mut count = 0;
    for record in manifest["packages"].as_array().context("audio packages")? {
        let data = Bytes::from_owner(checked_file(root, record, "path")?);
        let mut pack = dnf_npk::Archive::new(
            Cursor::new(&data[..]),
            &dnf_npk::FILENAME_KEY,
            Default::default(),
        )?;
        assert!(pack.entry_bytes(pack.entries().len()).is_err());
        let mut last = None;
        for i in 0..pack.entries().len() {
            let owned = wave(&pack.read_entry(i)?)?;
            let raw = pack.entry_bytes(i)?;
            let shared = wave_from(raw, |pcm| {
                let slice = data.slice_ref(pcm);
                assert_eq!(slice.as_ptr(), pcm.as_ptr());
                slice
            })?;
            assert_eq!(owned.len(), shared.len());
            assert_eq!(owned.onset(), shared.onset());
            assert!((0..owned.len()).all(|j| owned.sample(j) == shared.sample(j)));
            last = Some((owned, shared));
            count += 1;
        }
        drop(pack);
        drop(data);
        if let Some((owned, shared)) = last {
            let end = owned.len() - 1;
            assert_eq!(owned.sample(end), shared.sample(end));
        }
    }
    assert!(count > 0);
    Ok(())
}
