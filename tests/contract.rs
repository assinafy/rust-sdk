mod common;

use common::{Request, mock, mock_response, validation_client};

use assinafy::models::{
    AssignmentMethod, ContractStatus, DocumentContractDetails, IdentityVerificationStatus,
    NotificationMethod, VerificationMethod,
};
use assinafy::resources::{
    CreateAssignmentBody, CreateAssignmentSigner, CreateDocumentFromTemplateBody,
    IdentityReviewBody, IdentityReviewDecision, RenewContractBody, SearchDocumentsRequest,
    TemplateDocumentSigner, TerminateContractBody, UpdateContractBody, WebhookEndpointBody,
};
use assinafy::{Auth, Error};
use serde_json::{Value, json};

fn assert_workspace(request: &Request, method: &str, path: &str) {
    assert_eq!(request.method, method);
    assert_eq!(request.url.path(), path);
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer sentinel-workspace-token")
    );
    assert!(!request.headers.contains_key("x-api-key"));
    assert!(request.url.query().is_none());
}

#[tokio::test]
async fn assignment_and_document_search_send_documented_sort_queries() {
    let (client, server) = mock(json!([]));
    client
        .assignments()
        .list("account")
        .sort("-created_at")
        .page(2)
        .per_page(50)
        .send()
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().url.query_pairs().collect::<Vec<_>>(),
        [
            ("accountId".into(), "account".into()),
            ("sort".into(), "-created_at".into()),
            ("page".into(), "2".into()),
            ("per-page".into(), "50".into()),
        ]
    );

    let (client, server) = mock(
        json!([{"id":"doc","name":"contract","status":"metadata_ready","awaiting_certification":false}]),
    );
    let result = client
        .documents()
        .search(
            "account",
            SearchDocumentsRequest::new("contract")
                .expand_awaiting_certification()
                .status("metadata_ready")
                .sort("-updated_at")
                .page(2)
                .per_page(50),
        )
        .await
        .unwrap();
    assert_eq!(result.data[0].awaiting_certification, Some(false));
    assert_eq!(
        server.join().unwrap().url.query_pairs().collect::<Vec<_>>(),
        [
            ("expand".into(), "awaiting_certification".into()),
            ("search".into(), "contract".into()),
            ("status".into(), "metadata_ready".into()),
            ("sort".into(), "-updated_at".into()),
            ("page".into(), "2".into()),
            ("per-page".into(), "50".into()),
        ]
    );
}

#[tokio::test]
async fn signer_identity_status_preserves_states_and_redacts_capture_links() {
    for status in [
        None,
        Some("Pending"),
        Some("InReview"),
        Some("Approved"),
        Some("Declined"),
        Some("Expired"),
        Some("Abandoned"),
        Some("FutureState"),
    ] {
        let capture = "https://verify.example.invalid/c/session#t=sentinel-capture-token";
        let (client, server) = mock(
            json!({"can_start":status.is_none(), "status":status, "url":capture, "expires_at":null, "completed_at":null}),
        );
        let result = client
            .with_auth(Auth::AccessCode("sentinel-signer-code".into()))
            .signer_self()
            .identity_verification()
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&result).unwrap()["status"],
            json!(status)
        );
        assert_eq!(result.url.as_deref(), Some(capture));
        assert!(!format!("{result:?}").contains("sentinel-capture-token"));
        if status == Some("FutureState") {
            assert_eq!(
                result.status,
                Some(IdentityVerificationStatus::Other("FutureState".into()))
            );
        }
        let request = server.join().unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.url.path(), "/v1/signers/identity-verification");
        assert_eq!(
            request.url.query_pairs().collect::<Vec<_>>(),
            [("signer-access-code".into(), "sentinel-signer-code".into())]
        );
        assert!(!request.headers.contains_key("authorization"));
        assert!(!request.headers.contains_key("x-api-key"));
    }
}

#[tokio::test]
async fn identity_start_requires_consent_and_only_a_signer_credential() {
    let client = validation_client().with_auth(Auth::ApiKey("sentinel-api-key".into()));
    assert!(matches!(
        client.signer_self().identity_verification().await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        client.signer_self().start_identity_verification(true).await,
        Err(Error::Config(_))
    ));
    let empty = client.with_auth(Auth::AccessCode(" ".into()));
    assert!(matches!(
        empty.signer_self().identity_verification().await,
        Err(Error::Validation(_))
    ));
    let signer = client.with_auth(Auth::AccessCode("sentinel-code".into()));
    assert!(matches!(
        signer
            .signer_self()
            .start_identity_verification(false)
            .await,
        Err(Error::Validation(_))
    ));

    let capture = "https://verify.example.invalid/c/session#t=sentinel-capture-token";
    let (client, server) = mock(json!({"id":"session", "url":capture, "expires_at":null}));
    let session = client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .start_identity_verification(true)
        .await
        .unwrap();
    assert_eq!(session.url, capture);
    assert_eq!(serde_json::to_value(&session).unwrap()["url"], capture);
    assert!(!format!("{session:?}").contains("sentinel-capture-token"));
    let request = server.join().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.url.path(), "/v1/signers/identity-verification");
    assert_eq!(request.body, json!({"consent":true}));
    assert!(!request.headers.contains_key("x-api-key"));
    assert!(!request.headers.contains_key("authorization"));
}

#[tokio::test]
async fn account_identity_review_reads_evidence_and_sends_explicit_decisions() {
    let evidence = json!({
        "id":"verification", "status":"InReview", "provider":"AssinafyVerify",
        "verification_method":"IdDocumentFaceMatchBasic",
        "reason_codes":[{"code":"FUTURE_REASON", "description":"FUTURE_REASON"}],
        "evidence_available":true,
        "expected":{"name":"Maria Silva", "cpf":null},
        "document":{"type":"CNH", "name":"MARIA SILVA", "cpf":null},
        "matches":{"cpf":null, "name":0.52, "birth_date":null},
        "checks":[{"name":"name", "result":"review", "score":0.52, "reasons":["FUTURE_REASON"]}],
        "images":["document_front", "document_back", "document_pdf", "face"],
        "ruleset_version":"rules", "evidence_sha256":null,
        "reviewed_by":null, "reviewed_at":null, "review_note":"sentinel-private", "completed_at":null
    });
    let path = "/v1/documents/document/assignments/assignment/signers/signer/identity-verification";
    let (client, server) = mock(evidence.clone());
    let review = client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .assignments()
        .identity_verification("document", "assignment", "signer")
        .await
        .unwrap();
    assert_eq!(review.status, IdentityVerificationStatus::InReview);
    let debug = format!("{review:?}");
    assert!(!debug.contains("sentinel-private"));
    assert!(!debug.contains("Maria Silva"));
    assert!(!debug.contains("document_front"));
    assert_eq!(serde_json::to_value(review).unwrap(), evidence);
    assert_workspace(&server.join().unwrap(), "GET", path);

    for decision in [
        IdentityReviewDecision::Approved,
        IdentityReviewDecision::Rejected,
    ] {
        let (client, server) = mock(json!({"id":"verification", "status":"Approved"}));
        let body = IdentityReviewBody::new(decision).note("Identity checked");
        assert!(!format!("{body:?}").contains("Identity checked"));
        client
            .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
            .assignments()
            .review_identity_verification("document", "assignment", "signer", &body)
            .await
            .unwrap();
        let request = server.join().unwrap();
        assert_workspace(&request, "POST", &format!("{path}/review"));
        assert_eq!(
            request.body,
            json!({"decision":decision, "note":"Identity checked"})
        );
    }
    assert_eq!(
        serde_json::to_value(IdentityReviewBody::new(IdentityReviewDecision::Rejected)).unwrap(),
        json!({"decision":"Rejected"})
    );
}

#[tokio::test]
async fn identity_images_use_safe_paths_and_workspace_credentials() {
    for name in ["document_front", "document_back", "document_pdf", "face"] {
        let (expected_mime, expected_bytes) = if name == "document_pdf" {
            ("application/pdf", b"%PDF-1.4\n".to_vec())
        } else {
            ("image/png", b"\x89PNG\r\n\x1a\n".to_vec())
        };
        let (client, server) = mock_response(expected_mime, expected_bytes.clone());
        let (bytes, mime) = client
            .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
            .assignments()
            .download_identity_image("document", "assignment", "signer", name)
            .await
            .unwrap();
        assert_eq!(&bytes[..], expected_bytes);
        assert_eq!(mime, expected_mime);
        assert_workspace(
            &server.join().unwrap(),
            "GET",
            &format!(
                "/v1/documents/document/assignments/assignment/signers/signer/identity-verification/images/{name}"
            ),
        );
    }
    let client = validation_client();
    for (d, a, s, name) in [
        ("../escape", "a", "s", "face"),
        ("d", "a?query", "s", "face"),
        ("d", "a", "s/escape", "face"),
        ("d", "a", "s", "../face"),
    ] {
        assert!(matches!(
            client
                .assignments()
                .download_identity_image(d, a, s, name)
                .await,
            Err(Error::Config(_))
        ));
    }
    let client = client.with_auth(Auth::AccessCode("sentinel-code".into()));
    assert!(matches!(
        client
            .assignments()
            .identity_verification("d", "a", "s")
            .await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        client
            .assignments()
            .review_identity_verification(
                "d",
                "a",
                "s",
                &IdentityReviewBody::new(IdentityReviewDecision::Approved)
            )
            .await,
        Err(Error::Config(_))
    ));
}

#[tokio::test]
async fn verification_methods_work_on_assignment_and_template_create_and_estimate() {
    // The expected strings are literals, so a serializer regression cannot hide
    // by changing both sides of the comparison.
    for (verification, notification, verification_wire, notification_wire) in [
        (
            VerificationMethod::Email,
            NotificationMethod::Email,
            "Email",
            "Email",
        ),
        (
            VerificationMethod::Whatsapp,
            NotificationMethod::Whatsapp,
            "Whatsapp",
            "Whatsapp",
        ),
        (
            VerificationMethod::DigitalCertificate,
            NotificationMethod::Email,
            "DigitalCertificate",
            "Email",
        ),
        (
            VerificationMethod::DigitalCertificate,
            NotificationMethod::Whatsapp,
            "DigitalCertificate",
            "Whatsapp",
        ),
        (
            VerificationMethod::id_document_face_match_basic(),
            NotificationMethod::Email,
            "IdDocumentFaceMatchBasic",
            "Email",
        ),
        (
            VerificationMethod::id_document_face_match_basic(),
            NotificationMethod::Whatsapp,
            "IdDocumentFaceMatchBasic",
            "Whatsapp",
        ),
    ] {
        let body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Virtual,
            [CreateAssignmentSigner::new("signer")
                .step(1)
                .verification_method(verification.clone())
                .notification_methods(vec![notification.clone()])],
        );
        for estimate in [false, true] {
            let response = if estimate {
                json!({"total_credits":1.5, "has_sufficient_resources":true})
            } else {
                json!({"id":"assignment"})
            };
            let (client, server) = mock(response);
            let client = client.with_auth(Auth::Bearer("sentinel-workspace-token".into()));
            if estimate {
                client
                    .assignments()
                    .estimate_cost("document", &body)
                    .await
                    .unwrap();
            } else {
                client
                    .assignments()
                    .create("document", &body)
                    .await
                    .unwrap();
            }
            let request = server.join().unwrap();
            let suffix = if estimate { "/estimate-cost" } else { "" };
            assert_workspace(
                &request,
                "POST",
                &format!("/v1/documents/document/assignments{suffix}"),
            );
            let mut signer = json!({"verification_method":verification_wire, "notification_methods":[notification_wire]});
            signer["step"] = json!(1);
            if !estimate {
                signer["id"] = json!("signer");
            }
            assert_eq!(
                request.body,
                json!({"method":"virtual", "signers":[signer]})
            );
        }
        let body =
            CreateDocumentFromTemplateBody::default().signers([TemplateDocumentSigner::existing(
                "role", "signer",
            )
            .step(1)
            .verification_method(verification.clone())
            .notification_methods(vec![notification.clone()])]);
        for estimate in [false, true] {
            let response = if estimate {
                json!({"total_credits":1.5, "has_sufficient_resources":true})
            } else {
                json!({"id":"document", "name":"Example", "status":"pending_signature"})
            };
            let (client, server) = mock(response);
            let client = client.with_auth(Auth::Bearer("sentinel-workspace-token".into()));
            if estimate {
                client
                    .templates("account")
                    .estimate_cost("template", &body)
                    .await
                    .unwrap();
            } else {
                client
                    .templates("account")
                    .create_document("template", &body)
                    .await
                    .unwrap();
            }
            let request = server.join().unwrap();
            let suffix = if estimate { "/estimate-cost" } else { "" };
            assert_workspace(
                &request,
                "POST",
                &format!("/v1/accounts/account/templates/template/documents{suffix}"),
            );
            let mut signer = json!({"role_id":"role", "verification_method":verification_wire, "notification_methods":[notification_wire]});
            if !estimate {
                signer["id"] = json!("signer");
                signer["step"] = json!(1);
            }
            assert_eq!(request.body, json!({"signers":[signer]}));
        }
    }
}

#[tokio::test]
async fn webhook_creation_preserves_the_one_time_secret_for_oauth_apps() {
    let (client, server) =
        mock(json!({"id":"endpoint", "signing_enabled":true, "secret":"whsec_sentinel-secret"}));
    let body = WebhookEndpointBody::new(
        "https://hooks.example.invalid/assinafy",
        "user@example.invalid",
    )
    .events(["document_ready"])
    .signing_enabled(true);
    let endpoint = client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .webhooks("account")
        .create_endpoint(&body)
        .await
        .unwrap();
    assert_eq!(endpoint.secret.as_deref(), Some("whsec_sentinel-secret"));
    assert_eq!(
        serde_json::to_value(&endpoint).unwrap()["secret"],
        "whsec_sentinel-secret"
    );
    assert!(!format!("{endpoint:?}").contains("sentinel-secret"));
    let request = server.join().unwrap();
    assert_workspace(&request, "POST", "/v1/accounts/account/webhooks/endpoints");
    assert_eq!(request.body, serde_json::to_value(body).unwrap());
}

#[tokio::test]
async fn webhook_url_lookup_and_delete_encode_the_exact_registered_url() {
    let registered = "https://hooks.example.invalid/assinafy?a=1&b=two+words#fragment";
    for delete in [false, true] {
        let (client, server) = mock(json!([]));
        let client = client.with_auth(Auth::ApiKey("sentinel-api-key".into()));
        if delete {
            client
                .webhooks("account")
                .delete_endpoint_by_url(registered)
                .await
                .unwrap();
        } else {
            assert!(
                client
                    .webhooks("account")
                    .list_endpoints_by_url(registered)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
        let request = server.join().unwrap();
        assert_eq!(request.method, if delete { "DELETE" } else { "GET" });
        assert_eq!(
            request.url.path(),
            "/v1/accounts/account/webhooks/endpoints"
        );
        assert_eq!(
            request.url.query_pairs().collect::<Vec<_>>(),
            [("url".into(), registered.into())]
        );
        assert_eq!(
            request.headers.get("x-api-key").map(String::as_str),
            Some("sentinel-api-key")
        );
        assert_eq!(request.body, Value::Null);
    }
    assert!(matches!(
        validation_client()
            .webhooks("account")
            .delete_endpoint_by_url(" ")
            .await,
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        validation_client()
            .webhooks("account")
            .list_endpoints_by_url(" ")
            .await,
        Err(Error::Validation(_))
    ));
}

#[tokio::test]
async fn contract_tracking_routes_match_the_published_wire_contract() {
    let contract = json!({
        "resource": "document_contract",
        "document_id": "document",
        "status": "active",
        "auto_renew": true,
        "term": 1,
        "external_references": [],
        "updated_at": "2026-10-23T12:00:00Z"
    });

    let (client, server) = mock(json!([contract.clone()]));
    let page = client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .list()
        .statuses([ContractStatus::Active, ContractStatus::Expired])
        .counterparty("Example Counterparty")
        .search("Services")
        .end_date_from("2027-01-01")
        .end_date_to("2027-12-31")
        .ending_within_days(30)
        .external_system("hubspot")
        .external_id("98765")
        .sort("end_date")
        .expand_document()
        .page(2)
        .per_page(50)
        .send()
        .await
        .unwrap();
    assert_eq!(page.data.len(), 1);
    let request = server.join().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.url.path(), "/v1/accounts/account/contracts");
    assert_eq!(
        request.url.query_pairs().collect::<Vec<_>>(),
        [
            ("status".into(), "active,expired".into()),
            ("counterparty".into(), "Example Counterparty".into()),
            ("search".into(), "Services".into()),
            ("end_date_from".into(), "2027-01-01".into()),
            ("end_date_to".into(), "2027-12-31".into()),
            ("ending_within_days".into(), "30".into()),
            ("external_system".into(), "hubspot".into()),
            ("external_id".into(), "98765".into()),
            ("sort".into(), "end_date".into()),
            ("expand".into(), "document".into()),
            ("page".into(), "2".into()),
            ("per-page".into(), "50".into()),
        ]
    );
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer sentinel-workspace-token")
    );

    let amendment = json!({
        "resource": "document_contract_amendment",
        "document_id": "amendment",
        "document_name": "Amendment 1.pdf",
        "parent_document_id": "document",
        "relation_type": "amendment",
        "status": "pending",
        "document_status": "pending_signature"
    });
    let (client, server) = mock(amendment);
    let details = client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .get("amendment")
        .await
        .unwrap();
    assert!(matches!(details, DocumentContractDetails::Amendment(_)));
    assert_workspace(
        &server.join().unwrap(),
        "GET",
        "/v1/accounts/account/documents/amendment/contract",
    );

    let update = UpdateContractBody::new()
        .counterparty_name("Example Counterparty")
        .clear_value()
        .updated_at("2026-10-23T12:00:00Z");
    let (client, server) = mock(contract.clone());
    client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .update("document", &update)
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_workspace(
        &request,
        "PUT",
        "/v1/accounts/account/documents/document/contract",
    );
    assert_eq!(
        request.body,
        json!({
            "counterparty_name": "Example Counterparty",
            "value": null,
            "updated_at": "2026-10-23T12:00:00Z"
        })
    );

    let (client, server) = mock(contract.clone());
    client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .related("amendment")
        .await
        .unwrap();
    assert_workspace(
        &server.join().unwrap(),
        "GET",
        "/v1/accounts/account/documents/amendment/contract/related",
    );

    let renew = RenewContractBody::from_term(1)
        .value(126000.0)
        .updated_at("2026-10-23T12:00:00Z");
    let (client, server) = mock(contract.clone());
    client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .renew("document", &renew)
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_workspace(
        &request,
        "POST",
        "/v1/accounts/account/documents/document/contract/renew",
    );
    assert_eq!(
        request.body,
        json!({
            "term": 1,
            "value": 126000.0,
            "updated_at": "2026-10-23T12:00:00Z"
        })
    );

    let terminate = TerminateContractBody::new()
        .reason("Supplier replaced")
        .updated_at("2026-10-23T12:00:00Z");
    let (client, server) = mock(contract);
    client
        .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
        .contracts("account")
        .terminate("document", &terminate)
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_workspace(
        &request,
        "POST",
        "/v1/accounts/account/documents/document/contract/terminate",
    );
    assert_eq!(
        request.body,
        json!({
            "reason": "Supplier replaced",
            "updated_at": "2026-10-23T12:00:00Z"
        })
    );

    let client = validation_client();
    assert!(matches!(
        client
            .contracts("account")
            .renew("document", &RenewContractBody::from_term(0))
            .await,
        Err(Error::Validation(_))
    ));
}

#[tokio::test]
async fn empty_contract_update_is_refused_locally_but_one_field_or_clear_sends() {
    // The unreachable base URL turns any attempted request into a transport error.
    assert!(matches!(
        validation_client()
            .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
            .contracts("account")
            .update("document", &UpdateContractBody::new())
            .await,
        Err(Error::Validation(_))
    ));

    let contract = json!({
        "resource": "document_contract",
        "document_id": "document",
        "status": "active",
        "auto_renew": true,
        "term": 1,
        "external_references": [],
        "updated_at": "2026-10-23T12:00:00Z"
    });
    for (update, expected) in [
        (
            UpdateContractBody::new().auto_renew(true),
            json!({"auto_renew": true}),
        ),
        (
            UpdateContractBody::new().clear_metadata(),
            json!({"metadata": null}),
        ),
    ] {
        let (client, server) = mock(contract.clone());
        client
            .with_auth(Auth::Bearer("sentinel-workspace-token".into()))
            .contracts("account")
            .update("document", &update)
            .await
            .unwrap();
        assert_eq!(server.join().unwrap().body, expected);
    }
}

#[tokio::test]
async fn template_capacity_is_keyed_by_role_and_channel_rules_apply_to_estimates_and_creation() {
    use assinafy::{models::SignerCapacity, resources::TemplateDocumentOptions};
    let options = TemplateDocumentOptions::default()
        .require_signature_image(false)
        .sign_as("role", SignerCapacity::Party)
        .embedded_role("role");
    let body = CreateDocumentFromTemplateBody::default()
        .signers([TemplateDocumentSigner::existing("role", "contact")]);
    for estimate in [false, true] {
        let (client, server) = mock(if estimate {
            json!({"total_credits":0,"has_sufficient_resources":true})
        } else {
            json!({"id":"doc","name":"Agreement","status":"uploaded"})
        });
        let api = client.templates("account");
        if estimate {
            api.estimate_cost_with_options("template", &body, &options)
                .await
                .unwrap();
        } else {
            api.create_document_with_options("template", &body, &options)
                .await
                .unwrap();
        }
        let payload = server.join().unwrap().body;
        let mut expected = json!({"role_id":"role","sign_as":"Party"});
        if !estimate {
            expected["id"] = json!("contact");
            expected["embedded"] = json!(true);
        }
        assert_eq!(
            payload,
            json!({"signers":[expected],"require_signature_image":false})
        );
    }
    let invalid = body.signers([TemplateDocumentSigner::existing("role", "contact")
        .verification_method(VerificationMethod::Email)
        .notification_methods(vec![NotificationMethod::Whatsapp])]);
    let client = validation_client();
    let api = client.templates("account");
    assert!(matches!(
        api.estimate_cost("template", &invalid).await,
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        api.create_document("template", &invalid).await,
        Err(Error::Validation(_))
    ));
}
