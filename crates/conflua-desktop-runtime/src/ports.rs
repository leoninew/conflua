use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use conflua_desktop_host::{
    DesktopExitSessionFailure, ExitSessionPort, ExternalEditorPreference, WorkspaceActionResult,
    WorkspaceDirectoryResolver,
};
use conflua_domain::domain_error::DomainErrorKind;
use conflua_domain::models::MemberKind;
use conflua_http::desktop_routes::resolve_git_worktree_path_with_channels;
use conflua_http::ports::RuntimeAdapterPort;
use conflua_storage::{PreferencesStore, Storage};

pub(crate) fn run_async_blocking<F, T>(handle: &tokio::runtime::Handle, fut: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    match tokio::runtime::Handle::try_current() {
        Ok(curr) if curr.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| handle.block_on(fut))
        }
        Ok(_) => {
            let h = handle.clone();
            std::thread::scope(|scope| {
                scope
                    .spawn(move || h.block_on(fut))
                    .join()
                    .expect("desktop runtime blocking bridge thread panicked")
            })
        }
        Err(_) => handle.block_on(fut),
    }
}

pub struct StorageWorkspaceDirectoryResolver {
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    handle: tokio::runtime::Handle,
}

impl StorageWorkspaceDirectoryResolver {
    pub fn new(
        storage: Storage,
        preferences: Arc<PreferencesStore>,
        handle: tokio::runtime::Handle,
    ) -> Self {
        Self {
            storage,
            preferences,
            handle,
        }
    }
}

impl WorkspaceDirectoryResolver for StorageWorkspaceDirectoryResolver {
    fn resolve_workspace_directory(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        let storage = self.storage.clone();
        let room_id = room_id.to_string();
        let channel_id = channel_id.map(ToOwned::to_owned);
        run_async_blocking(&self.handle, async move {
            let room = storage.get_room(&room_id).await.map_err(|err| {
                if err.kind == DomainErrorKind::NotFound {
                    WorkspaceActionResult::err("not_found", "room_not_found")
                } else {
                    WorkspaceActionResult::err("error", "database_unavailable")
                }
            })?;
            if let Some(cid) = channel_id {
                let ch = storage
                    .find_channel(&cid)
                    .await
                    .map_err(|_| WorkspaceActionResult::err("error", "database_unavailable"))?;
                let Some(ch) = ch.filter(|c| c.room_id == room.id) else {
                    return Err(WorkspaceActionResult::err("not_found", "channel_not_found"));
                };
                if !ch.working_path.trim().is_empty() {
                    return Ok(PathBuf::from(ch.working_path));
                }
            }
            Ok(PathBuf::from(room.workspace_path))
        })
    }

    fn resolve_git_worktree_directory(
        &self,
        room_id: &str,
        worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        let storage = self.storage.clone();
        let room_id = room_id.to_string();
        let worktree_root_id = worktree_root_id.to_string();
        run_async_blocking(&self.handle, async move {
            let room = storage.get_room(&room_id).await.map_err(|err| {
                if err.kind == DomainErrorKind::NotFound {
                    WorkspaceActionResult::err("not_found", "room_not_found")
                } else {
                    WorkspaceActionResult::err("error", "database_unavailable")
                }
            })?;
            let channels = storage
                .list_channels(&room.id, Some("active"))
                .await
                .unwrap_or_default();
            resolve_git_worktree_path_with_channels(
                &room.workspace_path,
                &channels,
                &worktree_root_id,
            )
            .ok_or_else(|| WorkspaceActionResult::err("not_found", "workspace_root_not_found"))
        })
    }

    fn editor_preferences(&self) -> (ExternalEditorPreference, String) {
        let prefs = self.preferences.load().unwrap_or_default();
        let pref = match prefs.external_editor.as_deref() {
            Some("vscode") => ExternalEditorPreference::Vscode,
            Some("cursor") => ExternalEditorPreference::Cursor,
            Some("windsurf") => ExternalEditorPreference::Windsurf,
            Some("custom") => ExternalEditorPreference::Custom,
            _ => ExternalEditorPreference::Auto,
        };
        let custom_cmd = prefs.external_editor_command.unwrap_or_default();
        (pref, custom_cmd)
    }
}

pub struct LiveExitSessionPort {
    storage: Storage,
    runtime_adapter: Arc<dyn RuntimeAdapterPort>,
    handle: tokio::runtime::Handle,
}

impl LiveExitSessionPort {
    pub fn new(
        storage: Storage,
        runtime_adapter: Arc<dyn RuntimeAdapterPort>,
        handle: tokio::runtime::Handle,
    ) -> Self {
        Self {
            storage,
            runtime_adapter,
            handle,
        }
    }
}

impl ExitSessionPort for LiveExitSessionPort {
    fn active_session_ids(&self) -> Vec<String> {
        let storage = self.storage.clone();
        let runtime_adapter = Arc::clone(&self.runtime_adapter);
        run_async_blocking(&self.handle, async move {
            let mut active = BTreeSet::new();
            if let Ok(rooms) = storage.list_rooms().await {
                for room in rooms {
                    let Ok(channels) = storage.list_channels(&room.id, Some("active")).await else {
                        continue;
                    };
                    for ch in channels {
                        let Ok(members) = storage.list_members(&room.id, &ch.id, false).await
                        else {
                            continue;
                        };
                        for member in members {
                            if member.kind == MemberKind::Agent && member.deleted_at.is_none() {
                                if let Some(sid) = member.session_id {
                                    let trimmed = sid.trim();
                                    if !trimmed.is_empty() {
                                        active.insert(trimmed.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Ok(managed) = runtime_adapter.active_managed_session_ids().await {
                for sid in managed {
                    let trimmed = sid.trim();
                    if !trimmed.is_empty() {
                        active.insert(trimmed.to_string());
                    }
                }
            }
            active.into_iter().collect()
        })
    }

    fn close_active_sessions(&self) -> Result<Vec<DesktopExitSessionFailure>, String> {
        let session_ids = self.active_session_ids();
        if session_ids.is_empty() {
            return Ok(Vec::new());
        }
        let storage = self.storage.clone();
        let runtime_adapter = Arc::clone(&self.runtime_adapter);
        run_async_blocking(&self.handle, async move {
            // Close all active runtime sessions concurrently so multi-agent exits do not
            // serialize into the Tauri shell's 8-second shutdown deadline.
            let close_futures = session_ids.into_iter().map(|sid| {
                let storage = storage.clone();
                let runtime_adapter = Arc::clone(&runtime_adapter);
                async move {
                    let mut resolved_runtime = "unknown".to_string();
                    if let Ok(Some(runtime)) = storage.find_session_runtime(&sid).await {
                        let trimmed = runtime.trim();
                        if !trimmed.is_empty() {
                            runtime_adapter.remember_session_runtime(&sid, trimmed);
                            resolved_runtime = trimmed.to_string();
                        }
                    }
                    match runtime_adapter.close_session(&sid).await {
                        Ok(_) => Ok((sid, resolved_runtime)),
                        Err(err)
                            if err.code == "session_not_found"
                                || err.kind == DomainErrorKind::NotFound =>
                        {
                            Ok((sid, resolved_runtime))
                        }
                        Err(err) => {
                            let status = if matches!(
                                err.kind,
                                DomainErrorKind::Unavailable | DomainErrorKind::Internal
                            ) || err.code == "session_close_unknown"
                            {
                                "unknown"
                            } else {
                                "rejected"
                            };
                            Err(DesktopExitSessionFailure::new(sid, err.code, status))
                        }
                    }
                }
            });

            let mut failures = Vec::new();
            let mut closed: Vec<(String, String)> = Vec::new();
            for outcome in futures_util::future::join_all(close_futures).await {
                match outcome {
                    Ok(pair) => closed.push(pair),
                    Err(failure) => failures.push(failure),
                }
            }

            let offline_futures = closed.into_iter().map(|(sid, runtime)| {
                let storage = storage.clone();
                async move {
                    if let Err(err) = storage
                        .mark_session_and_members_offline_now(&sid, "会话已关闭", &runtime)
                        .await
                    {
                        tracing::warn!(
                            session_id = %sid,
                            error = %err,
                            "unable to persist desktop exit session as offline"
                        );
                        Some(DesktopExitSessionFailure::new(
                            sid,
                            "session_offline_update_failed",
                            "unknown",
                        ))
                    } else {
                        None
                    }
                }
            });
            failures.extend(
                futures_util::future::join_all(offline_futures)
                    .await
                    .into_iter()
                    .flatten(),
            );
            Ok(failures)
        })
    }
}
