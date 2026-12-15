//! Real SQLite persistence backend powered by `rusqlite` (`bundled`) and [`SqlSchema`].

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use crate::config::{LinksConfig, TableNames};
use crate::error::LinkError;
use crate::models::{
    CampaignFunnelSummary, CountryLinkMatrixRow, DailyClicksPoint, Link, LinkCampaign, LinkClick,
    LinkPixel, LinkUpdate, NewLink, NewLinkCampaign, NewLinkClick, NewLinkPixel,
};
use crate::store::sqlite_rows::{
    decode_campaign, decode_link, decode_pixel, fmt_dt, map_sqlite_err, to_rusqlite_values,
};
use crate::store::{AnalyticsFilter, LinkStore, SqlDialect, SqlQueryBuilder, SqlSchema};

/// Thread-safe SQLite implementation of [`LinkStore`] backed by `rusqlite`.
pub struct SqliteLinkStore {
    conn: Mutex<Connection>,
    tables: TableNames,
    tenancy_column: String,
    qb: SqlQueryBuilder,
}

impl std::fmt::Debug for SqliteLinkStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteLinkStore")
            .field("tables", &self.tables)
            .field("tenancy_column", &self.tenancy_column)
            .finish_non_exhaustive()
    }
}

impl SqliteLinkStore {
    /// Opens an in-memory SQLite database and runs the 5-table `SPEC.md` schema migration.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if SQLite initialization or migration fails.
    pub fn in_memory() -> Result<Self, LinkError> {
        let conn = Connection::open_in_memory().map_err(|e| LinkError::Storage(e.to_string()))?;
        Self::from_connection(conn, &LinksConfig::default())
    }

    /// Opens or creates a file-backed SQLite database and runs the schema migration.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if opening or migrating the database fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LinkError> {
        Self::open_with_config(path, &LinksConfig::default())
    }

    /// Opens or creates a file-backed SQLite database using custom `config` table/tenancy names.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if opening or migrating the database fails.
    pub fn open_with_config(
        path: impl AsRef<Path>,
        config: &LinksConfig,
    ) -> Result<Self, LinkError> {
        let conn = Connection::open(path).map_err(|e| LinkError::Storage(e.to_string()))?;
        Self::from_connection(conn, config)
    }

    fn from_connection(conn: Connection, config: &LinksConfig) -> Result<Self, LinkError> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let schema = SqlSchema::new(
            SqlDialect::Sqlite,
            config.table_names.clone(),
            &config.tenancy.column,
        );
        for stmt in schema.up_statements() {
            conn.execute(&stmt, [])
                .map_err(|e| LinkError::Storage(format!("migration failed: {e}")))?;
        }

        let qb = SqlQueryBuilder::new(
            SqlDialect::Sqlite,
            config.table_names.clone(),
            &config.tenancy.column,
        );

        Ok(Self {
            conn: Mutex::new(conn),
            tables: config.table_names.clone(),
            tenancy_column: config.tenancy.column.clone(),
            qb,
        })
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, LinkError> {
        self.conn
            .lock()
            .map_err(|e| LinkError::Storage(format!("sqlite mutex poisoned: {e}")))
    }
}

impl LinkStore for SqliteLinkStore {
    fn create_campaign(&self, input: NewLinkCampaign) -> Result<LinkCampaign, LinkError> {
        let conn = self.lock_conn()?;
        let uuid = Uuid::new_v4().to_string();
        let now = fmt_dt(Utc::now());
        let sql = format!(
            "INSERT INTO \"{}\" (uuid, \"{}\", owner_type, owner_id, name, slug, description, utm_source, utm_medium, utm_campaign, is_active, starts_at, ends_at, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            self.tables.link_campaigns, self.tenancy_column
        );
        conn.execute(
            &sql,
            params![
                uuid,
                input.tenant_id,
                input.owner_type,
                input.owner_id,
                input.name,
                input.slug,
                input.description,
                input.utm_source,
                input.utm_medium,
                input.utm_campaign,
                i64::from(input.is_active),
                input.starts_at.map(fmt_dt),
                input.ends_at.map(fmt_dt),
                now,
                now,
            ],
        )
        .map_err(|e| map_sqlite_err(e, Some(&input.slug)))?;

        let id = conn.last_insert_rowid();
        drop(conn);
        self.find_campaign_by_id(id)?
            .ok_or_else(|| LinkError::Storage("inserted campaign missing".to_owned()))
    }

    fn find_campaign_by_id(&self, id: i64) -> Result<Option<LinkCampaign>, LinkError> {
        let conn = self.lock_conn()?;
        let sql = format!(
            "SELECT * FROM \"{}\" WHERE id = ? AND deleted_at IS NULL",
            self.tables.link_campaigns
        );
        conn.query_row(&sql, [id], decode_campaign)
            .optional()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn create_link(&self, input: NewLink, pixel_ids: &[i64]) -> Result<Link, LinkError> {
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let uuid = Uuid::new_v4().to_string();
        let now = fmt_dt(Utc::now());
        let utm_json = input
            .utm_params
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let qr_json = input
            .qr_options
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let sql = format!(
            "INSERT INTO \"{}\" (uuid, \"{}\", owner_type, owner_id, campaign_id, slug, destination_url, title, utm_params, status, redirect_type, expires_at, max_clicks, clicks_count, password_hash, qr_options, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?)",
            self.tables.links, self.tenancy_column
        );
        tx.execute(
            &sql,
            params![
                uuid,
                input.tenant_id,
                input.owner_type,
                input.owner_id,
                input.campaign_id,
                input.slug,
                input.destination_url,
                input.title,
                utm_json,
                input.status.as_str(),
                i64::from(input.redirect_type.as_u16()),
                input.expires_at.map(fmt_dt),
                input.max_clicks.and_then(|v| i64::try_from(v).ok()),
                input.password_hash,
                qr_json,
                input.created_by.and_then(|v| i64::try_from(v).ok()),
                now,
                now,
            ],
        )
        .map_err(|e| map_sqlite_err(e, Some(&input.slug)))?;

        let link_id = tx.last_insert_rowid();
        sync_pivot(&tx, &self.tables.link_pixel, link_id, pixel_ids, &now)?;
        tx.commit().map_err(|e| LinkError::Storage(e.to_string()))?;
        drop(conn);

        self.find_link_by_id(link_id)?
            .ok_or_else(|| LinkError::Storage("inserted link missing".to_owned()))
    }

    fn update_link(
        &self,
        id: i64,
        update: LinkUpdate,
        pixel_ids: Option<&[i64]>,
    ) -> Result<Link, LinkError> {
        let mut current = self
            .find_link_by_id(id)?
            .ok_or_else(|| LinkError::NotFound(format!("id:{id}")))?;

        let next_slug = update.slug.clone();
        if let Some(cid) = update.campaign_id {
            current.campaign_id = cid;
        }
        if let Some(slug) = update.slug {
            current.slug = slug;
        }
        if let Some(dest) = update.destination_url {
            current.destination_url = dest;
        }
        if let Some(title) = update.title {
            current.title = title;
        }
        if let Some(utm) = update.utm_params {
            current.utm_params = utm;
        }
        if let Some(status) = update.status {
            current.status = status;
        }
        if let Some(rt) = update.redirect_type {
            current.redirect_type = rt;
        }
        if let Some(exp) = update.expires_at {
            current.expires_at = exp;
        }
        if let Some(max) = update.max_clicks {
            current.max_clicks = max;
        }
        if let Some(ph) = update.password_hash {
            current.password_hash = ph;
        }
        if let Some(qr) = update.qr_options {
            current.qr_options = qr;
        }

        let now = fmt_dt(Utc::now());
        let utm_json = current
            .utm_params
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let qr_json = current
            .qr_options
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let sql = format!(
            "UPDATE \"{}\" SET campaign_id = ?, slug = ?, destination_url = ?, title = ?, utm_params = ?, status = ?, redirect_type = ?, expires_at = ?, max_clicks = ?, password_hash = ?, qr_options = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
            self.tables.links
        );
        tx.execute(
            &sql,
            params![
                current.campaign_id,
                current.slug,
                current.destination_url,
                current.title,
                utm_json,
                current.status.as_str(),
                i64::from(current.redirect_type.as_u16()),
                current.expires_at.map(fmt_dt),
                current.max_clicks.and_then(|v| i64::try_from(v).ok()),
                current.password_hash,
                qr_json,
                now,
                id,
            ],
        )
        .map_err(|e| map_sqlite_err(e, next_slug.as_deref()))?;

        if let Some(ids) = pixel_ids {
            sync_pivot(&tx, &self.tables.link_pixel, id, ids, &now)?;
        }
        tx.commit().map_err(|e| LinkError::Storage(e.to_string()))?;
        drop(conn);

        self.find_link_by_id(id)?
            .ok_or_else(|| LinkError::NotFound(format!("id:{id}")))
    }

    fn soft_delete_link(&self, id: i64) -> Result<bool, LinkError> {
        let conn = self.lock_conn()?;
        let now = fmt_dt(Utc::now());
        let sql = format!(
            "UPDATE \"{}\" SET deleted_at = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
            self.tables.links
        );
        let changed = conn
            .execute(&sql, params![now, now, id])
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        Ok(changed > 0)
    }

    fn find_link_by_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<Link>, LinkError> {
        let conn = self.lock_conn()?;
        let stmt = self.qb.find_link_by_slug(slug, tenant_id);
        let values = to_rusqlite_values(&stmt.params)?;
        conn.query_row(&stmt.sql, params_from_iter(values), decode_link)
            .optional()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn find_link_by_id(&self, id: i64) -> Result<Option<Link>, LinkError> {
        let conn = self.lock_conn()?;
        let sql = format!(
            "SELECT * FROM \"{}\" WHERE id = ? AND deleted_at IS NULL",
            self.tables.links
        );
        conn.query_row(&sql, [id], decode_link)
            .optional()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn create_pixel(&self, input: NewLinkPixel) -> Result<LinkPixel, LinkError> {
        let conn = self.lock_conn()?;
        let uuid = Uuid::new_v4().to_string();
        let now = fmt_dt(Utc::now());
        let sql = format!(
            "INSERT INTO \"{}\" (uuid, \"{}\", owner_type, owner_id, name, provider, pixel_id, custom_script, is_active, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            self.tables.link_pixels, self.tenancy_column
        );
        conn.execute(
            &sql,
            params![
                uuid,
                input.tenant_id,
                input.owner_type,
                input.owner_id,
                input.name,
                input.provider.as_str(),
                input.pixel_id,
                input.custom_script,
                i64::from(input.is_active),
                now,
                now,
            ],
        )
        .map_err(|e| LinkError::Storage(e.to_string()))?;

        let id = conn.last_insert_rowid();
        let select_sql = format!("SELECT * FROM \"{}\" WHERE id = ?", self.tables.link_pixels);
        conn.query_row(&select_sql, [id], decode_pixel)
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn attach_pixels(&self, link_id: i64, pixel_ids: &[i64]) -> Result<(), LinkError> {
        if self.find_link_by_id(link_id)?.is_none() {
            return Err(LinkError::NotFound(format!("id:{link_id}")));
        }
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let now = fmt_dt(Utc::now());
        sync_pivot(&tx, &self.tables.link_pixel, link_id, pixel_ids, &now)?;
        tx.commit().map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn find_active_pixels_for_link(&self, link_id: i64) -> Result<Vec<LinkPixel>, LinkError> {
        let conn = self.lock_conn()?;
        let stmt = self.qb.find_active_pixels_for_link(link_id);
        let values = to_rusqlite_values(&stmt.params)?;
        let mut prepared = conn
            .prepare(&stmt.sql)
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let rows = prepared
            .query_map(params_from_iter(values), decode_pixel)
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn record_click(&self, click: NewLinkClick) -> Result<LinkClick, LinkError> {
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction()
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        let insert_stmt = self.qb.insert_click(&click);
        let insert_vals = to_rusqlite_values(&insert_stmt.params)?;
        tx.execute(&insert_stmt.sql, params_from_iter(insert_vals))
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let id = tx.last_insert_rowid();

        let inc_stmt = self.qb.increment_link_clicks(click.link_id);
        let inc_vals = to_rusqlite_values(&inc_stmt.params)?;
        tx.execute(&inc_stmt.sql, params_from_iter(inc_vals))
            .map_err(|e| LinkError::Storage(e.to_string()))?;

        tx.commit().map_err(|e| LinkError::Storage(e.to_string()))?;

        Ok(LinkClick {
            id,
            link_id: click.link_id,
            campaign_id: click.campaign_id,
            tenant_id: click.tenant_id,
            ip_hash: click.ip_hash,
            country_code: click.country_code,
            city: click.city,
            device_type: click.device_type,
            os: click.os,
            browser: click.browser,
            referrer_domain: click.referrer_domain,
            referrer_url: click.referrer_url,
            is_robot: click.is_robot,
            is_qr_scan: click.is_qr_scan,
            created_at: click.created_at,
        })
    }

    fn clicks_per_day(&self, filter: &AnalyticsFilter) -> Result<Vec<DailyClicksPoint>, LinkError> {
        let conn = self.lock_conn()?;
        let stmt = self.qb.clicks_per_day(filter);
        let values = to_rusqlite_values(&stmt.params)?;
        let mut prepared = conn
            .prepare(&stmt.sql)
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let rows = prepared
            .query_map(params_from_iter(values), |row| {
                Ok(DailyClicksPoint {
                    date: row.get("day")?,
                    total_clicks: u64::try_from(row.get::<_, i64>("total_clicks")?).unwrap_or(0),
                    unique_visitors: u64::try_from(row.get::<_, i64>("unique_visitors")?)
                        .unwrap_or(0),
                    qr_scans: u64::try_from(row.get::<_, i64>("qr_scans")?).unwrap_or(0),
                })
            })
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn country_by_link_matrix(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CountryLinkMatrixRow>, LinkError> {
        let conn = self.lock_conn()?;
        let stmt = self.qb.country_by_link_matrix(filter);
        let values = to_rusqlite_values(&stmt.params)?;
        let mut prepared = conn
            .prepare(&stmt.sql)
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let rows = prepared
            .query_map(params_from_iter(values), |row| {
                Ok(CountryLinkMatrixRow {
                    country_code: row.get("country_code")?,
                    link_id: row.get("link_id")?,
                    slug: row.get("slug")?,
                    total_clicks: u64::try_from(row.get::<_, i64>("total_clicks")?).unwrap_or(0),
                    unique_visitors: u64::try_from(row.get::<_, i64>("unique_visitors")?)
                        .unwrap_or(0),
                })
            })
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }

    fn campaign_funnel_comparison(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CampaignFunnelSummary>, LinkError> {
        let conn = self.lock_conn()?;
        let stmt = self.qb.campaign_funnel_comparison(filter);
        let values = to_rusqlite_values(&stmt.params)?;
        let mut prepared = conn
            .prepare(&stmt.sql)
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        let rows = prepared
            .query_map(params_from_iter(values), |row| {
                Ok(CampaignFunnelSummary {
                    campaign_id: row.get("campaign_id")?,
                    campaign_name: row.get("campaign_name")?,
                    campaign_slug: row.get("campaign_slug")?,
                    total_links: u64::try_from(row.get::<_, i64>("total_links")?).unwrap_or(0),
                    total_clicks: u64::try_from(row.get::<_, i64>("total_clicks")?).unwrap_or(0),
                    unique_visitors: u64::try_from(row.get::<_, i64>("unique_visitors")?)
                        .unwrap_or(0),
                    qr_scans: u64::try_from(row.get::<_, i64>("qr_scans")?).unwrap_or(0),
                    human_clicks: u64::try_from(row.get::<_, i64>("human_clicks")?).unwrap_or(0),
                    bot_clicks: u64::try_from(row.get::<_, i64>("bot_clicks")?).unwrap_or(0),
                })
            })
            .map_err(|e| LinkError::Storage(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| LinkError::Storage(e.to_string()))
    }
}

fn sync_pivot(
    tx: &rusqlite::Transaction<'_>,
    pivot_table: &str,
    link_id: i64,
    pixel_ids: &[i64],
    now: &str,
) -> Result<(), LinkError> {
    let del_sql = format!("DELETE FROM \"{pivot_table}\" WHERE link_id = ?");
    tx.execute(&del_sql, [link_id])
        .map_err(|e| LinkError::Storage(e.to_string()))?;

    let ins_sql = format!(
        "INSERT OR IGNORE INTO \"{pivot_table}\" (link_id, link_pixel_id, created_at, updated_at) VALUES (?, ?, ?, ?)"
    );
    for &pixel_id in pixel_ids {
        tx.execute(&ins_sql, params![link_id, pixel_id, now, now])
            .map_err(|e| LinkError::Storage(e.to_string()))?;
    }
    Ok(())
}
