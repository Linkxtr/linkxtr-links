//! GeoIP and User-Agent detection drivers matching `SPEC.md` Section 5.

pub mod device;
pub mod geo;

pub use device::{DeviceDetector, LightweightAgentDetector};
pub use geo::{
    CloudflareGeoDetector, GeoDetector, MaxMindGeoDetector, MaxMindReader, NullGeoDetector,
};
