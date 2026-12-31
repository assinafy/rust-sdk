mod common;

use assinafy::models::{
    ArtifactName, DocumentContractDetails, NotificationMethod, PublicDocument, SignDocumentItem,
    SignerReplacementPreview, SignerType,
};
use assinafy::resources::{
    AccountColors, AssignmentCreateOptions, ChoiceFieldOptions, CreateAccountBody,
    CreateAssignmentBody, CreateDocumentFromTemplateBody, CreateEnvelopeBody, CreateFieldBody,
    CreateSignerBody, CreateTagBody, DocumentStatsQuery, EnvelopeDocumentBody,
    EnvelopeSignerConfig, ListDocumentsRequest, SearchDocumentsRequest, SignMultipleDocumentsBody,
    TeamBody, TemplateDocumentOptions, TemplateDocumentSigner, UpdateAccountBody,
    UpdateEnvelopeBody, UpdateFieldBody, UpdateTagBody, UploadDocumentRequest, ValidateFieldEntry,
    VerifyCodeBody,
};
use assinafy::{Auth, Client, Error};
use common::{Request, mock, mock_http, mock_response, validation_client};
use serde_json::{Value, json};

fn api_key(client: &Client) -> Client {
    client.with_auth(Auth::ApiKey("sentinel-key".into()))
}

fn signer(client: &Client) -> Client {
    client.with_auth(Auth::AccessCode("sentinel-code".into()))
}

fn query(request: &Request, name: &str) -> Vec<String> {
    request
        .url
        .query_pairs()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .collect()
}

/// Workspace route: the API key travels in its header and no signer code is sent.
fn check(request: &Request, method: &str, path: &str) {
    assert_eq!(request.method, method);
    assert_eq!(request.url.path(), path);
    assert_eq!(request.headers["x-api-key"], "sentinel-key");
    assert!(query(request, "signer-access-code").is_empty());
}

/// Signer route: only the access code is sent, as a query parameter.
fn check_signer(request: &Request, method: &str, path: &str) {
    assert_eq!(request.method, method);
    assert_eq!(request.url.path(), path);
    assert_eq!(query(request, "signer-access-code"), ["sentinel-code"]);
    assert!(!request.headers.contains_key("x-api-key"));
    assert!(!request.headers.contains_key("authorization"));
}

fn document() -> Value {
    json!({"id":"document","name":"Contract.pdf","status":"pending_signature","is_closed":false})
}

#[tokio::test]
async fn tag_deletion_sends_force_only_when_requested() {
    let (client, server) = mock(json!({"deleted":true}));
    assert!(
        api_key(&client)
            .tags("acc")
            .delete_with_force("tag", true)
            .await
            .unwrap()
    );
    let request = server.join().unwrap();
    check(&request, "DELETE", "/v1/accounts/acc/tags/tag");
    assert_eq!(query(&request, "force"), ["true"]);
    assert_eq!(request.body, Value::Null);

    let (client, server) = mock(json!({"deleted":true}));
    assert!(api_key(&client).tags("acc").delete("tag").await.unwrap());
    let request = server.join().unwrap();
    check(&request, "DELETE", "/v1/accounts/acc/tags/tag");
    assert_eq!(request.url.query(), None);
}

#[tokio::test]
async fn document_tags_append_with_post_replace_with_put_and_detach() {
    let tag = json!([{"id":"a","name":"Contracts"}]);
    let path = "/v1/accounts/acc/documents/document/tags";

    let (client, server) = mock(tag.clone());
    let tags = api_key(&client)
        .tags("acc")
        .add_to_document("document", ["a", "b"])
        .await
        .unwrap();
    assert_eq!(tags[0].id, "a");
    let request = server.join().unwrap();
    check(&request, "POST", path);
    assert_eq!(request.body, json!({"tags":["a","b"]}));

    let (client, server) = mock(tag);
    api_key(&client)
        .tags("acc")
        .set_on_document("document", ["a"])
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "PUT", path);
    assert_eq!(request.body, json!({"tags":["a"]}));

    let (client, server) = mock(json!({"detached":true}));
    assert!(
        api_key(&client)
            .tags("acc")
            .remove_from_document("document", "a")
            .await
            .unwrap()
    );
    let request = server.join().unwrap();
    check(&request, "DELETE", &format!("{path}/a"));
    assert_eq!(request.body, Value::Null);
}

#[tokio::test]
async fn tag_list_sends_search() {
    let (client, server) = mock(json!([{"id":"a","name":"Contracts"}]));
    let page = api_key(&client)
        .tags("acc")
        .list()
        .search("contract")
        .send()
        .await
        .unwrap();
    assert_eq!(page.data[0].name, "Contracts");
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/accounts/acc/tags");
    assert_eq!(request.url.query(), Some("search=contract"));
}

#[tokio::test]
async fn field_validation_sends_a_bare_array_and_clear_regex_sends_null() {
    let (client, server) = mock(json!([{"field_id":"cpf","type":"cpf","success":true}]));
    let results = api_key(&client)
        .fields("acc")
        .validate_multiple([
            ValidateFieldEntry::new("cpf", "000.000.000-00"),
            ValidateFieldEntry::new("age", 30),
        ])
        .await
        .unwrap();
    assert!(results[0].success);
    let request = server.join().unwrap();
    check(
        &request,
        "POST",
        "/v1/accounts/acc/fields/validate-multiple",
    );
    assert_eq!(
        request.body,
        json!([{"field_id":"cpf","value":"000.000.000-00"},{"field_id":"age","value":30}])
    );

    assert_eq!(
        serde_json::to_value(UpdateFieldBody::new().clear_regex()).unwrap(),
        json!({"regex":null})
    );
    assert_eq!(
        serde_json::to_value(UpdateFieldBody::new().name("Full name")).unwrap(),
        json!({"name":"Full name"})
    );
}

#[tokio::test]
async fn thumbnail_artifact_uses_the_thumbnail_route_and_tags_share_one_query_value() {
    let (client, server) = mock_response("image/png", b"png-bytes".to_vec());
    let (bytes, content_type) = api_key(&client)
        .documents()
        .download_artifact("document", ArtifactName::Thumbnail)
        .await
        .unwrap();
    assert_eq!(
        (&bytes[..], content_type.as_str()),
        (&b"png-bytes"[..], "image/png")
    );
    check(
        &server.join().unwrap(),
        "GET",
        "/v1/documents/document/thumbnail",
    );

    let (client, server) = mock(json!([]));
    api_key(&client)
        .documents()
        .list("acc", ListDocumentsRequest::default().tags(["a", "b"]))
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/accounts/acc/documents");
    assert_eq!(query(&request, "tags"), ["a,b"]);
}

#[test]
fn public_document_decodes_integer_and_text_page_counts() {
    let decode = |page_count: Value| {
        serde_json::from_value::<PublicDocument>(
            json!({"id":"document","name":"Contract.pdf","page_count":page_count}),
        )
    };
    assert_eq!(decode(json!(3)).unwrap().page_count.as_deref(), Some("3"));
    assert_eq!(decode(json!("1")).unwrap().page_count.as_deref(), Some("1"));
    assert_eq!(decode(Value::Null).unwrap().page_count, None);
    assert!(decode(json!(true)).is_err());
}

#[tokio::test]
async fn account_deletion_sends_force_body_only_when_forcing() {
    let (client, server) = mock(json!([]));
    api_key(&client)
        .account("acc")
        .delete_forcing()
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "DELETE", "/v1/accounts/acc");
    assert_eq!(request.body, json!({"force":true}));

    let (client, server) = mock(json!([]));
    api_key(&client).account("acc").delete().await.unwrap();
    let request = server.join().unwrap();
    check(&request, "DELETE", "/v1/accounts/acc");
    assert_eq!(request.body, Value::Null);
}

#[tokio::test]
async fn webhook_dispatch_list_uses_the_wire_query_names() {
    let (client, server) = mock(json!([]));
    api_key(&client)
        .webhooks("acc")
        .list_dispatches()
        .per_page(50)
        .endpoint_id("endpoint")
        .delivered(false)
        .from_timestamp(1_790_812_800)
        .to_timestamp(1_793_491_200)
        .send()
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/accounts/acc/webhooks");
    assert_eq!(
        request.url.query(),
        Some("per-page=50&endpoint_id=endpoint&delivered=false&from=1790812800&to=1793491200")
    );
}

#[tokio::test]
async fn assignment_sign_is_a_signer_route_with_an_array_body() {
    let item = || SignDocumentItem::new("item", "field", "page", "Signed");
    let (client, server) = mock(json!({}));
    signer(&client)
        .assignments()
        .sign("document", "assignment", [item()])
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(
        &request,
        "POST",
        "/v1/documents/document/assignments/assignment",
    );
    assert_eq!(
        request.body,
        json!([{"itemId":"item","fieldId":"field","pageId":"page","value":"Signed"}])
    );

    let refused = api_key(&validation_client())
        .assignments()
        .sign("document", "assignment", [item()])
        .await;
    assert!(matches!(refused, Err(Error::Config(_))));
}

#[tokio::test]
async fn signer_self_routes_send_only_the_access_code() {
    let (client, server) = mock(json!([]));
    signer(&client)
        .signer_self()
        .sign_multiple(&SignMultipleDocumentsBody::new(["a", "b"]))
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(&request, "PUT", "/v1/signers/documents/sign-multiple");
    assert!(query(&request, "scrolled_to_end").is_empty());
    assert_eq!(request.body, json!({"document_ids":["a","b"]}));

    let (client, server) = mock(json!([]));
    signer(&client)
        .signer_self()
        .verify(&VerifyCodeBody::new("123456"))
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(&request, "POST", "/v1/verify");
    assert_eq!(request.body, json!({"verification-code":"123456"}));

    let (client, server) = mock(json!([]));
    signer(&client)
        .signer_self()
        .upload_signature_with_reuse(
            SignerType::Initial,
            "image/png",
            &b"png-bytes"[..],
            Some(true),
        )
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(&request, "POST", "/v1/signature");
    assert_eq!(query(&request, "type"), ["initial"]);
    assert_eq!(query(&request, "reuse"), ["true"]);
    assert_eq!(request.headers["content-type"], "image/png");
    assert_eq!(request.body, json!("png-bytes"));

    let (client, server) = mock_response("image/png", b"png-bytes".to_vec());
    let (bytes, content_type) = signer(&client)
        .signer_self()
        .download_signature(SignerType::Signature)
        .await
        .unwrap();
    assert_eq!(
        (&bytes[..], content_type.as_str()),
        (&b"png-bytes"[..], "image/png")
    );
    check_signer(&server.join().unwrap(), "GET", "/v1/signature/signature");

    let (client, server) = mock(document());
    let current = signer(&client)
        .signer_self()
        .current_document("signer")
        .await
        .unwrap();
    assert_eq!(current.id, "document");
    check_signer(
        &server.join().unwrap(),
        "GET",
        "/v1/signers/signer/document",
    );
}

#[tokio::test]
async fn signer_self_routes_refuse_an_api_key_locally() {
    let client = api_key(&validation_client());
    let api = client.signer_self();
    let results = [
        api.sign_multiple(&SignMultipleDocumentsBody::new(["a"]))
            .await
            .err(),
        api.verify(&VerifyCodeBody::new("123456")).await.err(),
        api.upload_signature_with_reuse(SignerType::Signature, "image/png", &b"x"[..], None)
            .await
            .err(),
        api.download_signature(SignerType::Signature).await.err(),
        api.current_document("signer").await.err(),
    ];
    for error in results {
        assert!(matches!(error, Some(Error::Config(_))), "{error:?}");
    }
}

#[tokio::test]
async fn public_document_sends_no_credential() {
    for client_with in [api_key, signer] {
        let (client, server) = mock(json!({"id":"document","name":"Contract.pdf","page_count":2}));
        let found = client_with(&client)
            .public()
            .document("document")
            .await
            .unwrap();
        assert_eq!(found.page_count.as_deref(), Some("2"));
        let request = server.join().unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.url.path(), "/v1/public/documents/document");
        assert_eq!(request.url.query(), None);
        assert!(!request.headers.contains_key("x-api-key"));
        assert!(!request.headers.contains_key("authorization"));
    }
}

fn envelope(name: &str, signers: usize, documents: usize) -> CreateEnvelopeBody {
    let ids: Vec<String> = (0..signers).map(|i| format!("signer-{i}")).collect();
    CreateEnvelopeBody::new(
        name,
        ids.iter().map(EnvelopeSignerConfig::new).collect(),
        (0..documents)
            .map(|i| EnvelopeDocumentBody::new(format!("document-{i}"), ids.clone()))
            .collect(),
    )
}

#[tokio::test]
async fn envelope_limits_and_names_are_validated_before_any_request() {
    let client = api_key(&validation_client());
    let api = client.envelopes("acc");
    for body in [
        envelope("Contract", 1, 21),
        envelope("Contract", 21, 1),
        envelope("", 1, 1),
        envelope(&"n".repeat(256), 1, 1),
        envelope("Contract <1>", 1, 1),
    ] {
        let result = api.create(body).send().await;
        assert!(matches!(result, Err(Error::Validation(_))), "{result:?}");
    }

    for body in [
        UpdateEnvelopeBody::default().document_ids(Vec::<String>::new()),
        UpdateEnvelopeBody::default().document_ids(["a", "a"]),
        UpdateEnvelopeBody::default().name("Contract <1>"),
    ] {
        let result = api.update("envelope", &body).await;
        assert!(matches!(result, Err(Error::Validation(_))), "{result:?}");
    }

    let result = api.list().status("draft").send().await;
    assert!(matches!(result, Err(Error::Validation(_))), "{result:?}");
}

#[tokio::test]
async fn envelope_at_the_limits_is_sent() {
    // The boundary that the rejections above sit just past: 20 of each, 255 characters.
    let (client, server) = mock(
        json!({"id":"envelope","name":"Contract","message":null,"documents":[],"counts":null,"created_at":"2026-12-01T12:00:00Z"}),
    );
    let created = api_key(&client)
        .envelopes("acc")
        .create(envelope(&"n".repeat(255), 20, 20))
        .send()
        .await
        .unwrap();
    assert_eq!(created.id, "envelope");
    let request = server.join().unwrap();
    check(&request, "POST", "/v1/accounts/acc/envelopes");
    assert_eq!(request.body["documents"].as_array().unwrap().len(), 20);
}

#[tokio::test]
async fn an_https_client_refuses_plain_http_discovery_before_sending() {
    let client = Client::from_api_key("sentinel-key").unwrap();
    let result = client
        .oauth()
        .authorization_server_metadata("http://127.0.0.1:9")
        .await;
    assert!(matches!(result, Err(Error::Config(_))), "{result:?}");
}

#[test]
fn contract_details_fall_back_to_shape_without_a_resource() {
    let decode = |value: Value| serde_json::from_value::<DocumentContractDetails>(value).unwrap();

    // Carries the contract's keys too, so the amendment branch must win.
    let amendment = decode(json!({
        "document_id":"amendment","parent_document_id":"document","relation_type":"renewal",
        "status":"pending","document_status":"pending_signature"
    }));
    let DocumentContractDetails::Amendment(amendment) = amendment else {
        panic!("expected an amendment, got {amendment:?}");
    };
    assert_eq!(amendment.parent_document_id, "document");

    let contract = decode(json!({"document_id":"document","status":"active"}));
    let DocumentContractDetails::Contract(contract) = contract else {
        panic!("expected a contract, got {contract:?}");
    };
    assert_eq!(contract.document_id, "document");

    let unknown = decode(json!({"document_id":"document"}));
    assert!(matches!(unknown, DocumentContractDetails::Unknown(_)));
}

#[test]
fn client_error_and_request_futures_are_send() {
    fn assert_send_sync<T: Send + Sync>() {}
    fn assert_send<T: Send>(_: &T) {}
    assert_send_sync::<Client>();
    assert_send_sync::<Error>();

    let client = validation_client();
    let signers = client.signers("acc");
    assert_send(&signers.list().send());
    let documents = client.documents();
    assert_send(&documents.download_thumbnail("d"));
    assert_send(&documents.list("acc", ListDocumentsRequest::default()));
    let oauth = client.oauth();
    assert_send(&oauth.protected_resource_metadata());
    let public = client.public();
    assert_send(&public.download_certified_copy("token"));
    let signer_self = client.signer_self();
    assert_send(&signer_self.upload_signature_with_reuse(
        SignerType::Signature,
        "image/png",
        &b"x"[..],
        None,
    ));
}

#[tokio::test]
async fn choice_fields_preserve_display_and_distinguish_reset_from_omission() {
    use assinafy::models::ChoiceDisplay;
    use assinafy::resources::{ChoiceFieldOptions, CreateFieldBody};

    let options = ChoiceFieldOptions::default()
        .choices(["Monthly", "Annual"])
        .display(Some(ChoiceDisplay::Radio));
    let (client, server) = mock(json!({"id":"field","name":"Billing","type":"choice",
        "choices":["Monthly","Annual"],"display":"radio","is_required":true}));
    let field = api_key(&client)
        .fields("acc")
        .create_with_options(&CreateFieldBody::new("choice", "Billing"), &options)
        .await
        .unwrap();
    let req = server.join().unwrap();
    check(&req, "POST", "/v1/accounts/acc/fields");
    assert_eq!(
        req.body,
        json!({"name":"Billing","type":"choice",
        "choices":["Monthly","Annual"],"display":"radio"})
    );
    assert_eq!(field.display, Some(ChoiceDisplay::Radio));
    assert_eq!(field.choices.unwrap(), ["Monthly", "Annual"]);

    let reset = ChoiceFieldOptions::default().display(None);
    let parsed: ChoiceFieldOptions = serde_json::from_value(json!({"display":null})).unwrap();
    assert_eq!(
        serde_json::to_value(parsed).unwrap(),
        json!({"display":null})
    );
    let (client, server) =
        mock(json!({"id":"field","name":"Billing","type":"choice","display":"menu"}));
    let field = api_key(&client)
        .fields("acc")
        .update_with_options("field", &UpdateFieldBody::new().required(false), &reset)
        .await
        .unwrap();
    let req = server.join().unwrap();
    check(&req, "PUT", "/v1/accounts/acc/fields/field");
    assert_eq!(req.body, json!({"display":null,"is_required":false}));
    assert_eq!(field.display, Some(ChoiceDisplay::Menu));

    let (client, server) = mock(json!({"id":"check","name":"Agree","type":"checkbox"}));
    api_key(&client)
        .fields("acc")
        .create(&CreateFieldBody::new("checkbox", "Agree"))
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().body,
        json!({"name":"Agree","type":"checkbox"})
    );
}

#[tokio::test]
async fn collect_signing_preserves_scalar_types_and_item_choices() {
    use assinafy::models::{AssignmentItem, ChoiceDisplay, SignValue};
    let item: AssignmentItem = serde_json::from_value(json!({"id":"choice","field":{
        "id":"billing","type":"choice","choices":["Monthly","Annual"],"display":"tiles","is_required":true
    }})).unwrap();
    let field = item.field.unwrap();
    assert_eq!(field.display, Some(ChoiceDisplay::Other("tiles".into())));
    assert_eq!(field.is_required, Some(true));
    let items = [
        SignDocumentItem::with_value(
            item.id,
            field.id,
            "p",
            SignValue::Text(field.choices.unwrap().remove(1)),
        ),
        SignDocumentItem::with_value("check", "agree", "p", SignValue::Checkbox(false)),
        SignDocumentItem::with_value("num", "count", "p", SignValue::Number(0.into())),
        SignDocumentItem::with_value("note", "extra", "p", SignValue::Empty),
    ];
    let (client, server) = mock(json!({"id":"assignment"}));
    let response = signer(&client)
        .signer_self()
        .sign_with_values("doc", "assignment", items)
        .await
        .unwrap();
    assert_eq!(response["id"], "assignment");
    let request = server.join().unwrap();
    check_signer(&request, "POST", "/v1/documents/doc/assignments/assignment");
    assert_eq!(
        request.body,
        json!([
            {"itemId":"choice","fieldId":"billing","pageId":"p","value":"Annual"},
            {"itemId":"check","fieldId":"agree","pageId":"p","value":false},
            {"itemId":"num","fieldId":"count","pageId":"p","value":0},
            {"itemId":"note","fieldId":"extra","pageId":"p","value":null}
        ])
    );
    assert!(matches!(
        api_key(&validation_client())
            .assignments()
            .sign_with_values("doc", "assignment", [])
            .await,
        Err(Error::Config(_))
    ));
    let (client, server) = mock(json!({"id":"assignment"}));
    signer(&client)
        .assignments()
        .sign("doc", "assignment", [])
        .await
        .unwrap();
    assert_eq!(server.join().unwrap().body, json!([]));
}

#[tokio::test]
async fn expanded_tag_counts_distinguish_zero_from_absent() {
    let (client, server) = mock(
        json!([{"id":"a","name":"Contracts","documents_count":0,"in_use":true,
        "templates_count":2,"default_for_templates_count":1},{"id":"b","name":"Invoices"}]),
    );
    let expand = "in_use,documents_count,templates_count,default_for_templates_count";
    let page = api_key(&client)
        .tags("acc")
        .expand(expand)
        .list()
        .search("c")
        .send()
        .await
        .unwrap();
    let request = server.join().unwrap();
    assert_eq!(query(&request, "expand"), [expand]);
    assert_eq!(query(&request, "search"), ["c"]);
    let tag = &page.data[0];
    assert_eq!(tag.in_use, Some(true));
    assert_eq!(tag.documents_count, Some(0));
    assert_eq!(tag.templates_count, Some(2));
    assert_eq!(tag.default_for_templates_count, Some(1));
    assert_eq!(page.data[1].documents_count, None);
}

#[tokio::test]
async fn signer_scroll_declarations_are_explicit_and_never_accepted_for_workspace_clients() {
    let mut page = document();
    page["require_scroll_to_end"] = json!(true);
    let (client, server) = mock(page);
    let page = signer(&client)
        .signer_self()
        .signable_document_with_expand(
            None,
            Some("envelope,require_scroll_to_end"),
            Some("document"),
        )
        .await
        .unwrap();
    assert_eq!(page.require_scroll_to_end, Some(true));
    let request = server.join().unwrap();
    check_signer(&request, "GET", "/v1/sign");
    assert_eq!(
        query(&request, "expand"),
        ["envelope,require_scroll_to_end"]
    );
    assert_eq!(query(&request, "document_id"), ["document"]);
    assert!(query(&request, "has_accepted_terms").is_empty());

    let (client, server) = mock(json!({"id":"assignment"}));
    signer(&client)
        .signer_self()
        .sign_after_scroll("doc", "assignment", [])
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(&request, "POST", "/v1/documents/doc/assignments/assignment");
    assert_eq!(query(&request, "scrolled_to_end"), ["true"]);
    assert_eq!(request.body, json!([]));

    let batch = SignMultipleDocumentsBody::new(["a", "b"]);
    let (client, server) = mock(json!([]));
    signer(&client)
        .signer_self()
        .sign_multiple_after_scroll(&batch)
        .await
        .unwrap();
    let request = server.join().unwrap();
    check_signer(&request, "PUT", "/v1/signers/documents/sign-multiple");
    assert_eq!(query(&request, "scrolled_to_end"), ["true"]);
    assert_eq!(request.body, json!({"document_ids":["a","b"]}));
    let client = api_key(&validation_client());
    assert!(matches!(
        client
            .signer_self()
            .sign_after_scroll("doc", "assignment", [])
            .await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        client
            .signer_self()
            .sign_multiple_after_scroll(&batch)
            .await,
        Err(Error::Config(_))
    ));
}

#[tokio::test]
async fn workspace_mfa_distinguishes_false_from_an_omitted_update() {
    use assinafy::resources::UpdateAccountBody;
    for policy in [None, Some(true), Some(false)] {
        let (client, server) =
            mock(json!({"id":"acc","name":"Example Workspace","require_mfa":policy}));
        let client = api_key(&client);
        let account = client.account("acc");
        let body = UpdateAccountBody::new().name("Example Workspace");
        let mut expected = json!({"name":"Example Workspace"});
        let saved = match policy {
            Some(required) => {
                expected["require_mfa"] = json!(required);
                account.update_with_mfa(&body, required).await
            }
            None => account.update(&body).await,
        }
        .unwrap();
        assert_eq!(saved.require_mfa, policy);
        let request = server.join().unwrap();
        check(&request, "PUT", "/v1/accounts/acc");
        assert_eq!(request.body, expected);
    }
}

#[tokio::test]
async fn retention_settings_send_explicit_null_and_only_supported_periods() {
    let path = "/v1/accounts/acc/document-retention";
    let (client, server) = mock(json!({}));
    assert!(matches!(
        api_key(&client).account("acc").document_retention().await,
        Err(Error::UnexpectedResponse(_))
    ));
    server.join().unwrap();

    let (client, server) = mock(json!({"period":null}));
    let setting = api_key(&client)
        .account("acc")
        .document_retention()
        .await
        .unwrap();
    assert_eq!(setting.period, None);
    check(&server.join().unwrap(), "GET", path);

    for period in [
        Some("P3M"),
        Some("P6M"),
        Some("P12M"),
        Some("P24M"),
        Some("P60M"),
        None,
    ] {
        let payload = json!({"period":period});
        let (client, server) = mock(payload.clone());
        let result = api_key(&client)
            .account("acc")
            .set_document_retention(period)
            .await
            .unwrap();
        assert_eq!(result.period.as_deref(), period);
        let request = server.join().unwrap();
        check(&request, "PUT", path);
        assert_eq!(request.body, payload);
    }

    let client = validation_client();
    assert!(matches!(
        api_key(&client)
            .account("acc")
            .set_document_retention(Some("P1Y"))
            .await,
        Err(Error::Validation(_))
    ));
    assert!(matches!(
        signer(&client).documents().keep("doc").await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        api_key(&client)
            .account("acc")
            .restore_hidden_document("../doc")
            .await,
        Err(Error::Config(_))
    ));
}

#[tokio::test]
async fn document_retention_and_recovery_preserve_dates_and_paging() {
    let (client, server) = mock(json!({"deletes_on":"2027-01-08","kept":false}));
    let state = api_key(&client).documents().retention("doc").await.unwrap();
    assert!(!state.kept);
    assert_eq!(state.deletes_on.as_deref(), Some("2027-01-08"));
    check(
        &server.join().unwrap(),
        "GET",
        "/v1/documents/doc/retention",
    );

    let (client, server) = common::mock_http("200 OK", "application/json",
        "X-Pagination-Current-Page: 2\r\nX-Pagination-Page-Count: 3\r\n",
        json!({"status":200,"message":"","data":[{"id":"doc","name":null,"hidden_on":"2027-01-08","erases_on":"2027-02-07"}]}).to_string().into_bytes());
    let page = api_key(&client)
        .account("acc")
        .hidden_documents(Some(2), Some(10))
        .await
        .unwrap();
    assert_eq!(page.next_page(), Some(3));
    assert_eq!(page.data[0].name, None);
    assert_eq!(page.data[0].erases_on, "2027-02-07");
    let req = server.join().unwrap();
    check(&req, "GET", "/v1/accounts/acc/document-retention/hidden");
    assert_eq!(query(&req, "page"), ["2"]);
    assert_eq!(query(&req, "per-page"), ["10"]);

    let kept = json!({"deletes_on":null,"kept":true});
    let (client, server) = mock(kept.clone());
    let restored = api_key(&client)
        .account("acc")
        .restore_hidden_document(&page.data[0].id)
        .await
        .unwrap();
    assert!(restored.kept && restored.deletes_on.is_none());
    let req = server.join().unwrap();
    check(
        &req,
        "PUT",
        "/v1/accounts/acc/document-retention/hidden/doc/restore",
    );
    assert!(req.body.is_null());

    let (client, server) = mock(kept);
    assert!(api_key(&client).documents().keep("doc").await.unwrap().kept);
    let req = server.join().unwrap();
    check(&req, "PUT", "/v1/documents/doc/retention/keep");
    assert!(req.body.is_null());
}

#[tokio::test]
async fn erased_documents_still_verify_but_cannot_be_restored() {
    let (client, server) = common::mock_http(
        "410 Gone",
        "application/json",
        "",
        br#"{"status":410,"message":"Gone"}"#.to_vec(),
    );
    let err = api_key(&client)
        .account("acc")
        .restore_hidden_document("doc")
        .await
        .unwrap_err();
    assert_eq!(err.status(), Some(410));
    server.join().unwrap();

    let (client, server) =
        mock(json!({"is_valid":true,"erased_at":"2027-02-07T01:00:00Z","id":null}));
    let result = api_key(&client).documents().verify("hash").await.unwrap();
    assert!(result.is_valid);
    assert_eq!(result.erased_at.as_deref(), Some("2027-02-07T01:00:00Z"));
    assert!(!server.join().unwrap().headers.contains_key("x-api-key"));
}

#[tokio::test]
async fn verified_participants_use_only_the_signer_code_and_explicit_scroll_state() {
    use assinafy::models::ParticipantRole;
    use assinafy::resources::HandoffBody;
    for (role, expected, scope) in [
        ("approver", ParticipantRole::Approver, Value::Null),
        (
            "signer",
            ParticipantRole::Signer,
            json!({"documents":[{"id":"b","name":"sentinel-private"},{"id":"a"}],"channels":["Email"],"credits":0}),
        ),
        (
            "future",
            ParticipantRole::Other("future".into()),
            Value::Null,
        ),
    ] {
        let (client, server) = mock(json!({"role":role,"handoff":scope}));
        let workflow = signer(&client).signer_self().workflow().await.unwrap();
        assert_eq!(workflow.role, expected);
        assert!(!format!("{workflow:?}").contains("sentinel-private"));
        assert_eq!(workflow.handoff, (!scope.is_null()).then_some(scope));
        if let Some(handoff) = workflow.handoff {
            let handoff = SignerReplacementPreview::try_from(handoff).unwrap();
            assert!(!format!("{handoff:?}").contains("sentinel-private"));
            let ids: Vec<_> = handoff.documents.iter().map(|d| d.id.as_str()).collect();
            assert_eq!(ids, ["b", "a"]);
            assert_eq!(handoff.channels, [NotificationMethod::Email]);
            assert_eq!(handoff.credits, 0.0);
        }
        let req = server.join().unwrap();
        check_signer(&req, "GET", "/v1/signers/workflow");
        assert!(req.body.is_null());
    }
    for state in [None, Some(false), Some(true)] {
        let (client, server) = mock(Value::Null);
        let result = signer(&client).signer_self().approve(state).await.unwrap();
        assert!(result.is_null());
        let req = server.join().unwrap();
        check_signer(&req, "POST", "/v1/signers/approve");
        assert_eq!(req.url.query_pairs().count(), 1);
        assert_eq!(
            req.body,
            state.map_or(Value::Null, |v| json!({"scrolled_to_end":v}))
        );
    }
    let (client, server) = mock(json!({"transferred":true}));
    let body = HandoffBody::new(["b", "a"], "Maria Silva", "New representative")
        .email("user@example.invalid");
    let result = signer(&client).signer_self().handoff(&body).await.unwrap();
    assert_eq!(result, json!({"transferred":true}));
    let req = server.join().unwrap();
    check_signer(&req, "POST", "/v1/signers/handoff");
    assert_eq!(
        req.body,
        json!({"document_ids":["b","a"], "full_name":"Maria Silva",
        "reason":"New representative","email":"user@example.invalid"})
    );

    let client = api_key(&validation_client());
    let api = client.signer_self();
    assert!(matches!(api.workflow().await, Err(Error::Config(_))));
    assert!(matches!(api.handoff(&body).await, Err(Error::Config(_))));
    assert!(matches!(api.approve(None).await, Err(Error::Config(_))));
}

#[tokio::test]
async fn replacement_preserves_the_preview_and_targets_the_original_signer() {
    use assinafy::resources::ReplaceSignerBody;
    let path = "/v1/documents/doc/signers/current/replacement";
    let preview = json!({"documents":[{"id":"doc","name":"a.pdf"}],"channels":["Whatsapp"],"credits":0.45,"extra":true});
    let (client, server) = mock(preview.clone());
    let result = api_key(&client)
        .assignments()
        .replacement_preview("doc", "current")
        .await
        .unwrap();
    assert_eq!(result, preview);
    let typed = SignerReplacementPreview::try_from(result).unwrap();
    assert_eq!(typed.documents[0].name.as_deref(), Some("a.pdf"));
    assert_eq!(typed.credits, 0.45);
    let error = SignerReplacementPreview::try_from(json!({"documents":"sentinel-private"}));
    assert!(!error.unwrap_err().to_string().contains("sentinel-private"));
    let req = server.join().unwrap();
    check(&req, "GET", path);
    assert!(req.body.is_null());

    let reason = "á".repeat(255);
    let body = ReplaceSignerBody::new(["doc", "a"], "next", &reason).max_total_credits(0.0);
    let (client, server) = mock(json!([]));
    let result = api_key(&client)
        .assignments()
        .replace_signer("doc", "current", &body)
        .await
        .unwrap();
    assert_eq!(result, json!([]));
    let req = server.join().unwrap();
    check(&req, "POST", path);
    assert_eq!(
        req.body,
        json!({"document_ids":["doc","a"],"signer_id":"next","reason":reason,"max_total_credits":0.0})
    );

    let client = signer(&validation_client());
    assert!(matches!(
        client
            .assignments()
            .replacement_preview("doc", "current")
            .await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        client
            .assignments()
            .replace_signer("doc", "current", &body)
            .await,
        Err(Error::Config(_))
    ));
    let client = api_key(&validation_client());
    assert!(matches!(
        client
            .assignments()
            .replacement_preview("doc", "old/id")
            .await,
        Err(Error::Config(_))
    ));
    assert!(matches!(
        client
            .assignments()
            .replace_signer("..", "current", &body)
            .await,
        Err(Error::Config(_))
    ));
}

#[tokio::test]
async fn transfer_errors_keep_the_http_status_and_reject_invalid_input_locally() {
    use assinafy::resources::{HandoffBody, ReplaceSignerBody};
    let body = HandoffBody::new(["doc"], "Maria Silva", "New recipient").whatsapp("+5500000000000");
    let (client, server) = common::mock_http(
        "409 Conflict",
        "application/json",
        "",
        br#"{"status":409,"message":"Documents changed","data":null}"#.to_vec(),
    );
    let error = signer(&client)
        .signer_self()
        .handoff(&body)
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(409));
    let req = server.join().unwrap();
    assert_eq!(req.body["whatsapp_phone_number"], "+5500000000000");
    assert!(req.body.get("email").is_none());
    let client = validation_client();
    for invalid in [
        HandoffBody::new(["doc"], " ", "reason"),
        HandoffBody::new(["doc"], "Maria Silva", "á".repeat(256)),
        HandoffBody::new(["doc", " "], "Maria Silva", "reason"),
    ] {
        assert!(matches!(
            signer(&client).signer_self().handoff(&invalid).await,
            Err(Error::Validation(_))
        ));
    }
    for invalid in [
        ReplaceSignerBody::new(["doc"], " ", "reason"),
        ReplaceSignerBody::new(["doc"], "next", " "),
        ReplaceSignerBody::new(Vec::<String>::new(), "next", "reason"),
        ReplaceSignerBody::new(["doc"], "next", "reason").max_total_credits(f64::NAN),
        ReplaceSignerBody::new(["doc"], "next", "reason").max_total_credits(-1.0),
    ] {
        assert!(matches!(
            api_key(&client)
                .assignments()
                .replace_signer("doc", "current", &invalid)
                .await,
            Err(Error::Validation(_))
        ));
    }
}

#[tokio::test]
async fn workflow_refusals_preserve_plan_and_verification_codes() {
    for (status, code, expected) in [
        ("400 Bad Request", "EmailVerificationRequired", 400),
        ("400 Bad Request", "SignatureMissing", 400),
        ("403 Forbidden", "PlanRestricted", 403),
        ("410 Gone", "SignerAccessClosed", 410),
    ] {
        let (client, server) = common::mock_http(
            status,
            "application/json",
            "",
            json!({"status":expected,"message":"Unavailable","data":null,"code":code})
                .to_string()
                .into_bytes(),
        );
        let error = match code {
            "SignatureMissing" => signer(&client)
                .signer_self()
                .sign("doc", "assignment", [])
                .await
                .unwrap_err(),
            "PlanRestricted" => api_key(&client)
                .assignments()
                .replacement_preview("doc", "current")
                .await
                .unwrap_err(),
            "SignerAccessClosed" => signer(&client)
                .signer_self()
                .approve(None)
                .await
                .unwrap_err(),
            _ => signer(&client).signer_self().workflow().await.unwrap_err(),
        };
        assert_eq!(error.status(), Some(expected));
        assert_eq!(error.code(), Some(code));
        server.join().unwrap();
    }
}

#[tokio::test]
async fn signer_update_can_cancel_links_already_sent() {
    use assinafy::resources::UpdateSignerBody;
    let body = UpdateSignerBody::new().email("user@example.invalid");
    let reply = json!({"id":"signer","full_name":"Maria Silva"});
    let (client, server) = mock(reply.clone());
    api_key(&client)
        .signers("acc")
        .update("signer", &body)
        .await
        .unwrap();
    let req = server.join().unwrap();
    assert_eq!(req.body, json!({"email":"user@example.invalid"}));

    let (client, server) = mock(reply);
    api_key(&client)
        .signers("acc")
        .update_cancelling_previous_links("signer", &body)
        .await
        .unwrap();
    let req = server.join().unwrap();
    check(&req, "PUT", "/v1/accounts/acc/signers/signer");
    assert_eq!(
        req.body,
        json!({"email":"user@example.invalid","cancel_previous_links":true})
    );
}

#[tokio::test]
async fn assignments_report_hidden_signers_and_renamed_fields() {
    let (client, server) = mock(json!([
        {"id":"hidden","hide_signers":true,"hide_signer_count":true,
         "items":[{"id":"item","field":{"id":"field","name":"Job title"},"field_name":"Job title"}]},
        {"id":"plain","items":[{"id":"item","field_name":null}]}
    ]));
    let page = api_key(&client)
        .assignments()
        .list("acc")
        .send()
        .await
        .unwrap();
    server.join().unwrap();
    let [hidden, plain] = page.data.as_slice() else {
        panic!("two assignments expected");
    };
    assert!(hidden.hide_signers && hidden.hide_signer_count);
    assert_eq!(hidden.items[0].field_name.as_deref(), Some("Job title"));
    assert!(!plain.hide_signers && !plain.hide_signer_count);
    assert_eq!(plain.items[0].field_name, None);
}

#[tokio::test]
async fn creations_send_the_idempotency_key_only_when_given() {
    let field = json!({"id":"field","type":"text","name":"Name"});
    let team = json!({"id":"team","name":"Legal","visibility":"team"});
    macro_rules! creates {
        ($data:expr, $path:expr, $client:ident, $keyed:expr, $plain:expr) => {{
            let (mock_client, server) = mock($data);
            let $client = api_key(&mock_client);
            $keyed.await.unwrap();
            let request = server.join().unwrap();
            check(&request, "POST", $path);
            assert_eq!(request.headers["idempotency-key"], "Key-1");
            let (mock_client, server) = mock($data);
            let $client = api_key(&mock_client);
            $plain.await.unwrap();
            let request = server.join().unwrap();
            assert!(!request.headers.contains_key("idempotency-key"));
        }};
    }
    let account = CreateAccountBody::new("Example Workspace");
    creates!(
        json!({"id":"account","name":"Example Workspace"}),
        "/v1/accounts",
        client,
        client.accounts_api().create_with_options(
            &account,
            &AccountColors::default(),
            Some("Key-1")
        ),
        client.accounts_api().create(&account)
    );
    let body = TeamBody::new("Legal");
    creates!(
        team.clone(),
        "/v1/accounts/account/teams",
        client,
        client
            .teams("account")
            .create_with_idempotency_key(&body, "Key-1"),
        client.teams("account").create(&body)
    );
    let body = CreateTagBody::new("Contracts");
    creates!(
        json!({"id":"tag","name":"Contracts"}),
        "/v1/accounts/account/tags",
        client,
        client
            .tags("account")
            .create_with_idempotency_key(&body, "Key-1"),
        client.tags("account").create(&body)
    );
    let body = CreateSignerBody::new("Maria Silva");
    creates!(
        json!({"id":"signer","full_name":"Maria Silva"}),
        "/v1/accounts/account/signers",
        client,
        client
            .signers("account")
            .create_with_idempotency_key(&body, "Key-1"),
        client.signers("account").create(&body)
    );
    let body = CreateFieldBody::new("text", "Name");
    creates!(
        field.clone(),
        "/v1/accounts/account/fields",
        client,
        client.fields("account").create_with_idempotency_key(
            &body,
            &ChoiceFieldOptions::default(),
            "Key-1"
        ),
        client.fields("account").create(&body)
    );
    let upload = || UploadDocumentRequest::from_bytes("contract.pdf", &b"%PDF"[..]);
    creates!(
        document(),
        "/v1/accounts/account/documents",
        client,
        client
            .documents()
            .upload("account", upload().idempotency_key("Key-1")),
        client.documents().upload("account", upload())
    );
}

#[tokio::test]
async fn account_colors_distinguish_a_value_from_null_and_omission() {
    let account = json!({"id":"account","name":"Example Workspace"});
    let colors = AccountColors::default().primary(Some("ff8800"));
    let (client, server) = mock(account.clone());
    api_key(&client)
        .accounts_api()
        .create_with_options(&CreateAccountBody::new("Example Workspace"), &colors, None)
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "POST", "/v1/accounts");
    assert_eq!(
        request.body,
        json!({"name":"Example Workspace","primary_color":"ff8800"})
    );
    let (client, server) = mock(account);
    api_key(&client)
        .account("account")
        .update_with_colors(&UpdateAccountBody::new(), &colors.secondary(None))
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "PUT", "/v1/accounts/account");
    assert_eq!(
        request.body,
        json!({"primary_color":"ff8800","secondary_color":null})
    );
}

#[tokio::test]
async fn an_estimate_with_an_approver_identifies_the_signers() {
    use assinafy::models::{AssignmentMethod, VerificationMethod};
    for body in [
        CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer"]),
        CreateAssignmentBody::new(AssignmentMethod::Virtual, ["unused"])
            .legacy_signer_ids(["signer"]),
    ] {
        let (client, server) = mock(json!({"total_credits":0,"has_sufficient_resources":true}));
        api_key(&client)
            .assignments()
            .estimate_cost_with_options(
                "document",
                &body,
                &AssignmentCreateOptions::default().approver("reviewer", VerificationMethod::Email),
            )
            .await
            .unwrap();
        let payload = server.join().unwrap().body;
        assert_eq!(payload["signers"], json!([{"id":"signer"}]));
        assert_eq!(payload["approvers"][0]["id"], "reviewer");
    }
}

#[tokio::test]
async fn template_options_reach_every_signer_sharing_a_role() {
    let (client, server) = mock(json!({"total_credits":0,"has_sufficient_resources":true}));
    api_key(&client)
        .templates("account")
        .estimate_cost_with_options(
            "template",
            &CreateDocumentFromTemplateBody::default().signers([
                TemplateDocumentSigner::existing("role", "first").step(1),
                TemplateDocumentSigner::existing("role", "second").step(2),
            ]),
            &TemplateDocumentOptions::default()
                .sign_as("role", assinafy::models::SignerCapacity::Party)
                .embedded_role("role"),
        )
        .await
        .unwrap();
    assert_eq!(
        server.join().unwrap().body["signers"],
        json!([
            {"role_id":"role","step":1,"embedded":true,"sign_as":"Party"},
            {"role_id":"role","step":2,"embedded":true,"sign_as":"Party"}
        ])
    );
}

#[tokio::test]
async fn compact_signer_documents_take_every_filter_and_page() {
    let (client, server) = mock(json!([document()]));
    api_key(&client)
        .signer_self()
        .list_documents_as_workspace("signer")
        .compact()
        .status("pending_signature,certificated")
        .method("virtual")
        .search("contract")
        .tags(["tag_1", "tag_2"])
        .sort("-updated_at")
        .page(2)
        .per_page(50)
        .send()
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/signers/signer/documents/search");
    for (name, value) in [
        ("status", "pending_signature,certificated"),
        ("method", "virtual"),
        ("search", "contract"),
        ("tags", "tag_1,tag_2"),
        ("sort", "-updated_at"),
        ("page", "2"),
        ("per-page", "50"),
    ] {
        assert_eq!(query(&request, name), [value]);
    }
}

#[tokio::test]
async fn search_and_template_lists_send_their_published_filters() {
    let (client, server) = mock(json!([]));
    api_key(&client)
        .documents()
        .search(
            "account",
            SearchDocumentsRequest::new("")
                .method("collect")
                .tags(["tag_1", "tag_2"]),
        )
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/accounts/account/documents/search");
    assert_eq!(query(&request, "method"), ["collect"]);
    assert_eq!(query(&request, "tags"), ["tag_1,tag_2"]);

    let (client, server) = mock(json!([]));
    api_key(&client)
        .templates("account")
        .list()
        .expand_default_document_tags()
        .send()
        .await
        .unwrap();
    let request = server.join().unwrap();
    check(&request, "GET", "/v1/accounts/account/templates");
    assert_eq!(query(&request, "expand"), ["default_document_tags"]);
}

#[tokio::test]
async fn webhook_rows_decode_a_null_event_and_a_null_url() {
    let (client, server) = mock(json!([{"id":"dispatch","event":null}]));
    let page = api_key(&client)
        .webhooks("account")
        .list_dispatches()
        .send()
        .await
        .unwrap();
    server.join().unwrap();
    assert_eq!(page.data[0].event, "");

    let (client, server) = mock(json!([{"id":"endpoint","url":null,"email":null}]));
    let page = api_key(&client)
        .webhooks("account")
        .list_endpoints()
        .await
        .unwrap();
    server.join().unwrap();
    assert_eq!(page[0].url, "");
}

#[test]
fn origin_location_and_current_signer_role_are_kept() {
    let activity: assinafy::models::Activity = serde_json::from_value(json!({
        "id":1,"event":"document_viewed","message":"Viewed","created_at":"2026-12-01T12:00:00Z",
        "origin":{"ip":"192.0.2.1","user-agent":"Example","location":{"country":"Brazil"}}
    }))
    .unwrap();
    assert!(!format!("{activity:?}").contains("Brazil"));
    assert_eq!(
        activity.origin.unwrap().location.unwrap()["country"],
        "Brazil"
    );
    let current = |signer: Value| {
        let mut data = document();
        data["current_signer"] = signer;
        serde_json::from_value::<assinafy::models::Document>(data)
            .unwrap()
            .current_signer
            .unwrap()
    };
    assert_eq!(
        current(json!({"id":"signer","role":"approver"})).role,
        Some(assinafy::models::ParticipantRole::Approver)
    );
    assert_eq!(
        current(json!({"id":"signer","allow_handoff":true})).allow_handoff,
        Some(true)
    );
}

/// Runs one workspace call against the mock and checks its method, path and query.
macro_rules! route {
    ($data:expr, $method:literal, $path:literal, $query:expr, |$client:ident| $call:expr) => {{
        let (client, server) = mock($data);
        let $client = api_key(&client);
        $call.await.unwrap();
        let request = server.join().unwrap();
        check(&request, $method, $path);
        assert_eq!(request.url.query().unwrap_or_default(), $query);
        request.body
    }};
}

#[tokio::test]
async fn account_reads_and_logo_deletion_use_their_routes() {
    let account = json!({"id":"account","name":"Example Workspace"});
    route!(json!([account]), "GET", "/v1/accounts", "", |c| c
        .accounts_api()
        .list());
    route!(account.clone(), "GET", "/v1/accounts/account", "", |c| c
        .account("account")
        .get());
    route!(
        json!([{"period":"2026-12"}]),
        "GET",
        "/v1/accounts/account/stats",
        "granularity=daily&month=2026-12",
        |c| c
            .account("account")
            .stats(&DocumentStatsQuery::daily("2026-12").unwrap())
    );
    route!(json!([]), "DELETE", "/v1/accounts/account/logo", "", |c| c
        .account("account")
        .delete_logo());
}

#[tokio::test]
async fn signer_reads_and_deletion_use_their_routes() {
    let contact = json!({"id":"signer","full_name":"Maria Silva"});
    route!(
        json!([contact]),
        "GET",
        "/v1/accounts/account/signers",
        "page=2&per-page=50&search=Maria",
        |c| c
            .signers("account")
            .list()
            .page(2)
            .per_page(50)
            .search("Maria")
            .send()
    );
    route!(
        contact.clone(),
        "GET",
        "/v1/accounts/account/signers/signer",
        "",
        |c| c.signers("account").get("signer")
    );
    route!(
        json!([]),
        "DELETE",
        "/v1/accounts/account/signers/signer",
        "",
        |c| c.signers("account").delete("signer")
    );
}

#[tokio::test]
async fn field_reads_validation_and_deletion_use_their_routes() {
    let field = json!({"id":"field","type":"text","name":"Job title"});
    route!(
        json!([field]),
        "GET",
        "/v1/accounts/account/fields",
        "include_inactive=true&include_standard=true",
        |c| c
            .fields("account")
            .list()
            .include_inactive(true)
            .include_standard(true)
            .send()
    );
    route!(
        field.clone(),
        "GET",
        "/v1/accounts/account/fields/field",
        "",
        |c| c.fields("account").get("field")
    );
    let body = route!(
        json!({"type":"text","success":true,"error_message":""}),
        "POST",
        "/v1/accounts/account/fields/field/validate",
        "",
        |c| c.fields("account").validate("field", json!("Analyst"))
    );
    assert_eq!(body, json!({"value":"Analyst"}));
    route!(
        json!([]),
        "DELETE",
        "/v1/accounts/account/fields/field",
        "",
        |c| c.fields("account").delete("field")
    );
    route!(
        json!([{"type":"text","name":"Text"}]),
        "GET",
        "/v1/field-types",
        "",
        |c| c.fields("account").list_types()
    );
}

#[tokio::test]
async fn tag_update_and_document_tags_use_their_routes() {
    let tag = json!({"id":"tag","name":"Contracts","color":null});
    let body = route!(
        tag.clone(),
        "PUT",
        "/v1/accounts/account/tags/tag",
        "",
        |c| c
            .tags("account")
            .update("tag", &UpdateTagBody::new().name("Contracts").clear_color())
    );
    assert_eq!(body, json!({"name":"Contracts","color":null}));
    route!(
        json!([tag]),
        "GET",
        "/v1/accounts/account/documents/document/tags",
        "",
        |c| c.tags("account").list_for_document("document")
    );
}

#[tokio::test]
async fn verification_reports_a_code_that_no_longer_counts() {
    let (client, server) = mock_http(
        "409 Conflict",
        "application/json",
        "",
        json!({"status":409,"message":"The signing request changed.","data":null})
            .to_string()
            .into_bytes(),
    );
    let error = signer(&client)
        .signer_self()
        .verify(&VerifyCodeBody::new("123456"))
        .await
        .unwrap_err();
    check_signer(&server.join().unwrap(), "POST", "/v1/verify");
    assert_eq!(error.status(), Some(409));
}
