//! Thread-safe in-memory [`LinkStore`] implementation for unit tests and ephemeral usage.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::RwLock;

use chrono::Utc;
use uuid::Uuid;

use crate::error::LinkError;
use crate::models::{
    CampaignFunnelSummary, CountryLinkMatrixRow, DailyClicksPoint, Link, LinkCampaign, LinkClick,
    LinkPixel, LinkUpdate, NewLink, NewLinkCampaign, NewLinkClick, NewLinkPixel,
};
use crate::store::{AnalyticsFilter, LinkStore};

#[derive(Debug, Default)]
struct MemoryState {
    next_campaign_id: i64,
    next_link_id: i64,
    next_pixel_id: i64,
    next_click_id: i64,
    campaigns: BTreeMap<i64, LinkCampaign>,
    links: BTreeMap<i64, Link>,
    pixels: BTreeMap<i64, LinkPixel>,
    link_pixels: HashMap<i64, Vec<i64>>,
    clicks: Vec<LinkClick>,
}

/// Thread-safe in-memory store backed by [`RwLock`].
#[derive(Debug, Default)]
pub struct InMemoryStore {
    state: RwLock<MemoryState>,
}

impl InMemoryStore {
    /// Creates an empty [`InMemoryStore`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl LinkStore for InMemoryStore {
    fn create_campaign(&self, input: NewLinkCampaign) -> Result<LinkCampaign, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        if state
            .campaigns
            .values()
            .any(|c| c.slug == input.slug && c.deleted_at.is_none())
        {
            return Err(LinkError::DuplicateSlug(input.slug));
        }

        state.next_campaign_id += 1;
        let id = state.next_campaign_id;
        let now = Utc::now();
        let campaign = LinkCampaign {
            id,
            uuid: Uuid::new_v4().to_string(),
            tenant_id: input.tenant_id,
            owner_type: input.owner_type,
            owner_id: input.owner_id,
            name: input.name,
            slug: input.slug,
            description: input.description,
            utm_source: input.utm_source,
            utm_medium: input.utm_medium,
            utm_campaign: input.utm_campaign,
            is_active: input.is_active,
            starts_at: input.starts_at,
            ends_at: input.ends_at,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        state.campaigns.insert(id, campaign.clone());
        Ok(campaign)
    }

    fn find_campaign_by_id(&self, id: i64) -> Result<Option<LinkCampaign>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;
        Ok(state
            .campaigns
            .get(&id)
            .filter(|c| c.deleted_at.is_none())
            .cloned())
    }

    fn create_link(&self, input: NewLink, pixel_ids: &[i64]) -> Result<Link, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        if state.links.values().any(|l| l.slug == input.slug) {
            return Err(LinkError::DuplicateSlug(input.slug));
        }

        state.next_link_id += 1;
        let id = state.next_link_id;
        let now = Utc::now();
        let link = Link {
            id,
            uuid: Uuid::new_v4().to_string(),
            tenant_id: input.tenant_id,
            owner_type: input.owner_type,
            owner_id: input.owner_id,
            campaign_id: input.campaign_id,
            slug: input.slug,
            destination_url: input.destination_url,
            title: input.title,
            utm_params: input.utm_params,
            status: input.status,
            redirect_type: input.redirect_type,
            expires_at: input.expires_at,
            max_clicks: input.max_clicks,
            clicks_count: 0,
            password_hash: input.password_hash,
            qr_options: input.qr_options,
            created_by: input.created_by,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        state.links.insert(id, link.clone());
        if !pixel_ids.is_empty() {
            state.link_pixels.insert(id, dedup_ids(pixel_ids));
        }
        Ok(link)
    }

    fn update_link(
        &self,
        id: i64,
        update: LinkUpdate,
        pixel_ids: Option<&[i64]>,
    ) -> Result<Link, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        if let Some(ref new_slug) = update.slug
            && state
                .links
                .values()
                .any(|l| l.id != id && l.slug == *new_slug)
        {
            return Err(LinkError::DuplicateSlug(new_slug.clone()));
        }

        let link = state
            .links
            .get_mut(&id)
            .filter(|l| l.deleted_at.is_none())
            .ok_or_else(|| LinkError::NotFound(format!("id:{id}")))?;

        apply_link_update(link, update);
        let updated = link.clone();

        if let Some(ids) = pixel_ids {
            state.link_pixels.insert(id, dedup_ids(ids));
        }

        Ok(updated)
    }

    fn soft_delete_link(&self, id: i64) -> Result<bool, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        let Some(link) = state.links.get_mut(&id) else {
            return Ok(false);
        };
        if link.deleted_at.is_some() {
            return Ok(false);
        }
        let now = Utc::now();
        link.deleted_at = Some(now);
        link.updated_at = now;
        Ok(true)
    }

    fn find_link_by_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<Link>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;

        let scoped_tenant = tenant_id.filter(|t| !t.is_empty());
        Ok(state
            .links
            .values()
            .find(|l| {
                l.deleted_at.is_none()
                    && l.slug == slug
                    && scoped_tenant.is_none_or(|t| l.tenant_id.as_deref() == Some(t))
            })
            .cloned())
    }

    fn find_link_by_id(&self, id: i64) -> Result<Option<Link>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;
        Ok(state
            .links
            .get(&id)
            .filter(|l| l.deleted_at.is_none())
            .cloned())
    }

    fn create_pixel(&self, input: NewLinkPixel) -> Result<LinkPixel, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        state.next_pixel_id += 1;
        let id = state.next_pixel_id;
        let now = Utc::now();
        let pixel = LinkPixel {
            id,
            uuid: Uuid::new_v4().to_string(),
            tenant_id: input.tenant_id,
            owner_type: input.owner_type,
            owner_id: input.owner_id,
            name: input.name,
            provider: input.provider,
            pixel_id: input.pixel_id,
            custom_script: input.custom_script,
            is_active: input.is_active,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        };
        state.pixels.insert(id, pixel.clone());
        Ok(pixel)
    }

    fn attach_pixels(&self, link_id: i64, pixel_ids: &[i64]) -> Result<(), LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;
        if !state
            .links
            .get(&link_id)
            .is_some_and(|l| l.deleted_at.is_none())
        {
            return Err(LinkError::NotFound(format!("id:{link_id}")));
        }
        state.link_pixels.insert(link_id, dedup_ids(pixel_ids));
        Ok(())
    }

    fn find_active_pixels_for_link(&self, link_id: i64) -> Result<Vec<LinkPixel>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;

        let Some(ids) = state.link_pixels.get(&link_id) else {
            return Ok(Vec::new());
        };
        Ok(ids
            .iter()
            .filter_map(|pid| state.pixels.get(pid))
            .filter(|p| p.is_active && p.deleted_at.is_none())
            .cloned()
            .collect())
    }

    fn record_click(&self, click: NewLinkClick) -> Result<LinkClick, LinkError> {
        let mut state = self
            .state
            .write()
            .map_err(|e| LinkError::Storage(format!("write lock poisoned: {e}")))?;

        state.next_click_id += 1;
        let id = state.next_click_id;
        let persisted = LinkClick {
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
        };
        state.clicks.push(persisted.clone());

        if let Some(link) = state.links.get_mut(&click.link_id) {
            link.clicks_count += 1;
        }
        Ok(persisted)
    }

    fn clicks_per_day(&self, filter: &AnalyticsFilter) -> Result<Vec<DailyClicksPoint>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;

        let mut grouped: BTreeMap<String, (u64, HashSet<String>, u64)> = BTreeMap::new();
        for click in state
            .clicks
            .iter()
            .filter(|c| click_matches(c, filter, true))
        {
            let date = click.created_at.format("%Y-%m-%d").to_string();
            let entry = grouped.entry(date).or_default();
            entry.0 += 1;
            entry.1.insert(click.ip_hash.clone());
            if click.is_qr_scan {
                entry.2 += 1;
            }
        }

        Ok(grouped
            .into_iter()
            .map(|(date, (total, visitors, qr))| DailyClicksPoint {
                date,
                total_clicks: total,
                unique_visitors: visitors.len() as u64,
                qr_scans: qr,
            })
            .collect())
    }

    fn country_by_link_matrix(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CountryLinkMatrixRow>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;

        let mut grouped: HashMap<(String, i64, String), (u64, HashSet<String>)> = HashMap::new();
        for click in state
            .clicks
            .iter()
            .filter(|c| click_matches(c, filter, true))
        {
            let Some(link) = state.links.get(&click.link_id) else {
                continue;
            };
            let country = click
                .country_code
                .as_deref()
                .filter(|c| !c.is_empty())
                .unwrap_or("UNKNOWN")
                .to_owned();
            let entry = grouped
                .entry((country, link.id, link.slug.clone()))
                .or_default();
            entry.0 += 1;
            entry.1.insert(click.ip_hash.clone());
        }

        let mut rows: Vec<CountryLinkMatrixRow> = grouped
            .into_iter()
            .map(
                |((country_code, link_id, slug), (total_clicks, visitors))| CountryLinkMatrixRow {
                    country_code,
                    link_id,
                    slug,
                    total_clicks,
                    unique_visitors: visitors.len() as u64,
                },
            )
            .collect();

        rows.sort_by(|a, b| {
            b.total_clicks
                .cmp(&a.total_clicks)
                .then_with(|| a.link_id.cmp(&b.link_id))
                .then_with(|| a.country_code.cmp(&b.country_code))
        });

        Ok(rows)
    }

    fn campaign_funnel_comparison(
        &self,
        filter: &AnalyticsFilter,
    ) -> Result<Vec<CampaignFunnelSummary>, LinkError> {
        let state = self
            .state
            .read()
            .map_err(|e| LinkError::Storage(format!("read lock poisoned: {e}")))?;

        let scoped_tenant = filter.tenant_id.as_deref().filter(|t| !t.is_empty());

        let mut links_per_campaign: HashMap<i64, u64> = HashMap::new();
        for link in state.links.values().filter(|l| l.deleted_at.is_none()) {
            if let Some(cid) = link.campaign_id
                && scoped_tenant.is_none_or(|t| link.tenant_id.as_deref() == Some(t))
            {
                *links_per_campaign.entry(cid).or_default() += 1;
            }
        }

        let mut stats: HashMap<i64, (u64, HashSet<String>, u64, u64, u64)> = HashMap::new();
        for click in state
            .clicks
            .iter()
            .filter(|c| click_matches(c, filter, false))
        {
            let Some(cid) = click.campaign_id else {
                continue;
            };
            let entry = stats.entry(cid).or_default();
            entry.0 += 1;
            entry.1.insert(click.ip_hash.clone());
            if click.is_qr_scan {
                entry.2 += 1;
            }
            if click.is_robot {
                entry.4 += 1;
            } else {
                entry.3 += 1;
            }
        }

        let mut rows: Vec<CampaignFunnelSummary> = state
            .campaigns
            .values()
            .filter(|c| {
                c.deleted_at.is_none()
                    && scoped_tenant.is_none_or(|t| c.tenant_id.as_deref() == Some(t))
            })
            .map(|c| {
                let (total, visitors, qr, human, bot) = stats.remove(&c.id).unwrap_or_default();
                CampaignFunnelSummary {
                    campaign_id: c.id,
                    campaign_name: c.name.clone(),
                    campaign_slug: c.slug.clone(),
                    total_links: links_per_campaign.get(&c.id).copied().unwrap_or(0),
                    total_clicks: total,
                    unique_visitors: visitors.len() as u64,
                    qr_scans: qr,
                    human_clicks: human,
                    bot_clicks: bot,
                }
            })
            .collect();

        rows.sort_by(|a, b| match b.total_clicks.cmp(&a.total_clicks) {
            Ordering::Equal => a.campaign_id.cmp(&b.campaign_id),
            other => other,
        });

        Ok(rows)
    }
}

fn apply_link_update(link: &mut Link, update: LinkUpdate) {
    if let Some(campaign_id) = update.campaign_id {
        link.campaign_id = campaign_id;
    }
    if let Some(slug) = update.slug {
        link.slug = slug;
    }
    if let Some(destination_url) = update.destination_url {
        link.destination_url = destination_url;
    }
    if let Some(title) = update.title {
        link.title = title;
    }
    if let Some(utm_params) = update.utm_params {
        link.utm_params = utm_params;
    }
    if let Some(status) = update.status {
        link.status = status;
    }
    if let Some(redirect_type) = update.redirect_type {
        link.redirect_type = redirect_type;
    }
    if let Some(expires_at) = update.expires_at {
        link.expires_at = expires_at;
    }
    if let Some(max_clicks) = update.max_clicks {
        link.max_clicks = max_clicks;
    }
    if let Some(password_hash) = update.password_hash {
        link.password_hash = password_hash;
    }
    if let Some(qr_options) = update.qr_options {
        link.qr_options = qr_options;
    }
    link.updated_at = Utc::now();
}

fn click_matches(click: &LinkClick, filter: &AnalyticsFilter, check_link: bool) -> bool {
    if check_link && filter.link_id.is_some_and(|lid| click.link_id != lid) {
        return false;
    }
    if filter.from.is_some_and(|from| click.created_at < from) {
        return false;
    }
    if filter.to.is_some_and(|to| click.created_at > to) {
        return false;
    }
    let scoped = filter.tenant_id.as_deref().filter(|t| !t.is_empty());
    !scoped.is_some_and(|t| click.tenant_id.as_deref() != Some(t))
}

fn dedup_ids(ids: &[i64]) -> Vec<i64> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        if seen.insert(id) {
            out.push(id);
        }
    }
    out
}
