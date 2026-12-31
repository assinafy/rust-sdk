# Changelog

All notable changes to the `assinafy` crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate adheres to
[Semantic Versioning](https://semver.org/).

## [3.21.0] - 2026-12-31

### Added

- `AssignmentItemField` exposes `is_read_only`, `is_visible` and `regex`, so
  signers can tell which placed fields to leave out when signing.
- `AssignmentItemSigner` exposes the signer's language and terms acceptance, and
  `EmbedOrigin` its resource discriminator.

### Changed

- `exchange_session` refuses a parent origin over 255 characters before sending,
  keeping the single-use token.
- Webhook guidance: skip a repeated `webhook-id` and still answer it with a
  `2xx`. Other statuses count toward pausing the endpoint.

### Fixed

- `Debug` on `WhatsAppNotification` no longer prints the message, which can hold
  a verification code, or the phone number. `Activity` omits its payload and
  origin.

## [3.20.0] - 2026-12-29

### Added

- Assignments, template documents and envelopes can hide signers from each
  other with `hide_signers` and `hide_signer_count`.
- `PlacedFieldOverride` renames a placed field or changes whether it is required
  for one assignment or envelope document.
- Uploads and the creation of signers, tags, teams, fields and workspaces accept
  an idempotency key.
- `signers(account).update_cancelling_previous_links(...)` closes signing links
  already sent when a contact is corrected.
- `AccountColors` sets or clears the workspace brand colors. Logos accept WebP.
- `SignerReplacementPreview` gives typed access to replacement and handoff previews.
- Signer document lists offer a compact, paged search, and filter by tags with
  workspace credentials.
  Document search filters by method and tags. Template lists can include the
  default document tags.
- Activities expose the location of their origin. A signing document's current
  signer exposes its role and whether it can hand off.

### Fixed

- Assignment estimates include signer IDs, as required with approvers.
- Template estimates include signing steps and embedded signers.
- Template signer options apply to every signer sharing a role.
- Template editor fields accept numbers and `true`. Empty text is refused before
  sending.
- Webhook lists decode deliveries without an event and endpoints without a URL.

## [3.19.0] - 2026-12-24

### Added

- Immediate assignments accept an idempotency key to recover a lost response
  without sending another invitation or charging twice.
- Senders can require a signature image on assignments, template documents
  and envelopes, including scheduled sends.
- Users and workspace owners can configure alerts for undeliverable signer emails.
- `users().me_with_accounts()` returns the profile and workspace memberships.
  `account(id).upload_logo_with_result(...)` returns the stored logo metadata.

## [3.18.0] - 2026-12-22

### Added

- Assignments support approval before signing. Verified participants can read
  their role, approve a document or transfer pending documents once.
- Assignments and envelopes carry handoff settings through pricing, creation
  and scheduling. Senders can preview and replace a pending signer.

### Changed

- Assignment requests reject shared digital certificate steps. Creating or
  scheduling a collect assignment requires at least one placed field.
- Identity review debug output omits reviewer notes and evidence.

## [3.17.0] - 2026-12-18

### Added

- Owners can manage document retention, check hiding dates, keep individual
  documents, list hidden documents and restore them before erasure.
- Hash verification returns `erased_at` for documents erased under retention.
- Document search can expand `awaiting_certification`. Signer document lists
  expose `is_readable` when requested with a signer access code.
- Owners can configure emails for approaching and reaching the monthly
  document limit on Free workspaces.

## [3.16.0] - 2026-12-17

### Added

- Move templates between teams with `TemplatesApi::move_to_team`. Templates expose
  `team_id` and team moves report the number of templates moved.
- Set signing capacities for template roles and envelope signers. A contact can sign
  an assignment in two capacities with one invitation and verification.
- Require scrolling when creating or scheduling an assignment. The signer can read
  the requirement and declare scrolling for a single document or a batch.
- Read the workspace two-factor authentication policy and change it with
  `AccountApi::update_with_mfa`.

### Fixed

- Assignment estimates preserve signing steps and embedded flags. Template creation
  and estimates reject incompatible notification and verification methods.
- The OAuth example rejects ambiguous or empty callback results.

## [3.15.0] - 2026-12-14

### Added

- Create and update choice fields with `ChoiceFieldOptions`. Field definitions and assignment
  items expose the available choices and display style.
- `sign_with_values` accepts text, checkboxes, JSON numbers and empty values in one request.
  `sign` continues to take string values.
- `TagsApi::expand` requests tag usage and document, template and default-tag counts.
- Workspace signing features include Teams. Profile and workspace models preserve additional
  account metadata and the user's optional MFA status.

### Fixed

- Assignment creation, scheduling and estimates reject mismatched notification channels.
  Embedded assignment and template requests reject incompatible verification methods.
- Webhook debug output omits private event data and endpoint responses.

## [3.14.0] - 2026-12-11

### Added

- Teams through `Client::teams(account)`: list, create, update and delete teams (optionally
  moving what they hold), add and remove members, move a team's documents and envelopes, and
  read or set a member's credential reach. Typed `Team`, `TeamVisibility`, `MemberCredentials`,
  `OAuthGrantReach`, `TeamMembersAdded` and `TeamMoveResult`, with `TeamBody` and
  `MemberCredentialsBody`.
- `DocumentsApi::move_to_team` and `EnvelopesApi::move_to_team`; `team_id` on
  `UploadDocumentRequest`, `TemplateDocumentOptions`, `Document` and `DocumentEnvelope`.
- Workspace identity: `AccountApi::identity` and `AccountApi::update_identity` with
  `UpdateAccountIdentityBody`, `AccountIdentity` and `AccountAddress`.
- `SignerSelfApi::set_language`, plus `language` on `Signer`, `SignerSelf`, `AssignmentSigner`,
  `DeclinedBy` and `UserProfile`.
- `AccountUsage::kind` and `AccountUsage::features` (`SubscriptionType`, `SubscriptionFeature`).
- `scope::TEAMS_READ` and `scope::TEAMS_WRITE`.
- `#[must_use]` on request builders and `ClientBuilder`.

### Changed

- A collect assignment can be created without `signers` when its entries place the signers'
  fields. Scheduling an assignment requires `signers`: a body with only the legacy `signer_ids`
  alias, which the scheduled-send route answers with `400`, is refused before sending.
- `SearchDocumentsRequest::new("")` omits the empty `search` parameter, so status, envelope and
  sort filters work alone.
- An assignment `method` this version does not know decodes as `None` instead of failing the
  response. Notification preferences, embed responses and assignment summaries tolerate missing
  fields.
- `VerifyCodeBody` never serializes the signer access code.
- serde 1.0.230 and compatible patch updates of other dependencies.

### Fixed

- An HTTPS client no longer follows a download redirect or a discovery URL to plain HTTP on a
  loopback host.
- Envelope responses without `signing_urls` decode.
- Request and response documentation for document deletion, signer-scoped document reads, signing
  results, token re-sends, template list items, identity reviews, WhatsApp notification buttons,
  push preferences, webhook endpoint updates and OAuth discovery metadata.

## [3.13.1] - 2026-12-08

### Added

- `DocumentsApi::delete_if_unassigned` atomically deletes only documents without an assignment.
- `SignerSelfApi::accept_terms_with_result` exposes the signer state returned after terms
  acceptance.

### Changed

- OAuth ID-token validation guidance uses the authorization server issuer returned by discovery.
- Webhook signature guidance distinguishes timestamp freshness from application-owned delivery-ID
  deduplication.

## [3.13.0] - 2026-12-07

### Added

- Daily or weekly automatic reminders for assignment creation and scheduled sends, plus envelope
  creation, estimates and scheduled sends.
- `SignerSelfApi::stop_reminders` stops automatic assignment or envelope reminders for the
  current signer access code.

### Changed

- Assignment creation serializes copy recipients as the published `copy_receiver_ids` field while
  still accepting the older response-shaped alias when deserializing.
- The minimum `serde_json` patch is 1.0.157.

### Fixed

- Custom base URLs and webhook destination URLs no longer expose private URL components through
  `Debug`; wire serialization remains unchanged.

## [3.12.1] - 2026-12-02

### Changed

- Updated the locked HTTP and TLS dependency patches while retaining Rust 1.86 support.

## [3.12.0] - 2026-11-30

### Added

- `DocumentsApi::cancel` cancels a document pending signature or identity review and keeps it.
- `DocumentsApi::download_certificated_thumbnail` and `download_certificated_page` fetch the
  signed renders of a certificated document.
- `ScheduledSend::next_attempt_at`, `NotificationStatus::as_str`, and `Default` for
  `Balance` and `AccountBalances`.

### Changed

- Document and template uploads take their MIME type from a PDF, DOC, DOCX or ODT file
  extension, and logo uploads from a PNG or JPEG one; `content_type` still overrides it.
- OAuth discovery refuses metadata whose `issuer` is not identical to the requested issuer or
  whose `resource` is not the API origin.
- Empty contract updates and an empty webhook endpoint URL lookup fail locally with
  `Error::Validation`; an empty notification-preference update now reports `Error::Validation`.
- `AuthorizationRequest` redacts `state` and `nonce` from `Debug`; `WebhookEndpointSecret`
  shows `previous_secret_expires_at`.
- Responses that omit optional values decode: the response wrapper's `status`, unknown notification sender
  types, usage balances, user timestamps, certified-copy availability, identity session IDs,
  copy receiver and summary signer names, and WhatsApp headers.

### Deprecated

- `CreateAssignmentBody::with_signers`; use `signers`.

### Removed

- `Client::api_keys` with `ApiKeysApi`, `ApiKeyResponse` and `CreateApiKeyBody`.
- `Client::auth_api` with `AuthApi` and its login, password, two-factor and social-login
  bodies and results, plus the `UsersApi` two-factor methods (`mfa_methods`,
  `start_totp_enrollment`, `confirm_totp_enrollment`, `regenerate_recovery_codes`,
  `remove_mfa_method`) and their models. Integrations authenticate with an API key or an
  OAuth client.

### Fixed

- Webhook signature verification accepts a `webhook-timestamp` header with surrounding
  whitespace.
- Envelope collect documents may include pages without fields.
- The OAuth example and connection test report the workflow error when the cleanup
  revocation also fails.
- Route documentation and payload examples, page-size limits (at most 50) and sort values
  follow the API reference.
- Updated locked dependencies.

## [3.11.0] - 2026-11-24

### Added

- Scheduled assignment and envelope sends, with paged history, cancellation and immediate execution.
- Signer capacities on assignment creation and estimates, plus document capacity reads.
- Document watchers, notification delivery/open history and envelope reminder estimates.
- `confirm_data_only` for signer contact confirmation without a profile read.

### Fixed

- Signer confirmation accepts the API's empty response; `confirm_data` obtains its existing
  profile return value through a subsequent signer read.
- Deserializing nullable tag colors and field regular expressions preserves explicit JSON null.
- Contract updates and renewals reject nonfinite values instead of clearing stored amounts.
- WhatsApp button URLs containing signer credentials are redacted from `Debug`.
- Updated URL parsing and locked dependencies with security and maintenance fixes.

## [3.10.1] - 2026-11-11

### Changed

- Assignment creation, template creation and signer document convenience methods
  share their request implementations while preserving existing payloads.

## [3.10.0] - 2026-11-11

### Added

- Document envelopes with cost estimation, idempotent creation, document management,
  reminders, cancellation, activity and ZIP downloads.
- Embedded signing origins and single-use iframe sessions, with embedded signer options
  for assignments and templates.
- Workspace usage and signing capabilities, notification policies, user push preferences,
  signer branding and certified-copy delivery.
- Creation credit ceilings, template idempotency keys and inline email/name signers.
- Envelope filters and expansions, related-contract document expansion, webhook test
  deliveries and secret rotation with optional 24-hour overlap.
- Machine-readable refusal codes and field validation errors.

### Fixed

- Signer artifact downloads now send the required signer access code.
- Nullable signing URLs, unlimited balances and reduced closed-signer responses decode
  without losing compatibility with existing public types.
- Error decoding retains top-level refusal details and the actual HTTP status; non-JSON
  errors omit response bodies.
- Custom transport credentials stay out of Debug output, public certified-copy downloads,
  OAuth discovery and cross-origin download requests.
- The OAuth example revokes its temporary connection before exiting.
- Updated the locked rustix dependency to 1.1.6.

## [3.9.0] - 2026-11-02

### Added

- Assignment listing supports the API's `sort` query parameter.
- Lightweight document search supports the API's `sort` query parameter.

## [3.8.0] - 2026-10-28

### Added

- Contract tracking for listing, reading, updating, relating, renewing and terminating document
  contracts, including typed terms, amendments, external references and optimistic write
  preconditions.
- Contract lifecycle notification preferences and `Document::has_contract`.
- Typed webhook event bodies, delivery attempt metadata, endpoint hold state and workspace webhook
  endpoint limits.
- Document verification codes and public verification URLs on document models.

## [3.7.1] - 2026-10-19

### Fixed

- Assignment creation and cost estimation now reject digital-certificate signers on collect
  assignments before they can be invited or charged for an assignment they cannot complete.

## [3.7.0] - 2026-10-16

### Added

- Hosted biometric identity verification with explicit consent, capture-session status and
  account review, including evidence downloads and approval or rejection decisions.
- `VerificationMethod::id_document_face_match_basic()` configures biometric verification
  for assignment and template signers. Signer profiles expose the verification method and
  assignment signers expose the identity verification status.
- Webhook endpoint lookup and deletion by exact registered URL.
- Public `ListActivitiesRequest` builder for document activity queries.
- `WebhookEndpoint::secret` preserves the signing secret returned at creation and redacts
  it from `Debug`, so OAuth applications can store it without a separate secret request.

### Fixed

- Webhook signature verification rejects an empty signing key.
- Updated locked TLS and QUIC dependencies with security fixes.

## [3.6.1] - 2026-10-12

### Added

- Two-factor authentication: `AuthApi::verify_mfa` completes a login that answered with
  `LoginResult::mfa_token`, and `UsersApi` gains `mfa_methods`, `start_totp_enrollment`,
  `confirm_totp_enrollment`, `regenerate_recovery_codes` and `remove_mfa_method`, with the
  `MfaStatus`, `MfaMethod`, `TotpEnrollment` and `RecoveryCodes` models (secrets redacted in
  `Debug`).
- `PublicApi::send_token_with_result` returns the send-token response
  `{ document, channel, recipient }` as `SendTokenResult`.
- `SignerSelfApi::list_documents_as_workspace` and `search_documents_as_workspace` read a
  signer's documents with the workspace API key or user token.
- `Error::rate_limit` and `ApiError::rate_limit` expose the `X-Rate-Limit-Limit`,
  `X-Rate-Limit-Remaining` and `X-Rate-Limit-Reset` window as `RateLimit`;
  `PaginationMeta::rate_limit_reset` carries the reset on successful list responses.
- `government_id` on `Signer`, `SignerSelf`, `AssignmentSigner` and `DeclinedBy`, and
  `resource` on `AssignmentSigner`.
- `CreateSignerBody::government_id` sets the signer's CPF/CNPJ at creation.

### Changed

- Signer-facing methods (`SignerSelfApi`, `AssignmentsApi::sign` and `AssignmentsApi::reject`)
  now require a non-empty `Auth::AccessCode` and send only that code. An API key or user token
  is refused with `Error::Config` and an empty code with `Error::Validation`, before any request.
  Use the new `*_as_workspace` methods for workspace access to a signer's documents.
- `PublicApi::send_token` accepts only the `email` channel, as the API does, and refuses another
  channel or an empty recipient with `Error::Validation`. `SendTokenBody::whatsapp` is
  deprecated.
- `SignerSelfApi::verify` sends only `{ "verification-code" }`; `VerifyCodeBody::access_code`
  is deprecated and no longer sent.
- `Error::retry_after` reads `Retry-After`; `X-Rate-Limit-Reset` is used only for a `429` that
  omits it, so other errors no longer report a retry delay.
- `PublicDocument::page_count` accepts the integer the send-token response sends as well as a
  numeric string.
- `CreateSignerBody` has a new public field, `government_id`. Code that builds it with an
  exhaustive struct literal must add `government_id: None` or use `CreateSignerBody::new`.
