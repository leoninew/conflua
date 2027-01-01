mod binding;
mod context;
mod groups;
mod helpers;
mod lifecycle;
pub mod sessions;
#[cfg(test)]
mod tests;

use axum::routing::{get, patch, post};
use axum::Router;
use conflua_domain::models::HostingMode;
use serde::Deserialize;

use crate::error::deserialize_some;
use crate::state::AppState;

use binding::{add_member, bind_member, unbind_member};
use context::{member_catalog, member_context};
use groups::{create_group, delete_group, get_member_tree, update_group};
use helpers::*;
use lifecycle::{create_member, delete_member, remove_member, update_member};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateGroupBody {
    name: String,
    #[serde(default, alias = "parent_group_id")]
    parent_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UpdateGroupBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some",
        alias = "parent_group_id"
    )]
    parent_group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateMemberBody {
    name: String,
    #[serde(default, alias = "group_id")]
    group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum AddMemberSessionBody {
    #[serde(rename_all = "camelCase")]
    Existing {
        id: String,
        #[serde(default = "default_codex")]
        runtime: String,
        #[serde(default, alias = "hosting_mode")]
        hosting_mode: Option<HostingMode>,
    },
    #[serde(rename_all = "camelCase")]
    New {
        #[serde(default)]
        model: Option<String>,
        #[serde(default = "default_codex")]
        runtime: String,
        #[serde(default, alias = "reasoning_effort")]
        reasoning_effort: Option<String>,
        #[serde(default, alias = "hosting_mode")]
        hosting_mode: Option<HostingMode>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AddMemberBody {
    name: String,
    #[serde(default, alias = "group_id")]
    group_id: Option<String>,
    #[serde(default, alias = "hosting_mode")]
    hosting_mode: Option<HostingMode>,
    session: AddMemberSessionBody,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenameSessionBody {
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UpdateMemberBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "group_id")]
    group_id: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some",
        alias = "target_channel_id"
    )]
    target_channel_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "session_name")]
    session_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "hosting_mode")]
    hosting_mode: Option<Option<HostingMode>>,
}

#[derive(Debug, Deserialize)]
pub(super) struct DeleteGroupQuery {
    #[serde(default, alias = "confirmContents")]
    confirm_contents: bool,
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RemoveMemberBody {
    #[serde(default = "default_true", alias = "close_session")]
    close_session: bool,
    #[serde(default, alias = "expected_session_id")]
    expected_session_id: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BindMemberBody {
    #[serde(alias = "session_id")]
    session_id: String,
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default, alias = "hosting_mode")]
    hosting_mode: Option<HostingMode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ContextBody {
    #[serde(default, alias = "message_id")]
    message_id: Option<String>,
    #[serde(default, alias = "message_seq")]
    message_seq: Option<i64>,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default, alias = "before_seq")]
    before_seq: Option<i64>,
    #[serde(default, alias = "after_seq")]
    after_seq: Option<i64>,
    #[serde(default = "default_limit_50")]
    limit: i64,
}

pub(super) fn default_limit_50() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
pub(super) struct RuntimeQuery {
    #[serde(default = "default_codex")]
    pub(super) runtime: String,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct GetSessionQuery {
    #[serde(default)]
    pub(super) runtime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SessionModelsQuery {
    #[serde(default = "default_codex")]
    pub(super) runtime: String,
    #[serde(default)]
    pub(super) all: bool,
}

pub(super) fn default_codex() -> String {
    "codex".to_string()
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/channel/{channel_id}/member/tree", get(get_member_tree))
        .route("/channel/{channel_id}/member/group", post(create_group))
        .route(
            "/channel/{channel_id}/member/group/{group_id}",
            patch(update_group).delete(delete_group),
        )
        .route("/channel/{channel_id}/member", post(create_member))
        .route("/channel/{channel_id}/member/add", post(add_member))
        .route(
            "/channel/{channel_id}/member/{member_id}",
            patch(update_member).delete(delete_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/bind",
            post(bind_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/unbind",
            post(unbind_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/remove",
            post(remove_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/catalog",
            get(member_catalog),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/context",
            post(member_context),
        )
        .merge(sessions::router())
}
