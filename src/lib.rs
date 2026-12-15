//! # linkxtr-links
//!
//! Headless short links, retargeting pixels, privacy-first click tracking, and portable funnel
//! analytics for Rust and **Laravel for Rust** (`laravel-rust`), implementing full `SPEC.md`
//! behavioral parity with `linkxtr/laravel-links`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod analytics;
#[cfg(feature = "axum")]
pub mod axum_adapter;
pub mod cache;
pub mod config;
pub mod detectors;
pub mod engine;
pub mod enums;
pub mod error;
#[cfg(feature = "laravel")]
pub mod laravel;
pub mod manager;
pub mod models;
pub mod pixel;
pub mod prelude;
pub mod privacy;
pub mod store;
pub mod utm;
