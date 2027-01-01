use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "canvaslet-library-test-{}-{}-{tag}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn make_set(root: &Path, name: &str) -> PathBuf {
    let dir = root.join("src").join(name);
    fs::create_dir_all(&dir).expect("mkdir set");
    fs::write(dir.join("index.html"), format!("<html>{name}</html>")).expect("index");
    dir
}

#[test]
fn set_name_validation_table() {
    for valid in [
        "demo", "my-set", "a.b", "com10", "lpt0", "conx", "COM0", "LPT99", "  ",
    ] {
        if valid == "  " {
            continue;
        }
        assert!(is_valid_set_name(valid), "合法名被拒：{valid}");
    }
    for invalid in [
        "",
        ".",
        "..",
        "trailing ",
        "dot.",
        "a/b",
        "a\\b",
        "a:b",
        "a*b",
        "a?b",
        "a\"b",
        "a<b",
        "a>b",
        "a|b",
        "line\nbreak",
        "CON",
        "con",
        "Con.txt",
        "PRN",
        "AUX",
        "NUL",
        "COM1",
        "com9",
        "LPT1",
        "lpt9",
        "CON.tar.gz",
    ] {
        assert!(!is_valid_set_name(invalid), "非法名被收：{invalid:?}");
    }
    let long = "a".repeat(129);
    assert!(!is_valid_set_name(&long));
    assert!(is_valid_set_name(&"a".repeat(128)));
}

#[test]
fn set_matching_normalizes_and_ignores_http() {
    assert!(set_matches_entry(
        r".\sets\Epoch\index.html",
        "sets/epoch/index.html"
    ));
    assert!(set_matches_entry(
        "././sets/epoch/index.html",
        "sets/epoch/index.html"
    ));
    assert!(set_matches_entry(
        r"SETS\EPOCH\INDEX.HTML",
        "sets/epoch/index.html"
    ));
    assert!(!set_matches_entry(
        "sets/other/index.html",
        "sets/epoch/index.html"
    ));
    assert_eq!(normalize_set_for_match("http://localhost:5173"), None);
    assert_eq!(normalize_set_for_match("HTTPS://example.com/a"), None);
}

#[test]
fn scan_sorts_and_requires_regular_index_html() {
    let root = scratch_dir("scan");
    let sets = root.join("sets");
    fs::create_dir_all(sets.join("zeta")).expect("mkdir");
    fs::create_dir_all(sets.join("alpha")).expect("mkdir");
    fs::create_dir_all(sets.join("noentry")).expect("mkdir");
    fs::write(sets.join("zeta").join("index.html"), "z").expect("write");
    fs::write(sets.join("alpha").join("index.html"), "a").expect("write");
    fs::create_dir(sets.join("alpha").join("indexdir")).expect("dir index? no");
    fs::write(sets.join("stray.txt"), "x").expect("file");
    let items = scan(&root);
    let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "zeta"]);
    assert_eq!(items[0].entry, "sets/alpha/index.html");
    assert!(items[0].updated_at > 0);
    let empty = scratch_dir("scan-empty");
    assert!(scan(&empty).is_empty(), "sets 不存在 = 空库");
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn import_handles_success_and_each_failure_code() {
    let root = scratch_dir("import");
    let good = make_set(&root, "good");
    fs::create_dir_all(good.join("assets").join("nested")).expect("mkdir");
    fs::write(good.join("assets").join("nested").join("a.js"), "js").expect("write");

    let no_entry = root.join("src").join("noentry");
    fs::create_dir_all(&no_entry).expect("mkdir");
    let existing = make_set(&root, "existing");
    let sets = root.join("sets");
    fs::create_dir_all(sets.join("existing")).expect("mkdir");
    fs::write(sets.join("existing").join("index.html"), "old").expect("write");
    let file_path = root.join("src").join("plain.txt");
    fs::write(&file_path, "file").expect("write");

    let paths = vec![
        good.to_string_lossy().to_string(),
        no_entry.to_string_lossy().to_string(),
        existing.to_string_lossy().to_string(),
        file_path.to_string_lossy().to_string(),
        root.join("src")
            .join("missing")
            .to_string_lossy()
            .to_string(),
    ];
    let (imported, failed) = import_sets(&root, &paths);
    assert_eq!(imported, vec!["good"]);
    assert_eq!(failed.len(), 4);
    assert_eq!(failed[0].code, "set_no_entry");
    assert_eq!(failed[1].code, "set_exists");
    assert_eq!(failed[2].code, "set_not_folder");
    assert_eq!(failed[3].code, "set_not_folder");
    assert_eq!(
        fs::read_to_string(sets.join("good").join("index.html")).unwrap(),
        "<html>good</html>"
    );
    assert_eq!(
        fs::read_to_string(sets.join("good").join("assets").join("nested").join("a.js")).unwrap(),
        "js"
    );
    assert_eq!(
        fs::read_to_string(sets.join("existing").join("index.html")).unwrap(),
        "old"
    );
    let leftovers: Vec<String> = fs::read_dir(&sets)
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .filter(|name| name.starts_with(".importing-"))
        .collect();
    assert!(leftovers.is_empty(), "不应残留临时目录：{leftovers:?}");

    let (empty_imported, empty_failed) = import_sets(&root, &[]);
    assert!(empty_imported.is_empty() && empty_failed.is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn import_same_name_in_batch_second_is_set_exists() {
    let root = scratch_dir("batch-dup");
    let first_parent = root.join("one").join("dup");
    let second_parent = root.join("two").join("dup");
    fs::create_dir_all(&first_parent).expect("mkdir");
    fs::create_dir_all(&second_parent).expect("mkdir");
    fs::write(first_parent.join("index.html"), "1").expect("write");
    fs::write(second_parent.join("index.html"), "2").expect("write");
    let paths = vec![
        first_parent.to_string_lossy().to_string(),
        second_parent.to_string_lossy().to_string(),
    ];
    let (imported, failed) = import_sets(&root, &paths);
    assert_eq!(imported, vec!["dup"]);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].code, "set_exists");
    assert_eq!(
        fs::read_to_string(root.join("sets").join("dup").join("index.html")).unwrap(),
        "1"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn import_into_file_service_root_fails_cleanly() {
    let root = scratch_dir("bad-root");
    let source = make_set(&root, "alpha");
    let file_root = root.join("not-a-dir");
    fs::write(&file_root, "x").expect("write");
    let paths = vec![source.to_string_lossy().to_string()];
    let (imported, failed) = import_sets(&file_root, &paths);
    assert!(imported.is_empty());
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].code, "set_copy_failed");
    assert!(failed[0].detail.is_some());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn recycle_path_strips_verbatim_prefix() {
    assert_eq!(
        recycle_path(Path::new(r"\\?\D:\Apps\Canvaslet\sets\alpha")),
        r"D:\Apps\Canvaslet\sets\alpha"
    );
    assert_eq!(
        recycle_path(Path::new(r"\\?\UNC\server\share\sets\alpha")),
        r"\\server\share\sets\alpha"
    );
    assert_eq!(
        recycle_path(Path::new(r"D:\Apps\Canvaslet\sets\alpha")),
        r"D:\Apps\Canvaslet\sets\alpha"
    );
}

#[test]
fn delete_set_moves_to_recycle_bin_and_rejects_missing() {
    let root = scratch_dir("delete");
    let set = make_set(&root, "todelete");
    fs::rename(&set, root.join("sets-placeholder")).unwrap_or_default();
    let sets = root.join("sets");
    fs::create_dir_all(&sets).expect("mkdir");
    fs::rename(root.join("sets-placeholder"), sets.join("todelete")).ok();
    assert!(sets.join("todelete").join("index.html").is_file());
    delete_set(&root, "todelete").expect("移入回收站应成功");
    assert!(!sets.join("todelete").exists());
    let missing = delete_set(&root, "todelete").expect_err("不存在应拒绝");
    assert_eq!(missing.code, "set_delete_failed");
    let _ = fs::remove_dir_all(&root);
}
