//! SQLite row decoders and parameter converters for [`super::SqliteLinkStore`].

use std::collections::BTreeMap;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Row;
use rusqlite::types::Value;

use crate::enums::{LinkStatus, PixelProvider, RedirectType};
use crate::error::LinkError;
use crate::models::{Link, LinkCampaign, LinkPixel};
use crate::store::SqlParam;

pub(crate) fn fmt_dt(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Micros, true)
}

pub(crate) fn parse_dt(raw: &str) -> Result<DateTime<Utc>, rusqlite::Error> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })
}

pub(crate) fn parse_opt_dt(raw: Option<String>) -> Result<Option<DateTime<Utc>>, rusqlite::Error> {
    raw.as_deref().map(parse_dt).transpose()
}

pub(crate) fn to_rusqlite_values(params: &[SqlParam]) -> Result<Vec<Value>, LinkError> {
    params
        .iter()
        .map(|p| match p {
            SqlParam::Null => Ok(Value::Null),
            SqlParam::Int(v) => Ok(Value::Integer(*v)),
            SqlParam::UInt(v) => i64::try_from(*v)
                .map(Value::Integer)
                .map_err(|_| LinkError::Storage(format!("integer overflow: {v}"))),
            SqlParam::Bool(v) => Ok(Value::Integer(i64::from(*v))),
            SqlParam::Text(v) => Ok(Value::Text(v.clone())),
        })
        .collect()
}

pub(crate) fn decode_campaign(row: &Row<'_>) -> rusqlite::Result<LinkCampaign> {
    let is_active: i64 = row.get("is_active")?;
    Ok(LinkCampaign {
        id: row.get("id")?,
        uuid: row.get("uuid")?,
        tenant_id: row.get("tenant_id")?,
        owner_type: row.get("owner_type")?,
        owner_id: row.get("owner_id")?,
        name: row.get("name")?,
        slug: row.get("slug")?,
        description: row.get("description")?,
        utm_source: row.get("utm_source")?,
        utm_medium: row.get("utm_medium")?,
        utm_campaign: row.get("utm_campaign")?,
        is_active: is_active != 0,
        starts_at: parse_opt_dt(row.get("starts_at")?)?,
        ends_at: parse_opt_dt(row.get("ends_at")?)?,
        created_at: parse_dt(&row.get::<_, String>("created_at")?)?,
        updated_at: parse_dt(&row.get::<_, String>("updated_at")?)?,
        deleted_at: parse_opt_dt(row.get("deleted_at")?)?,
    })
}

pub(crate) fn decode_link(row: &Row<'_>) -> rusqlite::Result<Link> {
    let status_raw: String = row.get("status")?;
    let status = status_raw.parse::<LinkStatus>().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;

    let redirect_raw: i64 = row.get("redirect_type")?;
    let redirect_u16 = u16::try_from(redirect_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(err))
    })?;
    let redirect_type = RedirectType::from_u16(redirect_u16).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(err))
    })?;

    let utm_raw: Option<String> = row.get("utm_params")?;
    let utm_params: Option<BTreeMap<String, Option<String>>> = utm_raw
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?;

    let qr_raw: Option<String> = row.get("qr_options")?;
    let qr_options: Option<serde_json::Value> = qr_raw
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?;

    let max_clicks: Option<i64> = row.get("max_clicks")?;
    let clicks_count: i64 = row.get("clicks_count")?;
    let created_by: Option<i64> = row.get("created_by")?;

    Ok(Link {
        id: row.get("id")?,
        uuid: row.get("uuid")?,
        tenant_id: row.get("tenant_id")?,
        owner_type: row.get("owner_type")?,
        owner_id: row.get("owner_id")?,
        campaign_id: row.get("campaign_id")?,
        slug: row.get("slug")?,
        destination_url: row.get("destination_url")?,
        title: row.get("title")?,
        utm_params,
        status,
        redirect_type,
        expires_at: parse_opt_dt(row.get("expires_at")?)?,
        max_clicks: max_clicks.and_then(|v| u64::try_from(v).ok()),
        clicks_count: u64::try_from(clicks_count).unwrap_or(0),
        password_hash: row.get("password_hash")?,
        qr_options,
        created_by: created_by.and_then(|v| u64::try_from(v).ok()),
        created_at: parse_dt(&row.get::<_, String>("created_at")?)?,
        updated_at: parse_dt(&row.get::<_, String>("updated_at")?)?,
        deleted_at: parse_opt_dt(row.get("deleted_at")?)?,
    })
}

pub(crate) fn decode_pixel(row: &Row<'_>) -> rusqlite::Result<LinkPixel> {
    let provider_raw: String = row.get("provider")?;
    let provider = provider_raw.parse::<PixelProvider>().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let is_active: i64 = row.get("is_active")?;

    Ok(LinkPixel {
        id: row.get("id")?,
        uuid: row.get("uuid")?,
        tenant_id: row.get("tenant_id")?,
        owner_type: row.get("owner_type")?,
        owner_id: row.get("owner_id")?,
        name: row.get("name")?,
        provider,
        pixel_id: row.get("pixel_id")?,
        custom_script: row.get("custom_script")?,
        is_active: is_active != 0,
        created_at: parse_dt(&row.get::<_, String>("created_at")?)?,
        updated_at: parse_dt(&row.get::<_, String>("updated_at")?)?,
        deleted_at: parse_opt_dt(row.get("deleted_at")?)?,
    })
}

pub(crate) fn map_sqlite_err(err: rusqlite::Error, slug_hint: Option<&str>) -> LinkError {
    if let rusqlite::Error::SqliteFailure(sqlite_err, _) = &err
        && sqlite_err.code == rusqlite::ErrorCode::ConstraintViolation
        && let Some(slug) = slug_hint
    {
        return LinkError::DuplicateSlug(slug.to_owned());
    }
    LinkError::Storage(err.to_string())
}
