//! # Assinafy Rust SDK
//!
//! Idiomatic, async Rust client for the [Assinafy](https://assinafy.com.br)
//! electronic-signature API (`https://api.assinafy.com.br/v1`).
//!
//! The SDK is organised around a single [`Client`] that exposes a resource
//! module per API surface — accounts, users, teams, signers, documents, envelopes,
//! assignments, scheduled sends, signer actions, embedded signing, templates,
//! contracts, tags, fields, webhooks, activities, public documents and OAuth.
//! Every call is `async`, returns a strongly-typed [`Result`], and
//! unwraps the API's `{ status, message, data }` response envelope. OAuth
//! metadata and token responses use flat objects.
//!
//! Account-level operations are reached via [`Client::accounts_api`] (list and
//! create accounts) and [`Client::account`] (get/update/delete an account plus
//! its theme, logo, usage, signing capabilities, retention and notification policy).
//!
//! ## Quick start
//!
//! ```no_run
//! use assinafy::Client;
//!
//! # async fn run() -> assinafy::Result<()> {
//! let client = Client::builder()
//!     .api_key("your-api-key")
//!     .build()?;
//!
//! // List signers in an account.
//! let signers = client
//!     .signers("acc_1234567890abcdef12345678")
//!     .list()
//!     .send()
//!     .await?;
//!
//! for s in &signers.data {
//!     println!("{} <{:?}>", s.full_name, s.email);
//! }
//! # Ok(()) }
//! ```
//!
//! ## Authentication
//!
//! The SDK supports the four credential schemes the API accepts:
//!
//! * [`Auth::ApiKey`] — sent as the `X-Api-Key` header (recommended for
//!   server-to-server use).
//! * [`Auth::Bearer`] — sent as `Authorization: Bearer <token>`, for access
//!   tokens obtained from the OAuth flow below.
//! * [`Auth::AccessToken`] — sent as the documented `?access-token=...` query
//!   parameter when that legacy form is required.
//! * [`Auth::AccessCode`] — sent as the `?signer-access-code=...` query
//!   parameter for signer-facing endpoints.
//!
//! Switch credentials at runtime with [`Client::with_auth`].
//!
//! ### OAuth 2.1
//!
//! An application that acts **in a user's workspace with that user's
//! permission** — rather than as the workspace itself — uses the OAuth 2.1
//! authorization-code flow with mandatory PKCE. The resulting access token
//! carries only the scopes the user approved and is used as [`Auth::Bearer`].
//! [`OAuthApi`](crate::resources::OAuthApi) covers discovery, the
//! authorization URL, the code exchange, refresh, revocation and OpenID
//! Connect userinfo.
//!
//! ## Environments
//!
//! Requests go to production by default. Point at another API base URL with
//! [`BaseUrl::custom`](BaseUrl::custom):
//!
//! ```
//! use assinafy::{BaseUrl, Client};
//!
//! let client = Client::builder()
//!     .api_key("test-key")
//!     .base_url(BaseUrl::custom("https://api.example.invalid/v1").unwrap())
//!     .build()
//!     .unwrap();
//! ```
//!
//! ## Errors
//!
//! All operations return [`Result<T, Error>`](Error). API failures preserve
//! the HTTP status, server message, structured data and top-level refusal
//! details. [`Error::code`] and [`ApiError::field_errors`] identify actionable
//! refusals and invalid fields. The API
//! rate-limits requests per minute; [`Error::is_rate_limited`] and
//! [`Error::retry_after`] surface `429` responses and the `Retry-After`
//! seconds to wait, and [`Error::rate_limit`] exposes the
//! `X-Rate-Limit-Limit`/`-Remaining`/`-Reset` window.
//!
//! ## Cargo features
//!
//! * `rustls-tls` *(default)* — TLS via [rustls].
//! * `native-tls` — TLS via the operating system's native stack.
//!
//! Enable one of them: without a TLS feature the client can reach only
//! loopback HTTP URLs.
//!
//! [rustls]: https://docs.rs/rustls

#![deny(missing_docs)]

// Compile-check every code block in both READMEs as doctests without
// duplicating the crate-level documentation above. `cfg(doctest)` keeps these
// out of the build and the rendered docs. Including the English translation
// too means a drifting example fails CI instead of shipping.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(doctest)]
#[doc = include_str!("../README.en.md")]
struct EnglishReadmeDoctests;

mod auth;
mod client;
mod config;
mod error;
mod http;
mod pagination;

pub mod models;
pub mod resources;

pub use auth::Auth;
pub use client::{Client, ClientBuilder};
pub use config::BaseUrl;
pub use error::{ApiError, Error, RateLimit, Result};
pub use http::Envelope;
pub use pagination::{Page, PaginationMeta};
