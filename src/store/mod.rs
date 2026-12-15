//! Persistence trait, in-memory store, multi-dialect SQL schema/query builders, and SQLite store.

pub mod memory;
pub mod sql_builder;
pub mod sql_dialect;
#[cfg(feature = "sqlite")]
pub mod sqlite;
#[cfg(feature = "sqlite")]
mod sqlite_rows;

use chrono::{DateTime, Utc};

use crate::error::LinkError;
use crate::models::{
    CampaignFunnelSummary, CountryLinkMatrixRow, DailyClicksPoint, Link, LinkCampaign, LinkClick,
    LinkPixel, LinkUpdate, NewLink, NewLinkCampaign, NewLinkClick, NewLinkPixel,
};

pub use memory::InMemoryStore;
pub use sql_builder::{SqlParam, SqlQueryBuilder, SqlStatement};
pub use sql_dialect::{SqlDialect, SqlSchema};
#[cfg(feature = "sqlite")]
pub use sqlite::SqliteLinkStore;

/// Query filters shared across [`LinkStore`] analytics methods.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AnalyticsFilter {
    /// Restrict results to a single link ID (ignored by `campaign_funnel_comparison`).
    pub link_id: Option<i64>,
    /// Inclusive lower bound on `link_clicks.created_at`.
    pub from: Option<DateTime<Utc>>,
    /// Inclusive upper bound on `link_clicks.created_at`.
    pub to: Option<DateTime<Utc>>,
    /// Optional multi-tenant scope filter.
    pub tenant_id: Option<String>,
}

/// Abstract persistence backend for short links, campaigns, retargeting pixels, and clicks.
pub trait LinkStore: Send + Sync {
    /// Creates a new [`LinkCampaign`].
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::DuplicateSlug`] on slug collision or [`LinkError::Storage`] on backend failure.
    fn create_campaign(&self, input: NewLinkCampaign) -> Result<LinkCampaign, LinkError>;

    /// Looks up a non-deleted campaign by primary key.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn find_campaign_by_id(&self, id: i64) -> Result<Option<LinkCampaign>, LinkError>;

    /// Creates a new [`Link`] and attaches `pixel_ids` in the pivot table.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::DuplicateSlug`] on slug collision or [`LinkError::Storage`] on backend failure.
    fn create_link(&self, input: NewLink, pixel_ids: &[i64]) -> Result<Link, LinkError>;

    /// Updates an existing [`Link`] and optionally replaces attached `pixel_ids`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`], [`LinkError::DuplicateSlug`], or [`LinkError::Storage`].
    fn update_link(
        &self,
        id: i64,
        update: LinkUpdate,
        pixel_ids: Option<&[i64]>,
    ) -> Result<Link, LinkError>;

    /// Soft-deletes a link by setting `deleted_at`. Returns `true` if a row was deleted.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn soft_delete_link(&self, id: i64) -> Result<bool, LinkError>;

    /// Finds an active (non-soft-deleted) link by case-sensitive `slug` and optional `tenant_id`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn find_link_by_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<Link>, LinkError>;

    /// Finds a non-soft-deleted link by primary key.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn find_link_by_id(&self, id: i64) -> Result<Option<Link>, LinkError>;

    /// Creates a new retargeting [`LinkPixel`].
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn create_pixel(&self, input: NewLinkPixel) -> Result<LinkPixel, LinkError>;

    /// Replaces the attached pixels for `link_id`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`] or [`LinkError::Storage`].
    fn attach_pixels(&self, link_id: i64, pixel_ids: &[i64]) -> Result<(), LinkError>;

    /// Lists all active, non-deleted pixels attached to `link_id`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn find_active_pixels_for_link(&self, link_id: i64) -> Result<Vec<LinkPixel>, LinkError>;

    /// Atomically persists a [`LinkClick`] and increments `links.clicks_count`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn record_click(&self, click: NewLinkClick) -> Result<LinkClick, LinkError>;

    /// Aggregates clicks, unique visitors, and QR scans grouped by UTC calendar date (`YYYY-MM-DD`).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn clicks_per_day(&self, filter: &AnalyticsFilter) -> Result<Vec<DailyClicksPoint>, LinkError>;

    /// Aggregates clicks and unique visitors grouped by country code and link.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn country_by_link_matrix(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CountryLinkMatrixRow>, LinkError>;

    /// Compares campaign funnel performance (links, clicks, unique visitors, QR, human vs bot).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    fn campaign_funnel_comparison(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CampaignFunnelSummary>, LinkError>;
}
