//! Opt-in PostgreSQL integration tests exercising real PG locks, timeout guardrails,
//! `dispatch_leases` short transactions, and concurrent atomic write paths against an
//! isolated temporary schema that is always dropped on completion.
//!
//! Run with:
//! `CONFLUA_TEST_POSTGRES_URL="postgresql://..." cargo test -p conflua-storage --test postgres_integration -- --nocapture`

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use conflua_domain::models::{
    CapabilityReference, Channel, ChannelStatus, Delivery, DeliveryStatus, Member,
    MemberContextQuery, MemberGroup, MemberKind, Message, Presence, Room, Session, Task,
    TaskStatus, WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::repo::locks::{
    begin_pg_lease, begin_pg_write, lock_channel_pg, lock_channels_pg, lock_room_channels_pg,
    lock_room_pg, lock_workspace_pg,
};
use conflua_storage::{
    migrate_postgres, normalize_database_url, open_postgres_pool_with_config, DbPool,
    ParsedDatabaseUrl, PostgresPoolConfig, PublishOutcome, Storage,
};
use sqlx::{PgPool, Row};

fn resolve_pg_test_url() -> Option<String> {
    let raw = std::env::var("CONFLUA_TEST_POSTGRES_URL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match normalize_database_url(trimmed, Path::new(".")).expect("valid CONFLUA_TEST_POSTGRES_URL")
    {
        ParsedDatabaseUrl::Postgres { url, .. } => Some(url),
        ParsedDatabaseUrl::Sqlite { .. } => {
            panic!("CONFLUA_TEST_POSTGRES_URL must be a PostgreSQL URL")
        }
    }
}

async fn setup_isolated_pg_schema(pg_url: &str, tag: &str) -> (String, PgPool, Storage) {
    let suffix = new_tsid().to_ascii_lowercase();
    let schema = format!("tmp_pg_{tag}_{suffix}");
    assert!(schema.len() <= 63);

    let mut admin_cfg = PostgresPoolConfig::new(pg_url);
    admin_cfg.schema = "public".to_string();
    admin_cfg.max_connections = 2;
    let admin_pool = open_postgres_pool_with_config(&admin_cfg)
        .await
        .expect("connect to PostgreSQL admin pool");

    sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&admin_pool)
        .await
        .expect("create isolated temporary test schema");

    let mut cfg = PostgresPoolConfig::new(pg_url);
    cfg.schema = schema.clone();
    cfg.max_connections = 8;
    let pool = open_postgres_pool_with_config(&cfg)
        .await
        .expect("connect to isolated schema pool");

    migrate_postgres(&pool, &schema)
        .await
        .expect("migrate temporary PostgreSQL schema");

    (schema, admin_pool, Storage::new(DbPool::Postgres(pool)))
}

async fn teardown_isolated_pg_schema(schema: &str, admin_pool: PgPool, storage: Storage) {
    storage.pool().close().await;
    let _ = sqlx::query(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
        .execute(&admin_pool)
        .await;
    admin_pool.close().await;
}

async fn run_with_temp_schema<F, Fut>(tag: &str, test_fn: F)
where
    F: FnOnce(String, Storage) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let Some(pg_url) = resolve_pg_test_url() else {
        eprintln!("skipping PostgreSQL integration test: CONFLUA_TEST_POSTGRES_URL is not set");
        return;
    };
    let (schema, admin_pool, storage) = setup_isolated_pg_schema(&pg_url, tag).await;
    let test_storage = storage.clone();
    let test_schema = schema.clone();
    let outcome = tokio::spawn(async move { test_fn(test_schema, test_storage).await }).await;
    teardown_isolated_pg_schema(&schema, admin_pool, storage).await;
    if let Err(join_err) = outcome {
        if join_err.is_panic() {
            std::panic::resume_unwind(join_err.into_panic());
        }
        panic!("test task cancelled: {join_err}");
    }
}

async fn seed_room_channel_members(
    storage: &Storage,
    ws_suffix: &str,
) -> (String, String, String, String, String) {
    let now = Utc::now();
    let room_id = new_tsid();
    let ws = format!("/tmp/pg-test-{ws_suffix}");
    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: format!("PG Room {ws_suffix}"),
            workspace_path: ws.clone(),
            raw_workspace_path: ws.clone(),
            description: "pg test room".into(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();

    let chan_id = new_tsid();
    storage
        .insert_channel(&Channel {
            id: chan_id.clone(),
            room_id: room_id.clone(),
            name: "main".into(),
            description: "".into(),
            working_path: ws,
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: Some("main".into()),
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        })
        .await
        .unwrap();

    let session_id = format!("pg-sess-{ws_suffix}");
    storage
        .upsert_session(
            &room_id,
            &Session {
                id: session_id.clone(),
                name: "PG Worker".into(),
                provider: "openai".into(),
                runtime: "codex".into(),
                model: Some("gpt-5".into()),
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: true,
            },
        )
        .await
        .unwrap();

    let human_id = new_tsid();
    storage
        .insert_member(
            &room_id,
            &chan_id,
            &Member {
                id: human_id.clone(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用".into(),
                presence: Presence::Available,
                activity: "online".into(),
                activity_source: "ui".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let agent_id = new_tsid();
    storage
        .insert_member(
            &room_id,
            &chan_id,
            &Member {
                id: agent_id.clone(),
                kind: MemberKind::Agent,
                session_id: Some(session_id.clone()),
                group_id: None,
                name: "Worker".into(),
                initials: "WK".into(),
                presence: Presence::Available,
                activity: "ready".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    (room_id, chan_id, human_id, agent_id, session_id)
}

#[tokio::test]
async fn pg_timeouts_lock_primitives_and_55p03_database_busy_mapping() {
    run_with_temp_schema("locks", |schema, storage| async move {
        let DbPool::Postgres(pg_pool) = storage.pool() else {
            panic!("expected postgres pool");
        };

        // 1. Verify after_connect search_path and idle_in_transaction_session_timeout = 60s
        let search_path: String = sqlx::query_scalar("SHOW search_path")
            .fetch_one(pg_pool)
            .await
            .unwrap();
        assert!(
            search_path.contains(&schema),
            "expected search_path to contain {schema}, got {search_path}"
        );
        let idle_in_tx: String = sqlx::query_scalar("SHOW idle_in_transaction_session_timeout")
            .fetch_one(pg_pool)
            .await
            .unwrap();
        assert_eq!(idle_in_tx, "1min");

        // 2. Verify begin_pg_write sets lock_timeout=30s and statement_timeout=60s
        {
            let mut tx = begin_pg_write(pg_pool).await.unwrap();
            let lock_to: String = sqlx::query_scalar("SHOW lock_timeout")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            let stmt_to: String = sqlx::query_scalar("SHOW statement_timeout")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(lock_to, "30s");
            assert_eq!(stmt_to, "1min");
            tx.rollback().await.unwrap();
        }

        // 3. Verify begin_pg_lease sets lock_timeout=5s and statement_timeout=10s
        {
            let mut tx = begin_pg_lease(pg_pool).await.unwrap();
            let lock_to: String = sqlx::query_scalar("SHOW lock_timeout")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            let stmt_to: String = sqlx::query_scalar("SHOW statement_timeout")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(lock_to, "5s");
            assert_eq!(stmt_to, "10s");
            tx.rollback().await.unwrap();
        }

        // 4. Exercise Level 0 -> Level 1 -> Level 2 ordered lock primitives (including UNNEST batch)
        let (room_id, chan_a, _, _, _) = seed_room_channel_members(&storage, "locks").await;
        let chan_b = new_tsid();
        storage
            .insert_channel(&Channel {
                id: chan_b.clone(),
                room_id: room_id.clone(),
                name: "secondary".into(),
                description: "".into(),
                working_path: "/tmp/pg-test-locks".into(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(Utc::now()),
                archived_at: None,
            })
            .await
            .unwrap();

        {
            let mut tx = begin_pg_write(pg_pool).await.unwrap();
            lock_workspace_pg(&mut tx, "/tmp/pg-test-locks")
                .await
                .unwrap();
            lock_room_pg(&mut tx, &room_id).await.unwrap();
            lock_channels_pg(
                &mut tx,
                &[
                    (room_id.clone(), chan_b.clone()),
                    (room_id.clone(), chan_a.clone()),
                    (room_id.clone(), chan_b.clone()),
                ],
            )
            .await
            .unwrap();
            lock_room_channels_pg(&mut tx, &room_id).await.unwrap();
            tx.commit().await.unwrap();
        }

        // 5. Verify 55P03 lock timeout maps cleanly to DomainError `database_busy` (503)
        let mut holder = begin_pg_write(pg_pool).await.unwrap();
        lock_channel_pg(&mut holder, &room_id, &chan_a)
            .await
            .unwrap();

        let mut contender = pg_pool.begin().await.unwrap();
        sqlx::query("SET LOCAL lock_timeout = '100ms'")
            .execute(&mut *contender)
            .await
            .unwrap();
        let err = lock_channel_pg(&mut contender, &room_id, &chan_a)
            .await
            .expect_err("expected 55P03 lock timeout");
        assert_eq!(err.code, "database_busy");
        assert_eq!(err.kind.http_status(), 503);

        contender.rollback().await.unwrap();
        holder.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn pg_dispatch_leases_acquire_renew_expire_takeover_and_release() {
    run_with_temp_schema("lease", |_schema, storage| async move {
        let scope = "dispatch";
        assert!(storage
            .acquire_dispatch_lease(scope, "owner-a", 30.0)
            .await
            .unwrap());
        assert!(!storage
            .acquire_dispatch_lease(scope, "owner-b", 30.0)
            .await
            .unwrap());
        assert!(!storage
            .renew_dispatch_lease(scope, "owner-b", 30.0)
            .await
            .unwrap());
        assert!(storage
            .renew_dispatch_lease(scope, "owner-a", 30.0)
            .await
            .unwrap());
        // Re-acquiring with same owner is idempotent and resets TTL
        assert!(storage
            .acquire_dispatch_lease(scope, "owner-a", 0.25)
            .await
            .unwrap());

        tokio::time::sleep(Duration::from_millis(400)).await;

        // Expired lease cannot be renewed by old owner and is taken over by owner-b
        assert!(!storage
            .renew_dispatch_lease(scope, "owner-a", 30.0)
            .await
            .unwrap());
        assert!(storage
            .acquire_dispatch_lease(scope, "owner-b", 30.0)
            .await
            .unwrap());

        // Non-owner release is a no-op
        storage
            .release_dispatch_lease(scope, "owner-a")
            .await
            .unwrap();
        assert!(storage
            .renew_dispatch_lease(scope, "owner-b", 30.0)
            .await
            .unwrap());

        // Owner release deletes row and allows owner-a to reacquire immediately
        storage
            .release_dispatch_lease(scope, "owner-b")
            .await
            .unwrap();
        let DbPool::Postgres(pg_pool) = storage.pool() else {
            panic!("expected postgres pool");
        };
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM dispatch_leases WHERE scope = $1")
                .bind(scope)
                .fetch_one(pg_pool)
                .await
                .unwrap();
        assert_eq!(remaining, 0);

        assert!(storage
            .acquire_dispatch_lease(scope, "owner-a", 30.0)
            .await
            .unwrap());
        storage
            .release_dispatch_lease(scope, "owner-a")
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn pg_concurrent_atomic_writes_channel_parallelism_and_delivery_claim() {
    run_with_temp_schema("atomic", |_schema, storage| async move {
        let (room_id, chan_a, human_id, agent_id, session_id) =
            seed_room_channel_members(&storage, "atomic").await;
        let now = Utc::now();

        // Add second channel + member group to cover full PG CRUD
        let chan_b = new_tsid();
        storage
            .insert_channel(&Channel {
                id: chan_b.clone(),
                room_id: room_id.clone(),
                name: "parallel-b".into(),
                description: "".into(),
                working_path: "/tmp/pg-test-atomic".into(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();

        let grp_id = new_tsid();
        let mut grp = MemberGroup {
            id: grp_id.clone(),
            room_id: room_id.clone(),
            channel_id: chan_a.clone(),
            name: "Core".into(),
            parent_group_id: None,
            deleted_at: None,
        };
        storage.insert_member_group(&grp).await.unwrap();
        grp.name = "Core Renamed".into();
        storage.update_member_group(&grp).await.unwrap();

        let mut room_upd = storage.get_room(&room_id).await.unwrap();
        room_upd.description = "updated pg description".into();
        storage.update_room(&room_upd).await.unwrap();

        let mut chan_upd = storage.get_channel(&chan_b).await.unwrap();
        chan_upd.description = "updated channel b".into();
        storage.update_channel(&chan_upd).await.unwrap();

        // 1. Concurrent publish_message_atomic on chan_a (10 concurrent distinct messages)
        let total_msgs = 10usize;
        let mut msg_handles = Vec::with_capacity(total_msgs);
        for idx in 0..total_msgs {
            let st = storage.clone();
            let rid = room_id.clone();
            let cid = chan_a.clone();
            let hid = human_id.clone();
            let aid = agent_id.clone();
            msg_handles.push(tokio::spawn(async move {
                let mut msg = Message {
                    id: new_tsid(),
                    publication_id: Some(format!("pg-pub-{idx}")),
                    seq: 0,
                    sender_id: hid,
                    sender_name: "用户".into(),
                    sender_channel_id: None,
                    sender_channel_name: None,
                    content: format!("pg concurrent #{idx}"),
                    capabilities: vec![CapabilityReference::Skill {
                        id: "flow".into(),
                        name: "flow".into(),
                    }],
                    mentioned_member_ids: vec![aid.clone()],
                    mentioned_group_ids: vec![],
                    group_mentions: vec![],
                    recipient_ids: vec![aid],
                    reply_to_message_id: None,
                    created_at: Utc::now(),
                    deliveries: vec![],
                    message_kind: conflua_domain::models::MessageKind::Chat,
                    direct_meta: None,
                };
                st.publish_message_atomic(&rid, &cid, &mut msg)
                    .await
                    .unwrap()
            }));
        }
        let mut seqs = Vec::with_capacity(total_msgs);
        for h in msg_handles {
            match h.await.unwrap() {
                PublishOutcome::Created(m) => seqs.push(m.seq),
                PublishOutcome::Existing(m) => panic!("unexpected existing {}", m.id),
            }
        }
        seqs.sort();
        assert_eq!(seqs, (1..=total_msgs as i64).collect::<Vec<_>>());

        // 2. Concurrent duplicate publication_id produces 1 Created and 5 Existing
        let mut dup_handles = Vec::new();
        for _ in 0..6 {
            let st = storage.clone();
            let rid = room_id.clone();
            let cid = chan_a.clone();
            let hid = human_id.clone();
            let aid = agent_id.clone();
            dup_handles.push(tokio::spawn(async move {
                let mut msg = Message {
                    id: new_tsid(),
                    publication_id: Some("pg-pub-idempotent".into()),
                    seq: 0,
                    sender_id: hid,
                    sender_name: "用户".into(),
                    sender_channel_id: None,
                    sender_channel_name: None,
                    content: "idempotent".into(),
                    capabilities: vec![],
                    mentioned_member_ids: vec![aid.clone()],
                    mentioned_group_ids: vec![],
                    group_mentions: vec![],
                    recipient_ids: vec![aid],
                    reply_to_message_id: None,
                    created_at: Utc::now(),
                    deliveries: vec![],
                    message_kind: conflua_domain::models::MessageKind::Chat,
                    direct_meta: None,
                };
                st.publish_message_atomic(&rid, &cid, &mut msg)
                    .await
                    .unwrap()
            }));
        }
        let mut created = 0usize;
        let mut existing = 0usize;
        for h in dup_handles {
            match h.await.unwrap() {
                PublishOutcome::Created(m) => {
                    assert_eq!(m.seq, 11);
                    created += 1;
                }
                PublishOutcome::Existing(m) => {
                    assert_eq!(m.seq, 11);
                    existing += 1;
                }
            }
        }
        assert_eq!(created, 1);
        assert_eq!(existing, 5);

        // 3. Prove Channel B is NOT blocked while Channel A holds a FOR NO KEY UPDATE row lock
        let human_b = new_tsid();
        storage
            .insert_member(
                &room_id,
                &chan_b,
                &Member {
                    id: human_b.clone(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        let DbPool::Postgres(pg_pool) = storage.pool() else {
            panic!("expected postgres pool");
        };
        let mut hold_a = begin_pg_write(pg_pool).await.unwrap();
        lock_channel_pg(&mut hold_a, &room_id, &chan_a)
            .await
            .unwrap();
        let mut msg_b = Message {
            id: new_tsid(),
            publication_id: Some("pg-chan-b-parallel".into()),
            seq: 0,
            sender_id: human_b.clone(),
            sender_name: "用户".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "parallel channel write".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: vec![],
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };
        let b_res = tokio::time::timeout(
            Duration::from_secs(5),
            storage.publish_message_atomic(&room_id, &chan_b, &mut msg_b),
        )
        .await
        .expect("channel B write must not block on channel A lock")
        .unwrap();
        assert!(matches!(b_res, PublishOutcome::Created(m) if m.seq == 1));
        hold_a.rollback().await.unwrap();

        // 4. Concurrent create_task_atomic + DAG cycle rejection + clear_tasks_atomic
        let mut task_handles = Vec::new();
        for idx in 0..8usize {
            let st = storage.clone();
            let rid = room_id.clone();
            let cid = chan_a.clone();
            let hid = human_id.clone();
            let aid = agent_id.clone();
            task_handles.push(tokio::spawn(async move {
                let ts = Utc::now();
                let mut task = Task {
                    id: new_tsid(),
                    room_id: rid,
                    channel_id: cid,
                    seq: 0,
                    parent_task_id: None,
                    depends_on_task_ids: vec![],
                    title: format!("PG Task #{idx}"),
                    description: None,
                    status: TaskStatus::Todo,
                    assignee_member_id: Some(aid),
                    created_by_member_id: Some(hid),
                    note: None,
                    source_message_seq: None,
                    created_at: ts,
                    updated_at: ts,
                    started_at: None,
                    finished_at: None,
                };
                st.create_task_atomic(&mut task).await.unwrap()
            }));
        }
        let mut task_seqs = Vec::new();
        for h in task_handles {
            task_seqs.push(h.await.unwrap().seq);
        }
        task_seqs.sort();
        assert_eq!(task_seqs, (1..=8).collect::<Vec<_>>());

        let mut t_root = Task {
            id: new_tsid(),
            room_id: room_id.clone(),
            channel_id: chan_a.clone(),
            seq: 0,
            parent_task_id: None,
            depends_on_task_ids: vec![],
            title: "Root".into(),
            description: None,
            status: TaskStatus::Done,
            assignee_member_id: None,
            created_by_member_id: None,
            note: None,
            source_message_seq: None,
            created_at: now,
            updated_at: now,
            started_at: Some(now),
            finished_at: Some(now),
        };
        let t_root = storage.create_task_atomic(&mut t_root).await.unwrap();
        let mut t_child = Task {
            id: new_tsid(),
            parent_task_id: Some(t_root.id.clone()),
            depends_on_task_ids: vec![t_root.id.clone()],
            title: "Child".into(),
            status: TaskStatus::Todo,
            finished_at: None,
            ..t_root.clone()
        };
        let t_child = storage.create_task_atomic(&mut t_child).await.unwrap();
        let mut t_root_cycle = t_root.clone();
        t_root_cycle.depends_on_task_ids = vec![t_child.id.clone()];
        assert_eq!(
            storage.save_task(&t_root_cycle).await.unwrap_err().code,
            "task_dependency_cycle"
        );
        let cleared = storage
            .clear_tasks_atomic(&room_id, &chan_a, &["done".to_string()], Utc::now())
            .await
            .unwrap();
        assert_eq!(cleared, 1);

        // 5. Read-first probe + concurrent atomic claim + atomic complete
        let empty = HashSet::new();
        assert!(storage
            .list_pending_delivery_channels(&empty)
            .await
            .unwrap()
            .is_empty());

        let d1_id = new_tsid();
        let mut msg_d1 = Message {
            id: new_tsid(),
            publication_id: Some("pg-deliv-1".into()),
            seq: 0,
            sender_id: human_id.clone(),
            sender_name: "用户".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "deliver me 1".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![agent_id.clone()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![agent_id.clone()],
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: vec![Delivery {
                id: d1_id.clone(),
                target_member_id: agent_id.clone(),
                target_session_id: session_id.clone(),
                client_message_id: "pg-cm-1".into(),
                status: DeliveryStatus::Pending,
                updated_at: Utc::now(),
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };
        let created_d1 = match storage
            .publish_message_atomic(&room_id, &chan_a, &mut msg_d1)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected created"),
        };

        let d2_id = new_tsid();
        let mut msg_d2 = Message {
            id: new_tsid(),
            publication_id: Some("pg-deliv-2".into()),
            seq: 0,
            sender_id: human_id.clone(),
            sender_name: "用户".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "deliver me 2".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![agent_id.clone()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![agent_id.clone()],
            reply_to_message_id: Some(created_d1.id.clone()),
            created_at: Utc::now(),
            deliveries: vec![Delivery {
                id: d2_id.clone(),
                target_member_id: agent_id.clone(),
                target_session_id: session_id.clone(),
                client_message_id: "pg-cm-2".into(),
                status: DeliveryStatus::Pending,
                updated_at: Utc::now(),
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };
        storage
            .publish_message_atomic(&room_id, &chan_a, &mut msg_d2)
            .await
            .unwrap();

        assert_eq!(
            storage
                .list_pending_delivery_channels(&empty)
                .await
                .unwrap(),
            vec![(room_id.clone(), chan_a.clone())]
        );
        assert!(storage
            .list_pending_delivery_channels(&HashSet::from([session_id.clone()]))
            .await
            .unwrap()
            .is_empty());

        // 8 concurrent claimers race -> exactly 1 wins d1
        let mut claimers = Vec::new();
        for _ in 0..8 {
            let st = storage.clone();
            let rid = room_id.clone();
            let cid = chan_a.clone();
            claimers.push(tokio::spawn(async move {
                st.claim_next_pending_delivery_in_channel(&rid, &cid, &HashSet::new(), Utc::now())
                    .await
                    .unwrap()
            }));
        }
        let mut winners = Vec::new();
        for h in claimers {
            if let Some(row) = h.await.unwrap() {
                winners.push(row);
            }
        }
        assert_eq!(winners.len(), 1);
        let claimed1 = winners.pop().unwrap();
        assert_eq!(claimed1.delivery.id, d1_id);
        assert_eq!(claimed1.delivery.status, DeliveryStatus::Submitting);
        assert_eq!(claimed1.session_runtime.as_deref(), Some("codex"));

        // Complete d1 atomically -> room_event appended -> d2 becomes claimable with reply seq
        let before_ev = storage.latest_event_id(&room_id, &chan_a).await.unwrap();
        let mut done_d1 = claimed1.delivery.clone();
        done_d1.status = DeliveryStatus::Received;
        done_d1.received_at = Some(Utc::now());
        done_d1.updated_at = Utc::now();
        storage
            .complete_delivery_atomic(&room_id, &chan_a, &claimed1.message_id, &done_d1)
            .await
            .unwrap();
        let evs = storage
            .list_room_events_after(&room_id, &chan_a, before_ev, 10)
            .await
            .unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, "delivery");

        let claimed2 = storage
            .claim_next_pending_delivery_in_channel(&room_id, &chan_a, &empty, Utc::now())
            .await
            .unwrap()
            .expect("d2 should be claimable after d1 completes");
        assert_eq!(claimed2.delivery.id, d2_id);
        assert_eq!(claimed2.reply_to_message_seq, Some(created_d1.seq));

        // 6. Member context query + soft-delete cascade (Level 1 -> Level 2 -> children)
        storage
            .record_context_query(&MemberContextQuery {
                id: new_tsid(),
                room_id: room_id.clone(),
                channel_id: chan_a.clone(),
                member_id: agent_id.clone(),
                message_id: None,
                before_seq: None,
                after_seq: None,
                page_limit: 20,
                keyword: None,
                provided_at: Utc::now(),
                message_ids: vec![created_d1.id.clone()],
            })
            .await
            .unwrap();

        storage
            .delete_member(&room_id, &chan_b, &human_b, Utc::now())
            .await
            .unwrap();
        storage
            .delete_channel(&room_id, &chan_b, Utc::now())
            .await
            .unwrap();
        storage
            .delete_member_group(&room_id, &chan_a, &grp_id, Utc::now())
            .await
            .unwrap();
        storage.delete_room(&room_id, Utc::now()).await.unwrap();

        let active_rooms = storage.list_rooms().await.unwrap();
        assert!(active_rooms.is_empty());

        // Sanity check alembic_version row in our isolated schema
        let rev_row = sqlx::query("SELECT version_num FROM alembic_version")
            .fetch_one(pg_pool)
            .await
            .unwrap();
        let rev: String = rev_row.get("version_num");
        let expected_rev = conflua_storage::POSTGRESQL_MIGRATIONS
            .last()
            .expect("POSTGRESQL_MIGRATIONS must not be empty")
            .revision;
        assert_eq!(rev, expected_rev);
    })
    .await;
}
