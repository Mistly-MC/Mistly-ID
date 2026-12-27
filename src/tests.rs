//  ███╗   ███╗██╗███████╗████████╗██╗     ██╗   ██╗
//  ████╗ ████║██║██╔════╝╚══██╔══╝██║     ╚██╗ ██╔╝
//  ██╔████╔██║██║███████╗   ██║   ██║      ╚████╔╝
//  ██║╚██╔╝██║██║╚════██║   ██║   ██║       ╚██╔╝
//  ██║ ╚═╝ ██║██║███████║   ██║   ███████╗   ██║
//  ╚═╝     ╚═╝╚═╝╚══════╝   ╚═╝   ╚══════╝   ╚═╝
//
//  Mistly ID · https://id.mistly.cc
//  Code : https://github.com/Mistly-MC/Mistly-ID
//  Discord : https://discord.mistly.cc
//  Contact : hi@mistly.cc
//  Misty License 1.0 : free to use, modify and share, not to sell (LICENSE.txt)
//
//! Le parcours complet du launcher, de bout en bout, sur le vrai routeur (sans réseau).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

use crate::stockage::Fournisseur;
use crate::{Etat, cle, config, debit, stockage};

const URL: &str = "https://id.example";
const PANEL: &str = "https://a0.example";
const MOT_DE_PASSE: &str = "un-mot-de-passe-long";
const RETOUR: &str = "http://127.0.0.1:53682/callback";
const VERIFIEUR: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const DEFI: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

pub fn etat() -> (Arc<Etat>, std::path::PathBuf) {
    let (stockage, dossier) = stockage::Stockage::temporaire();
    let config = config::Config {
        port: 0,
        url: URL.into(),
        dossier: dossier.clone(),
        site: "https://site.invalid".into(),
        google: None,
        discord: Some(config::Fournisseur {
            client_id: "cid".into(),
            secret: "s".into(),
        }),
        turnstile: None,
        admin: Some("x".repeat(40)),
        admins: Vec::new(),
        panel: PANEL.into(),
        chemin_panel: "secret-1234".into(),
        dev: false,
    };
    let cle = cle::Cle::depuis_graine(&cle::Cle::nouvelle_graine()).unwrap();
    (
        Arc::new(Etat {
            config,
            stockage,
            cle,
            http: crate::http(false),
            debit: debit::Debit::default(),
            profil: Default::default(),
            appels: Default::default(),
            panel: crate::panel::Panel::new(Some(MOT_DE_PASSE)),
        }),
        dossier,
    )
}

async fn envoyer(
    etat: &Arc<Etat>,
    req: Request<Body>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let res = crate::routes(etat.clone()).oneshot(req).await.unwrap();
    let statut = res.status();
    let entetes = res.headers().clone();
    let corps = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        statut,
        entetes,
        String::from_utf8_lossy(&corps).into_owned(),
    )
}

fn get(chemin: &str, cookie: Option<&str>) -> Request<Body> {
    let mut r = Request::get(chemin);
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::empty()).unwrap()
}

fn post(chemin: &str, corps: &str, cookie: Option<&str>, origine: Option<&str>) -> Request<Body> {
    let mut r =
        Request::post(chemin).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    if let Some(o) = origine {
        r = r.header(header::ORIGIN, o);
    }
    r.body(Body::from(corps.to_string())).unwrap()
}

fn lieu(h: &axum::http::HeaderMap) -> String {
    h.get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string()
}

fn parametre(url: &str, nom: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .find_map(|p| p.strip_prefix(&format!("{nom}=")).map(str::to_string))
}

#[tokio::test]
async fn parcours_du_launcher() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "42", "Alex", true)
        .unwrap();
    etat.stockage.ajouter_pseudo(&compte.id, "Alex_hl").unwrap();
    let session = etat.stockage.ouvrir_session(&compte.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");

    // 1. autorisation
    let url = format!(
        "/oauth/authorize?response_type=code&client_id=mistly-launcher&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256",
        crate::outils::encoder(RETOUR)
    );
    let (s, h, _) = envoyer(&etat, get(&url, None)).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let suite = lieu(&h);
    let demande = parametre(&suite, "demande").unwrap();
    // la page d'autorisation, avec ses en-têtes de sécurité
    let (s, h, page) = envoyer(&etat, get(&suite, Some(&cookie))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(page.contains("Mistly Launcher"));
    assert!(
        h.get("content-security-policy")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(h.get("cache-control").unwrap(), "no-store");
    assert_eq!(h.get("referrer-policy").unwrap(), "same-origin");

    // une autre origine ne peut pas autoriser à la place du joueur
    let corps = format!("csrf={csrf}&demande={demande}&accepter=1");
    let (s, _, _) = envoyer(
        &etat,
        post(
            "/oauth/decision",
            &corps,
            Some(&cookie),
            Some("https://evil.example"),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // ni sans le bon jeton anti-CSRF
    let faux = format!("csrf=faux&demande={demande}&accepter=1");
    let (s, _, _) = envoyer(
        &etat,
        post("/oauth/decision", &faux, Some(&cookie), Some(URL)),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // 2. le joueur accepte
    let (s, h, _) = envoyer(
        &etat,
        post("/oauth/decision", &corps, Some(&cookie), Some(URL)),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let retour = lieu(&h);
    assert!(retour.starts_with(RETOUR));
    assert_eq!(parametre(&retour, "state").unwrap(), "etat1234");
    let code = parametre(&retour, "code").unwrap();

    // 3. un mauvais vérificateur PKCE : refusé, et le code est perdu
    let corps = format!(
        "grant_type=authorization_code&client_id=mistly-launcher&code={code}&redirect_uri={}&code_verifier={}",
        crate::outils::encoder(RETOUR),
        "x".repeat(43)
    );
    let (s, _, _) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let corps = format!(
        "grant_type=authorization_code&client_id=mistly-launcher&code={code}&redirect_uri={}&code_verifier={VERIFIEUR}",
        crate::outils::encoder(RETOUR)
    );
    let (s, _, _) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // de nouveau, proprement
    let (_, h, _) = envoyer(&etat, get(&url, None)).await;
    let demande = parametre(&lieu(&h), "demande").unwrap();
    let corps = format!("csrf={csrf}&demande={demande}&accepter=1");
    let (_, h, _) = envoyer(
        &etat,
        post("/oauth/decision", &corps, Some(&cookie), Some(URL)),
    )
    .await;
    let code = parametre(&lieu(&h), "code").unwrap();
    let corps = format!(
        "grant_type=authorization_code&client_id=mistly-launcher&code={code}&redirect_uri={}&code_verifier={VERIFIEUR}",
        crate::outils::encoder(RETOUR)
    );
    let (s, _, json) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::OK, "{json}");
    let v: Value = serde_json::from_str(&json).unwrap();
    let acces = v["access_token"].as_str().unwrap().to_string();
    let r1 = v["refresh_token"].as_str().unwrap().to_string();

    // le jeton d'accès : vérifiable avec la clé publique seule, avec le pseudo hors ligne
    let publique = base64::Engine::decode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        etat.cle.publique(),
    )
    .unwrap();
    let r = crate::cle::verifier(&publique, &acces, crate::outils::maintenant()).unwrap();
    assert_eq!(r["sub"], compte.id.as_str());
    assert_eq!(r["aud"], "mistly");
    assert_eq!(r["iss"], URL);
    assert_eq!(r["mc"][0]["name"], "Alex_hl");
    assert_eq!(
        r["mc"][0]["uuid"],
        crate::outils::uuid_hors_ligne("Alex_hl")
    );

    // /api/me
    let req = Request::get("/api/me")
        .header(header::AUTHORIZATION, format!("Bearer {acces}"))
        .body(Body::empty())
        .unwrap();
    let (s, _, json) = envoyer(&etat, req).await;
    assert_eq!(s, StatusCode::OK);
    assert!(json.contains("Alex_hl"));

    // 4. rotation : r1 → r2 ; r1 rejoué → toute la connexion révoquée
    let corps = format!("grant_type=refresh_token&client_id=mistly-launcher&refresh_token={r1}");
    let (s, _, json) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::OK);
    let r2 = serde_json::from_str::<Value>(&json).unwrap()["refresh_token"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, _, _) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let corps = format!("grant_type=refresh_token&client_id=mistly-launcher&refresh_token={r2}");
    let (s, _, _) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // 5. banni : le jeton d'accès ne sert plus à rien ici
    etat.stockage.bannir(&compte.id, "test").unwrap();
    let req = Request::get("/api/me")
        .header(header::AUTHORIZATION, format!("Bearer {acces}"))
        .body(Body::empty())
        .unwrap();
    let (s, _, _) = envoyer(&etat, req).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn demandes_invalides_sans_redirection() {
    let (etat, dossier) = etat();
    for url in [
        format!(
            "/oauth/authorize?response_type=code&client_id=inconnu&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256",
            crate::outils::encoder(RETOUR)
        ),
        format!(
            "/oauth/authorize?response_type=code&client_id=mistly-launcher&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256",
            crate::outils::encoder("https://evil.example/cb")
        ),
        format!(
            "/oauth/authorize?response_type=code&client_id=mistly-launcher&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=plain",
            crate::outils::encoder(RETOUR)
        ),
        format!(
            "/oauth/authorize?response_type=token&client_id=mistly-launcher&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256",
            crate::outils::encoder(RETOUR)
        ),
    ] {
        let (s, h, _) = envoyer(&etat, get(&url, None)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{url}");
        assert!(h.get(header::LOCATION).is_none());
    }
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn formulaires_du_compte_proteges() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "7", "Sam", true)
        .unwrap();
    let session = etat.stockage.ouvrir_session(&compte.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    // suppression : sans Origin, depuis une autre origine, ou sans le jeton : refusée
    let corps = format!("csrf={csrf}&confirmation=DELETE");
    for (origine, c) in [
        (None, corps.as_str()),
        (Some("https://evil.example"), corps.as_str()),
        (Some(URL), "csrf=x&confirmation=DELETE"),
    ] {
        let (s, _, _) = envoyer(&etat, post("/account/delete", c, Some(&cookie), origine)).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    assert!(etat.stockage.compte(&compte.id).is_some());
    etat.stockage.finir_intro(&compte.id);
    // la page du compte n'est pas servie sans session
    let (_, _, page) = envoyer(&etat, get("/", None)).await;
    assert!(!page.contains(&compte.id));
    let (_, _, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert!(page.contains(&compte.id));
    // l'export ne donne que ses propres données, et rien sans session
    let (s, h, _) = envoyer(&etat, get("/account/export", None)).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(lieu(&h), "/");
    // supprimée pour de bon
    let (s, _, _) = envoyer(
        &etat,
        post("/account/delete", &corps, Some(&cookie), Some(URL)),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(etat.stockage.compte(&compte.id).is_none());
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn administration() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "9", "Kim", true)
        .unwrap();
    let req = |jeton: &str| {
        Request::get(format!("/admin/api/account?id={}", compte.id))
            .header(header::AUTHORIZATION, format!("Bearer {jeton}"))
            .body(Body::empty())
            .unwrap()
    };
    let (s, _, _) = envoyer(&etat, req(&"x".repeat(40))).await;
    assert_eq!(s, StatusCode::OK);
    // 5 échecs, puis plus rien, même avec le bon jeton
    for _ in 0..5 {
        let (s, _, _) = envoyer(&etat, req("mauvais")).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, _, _) = envoyer(&etat, req(&"x".repeat(40))).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn chercher_un_joueur_par_son_nom() {
    let (etat, dossier) = etat();
    let (compte, _) = etat.stockage.connexion(Fournisseur::Discord, "7", "Lou", true).unwrap();
    // sans compte Minecraft : trouvé, sans compte à ajouter
    let (s, h, corps) = envoyer(&etat, get("/api/users/@LOU", None)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), "no-store");
    let v: serde_json::Value = serde_json::from_str(&corps).unwrap();
    assert_eq!(v["username"], "lou");
    assert!(v["minecraft"].is_null());
    // un pseudo hors ligne : son UUID hors ligne
    etat.stockage.ajouter_pseudo(&compte.id, "Lou_hl").unwrap();
    let (_, _, corps) = envoyer(&etat, get("/api/users/lou", None)).await;
    let v: serde_json::Value = serde_json::from_str(&corps).unwrap();
    assert_eq!(v["minecraft"]["name"], "Lou_hl");
    assert_eq!(v["minecraft"]["premium"], false);
    assert_eq!(v["minecraft"]["uuid"], crate::outils::uuid_hors_ligne("Lou_hl"));
    // rien d'autre ne sort du compte
    assert!(!corps.contains(&compte.id) && !corps.contains("discord"));
    // nom inconnu ou invalide
    let (s, _, _) = envoyer(&etat, get("/api/users/personne", None)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = envoyer(&etat, get("/api/users/a%20b", None)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn profil_et_nom_d_utilisateur() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "9", "Kim", true)
        .unwrap();
    etat.stockage.ajouter_pseudo(&compte.id, "Kim_hl").unwrap();
    etat.stockage.finir_intro(&compte.id);
    let session = etat.stockage.ouvrir_session(&compte.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    // la page du compte s'affiche même si mistly.cc ne répond pas (cosmétiques indisponibles)
    let (s, _, html) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("@kim") && html.contains("Kim_hl"));
    // services connectés : le launcher, avec le nombre d'appareils, et le message après sa connexion
    etat.stockage.emettre(&compte.id, "mistly-launcher", None);
    let (_, _, html) = envoyer(&etat, get("/?msg=launcher", Some(&cookie))).await;
    assert!(html.contains("Mistly Launcher") && html.contains("1 device"));
    // nom d'utilisateur : formulaire protégé, puis changé
    let (s, _, _) = envoyer(
        &etat,
        post(
            "/account/username",
            &format!("csrf={csrf}&utilisateur=kim.dev"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, h, _) = envoyer(
        &etat,
        post(
            "/account/username",
            &format!("csrf={csrf}&utilisateur=kim.dev"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(lieu(&h), "/?msg=username_changed");
    let (_, h, _) = envoyer(
        &etat,
        post(
            "/account/username",
            &format!("csrf={csrf}&utilisateur=autre_nom"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(lieu(&h), "/?msg=username_soon");
    // skin : seulement les pseudos de ce compte, seulement connecté
    let (s, _, _) = envoyer(&etat, get("/account/skin/Notch", Some(&cookie))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = envoyer(&etat, get("/account/skin/Kim_hl", None)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // preuve premium : le défi est lié au compte et ne sert qu'une fois
    let acces = crate::oauth::jeton_acces(&etat, &compte, "mistly-launcher");
    let api = |chemin: &str, corps: &str| {
        Request::post(chemin)
            .header(header::AUTHORIZATION, format!("Bearer {acces}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(corps.to_string()))
            .unwrap()
    };
    let (s, _, json) = envoyer(&etat, api("/api/minecraft/premium/challenge", "")).await;
    assert_eq!(s, StatusCode::OK);
    let defi = serde_json::from_str::<Value>(&json).unwrap()["serverId"]
        .as_str()
        .unwrap()
        .to_string();
    let (s, _, _) = envoyer(
        &etat,
        api(
            "/api/minecraft/premium",
            r#"{"name":"Kim","serverId":"faux"}"#,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = envoyer(
        &etat,
        api(
            "/api/minecraft/premium",
            &format!(r#"{{"name":"bad name","serverId":"{defi}"}}"#),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // sans jeton
    let req = Request::post("/api/minecraft/premium/challenge")
        .body(Body::empty())
        .unwrap();
    let (s, _, _) = envoyer(&etat, req).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn introduction_puis_synchronisation() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "77", "Nova", true)
        .unwrap();
    let session = etat.stockage.ouvrir_session(&compte.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    // premier passage : l'introduction, pas encore le profil
    let (s, _, html) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains(r#"action="/welcome""#) && !html.contains("<script"));
    // formulaire protégé, puis une erreur ramène à son étape
    let (s, _, _) = envoyer(
        &etat,
        post(
            "/welcome",
            &format!("csrf={csrf}&nom=Nova"),
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, html) = envoyer(
        &etat,
        post(
            "/welcome",
            &format!("csrf={csrf}&nom=Nova&utilisateur=admin"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains(r#"id="e2" checked"#));
    let corps = format!("csrf={csrf}&nom=Nova+Star&utilisateur=nova.star&synchro=1&telemetrie=0");
    let (_, h, _) = envoyer(&etat, post("/welcome", &corps, Some(&cookie), Some(URL))).await;
    assert_eq!(lieu(&h), "/?msg=welcome");
    let c = etat.stockage.compte(&compte.id).unwrap();
    assert!(
        c.intro
            && c.synchro
            && c.nom == "Nova Star"
            && c.utilisateur == "nova.star"
            && c.telemetrie == Some(false)
    );
    let (_, _, html) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert!(html.contains("@nova.star") && !html.contains(r#"action="/welcome""#));

    // le launcher envoie ses réglages, puis les relit
    let acces = crate::oauth::jeton_acces(&etat, &c, "mistly-launcher");
    let api = |methode: &str, corps: &str| {
        Request::builder()
            .method(methode)
            .uri("/api/sync")
            .header(header::AUTHORIZATION, format!("Bearer {acces}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(corps.to_string()))
            .unwrap()
    };
    // plus que les 16 Kio des autres requêtes, moins que la limite de la synchronisation
    let gros = "x".repeat(20 * 1024);
    let donnees = format!(
        r#"{{"data":{{"v":1,"reglages":{{"langue":"en","theme":1,"note":"{gros}"}},"profils":[]}},"device":"Windows","telemetry":true}}"#
    );
    let (s, _, json) = envoyer(&etat, api("PUT", &donnees)).await;
    assert_eq!(s, StatusCode::OK, "{json}");
    let (s, _, _) = envoyer(
        &etat,
        api(
            "PUT",
            &format!(r#"{{"data":{{"x":"{}"}}}}"#, "y".repeat(50 * 1024)),
        ),
    )
    .await;
    assert!(s == StatusCode::PAYLOAD_TOO_LARGE || s == StatusCode::BAD_REQUEST);
    // le panel change la langue : le launcher la lira
    let (_, h, _) = envoyer(
        &etat,
        post(
            "/account/launcher",
            &format!("csrf={csrf}&cle=langue&valeur=fr"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(lieu(&h), "/?msg=saved");
    let (_, h, _) = envoyer(
        &etat,
        post(
            "/account/launcher",
            &format!("csrf={csrf}&cle=ram_mo&valeur=1"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(lieu(&h), "/");
    let (s, _, json) = envoyer(&etat, api("GET", "")).await;
    assert_eq!(s, StatusCode::OK);
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["enabled"], true);
    assert_eq!(v["data"]["reglages"]["langue"], "fr");
    assert_eq!(v["telemetry"], true);
    // un jeton fait pour mistly.cc n'ouvre pas l'API de Mistly ID
    let web = crate::oauth::jeton_acces(&etat, &c, "mistly-web");
    let req = Request::builder().uri("/api/sync").header(header::AUTHORIZATION, format!("Bearer {web}")).body(Body::empty()).unwrap();
    assert_eq!(envoyer(&etat, req).await.0, StatusCode::UNAUTHORIZED);
    // la version du launcher : gardée et affichée ; une version étrange est refusée
    let (s, _, _) = envoyer(&etat, api("PUT", r#"{"launcher":{"version":"0.5.3-dev.42","os":"Windows"}}"#)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = envoyer(&etat, api("PUT", r#"{"launcher":{"version":"<b>","os":"Windows"}}"#)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, _, json) = envoyer(&etat, api("GET", "")).await;
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap()["launcher"]["version"], "0.5.3-dev.42");
    // couper la synchronisation efface les données
    let (_, h, _) = envoyer(
        &etat,
        post(
            "/account/sync",
            &format!("csrf={csrf}&valeur=0"),
            Some(&cookie),
            Some(URL),
        ),
    )
    .await;
    assert_eq!(lieu(&h), "/?msg=sync_off");
    assert!(etat.stockage.lire_synchro(&compte.id).is_none());
    let (_, _, json) = envoyer(&etat, api("GET", "")).await;
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap()["data"],
        Value::Null
    );
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn connexion_du_bug_tracker() {
    let (etat, dossier) = etat();
    let (compte, _) = etat
        .stockage
        .connexion(Fournisseur::Discord, "43", "Rose", true)
        .unwrap();
    let session = etat.stockage.ouvrir_session(&compte.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    let retour = "https://site.invalid/bugs/auth/callback";
    let demander = |redirection: &str| {
        format!(
            "/oauth/authorize?response_type=code&client_id=mistly-web&redirect_uri={}&state=etat5678&code_challenge={DEFI}&code_challenge_method=S256",
            crate::outils::encoder(redirection)
        )
    };
    // seulement l'adresse exacte du site : ni le launcher, ni un autre chemin
    for faux in ["http://127.0.0.1:53682/callback", "https://site.invalid/admin", "https://site.invalid.evil/bugs/auth/callback"] {
        let (s, _, _) = envoyer(&etat, get(&demander(faux), None)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{faux}");
    }
    let (s, h, _) = envoyer(&etat, get(&demander(retour), None)).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let demande = parametre(&lieu(&h), "demande").unwrap();
    // la CSP laisse le formulaire revenir sur le site
    let (_, h, page) = envoyer(&etat, get(&lieu(&h), Some(&cookie))).await;
    assert!(page.contains("mistly.cc") && page.contains("Report bugs"));
    assert!(h.get("content-security-policy").unwrap().to_str().unwrap().contains("https://site.invalid"));
    let corps = format!("csrf={csrf}&demande={demande}&accepter=1");
    let (_, h, _) = envoyer(&etat, post("/oauth/decision", &corps, Some(&cookie), Some(URL))).await;
    let lieu_retour = lieu(&h);
    assert!(lieu_retour.starts_with(&format!("{retour}?code=")));
    let code = parametre(&lieu_retour, "code").unwrap();
    // un jeton d'accès seulement, qui n'ouvre pas l'API de Mistly ID
    let corps = format!(
        "grant_type=authorization_code&client_id=mistly-web&code={code}&redirect_uri={}&code_verifier={VERIFIEUR}",
        crate::outils::encoder(retour)
    );
    let (s, _, json) = envoyer(&etat, post("/oauth/token", &corps, None, None)).await;
    assert_eq!(s, StatusCode::OK, "{json}");
    let v: Value = serde_json::from_str(&json).unwrap();
    assert!(v["refresh_token"].is_null());
    let acces = v["access_token"].as_str().unwrap();
    let req = Request::builder().uri("/api/me").header(header::AUTHORIZATION, format!("Bearer {acces}")).body(Body::empty()).unwrap();
    assert_eq!(envoyer(&etat, req).await.0, StatusCode::UNAUTHORIZED);
    assert!(etat.stockage.applications(&compte.id).is_empty());
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn synchroniser_depuis_le_profil() {
    let (etat, dossier) = etat();
    let (c, _) = etat.stockage.connexion(Fournisseur::Discord, "60", "Joueur", true).unwrap();
    etat.stockage.regler_synchro(&c.id, true);
    etat.stockage.finir_intro(&c.id);
    let session = etat.stockage.ouvrir_session(&c.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    // le bouton : la demande part, la page attend le launcher en se rechargeant
    let (_, h, _) = envoyer(&etat, post("/account/sync-now", &format!("csrf={csrf}"), Some(&cookie), Some(URL))).await;
    let vers = lieu(&h);
    assert!(vers.starts_with("/?sync="));
    let (_, _, html) = envoyer(&etat, get(&vers, Some(&cookie))).await;
    assert!(html.contains(r#"http-equiv="refresh""#) && html.contains("Syncing with your launcher"));
    // le launcher prend la demande, se synchronise, revient attendre : c'est fait
    assert!(etat.appels.attendre(&c.id, std::time::Duration::from_millis(10)).await);
    assert!(!etat.appels.attendre(&c.id, std::time::Duration::from_millis(10)).await);
    let (_, _, html) = envoyer(&etat, get(&vers, Some(&cookie))).await;
    assert!(!html.contains(r#"http-equiv="refresh""#) && html.contains("Launcher synced."));
    // sans jeton anti-CSRF : refusé
    let (s, _, _) = envoyer(&etat, post("/account/sync-now", "csrf=faux", Some(&cookie), Some(URL))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let _ = std::fs::remove_dir_all(dossier);
}

/// Une requête vers l'adresse du tableau de bord.
fn sur_panel(mut r: Request<Body>) -> Request<Body> {
    r.headers_mut().insert(header::HOST, "a0.example".parse().unwrap());
    r
}

/// Un cookie posé par cette réponse, prêt à renvoyer.
fn cookie_pose(h: &axum::http::HeaderMap, nom: &str) -> Option<String> {
    h.get_all(header::SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).find(|v| v.starts_with(nom) && !v.contains("Max-Age=0;")).map(|v| v.split(';').next().unwrap().to_string())
}

/// Le mot de passe juste : rend (cookie de l'étape, demande Mist ID).
async fn mot_de_passe(etat: &Arc<Etat>) -> (String, String) {
    let (_, h, _) = envoyer(etat, sur_panel(post("/secret-1234/login", &format!("password={MOT_DE_PASSE}"), None, Some(PANEL)))).await;
    let vers = lieu(&h);
    assert!(vers.starts_with(&format!("{URL}/oauth/continue?demande=")), "{vers}");
    // le mot de passe seul n'ouvre aucune session
    assert!(cookie_pose(&h, "__Host-mistly_staff=").is_none());
    (cookie_pose(&h, "__Host-mistly_staff_step=").unwrap(), parametre(&vers, "demande").unwrap())
}

/// Ce compte accepte la demande sur id.mistly.cc : rend le chemin de retour vers le tableau de bord.
async fn accepter(etat: &Arc<Etat>, compte: &str, demande: &str, accord: &str) -> String {
    let session = etat.stockage.ouvrir_session(compte).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let corps = format!("csrf={csrf}&demande={demande}&accepter={accord}");
    let (_, h, _) = envoyer(etat, post("/oauth/decision", &corps, Some(&format!("__Host-mistid={session}")), Some(URL))).await;
    lieu(&h).strip_prefix(PANEL).unwrap().to_string()
}

/// Connexion complète : rend le cookie de session du tableau de bord.
async fn entrer(etat: &Arc<Etat>, compte: &str) -> Option<String> {
    let (etape, demande) = mot_de_passe(etat).await;
    let vers = accepter(etat, compte, &demande, "1").await;
    let (_, h, _) = envoyer(etat, sur_panel(get(&vers, Some(&etape)))).await;
    cookie_pose(&h, "__Host-mistly_staff=")
}

fn csrf_de(html: &str) -> String {
    html.split("name=\"csrf\" value=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
}

#[tokio::test]
async fn tableau_de_bord_a_son_adresse_secrete() {
    let (etat, dossier) = etat();
    // l'adresse des comptes ne le connaît pas
    for chemin in ["/secret-1234/login", "/secret-1234", "/admin", "/admin/login"] {
        let mut r = get(chemin, None);
        r.headers_mut().insert(header::HOST, "id.example".parse().unwrap());
        assert_eq!(envoyer(&etat, r).await.0, StatusCode::NOT_FOUND);
    }
    // sur la sienne, tout le reste répond 404, vide : rien ne dit où il est
    for chemin in ["/", "/admin", "/admin/login", "/login", "/js/admin.js", "/css/admin.css", "/assets/icone.png", "/robots.txt", "/secret-123", "/secret-12345", "/secret-1234x/login", "/SECRET-1234/login", "/oauth/authorize", "/api/me", "/admin/api/stats"] {
        let (s, h, corps) = envoyer(&etat, sur_panel(get(chemin, None))).await;
        assert_eq!((s, corps.as_str()), (StatusCode::NOT_FOUND, ""), "{chemin}");
        assert!(h.get(header::LOCATION).is_none() && h.get("cache-control").unwrap() == "no-store");
    }
    // la page de connexion : ses fichiers sous la même adresse, ses scripts seulement, jamais en cache
    for chemin in ["/secret-1234", "/secret-1234/", "/secret-1234/players", "/secret-1234/mistid"] {
        assert_eq!(lieu(&envoyer(&etat, sur_panel(get(chemin, None))).await.1), "/secret-1234/login", "{chemin}");
    }
    let (s, h, html) = envoyer(&etat, sur_panel(get("/secret-1234/login", None))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("src=\"/secret-1234/js/admin.js") && html.contains("action=\"/secret-1234/login\"") && !html.contains("\"/admin") && !html.contains("\"/assets"));
    let csp = h.get("content-security-policy").unwrap().to_str().unwrap();
    assert!(csp.contains("script-src 'self';") && csp.contains("frame-ancestors 'none'"));
    assert_eq!(h.get("cache-control").unwrap(), "no-store");
    assert_eq!(envoyer(&etat, sur_panel(get("/secret-1234/js/admin.js?v=x", None))).await.0, StatusCode::OK);
    assert_eq!(envoyer(&etat, sur_panel(get("/secret-1234/assets/icone.png", None))).await.0, StatusCode::OK);
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn tableau_de_bord_mot_de_passe_puis_mist_id_admin() {
    let (mut etat, dossier) = etat();
    let (chef, _) = etat.stockage.connexion(Fournisseur::Discord, "50", "Chef", true).unwrap();
    let (joueur, _) = etat.stockage.connexion(Fournisseur::Discord, "51", "Joueur", true).unwrap();
    Arc::get_mut(&mut etat).unwrap().config.admins = vec![chef.id.clone()];
    // mot de passe : origine exacte obligatoire, puis le bon mot de passe
    let juste = format!("password={MOT_DE_PASSE}");
    for origine in [None, Some(URL), Some("https://evil.example")] {
        let (s, _, _) = envoyer(&etat, sur_panel(post("/secret-1234/login", &juste, None, origine))).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (_, h, _) = envoyer(&etat, sur_panel(post("/secret-1234/login", "password=faux", None, Some(PANEL)))).await;
    assert!(lieu(&h).starts_with("/secret-1234/login?err=") && h.get(header::SET_COOKIE).is_none());

    // mot de passe juste : l'étape n'est pas une session
    let (etape, demande) = mot_de_passe(&etat).await;
    let triche = etape.replace("mistly_staff_step", "mistly_staff");
    assert_eq!(lieu(&envoyer(&etat, sur_panel(get("/secret-1234", Some(&triche)))).await.1), "/secret-1234/login");
    let vers = accepter(&etat, &chef.id, &demande, "1").await;
    // le retour ne vaut rien dans un autre navigateur, ni avec un autre état
    for (chemin, c) in [(vers.clone(), None), (vers.replace("state=", "state=x"), Some(etape.as_str()))] {
        let (_, h, _) = envoyer(&etat, sur_panel(get(&chemin, c))).await;
        assert!(lieu(&h).contains("err=") && cookie_pose(&h, "__Host-mistly_staff=").is_none());
    }
    // l'étape a servi : le bon retour ne passe plus
    let (_, h, _) = envoyer(&etat, sur_panel(get(&vers, Some(&etape)))).await;
    assert!(lieu(&h).contains("err="));
    // le code n'est pas échangeable par l'API publique, et personne ne crée de demande par l'adresse publique
    let retour = crate::outils::encoder(&format!("{PANEL}/secret-1234/auth"));
    let url = format!("/oauth/authorize?response_type=code&client_id=mistly-panel&redirect_uri={retour}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256");
    assert_eq!(envoyer(&etat, get(&url, None)).await.0, StatusCode::BAD_REQUEST);
    let corps = format!("grant_type=authorization_code&client_id=mistly-panel&code={}&redirect_uri={retour}&code_verifier=x", parametre(&vers, "code").unwrap());
    assert_eq!(envoyer(&etat, post("/oauth/token", &corps, None, None)).await.0, StatusCode::UNAUTHORIZED);

    // refus, ou compte sans le rôle : pas de session
    let (etape, demande) = mot_de_passe(&etat).await;
    let vers = accepter(&etat, &chef.id, &demande, "0").await;
    assert!(lieu(&envoyer(&etat, sur_panel(get(&vers, Some(&etape)))).await.1).contains("cancelled"));
    assert!(entrer(&etat, &joueur.id).await.is_none());

    // le bon chemin
    let cookie = entrer(&etat, &chef.id).await.unwrap();
    let (s, _, html) = envoyer(&etat, sur_panel(get("/secret-1234/players", Some(&cookie)))).await;
    assert_eq!(s, StatusCode::BAD_GATEWAY); // le site ne répond pas dans les tests
    let csrf = csrf_de(&html);
    // un formulaire sans le jeton anti-CSRF ne fait rien ; pas de chemin qui sort de /api/staff
    let (_, h, _) = envoyer(&etat, sur_panel(post("/secret-1234/logout", "csrf=faux", Some(&cookie), Some(PANEL)))).await;
    assert!(lieu(&h).starts_with("/secret-1234?err="));
    assert_eq!(envoyer(&etat, sur_panel(get("/secret-1234/../client/login", Some(&cookie)))).await.0, StatusCode::NOT_FOUND);
    // déconnexion
    let (_, h, _) = envoyer(&etat, sur_panel(post("/secret-1234/logout", &format!("csrf={csrf}"), Some(&cookie), Some(PANEL)))).await;
    assert_eq!(lieu(&h), "/secret-1234/login");
    assert_eq!(lieu(&envoyer(&etat, sur_panel(get("/secret-1234/players", Some(&cookie)))).await.1), "/secret-1234/login");
    // 5 mots de passe faux de suite : même le bon ne passe plus
    for _ in 0..5 {
        envoyer(&etat, sur_panel(post("/secret-1234/login", "password=faux", None, Some(PANEL)))).await;
    }
    let (_, h, _) = envoyer(&etat, sur_panel(post("/secret-1234/login", &juste, None, Some(PANEL)))).await;
    assert!(lieu(&h).contains("err=Too%20many") && h.get(header::SET_COOKIE).is_none());
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn onglet_mist_id_et_role_admin() {
    let (mut etat, dossier) = etat();
    let creer = |id: &str, nom: &str| etat.stockage.connexion(Fournisseur::Discord, id, nom, true).unwrap().0.id;
    let (chef, bras, joueur) = (creer("50", "Chef"), creer("51", "Bras"), creer("52", "Joueur"));
    etat.stockage.ajouter_pseudo(&joueur, "Joueur_hl").unwrap();
    Arc::get_mut(&mut etat).unwrap().config.admins = vec![chef.clone()];
    let cookie = entrer(&etat, &chef).await.unwrap();
    let (s, _, html) = envoyer(&etat, sur_panel(get("/secret-1234/mistid", Some(&cookie)))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains(&joueur) && html.contains(&bras) && !html.contains("\"/admin"));
    let csrf = csrf_de(&html);
    let (_, _, html) = envoyer(&etat, sur_panel(get("/secret-1234/mistid?q=joueur_hl", Some(&cookie)))).await;
    assert!(html.contains(&joueur) && !html.contains(&bras));
    // les cases Cracked et Premium, et la grille avec les têtes
    let (_, _, html) = envoyer(&etat, sur_panel(get("/secret-1234/mistid?type=cracked&view=grid", Some(&cookie)))).await;
    assert!(html.contains("data-name=\"Joueur_hl\"") && !html.contains(&bras) && !html.contains("<table"));
    let (_, _, html) = envoyer(&etat, sur_panel(get("/secret-1234/mistid?type=premium", Some(&cookie)))).await;
    assert!(html.contains("No account matches") && !html.contains("\"/admin"));
    let agir = async |cookie: &str, csrf: &str, action: &str, id: &str| {
        let corps = format!("csrf={csrf}&action={action}&id={id}&reason=spam");
        lieu(&envoyer(&etat, sur_panel(post("/secret-1234/mistid", &corps, Some(cookie), Some(PANEL)))).await.1).contains("ok=")
    };
    // sans le jeton anti-CSRF : rien
    assert!(!agir(&cookie, "faux", "admin", &bras).await);
    assert!(entrer(&etat, &bras).await.is_none());
    // le propriétaire donne le rôle : ce compte entre
    assert!(agir(&cookie, &csrf, "admin", &bras).await);
    let cookie_b = entrer(&etat, &bras).await.unwrap();
    let csrf_b = csrf_de(&envoyer(&etat, sur_panel(get("/secret-1234/mistid", Some(&cookie_b)))).await.2);
    // un admin bannit un joueur, mais ne nomme personne et ne touche ni au propriétaire ni à lui-même
    assert!(!agir(&cookie_b, &csrf_b, "admin", &joueur).await);
    for id in [&chef, &bras] {
        assert!(!agir(&cookie_b, &csrf_b, "ban", id).await && !agir(&cookie_b, &csrf_b, "unadmin", id).await);
    }
    assert!(agir(&cookie_b, &csrf_b, "ban", &joueur).await);
    assert!(etat.stockage.compte(&joueur).unwrap().banni.is_some());
    assert!(agir(&cookie_b, &csrf_b, "unban", &joueur).await);
    // rôle retiré : sa session ouverte ne vaut plus rien, tout de suite
    assert!(agir(&cookie, &csrf, "unadmin", &bras).await);
    assert_eq!(lieu(&envoyer(&etat, sur_panel(get("/secret-1234/mistid", Some(&cookie_b)))).await.1), "/secret-1234/login");
    // bannir retire aussi le rôle : débannir ne le rend pas
    assert!(agir(&cookie, &csrf, "admin", &bras).await && agir(&cookie, &csrf, "ban", &bras).await && agir(&cookie, &csrf, "unban", &bras).await);
    assert!(!etat.stockage.compte(&bras).unwrap().admin);
    let _ = std::fs::remove_dir_all(dossier);
}

/// La page du compte : les services connectés (Mistly Admin pour les admins seulement) et les
/// vignettes, réservées aux comptes Minecraft du Mist ID connecté.
#[tokio::test]
async fn page_du_compte() {
    let (etat, dossier) = etat();
    let (c, _) = etat.stockage.connexion(Fournisseur::Discord, "7", "Lea", true).unwrap();
    etat.stockage.ajouter_pseudo(&c.id, "Lea_hl").unwrap();
    etat.stockage.finir_intro(&c.id);
    let session = etat.stockage.ouvrir_session(&c.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");

    let (_, _, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert!(!page.contains("Mistly Admin") && !page.contains("<script") && !page.contains("style="));
    assert!(page.contains(r#"id="o-garde" checked"#));

    // admin, tableau de bord ouvert : la ligne et son bouton, jamais l'adresse secrète
    etat.stockage.regler_admin(&c.id, true).unwrap();
    let panel = etat.panel.ouvrir(&c.id);
    let (_, _, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert!(page.contains("Mistly Admin") && page.contains("/account/dashboard/signout"));
    assert!(!page.contains("secret-1234") && !page.contains(PANEL));
    let (s, _, _) = envoyer(&etat, post("/account/dashboard/signout", "csrf=faux", Some(&cookie), Some(URL))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(etat.panel.session(&panel, true).is_some());
    let (_, h, _) = envoyer(&etat, post("/account/dashboard/signout", &format!("csrf={csrf}"), Some(&cookie), Some(URL))).await;
    assert_eq!(lieu(&h), "/?msg=dashboard_out");
    assert!(etat.panel.session(&panel, true).is_none());
    // le message d'un service ouvre l'onglet des connexions
    let (_, _, page) = envoyer(&etat, get("/?msg=dashboard_out", Some(&cookie))).await;
    assert!(page.contains(r#"id="o-liens" checked"#) && page.contains("Mistly Admin is signed out."));

    // « déconnecter partout » ferme aussi le tableau de bord
    let panel = etat.panel.ouvrir(&c.id);
    envoyer(&etat, post("/account/signout-everywhere", &format!("csrf={csrf}"), Some(&cookie), Some(URL))).await;
    assert!(etat.panel.session(&panel, true).is_none());

    // un fichier public se garde un jour, son absence jamais (Cloudflare)
    for (chemin, cache) in [("/assets/cosm-halo.png", "public"), ("/assets/cosm-rien.png", "no-store"), ("/account/preview/Notch/bunny", "no-store")] {
        let (_, h, _) = envoyer(&etat, get(chemin, Some(&cookie))).await;
        assert!(h[header::CACHE_CONTROL].to_str().unwrap().starts_with(cache), "{chemin}");
    }
    // les téléchargements des trois systèmes, et chaque fenêtre ouverte par un bouton existe
    let (_, _, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    for systeme in ["setup", "macos", "linux"] {
        assert!(page.contains(&format!("/download/{systeme}\"")), "{systeme}");
    }
    let fenetres: std::collections::HashSet<&str> = page.split("popovertarget=\"").skip(1).filter_map(|p| p.split('"').next()).collect();
    assert!(["p-sortir", "p-nom", "p-utilisateur", "p-supprimer", "p-mc-Lea_hl", "p-lien-discord"].iter().all(|f| fenetres.contains(f)));
    for f in fenetres {
        assert_eq!(page.matches(&format!("id=\"{f}\" popover=\"auto\"")).count(), 1, "{f}");
    }
    // mistly.cc ne répond pas : on ne sait pas si l'avis est donné, on ne le demande pas
    assert!(!page.contains("p-avis"));
    for (chemin, corps, vers) in [
        ("/account/review", "note=9", "/?msg=review_rating"),
        ("/account/review", "avis=Bien", "/?msg=review_rating"),
        ("/account/review", "note=5&avis=Bien", "/?msg=review_failed"),
        ("/account/companion", "mc=Notch&cote=left&skin=", "/"),
        ("/account/companion", "mc=Lea_hl&cote=left&skin=a%2Fb", "/?mc=Lea_hl&msg=companion_unknown#c-minime"),
        ("/account/companion", "mc=Lea_hl&cote=left&skin=", "/?mc=Lea_hl&msg=outfit_failed#c-minime"),
    ] {
        assert_eq!(envoyer(&etat, post(chemin, &format!("csrf=faux&{corps}"), Some(&cookie), Some(URL))).await.0, StatusCode::FORBIDDEN);
        let (_, h, _) = envoyer(&etat, post(chemin, &format!("csrf={csrf}&{corps}"), Some(&cookie), Some(URL))).await;
        assert_eq!(lieu(&h), vers, "{chemin} {corps}");
    }
    // le launcher synchronisé : la langue en drapeaux, le thème en couleurs, un clic enregistre
    etat.stockage.regler_synchro(&c.id, true);
    etat.stockage.ecrire_synchro(&c.id, serde_json::json!({ "reglages": { "langue": "uk", "theme": 0 } }), "PC").unwrap();
    let (_, _, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert_eq!(page.matches("/assets/drapeau-").count(), crate::synchro::LANGUES.len() + 1);
    assert!(page.contains(r#"value="uk" title="Українська" aria-label="Українська" aria-current="true""#) && page.contains(r#"value="0" aria-current="true""#));
    assert_eq!(envoyer(&etat, get("/assets/drapeau-uk.png", None)).await.0, StatusCode::OK);
    assert_eq!(envoyer(&etat, get("/assets/drapeau-xx.png", None)).await.0, StatusCode::NOT_FOUND);
    let (_, h, _) = envoyer(&etat, post("/account/launcher", &format!("csrf={csrf}&cle=langue&valeur=fr"), Some(&cookie), Some(URL))).await;
    assert_eq!(lieu(&h), "/?msg=saved");
    assert_eq!(etat.stockage.lire_synchro(&c.id).unwrap().donnees["reglages"]["langue"], "fr");
    // vignettes : les siennes seulement, en cache privé
    let (s, h, _) = envoyer(&etat, get("/account/preview/Lea_hl/bunny", Some(&cookie))).await;
    assert_eq!((s, h[header::CONTENT_TYPE].to_str().unwrap()), (StatusCode::OK, "image/png"));
    assert!(h[header::CACHE_CONTROL].to_str().unwrap().starts_with("private"));
    for (chemin, cookie) in [("/account/preview/Notch/bunny", Some(cookie.as_str())), ("/account/preview/Lea_hl/inconnu", Some(cookie.as_str())), ("/account/preview/Lea_hl/bunny", None)] {
        assert_eq!(envoyer(&etat, get(chemin, cookie)).await.0, StatusCode::NOT_FOUND, "{chemin}");
    }
    let _ = std::fs::remove_dir_all(dossier);
}

/// Une requête jamais finie ne retient pas l'arrêt du serveur (des 502 à chaque déploiement).
#[tokio::test]
async fn arret_rapide() {
    use tokio::io::AsyncWriteExt;
    let (etat, dossier) = etat();
    let ecoute = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mut client = tokio::net::TcpStream::connect(ecoute.local_addr().unwrap()).await.unwrap();
    client.write_all(b"GET /health HTTP/1.1\r\n").await.unwrap();
    let arret = tokio::time::sleep(std::time::Duration::from_millis(200));
    tokio::time::timeout(std::time::Duration::from_secs(10), crate::servir(ecoute, crate::routes(etat), arret)).await.expect("le serveur s'arrête");
    let _ = std::fs::remove_dir_all(dossier);
}

#[tokio::test]
async fn captcha_a_la_connexion_et_avant_les_actions() {
    let (mut etat, dossier) = etat();
    Arc::get_mut(&mut etat).unwrap().config.turnstile = Some(config::Turnstile { cle_site: "cle-publique".into(), secret: "cle-secrete".into() });
    let csp = |h: &axum::http::HeaderMap| h["content-security-policy"].to_str().unwrap().to_string();

    // la connexion : un seul captcha, son script permis par la CSP de cette page
    let (_, h, page) = envoyer(&etat, get("/", None)).await;
    assert_eq!(page.matches("data-sitekey=\"cle-publique\"").count(), 1);
    assert!(!page.contains("cle-secrete"));
    assert!(csp(&h).contains("script-src https://challenges.cloudflare.com;"));
    // sans réponse du captcha, on ne part pas chez Discord
    let (_, h, _) = envoyer(&etat, post("/login/discord", "", None, Some(URL))).await;
    assert_eq!(lieu(&h), "/?msg=captcha");
    // une demande du launcher n'est pas perdue
    let url = format!("/oauth/authorize?response_type=code&client_id=mistly-launcher&redirect_uri={}&state=etat1234&code_challenge={DEFI}&code_challenge_method=S256", crate::outils::encoder(RETOUR));
    let (_, h, _) = envoyer(&etat, get(&url, None)).await;
    let demande = parametre(&lieu(&h), "demande").unwrap();
    let (_, h, _) = envoyer(&etat, post("/login/discord", &format!("demande={demande}"), None, Some(URL))).await;
    let retour = lieu(&h);
    assert_eq!(retour, format!("/oauth/continue?demande={demande}&msg=captcha"));
    let (_, _, page) = envoyer(&etat, get(&retour, None)).await;
    assert!(page.contains("anti-bot check") && page.contains(&demande));

    // autoriser une application : le captcha aussi, sans perdre la demande ; refuser n'en veut pas
    let (c2, _) = etat.stockage.connexion(Fournisseur::Discord, "8", "Max", true).unwrap();
    etat.stockage.finir_intro(&c2.id);
    let session2 = etat.stockage.ouvrir_session(&c2.id).unwrap();
    let (_, csrf2) = etat.stockage.session(&session2).unwrap();
    let cookie2 = format!("__Host-mistid={session2}");
    let suite = format!("/oauth/continue?demande={demande}");
    let (_, h, page) = envoyer(&etat, get(&suite, Some(&cookie2))).await;
    assert_eq!(page.matches("cf-turnstile").count(), 1);
    assert!(page.contains("data-action=\"authorize\"") && csp(&h).contains("script-src https://challenges.cloudflare.com;"));
    let corps = format!("csrf={csrf2}&demande={demande}&accepter=");
    let (_, h, _) = envoyer(&etat, post("/oauth/decision", &format!("{corps}1"), Some(&cookie2), Some(URL))).await;
    assert_eq!(lieu(&h), format!("{suite}&msg=captcha"));
    let (_, _, page) = envoyer(&etat, get(&lieu(&h), Some(&cookie2))).await;
    assert!(page.contains("anti-bot check") && page.contains(&demande));
    let (_, h, _) = envoyer(&etat, post("/oauth/decision", &format!("{corps}0"), Some(&cookie2), Some(URL))).await;
    assert!(lieu(&h).starts_with(&format!("{RETOUR}?error=access_denied")));

    // la page du compte : toujours aucun script
    let (c, _) = etat.stockage.connexion(Fournisseur::Discord, "7", "Lea", true).unwrap();
    etat.stockage.finir_intro(&c.id);
    let session = etat.stockage.ouvrir_session(&c.id).unwrap();
    let (_, csrf) = etat.stockage.session(&session).unwrap();
    let cookie = format!("__Host-mistid={session}");
    let (_, h, page) = envoyer(&etat, get("/", Some(&cookie))).await;
    assert!(!page.contains("<script") && !csp(&h).contains("script-src"));

    // chaque action mène à la vérification, qui garde ce qui a été tapé, sans rien changer
    for (chemin, champs, garde) in [
        ("/account/username", "utilisateur=lea.dev", r#"name="utilisateur" value="lea.dev""#),
        ("/account/name", "nom=%22%3E%3Cb%3ELea", r#"name="nom" value="&quot;&gt;&lt;b&gt;Lea""#),
        ("/account/minecraft/add", "pseudo=Lea_hl", r#"name="pseudo" value="Lea_hl""#),
        ("/account/review", "note=5&avis=Bien", r#"name="avis" value="Bien""#),
        ("/account/link/discord", "", r#"action="/account/link/discord""#),
    ] {
        let (s, h, page) = envoyer(&etat, post(chemin, &format!("csrf={csrf}&{champs}"), Some(&cookie), Some(URL))).await;
        assert_eq!(s, StatusCode::OK, "{chemin}");
        assert!(page.contains(garde) && page.contains(&format!("action=\"{chemin}\"")) && page.contains("cf-turnstile"), "{chemin}");
        assert!(csp(&h).contains("script-src https://challenges.cloudflare.com;"));
        // le jeton anti-CSRF passe toujours avant
        let (s, _, _) = envoyer(&etat, post(chemin, &format!("csrf=faux&{champs}"), Some(&cookie), Some(URL))).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{chemin}");
    }
    // l'introduction, déjà finie, ne permet pas de contourner le captcha
    let (_, h, _) = envoyer(&etat, post("/welcome", &format!("csrf={csrf}&nom=Autre&utilisateur=lea.dev"), Some(&cookie), Some(URL))).await;
    assert_eq!(lieu(&h), "/");
    let apres = etat.stockage.compte(&c.id).unwrap();
    assert_eq!((apres.nom, apres.utilisateur, apres.pseudos.len()), (c.nom, c.utilisateur, 0));
    let _ = std::fs::remove_dir_all(dossier);
}
