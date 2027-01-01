//! SQL pushdown aggregation, batch hydration, and paginated queries for the Gate overview API.

use std::collections::{BTreeMap, HashMap};

use sqlx::{QueryBuilder, Row, Sqlite};

use super::{row_to_record, DeviceRecord, DeviceStore, DeviceStoreError};

const UNKNOWN_KEY: &str = "unknown";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverviewStatusFilter {
    #[default]
    All,
    Online,
    Offline,
    Unknown,
    Revoked,
}

impl OverviewStatusFilter {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("") {
            "online" => Self::Online,
            "offline" => Self::Offline,
            "unknown" => Self::Unknown,
            "revoked" => Self::Revoked,
            _ => Self::All,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OverviewFilter {
    pub status: OverviewStatusFilter,
    pub version: Option<String>,
    pub platform: Option<String>,
    pub arch: Option<String>,
    pub query: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct OverviewAggregates {
    pub total_devices: usize,
    pub active_devices: usize,
    pub revoked_devices: usize,
    pub unknown_version_total: usize,
    pub version_totals: BTreeMap<String, usize>,
    pub platform_totals: BTreeMap<(String, String), usize>,
}

#[derive(Debug, Clone)]
pub struct DevicePage {
    pub total: usize,
    pub records: Vec<DeviceRecord>,
}

fn escape_like_substring(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('%');
    for ch in raw.to_lowercase().chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out.push('%');
    out
}

fn push_filter_clauses<'a>(
    qb: &mut QueryBuilder<'a, Sqlite>,
    filter: &'a OverviewFilter,
    exclude_ids_json: Option<&'a str>,
) {
    let mut has_where = false;
    let mut push_and = |qb: &mut QueryBuilder<'a, Sqlite>| {
        if has_where {
            qb.push(" AND ");
        } else {
            qb.push(" WHERE ");
            has_where = true;
        }
    };

    match filter.status {
        OverviewStatusFilter::Revoked => {
            push_and(qb);
            qb.push("revoked = 1");
        }
        OverviewStatusFilter::Offline | OverviewStatusFilter::Online => {
            push_and(qb);
            qb.push("revoked = 0");
        }
        OverviewStatusFilter::Unknown => {
            push_and(qb);
            qb.push("revoked = 0 AND last_app_version IS NULL");
        }
        OverviewStatusFilter::All => {
            if filter.version.is_some() || filter.platform.is_some() || filter.arch.is_some() {
                push_and(qb);
                qb.push("revoked = 0");
            }
        }
    }

    if let Some(ref ver) = filter.version {
        push_and(qb);
        if ver == UNKNOWN_KEY {
            qb.push("last_app_version IS NULL");
        } else {
            qb.push("last_app_version = ");
            qb.push_bind(ver.as_str());
        }
    }

    if let Some(ref plat) = filter.platform {
        push_and(qb);
        if plat == UNKNOWN_KEY {
            qb.push("last_platform IS NULL");
        } else {
            qb.push("last_platform = ");
            qb.push_bind(plat.as_str());
        }
    }

    if let Some(ref arch) = filter.arch {
        push_and(qb);
        if arch == UNKNOWN_KEY {
            qb.push("last_arch IS NULL");
        } else {
            qb.push("last_arch = ");
            qb.push_bind(arch.as_str());
        }
    }

    if let Some(ref q) = filter.query {
        let trimmed = q.trim();
        if !trimmed.is_empty() {
            push_and(qb);
            qb.push("LOWER(server_device_id) LIKE ");
            qb.push_bind(escape_like_substring(trimmed));
            qb.push(" ESCAPE '\\'");
        }
    }

    if let Some(json_arr) = exclude_ids_json {
        push_and(qb);
        qb.push("server_device_id NOT IN (SELECT value FROM json_each(");
        qb.push_bind(json_arr);
        qb.push("))");
    }
}

impl DeviceStore {
    /// Pushdown summary, version distribution, and platform/arch distribution aggregations in SQL.
    pub async fn aggregate_overview(&self) -> Result<OverviewAggregates, DeviceStoreError> {
        let counts = sqlx::query(
            "SELECT COUNT(*) AS total,
                    COALESCE(SUM(CASE WHEN revoked = 0 THEN 1 ELSE 0 END), 0) AS active,
                    COALESCE(SUM(CASE WHEN revoked = 1 THEN 1 ELSE 0 END), 0) AS revoked,
                    COALESCE(SUM(CASE WHEN revoked = 0 AND last_app_version IS NULL THEN 1 ELSE 0 END), 0) AS unknown_ver
             FROM gate_devices",
        )
        .fetch_one(&self.read_pool)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("aggregate overview counts: {err}")))?;

        let version_rows = sqlx::query(
            "SELECT COALESCE(last_app_version, 'unknown') AS ver, COUNT(*) AS cnt
             FROM gate_devices
             WHERE revoked = 0
             GROUP BY ver",
        )
        .fetch_all(&self.read_pool)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("aggregate version buckets: {err}")))?;

        let mut version_totals = BTreeMap::new();
        for row in version_rows {
            let ver: String = row.get(0);
            let cnt = row.get::<i64, _>(1).max(0) as usize;
            version_totals.insert(ver, cnt);
        }

        let platform_rows = sqlx::query(
            "SELECT COALESCE(last_platform, 'unknown') AS plat,
                    COALESCE(last_arch, 'unknown') AS arch,
                    COUNT(*) AS cnt
             FROM gate_devices
             WHERE revoked = 0
             GROUP BY plat, arch",
        )
        .fetch_all(&self.read_pool)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("aggregate platform buckets: {err}")))?;

        let mut platform_totals = BTreeMap::new();
        for row in platform_rows {
            let plat: String = row.get(0);
            let arch: String = row.get(1);
            let cnt = row.get::<i64, _>(2).max(0) as usize;
            platform_totals.insert((plat, arch), cnt);
        }

        Ok(OverviewAggregates {
            total_devices: counts.get::<i64, _>(0).max(0) as usize,
            active_devices: counts.get::<i64, _>(1).max(0) as usize,
            revoked_devices: counts.get::<i64, _>(2).max(0) as usize,
            unknown_version_total: counts.get::<i64, _>(3).max(0) as usize,
            version_totals,
            platform_totals,
        })
    }

    /// Batch-hydrate device records by ID in a single `json_each` query (no bind-parameter cap, no N+1).
    pub async fn fetch_records_by_ids(
        &self,
        ids: &[String],
    ) -> Result<HashMap<String, DeviceRecord>, DeviceStoreError> {
        let mut out = HashMap::with_capacity(ids.len());
        if ids.is_empty() {
            return Ok(out);
        }
        let ids_json = serde_json::to_string(ids)
            .map_err(|err| DeviceStoreError::Io(format!("encode hydrate ids: {err}")))?;
        let rows = sqlx::query(
            "SELECT server_device_id, secret_hash, revoked,
                    created_at, updated_at, revoked_at,
                    last_connected_at, last_disconnected_at,
                    last_app_version, last_platform, last_arch, revision
             FROM gate_devices
             WHERE server_device_id IN (SELECT value FROM json_each(?))",
        )
        .bind(ids_json)
        .fetch_all(&self.read_pool)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("hydrate device batch: {err}")))?;
        for row in &rows {
            let rec = row_to_record(row)?;
            out.insert(rec.server_device_id.clone(), rec);
        }
        Ok(out)
    }

    /// Count and fetch a single page of persisted non-online (or revoked) devices via SQL pushdown.
    /// Short-circuits without fetching rows when `offset >= total` or `limit == 0`.
    pub async fn query_filtered_page(
        &self,
        filter: &OverviewFilter,
        exclude_online_ids: &[String],
        limit: usize,
        offset: usize,
    ) -> Result<DevicePage, DeviceStoreError> {
        let exclude_json = if exclude_online_ids.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(exclude_online_ids)
                    .map_err(|err| DeviceStoreError::Io(format!("encode exclude ids: {err}")))?,
            )
        };

        let mut count_qb: QueryBuilder<'_, Sqlite> =
            QueryBuilder::new("SELECT COUNT(*) FROM gate_devices");
        push_filter_clauses(&mut count_qb, filter, exclude_json.as_deref());
        let total = count_qb
            .build_query_scalar::<i64>()
            .fetch_one(&self.read_pool)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("count filtered devices: {err}")))?
            .max(0) as usize;

        if limit == 0 || offset >= total {
            return Ok(DevicePage {
                total,
                records: Vec::new(),
            });
        }

        let mut data_qb: QueryBuilder<'_, Sqlite> = QueryBuilder::new(
            "SELECT server_device_id, secret_hash, revoked,
                    created_at, updated_at, revoked_at,
                    last_connected_at, last_disconnected_at,
                    last_app_version, last_platform, last_arch, revision
             FROM gate_devices",
        );
        push_filter_clauses(&mut data_qb, filter, exclude_json.as_deref());
        data_qb.push(" ORDER BY revoked ASC, last_connected_at DESC, server_device_id ASC LIMIT ");
        data_qb.push_bind(limit as i64);
        data_qb.push(" OFFSET ");
        data_qb.push_bind(offset as i64);

        let rows = data_qb
            .build()
            .fetch_all(&self.read_pool)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("query filtered devices: {err}")))?;
        let records = rows
            .iter()
            .map(row_to_record)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(DevicePage { total, records })
    }
}
