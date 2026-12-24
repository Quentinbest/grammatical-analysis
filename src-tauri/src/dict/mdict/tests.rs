use super::*;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::fs::File;
use std::io::Write;

fn write_test_v12_mdx(path: &Path, entries: &[(&str, &str)]) {
    let xml = "<Dictionary GeneratedByEngineVersion=\"1.2\" Encrypted=\"0\" Encoding=\"UTF-8\" Title=\"Test OALD\"/>\0";
    let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut rec_raw = Vec::new();
    let mut offsets = Vec::new();
    for (k, v) in entries {
        offsets.push((*k, rec_raw.len() as u32));
        rec_raw.extend_from_slice(v.as_bytes());
        rec_raw.push(0);
    }
    let mut rec_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    rec_enc.write_all(&rec_raw).unwrap();
    let mut rec_blk = Vec::new();
    rec_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
    rec_blk.extend_from_slice(&0u32.to_be_bytes());
    rec_blk.extend_from_slice(&rec_enc.finish().unwrap());

    let mut kb_raw = Vec::new();
    for (k, off) in &offsets {
        kb_raw.extend_from_slice(&off.to_be_bytes());
        kb_raw.extend_from_slice(k.as_bytes());
        kb_raw.push(0);
    }
    let mut kb_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    kb_enc.write_all(&kb_raw).unwrap();
    let mut kb_blk = Vec::new();
    kb_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
    kb_blk.extend_from_slice(&0u32.to_be_bytes());
    kb_blk.extend_from_slice(&kb_enc.finish().unwrap());

    let first = entries.first().unwrap().0;
    let last = entries.last().unwrap().0;
    let mut kidx = Vec::new();
    kidx.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    kidx.push(first.len() as u8);
    kidx.extend_from_slice(first.as_bytes());
    kidx.push(last.len() as u8);
    kidx.extend_from_slice(last.as_bytes());
    kidx.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
    kidx.extend_from_slice(&(kb_raw.len() as u32).to_be_bytes());

    let mut f = File::create(path).unwrap();
    f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&hdr).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&(entries.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(kidx.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(kb_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&kidx).unwrap();
    f.write_all(&kb_blk).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(&(entries.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&8u32.to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&(rec_raw.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&rec_blk).unwrap();
}

#[test]
fn imports_mdx_resolves_link_redirect_and_removes_cleanly() {
    let dir = std::env::temp_dir().join(format!("ga-mdict-unit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("oald.mdx");
    write_test_v12_mdx(
        &mdx_path,
        &[
            ("sanction", "<div><b>sanction</b>: official approval</div>"),
            ("sanctioned", "@@@LINK=sanction"),
        ],
    );

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let imported = registry.import_mdx(&storage, &mdx_path, None).unwrap();
    assert_eq!(imported.title, "Test OALD");
    assert_eq!(imported.entry_count, 2);

    let hit = registry
        .lookup_entry(&imported.id, "sanctioned")
        .unwrap()
        .expect("redirect hit");
    assert_eq!(hit.headword, "sanction");
    assert!(hit.html.contains("official approval"));

    assert_eq!(normalize_mdd_key("/audio/test.wav?v=1"), "\\audio\\test.wav");
    assert_eq!(guess_mime_type("oald.css"), "text/css; charset=utf-8");
    assert_eq!(guess_mime_type("sound.wav"), "audio/wav");

    assert!(registry.remove(&storage, &imported.id).unwrap());
    assert!(registry.lookup_entry(&imported.id, "sanction").unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pairs_dropped_mdx_and_mdd_files_and_emits_monotonic_progress() {
    let paired = pair_dropped_mdx_files(&[
        "/tmp/OALD10.mdx".into(),
        "/tmp/oald10.mdd".into(),
        "/tmp/readme.txt".into(),
        "/tmp/LDOCE.MDX".into(),
    ]);
    assert_eq!(paired.len(), 2);
    assert_eq!(paired[0].0, PathBuf::from("/tmp/OALD10.mdx"));
    assert_eq!(paired[0].1, Some(PathBuf::from("/tmp/oald10.mdd")));
    assert_eq!(paired[1].0, PathBuf::from("/tmp/LDOCE.MDX"));
    assert_eq!(paired[1].1, None);

    let dir = std::env::temp_dir().join(format!("ga-mdict-prog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("prog.mdx");
    write_test_v12_mdx(
        &mdx_path,
        &[("alpha", "<div>a</div>"), ("beta", "<div>b</div>")],
    );

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let mut events = Vec::new();
    let _ = registry
        .import_mdx_with_progress(&storage, &mdx_path, None, |ev| events.push(ev))
        .unwrap();
    assert!(events.len() >= 3);
    assert_eq!(events.first().unwrap().stage, "parsing-mdx");
    assert_eq!(events.last().unwrap().stage, "done");
    assert_eq!(events.last().unwrap().percent, 100);
    for w in events.windows(2) {
        assert!(w[1].percent >= w[0].percent);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_v2_mdd_without_encoding_attribute_as_utf16() {
    let dir = std::env::temp_dir().join(format!("ga-mdd-v2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("sample.mdx");
    let mdd_path = dir.join("sample.mdd");
    write_test_v12_mdx(
        &mdx_path,
        &[("sanction", "<link rel=\"stylesheet\" href=\"oald.css\">")],
    );

    let xml = "<Library_Data GeneratedByEngineVersion=\"2.0\" RequiredEngineVersion=\"2.0\" Encrypted=\"0\"/>\0";
    let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let css_bytes = b".headword { color: red; }";
    let key_u16: Vec<u8> = "\\oald.css\0"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let key_units = ("\\oald.css".encode_utf16().count()) as u16;

    let mut rec_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    rec_enc.write_all(css_bytes).unwrap();
    let mut rec_blk = Vec::new();
    rec_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
    rec_blk.extend_from_slice(&0u32.to_be_bytes());
    rec_blk.extend_from_slice(&rec_enc.finish().unwrap());

    let mut kb_raw = Vec::new();
    kb_raw.extend_from_slice(&0u64.to_be_bytes());
    kb_raw.extend_from_slice(&key_u16);
    let mut kb_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    kb_enc.write_all(&kb_raw).unwrap();
    let mut kb_blk = Vec::new();
    kb_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
    kb_blk.extend_from_slice(&0u32.to_be_bytes());
    kb_blk.extend_from_slice(&kb_enc.finish().unwrap());

    let mut kidx_raw = Vec::new();
    kidx_raw.extend_from_slice(&1u64.to_be_bytes());
    kidx_raw.extend_from_slice(&key_units.to_be_bytes());
    kidx_raw.extend_from_slice(&key_u16);
    kidx_raw.extend_from_slice(&key_units.to_be_bytes());
    kidx_raw.extend_from_slice(&key_u16);
    kidx_raw.extend_from_slice(&(kb_blk.len() as u64).to_be_bytes());
    kidx_raw.extend_from_slice(&(kb_raw.len() as u64).to_be_bytes());
    let mut kidx_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    kidx_enc.write_all(&kidx_raw).unwrap();
    let mut kidx_blk = Vec::new();
    kidx_blk.extend_from_slice(&0x02000000u32.to_be_bytes());
    kidx_blk.extend_from_slice(&0u32.to_be_bytes());
    kidx_blk.extend_from_slice(&kidx_enc.finish().unwrap());

    let mut f = File::create(&mdd_path).unwrap();
    f.write_all(&(hdr.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&hdr).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&(kidx_raw.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&(kidx_blk.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&(kb_blk.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&0u32.to_be_bytes()).unwrap();
    f.write_all(&kidx_blk).unwrap();
    f.write_all(&kb_blk).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&16u64.to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&(rec_blk.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&(css_bytes.len() as u64).to_be_bytes()).unwrap();
    f.write_all(&rec_blk).unwrap();
    drop(f);

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let imported = registry.import_mdx(&storage, &mdx_path, Some(&mdd_path)).unwrap();
    let (bytes, mime) = registry
        .read_mdd_asset(&imported.id, "./oald.css")
        .unwrap()
        .expect("mdd ./ css asset");
    assert_eq!(bytes, css_bytes);
    assert_eq!(mime, "text/css; charset=utf-8");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_second_non_ascii_imports_produce_unique_ids_and_block_non_asset_siblings() {
    let dir = std::env::temp_dir().join(format!("ga-mdict-sec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mdx_a = dir.join("牛津.mdx");
    let mdx_b = dir.join("朗文.mdx");
    write_test_v12_mdx(
        &mdx_a,
        &[
            ("sanction", "<p>approve</p>"),
            ("sanctioned", "@@@LINK=sanction#verb"),
        ],
    );
    write_test_v12_mdx(&mdx_b, &[("sanction", "<p>penalty</p>")]);
    std::fs::write(dir.join("secrets.env"), b"OPENAI_API_KEY=secret").unwrap();
    std::fs::write(dir.join("theme.css"), b"body{color:red}").unwrap();

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let a = registry.import_mdx(&storage, &mdx_a, None).unwrap();
    let b = registry.import_mdx(&storage, &mdx_b, None).unwrap();
    assert_ne!(a.id, b.id, "distinct dictionaries must not collide on dict_id");

    assert!(
        registry.read_mdd_asset(&a.id, "secrets.env").unwrap().is_none(),
        "non-asset sibling file must be rejected"
    );
    let (css, _) = registry
        .read_mdd_asset(&a.id, "./theme.css")
        .unwrap()
        .expect("allowed sibling css asset");
    assert_eq!(css, b"body{color:red}");

    let hit = registry
        .lookup_entry(&a.id, "sanctioned")
        .unwrap()
        .expect("@@@LINK=sanction#verb must resolve sanction");
    assert!(hit.html.contains("approve"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_header_returns_error_without_panicking() {
    let dir = std::env::temp_dir().join(format!("ga-mdict-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad_mdx = dir.join("bad.mdx");

    let header = r#"<Dictionary GeneratedByEngineVersion="2.0" Encrypted="0" Encoding="UTF-8" Title="Bad"/>"#;
    let hdr_u16: Vec<u8> = header.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut f = File::create(&bad_mdx).unwrap();
    f.write_all(&(hdr_u16.len() as u32).to_be_bytes()).unwrap();
    f.write_all(&hdr_u16).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&1u64.to_be_bytes()).unwrap();
    f.write_all(&u64::MAX.to_be_bytes()).unwrap();
    f.write_all(&0u64.to_be_bytes()).unwrap();
    f.write_all(&0u32.to_be_bytes()).unwrap();
    drop(f);

    let err = parse_mdict_file(&bad_mdx).err().expect("must return Err");
    assert!(matches!(err, DictError::InvalidDatabase(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn strips_mdict_style_script_sound_and_headword_ipa_into_plain_text() {
    let html = r#"
        <style>.hw { font-weight: bold; }</style>
        <script>window.playAudio = function() {};</script>
        <div class="entry">
            <span class="hw">sanction</span>
            <span class="ipa">BrE /ˈsæŋkʃn/ NAmE /ˈsæŋkʃn/</span>
            <a class="audio" href="sound://sanction_uk.mp3">UK</a>
            <p>1. official permission &amp; approval &mdash; formal.</p>
            <p>2. a penalty for disobeying a rule.</p>
        </div>
    "#;
    let plain = strip_mdict_html_to_plain_text(html, Some("sanction"));
    assert!(!plain.contains("font-weight"));
    assert!(!plain.contains("playAudio"));
    assert!(!plain.contains("sound://"));
    assert!(!plain.contains("ˈsæŋkʃn"));
    assert!(plain.starts_with("1. official permission & approval — formal."));
    assert!(plain.contains("2. a penalty for disobeying a rule."));

    let dir = std::env::temp_dir().join(format!("ga-mdict-plain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("oald_plain.mdx");
    write_test_v12_mdx(&mdx_path, &[("sanction", html)]);

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let _ = registry.import_mdx(&storage, &mdx_path, None).unwrap();

    let (title, text) = registry
        .lookup_first_enabled_plain_text("sanction", 60)
        .unwrap()
        .expect("plain text lookup");
    assert_eq!(title, "Test OALD");
    assert!(text.chars().count() <= 60);
    assert!(text.starts_with("1. official permission & approval"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_from_storage_records_missing_mdx_error_instead_of_returning_none() {
    let dir = std::env::temp_dir().join(format!("ga-mdict-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("moved_dict.mdx");
    write_test_v12_mdx(&mdx_path, &[("sanction", "<p>approve</p>")]);

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let rec = registry.import_mdx(&storage, &mdx_path, None).unwrap();

    std::fs::remove_file(&mdx_path).unwrap();
    let reopened = MdictRegistry::new(dir.join("idx"));
    reopened.load_from_storage(&storage).unwrap();

    let err = reopened
        .lookup_entry(&rec.id, "sanction")
        .expect_err("missing mdx must surface an error instead of Ok(None)");
    assert!(
        err.to_string().contains("moved_dict.mdx"),
        "expected missing path in error, got: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn build_test_lzo_v12_mdx_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
    let xml = "<Dictionary GeneratedByEngineVersion=\"1.2\" Encrypted=\"0\" Encoding=\"UTF-8\" Title=\"LZO Dict\"/>\0";
    let hdr: Vec<u8> = xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut rec_raw = Vec::new();
    let mut offsets = Vec::new();
    for (k, v) in entries {
        offsets.push((*k, rec_raw.len() as u32));
        rec_raw.extend_from_slice(v.as_bytes());
        rec_raw.push(0);
    }
    let rec_lzo = lzo::encode_lzo1x_literals_and_eof(&rec_raw);
    let mut rec_blk = Vec::new();
    rec_blk.extend_from_slice(&0x01000000u32.to_be_bytes());
    rec_blk.extend_from_slice(&adler2::adler32_slice(&rec_raw).to_be_bytes());
    rec_blk.extend_from_slice(&rec_lzo);

    let mut kb_raw = Vec::new();
    for (k, off) in &offsets {
        kb_raw.extend_from_slice(&off.to_be_bytes());
        kb_raw.extend_from_slice(k.as_bytes());
        kb_raw.push(0);
    }
    let kb_lzo = lzo::encode_lzo1x_literals_and_eof(&kb_raw);
    let mut kb_blk = Vec::new();
    kb_blk.extend_from_slice(&0x01000000u32.to_be_bytes());
    kb_blk.extend_from_slice(&adler2::adler32_slice(&kb_raw).to_be_bytes());
    kb_blk.extend_from_slice(&kb_lzo);

    let first = entries.first().unwrap().0;
    let last = entries.last().unwrap().0;
    let mut kidx = Vec::new();
    kidx.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    kidx.push(first.len() as u8);
    kidx.extend_from_slice(first.as_bytes());
    kidx.push(last.len() as u8);
    kidx.extend_from_slice(last.as_bytes());
    kidx.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
    kidx.extend_from_slice(&(kb_raw.len() as u32).to_be_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&(hdr.len() as u32).to_be_bytes());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    out.extend_from_slice(&(kidx.len() as u32).to_be_bytes());
    out.extend_from_slice(&(kb_blk.len() as u32).to_be_bytes());
    out.extend_from_slice(&kidx);
    out.extend_from_slice(&kb_blk);
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    out.extend_from_slice(&8u32.to_be_bytes());
    out.extend_from_slice(&(rec_blk.len() as u32).to_be_bytes());
    out.extend_from_slice(&(rec_blk.len() as u32).to_be_bytes());
    out.extend_from_slice(&(rec_raw.len() as u32).to_be_bytes());
    out.extend_from_slice(&rec_blk);
    out
}

#[test]
fn imports_lzo_mdx_resolves_inflections_and_guards_redirect_cycles() {
    let dir = std::env::temp_dir().join(format!("ga-mdict-lzo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mdx_path = dir.join("lzo_test.mdx");
    let bytes = build_test_lzo_v12_mdx_bytes(&[
        ("alpha", "@@@LINK=beta"),
        ("beta", "@@@LINK=alpha"),
        ("go", "<div><b>go</b>: move from one place to another</div>"),
        ("sanction", "<div><b>sanction</b>: official permission</div>"),
    ]);
    std::fs::write(&mdx_path, &bytes).unwrap();

    let storage = Storage::open_in_memory().unwrap();
    let registry = MdictRegistry::new(dir.join("idx"));
    let rec = registry.import_mdx(&storage, &mdx_path, None).unwrap();
    assert_eq!(rec.title, "LZO Dict");
    assert_eq!(rec.entry_count, 4);

    // Morphology fallback: went -> go, sanctioned -> sanction
    let went = registry
        .lookup_entry(&rec.id, "went")
        .unwrap()
        .expect("went should resolve to go");
    assert_eq!(went.headword, "go");

    let sanctioned = registry
        .lookup_entry(&rec.id, "sanctioned")
        .unwrap()
        .expect("sanctioned should resolve to sanction");
    assert_eq!(sanctioned.headword, "sanction");

    // Redirect cycle terminates cleanly with None
    assert!(registry.lookup_entry(&rec.id, "alpha").unwrap().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_zlib_decompression_bomb_and_bad_adler32() {
    let raw = vec![b'A'; 4096];
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&raw).unwrap();
    let compressed = enc.finish().unwrap();

    let mut bomb_block = Vec::new();
    bomb_block.extend_from_slice(&0x02000000u32.to_be_bytes());
    bomb_block.extend_from_slice(&adler2::adler32_slice(&raw).to_be_bytes());
    bomb_block.extend_from_slice(&compressed);

    let err = parser::decompress_mdict_block(&bomb_block, Some(256)).unwrap_err();
    assert!(err.to_string().contains("limit exceeded"));

    // Corrupt Adler-32 checksum
    let mut bad_adler_block = bomb_block.clone();
    bad_adler_block[4] ^= 0xFF;
    let err2 = parser::decompress_mdict_block(&bad_adler_block, Some(8192)).unwrap_err();
    assert!(err2.to_string().contains("Adler-32 mismatch"));
}

fn run_seeded_fuzz_iterations(iterations: usize) {
    let dir = std::env::temp_dir().join(format!("ga-mdict-fuzz-seeds-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let zlib_path = dir.join("seed_v12_zlib.mdx");
    write_test_v12_mdx(&zlib_path, &[("sanction", "<p>approve</p>")]);
    let seed_v12_zlib = std::fs::read(&zlib_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);

    let seed_v12_lzo = build_test_lzo_v12_mdx_bytes(&[("go", "<p>move</p>")]);

    // Minimal v2.0 UTF-16 header seed + encrypted key-index flag seed
    let v2_xml = "<Dictionary GeneratedByEngineVersion=\"2.0\" Encrypted=\"2\" Encoding=\"UTF-16\" Title=\"V2\"/>\0";
    let v2_hdr: Vec<u8> = v2_xml.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut seed_v2_enc = Vec::new();
    seed_v2_enc.extend_from_slice(&(v2_hdr.len() as u32).to_be_bytes());
    seed_v2_enc.extend_from_slice(&v2_hdr);
    seed_v2_enc.extend_from_slice(&[0u8; 48]);

    let seeds: [&[u8]; 3] = [&seed_v12_lzo, &seed_v12_zlib, &seed_v2_enc];
    let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || -> u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut buf = Vec::with_capacity(512);
    for iter in 0..iterations {
        let seed = seeds[iter % seeds.len()];
        buf.clear();
        let mode = next_u64() % 4;
        if mode == 0 && !seed.is_empty() {
            let len = (next_u64() as usize) % (seed.len() + 1);
            buf.extend_from_slice(&seed[..len]);
        } else {
            buf.extend_from_slice(seed);
        }
        let mutations = 1 + (next_u64() as usize % 6);
        for _ in 0..mutations {
            if !buf.is_empty() {
                let idx = (next_u64() as usize) % buf.len();
                buf[idx] ^= (next_u64() & 0xFF) as u8;
            }
        }
        let _ = fuzz_parse_mdict_bytes(&buf);
    }
}

#[test]
fn fuzz_parse_mdict_bytes_10k_iterations_zero_panics() {
    run_seeded_fuzz_iterations(10_000);
}

#[test]
#[ignore = "1M-iteration release fuzz run; execute with --release -- --ignored"]
fn fuzz_parse_mdict_bytes_1m_iterations_zero_panics() {
    run_seeded_fuzz_iterations(1_000_000);
}
