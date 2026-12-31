# assinafy — SDK Rust

*Português · [Read in English](README.en.md)*

[![Crate](https://img.shields.io/crates/v/assinafy.svg)](https://crates.io/crates/assinafy)
[![Docs](https://docs.rs/assinafy/badge.svg)](https://docs.rs/assinafy)

Cliente Rust assíncrono para a [API Assinafy](https://api.assinafy.com.br/v1/docs). Integrações usam chave de API ou OAuth. Login interativo e gerenciamento de senhas ficam fora do SDK. Consulte as rotas, exemplos de requisição e resposta e modelos tipados no [docs.rs](https://docs.rs/assinafy).

## Instalação

Suporta Rust 1.86+ e edition 2024. Rust não possui canal LTS; o CI testa o MSRV e o stable atual. HTTPS usa TLS 1.2 ou superior.

```toml
[dependencies]
assinafy = "3.21"
tokio = { version = "1", features = ["macros", "rt-multi-thread", "time"] }
```

A feature padrão é `rustls-tls`; use `default-features = false, features = ["native-tls"]` para a pilha TLS do sistema operacional.

## Início rápido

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

Crie um único `Client` clonável e use seus recursos: `accounts_api`, `account`, `users`, `signers`, `signer_self`, `documents`, `envelopes`, `scheduled_sends`, `embedded_signing`, `assignments`, `contracts`, `teams`, `tags`, `fields`, `templates`, `webhooks`, `activities`, `public` e `oauth`. As chamadas retornam `assinafy::Result<T>` e extraem o `data` do envelope `{status,message,data}`; metadados e tokens OAuth são planos.

## Autenticação e ambientes

- `Auth::ApiKey` / `ClientBuilder::api_key`: `X-Api-Key`, para integrações servidor-servidor.
- `Auth::Bearer`: token de usuário ou OAuth em `Authorization`.
- `Auth::AccessToken`: formato legado `?access-token=`.
- `Auth::AccessCode`: somente rotas do signatário, como `?signer-access-code=`. Fornecido pelo fluxo de assinatura, incluindo a troca da sessão incorporada hospedada.

Produção é o padrão; `BaseUrl::custom(...)` seleciona outra URL base da API. URLs personalizadas fora de loopback devem ser HTTPS e não podem conter credenciais, query ou fragmento. Segredos e URLs privadas de download/captura são ocultados em `Debug`.

## OAuth 2.1 com PKCE

Cadastre um callback HTTPS exato em Configurações → Aplicações OAuth. Clientes Public não têm segredo; servidores protegidos usam Confidential e adicionam `.client_secret(...)`. Peça somente os escopos necessários; `accounts_api().list()` identifica a conta sem nenhum. Acrescente `account:read` para os detalhes dela, `openid` para userinfo e `offline_access` apenas quando precisar de refresh.

1. Leia `oauth().protected_resource_metadata()` e depois `authorization_server_metadata(...)`.
2. Gere novos `PkceChallenge`, state e nonce OIDC opcional; guarde-os na sessão inicial para uma tentativa.
3. Monte a URL com `AuthorizationRequest`; valide origem/caminho do callback, parâmetros duplicados, `state` e `iss` antes de tratar código ou erro.
4. Troque o código de uso único e validade de 60 segundos uma vez com `TokenRequest::authorization_code`. Clientes Confidential adicionam o segredo.
5. Valide qualquer ID token com uma biblioteca OIDC: assinatura/JWKS, emissor, audiência, expiração e nonce. O SDK não faz essa validação.
6. Use `Auth::Bearer`, chame `accounts_api().list()` e persista o único ID de conta, tokens criptografados, expiração e escopos retornados.
7. Serialize refreshes por conexão. Cada refresh rotaciona o token por mais 30 dias; salve atomicamente o novo refresh token antes de usar o access token. Nunca repita um refresh incerto nem reutilize token aposentado.
8. Revogue o refresh token atual uma vez com `RevokeRequest` antes de excluir a conexão.

Token e revogação usam form encoding, não seguem redirects e são enviados uma vez. `offline_access` não volta no `scope` concedido.

## Fluxo completo de documento e assinatura

1. Crie ou reutilize signatários com `signers(account).create(...)`; informe o contato do canal escolhido e `government_id` quando necessário. Para corrigir um contato e encerrar os links já enviados a ele, faça a própria alteração com `update_cancelling_previous_links(...)` e reenvie. Quem já assinou mantém o link.
2. Envie PDF, DOC, DOCX ou ODT (≤25 MB, ≤2000 páginas) com `documents().upload(...)` ou instancie template com IDs existentes ou contatos inline por email/nome.
3. Salve os IDs e consulte `documents().get(...)` com prazo limite. Para uploads, aguarde `metadata_ready`. No envio por template, a API cria a solicitação de assinatura em segundo plano. Pule as etapas 4 e 5, aguarde `pending_signature` e interrompa o fluxo se receber `failed`.
4. Adicione tags por **nome**. Escolha `Virtual` ou posicione pelo menos um campo por signatário em `Collect`. Reserve uma etapa exclusiva para cada signatário com certificado digital. Chame `assignments().estimate_cost_with_options(...)` e confira `has_sufficient_resources` e `total_credits`.
5. No envio imediato, salve uma chave única e defina `AssignmentCreateOptions::default().idempotency_key(chave)` antes de chamar `create_with_options(...)`. Salve o ID da solicitação. Se a resposta se perder, repetir a chave no mesmo documento recupera a solicitação sem nova cobrança ou convite. Com OAuth, essa proteção exige `documents:read`. Sem a permissão ou a chave, consulte o documento antes de outro envio.
6. A API envia os convites. O link do email abre a página de reenvio. Signatários incorporados ou avisados apenas por WhatsApp ficam sem link na resposta. Com o código de acesso do participante, confirme os dados da assinatura virtual com `confirm_data_only(...)` e registre o aceite dos termos com `accept_terms_with_result()`. Para OTP por email ou WhatsApp, use `verify(&VerifyCodeBody::new(codigo))`. Siga o papel do participante verificado. Na assinatura virtual, chame `sign(document_id, assignment_id, [])`.
7. Aguarde um webhook verificado ou consulte o documento com prazo limite. Quando o estado for `certificated`, use `documents().download_artifact(...)` com `ArtifactName::Certificated`, `Pades`, `CertificatePage` ou `Bundle`.
8. Para interromper uma solicitação pendente de assinatura ou de revisão de identidade, `documents().cancel(...)` move o documento para `rejected_by_user`, notifica os envolvidos e o mantém; `delete(...)` cancela e remove. Use `delete_if_unassigned(...)` como proteção atômica contra assignments. Cancele documentos de envelope pelo envelope.

Pares permitidos de verificação/notificação:

| Verificação | Notificação | Observação |
| --- | --- | --- |
| `Email` | `Email` | OTP gratuito; padrão. |
| `Whatsapp` | `Whatsapp` | OTP; notificação depende do plano e tem custo. |
| `DigitalCertificate` | `Email` ou `Whatsapp` | Certificado ICP-Brasil A1/A3 do signatário; somente virtual; produz PAdES. |
| `VerificationMethod::id_document_face_match_basic()` | `Email` ou `Whatsapp` | Captura hospedada de documento/face com consentimento explícito. |

Escolha um canal de notificação. Se omitir os dois métodos, a API usa email. Se informar um deles, a API deduz o outro. Certificados exigem assinatura virtual e uma etapa exclusiva. A biometria exige CPF válido e consentimento explícito.

Para exigir uma imagem na assinatura virtual, use `.require_signature_image(true)` em `AssignmentCreateOptions`, `TemplateDocumentOptions` ou na criação do envelope. A opção vale também para solicitações e envelopes agendados. Consulte `signer_self().me().await?.has_signature`. Em caso de `SignatureMissing`, peça ao signatário que envie a imagem com `upload_signature(SignerType::Signature, "image/png", bytes)`. Quem usa certificado digital está dispensado.

Em planos pagos, `.hide_signers(true)` nas mesmas três opções impede que os signatários vejam uns aos outros. O remetente continua identificado. Acrescente `.hide_signer_count(true)` para ocultar quantos são. Signatários com certificado digital não podem participar.

### Aprovação, transferência e substituição

Em planos pagos, adicione aprovadores com `AssignmentCreateOptions::default().approver(id, VerificationMethod::Email)`. Use contatos distintos e verificação por Email ou Whatsapp. Mantenha pelo menos um signatário. Todos os aprovadores precisam aprovar antes da primeira assinatura. Uma recusa interrompe o processo.

Após a verificação, consulte `signer_self().workflow()`. Quem recebe `ParticipantRole::Approver` analisa o documento e escolhe `approve(None)` ou `decline(document, assignment, reason)`. Passe `Some(true)` somente após a rolagem até o fim. Quem recebe `ParticipantRole::Signer` assina ou, se houver `handoff`, pode transferir uma vez com `handoff(&body)` e um `HandoffBody`. Ative a transferência nas opções da solicitação ou do envelope com `.allow_handoff(true)`. Aplicam-se os preços dos canais originais e os links pendentes antigos expiram.

Para substituir um signatário pendente como remetente, chame `assignments().replacement_preview(document, current)`. Confira os contatos, a ordem dos documentos e os créditos. Passe um `ReplaceSignerBody` com o novo contato e o motivo a `replace_signer`. Em caso de 409, consulte novamente a prévia ou o fluxo e peça nova confirmação.

### Qualificações e rolagem

Inclua o contato uma única vez no corpo da solicitação. Para assinar em duas qualificações, use `AssignmentCreateOptions::default().sign_in_two_capacities(id, SignerCapacity::Party, SignerCapacity::Witness, [])`. Em `Collect`, substitua `[]` por uma qualificação por campo desse contato, na ordem das entradas e dos campos. Use ambas as qualificações. Passe as mesmas opções na estimativa e no envio. Um convite e uma verificação cobrem as duas linhas do certificado.

Para exigir a rolagem até o fim, defina `.require_scroll_to_end(true)` nas opções de criação ou agendamento. O cliente do signatário consulta `signable_document_with_expand(None, Some("require_scroll_to_end"), None)`. Quando exigido, aguarde o signatário rolar até o fim e use `sign_after_scroll(document_id, assignment_id, items)` ou `sign_multiple_after_scroll(&batch)` após a rolagem de todos os documentos exigidos. A página declara a rolagem. Nunca envie essa declaração automaticamente ao receber `ScrollToEndRequired`.

### Campos para coleta

Consulte os IDs em `fields(account).list().include_standard(true).send()`. Crie uma caixa de seleção com `CreateFieldBody::new("checkbox", nome)`. Para escolha única, passe `CreateFieldBody::new("choice", nome)` e `ChoiceFieldOptions::default().choices(["Mensal", "Anual"]).display(Some(ChoiceDisplay::Radio))` para `create_with_options`. Na atualização, omita a apresentação para mantê-la ou use `.display(None)` para voltar ao menu.

Posicione campos com `AssignmentEntry` e `AssignmentField` em pixels da página a 150 DPI. Cada signatário precisa das imagens de assinatura e rubrica enviadas por `upload_signature`. Leia as opções oferecidas em cada item. Para renomear um campo ou mudar sua obrigatoriedade em um único envio, use `.override_field(entrada, campo, PlacedFieldOverride::default().name("Cargo").required(false))` nas opções da solicitação. Em envelopes, informe antes o índice do documento. Alterações nas opções da definição valem para envios futuros. Após validar os valores, chame `signer_self().sign_with_values(...)` com itens criados por `SignDocumentItem::with_value` e `SignValue::{Text, Checkbox, Number, Empty}`. Caixas obrigatórias exigem `true`. Omita os campos de somente leitura.

Use `tags(account).expand("in_use,documents_count,templates_count,default_for_templates_count")` para consultar o uso de tags. Os dois primeiros campos exigem acesso a todas as equipes. Consulte `account(id).get_with_signing_features()` para saber se a conta oferece Equipes e quais métodos de assinatura estão disponíveis.

### Conclusão biométrica e por certificado

O cliente do signatário deve carregar somente `Auth::AccessCode`. Para biometria, leia `signer_self().identity_verification()`, chame `start_identity_verification(true)` apenas após consentimento explícito e quando `can_start`, e abra a URL bearer retornada sem alterá-la—incluindo o fragmento. Nunca registre essa URL nem a persista no browser. Consulte com prazo: `Expired` pode reiniciar; `Declined` ou `Abandoned` exige novo documento e assignment.

`InReview` permite assinar, mas segura a certificação. A conta lê `assignments().identity_verification(...)`, baixa somente as evidências nomeadas e envia uma `IdentityReviewDecision` explícita. Aprovação libera a certificação após todas as assinaturas; rejeição cancela o documento. Imagens desaparecem após a revisão.

A conclusão A1/A3 exige o certificado do próprio signatário e a extensão Web PKI. O handshake start/complete fica fora do contrato OpenAPI publicado e deste SDK de servidor; o SDK configura, estima, cria e acompanha assignments por certificado e baixa seu artefato PAdES.

## Acesso e retenção de documentos

Com o código do signatário, consulte `is_readable` em `signer_self().list_documents(signer).send()`. Se for falso, oriente o signatário a abrir o link do próprio documento. Na busca, use `SearchDocumentsRequest::new("").expand_awaiting_certification()`. O valor verdadeiro indica que todos assinaram e a certificação ainda não começou.

Em planos compatíveis, o proprietário consulta `account(id).document_retention()` e define o prazo com `set_document_retention(Some("P12M"))`. O prazo vale também para documentos já finalizados. Os proprietários recebem um aviso sete dias antes da ocultação. Consulte `documents().retention(doc)` e use `documents().keep(doc)` para isentar o documento permanentemente.

**Desativar a retenção com `None` mantém a exclusão programada dos documentos já ocultos.** Em qualquer plano, o proprietário pode percorrer as páginas de `account(id).hidden_documents(Some(1), Some(20))` e chamar `restore_hidden_document(doc)` antes do início da exclusão, em geral 30 dias após a ocultação. A restauração também isenta o documento. Após a exclusão, a verificação por hash pode confirmar a autenticidade com `erased_at` preenchido. Os arquivos não estão mais disponíveis.

## Templates, contratos e webhooks

A criação por template aceita IDs existentes ou contatos inline com `TemplateDocumentSigner::from_email(role, email, name)`. `estimate_cost` projeta apenas campos de preço. Use `TemplateDocumentOptions::default().sign_as(role_id, capacity)` com `estimate_cost_with_options` e `create_document_with_options`. CRUD e download de página de templates continuam disponíveis pelos métodos de compatibilidade.

`contracts(account)` cobre listar, ler/atualizar, família relacionada, renovar e encerrar. Campos anuláveis diferenciam omitido/valor/JSON `null`; envie o último `updated_at` para concorrência otimista. Valores do contrato devem ser finitos; use `clear_value()` para enviar null. Configure ao menos um campo na atualização. Nunca repita writes automaticamente; o acesso depende das permissões e da disponibilidade da assinatura da conta.

Para webhooks assinados, crie endpoint com `signing_enabled(true)`, criptografe o `secret` retornado uma única vez e verifique o corpo **bruto** antes de parsear com `verify_webhook_signature`. Armazene os IDs de webhook processados, ignore os repetidos e mesmo assim responda com `2xx`. Apps OAuth não podem ler um segredo existente, mas podem rotacioná-lo com `webhooks:write`. `rotate_endpoint_secret_with_overlap(id, true)` mantém a chave anterior por 24 horas; armazene a nova chave antes de trocar a verificação.

## Envelopes, assinatura incorporada e notificações

Use `envelopes(account)` para estimar e enviar até 20 documentos preparados em um convite por signatário, depois ler, renomear, cancelar, adicionar/remover documentos, reenviar lembretes, consultar atividades ou baixar o ZIP. Cada documento indica seus signatários e campos virtual/collect. Certificado e biometria continuam disponíveis. Persista IDs e use `Idempotency-Key` da criação ao retomar a mesma requisição.

Para definir uma qualificação em todo o envelope, monte `let request = envelopes.create(body).sign_as(id, capacity);` e consulte `request.estimate_cost().await?`. Em seguida, use `request.send()` ou `request.schedule(send_at)`. A chave de idempotência vale apenas para o envio imediato.

Use `max_total_credits` em solicitações, templates ou envelopes para limitar o gasto. A recusa `CreditCeilingExceeded` não cria nem cobra nada. A criação por template ou envelope também aceita chave de idempotência, assim como uploads (`UploadDocumentRequest::idempotency_key`), signatários, tags, equipes e campos (`create_with_idempotency_key`) e contas (`create_with_options`). Com OAuth, a chave só protege a repetição se o token tiver o escopo `read` do recurso. Agendamentos não aceitam chaves.

Para assinatura incorporada, configure origens exatas com `embedded_signing()`, marque o signatário de assignment/template como embedded, crie uma sessão curta e carregue sua URL no iframe. A troca é de uso único, inclusive em falha: nunca a repita. Mantenha URL e código de acesso privados; signatários embedded continuam recebendo o convite normal. Iframes aceitam verificação Email/Whatsapp; biometria e certificado usam o fluxo de assinatura hospedado.

Use `UpdateNotificationPreferencesBody::new().signer_email_failed(true)` com `users().update_notification_preferences(...)` para receber emails de falha na entrega. Proprietários controlam esses alertas na conta com `UpdateNotificationPolicyEvents::new().signer_email_failed(true)`. As preferências de push são independentes. Ao receber `signature_request_delivery_failed`, consulte o motivo em `notification_history(document)`.

Use `.plan_limit_near(true).plan_limit_reached(true)` nas preferências de email para alertas do plano gratuito. Signatários podem consultar `theme()`, baixar o logo com `download_logo()` e pedir uma cópia certificada. Renove links expirados pela operação de reenvio.

## Envios agendados, qualificação e observadores

Use `assignments().schedule(document, body, options, send_at)` ou `envelopes(account).schedule(body, send_at)` para enviar entre uma hora e 90 dias depois. Novos agendamentos exigem plano pago ativo ou contrato. Expirações devem ocorrer pelo menos duas horas após o envio agendado. A criação guarda a requisição sem cobrar; a execução verifica permissões, preços e saldos atuais. Guarde o ID retornado, liste por `scheduled_sends(account)` e use `cancel(id)` ou `send_now(id)` enquanto pendente. Agendamento não aceita chave de idempotência; nunca repita criação incerta. Uma recusa de envio imediato mantém o agendamento pendente.

Use `AssignmentCreateOptions::default().sign_as(signer, SignerCapacity::Witness)` para qualificação na página de certificação, passe as mesmas opções a `estimate_cost_with_options` e consulte `documents().signer_capacities(document)`. `set_watchers(document, ids)` substitui até dez contatos com email; uma lista vazia remove todos. Observadores recebem emails de resultado sem anexos e exigem credenciais da conta que não sejam OAuth. `notification_history(document)` inclui datas de entrega/abertura; `envelopes(account).estimate_resend_cost(envelope, signer)` estima um lembrete sem enviá-lo.

Use `AssignmentCreateOptions::default().reminder(ReminderFrequency::Daily)` para lembretes automáticos por email na criação ou no agendamento de assignments. Na criação de envelope, use `.create(body).reminder(frequency).send()`; estimativas e agendamentos de envelopes usam os métodos `*_with_reminder`. Lembretes automáticos exigem plano pago, valem apenas para signatários notificados por email, saem em dias úteis e param após cinco por signatário. O signatário pode chamar `signer_self().stop_reminders()` com seu código de acesso; avisos manuais e de prazo continuam.

## Equipes, identidade da conta e idioma

Em planos com Equipes, `teams(account)` lista, cria (`TeamBody::new(nome)`, visibilidade `team` ou `sender`), altera e exclui equipes, adiciona ou remove membros e move tudo o que uma equipe guarda com `move_contents(team, destino)`; `None` envia `null` e deixa o conteúdo visível a toda a conta. `delete` responde `409` enquanto a equipe guarda documentos, envelopes ou templates; `delete_moving_contents` move antes de excluir. Arquive um documento novo com `UploadDocumentRequest::team_id` ou `TemplateDocumentOptions::team_id`, e mova documentos ou envelopes existentes com `documents().move_to_team` e `envelopes(account).move_to_team`. Proprietários consultam e ajustam o alcance da chave de API e das concessões OAuth de cada membro com `member_credentials` e `set_member_credentials`; aplicativos OAuth usam `teams:read`/`teams:write` e nunca alteram credenciais. Sem o recurso no plano, a API responde `403 PlanRestricted`.

Use `templates(account).move_to_team(template_id, Some(team_id))` com `templates:write`. Todos os membros da equipe veem o template. Novos documentos herdam a equipe do template. Os anteriores permanecem onde estavam. Apenas proprietários podem passar `None` para liberar o template para toda a conta.

Proprietários podem consultar `Account::require_mfa` e exigir autenticação em dois fatores no painel com `account(id).update_with_mfa(&UpdateAccountBody::new(), true)`. O proprietário precisa ativá-la primeiro no próprio perfil. Membros sem o segundo fator precisam ativá-lo para recuperar o acesso. Chaves de API e tokens OAuth de terceiros continuam funcionando. Com chave de API, use `users().me_with_accounts()` para obter o perfil e as contas. Use `account(id).upload_logo_with_result(...)` para consultar a versão, o tipo e a data do logo enviado. Defina ou limpe as cores da marca com `update_with_colors(&UpdateAccountBody::new(), &AccountColors::default().primary(Some("ff8800")))`.

O proprietário lê e salva a identidade da conta (CPF/CNPJ, nome, endereço e contato) com `account(id).identity()` e `update_identity(...)`; o primeiro envio exige nome, documento, telefone, email e endereço. O signatário escolhe o idioma da página e dos emails com `signer_self().set_language("en")`.

## Queries, erros e compatibilidade

Builders de lista expõem `search`, `sort`, filtros, `page` e `per_page` suportados. A lista de assignments e a busca leve de documentos aceitam `sort`. Resultados usam `Page<T>` com metadados de paginação e rate limit.

`Error::Api` preserva status HTTP, mensagem, `code()` de recusa e erros de campo, dados estruturados, `Retry-After`, headers de limite e códigos OAuth. Erros de decode informam categoria/local/tamanho, nunca o corpo. IDs de caminho não podem redirecionar a rota; redirects binários autenticados mantêm credenciais somente em HTTPS seguro e mesma origem.

Valores desconhecidos são preservados onde o modelo público oferece `Other`/`Unknown`.

## Validação

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo test --doc --all-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --locked
cargo build --all-targets --no-default-features --features native-tls --locked
```

Execute também os testes all-target/all-feature no Rust 1.86.

## Licença

[MIT](LICENSE)
