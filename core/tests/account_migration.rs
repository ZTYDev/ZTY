use std::path::{Path, PathBuf};

use serde_json::json;
use tempfile::TempDir;

use zest_to_you::auth::legacy_migration::migrate_accounts_json_once;
use zest_to_you::auth::token_store;
use zest_to_you::managers::version_download::downloader::is_source_pressure_error;
use zest_to_you::utils::encrypt_with_master_key;

fn use_dir(dir: &TempDir) -> PathBuf {
    let path = dir.path().to_path_buf();
    std::env::set_var("ZTY_DATA_DIR", &path);
    path
}

fn write_legacy(base: &Path, accounts: serde_json::Value) {
    let payload = json!({ "accounts": accounts });
    std::fs::write(
        base.join("accounts.json"),
        serde_json::to_string_pretty(&payload).unwrap(),
    )
    .unwrap();
}

#[test]
fn accounts_json_migration() {
    let dir = TempDir::new().unwrap();
    let base = use_dir(&dir);

    let access_a = encrypt_with_master_key("at-account-a").unwrap();
    let refresh_a = encrypt_with_master_key("rt-account-a").unwrap();
    let access_b = encrypt_with_master_key("at-account-b").unwrap();
    let refresh_b = encrypt_with_master_key("rt-account-b").unwrap();

    write_legacy(
        &base,
        json!([
            {
                "username": "Alpha",
                "uuid": "11111111-1111-3111-8111-111111111111",
                "access_token_enc": access_a,
                "refresh_token_enc": refresh_a,
                "xbox_user_hash": "hash-a",
                "is_selected": true,
                "created_at": "2026-12-01T00:00:00Z",
                "last_login_at": "2026-12-20T00:00:00Z"
            },
            {
                "username": "Beta",
                "uuid": "22222222-2222-3222-8222-222222222222",
                "access_token_enc": access_b,
                "refresh_token_enc": refresh_b,
                "xbox_user_hash": "hash-b",
                "is_selected": false,
                "created_at": "2026-12-02T00:00:00Z"
            }
        ]),
    );

    let migrated = migrate_accounts_json_once().expect("迁移应当成功");
    assert_eq!(migrated, 2);
    assert!(!base.join("accounts.json").exists(), "源文件应已改名");
    assert!(base.join("accounts.migrated.json").exists(), "应留下改名后的备份");

    let stored = token_store::load_all_accounts();
    assert_eq!(stored.len(), 2);
    let selected = token_store::get_selected_account().expect("应继承旧库的选中账号");
    assert_eq!(selected.username, "Alpha");
    assert_eq!(selected.access_token, "at-account-a");
    assert_eq!(selected.refresh_token, "rt-account-a");
    assert_eq!(stored.iter().filter(|a| a.is_selected).count(), 1);

    let again = migrate_accounts_json_once().expect("第二次应直接返回");
    assert_eq!(again, 0, "迁移必须幂等");

    let dir2 = TempDir::new().unwrap();
    let base2 = use_dir(&dir2);
    write_legacy(
        &base2,
        json!([{
            "username": "Broken",
            "uuid": "33333333-3333-3333-8333-333333333333",
            "access_token_enc": "bm90LWEtY2lwaGVy",
            "refresh_token_enc": "bm90LWEtY2lwaGVy",
            "is_selected": true,
            "created_at": "2026-12-03T00:00:00Z"
        }]),
    );

    let failed = migrate_accounts_json_once();
    assert!(failed.is_err(), "解不开的旧账号必须报错");
    assert!(base2.join("accounts.json").exists(), "失败时不能把源文件改走");
    assert!(!base2.join("accounts.migrated.json").exists());
}

#[test]
fn mcp_catalog_has_no_removed_account_commands() {
    use zest_to_you::managers::mcp::tools::{catalog_text, command_tier, CommandTier};

    let catalog = catalog_text();
    for gone in [
        "ms_load_accounts",
        "ms_get_selected_account",
        "ms_select_account",
        "ms_refresh_account",
        "ms_delete_account",
        "ms_save_account",
        "ms_auth_start",
        "ms_auth_poll",
    ] {
        assert!(
            !catalog.contains(gone),
            "命令目录里仍有已删除的命令: {gone}"
        );
        assert!(
            command_tier(gone).is_none(),
            "已删除的命令不该有权限等级: {gone}"
        );
    }

    assert_eq!(
        command_tier("invoke_command_select_account"),
        Some(CommandTier::Write)
    );
    assert_eq!(
        command_tier("invoke_command_get_saved_account"),
        Some(CommandTier::Read)
    );
    assert_eq!(
        command_tier("invoke_command_logout"),
        Some(CommandTier::Write)
    );
}

#[test]
fn purge_removes_only_legacy_official_rows() {
    use zest_to_you::managers::database::DatabaseManager;

    let dir = TempDir::new().unwrap();
    let mut db = DatabaseManager::new(dir.path().to_path_buf());
    db.initialize().unwrap();

    db.save_account(&json!({
        "account_type": "microsoft",
        "username": "OldMs",
        "uuid": "44444444-4444-3444-8444-444444444444",
        "is_selected": true
    }))
    .unwrap();
    db.save_account(&json!({
        "account_type": "mojang",
        "username": "OldMojang",
        "uuid": "55555555-5555-3555-8555-555555555555"
    }))
    .unwrap();
    db.save_account(&json!({
        "account_type": "offline",
        "username": "KeepMe",
        "uuid": "66666666-6666-3666-8666-666666666666"
    }))
    .unwrap();

    assert_eq!(db.count_legacy_official_accounts().unwrap(), 2);
    assert_eq!(db.purge_legacy_official_accounts().unwrap(), 2);
    assert_eq!(db.count_legacy_official_accounts().unwrap(), 0);

    let rows = db.get_all_accounts().unwrap();
    assert_eq!(rows.len(), 1, "离线账号必须保留");
    assert_eq!(rows[0]["account_type"], "offline");
    assert_eq!(rows[0]["username"], "KeepMe");
}

#[test]
fn global_cooldown_can_be_reset() {
    use std::time::Duration;
    use zest_to_you::managers::version_download::downloader::{
        global_source_cooldowns, reset_global_source_cooldowns,
    };

    reset_global_source_cooldowns();
    assert!(global_source_cooldowns().is_empty());

    let url = "https://bmclapi2.bangbang93.com/version/1.20.1/1.20.1.json";
    global_source_cooldowns().mark_url(url, "HTTP 567", Duration::from_secs(60));
    assert!(global_source_cooldowns().remaining_for_url(url).is_some());
    assert!(!global_source_cooldowns().is_empty());

    reset_global_source_cooldowns();
    assert!(
        global_source_cooldowns().remaining_for_url(url).is_none(),
        "重置后冷却必须清空"
    );
    assert!(global_source_cooldowns().is_empty());
}

#[test]
fn default_layout_is_zty() {
    use zest_to_you::models::config::UiConfig;

    assert_eq!(UiConfig::default_layout(), "zty");
    assert_eq!(UiConfig::LAYOUTS_ALLOWED[0], "zty");
    assert_eq!(UiConfig::normalize_layout("ZTY"), "zty");
    assert_eq!(UiConfig::normalize_layout(" axolotl "), "axolotl");
}

#[test]
fn source_pressure_classification() {
    assert!(is_source_pressure_error(
        "下载失败: HTTP 567 (https://bmclapi2.bangbang93.com/libs/x.jar)"
    ));
    assert!(is_source_pressure_error("下载版本JSON失败: HTTP 503"));
    assert!(is_source_pressure_error("HTTP: 429 Too Many Requests"));
    assert!(is_source_pressure_error("http status 522"));
    assert!(is_source_pressure_error("下载卡住, 30s 无进度"));
    assert!(is_source_pressure_error("request timed out"));

    assert!(!is_source_pressure_error(
        "下载失败: HTTP 404 (https://bmclapi2.bangbang93.com/libs/missing.jar)"
    ));
    assert!(!is_source_pressure_error("SHA1 校验失败"));
    assert!(!is_source_pressure_error("未找到版本 1.20.1"));
}
