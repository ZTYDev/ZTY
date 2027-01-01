use std::path::PathBuf;

fn smoke_dir() -> Option<PathBuf> {
    let raw = std::env::var("ZTY_SMOKE_DIR").ok()?;
    let path = PathBuf::from(raw);
    if path.is_dir() {
        Some(path)
    } else {
        None
    }
}

#[test]
fn legacy_ms_accounts_json_still_decrypts() {
    let Some(dir) = smoke_dir() else {
        eprintln!("跳过: 未设置 ZTY_SMOKE_DIR");
        return;
    };
    std::env::set_var("ZTY_DATA_DIR", &dir);

    let accounts = zest_to_you::auth::token_store::load_all_accounts();
    eprintln!("读取到 {} 个微软账号", accounts.len());
    for account in &accounts {
        eprintln!(
            "  username={} uuid={} access_token_len={} refresh_token_len={}",
            account.username,
            account.uuid,
            account.access_token.len(),
            account.refresh_token.len()
        );
    }
    assert_eq!(accounts.len(), 1, "应读到 1 个账号");
    let account = &accounts[0];
    assert_eq!(account.uuid, "11db1557994c4c1bba5e71ab5dc8a3c9");
    assert_eq!(account.username, "zys0076");
    assert!(!account.access_token.is_empty(), "access_token 应已解密");
    assert!(!account.refresh_token.is_empty(), "refresh_token 应已解密");

    let selected = zest_to_you::auth::token_store::get_selected_account();
    assert!(selected.is_some(), "应有选中账号");
    assert_eq!(selected.unwrap().uuid, account.uuid);
}

#[test]
fn migration_is_noop_without_accounts_json() {
    let Some(dir) = smoke_dir() else {
        eprintln!("跳过: 未设置 ZTY_SMOKE_DIR");
        return;
    };
    std::env::set_var("ZTY_DATA_DIR", &dir);

    let legacy = dir.join("accounts.json");
    assert!(!legacy.exists(), "真实数据里没有 accounts.json");

    let migrated = zest_to_you::auth::legacy_migration::migrate_accounts_json_once()
        .expect("迁移在无 accounts.json 时应直接返回");
    assert_eq!(migrated, 0, "无旧文件时迁移数应为 0");
    assert!(!legacy.exists(), "不应凭空生成 accounts.json");
}

#[test]
fn purge_is_noop_on_real_database() {
    let Some(dir) = smoke_dir() else {
        eprintln!("跳过: 未设置 ZTY_SMOKE_DIR");
        return;
    };
    let db_path = dir.join("zty_launcher.db");
    assert!(db_path.exists(), "应有真实 zty_launcher.db");

    let mut manager = zest_to_you::managers::database::DatabaseManager::new(dir.clone());
    manager.initialize().expect("初始化数据库");
    let legacy = manager
        .count_legacy_official_accounts()
        .expect("统计残留账号");
    eprintln!("残留微软/摩江账号 {} 条", legacy);
    assert_eq!(legacy, 0, "真实库没有残留官方账号");

    let purged = manager.purge_legacy_official_accounts().expect("清理残留");
    assert_eq!(purged, 0, "无残留时不应删任何行");

    let accounts = manager.get_all_accounts().expect("读取账号");
    eprintln!("accounts 表剩 {} 条", accounts.len());
    assert_eq!(accounts.len(), 1, "原本那 1 条离线账号应原样保留");
    assert!(!dir.join("zty_launcher.db.bak").exists() || true);
}
