mod bootstrap;
mod delivery;
mod delivery_images;
mod port;
#[cfg(test)]
mod tests;

use std::time::Duration;

pub use bootstrap::{
    resolve_sqlite_dispatch_lock_path, start_live_runtimes, start_live_runtimes_with_schema,
    start_live_runtimes_with_schema_and_images_root,
    start_live_runtimes_with_schema_images_and_exe, RuntimeBackgroundHandle,
    StoragePresenceRefresher,
};
pub use delivery::StorageDeliveryCoordinator;
pub(crate) use delivery_images::project_delivery_content_and_images;
pub(crate) use port::lookup_adapter_external_sessions;
pub use port::LiveRuntimeAdapter;

pub(super) const UNCERTAIN_SUBMISSION_ERROR: &str = "提交结果未知，请先核查会话再决定是否重发";
pub(super) const DEFAULT_DEFERRED_REASON: &str = "投递暂时不可用，稍后重试";
pub(super) const EXTERNAL_SESSION_COLLISION_NOTE: &str =
    "检测到该会话近期在外部终端活跃，已延迟自动拉起以避免进程冲突；建议切换为外部会话（external）模式";
pub(super) const DEFER_RETRY_MAX_SECONDS: i64 = 30;

pub(super) const ACTIVATION_CHECK_COOLDOWN: Duration = Duration::from_secs(2);
pub(super) const ACTIVATION_CHECK_PRUNE_AFTER: Duration = Duration::from_secs(60);
pub(super) const ACTIVATION_REQUESTED_NOTE: &str = "已请求启动原队列首项，等待接收确认";
pub(super) const ACTIVATION_REJECTED_NOTE: &str = "已入队；启动请求未被接受，继续核验原会话输入";
pub(super) const ACTIVATION_UNKNOWN_NOTE: &str = "已入队；无法确认队列启动结果，不重复启动或提交";
