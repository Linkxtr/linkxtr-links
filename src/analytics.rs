//! Portable funnel & geo analytics service matching `SPEC.md` Section 7.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::error::LinkError;
use crate::models::{CampaignFunnelSummary, CountryLinkMatrixRow, DailyClicksPoint};
use crate::store::{AnalyticsFilter, LinkStore};

/// Typed analytics service querying [`LinkStore`] for daily, geo-matrix, and campaign funnels.
#[derive(Clone)]
pub struct LinkAnalytics {
    store: Arc<dyn LinkStore>,
}

impl std::fmt::Debug for LinkAnalytics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkAnalytics").finish_non_exhaustive()
    }
}

impl LinkAnalytics {
    /// Creates a [`LinkAnalytics`] facade backed by `store`.
    #[must_use]
    pub fn new(store: Arc<dyn LinkStore>) -> Self {
        Self { store }
    }

    /// Aggregates clicks, unique visitors, and QR scans grouped by UTC calendar day (`YYYY-MM-DD`).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if the backing store query fails.
    pub fn clicks_per_day(
        &self,
        link_id: Option<i64>,
        from: Option<DateTime<Utc>>,
        to: Option<DateTime<Utc>>,
        tenant_id: Option<&str>,
    ) -> Result<Vec<DailyClicksPoint>, LinkError> {
        let filter = AnalyticsFilter {
            link_id,
            from,
            to,
            tenant_id: tenant_id.map(str::to_owned),
        };
        self.store.clicks_per_day(&filter)
    }

    /// Aggregates clicks and unique visitors by country code and link, sorted by `total_clicks DESC`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if the backing store query fails.
    pub fn country_by_link_matrix(
        &self,
        link_id: Option<i64>,
        from: Option<DateTime<Utc>>,
        to: Option<DateTime<Utc>>,
        tenant_id: Option<&str>,
    ) -> Result<Vec<CountryLinkMatrixRow>, LinkError> {
        let filter = AnalyticsFilter {
            link_id,
            from,
            to,
            tenant_id: tenant_id.map(str::to_owned),
        };
        self.store.country_by_link_matrix(&filter)
    }

    /// Compares campaign performance across campaigns (links, clicks, unique visitors, QR, human vs bot).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if the backing store query fails.
    pub fn campaign_funnel_comparison(
        &self,
        from: Option<DateTime<Utc>>,
        to: Option<DateTime<Utc>>,
        tenant_id: Option<&str>,
    ) -> Result<Vec<CampaignFunnelSummary>, LinkError> {
        let filter = AnalyticsFilter {
            link_id: None,
            from,
            to,
            tenant_id: tenant_id.map(str::to_owned),
        };
        self.store.campaign_funnel_comparison(&filter)
    }
}
