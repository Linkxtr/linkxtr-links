//! Dialect-accurate parameterized SQL query builder across all 5 Laravel database backends.

use chrono::SecondsFormat;

use crate::config::TableNames;
use crate::models::NewLinkClick;
use crate::store::{AnalyticsFilter, SqlDialect};

/// Typed SQL bind parameter produced by [`SqlQueryBuilder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlParam {
    /// SQL `NULL`.
    Null,
    /// Signed 64-bit integer.
    Int(i64),
    /// Unsigned 64-bit integer.
    UInt(u64),
    /// Boolean flag.
    Bool(bool),
    /// UTF-8 string or RFC 3339 timestamp.
    Text(String),
}

/// Parameterized SQL statement ready for driver binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlStatement {
    /// SQL query string using the dialect's placeholder syntax (`?`, `$N`, `@PN`).
    pub sql: String,
    /// Ordered bind parameter values.
    pub params: Vec<SqlParam>,
}

/// Builds portable, dialect-accurate SQL statements for CRUD, click ingestion, and analytics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlQueryBuilder {
    dialect: SqlDialect,
    tables: TableNames,
    tenancy_column: String,
}

impl SqlQueryBuilder {
    /// Creates a query builder for `dialect`, `tables`, and `tenancy_column`.
    #[must_use]
    pub fn new(dialect: SqlDialect, tables: TableNames, tenancy_column: impl Into<String>) -> Self {
        let col = tenancy_column.into();
        let tenancy_column = if col.trim().is_empty() {
            "tenant_id".to_owned()
        } else {
            col
        };
        Self {
            dialect,
            tables,
            tenancy_column,
        }
    }

    /// Returns the dialect placeholder for 1-based parameter position `index`.
    #[must_use]
    pub fn placeholder(&self, index: usize) -> String {
        match self.dialect {
            SqlDialect::Sqlite | SqlDialect::Mysql | SqlDialect::MariaDb => "?".to_owned(),
            SqlDialect::Postgres => format!("${index}"),
            SqlDialect::SqlServer => format!("@P{index}"),
        }
    }

    /// Returns the dialect-specific UTC `YYYY-MM-DD` date extraction expression for `col`.
    #[must_use]
    pub fn date_format_expr(&self, qualified_col: &str) -> String {
        match self.dialect {
            SqlDialect::Sqlite => format!("strftime('%Y-%m-%d', {qualified_col})"),
            SqlDialect::Mysql | SqlDialect::MariaDb => {
                format!("DATE_FORMAT({qualified_col}, '%Y-%m-%d')")
            }
            SqlDialect::Postgres => format!("TO_CHAR({qualified_col}, 'YYYY-MM-DD')"),
            SqlDialect::SqlServer => format!("CONVERT(VARCHAR(10), {qualified_col}, 23)"),
        }
    }

    /// Builds `SELECT` for finding an active (non-soft-deleted) link by slug and optional tenant.
    #[must_use]
    pub fn find_link_by_slug(&self, slug: &str, tenant_id: Option<&str>) -> SqlStatement {
        let links = self.dialect.quote_ident(&self.tables.links);
        let slug_col = self.dialect.quote_ident("slug");
        let deleted_col = self.dialect.quote_ident("deleted_at");
        let tenant_col = self.dialect.quote_ident(&self.tenancy_column);

        let mut params = vec![SqlParam::Text(slug.to_owned())];
        let p1 = self.placeholder(1);
        let mut sql =
            format!("SELECT * FROM {links} WHERE {deleted_col} IS NULL AND {slug_col} = {p1}");

        if let Some(tenant) = tenant_id.filter(|t| !t.is_empty()) {
            params.push(SqlParam::Text(tenant.to_owned()));
            let p2 = self.placeholder(params.len());
            sql.push_str(&format!(" AND {tenant_col} = {p2}"));
        }

        SqlStatement { sql, params }
    }

    /// Builds `SELECT` for active, non-deleted pixels attached to `link_id`.
    #[must_use]
    pub fn find_active_pixels_for_link(&self, link_id: i64) -> SqlStatement {
        let pixels = self.dialect.quote_ident(&self.tables.link_pixels);
        let pivot = self.dialect.quote_ident(&self.tables.link_pixel);
        let p_id = self.dialect.quote_ident("id");
        let pv_pixel = self.dialect.quote_ident("link_pixel_id");
        let pv_link = self.dialect.quote_ident("link_id");
        let is_active = self.dialect.quote_ident("is_active");
        let deleted_at = self.dialect.quote_ident("deleted_at");
        let p1 = self.placeholder(1);
        let true_lit = self.bool_literal(true);

        let sql = format!(
            "SELECT p.* FROM {pixels} p \
             INNER JOIN {pivot} lp ON lp.{pv_pixel} = p.{p_id} \
             WHERE lp.{pv_link} = {p1} AND p.{is_active} = {true_lit} AND p.{deleted_at} IS NULL \
             ORDER BY p.{p_id} ASC"
        );

        SqlStatement {
            sql,
            params: vec![SqlParam::Int(link_id)],
        }
    }

    /// Builds `INSERT` into `link_clicks` for a [`NewLinkClick`].
    #[must_use]
    pub fn insert_click(&self, click: &NewLinkClick) -> SqlStatement {
        let clicks = self.dialect.quote_ident(&self.tables.link_clicks);
        let cols = [
            "link_id",
            "campaign_id",
            "tenant_id",
            "ip_hash",
            "country_code",
            "city",
            "device_type",
            "os",
            "browser",
            "referrer_domain",
            "referrer_url",
            "is_robot",
            "is_qr_scan",
            "created_at",
        ];
        let quoted_cols: Vec<String> = cols
            .iter()
            .map(|c| {
                if *c == "tenant_id" {
                    self.dialect.quote_ident(&self.tenancy_column)
                } else {
                    self.dialect.quote_ident(c)
                }
            })
            .collect();

        let placeholders: Vec<String> = (1..=cols.len()).map(|i| self.placeholder(i)).collect();
        let params = vec![
            SqlParam::Int(click.link_id),
            click.campaign_id.map_or(SqlParam::Null, SqlParam::Int),
            click
                .tenant_id
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            SqlParam::Text(click.ip_hash.clone()),
            click
                .country_code
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            click
                .city
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            SqlParam::Text(click.device_type.as_str().to_owned()),
            click
                .os
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            click
                .browser
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            click
                .referrer_domain
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            click
                .referrer_url
                .as_ref()
                .map_or(SqlParam::Null, |v| SqlParam::Text(v.clone())),
            SqlParam::Bool(click.is_robot),
            SqlParam::Bool(click.is_qr_scan),
            SqlParam::Text(
                click
                    .created_at
                    .to_rfc3339_opts(SecondsFormat::Micros, true),
            ),
        ];

        let sql = format!(
            "INSERT INTO {clicks} ({}) VALUES ({})",
            quoted_cols.join(", "),
            placeholders.join(", ")
        );
        SqlStatement { sql, params }
    }

    /// Builds atomic `UPDATE links SET clicks_count = clicks_count + 1 WHERE id = ...`.
    #[must_use]
    pub fn increment_link_clicks(&self, link_id: i64) -> SqlStatement {
        let links = self.dialect.quote_ident(&self.tables.links);
        let clicks_count = self.dialect.quote_ident("clicks_count");
        let id_col = self.dialect.quote_ident("id");
        let p1 = self.placeholder(1);
        SqlStatement {
            sql: format!(
                "UPDATE {links} SET {clicks_count} = {clicks_count} + 1 WHERE {id_col} = {p1}"
            ),
            params: vec![SqlParam::Int(link_id)],
        }
    }

    /// Builds `clicks_per_day` aggregation query sorted ascending by UTC calendar day.
    #[must_use]
    pub fn clicks_per_day(&self, filter: &AnalyticsFilter) -> SqlStatement {
        let clicks = self.dialect.quote_ident(&self.tables.link_clicks);
        let day_expr = self.date_format_expr("c.created_at");
        let true_lit = self.bool_literal(true);

        let mut params = Vec::new();
        let where_clause = self.build_click_where("c", filter, true, &mut params);

        let sql = format!(
            "SELECT {day_expr} AS day, \
             COUNT(*) AS total_clicks, \
             COUNT(DISTINCT c.ip_hash) AS unique_visitors, \
             SUM(CASE WHEN c.is_qr_scan = {true_lit} THEN 1 ELSE 0 END) AS qr_scans \
             FROM {clicks} c{where_clause} \
             GROUP BY {day_expr} \
             ORDER BY {day_expr} ASC"
        );
        SqlStatement { sql, params }
    }

    /// Builds `country_by_link_matrix` cross-tab query sorted by `total_clicks DESC, link_id ASC, country_code ASC`.
    #[must_use]
    pub fn country_by_link_matrix(&self, filter: &AnalyticsFilter) -> SqlStatement {
        let clicks = self.dialect.quote_ident(&self.tables.link_clicks);
        let links = self.dialect.quote_ident(&self.tables.links);
        let country_expr = "COALESCE(NULLIF(c.country_code, ''), 'UNKNOWN')";

        let mut params = Vec::new();
        let where_clause = self.build_click_where("c", filter, true, &mut params);

        let sql = format!(
            "SELECT {country_expr} AS country_code, \
             c.link_id AS link_id, \
             l.slug AS slug, \
             COUNT(*) AS total_clicks, \
             COUNT(DISTINCT c.ip_hash) AS unique_visitors \
             FROM {clicks} c \
             INNER JOIN {links} l ON l.id = c.link_id{where_clause} \
             GROUP BY {country_expr}, c.link_id, l.slug \
             ORDER BY total_clicks DESC, c.link_id ASC, country_code ASC"
        );
        SqlStatement { sql, params }
    }

    /// Builds `campaign_funnel_comparison` query sorted by `total_clicks DESC`.
    #[must_use]
    pub fn campaign_funnel_comparison(&self, filter: &AnalyticsFilter) -> SqlStatement {
        let campaigns = self.dialect.quote_ident(&self.tables.link_campaigns);
        let links = self.dialect.quote_ident(&self.tables.links);
        let clicks = self.dialect.quote_ident(&self.tables.link_clicks);
        let tenant_col = self.dialect.quote_ident(&self.tenancy_column);
        let true_lit = self.bool_literal(true);
        let false_lit = self.bool_literal(false);

        let mut params = Vec::new();
        let mut links_where = String::from(" WHERE deleted_at IS NULL");
        if let Some(tenant) = filter.tenant_id.as_deref().filter(|t| !t.is_empty()) {
            params.push(SqlParam::Text(tenant.to_owned()));
            let p = self.placeholder(params.len());
            links_where.push_str(&format!(" AND {tenant_col} = {p}"));
        }

        let mut click_conds = vec!["campaign_id IS NOT NULL".to_owned()];
        self.push_time_and_tenant_conds(None, filter, &mut click_conds, &mut params);
        let clicks_where = format!(" WHERE {}", click_conds.join(" AND "));

        let mut camp_where = String::from(" WHERE camp.deleted_at IS NULL");
        if let Some(tenant) = filter.tenant_id.as_deref().filter(|t| !t.is_empty()) {
            params.push(SqlParam::Text(tenant.to_owned()));
            let p = self.placeholder(params.len());
            camp_where.push_str(&format!(" AND camp.{tenant_col} = {p}"));
        }

        let sql = format!(
            "SELECT camp.id AS campaign_id, camp.name AS campaign_name, camp.slug AS campaign_slug, \
             COALESCE(la.total_links, 0) AS total_links, \
             COALESCE(ca.total_clicks, 0) AS total_clicks, \
             COALESCE(ca.unique_visitors, 0) AS unique_visitors, \
             COALESCE(ca.qr_scans, 0) AS qr_scans, \
             COALESCE(ca.human_clicks, 0) AS human_clicks, \
             COALESCE(ca.bot_clicks, 0) AS bot_clicks \
             FROM {campaigns} camp \
             LEFT JOIN (SELECT campaign_id, COUNT(*) AS total_links FROM {links}{links_where} GROUP BY campaign_id) la ON la.campaign_id = camp.id \
             LEFT JOIN (SELECT campaign_id, COUNT(*) AS total_clicks, COUNT(DISTINCT ip_hash) AS unique_visitors, \
             SUM(CASE WHEN is_qr_scan = {true_lit} THEN 1 ELSE 0 END) AS qr_scans, \
             SUM(CASE WHEN is_robot = {false_lit} THEN 1 ELSE 0 END) AS human_clicks, \
             SUM(CASE WHEN is_robot = {true_lit} THEN 1 ELSE 0 END) AS bot_clicks \
             FROM {clicks}{clicks_where} GROUP BY campaign_id) ca ON ca.campaign_id = camp.id\
             {camp_where} \
             ORDER BY total_clicks DESC, camp.id ASC"
        );

        SqlStatement { sql, params }
    }

    fn bool_literal(&self, value: bool) -> &'static str {
        match (self.dialect, value) {
            (SqlDialect::Postgres, true) => "TRUE",
            (SqlDialect::Postgres, false) => "FALSE",
            (_, true) => "1",
            (_, false) => "0",
        }
    }

    fn build_click_where(
        &self,
        alias: &str,
        filter: &AnalyticsFilter,
        include_link_id: bool,
        params: &mut Vec<SqlParam>,
    ) -> String {
        let mut conds = Vec::new();
        if include_link_id && let Some(link_id) = filter.link_id {
            params.push(SqlParam::Int(link_id));
            let p = self.placeholder(params.len());
            conds.push(format!("{alias}.link_id = {p}"));
        }
        self.push_time_and_tenant_conds(Some(alias), filter, &mut conds, params);
        if conds.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", conds.join(" AND "))
        }
    }

    fn push_time_and_tenant_conds(
        &self,
        alias: Option<&str>,
        filter: &AnalyticsFilter,
        conds: &mut Vec<String>,
        params: &mut Vec<SqlParam>,
    ) {
        let prefix = alias.map_or_else(String::new, |a| format!("{a}."));
        let tenant_col = self.dialect.quote_ident(&self.tenancy_column);

        if let Some(from) = filter.from {
            params.push(SqlParam::Text(
                from.to_rfc3339_opts(SecondsFormat::Micros, true),
            ));
            let p = self.placeholder(params.len());
            conds.push(format!("{prefix}created_at >= {p}"));
        }
        if let Some(to) = filter.to {
            params.push(SqlParam::Text(
                to.to_rfc3339_opts(SecondsFormat::Micros, true),
            ));
            let p = self.placeholder(params.len());
            conds.push(format!("{prefix}created_at <= {p}"));
        }
        if let Some(tenant) = filter.tenant_id.as_deref().filter(|t| !t.is_empty()) {
            params.push(SqlParam::Text(tenant.to_owned()));
            let p = self.placeholder(params.len());
            conds.push(format!("{prefix}{tenant_col} = {p}"));
        }
    }
}
