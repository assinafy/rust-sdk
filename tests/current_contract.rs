mod common;

use common::{mock, validation_client};

use assinafy::models::{AssignmentMethod, Document, DocumentVerification, SigningUrl};
use assinafy::resources::{
    AssignmentCreateOptions, CreateAssignmentBody, CreateDocumentFromTemplateBody,
    ListDocumentsRequest, SearchDocumentsRequest, TemplateDocumentOptions, TemplateDocumentSigner,
};
use assinafy::{Auth, Error};
use serde_json::json;

#[tokio::test]
async fn user_profile_preserves_memberships_and_accepts_direct_profiles() {
    let user = json!({"id":"u","name":"Maria Silva","email":"user@example.invalid"});
    let wrapped = json!({"user":user,"accounts":[{"id":"a","name":"Example Workspace","roles":["owner"],"require_mfa":false}]});
    let (client, server) = mock(wrapped.clone());
    let result = client.users().me_with_accounts().await.unwrap();
    let req = server.join().unwrap();
    assert_eq!(req.method, "GET");
    assert_eq!(req.url.path(), "/v1/users/self");
    assert_eq!(result.user.id, "u");
    assert_eq!(result.accounts[0].roles, ["owner"]);
    assert_eq!(result.accounts[0].require_mfa, Some(false));

    for data in [user, wrapped] {
        let (client, server) = mock(data);
        assert_eq!(client.users().me().await.unwrap().id, "u");
        server.join().unwrap();
    }
}

#[tokio::test]
async fn logo_upload_returns_metadata_and_preserves_empty_success_support() {
    use assinafy::resources::UploadLogoRequest;
    let logo = || UploadLogoRequest::from_bytes("example.png", b"image".as_slice());
    let (client, server) =
        mock(json!({"mime_type":"image/png","version":1797361154,"updated_at":null}));
    let result = client
        .account("a")
        .upload_logo_with_result(logo())
        .await
        .unwrap();
    assert_eq!(result.mime_type.as_deref(), Some("image/png"));
    assert_eq!(result.version, 1797361154);
    assert!(result.updated_at.is_none());
    assert!(
        serde_json::from_value::<assinafy::models::LogoMetadata>(
            json!({"version":1,"mime_type":null})
        )
        .is_err()
    );
    let req = server.join().unwrap();
    assert_eq!(req.method, "POST");
    assert_eq!(req.url.path(), "/v1/accounts/a/logo");
    assert!(req.headers["content-type"].starts_with("multipart/form-data"));
    assert!(
        req.body
            .as_str()
            .unwrap()
            .contains("name=\"file\"; filename=\"example.png\"")
    );

    let (client, server) = common::mock_response("application/json", Vec::new());
    client.account("a").upload_logo(logo()).await.unwrap();
    server.join().unwrap();
}

#[test]
fn closed_signer_and_embedded_url_responses_decode() {
    let document: Document = serde_json::from_value(json!({
        "id":"document", "name":"Contract.pdf", "status":"certificated",
        "current_signer":{"id":"signer","verification_method":"Email","notification_methods":null,"completed":true},
        "is_signer_access_closed":true,
        "certified_copy":{"available":true,"notification_method":"Email","resends_left":null},
        "envelope_id":"envelope", "envelope":{"id":"envelope","name":"Contract"}
    })).unwrap();
    assert!(document.current_signer.unwrap().full_name.is_empty());
    assert_eq!(document.is_signer_access_closed, Some(true));
    assert!(document.certified_copy.unwrap().available);
    assert_eq!(document.envelope.unwrap().id, "envelope");
    let url: SigningUrl =
        serde_json::from_value(json!({"signer_id":"signer","url":null,"embedded":true})).unwrap();
    assert!(url.url.is_empty());
    assert!(url.embedded);
    let verification: DocumentVerification =
        serde_json::from_value(json!({"is_valid":true,"certificated_at":"2026-11-01T00:00:00Z"}))
            .unwrap();
    assert_eq!(
        verification.certificated_at.as_deref(),
        Some("2026-11-01T00:00:00Z")
    );
}

#[tokio::test]
async fn document_filters_and_expansions_reach_the_wire() {
    let (client, server) = mock(json!([]));
    client
        .documents()
        .list(
            "account",
            ListDocumentsRequest::default().envelope_id("env & 1"),
        )
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().url.query_pairs().collect::<Vec<_>>(),
        [("envelope_id".into(), "env & 1".into())]
    );
    let (client, server) = mock(json!([]));
    client
        .documents()
        .search(
            "account",
            SearchDocumentsRequest::new("contract").envelope_id("envelope"),
        )
        .await
        .unwrap();
    assert!(
        server
            .join()
            .unwrap()
            .url
            .query_pairs()
            .any(|(key, value)| key == "envelope_id" && value == "envelope")
    );
    let (client, server) =
        mock(json!({"id":"document","name":"Contract.pdf","status":"metadata_ready"}));
    client
        .documents()
        .get_with_expand("document", "envelope_id,envelope")
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().url.query_pairs().collect::<Vec<_>>(),
        [("expand".into(), "envelope_id,envelope".into())]
    );
    let (client, server) = mock(json!({"document_id":"root","status":"active"}));
    client
        .contracts("account")
        .related_with_document("amendment")
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().url.query_pairs().collect::<Vec<_>>(),
        [("expand".into(), "document".into())]
    );
}

#[tokio::test]
async fn assignment_options_preserve_default_body_and_add_spending_and_embed_controls() {
    let body = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer"]);
    let original = serde_json::to_value(&body).unwrap();
    let (client, server) = mock(
        json!({"id":"assignment","signing_urls":[{"signer_id":"signer","url":null,"embedded":true}]}),
    );
    let result = client
        .assignments()
        .create_with_options(
            "document",
            &body,
            &AssignmentCreateOptions::default()
                .max_total_credits(1.5)
                .embedded_signer("signer"),
        )
        .await
        .unwrap();
    assert!(result.signing_urls[0].embedded);
    let request = server.join().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.url.path(), "/v1/documents/document/assignments");
    assert_eq!(request.body["signers"][0]["embedded"], true);
    assert_eq!(request.body["max_total_credits"], 1.5);
    assert_eq!(serde_json::to_value(&body).unwrap(), original);
}

#[tokio::test]
async fn template_inline_signers_idempotency_and_ceiling_reach_the_wire() {
    let body =
        CreateDocumentFromTemplateBody::default().signers([TemplateDocumentSigner::from_email(
            "role",
            "user@example.invalid",
            "Maria Silva",
        )
        .whatsapp("+5500000000000")]);
    let (client, server) = mock(json!({"id":"document","name":"Contract.pdf","status":"uploaded"}));
    client
        .templates("account")
        .create_document_with_options(
            "template",
            &body,
            &TemplateDocumentOptions::default()
                .max_total_credits(2.0)
                .idempotency_key("retry-key")
                .embedded_role("role"),
        )
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(
        request.headers.get("idempotency-key").map(String::as_str),
        Some("retry-key")
    );
    assert_eq!(request.body["signers"][0]["name"], "Maria Silva");
    assert!(request.body["signers"][0].get("full_name").is_none());
    assert_eq!(request.body["signers"][0]["embedded"], true);
    assert_eq!(request.body["max_total_credits"], 2.0);
}

#[tokio::test]
async fn creation_controls_reject_invalid_ceilings_and_unknown_signers_before_sending() {
    let client = validation_client().with_auth(Auth::ApiKey("example-redacted-key".into()));
    let assignment = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer"]);
    let template = CreateDocumentFromTemplateBody::default()
        .signers([TemplateDocumentSigner::existing("role", "signer")]);
    for ceiling in [f64::NAN, f64::INFINITY, -0.1] {
        assert!(matches!(
            client
                .assignments()
                .create_with_options(
                    "document",
                    &assignment,
                    &AssignmentCreateOptions::default().max_total_credits(ceiling)
                )
                .await,
            Err(Error::Validation(_))
        ));
        assert!(matches!(
            client
                .templates("account")
                .create_document_with_options(
                    "template",
                    &template,
                    &TemplateDocumentOptions::default().max_total_credits(ceiling)
                )
                .await,
            Err(Error::Validation(_))
        ));
    }
    assert!(matches!(
        client
            .assignments()
            .create_with_options(
                "document",
                &assignment,
                &AssignmentCreateOptions::default().embedded_signer("missing")
            )
            .await,
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        client
            .templates("account")
            .create_document_with_options(
                "template",
                &template,
                &TemplateDocumentOptions::default().embedded_role("missing")
            )
            .await,
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        client
            .assignments()
            .reject("document", "assignment", "x".repeat(2001))
            .await,
        Err(Error::Validation(_))
    ));
}

#[tokio::test]
async fn default_creation_options_preserve_existing_requests() {
    let assignment = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer"]);
    let template = CreateDocumentFromTemplateBody::default()
        .signers([TemplateDocumentSigner::existing("role", "signer")]);
    for with_options in [false, true] {
        let (client, server) = mock(json!({"id":"assignment"}));
        let api = client.assignments();
        if with_options {
            api.create_with_options("document", &assignment, &AssignmentCreateOptions::default())
                .await
                .unwrap();
        } else {
            api.create("document", &assignment).await.unwrap();
        }
        let request = server.join().unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.url.path(), "/v1/documents/document/assignments");
        assert!(request.url.query().is_none());
        assert_eq!(request.body, serde_json::to_value(&assignment).unwrap());
        assert!(!request.headers.contains_key("idempotency-key"));

        let (client, server) =
            mock(json!({"id":"document","name":"Contract.pdf","status":"uploaded"}));
        let api = client.templates("account");
        if with_options {
            api.create_document_with_options(
                "template",
                &template,
                &TemplateDocumentOptions::default(),
            )
            .await
            .unwrap();
        } else {
            api.create_document("template", &template).await.unwrap();
        }
        let request = server.join().unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.url.path(),
            "/v1/accounts/account/templates/template/documents"
        );
        assert!(request.url.query().is_none());
        assert_eq!(request.body, serde_json::to_value(&template).unwrap());
        assert!(!request.headers.contains_key("idempotency-key"));
    }
}

#[tokio::test]
async fn signer_confirmation_accepts_the_empty_list_response_and_sends_only_signer_auth() {
    let (client, server) = mock(json!([]));
    client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .confirm_data_only(
            "document",
            &assinafy::resources::ConfirmSignerDataBody::new()
                .email("user@example.invalid")
                .accepted_terms(true),
        )
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(
        request.url.path(),
        "/v1/documents/document/signers/confirm-data"
    );
    assert_eq!(
        request.url.query_pairs().collect::<Vec<_>>(),
        [("signer-access-code".into(), "sentinel-code".into())]
    );
    assert!(!request.headers.contains_key("authorization"));
    assert!(!request.headers.contains_key("x-api-key"));
    assert_eq!(
        request.body,
        json!({"email":"user@example.invalid","has_accepted_terms":true})
    );
}

#[tokio::test]
async fn signer_can_stop_automatic_reminders_with_only_the_access_code() {
    let (client, server) = mock(json!([]));
    client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .stop_reminders()
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.url.path(), "/v1/signers/stop-reminders");
    assert_eq!(
        request.url.query_pairs().collect::<Vec<_>>(),
        [("signer-access-code".into(), "sentinel-code".into())]
    );
    assert!(!request.headers.contains_key("authorization"));
    assert!(!request.headers.contains_key("x-api-key"));
    assert_eq!(request.body, serde_json::Value::Null);
}

#[tokio::test]
async fn signer_accept_terms_exposes_the_updated_state() {
    let (client, server) = mock(json!({
        "full_name":"Maria Silva",
        "email":"user@example.invalid",
        "has_accepted_terms":true
    }));
    let accepted = client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .accept_terms_with_result()
        .await
        .unwrap();
    assert_eq!(accepted.full_name, "Maria Silva");
    assert_eq!(accepted.email.as_deref(), Some("user@example.invalid"));
    assert!(accepted.has_accepted_terms);
    let request = server.join().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.url.path(), "/v1/signers/accept-terms");
    assert_eq!(
        request.url.query_pairs().collect::<Vec<_>>(),
        [("signer-access-code".into(), "sentinel-code".into())]
    );
    assert_eq!(request.body, serde_json::Value::Null);
}

#[tokio::test]
async fn signer_accept_terms_keeps_the_compatibility_empty_response() {
    let (client, server) = mock(json!([]));
    client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .accept_terms()
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.url.path(), "/v1/signers/accept-terms");
}

#[tokio::test]
async fn confirmation_compatibility_method_reads_profile_after_confirming_once() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for (method, path, data) in [
            (
                "PUT",
                "/v1/documents/document/signers/confirm-data",
                json!([]),
            ),
            (
                "GET",
                "/v1/signers/self",
                json!({"id":"signer","full_name":"Maria Silva","email":"user@example.invalid","has_accepted_terms":true}),
            ),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            assert!(first.starts_with(&format!(
                "{method} {path}?signer-access-code=sentinel-code "
            )));
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.to_ascii_lowercase().starts_with("x-api-key:"));
                assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let response = json!({"status":200,"message":"","data":data}).to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
        }
    });
    let client = assinafy::Client::builder()
        .base_url(assinafy::BaseUrl::custom(format!("http://{address}/v1")).unwrap())
        .auth(Auth::AccessCode("sentinel-code".into()))
        .build()
        .unwrap();
    let signer = client
        .signer_self()
        .confirm_data(
            "document",
            &assinafy::resources::ConfirmSignerDataBody::new()
                .email("user@example.invalid")
                .accepted_terms(true),
        )
        .await
        .unwrap();
    assert_eq!(signer.id, "signer");
    assert!(signer.has_accepted_terms);
    server.join().unwrap();
}

#[tokio::test]
async fn document_cancel_puts_without_body_and_returns_the_kept_document() {
    let (client, server) = mock(json!({
        "id":"document", "name":"Contract.pdf", "status":"rejected_by_user", "is_closed":true
    }));
    let document = client
        .with_auth(Auth::ApiKey("sentinel-key".into()))
        .documents()
        .cancel("document")
        .await
        .unwrap();
    assert_eq!(document.status.as_str(), "rejected_by_user");
    let request = server.join().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.url.path(), "/v1/documents/document/cancel");
    assert_eq!(request.body, serde_json::Value::Null);
    assert_eq!(request.headers["x-api-key"], "sentinel-key");

    let error = validation_client()
        .documents()
        .cancel("../accounts")
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Config(_)));
}

#[tokio::test]
async fn document_delete_if_unassigned_sends_the_atomic_guard() {
    let (client, server) = mock(json!([]));
    client
        .with_auth(Auth::ApiKey("sentinel-key".into()))
        .documents()
        .delete_if_unassigned("document")
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.method, "DELETE");
    assert_eq!(request.url.path(), "/v1/documents/document");
    assert_eq!(
        request.url.query_pairs().collect::<Vec<_>>(),
        [("unassigned_only".into(), "true".into())]
    );
    assert_eq!(request.body, serde_json::Value::Null);
    assert_eq!(request.headers["x-api-key"], "sentinel-key");
}

#[tokio::test]
async fn certificated_renders_send_the_artifact_query_with_a_workspace_credential() {
    let (client, server) = common::mock_response("image/jpeg", b"thumb".to_vec());
    let (bytes, content_type) = client
        .with_auth(Auth::ApiKey("sentinel-key".into()))
        .documents()
        .download_certificated_thumbnail("document")
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"thumb");
    assert_eq!(content_type, "image/jpeg");
    let request = server.join().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.url.path(), "/v1/documents/document/thumbnail");
    assert_eq!(request.url.query(), Some("artifact=certificated"));
    assert_eq!(request.headers["x-api-key"], "sentinel-key");

    let (client, server) = common::mock_response("image/jpeg", b"page".to_vec());
    client
        .with_auth(Auth::ApiKey("sentinel-key".into()))
        .documents()
        .download_certificated_page("document", "page")
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(
        request.url.path(),
        "/v1/documents/document/pages/page/download"
    );
    assert_eq!(request.url.query(), Some("artifact=certificated"));

    let signer = validation_client().with_auth(Auth::AccessCode("sentinel-code".into()));
    let thumbnail = signer
        .documents()
        .download_certificated_thumbnail("document")
        .await;
    assert!(matches!(thumbnail, Err(Error::Config(_))));
    let page = signer
        .documents()
        .download_certificated_page("document", "page")
        .await;
    assert!(matches!(page, Err(Error::Config(_))));
}

#[tokio::test]
async fn signer_channels_and_embedded_methods_are_checked_before_sending() {
    use assinafy::models::{NotificationMethod, VerificationMethod};
    use assinafy::resources::CreateAssignmentSigner;
    let client = validation_client();
    for channels in [
        vec![NotificationMethod::Whatsapp],
        vec![NotificationMethod::Email, NotificationMethod::Whatsapp],
    ] {
        let body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Virtual,
            [CreateAssignmentSigner::new("signer")
                .verification_method(VerificationMethod::Email)
                .notification_methods(channels)],
        );
        assert!(matches!(
            client.assignments().create("doc", &body).await,
            Err(Error::Validation(_))
        ));
        assert!(matches!(
            client.assignments().estimate_cost("doc", &body).await,
            Err(Error::Validation(_))
        ));
    }
    for method in [
        VerificationMethod::DigitalCertificate,
        VerificationMethod::id_document_face_match_basic(),
    ] {
        let body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Virtual,
            [CreateAssignmentSigner::new("signer").verification_method(method.clone())],
        );
        assert!(matches!(
            client
                .assignments()
                .create_with_options(
                    "doc",
                    &body,
                    &AssignmentCreateOptions::default().embedded_signer("signer")
                )
                .await,
            Err(Error::Validation(_))
        ));
        let template =
            CreateDocumentFromTemplateBody::default()
                .signers([
                    TemplateDocumentSigner::existing("role", "signer").verification_method(method)
                ]);
        assert!(matches!(
            client
                .templates("acc")
                .create_document_with_options(
                    "template",
                    &template,
                    &TemplateDocumentOptions::default().embedded_role("role")
                )
                .await,
            Err(Error::Validation(_))
        ));
    }
    let body = CreateAssignmentBody::from_signers(
        AssignmentMethod::Virtual,
        [CreateAssignmentSigner::new("signer")
            .verification_method(VerificationMethod::Email)
            .notification_methods(vec![])],
    );
    let (client, server) = mock(json!({"id":"assignment"}));
    client.assignments().create("doc", &body).await.unwrap();
    assert_eq!(
        server.join().unwrap().body["signers"][0]["notification_methods"],
        json!([])
    );
}

#[tokio::test]
async fn approvers_need_distinct_contacts_and_otp_verification() {
    use assinafy::models::VerificationMethod::{DigitalCertificate, Email, Whatsapp};
    let client = validation_client();
    let body = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer"]);
    for opts in [
        AssignmentCreateOptions::default().approver(" ", Email),
        AssignmentCreateOptions::default().approver("reviewer", DigitalCertificate),
        AssignmentCreateOptions::default()
            .approver("reviewer", Email)
            .approver("Reviewer ", Whatsapp),
    ] {
        assert!(matches!(
            client
                .assignments()
                .estimate_cost_with_options("doc", &body, &opts)
                .await,
            Err(Error::Validation(_))
        ));
    }
}
