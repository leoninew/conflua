use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use crate::dispatch::lock::DispatchLock;
use crate::traits::{BoxFuture, DeliveryReceipt, DeliveryRequest};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationWork {
    pub session_id: String,
    pub delivery_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedDelivery {
    pub request: DeliveryRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryOutcomeKind {
    #[default]
    Submitted,
    Deferred,
    Unknown,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryOutcome {
    pub delivery_id: String,
    pub target_session_id: String,
    #[serde(default)]
    pub kind: DeliveryOutcomeKind,
    pub receipt: Option<DeliveryReceipt>,
    pub error: Option<String>,
}

/// Persistence/runtime seam consumed by `DeliveryRunner` (implemented in `T22`).
pub trait DeliveryCoordinator: Send + Sync {
    fn recover<'a>(&'a self) -> BoxFuture<'a, Result<(), String>>;

    fn claim_activation<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ActivationWork>, String>>;

    fn check_activation<'a>(&'a self, work: ActivationWork) -> BoxFuture<'a, ()>;

    fn claim_delivery<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ClaimedDelivery>, String>>;

    fn submit<'a>(&'a self, work: ClaimedDelivery) -> BoxFuture<'a, Option<DeliveryOutcome>>;

    fn complete<'a>(&'a self, outcome: DeliveryOutcome) -> BoxFuture<'a, ()>;

    fn unconfirmed_inputs<'a>(
        &'a self,
    ) -> BoxFuture<'a, Result<HashMap<String, Vec<String>>, String>>;

    fn observe<'a>(&'a self, session_id: String, client_ids: Vec<String>) -> BoxFuture<'a, ()>;
}

#[derive(Debug, Clone)]
pub struct DeliveryRunnerConfig {
    pub concurrency: usize,
    pub poll_interval: Duration,
    pub lock_retry_interval: Duration,
    pub lock_verify_interval: Duration,
    pub observation_interval: Duration,
    pub complete_delay: Duration,
}

const DEFAULT_IDLE_POLL_INTERVAL: Duration = Duration::from_millis(2_000);

impl Default for DeliveryRunnerConfig {
    fn default() -> Self {
        Self {
            concurrency: 4,
            poll_interval: DEFAULT_IDLE_POLL_INTERVAL,
            lock_retry_interval: Duration::from_millis(500),
            lock_verify_interval: Duration::from_secs(30),
            observation_interval: Duration::from_secs(2),
            complete_delay: Duration::ZERO,
        }
    }
}

enum TaskResult {
    Submission {
        task_id: u64,
        outcome: Option<DeliveryOutcome>,
    },
    Activation {
        task_id: u64,
    },
    Complete {
        task_id: u64,
    },
    Observation {
        task_id: u64,
    },
}

/// Bounded-concurrency background delivery dispatcher with lock verification and recovery.
pub struct DeliveryRunner {
    stop: Arc<AtomicBool>,
    notify: Arc<Notify>,
    handle: Option<JoinHandle<()>>,
}

impl DeliveryRunner {
    pub fn start(
        coordinator: Arc<dyn DeliveryCoordinator>,
        lock: Arc<dyn DispatchLock>,
        config: DeliveryRunnerConfig,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let stop_bg = Arc::clone(&stop);
        let notify_bg = Arc::clone(&notify);
        let concurrency = config.concurrency.max(1);

        let handle = tokio::spawn(async move {
            let mut lost_lock = false;
            while !stop_bg.load(Ordering::SeqCst) {
                if !lock.acquire().await {
                    let _ = tokio::time::timeout(config.lock_retry_interval, notify_bg.notified())
                        .await;
                    continue;
                }
                if stop_bg.load(Ordering::SeqCst) {
                    lock.release().await;
                    return;
                }
                if lost_lock {
                    tracing::info!("queue dispatcher reacquired dispatch lock");
                    lost_lock = false;
                }
                if let Err(err) = coordinator.recover().await {
                    tracing::error!(error = %err, "unable to recover deliveries; releasing dispatch lock");
                    lock.release().await;
                    if !stop_bg.load(Ordering::SeqCst) {
                        let _ =
                            tokio::time::timeout(config.lock_retry_interval, notify_bg.notified())
                                .await;
                    }
                    continue;
                }

                let mut tasks: JoinSet<TaskResult> = JoinSet::new();
                let mut active_submissions: HashMap<u64, String> = HashMap::new();
                let mut active_observations: HashMap<u64, String> = HashMap::new();
                let mut pending_results: HashMap<String, (DeliveryOutcome, Instant)> =
                    HashMap::new();
                let mut due_observations: HashMap<String, Vec<String>> = HashMap::new();
                let mut next_task_id: u64 = 0;
                let mut next_observation = Instant::now();
                let mut next_lock_verify = Instant::now() + config.lock_verify_interval;
                let mut prefer_observation = true;
                let mut prefer_activation = true;
                let mut idle_cycles: u32 = 0;
                let idle_poll_max = config.poll_interval.max(DEFAULT_IDLE_POLL_INTERVAL);

                while !stop_bg.load(Ordering::SeqCst) {
                    let mut did_work = false;
                    if Instant::now() >= next_lock_verify {
                        if !lock.verify().await {
                            tracing::warn!(
                                "queue dispatcher lost dispatch lock; draining active tasks"
                            );
                            lost_lock = true;
                            break;
                        }
                        next_lock_verify = Instant::now() + config.lock_verify_interval;
                    }

                    // Drain finished tasks without blocking.
                    while let Some(res) = tasks.try_join_next() {
                        did_work = true;
                        handle_task_result(
                            res,
                            &mut active_submissions,
                            &mut active_observations,
                            &mut pending_results,
                            config.complete_delay,
                        );
                    }

                    if Instant::now() >= next_observation {
                        match coordinator.unconfirmed_inputs().await {
                            Ok(pending) => {
                                due_observations.retain(|sid, _| pending.contains_key(sid));
                                let busy_obs: HashSet<&String> =
                                    active_observations.values().collect();
                                for (sid, ids) in pending {
                                    if !busy_obs.contains(&sid) {
                                        due_observations.insert(sid, ids);
                                    }
                                }
                            }
                            Err(err) => {
                                tracing::error!(error = %err, "unable to read unconfirmed inputs");
                            }
                        }
                        next_observation = Instant::now() + config.observation_interval;
                    }

                    while tasks.len() < concurrency && !stop_bg.load(Ordering::SeqCst) {
                        let ready_result_sid =
                            pending_results.iter().find_map(|(sid, (_, due))| {
                                (*due <= Instant::now()).then(|| sid.clone())
                            });
                        if let Some(sid) = ready_result_sid {
                            if !prefer_observation || due_observations.is_empty() {
                                if let Some((outcome, _)) = pending_results.remove(&sid) {
                                    next_task_id += 1;
                                    let tid = next_task_id;
                                    active_submissions.insert(tid, sid);
                                    let coord = Arc::clone(&coordinator);
                                    tasks.spawn(async move {
                                        coord.complete(outcome).await;
                                        TaskResult::Complete { task_id: tid }
                                    });
                                    did_work = true;
                                    prefer_observation = true;
                                    continue;
                                }
                            }
                        }

                        if !prefer_observation || due_observations.is_empty() {
                            let mut excluded: HashSet<String> =
                                active_submissions.values().cloned().collect();
                            excluded.extend(pending_results.keys().cloned());

                            let mut spawned = false;
                            if prefer_activation {
                                if let Ok(Some(act)) = coordinator.claim_activation(&excluded).await
                                {
                                    next_task_id += 1;
                                    let tid = next_task_id;
                                    active_submissions.insert(tid, act.session_id.clone());
                                    let coord = Arc::clone(&coordinator);
                                    tasks.spawn(async move {
                                        coord.check_activation(act).await;
                                        TaskResult::Activation { task_id: tid }
                                    });
                                    prefer_activation = false;
                                    prefer_observation = true;
                                    spawned = true;
                                }
                            }
                            if !spawned {
                                match coordinator.claim_delivery(&excluded).await {
                                    Ok(Some(work)) => {
                                        next_task_id += 1;
                                        let tid = next_task_id;
                                        active_submissions
                                            .insert(tid, work.request.target_session_id.clone());
                                        let coord = Arc::clone(&coordinator);
                                        tasks.spawn(async move {
                                            let outcome = coord.submit(work).await;
                                            TaskResult::Submission {
                                                task_id: tid,
                                                outcome,
                                            }
                                        });
                                        prefer_activation = true;
                                        prefer_observation = true;
                                        spawned = true;
                                    }
                                    Ok(None) => {
                                        if !prefer_activation {
                                            if let Ok(Some(act)) =
                                                coordinator.claim_activation(&excluded).await
                                            {
                                                next_task_id += 1;
                                                let tid = next_task_id;
                                                active_submissions
                                                    .insert(tid, act.session_id.clone());
                                                let coord = Arc::clone(&coordinator);
                                                tasks.spawn(async move {
                                                    coord.check_activation(act).await;
                                                    TaskResult::Activation { task_id: tid }
                                                });
                                                prefer_activation = false;
                                                prefer_observation = true;
                                                spawned = true;
                                            }
                                        }
                                    }
                                    Err(err) => {
                                        tracing::error!(error = %err, "unable to claim delivery");
                                    }
                                }
                            }
                            if spawned {
                                did_work = true;
                                continue;
                            }
                        }

                        if let Some(sid) = due_observations.keys().next().cloned() {
                            if let Some(ids) = due_observations.remove(&sid) {
                                next_task_id += 1;
                                let tid = next_task_id;
                                active_observations.insert(tid, sid.clone());
                                let coord = Arc::clone(&coordinator);
                                tasks.spawn(async move {
                                    coord.observe(sid, ids).await;
                                    TaskResult::Observation { task_id: tid }
                                });
                                did_work = true;
                                prefer_observation = false;
                                continue;
                            }
                        }
                        break;
                    }

                    if did_work
                        || !tasks.is_empty()
                        || !pending_results.is_empty()
                        || !due_observations.is_empty()
                    {
                        idle_cycles = 0;
                    } else {
                        idle_cycles = idle_cycles.saturating_add(1);
                    }

                    let shift = idle_cycles.saturating_sub(1).min(4);
                    let effective_poll = config
                        .poll_interval
                        .saturating_mul(1u32 << shift)
                        .min(idle_poll_max);

                    let now = Instant::now();
                    let mut wait_duration =
                        effective_poll.min(next_lock_verify.saturating_duration_since(now));
                    if let Some(earliest_due) = pending_results.values().map(|(_, due)| *due).min()
                    {
                        wait_duration =
                            wait_duration.min(earliest_due.saturating_duration_since(now));
                    }

                    tokio::select! {
                        Some(res) = tasks.join_next(), if !tasks.is_empty() => {
                            idle_cycles = 0;
                            handle_task_result(
                                res,
                                &mut active_submissions,
                                &mut active_observations,
                                &mut pending_results,
                                config.complete_delay,
                            );
                        }
                        waited = tokio::time::timeout(wait_duration, notify_bg.notified()) => {
                            if waited.is_ok() {
                                // Explicit wakeup (e.g. new push message published): reset backoff immediately.
                                idle_cycles = 0;
                            }
                        }
                    }
                }

                // Drain in-flight tasks before releasing lock.
                while let Some(res) = tasks.join_next().await {
                    handle_task_result(
                        res,
                        &mut active_submissions,
                        &mut active_observations,
                        &mut pending_results,
                        config.complete_delay,
                    );
                }
                lock.release().await;
            }
        });

        Self {
            stop,
            notify,
            handle: Some(handle),
        }
    }

    pub fn wake(&self) {
        self.notify.notify_one();
    }

    /// Return a lightweight, clone-free wakeup callback that notifies the runner loop immediately.
    pub fn wake_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        let notify = Arc::clone(&self.notify);
        Arc::new(move || notify.notify_one())
    }

    pub async fn close(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.notify.notify_one();
        if let Some(handle) = self.handle.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), handle).await;
        }
    }
}

fn handle_task_result(
    res: Result<TaskResult, tokio::task::JoinError>,
    active_submissions: &mut HashMap<u64, String>,
    active_observations: &mut HashMap<u64, String>,
    pending_results: &mut HashMap<String, (DeliveryOutcome, Instant)>,
    complete_delay: Duration,
) {
    let Ok(item) = res else {
        tracing::error!("dispatch worker task panicked");
        return;
    };
    match item {
        TaskResult::Submission { task_id, outcome } => {
            active_submissions.remove(&task_id);
            if let Some(out) = outcome {
                pending_results.insert(
                    out.target_session_id.clone(),
                    (out, Instant::now() + complete_delay),
                );
            }
        }
        TaskResult::Activation { task_id } | TaskResult::Complete { task_id } => {
            active_submissions.remove(&task_id);
        }
        TaskResult::Observation { task_id } => {
            active_observations.remove(&task_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::lock::FileDispatchLock;
    use crate::traits::SubmissionMethod;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;
    use tempfile::tempdir;

    struct FakeCoordinator {
        recovered: AtomicUsize,
        queue: Mutex<VecDeque<ClaimedDelivery>>,
        completed: Mutex<Vec<String>>,
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
    }

    impl DeliveryCoordinator for FakeCoordinator {
        fn recover<'a>(&'a self) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async move {
                self.recovered.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }

        fn claim_activation<'a>(
            &'a self,
            _excluded: &'a HashSet<String>,
        ) -> BoxFuture<'a, Result<Option<ActivationWork>, String>> {
            Box::pin(async { Ok(None) })
        }

        fn check_activation<'a>(&'a self, _work: ActivationWork) -> BoxFuture<'a, ()> {
            Box::pin(async {})
        }

        fn claim_delivery<'a>(
            &'a self,
            excluded: &'a HashSet<String>,
        ) -> BoxFuture<'a, Result<Option<ClaimedDelivery>, String>> {
            Box::pin(async move {
                let mut q = self.queue.lock().unwrap();
                let pos = q
                    .iter()
                    .position(|w| !excluded.contains(&w.request.target_session_id));
                Ok(pos.and_then(|i| q.remove(i)))
            })
        }

        fn submit<'a>(&'a self, work: ClaimedDelivery) -> BoxFuture<'a, Option<DeliveryOutcome>> {
            Box::pin(async move {
                let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_in_flight.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(40)).await;
                self.in_flight.fetch_sub(1, Ordering::SeqCst);
                Some(DeliveryOutcome {
                    delivery_id: work.request.delivery_id,
                    target_session_id: work.request.target_session_id,
                    kind: DeliveryOutcomeKind::Submitted,
                    receipt: Some(DeliveryReceipt {
                        submission_id: "sub-1".into(),
                        method: SubmissionMethod::Queue,
                        raw: serde_json::Value::Null,
                    }),
                    error: None,
                })
            })
        }

        fn complete<'a>(&'a self, outcome: DeliveryOutcome) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.completed.lock().unwrap().push(outcome.delivery_id);
            })
        }

        fn unconfirmed_inputs<'a>(
            &'a self,
        ) -> BoxFuture<'a, Result<HashMap<String, Vec<String>>, String>> {
            Box::pin(async { Ok(HashMap::new()) })
        }

        fn observe<'a>(&'a self, _sid: String, _ids: Vec<String>) -> BoxFuture<'a, ()> {
            Box::pin(async {})
        }
    }

    fn make_delivery(id: &str, sid: &str) -> ClaimedDelivery {
        ClaimedDelivery {
            request: DeliveryRequest {
                delivery_id: id.into(),
                channel_id: "ch1".into(),
                sender_channel_id: None,
                message_seq: 1,
                sender: "u1".into(),
                recipient: "a1".into(),
                target_session_id: sid.into(),
                client_message_id: format!("c-{id}"),
                workspace_path: "/tmp".into(),
                content: "hi".into(),
                refer_message_seq: None,
                capabilities: vec![],
                images: vec![],
                steer_if_active: false,
                preferred_reasoning_effort: None,
                prompt_mode: crate::traits::PromptMode::Collaboration,
                direct_context_header: None,
            },
        }
    }

    #[tokio::test]
    async fn delivery_runner_recovers_and_dispatches_concurrently_per_session() {
        let dir = tempdir().unwrap();
        let lock = Arc::new(FileDispatchLock::new(dir.path().join("test.db")));
        let coord = Arc::new(FakeCoordinator {
            recovered: AtomicUsize::new(0),
            queue: Mutex::new(VecDeque::from([
                make_delivery("d1", "s1"),
                make_delivery("d2", "s2"),
                make_delivery("d3", "s1"),
            ])),
            completed: Mutex::new(Vec::new()),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
        });
        let runner = DeliveryRunner::start(
            coord.clone(),
            lock,
            DeliveryRunnerConfig {
                concurrency: 2,
                poll_interval: Duration::from_millis(15),
                complete_delay: Duration::from_millis(10),
                ..Default::default()
            },
        );
        for _ in 0..40 {
            if coord.completed.lock().unwrap().len() == 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        runner.close().await;

        assert_eq!(coord.recovered.load(Ordering::SeqCst), 1);
        assert_eq!(coord.max_in_flight.load(Ordering::SeqCst), 2);
        let mut done = coord.completed.lock().unwrap().clone();
        done.sort();
        assert_eq!(done, vec!["d1", "d2", "d3"]);
    }

    #[tokio::test]
    async fn delivery_runner_wake_handle_wakes_long_poll_loop_immediately() {
        let dir = tempdir().unwrap();
        let lock = Arc::new(FileDispatchLock::new(dir.path().join("wake.db")));
        let coord = Arc::new(FakeCoordinator {
            recovered: AtomicUsize::new(0),
            queue: Mutex::new(VecDeque::new()),
            completed: Mutex::new(Vec::new()),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
        });
        let runner = DeliveryRunner::start(
            coord.clone(),
            lock,
            DeliveryRunnerConfig {
                concurrency: 1,
                poll_interval: Duration::from_secs(30),
                complete_delay: Duration::from_millis(5),
                ..Default::default()
            },
        );
        let wake = runner.wake_handle();

        // Let the runner enter its long poll wait.
        tokio::time::sleep(Duration::from_millis(40)).await;
        let start = Instant::now();
        coord
            .queue
            .lock()
            .unwrap()
            .push_back(make_delivery("d-wake", "s1"));
        wake();

        for _ in 0..40 {
            if coord.completed.lock().unwrap().len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let elapsed = start.elapsed();
        runner.close().await;

        assert_eq!(
            coord.completed.lock().unwrap().as_slice(),
            &["d-wake".to_string()]
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "expected wake_handle to trigger dispatch immediately, took {elapsed:?}"
        );
    }

    #[test]
    fn delivery_runner_default_config_uses_idle_poll_and_zero_complete_delay() {
        let cfg = DeliveryRunnerConfig::default();
        assert_eq!(cfg.poll_interval, Duration::from_millis(2_000));
        assert_eq!(cfg.complete_delay, Duration::ZERO);
    }
}
