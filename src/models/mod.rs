//! Domain models, creation inputs, and cross-runtime DTOs matching `SPEC.md`.

pub mod dtos;
pub mod entities;

pub use dtos::{
    CachedLink, CampaignFunnelSummary, ClientDeviceProfile, CountryLinkMatrixRow, DailyClicksPoint,
    GeoLocation, PixelPayload,
};
pub use entities::{
    Link, LinkCampaign, LinkClick, LinkPixel, LinkUpdate, NewLink, NewLinkCampaign, NewLinkClick,
    NewLinkPixel,
};
