# assinafy — Rust SDK

*[Leia em português](README.md) · English*

[![Crate](https://img.shields.io/crates/v/assinafy.svg)](https://crates.io/crates/assinafy)
[![Docs](https://docs.rs/assinafy/badge.svg)](https://docs.rs/assinafy)

Async Rust client for the [Assinafy API](https://api.assinafy.com.br/v1/docs). Integrations use API keys or OAuth. Interactive account login and password management are outside the SDK. See [docs.rs](https://docs.rs/assinafy) for routes, request and response examples, and typed models.

## Install

Rust 1.86+ and edition 2024 are supported. Rust has no LTS channel; CI tests the MSRV and current stable. HTTPS uses TLS 1.2 or newer.

```toml
[dependencies]
assinafy = "3.21"
tokio = { version = "1", features = ["macros", "rt-multi-thread", "time"] }
```

The default feature is `rustls-tls`; use `default-features = false, features = ["native-tls"]` for the operating-system TLS stack.

## Quick start

```rust,no_run
use assinafy::Client;

#[tokio::main]
async fn main() -> assinafy::Result<()> {
    let client = Client::builder()
        .api_key(std::env::var("ASSINAFY_API_KEY").expect("ASSINAFY_API_KEY"))
        .build()?;
    let signers = client
        .signers("acc_1234567890abcdef12345678")
        .list()
        .per_page(50)
        .send()
        .await?;
    for signer in signers.data {
        println!("{}", signer.full_name);
    }
    Ok(())
}
```

Build one cloneable `Client` and use its resource handles: `accounts_api`, `account`, `users`, `signers`, `signer_self`, `documents`, `envelopes`, `scheduled_sends`, `embedded_signing`, `assignments`, `contracts`, `teams`, `tags`, `fields`, `templates`, `webhooks`, `activities`, `public`, and `oauth`. Calls return `assinafy::Result<T>` and unwrap the API's `{status,message,data}` envelope; OAuth metadata and tokens remain flat.

## Authentication and environments

- `Auth::ApiKey` / `ClientBuilder::api_key`: `X-Api-Key`, for server integrations.
- `Auth::Bearer`: user or OAuth token in `Authorization`.
- `Auth::AccessToken`: legacy `?access-token=` form.
- `Auth::AccessCode`: only signer routes, as `?signer-access-code=`. Supplied by the signing flow, including the hosted embed session exchange.

Production is the default; `BaseUrl::custom(...)` selects another API base URL. Custom non-loopback URLs must be HTTPS and cannot contain credentials, a query, or a fragment. Secrets and private download/capture URLs are redacted from `Debug`.

## OAuth 2.1 with PKCE

Register an exact HTTPS callback under Settings → OAuth applications. Public clients have no secret; protected servers use Confidential and add `.client_secret(...)`. Request only needed scopes; `accounts_api().list()` identifies the workspace without any. Add `account:read` for its details, `openid` for userinfo, and `offline_access` only for refresh.

1. Read `oauth().protected_resource_metadata()`, then `authorization_server_metadata(...)`.
2. Generate fresh `PkceChallenge`, state, and optional OIDC nonce; keep them in the initiating session for one attempt.
3. Build the browser URL with `AuthorizationRequest`; validate the callback origin/path, duplicate parameters, `state`, and `iss` before handling its code or error.
4. Exchange the single-use, 60-second code once with `TokenRequest::authorization_code`. Confidential clients add the secret.
5. Validate any ID token with an OIDC library: signature/JWKS, issuer, audience, expiry, and nonce. The SDK does not validate it.
6. Use `Auth::Bearer`, call `accounts_api().list()`, and persist the one workspace ID, encrypted tokens, expiry, and returned scopes.
7. Serialize refreshes per connection. Every refresh rotates the token for another 30 days; atomically save the new refresh token before using the access token. Never retry an uncertain refresh or reuse a retired token.
8. Revoke the current refresh token once with `RevokeRequest` before deleting a connection.

Token and revocation requests are form-encoded, never redirected, and sent once. `offline_access` is not returned in the granted `scope`.

## Complete document and signing flow

1. Create or reuse signers with `signers(account).create(...)`; provide the contact required by the selected channel and `government_id` when needed. To correct a contact and stop the links already sent to it, make the change itself with `update_cancelling_previous_links(...)`, then resend. Signers who have signed keep their link.
2. Upload a PDF, DOC, DOCX or ODT file (≤25 MB, ≤2000 pages) with `documents().upload(...)`, or instantiate a template with existing signer IDs or inline email/name contacts.
3. Persist IDs and poll `documents().get(...)` with a deadline. For uploads, wait for `metadata_ready`. Template sends create the assignment in the background. Skip steps 4–5 for those, wait for `pending_signature`, and stop on `failed`.
4. Add tags by **name**. Choose `Virtual` or place at least one field per signer for `Collect`. Give each certificate signer a separate step. Call `assignments().estimate_cost_with_options(...)` and check `has_sufficient_resources` and `total_credits`.
5. For an immediate send, save a unique key and set `AssignmentCreateOptions::default().idempotency_key(key)` before calling `create_with_options(...)`. Save the assignment ID. After a lost response, the same key on that document retrieves the assignment without another charge or invitation. OAuth needs `documents:read` for this protection. Without it or a key, read the document before another send.
6. The API sends invitations. Email links open a resend page. WhatsApp-only and embedded signers have no link in the response. With the participant’s access code, confirm virtual signer data with `confirm_data_only(...)` and record their acceptance via `accept_terms_with_result()`. For email or WhatsApp OTP, pass their code to `verify(&VerifyCodeBody::new(code))`. Follow the verified role below. Virtual signers call `sign(document_id, assignment_id, [])`.
7. Await a verified webhook or poll with a deadline. Once the document is `certificated`, use `documents().download_artifact(...)` with `ArtifactName::Certificated`, `Pades`, `CertificatePage` or `Bundle`.
8. To stop a request that is pending signature or identity review, `documents().cancel(...)` moves it to `rejected_by_user`, notifies its people and keeps the document; `delete(...)` cancels and removes it. Use `delete_if_unassigned(...)` for an atomic no-assignment guard. Cancel an envelope's document through the envelope.

Allowed verification/notification pairs:

| Verification | Notification | Notes |
| --- | --- | --- |
| `Email` | `Email` | Free OTP; default. |
| `Whatsapp` | `Whatsapp` | OTP; notification is plan-gated and billed. |
| `DigitalCertificate` | `Email` or `Whatsapp` | Signer's ICP-Brasil A1/A3 certificate; virtual only; produces PAdES. |
| `VerificationMethod::id_document_face_match_basic()` | `Email` or `Whatsapp` | Hosted document/face capture with explicit consent. |

Use one notification channel. If you omit both settings, the API uses email. If you supply one, it infers the other. Certificate signers need a virtual assignment and their own step. Biometric verification requires a valid CPF and explicit consent.

Set `.require_signature_image(true)` on `AssignmentCreateOptions`, `TemplateDocumentOptions` or the envelope creation request to require an image for virtual signing. It also applies to scheduled assignments and envelopes. Check `signer_self().me().await?.has_signature`. On `SignatureMissing`, have the signer upload their image with `upload_signature(SignerType::Signature, "image/png", bytes)`. Certificate signers are exempt.

On paid plans, `.hide_signers(true)` on the same three keeps signers from seeing each other. The sender is still named. Add `.hide_signer_count(true)` to hide how many there are. Certificate signers cannot take part.

### Approvals, handoff and replacement

On paid plans, add reviewers with `AssignmentCreateOptions::default().approver(id, VerificationMethod::Email)`. Each needs a distinct contact and Email or Whatsapp verification. Keep at least one signer. Everyone must approve before signing begins. A rejection stops the document.

After verification, read `signer_self().workflow()`. A `ParticipantRole::Approver` reviews the document and chooses `approve(None)` or `decline(document, assignment, reason)`. Pass `Some(true)` only after scrolling to the end. A `ParticipantRole::Signer` signs or, when `handoff` is present, can transfer once using `handoff(&body)` with a `HandoffBody`. Enable this on assignment options or the envelope request with `.allow_handoff(true)`. Original channel prices apply and the old pending links expire.

To replace a pending signer as the sender, call `assignments().replacement_preview(document, current)`. Confirm the contacts, document order and credits, then pass a `ReplaceSignerBody` with the new contact and reason to `replace_signer`. After a 409, refresh the preview or workflow and request confirmation again.

### Signing capacities and scrolling

List a contact once in the assignment body. To sign in two capacities, use `AssignmentCreateOptions::default().sign_in_two_capacities(id, SignerCapacity::Party, SignerCapacity::Witness, [])`. For collect, replace `[]` with one capacity per field belonging to this contact, in page-entry and field order. Use both capacities. Pass the same options to the estimate and send. One invitation and verification cover both certificate rows.

To require scrolling, set `.require_scroll_to_end(true)` on assignment options when creating or scheduling. The signer client reads `signable_document_with_expand(None, Some("require_scroll_to_end"), None)`. When required, wait until the signer reaches the end, then call `sign_after_scroll(document_id, assignment_id, items)` or `sign_multiple_after_scroll(&batch)` once all required documents have been scrolled. This records the signing page’s declaration. Never supply it automatically on `ScrollToEndRequired`.

### Collect fields

Use `fields(account).list().include_standard(true).send()` to find field IDs. Create a checkbox with `CreateFieldBody::new("checkbox", name)`. For a choice, pass `CreateFieldBody::new("choice", name)` and `ChoiceFieldOptions::default().choices(["Monthly", "Annual"]).display(Some(ChoiceDisplay::Radio))` to `create_with_options`. On update, omit display to keep it or use `.display(None)` to restore the menu.

Place fields with `AssignmentEntry` and `AssignmentField` in 150-DPI page pixels. Each signer needs both signature and initials images via `upload_signature`. Read the offered choices from each assignment item. To rename a field or change whether it is required in one request only, use `.override_field(entry, field, PlacedFieldOverride::default().name("Job title").required(false))` on the assignment options. Envelopes take the document index first. Changes to a field definition affect future assignments. After validation, call `signer_self().sign_with_values(...)` with items built by `SignDocumentItem::with_value` and `SignValue::{Text, Checkbox, Number, Empty}`. Required checkboxes must be true. Omit read-only fields.

Use `tags(account).expand("in_use,documents_count,templates_count,default_for_templates_count")` to request usage with tag results. The first two fields require visibility into every team. Check `account(id).get_with_signing_features()` for Teams and signing capabilities.

### Biometric and certificate completion

The signer client must carry only `Auth::AccessCode`. For biometric verification, inspect `signer_self().identity_verification()`, call `start_identity_verification(true)` only after explicit consent and when `can_start`, and open the returned bearer URL unchanged—including its fragment. Never log or store that URL in browser storage. Poll with a deadline: `Expired` may restart; `Declined` or `Abandoned` requires a new document and assignment.

`InReview` permits signing but holds certification. The workspace reads `assignments().identity_verification(...)`, downloads only named evidence images, and submits an explicit `IdentityReviewDecision`. Approval releases certification after all signatures; rejection cancels the document. Evidence images disappear after review.

A1/A3 completion requires the signer's own certificate and the Web PKI browser extension. Its start/complete handshake is outside the published OpenAPI contract and this server SDK; the SDK fully configures, estimates, creates, and observes certificate assignments and downloads their PAdES artifact.

## Document access and retention

With a signer code, check `is_readable` on `signer_self().list_documents(signer).send()`. When false, ask the signer to open that document's own link. To distinguish a completed signing from certification in progress, use `SearchDocumentsRequest::new("").expand_awaiting_certification()`. A true value means all signatures are in and certification has yet to start.

Owners on eligible plans read `account(id).document_retention()` and set the period with `set_document_retention(Some("P12M"))`. The period applies to previously finished documents too. Owners get seven days' notice before hiding. Check `documents().retention(doc)` and use `documents().keep(doc)` to exempt a document permanently.

**Disabling retention with `None` still leaves hidden documents scheduled for erasure.** Owners on any plan can page through `account(id).hidden_documents(Some(1), Some(20))` and call `restore_hidden_document(doc)` before erasure starts, normally 30 days after hiding. Restoration also exempts the document. After erasure, hash verification can still succeed with `erased_at` set. The files are gone.

## Templates, contracts, and webhooks

Template document creation accepts existing signer IDs or inline `TemplateDocumentSigner::from_email(role, email, name)` contacts. `estimate_cost` projects only pricing fields. Use `TemplateDocumentOptions::default().sign_as(role_id, capacity)` with `estimate_cost_with_options` and `create_document_with_options`. Template CRUD and page download remain available through the compatibility methods.

`contracts(account)` covers list, get/update, related family, renew, and terminate. Nullable update fields distinguish omitted/value/JSON `null`; pass the last `updated_at` for optimistic concurrency. Contract values must be finite; use `clear_value()` to send null. Set at least one field on an update. Never retry writes automatically; access depends on workspace permissions and subscription availability.

For signed webhooks, create an endpoint with `signing_enabled(true)`, encrypt the one-time returned `secret`, and verify the **raw** body before parsing with `verify_webhook_signature`. Store processed webhook IDs, skip repeated ones and still answer them with a `2xx`. OAuth apps cannot read an existing secret, but can rotate it with `webhooks:write`. `rotate_endpoint_secret_with_overlap(id, true)` retains the previous key for 24 hours; store the new key before switching verification.

## Envelopes, embedded signing, and notifications

Use `envelopes(account)` to estimate and send up to 20 prepared documents in one invitation per signer, then read, rename, cancel, add/remove documents, resend reminders, inspect activity, or download the ZIP. Each document names its signers and virtual/collect fields. Certificate and biometric verification still apply. Persist IDs and use the creation request’s `Idempotency-Key` when resuming the same request.

For a capacity shared across all documents, build `let request = envelopes.create(body).sign_as(id, capacity);` and call `request.estimate_cost().await?`. Then use `request.send()` or `request.schedule(send_at)`. An idempotency key applies only to immediate creation.

Set `max_total_credits` on assignments, templates or envelopes to cap spending. A `CreditCeilingExceeded` refusal creates and charges nothing. Template and envelope creation also support idempotency keys, as do uploads (`UploadDocumentRequest::idempotency_key`), signers, tags, teams and fields (`create_with_idempotency_key`) and workspaces (`create_with_options`). With OAuth, a key only protects a retry if the token has the resource's `read` scope. Scheduling never does.

For embedded signing, configure exact origins with `embedded_signing()`, mark the assignment/template signer embedded, create a short-lived session, and load its URL in the iframe. Exchange is single-use, even on failure: never retry it. Keep the session URL and signer access code private; embedded signers still receive the normal invitation. Iframes support Email/Whatsapp verification; biometric and certificate completion use the hosted signing flow.

Use `UpdateNotificationPreferencesBody::new().signer_email_failed(true)` with `users().update_notification_preferences(...)` for delivery failure emails. Owners control workspace delivery alerts with `UpdateNotificationPolicyEvents::new().signer_email_failed(true)`. Push preferences are independent. For `signature_request_delivery_failed`, check `notification_history(document)` for the reason.

Use `.plan_limit_near(true).plan_limit_reached(true)` on email preferences for Free plan alerts. Signers can read `theme()`, use `download_logo()` and request a certified copy. Renew expired download links with the resend operation.

## Scheduled sends, signer capacities, and watchers

Use `assignments().schedule(document, body, options, send_at)` or `envelopes(account).schedule(body, send_at)` to defer sending by one hour to 90 days. New schedules require an active paid plan or contract. Expirations must be at least two hours after the scheduled time. Creation stores the request without charging; execution checks current permissions, prices and balances. Keep the returned ID, list through `scheduled_sends(account)`, and use `cancel(id)` or `send_now(id)` while pending. Scheduling has no idempotency key; never repeat an uncertain creation. A send-now refusal leaves it pending.

Set `AssignmentCreateOptions::default().sign_as(signer, SignerCapacity::Witness)` for certificate-page capacities, use the same options with `estimate_cost_with_options`, and read stored capacities with `documents().signer_capacities(document)`. `set_watchers(document, ids)` replaces up to ten email contacts; an empty list clears them. Watchers receive outcome emails without attachments and require workspace credentials other than OAuth. `notification_history(document)` includes delivery/open timestamps; `envelopes(account).estimate_resend_cost(envelope, signer)` prices a reminder without sending it.

Use `AssignmentCreateOptions::default().reminder(ReminderFrequency::Daily)` for automatic email reminders on assignment creation or scheduling. Envelope creation uses `.create(body).reminder(frequency).send()`; envelope estimates and scheduled sends use their `*_with_reminder` methods. Automatic reminders require a paid plan, apply only to email-notified signers, run on weekdays, and stop after five per signer. A signer can call `signer_self().stop_reminders()` with their access code; manual and deadline notices continue.

## Teams, workspace identity, and language

On plans with Teams, `teams(account)` lists, creates (`TeamBody::new(name)`, visibility `team` or `sender`), updates and deletes teams, adds or removes members, and moves everything a team holds with `move_contents(team, destination)`; `None` sends `null`, leaving it visible to the whole workspace. `delete` answers `409` while the team holds documents, envelopes or templates; `delete_moving_contents` moves them first. File a new document with `UploadDocumentRequest::team_id` or `TemplateDocumentOptions::team_id`, and move existing documents or envelopes with `documents().move_to_team` and `envelopes(account).move_to_team`. Owners read and set each member's API-key and OAuth-grant reach with `member_credentials` and `set_member_credentials`; OAuth apps use `teams:read`/`teams:write` and never change credentials. Without the plan feature the API answers `403 PlanRestricted`.

Use `templates(account).move_to_team(template_id, Some(team_id))` with `templates:write`. Every team member can see the template. New documents inherit its team. Earlier documents stay in place. Only owners can pass `None` to make the template workspace-wide.

Owners can read `Account::require_mfa` and set the dashboard login policy with `account(id).update_with_mfa(&UpdateAccountBody::new(), true)`. Enable two-factor authentication on the owner account first. Members without it must enable it to regain access. API keys and third-party OAuth tokens are unaffected. With an API key, use `users().me_with_accounts()` for the profile and memberships. Use `account(id).upload_logo_with_result(...)` for the stored logo version, type and timestamp. Set or clear the brand colors with `update_with_colors(&UpdateAccountBody::new(), &AccountColors::default().primary(Some("ff8800")))`.

The owner reads and saves the workspace identity (CPF/CNPJ, name, address and contact) with `account(id).identity()` and `update_identity(...)`; the first save requires name, taxpayer ID, phone, email and address. A signer chooses the language of the signing page and e-mails with `signer_self().set_language("en")`.

## Queries, errors, and compatibility

List builders expose supported `search`, `sort`, filter, `page`, and `per_page` options. Assignment listing and lightweight document search both support `sort`. Results are `Page<T>` with pagination and rate-limit metadata.

`Error::Api` preserves HTTP status, server message, refusal `code()` and field errors, structured data, `Retry-After`, rate-limit headers, and OAuth error codes. Decode errors report category/location/body length, never the response body. Caller-supplied path IDs cannot retarget a route; authenticated binary redirects keep credentials only on safe same-origin HTTPS URLs.

Unknown documented response values are retained where the public model supports an `Other`/`Unknown` variant.

## Validation

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo test --doc --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --locked
cargo build --all-targets --no-default-features --features native-tls --locked
```

Run the all-target/all-feature tests on Rust 1.86 as well.

## License

[MIT](LICENSE)
