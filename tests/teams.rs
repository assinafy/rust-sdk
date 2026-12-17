mod common;

use assinafy::models::{AccountAddress, TeamVisibility};
use assinafy::resources::{
    MemberCredentialsBody, TeamBody, TemplateDocumentOptions, UpdateAccountIdentityBody,
    UploadDocumentRequest,
};
use assinafy::{Auth, Error};
use common::{Request, mock, validation_client};
use serde_json::{Value, json};

fn team() -> Value {
    json!({"id":"team","name":"Legal","visibility":"sender","member_ids":["user"],"created_at":"2026-12-01T12:00:00Z","updated_at":"2026-12-01T12:00:00Z"})
}

fn grants() -> Value {
    json!({"api_key":true,"oauth_grants":[{"id":"grant","client":null,"workspace_wide":false}]})
}

fn sent(request: Request, method: &str, path: &str) -> Request {
    assert_eq!(request.method, method);
    assert_eq!(request.url.path(), path);
    assert_eq!(request.headers["x-api-key"], "sentinel-key");
    request
}

fn key() -> Auth {
    Auth::ApiKey("sentinel-key".into())
}

#[tokio::test]
async fn team_crud_sends_spec_bodies_and_decodes_teams() {
    let (client, server) = mock(json!([team()]));
    let teams = client.with_auth(key()).teams("acc").list().await.unwrap();
    assert_eq!(teams[0].visibility, Some(TeamVisibility::Sender));
    assert_eq!(teams[0].member_ids, ["user"]);
    sent(server.join().unwrap(), "GET", "/v1/accounts/acc/teams");

    let (client, server) = mock(team());
    let body = TeamBody::new("Legal").visibility(TeamVisibility::Sender);
    client
        .with_auth(key())
        .teams("acc")
        .create(&body)
        .await
        .unwrap();
    let request = sent(server.join().unwrap(), "POST", "/v1/accounts/acc/teams");
    assert_eq!(request.body, json!({"name":"Legal","visibility":"sender"}));

    let (client, server) = mock(team());
    let body = TeamBody::default().visibility(TeamVisibility::Team);
    client
        .with_auth(key())
        .teams("acc")
        .update("team", &body)
        .await
        .unwrap();
    let request = sent(server.join().unwrap(), "PUT", "/v1/accounts/acc/teams/team");
    assert_eq!(request.body, json!({"visibility":"team"}));
}

#[tokio::test]
async fn team_deletion_sends_the_destination_only_when_moving_contents() {
    let cases = [
        (None, None),
        (Some(None), Some("")),
        (Some(Some("other")), Some("other")),
    ];
    for (destination, expected) in cases {
        let (client, server) = mock(json!({"deleted":true}));
        let teams = client.with_auth(key());
        let teams = teams.teams("acc");
        let deleted = match destination {
            None => teams.delete("team").await,
            Some(target) => teams.delete_moving_contents("team", target).await,
        };
        assert!(deleted.unwrap());
        let request = sent(
            server.join().unwrap(),
            "DELETE",
            "/v1/accounts/acc/teams/team",
        );
        let query = request
            .url
            .query_pairs()
            .find(|(k, _)| k == "team_id")
            .map(|(_, v)| v.into_owned());
        assert_eq!(query.as_deref(), expected);
    }
}

#[tokio::test]
async fn members_moves_and_credentials_use_their_routes() {
    let (client, server) = mock(
        json!({"team":team(),"credentials":[{"user_id":"user","api_key":false,"oauth_grants":[]}]}),
    );
    let added = client
        .with_auth(key())
        .teams("acc")
        .add_members("team", ["user"])
        .await
        .unwrap();
    assert_eq!(added.credentials[0].user_id.as_deref(), Some("user"));
    let request = sent(
        server.join().unwrap(),
        "POST",
        "/v1/accounts/acc/teams/team/members",
    );
    assert_eq!(request.body, json!({"user_ids":["user"]}));

    let (client, server) = mock(team());
    client
        .with_auth(key())
        .teams("acc")
        .remove_member("team", "user")
        .await
        .unwrap();
    sent(
        server.join().unwrap(),
        "DELETE",
        "/v1/accounts/acc/teams/team/members/user",
    );

    let (client, server) = mock(json!({"documents":3,"envelopes":1,"templates":2}));
    let moved = client
        .with_auth(key())
        .teams("acc")
        .move_contents("team", None)
        .await
        .unwrap();
    assert_eq!(
        (moved.documents, moved.envelopes, moved.templates),
        (3, 1, 2)
    );
    let request = sent(
        server.join().unwrap(),
        "PUT",
        "/v1/accounts/acc/teams/team/move",
    );
    assert_eq!(request.body, json!({"team_id":null}));

    let (client, server) = mock(grants());
    let reach = client
        .with_auth(key())
        .teams("acc")
        .member_credentials("user")
        .await
        .unwrap();
    assert!(reach.api_key && !reach.oauth_grants[0].workspace_wide);
    sent(
        server.join().unwrap(),
        "GET",
        "/v1/accounts/acc/members/user/credentials",
    );

    let (client, server) = mock(grants());
    let body = MemberCredentialsBody::new().oauth_grant("grant", true);
    client
        .with_auth(key())
        .teams("acc")
        .set_member_credentials("user", &body)
        .await
        .unwrap();
    let request = sent(
        server.join().unwrap(),
        "PUT",
        "/v1/accounts/acc/members/user/credentials",
    );
    assert_eq!(request.body, json!({"oauth_grants":{"grant":true}}));
}

#[tokio::test]
async fn documents_and_envelopes_move_between_teams_with_workspace_credentials() {
    let (client, server) = mock(
        json!({"id":"document","name":"Contract.pdf","status":"metadata_ready","team_id":"team"}),
    );
    let document = client
        .with_auth(key())
        .documents()
        .move_to_team("document", Some("team"))
        .await
        .unwrap();
    assert_eq!(document.team_id.as_deref(), Some("team"));
    let request = sent(server.join().unwrap(), "PUT", "/v1/documents/document/team");
    assert_eq!(request.body, json!({"team_id":"team"}));

    let (client, server) = mock(
        json!({"id":"envelope","name":"Contracts","team_id":null,"message":null,"documents":[],"counts":null,"created_at":"2026-12-01T12:00:00Z"}),
    );
    let envelope = client
        .with_auth(key())
        .envelopes("acc")
        .move_to_team("envelope", None)
        .await
        .unwrap();
    assert_eq!(envelope.team_id, None);
    let request = sent(
        server.join().unwrap(),
        "PUT",
        "/v1/accounts/acc/envelopes/envelope/team",
    );
    assert_eq!(request.body, json!({"team_id":null}));

    for destination in [Some("team"), None] {
        let (client, server) =
            mock(json!({"id":"template","name":"Contract","status":"Ready","team_id":destination}));
        let template = client
            .with_auth(key())
            .templates("acc")
            .move_to_team("template", destination)
            .await
            .unwrap();
        assert_eq!(template.team_id.as_deref(), destination);
        let request = sent(
            server.join().unwrap(),
            "PUT",
            "/v1/accounts/acc/templates/template/team",
        );
        assert_eq!(request.body, json!({"team_id":destination}));
    }

    let signer = validation_client().with_auth(Auth::AccessCode("code".into()));
    let refused = signer.templates("acc").move_to_team("template", None).await;
    assert!(matches!(refused, Err(Error::Config(_))));
    let refused = signer.documents().move_to_team("document", None).await;
    assert!(matches!(refused, Err(Error::Config(_))));
    let refused = signer.envelopes("acc").move_to_team("envelope", None).await;
    assert!(matches!(refused, Err(Error::Config(_))));
}

#[tokio::test]
async fn an_empty_team_id_or_a_nameless_team_is_refused_before_sending() {
    // The API reads an empty destination as "no team", which would widen who sees the contents.
    let client = validation_client().with_auth(key());
    let teams = client.teams("acc");
    let refusals = [
        client
            .templates("acc")
            .move_to_team("template", Some(""))
            .await
            .err(),
        teams.create(&TeamBody::default()).await.err(),
        teams.create(&TeamBody::new("")).await.err(),
        teams.delete_moving_contents("team", Some("")).await.err(),
        teams.move_contents("team", Some("")).await.err(),
        client
            .documents()
            .move_to_team("document", Some(""))
            .await
            .err(),
        client
            .envelopes("acc")
            .move_to_team("envelope", Some(""))
            .await
            .err(),
    ];
    for refusal in refusals {
        assert!(matches!(refusal, Some(Error::Config(_))), "{refusal:?}");
    }
}

#[tokio::test]
async fn creation_requests_carry_an_optional_team() {
    let (client, server) = mock(json!({"id":"document","name":"Contract.pdf","status":"uploaded"}));
    let upload =
        UploadDocumentRequest::from_bytes("contract.pdf", b"%PDF".to_vec()).team_id("team");
    client
        .with_auth(key())
        .documents()
        .upload("acc", upload)
        .await
        .unwrap();
    let request = sent(server.join().unwrap(), "POST", "/v1/accounts/acc/documents");
    let form = request.body.as_str().unwrap();
    assert!(form.contains("name=\"team_id\"\r\n\r\nteam\r\n"));
    assert!(form.contains("name=\"file\"; filename=\"contract.pdf\""));

    let (client, server) = mock(json!({"id":"document","name":"Contract.pdf","status":"uploaded"}));
    let body = assinafy::resources::CreateDocumentFromTemplateBody {
        signers: vec![assinafy::resources::TemplateDocumentSigner::existing(
            "role", "signer",
        )],
        ..Default::default()
    };
    client
        .with_auth(key())
        .templates("acc")
        .create_document_with_options(
            "template",
            &body,
            &TemplateDocumentOptions::default().team_id("team"),
        )
        .await
        .unwrap();
    let request = sent(
        server.join().unwrap(),
        "POST",
        "/v1/accounts/acc/templates/template/documents",
    );
    assert_eq!(request.body["team_id"], "team");
}

#[tokio::test]
async fn account_identity_reads_nulls_and_sends_partial_updates() {
    let empty = json!({"id":null,"taxpayer_id":null,"name":null,"phone_number":null,"email":null,"municipal_inscription":null,"state_inscription":null,"company":null,"address":{"line1":null,"line2":null,"house_number":null,"neighborhood":null,"city":null,"state":null,"postal_code":null},"created_at":null,"updated_at":null});
    let (client, server) = mock(empty);
    let identity = client
        .with_auth(key())
        .account("acc")
        .identity()
        .await
        .unwrap();
    assert!(identity.taxpayer_id.is_none() && identity.address.line1.is_none());
    sent(server.join().unwrap(), "GET", "/v1/accounts/acc/customer");

    let (client, server) = mock(json!({"name":"Maria Silva"}));
    let body = UpdateAccountIdentityBody::new()
        .name("Maria Silva")
        .address(
            AccountAddress::default()
                .line1("Rua Exemplo")
                .house_number("100")
                .neighborhood("Centro")
                .postal_code("01000-000")
                .city("São Paulo"),
        );
    client
        .with_auth(key())
        .account("acc")
        .update_identity(&body)
        .await
        .unwrap();
    let request = sent(server.join().unwrap(), "PUT", "/v1/accounts/acc/customer");
    assert_eq!(
        request.body,
        json!({"name":"Maria Silva","address":{"line1":"Rua Exemplo","house_number":"100","neighborhood":"Centro","city":"São Paulo","postal_code":"01000-000"}})
    );
}

#[tokio::test]
async fn signer_language_uses_only_the_access_code() {
    let (client, server) = mock(json!({"language":"en"}));
    let saved = client
        .with_auth(Auth::AccessCode("sentinel-code".into()))
        .signer_self()
        .set_language("en-US")
        .await
        .unwrap();
    assert_eq!(saved, "en");
    let request = server.join().unwrap();
    assert_eq!(
        (request.method.as_str(), request.url.path()),
        ("PUT", "/v1/signers/language")
    );
    assert!(
        request
            .url
            .query_pairs()
            .any(|(k, v)| k == "signer-access-code" && v == "sentinel-code")
    );
    assert!(!request.headers.contains_key("x-api-key"));
    assert_eq!(request.body, json!({"language":"en-US"}));

    let workspace = validation_client().with_auth(key());
    assert!(matches!(
        workspace.signer_self().set_language("en").await,
        Err(Error::Config(_))
    ));
}
