use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use tempfile::tempdir;

use super::host_cli::summarize_output;
use super::staging::{join_posix_rel, normalize_native_path};
use super::sync::{is_agy_windows_lock_error, needs_same_version_mcp_repair};
use super::*;
use crate::traits::SkillOption;

fn write_bundled_resources(root: &Path, version: &str, skill_body: &str) {
    let plugin = root.join(CONFLUA_PLUGIN_DIR);
    for rel in [
        AGY_PLUGIN_MANIFEST,
        CODEX_PLUGIN_MANIFEST,
        CLAUDE_PLUGIN_MANIFEST,
    ] {
        let p = plugin.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            serde_json::to_string_pretty(&json!({
                "name": "conflua",
                "version": version,
                "description": "Conflua plugin",
            }))
            .unwrap(),
        )
        .unwrap();
    }
    for rel in CONFLUA_PLUGIN_MCP_FILES {
        let p = plugin.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            serde_json::to_string_pretty(&json!({
                "mcpServers": {
                    "conflua": {
                        "command": "conflua",
                        "args": ["mcp"],
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
    }
    let skill_dir = plugin.join("skills").join("lead");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        format!("---\nname: lead\ndescription: Lead\n---\n{skill_body}\n"),
    )
    .unwrap();

    let codex_mp = root.join(CONFLUA_MARKETPLACE_FILE);
    fs::create_dir_all(codex_mp.parent().unwrap()).unwrap();
    fs::write(
        &codex_mp,
        serde_json::to_string_pretty(&json!({
            "name": CONFLUA_MARKETPLACE,
            "plugins": [{
                "name": "conflua",
                "source": {
                    "source": "local",
                    "path": "./plugins/conflua",
                }
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    let claude_mp = root.join(CLAUDE_MARKETPLACE_FILE);
    fs::create_dir_all(claude_mp.parent().unwrap()).unwrap();
    fs::write(
        &claude_mp,
        serde_json::to_string_pretty(&json!({
            "name": CONFLUA_MARKETPLACE,
            "owner": { "name": "Conflua contributors" },
            "plugins": [{
                "name": "conflua",
                "source": "./plugins/conflua",
            }]
        }))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn semver_parsing_and_ordering() {
    let alpha = parse_semver("1.0.0-alpha.1").unwrap();
    let release = parse_semver("1.0.0").unwrap();
    let v_next = parse_semver("v1.0.1").unwrap();
    assert!(alpha < release);
    assert!(release < v_next);
    assert!(parse_semver("01.2.3").is_none());
    assert!(parse_semver("not-a-ver").is_none());
}

#[test]
fn discover_dedup_and_sync_plugin_dir() {
    let dir = tempdir().unwrap();
    let global_skill = dir.path().join("global").join("demo");
    let repo_skill = dir.path().join("repo").join("demo");
    fs::create_dir_all(&global_skill).unwrap();
    fs::create_dir_all(&repo_skill).unwrap();
    fs::write(
        global_skill.join("SKILL.md"),
        "---\nname: demo\ndescription: old global\nversion: 1.0.0\n---\nbody",
    )
    .unwrap();
    fs::write(
        repo_skill.join("SKILL.md"),
        "---\nname: demo\ndescription: new repo\nversion: 1.2.0\n---\nbody",
    )
    .unwrap();

    let mut all = discover_skills_in_dir(&dir.path().join("global"), "global", "standalone", None);
    all.extend(discover_skills_in_dir(
        &dir.path().join("repo"),
        "repo",
        "standalone",
        None,
    ));
    let deduped = deduplicate_skills(all);
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped[0].description, "new repo");
    assert_eq!(deduped[0].scope, "repo");
    assert!(deduped[0].id.starts_with("skill-"));
    assert!(crate::inline_skills::is_valid_capability_id(&deduped[0].id));

    let dest = dir.path().join("plugin-out");
    assert_eq!(sync_plugin_dir(&dir.path().join("repo"), &dest).unwrap(), 1);
    assert_eq!(sync_plugin_dir(&dir.path().join("repo"), &dest).unwrap(), 0);
}

#[test]
fn live_alias_filtering_drops_plugin_bare_duplicate() {
    let disk = vec![DiscoveredSkill {
        option: SkillOption {
            kind: "skill".into(),
            id: "1".into(),
            name: "conflua:conflua".into(),
            display_name: "conflua:conflua".into(),
            description: String::new(),
            enabled: true,
            scope: "user".into(),
            source: "plugin".into(),
            plugin_id: Some("conflua@conflua-local".into()),
            path: None,
        },
        version_raw: None,
        mtime: None,
        is_bundled: false,
    }];
    let live = vec![DiscoveredSkill {
        option: SkillOption {
            kind: "skill".into(),
            id: "2".into(),
            name: "conflua".into(),
            display_name: "conflua".into(),
            description: String::new(),
            enabled: true,
            scope: "user".into(),
            source: "live".into(),
            plugin_id: None,
            path: None,
        },
        version_raw: None,
        mtime: None,
        is_bundled: false,
    }];
    assert!(filter_live_skill_aliases(&live, &disk).is_empty());
}

#[test]
fn resolves_bundled_plugin_and_marketplaces_from_packaged_or_repo_root() {
    let dir = tempdir().unwrap();
    let exe = dir.path().join("backend").join("conflua-cli");
    let packaged_res = dir
        .path()
        .join("backend")
        .join("_internal")
        .join("resources");
    let packaged_plugin = packaged_res.join("plugins").join("conflua");
    fs::create_dir_all(&packaged_plugin).unwrap();
    fs::create_dir_all(packaged_res.join(".agents").join("plugins")).unwrap();
    fs::write(
        packaged_res
            .join(".agents")
            .join("plugins")
            .join("marketplace.json"),
        "{}",
    )
    .unwrap();

    let repo_root = dir.path().join("repo");
    fs::create_dir_all(repo_root.join("plugins").join("conflua")).unwrap();

    assert_eq!(
        resolve_bundled_plugin_dir(Some(&exe), Some(&repo_root)),
        Some(packaged_plugin)
    );
    let manifests = resolve_bundled_marketplace_manifests(Some(&exe), Some(&repo_root));
    assert_eq!(manifests.len(), 1);
    assert!(manifests[0].ends_with(".agents/plugins/marketplace.json"));

    assert_eq!(
        resolve_bundled_plugin_dir(Some(&dir.path().join("missing")), Some(&repo_root)),
        Some(repo_root.join("plugins").join("conflua"))
    );

    let app_contents = dir.path().join("Conflua.app").join("Contents");
    let macos_exe = app_contents.join("MacOS").join("conflua");
    let macos_res = app_contents
        .join("Resources")
        .join("backend")
        .join("_internal")
        .join("resources");
    let macos_plugin = macos_res.join("plugins").join("conflua");
    fs::create_dir_all(&macos_plugin).unwrap();
    fs::create_dir_all(macos_res.join(".claude-plugin")).unwrap();
    fs::write(
        macos_res.join(".claude-plugin").join("marketplace.json"),
        "{}",
    )
    .unwrap();

    assert_eq!(
        resolve_bundled_plugin_dir(Some(&macos_exe), Some(&repo_root)),
        Some(macos_plugin)
    );
    let macos_manifests = resolve_bundled_marketplace_manifests(Some(&macos_exe), Some(&repo_root));
    assert_eq!(macos_manifests.len(), 1);
    assert!(macos_manifests[0].ends_with(".claude-plugin/marketplace.json"));

    // Cargo dev binary under `<repo>/target/debug/<bin>` resolves repo root even when cwd is a subdir,
    // while test binaries under `<repo>/target/debug/deps/<bin>` stay isolated.
    let dev_repo = dir.path().join("dev-repo");
    write_bundled_resources(&dev_repo, "0.280.1", "dev-body");
    fs::write(dev_repo.join("Cargo.toml"), "[workspace]\n").unwrap();
    let dev_subdir = dev_repo.join("desktop");
    fs::create_dir_all(&dev_subdir).unwrap();
    let dev_exe = dev_repo.join("target").join("debug").join("conflua-server");
    let test_exe = dev_repo
        .join("target")
        .join("debug")
        .join("deps")
        .join("conflua_runtimes-1234");
    assert_eq!(
        resolve_bundled_resources_root(Some(&dev_exe), Some(&dev_subdir)),
        Some(dev_repo.clone())
    );
    assert_eq!(
        resolve_bundled_resources_root(Some(&test_exe), Some(&dev_subdir)),
        None
    );
}

#[test]
fn native_path_joining_and_windows_agy_lock_and_bare_mcp_repair_work_cross_platform() {
    // 1. join_posix_rel & normalize_native_path emit native separators without mixed slashes on Windows.
    let dir = tempdir().unwrap();
    let mixed_stage = dir.path().join("plugin-stage/0.280.1-abc-v6");
    let joined = join_posix_rel(&mixed_stage, CONFLUA_PLUGIN_DIR);
    assert!(joined.ends_with(Path::new("plugins").join("conflua")));
    let normalized = normalize_native_path(&mixed_stage);
    #[cfg(windows)]
    {
        assert!(
            !joined.to_string_lossy().contains('/'),
            "Windows plugin path must not contain forward slashes: {}",
            joined.display()
        );
        assert!(
            !normalized.to_string_lossy().contains('/'),
            "Windows stage path must not contain forward slashes: {}",
            normalized.display()
        );
    }
    #[cfg(not(windows))]
    {
        assert!(!normalized.as_os_str().is_empty());
    }

    // 2. Real agy lock message (even truncated before trailing "Access is denied") triggers Windows lock fallback.
    let real_agy_truncated = "plugin install C:\\Users\\leon\\.conflua\\plugin-stage\\0.280.1\\plugins\\conflua exited with status 1: Error: plugin is in use by another process: another Antigravity process (another agy session, the Antigravity Hub, or the remote-control daemon) is running it; close it and retry: failed to copy plugin: moving the installed plugin C:\\User...";
    assert!(is_agy_windows_lock_error(real_agy_truncated, true));
    assert!(!is_agy_windows_lock_error(real_agy_truncated, false));
    assert!(is_agy_windows_lock_error(
        "rename failed: Access is denied.",
        true
    ));
    assert!(!is_agy_windows_lock_error("invalid plugin manifest", true));

    // 3. Claude bare "conflua" command triggers same-version repair when an absolute CLI exists,
    //    then stays read-only once pointing to an existing absolute CLI with matching args.
    let existing_cli = dir.path().join("conflua-cli.exe");
    fs::write(&existing_cli, b"cli").unwrap();
    let expected_cmd = existing_cli.to_string_lossy().into_owned();
    let expected_args = vec!["mcp".to_string()];

    let claude_bare = json!({
        "id": "conflua@conflua-local",
        "scope": "user",
        "version": "0.192.4",
        "folderVersion": "0.280.1",
        "enabled": true,
        "mcpServers": {
            "conflua": { "command": "conflua", "args": ["mcp"] }
        }
    });
    assert!(needs_same_version_mcp_repair(
        PluginSyncHost::Claude,
        claude_bare.as_object().unwrap(),
        &expected_cmd,
        &expected_args,
    ));

    // Bare expected_command ("conflua") must NOT trigger repair loop.
    assert!(!needs_same_version_mcp_repair(
        PluginSyncHost::Claude,
        claude_bare.as_object().unwrap(),
        "conflua",
        &expected_args,
    ));

    let claude_staged = json!({
        "id": "conflua@conflua-local",
        "scope": "user",
        "version": "0.280.1",
        "folderVersion": "0.280.1",
        "enabled": true,
        "mcpServers": {
            "conflua": { "command": expected_cmd, "args": ["mcp"] }
        }
    });
    assert!(!needs_same_version_mcp_repair(
        PluginSyncHost::Claude,
        claude_staged.as_object().unwrap(),
        &expected_cmd,
        &expected_args,
    ));
}

#[test]
fn stage_rewrites_both_mcp_files_tracks_skill_digest_and_ignores_pycache() {
    let dir = tempdir().unwrap();
    let resources = dir.path().join("resources");
    let stage_root = dir.path().join("plugin-stage");
    write_bundled_resources(&resources, "0.280.1", "v1 body");
    assert!(has_bundled_plugin(&resources));

    // Add ignored __pycache__ and .pyc noise: must not alter stage fingerprint.
    let cache_dir = resources.join(CONFLUA_PLUGIN_DIR).join("__pycache__");
    fs::create_dir_all(&cache_dir).unwrap();
    fs::write(cache_dir.join("foo.pyc"), b"bytecode").unwrap();

    let stage1 = stage_bundled_plugin(
        &resources,
        &stage_root,
        "/opt/conflua/conflua-cli",
        &["mcp".into()],
        "0.280.1",
    )
    .expect("stage 1");
    assert!(stage1
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("0.280.1-"));
    assert!(stage1
        .file_name()
        .unwrap()
        .to_string_lossy()
        .ends_with("-v6"));
    assert!(!stage1.join(CONFLUA_PLUGIN_DIR).join("__pycache__").exists());

    for rel in CONFLUA_PLUGIN_MCP_FILES {
        let parsed: Value =
            serde_json::from_slice(&fs::read(stage1.join(CONFLUA_PLUGIN_DIR).join(rel)).unwrap())
                .unwrap();
        assert_eq!(
            parsed["mcpServers"]["conflua"]["command"],
            "/opt/conflua/conflua-cli"
        );
        assert_eq!(parsed["mcpServers"]["conflua"]["args"], json!(["mcp"]));
    }

    // Removing __pycache__ produces identical stage path.
    fs::remove_dir_all(&cache_dir).unwrap();
    let stage_same = stage_bundled_plugin(
        &resources,
        &stage_root,
        "/opt/conflua/conflua-cli",
        &["mcp".into()],
        "0.280.1",
    )
    .expect("stage same");
    assert_eq!(stage_same, stage1);

    // Changing skill content produces a distinct stage path.
    fs::write(
        resources
            .join(CONFLUA_PLUGIN_DIR)
            .join("skills")
            .join("lead")
            .join("SKILL.md"),
        "---\nname: lead\ndescription: Lead\n---\nv2 updated body\n",
    )
    .unwrap();
    let stage2 = stage_bundled_plugin(
        &resources,
        &stage_root,
        "/opt/conflua/conflua-cli",
        &["mcp".into()],
        "0.280.1",
    )
    .expect("stage 2");
    assert_ne!(stage2, stage1);
}

#[test]
fn marketplace_validation_rejects_foreign_plugins_and_summarize_output_bounds_length() {
    let dir = tempdir().unwrap();
    let resources = dir.path().join("res");
    write_bundled_resources(&resources, "0.280.1", "body");
    assert!(validate_conflua_marketplace(&resources, false).is_ok());
    assert!(validate_conflua_marketplace(&resources, true).is_ok());

    // Foreign plugin entry in Codex marketplace must be rejected.
    fs::write(
        resources.join(CONFLUA_MARKETPLACE_FILE),
        serde_json::to_string(&json!({
            "name": CONFLUA_MARKETPLACE,
            "plugins": [
                { "name": "conflua", "source": { "source": "local", "path": "./plugins/conflua" } },
                { "name": "other", "source": { "source": "local", "path": "./plugins/other" } }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(validate_conflua_marketplace(&resources, false).is_err());

    let long_stderr = format!(
        "{}\n{}\n{}\nfourth line\n",
        "a".repeat(150),
        "b".repeat(150),
        "c".repeat(150)
    );
    let summary = summarize_output(&long_stderr, "fallback");
    assert!(summary.len() <= 300);
    assert!(summary.ends_with("..."));
    assert!(!summary.contains("fourth"));
    assert_eq!(summarize_output("   \n", "  ok   line \n"), "ok line");
}

#[test]
fn sync_directory_in_place_updates_prunes_and_blocks_symlinks() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(src.join("skills").join("lead")).unwrap();
    fs::write(src.join("skills").join("lead").join("SKILL.md"), "new-lead").unwrap();
    fs::write(src.join("keep.txt"), "same").unwrap();

    fs::create_dir_all(dst.join("skills").join("lead")).unwrap();
    fs::create_dir_all(dst.join("stale_dir")).unwrap();
    fs::write(dst.join("skills").join("lead").join("SKILL.md"), "old-lead").unwrap();
    fs::write(dst.join("keep.txt"), "same").unwrap();
    fs::write(dst.join("stale_dir").join("old.txt"), "remove-me").unwrap();

    sync_directory_in_place(&src, &dst).expect("in-place sync");
    assert_eq!(
        fs::read_to_string(dst.join("skills").join("lead").join("SKILL.md")).unwrap(),
        "new-lead"
    );
    assert_eq!(fs::read_to_string(dst.join("keep.txt")).unwrap(), "same");
    assert!(!dst.join("stale_dir").exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, "secret").unwrap();
        let linked = dst.join("keep.txt");
        fs::remove_file(&linked).unwrap();
        symlink(&outside, &linked).unwrap();
        let err = sync_directory_in_place(&src, &dst).unwrap_err();
        assert!(err.contains("linked plugin file"));
        assert_eq!(fs::read_to_string(&outside).unwrap(), "secret");
    }
}

#[cfg(unix)]
mod unix_host_sync_tests {
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::super::host_cli::HostCli;
    use super::super::sync::{agy_install_with_platform, sync_host_with_cli};
    use super::*;

    fn write_exec_py(path: &Path, body: &str) -> PathBuf {
        fs::write(path, format!("#!/usr/bin/env python3\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        path.to_path_buf()
    }

    fn fake_cli_file(dir: &Path) -> PathBuf {
        let cli = dir.join("conflua-cli");
        fs::write(&cli, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        cli
    }

    #[test]
    fn agy_upgrades_preserves_disabled_disables_auto_update_and_handles_skill_drift() {
        let dir = tempdir().unwrap();
        let resources = dir.path().join("resources");
        let stage_root = dir.path().join("plugin-stage");
        let state_file = dir.path().join("agy-state.json");
        let agy_dest = dir.path().join("agy-plugins").join("conflua");
        let cli_bin = fake_cli_file(dir.path());
        write_bundled_resources(&resources, "0.280.1", "latest-skill-body");

        // Seed older 0.247.3 disabled install.
        fs::create_dir_all(agy_dest.join(".antigravity-plugin")).unwrap();
        fs::create_dir_all(agy_dest.join("skills").join("lead")).unwrap();
        fs::write(
            agy_dest.join(AGY_PLUGIN_MANIFEST),
            r#"{"name":"conflua","version":"0.247.3"}"#,
        )
        .unwrap();
        fs::write(
            agy_dest.join("skills").join("lead").join("SKILL.md"),
            "---\nname: lead\n---\nold-body\n",
        )
        .unwrap();
        fs::write(
            &state_file,
            serde_json::to_string(&json!({
                "version": "0.247.3",
                "enabled": false,
                "path": agy_dest,
                "calls": [],
                "autoUpdateEnv": [],
            }))
            .unwrap(),
        )
        .unwrap();

        let fake_agy = write_exec_py(
            &dir.path().join("fake-agy"),
            &format!(
                r#"
import json, os, shutil, sys
from pathlib import Path
state_path = Path({state:?})
dest = Path({dest:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
state["calls"].append(args)
state["autoUpdateEnv"].append(os.environ.get("AGY_CLI_DISABLE_AUTO_UPDATE"))
if args == ["plugin", "list", "--json"]:
    out = [{{"name": "conflua", "version": state["version"], "enabled": state["enabled"], "path": str(dest)}}]
    print(json.dumps(out))
elif args[:2] == ["plugin", "validate"]:
    assert Path(args[2]).is_dir()
elif args[:2] == ["plugin", "install"]:
    src = Path(args[2])
    if dest.exists():
        shutil.rmtree(dest)
    shutil.copytree(src, dest)
    manifest = json.loads((src / ".antigravity-plugin" / "plugin.json").read_text())
    state["version"] = manifest["version"]
    # Simulate host install resetting enabled=True so conflua must restore disabled state.
    state["enabled"] = True
elif args == ["plugin", "disable", "conflua"]:
    state["enabled"] = False
elif args == ["plugin", "enable", "conflua"]:
    state["enabled"] = True
else:
    sys.exit(2)
state_path.write_text(json.dumps(state))
"#,
                state = state_file,
                dest = agy_dest
            ),
        );

        let host = HostCli {
            host: PluginSyncHost::Agy,
            executable: fake_agy.to_string_lossy().into_owned(),
            cwd: dir.path().to_path_buf(),
            env: BTreeMap::new(),
            deadline: Instant::now() + Duration::from_secs(20),
            command_timeout: Duration::from_secs(8),
        };

        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("agy upgrade sync");

        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state["version"], "0.280.1");
        assert_eq!(state["enabled"], false);
        assert!(state["autoUpdateEnv"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v == "true"));
        assert!(
            fs::read_to_string(agy_dest.join("skills").join("lead").join("SKILL.md"))
                .unwrap()
                .contains("latest-skill-body")
        );

        // Second run at same version with matching skills must be read-only (only `plugin list`).
        let calls_before = state["calls"].as_array().unwrap().len();
        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("agy read-only sync");
        let state2: Value =
            serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state2["calls"].as_array().unwrap().len(), calls_before + 1);

        // Mutating bundled skill at same version triggers content-drift refresh.
        fs::write(
            resources
                .join(CONFLUA_PLUGIN_DIR)
                .join("skills")
                .join("lead")
                .join("SKILL.md"),
            "---\nname: lead\n---\ndrifted-hotfix-body\n",
        )
        .unwrap();
        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("agy same-version content drift refresh");
        assert!(
            fs::read_to_string(agy_dest.join("skills").join("lead").join("SKILL.md"))
                .unwrap()
                .contains("drifted-hotfix-body")
        );
    }

    #[test]
    fn agy_windows_lock_falls_back_to_in_place_sync_and_preserves_disabled() {
        let dir = tempdir().unwrap();
        let stage_plugin = dir.path().join("staged").join("conflua");
        let installed_dir = dir.path().join("installed").join("conflua");
        let state_file = dir.path().join("agy-lock-state.json");

        fs::create_dir_all(stage_plugin.join(".antigravity-plugin")).unwrap();
        fs::write(
            stage_plugin.join(AGY_PLUGIN_MANIFEST),
            r#"{"name":"conflua","version":"0.280.1"}"#,
        )
        .unwrap();
        fs::write(stage_plugin.join("new.txt"), "fresh").unwrap();

        fs::create_dir_all(installed_dir.join(".antigravity-plugin")).unwrap();
        fs::write(
            installed_dir.join(AGY_PLUGIN_MANIFEST),
            r#"{"name":"conflua","version":"0.247.3"}"#,
        )
        .unwrap();
        fs::write(&state_file, r#"{"enabled": true, "installAttempts": 0}"#).unwrap();

        let fake_agy = write_exec_py(
            &dir.path().join("fake-agy-lock"),
            &format!(
                r#"
import json, sys
from pathlib import Path
state_path = Path({state:?})
dest = Path({dest:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
if args[:2] == ["plugin", "validate"]:
    pass
elif args[:2] == ["plugin", "install"]:
    state["installAttempts"] += 1
    state_path.write_text(json.dumps(state))
    sys.stderr.write(
        "Error: plugin is in use by another process: another Antigravity process "
        "(another agy session, the Antigravity Hub, or the remote-control daemon) "
        "is running it; close it and retry: failed to copy plugin: moving the installed "
        "plugin " + ("x" * 200) + " aside: rename failed: Access is denied (os error 5)\n"
    )
    sys.exit(1)
elif args == ["plugin", "list", "--json"]:
    m = json.loads((dest / ".antigravity-plugin" / "plugin.json").read_text())
    print(json.dumps([{{"name":"conflua","version":m["version"],"enabled":state["enabled"],"path":str(dest)}}]))
elif args == ["plugin", "disable", "conflua"]:
    state["enabled"] = False
    state_path.write_text(json.dumps(state))
else:
    sys.exit(2)
"#,
                state = state_file,
                dest = installed_dir
            ),
        );

        let host = HostCli {
            host: PluginSyncHost::Agy,
            executable: fake_agy.to_string_lossy().into_owned(),
            cwd: dir.path().to_path_buf(),
            env: BTreeMap::new(),
            deadline: Instant::now() + Duration::from_secs(20),
            command_timeout: Duration::from_secs(8),
        };
        let installed_map = json!({
            "name": "conflua",
            "version": "0.247.3",
            "enabled": false,
            "path": installed_dir,
        })
        .as_object()
        .unwrap()
        .clone();

        // Non-Windows must NOT fall back on Windows lock token.
        let err = agy_install_with_platform(
            &host,
            &stage_plugin,
            Some(&installed_map),
            Some(false),
            false,
        )
        .unwrap_err();
        assert!(err.contains("plugin is in use by another process"));

        // Windows mode retries then falls back to safe in-place sync and restores disabled state.
        agy_install_with_platform(
            &host,
            &stage_plugin,
            Some(&installed_map),
            Some(false),
            true,
        )
        .expect("windows in-place fallback");
        assert_eq!(
            fs::read_to_string(installed_dir.join("new.txt")).unwrap(),
            "fresh"
        );
        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state["enabled"], false);
        assert!(state["installAttempts"].as_u64().unwrap() >= 2);
    }

    #[test]
    fn codex_installs_repoints_heals_missing_marketplace_and_preserves_disabled() {
        let dir = tempdir().unwrap();
        let resources = dir.path().join("resources");
        let stage_root = dir.path().join("plugin-stage");
        let codex_home = dir.path().join("codex-home");
        let state_file = dir.path().join("codex-state.json");
        let cli_bin = fake_cli_file(dir.path());
        fs::create_dir_all(&codex_home).unwrap();
        write_bundled_resources(&resources, "0.280.1", "codex-skill");

        // Start with a missing marketplace source in config.toml so `plugin list` fails initially
        // and Codex must auto-heal via `app-server` config/batchWrite before installing.
        let missing_stage = dir.path().join("deleted-stage");
        fs::write(
            codex_home.join("config.toml"),
            format!(
                "[marketplaces.conflua-local]\nsource_type = \"local\"\nsource = {:?}\n",
                missing_stage.to_string_lossy()
            ),
        )
        .unwrap();
        fs::write(
            &state_file,
            serde_json::to_string(&json!({
                "marketplaceRoot": missing_stage,
                "installed": {
                    "pluginId": "conflua@conflua-local",
                    "name": "conflua",
                    "marketplaceName": "conflua-local",
                    "version": "0.280.1",
                    "enabled": false,
                    "source": { "path": missing_stage.join("plugins/conflua") }
                },
                "configEdits": [],
            }))
            .unwrap(),
        )
        .unwrap();

        let fake_codex = write_exec_py(
            &dir.path().join("fake-codex"),
            &format!(
                r#"
import json, sys
from pathlib import Path
state_path = Path({state:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
if args[:3] == ["app-server", "--listen", "stdio://"]:
    for raw in sys.stdin:
        msg = json.loads(raw)
        method = msg.get("method")
        if method == "initialize":
            print(json.dumps({{"jsonrpc":"2.0","id":msg["id"],"result":{{"ok":True}}}}), flush=True)
        elif method == "config/batchWrite":
            for edit in msg["params"]["edits"]:
                state["configEdits"].append(edit)
                if edit["keyPath"] == "marketplaces.conflua-local.source":
                    state["marketplaceRoot"] = edit["value"]
                elif edit["keyPath"] == "plugins.conflua@conflua-local.enabled":
                    state["installed"]["enabled"] = edit["value"]
            state_path.write_text(json.dumps(state))
            print(json.dumps({{"jsonrpc":"2.0","id":msg["id"],"result":{{"status":"ok"}}}}), flush=True)
    sys.exit(0)
if args == ["plugin", "list", "--marketplace", "conflua-local", "--json"]:
    root = Path(state["marketplaceRoot"])
    if not root.exists():
        sys.stderr.write("marketplace root missing\n")
        sys.exit(1)
    print(json.dumps({{"installed": [state["installed"]]}}))
elif args == ["plugin", "marketplace", "list", "--json"]:
    print(json.dumps({{"marketplaces": [{{"name": "conflua-local", "root": state["marketplaceRoot"]}}]}}))
elif args == ["plugin", "add", "conflua@conflua-local", "--json"]:
    root = Path(state["marketplaceRoot"])
    ver = json.loads((root / "plugins/conflua/.codex-plugin/plugin.json").read_text())["version"]
    state["installed"]["version"] = ver
    state["installed"]["enabled"] = True
    state["installed"]["source"]["path"] = str(root / "plugins/conflua")
    state_path.write_text(json.dumps(state))
    print(json.dumps({{"ok": True}}))
else:
    sys.exit(2)
"#,
                state = state_file
            ),
        );

        let mut env = BTreeMap::new();
        env.insert(
            "CODEX_HOME".to_string(),
            codex_home.to_string_lossy().into_owned(),
        );
        let host = HostCli {
            host: PluginSyncHost::Codex,
            executable: fake_codex.to_string_lossy().into_owned(),
            cwd: dir.path().to_path_buf(),
            env,
            deadline: Instant::now() + Duration::from_secs(30),
            command_timeout: Duration::from_secs(8),
        };

        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("codex heal + sync");

        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state["installed"]["version"], "0.280.1");
        assert_eq!(state["installed"]["enabled"], false);
        let edits = state["configEdits"].as_array().unwrap();
        assert!(edits
            .iter()
            .any(|e| e["keyPath"] == "marketplaces.conflua-local.source"));
        assert!(edits.iter().any(
            |e| e["keyPath"] == "plugins.conflua@conflua-local.enabled" && e["value"] == false
        ));
    }

    #[test]
    fn claude_repairs_same_version_stale_mcp_and_preserves_disabled() {
        let dir = tempdir().unwrap();
        let resources = dir.path().join("resources");
        let stage_root = dir.path().join("plugin-stage");
        let state_file = dir.path().join("claude-state.json");
        let old_folder = dir.path().join("claude-old-cache");
        let cli_bin = fake_cli_file(dir.path());
        write_bundled_resources(&resources, "0.280.1", "claude-skill");

        // Same version 0.280.1, disabled, but folder mcp.json points to a missing binary.
        fs::create_dir_all(old_folder.join(".claude-plugin")).unwrap();
        fs::write(
            old_folder.join(CLAUDE_PLUGIN_MCP),
            serde_json::to_string(&json!({
                "mcpServers": {
                    "conflua": {
                        "command": dir.path().join("gone-conflua-backend"),
                        "args": ["mcp"]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            &state_file,
            serde_json::to_string(&json!({
                "marketplacePath": null,
                "installed": {
                    "id": "conflua@conflua-local",
                    "scope": "user",
                    "version": "0.280.1",
                    "enabled": false,
                    "installPath": old_folder
                },
                "calls": []
            }))
            .unwrap(),
        )
        .unwrap();

        let fake_claude = write_exec_py(
            &dir.path().join("fake-claude"),
            &format!(
                r#"
import json, sys
from pathlib import Path
state_path = Path({state:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
state["calls"].append(args)
if args == ["plugin", "list", "--json"]:
    items = [state["installed"]] if state["installed"] else []
    print(json.dumps(items))
elif args == ["plugin", "marketplace", "list", "--json"]:
    mps = []
    if state["marketplacePath"]:
        mps.append({{"name": "conflua-local", "source": "directory", "path": state["marketplacePath"]}})
    print(json.dumps(mps))
elif args[:3] == ["plugin", "marketplace", "add"]:
    state["marketplacePath"] = args[3]
elif args == ["plugin", "uninstall", "conflua@conflua-local", "--scope", "user"]:
    state["installed"] = None
elif args == ["plugin", "install", "conflua@conflua-local", "--scope", "user"]:
    mp = Path(state["marketplacePath"])
    ver = json.loads((mp / "plugins/conflua/.claude-plugin/plugin.json").read_text())["version"]
    state["installed"] = {{
        "id": "conflua@conflua-local",
        "scope": "user",
        "version": ver,
        "enabled": True,
        "installPath": str(mp / "plugins/conflua"),
    }}
elif args == ["plugin", "disable", "conflua@conflua-local", "--scope", "user"]:
    state["installed"]["enabled"] = False
else:
    sys.exit(2)
state_path.write_text(json.dumps(state))
"#,
                state = state_file
            ),
        );

        let host = HostCli {
            host: PluginSyncHost::Claude,
            executable: fake_claude.to_string_lossy().into_owned(),
            cwd: dir.path().to_path_buf(),
            env: BTreeMap::new(),
            deadline: Instant::now() + Duration::from_secs(20),
            command_timeout: Duration::from_secs(8),
        };

        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("claude same-version mcp repair");

        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state["installed"]["version"], "0.280.1");
        assert_eq!(state["installed"]["enabled"], false);
        let calls = state["calls"].as_array().unwrap();
        assert!(calls.iter().any(|c| c
            == &json!([
                "plugin",
                "uninstall",
                "conflua@conflua-local",
                "--scope",
                "user"
            ])));
        assert!(calls.iter().any(|c| c
            == &json!([
                "plugin",
                "disable",
                "conflua@conflua-local",
                "--scope",
                "user"
            ])));
    }

    #[test]
    fn grok_switches_staged_source_reads_toml_disabled_and_passes_no_auto_update() {
        let dir = tempdir().unwrap();
        let resources = dir.path().join("resources");
        let stage_root = dir.path().join("plugin-stage");
        let grok_home = dir.path().join("grok-home");
        let grok_installed = grok_home.join("installed-plugins").join("conflua");
        let state_file = dir.path().join("grok-state.json");
        let cli_bin = fake_cli_file(dir.path());
        fs::create_dir_all(&grok_installed).unwrap();
        write_bundled_resources(&resources, "0.280.1", "grok-skill");

        fs::write(
            grok_home.join("config.toml"),
            "[plugins]\ndisabled = [\"conflua\"]\n",
        )
        .unwrap();
        fs::write(
            &state_file,
            serde_json::to_string(&json!({
                "version": "0.247.3",
                "source": dir.path().join("old-grok-src"),
                "path": grok_installed,
                "calls": []
            }))
            .unwrap(),
        )
        .unwrap();

        let fake_grok = write_exec_py(
            &dir.path().join("fake-grok"),
            &format!(
                r#"
import json, sys
from pathlib import Path
state_path = Path({state:?})
cfg_path = Path({cfg:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
assert args[0] == "--no-auto-update", f"expected --no-auto-update, got {{args}}"
rest = args[1:]
state["calls"].append(rest)
if rest == ["plugin", "list", "--json"]:
    print(json.dumps({{"plugins": [{{"name": "conflua", "version": state["version"], "source": state["source"], "path": state["path"]}}]}}))
elif rest[:2] == ["plugin", "validate"]:
    assert Path(rest[2]).is_dir()
elif rest == ["plugin", "uninstall", "conflua", "--confirm", "--keep-data"]:
    pass
elif rest[:2] == ["plugin", "install"] and "--trust" in rest:
    src = Path(rest[2])
    ver = json.loads((src / ".claude-plugin/plugin.json").read_text())["version"]
    state["version"] = ver
    state["source"] = str(src)
    cfg_path.write_text('[plugins]\nenabled = ["conflua"]\n')
elif rest == ["plugin", "disable", "conflua"]:
    cfg_path.write_text('[plugins]\ndisabled = ["conflua"]\n')
else:
    sys.exit(2)
state_path.write_text(json.dumps(state))
"#,
                state = state_file,
                cfg = grok_home.join("config.toml")
            ),
        );

        let host = HostCli {
            host: PluginSyncHost::Grok,
            executable: fake_grok.to_string_lossy().into_owned(),
            cwd: dir.path().to_path_buf(),
            env: BTreeMap::new(),
            deadline: Instant::now() + Duration::from_secs(20),
            command_timeout: Duration::from_secs(8),
        };

        sync_host_with_cli(
            &host,
            &resources,
            &stage_root,
            cli_bin.to_str().unwrap(),
            &["mcp".into()],
        )
        .expect("grok sync");

        let state: Value = serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
        assert_eq!(state["version"], "0.280.1");
        assert!(fs::read_to_string(grok_home.join("config.toml"))
            .unwrap()
            .contains("disabled = [\"conflua\"]"));
        let calls = state["calls"].as_array().unwrap();
        assert!(calls
            .iter()
            .any(|c| c == &json!(["plugin", "uninstall", "conflua", "--confirm", "--keep-data"])));
        assert!(calls
            .iter()
            .any(|c| c == &json!(["plugin", "disable", "conflua"])));
    }

    #[test]
    fn missing_host_skips_without_creating_stage_dir() {
        use super::super::sync::sync_host_plugin_blocking_with_env;

        let dir = tempdir().unwrap();
        let resources = dir.path().join("resources");
        let user_root = dir.path().join("user-root");
        let empty_home = dir.path().join("empty-home");
        fs::create_dir_all(&empty_home).unwrap();
        write_bundled_resources(&resources, "0.280.1", "body");

        let missing_bin = dir.path().join("does-not-exist-host");
        let missing_str = missing_bin.to_string_lossy().into_owned();
        let cfg = PluginSyncConfig {
            resources_root: resources,
            user_root: user_root.clone(),
            mcp_command: "conflua".into(),
            mcp_args: vec!["mcp".into()],
            host_timeout: Duration::from_secs(10),
            command_timeout: Duration::from_secs(4),
            resolve_host_prefs: Arc::new(move |_| (missing_str.clone(), String::new())),
        };
        let empty_env = BTreeMap::new();
        assert!(!sync_host_plugin_blocking_with_env(
            PluginSyncHost::Grok,
            &cfg,
            &empty_home,
            &empty_env,
        ));
        assert!(
            !user_root.join("plugin-stage").exists(),
            "unavailable host must not create plugin-stage"
        );
    }
}
