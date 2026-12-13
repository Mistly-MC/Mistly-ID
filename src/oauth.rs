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
//! « Se connecter avec Mist ID » pour les applications Mistly (OAuth 2.0 pour applications
//! natives, RFC 8252 : code d'autorisation + PKCE S256 obligatoire, retour sur 127.0.0.1).
//!
//! 1. Le launcher ouvre `GET /oauth/authorize?response_type=code&client_id=mistly-launcher
//!    &redirect_uri=http://127.0.0.1:<port>/callback&state=…&code_challenge=…&code_challenge_method=S256`.
//! 2. Le joueur se connecte (Google ou Discord) puis accepte : retour sur `redirect_uri` avec
//!    `code` (60 s, usage unique) et `state`.
//! 3. `POST /oauth/token` (`grant_type=authorization_code`, `code`, `redirect_uri`, `client_id`,
//!    `code_verifier`) → `access_token` (JWT EdDSA, 15 min) + `refresh_token` (60 jours, change à
//!    chaque usage ; un ancien jeton qui revient révoque toute la connexion).
//! 4. `POST /oauth/token` (`grant_type=refresh_token`, `refresh_token`, `client_id`) pour un nouveau.
//! 5. `POST /oauth/revoke` (`token`) à la déconnexion.
//!
//! Le jeton d'accès porte `sub` (Mist ID), `name`, et `mc` : les pseudos hors ligne liés et leur
//! UUID. mistly.cc le vérifie avec la clé publique seule (`aud` = `mistly`).
//! `GET /api/me` et `POST /api/minecraft { "name" }` (lier un pseudo depuis le launcher) prennent
//! le jeton d'accès en `Authorization: Bearer`.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use maud::html;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::Etat;
use crate::debit::Sorte;
use crate::outils::{adresse, egal, forme_jeton, maintenant, redirection, uuid_hors_ligne};
use crate::pages::{self, francais, gabarit, t};
use crate::stockage::{Code, Compte, DUREE_CODE, DUREE_CONNEXION, Demande};

/// Audience des jetons d'accès : les services Mistly (mistly.cc).
pub const AUDIENCE: &str = "mistly";
/// Durée d'un jeton d'accès. Un compte banni perd l'accès au plus tard après ce temps.
pub const DUREE_ACCES: u64 = 15 * 60;

/// Applications connues. Aucune n'a de secret (une application installée ne peut pas en garder) :
/// PKCE et l'adresse de retour exacte les protègent.
pub struct Application {
    pub id: &'static str,
    pub nom: &'static str,
}

pub const APPLICATIONS: [Application; 1] = [Application { id: "mistly-launcher", nom: "Mistly Launcher" }];

fn application(id: &str) -> Option<&'static Application> {
    APPLICATIONS.iter().find(|a| a.id == id)
}

/// Adresse de retour du launcher : exactement `http://127.0.0.1:<port>/callback` (RFC 8252 §7.3),
/// rien d'autre (ni autre hôte, ni `localhost`, ni chemin ou paramètre en plus).
pub fn retour_valide(uri: &str) -> bool {
    let Some(reste) = uri.strip_prefix("http://127.0.0.1:") else { return false };
    let Some(port) = reste.strip_suffix("/callback") else { return false };
    (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u32>().is_ok_and(|p| (1024..=65535).contains(&p))
}

fn defi_valide(d: &str) -> bool {
    d.len() == 43 && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn verifieur_valide(v: &str) -> bool {
    (43..=128).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

fn etat_valide(e: &str) -> bool {
    (8..=128).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

#[derive(Deserialize)]
pub struct Autorisation {
    response_type: Option<String>,
    client_id: Option<String>,
    redirect_uri: Option<String>,
    state: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
}

/// `GET /oauth/authorize`. Une demande mal formée n'est jamais renvoyée vers son adresse de
/// retour (pas de redirection ouverte) : elle s'arrête sur une page d'erreur.
pub async fn autoriser(State(etat): State<Arc<Etat>>, Query(a): Query<Autorisation>, entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return pages::erreur(fr, StatusCode::TOO_MANY_REQUESTS, t(fr, "Trop de requêtes.", "Too many requests."));
    }
    let invalide = || pages::erreur(fr, StatusCode::BAD_REQUEST, t(fr, "Demande de connexion invalide.", "Invalid sign-in request."));
    let (Some(client), Some(retour), Some(etat_app), Some(defi)) = (a.client_id, a.redirect_uri, a.state, a.code_challenge) else {
        return invalide();
    };
    if application(&client).is_none() || !retour_valide(&retour) {
        return invalide();
    }
    if a.response_type.as_deref() != Some("code") || a.code_challenge_method.as_deref() != Some("S256") || !defi_valide(&defi) || !etat_valide(&etat_app) {
        return invalide();
    }
    let Some(id) = etat.stockage.nouvelle_demande(Demande { client, redirection: retour, etat: etat_app, defi, expire: maintenant() + DUREE_CONNEXION }) else {
        return pages::erreur(fr, StatusCode::SERVICE_UNAVAILABLE, t(fr, "Réessaie dans un moment.", "Try again in a moment."));
    };
    redirection(&format!("/oauth/continue?demande={id}"))
}

#[derive(Deserialize)]
pub struct Suite {
    demande: Option<String>,
    msg: Option<String>,
}

/// `GET /oauth/continue?demande=…` : connexion si besoin, puis la question « autoriser ? ».
pub async fn continuer(State(etat): State<Arc<Etat>>, Query(s): Query<Suite>, entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    let Some((id, d)) = s.demande.and_then(|id| etat.stockage.demande(&id).map(|d| (id, d))) else {
        return pages::erreur(fr, StatusCode::BAD_REQUEST, t(fr, "Cette demande a expiré : recommence depuis le launcher.", "This request expired: start again from the launcher."));
    };
    let app = application(&d.client).map_or("?", |a| a.nom);
    let Some(session) = pages::connecte(&etat, &entetes) else {
        let msg = s.msg.as_deref().filter(|m| *m == "login_failed").map(|_| (false, t(fr, "La connexion a échoué. Réessaie.", "Sign-in failed. Try again.")));
        return pages::page_connexion(&etat, fr, Some((&id, app)), msg);
    };
    gabarit(
        fr,
        t(fr, "Autoriser", "Authorize"),
        html! {
            h1 { (app) }
            p { (t(fr, "veut se connecter à ton Mist ID", "wants to connect to your Mist ID")) " " strong { (session.compte.nom) } "." }
            ul class="discret petit" {
                li { (t(fr, "voir ton nom et tes pseudos Minecraft hors ligne", "see your name and your offline Minecraft usernames")) }
                li { (t(fr, "lier le pseudo hors ligne avec lequel tu joues", "link the offline username you play with")) }
                li { (t(fr, "te connecter au réseau Mistly (amis, messages)", "sign you in to the Mistly network (friends, messages)")) }
            }
            div class="ligne" {
                form method="post" action="/oauth/decision" {
                    input type="hidden" name="csrf" value=(session.csrf);
                    input type="hidden" name="demande" value=(id);
                    input type="hidden" name="accepter" value="1";
                    button class="bouton" type="submit" { (t(fr, "Autoriser", "Allow")) }
                }
                form method="post" action="/oauth/decision" {
                    input type="hidden" name="csrf" value=(session.csrf);
                    input type="hidden" name="demande" value=(id);
                    input type="hidden" name="accepter" value="0";
                    button class="bouton secondaire" type="submit" { (t(fr, "Refuser", "Deny")) }
                }
            }
            p class="discret petit" { (t(fr, "Pas toi ? ", "Not you? ")) a href="/" { (t(fr, "Changer de compte", "Switch account")) } }
        },
    )
}

#[derive(Deserialize)]
pub struct Decision {
    csrf: String,
    demande: String,
    accepter: String,
}

/// `POST /oauth/decision` : renvoie vers le launcher avec un code (ou un refus).
pub async fn decision(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Decision>) -> Response {
    let fr = francais(&entetes);
    if !crate::outils::meme_origine(&entetes, &etat.config.url) {
        return pages::erreur(fr, StatusCode::FORBIDDEN, t(fr, "Session expirée.", "Session expired."));
    }
    let Some(session) = pages::connecte(&etat, &entetes).filter(|s| egal(&s.csrf, &f.csrf)) else {
        return pages::erreur(fr, StatusCode::FORBIDDEN, t(fr, "Session expirée.", "Session expired."));
    };
    let Some(d) = etat.stockage.prendre_demande(&f.demande) else {
        return pages::erreur(fr, StatusCode::BAD_REQUEST, t(fr, "Cette demande a expiré : recommence depuis le launcher.", "This request expired: start again from the launcher."));
    };
    let etat_app = crate::outils::encoder(&d.etat);
    if f.accepter != "1" {
        return redirection(&format!("{}?error=access_denied&state={etat_app}", d.redirection));
    }
    let code = Code { compte: session.compte.id, client: d.client, redirection: d.redirection.clone(), defi: d.defi, expire: maintenant() + DUREE_CODE };
    let Some(code) = etat.stockage.nouveau_code(code) else {
        return pages::erreur(fr, StatusCode::SERVICE_UNAVAILABLE, t(fr, "Réessaie dans un moment.", "Try again in a moment."));
    };
    redirection(&format!("{}?code={code}&state={etat_app}", d.redirection))
}

// ───────────── Jetons ─────────────

fn erreur_oauth(statut: StatusCode, code: &str) -> Response {
    (statut, Json(json!({ "error": code }))).into_response()
}

pub fn jeton_acces(etat: &Etat, c: &Compte, client: &str) -> String {
    let t = maintenant();
    let mc: Vec<Value> = c.pseudos.iter().map(|p| json!({ "name": p, "uuid": uuid_hors_ligne(p) })).collect();
    etat.cle.signer(&json!({
        "iss": etat.config.url,
        "sub": c.id,
        "aud": AUDIENCE,
        "iat": t,
        "exp": t + DUREE_ACCES,
        "client_id": client,
        "name": c.nom,
        "mc": mc,
    }))
}

fn reponse_jetons(etat: &Etat, c: &Compte, client: &str, rafraichissement: String) -> Response {
    Json(json!({
        "access_token": jeton_acces(etat, c, client),
        "token_type": "Bearer",
        "expires_in": DUREE_ACCES,
        "refresh_token": rafraichissement,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct DemandeJeton {
    grant_type: String,
    client_id: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
}

/// `POST /oauth/token`
pub async fn jeton(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<DemandeJeton>) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some(client) = f.client_id.as_deref().and_then(application) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_client");
    };
    match f.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(retour), Some(verifieur)) = (f.code, f.redirect_uri, f.code_verifier) else {
                return erreur_oauth(StatusCode::BAD_REQUEST, "invalid_request");
            };
            // le code est consommé même si la suite échoue
            let Some(c) = etat.stockage.prendre_code(&code) else {
                return erreur_oauth(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            if c.client != client.id || c.redirection != retour || !verifieur_valide(&verifieur) || !egal(&crate::fournisseurs::defi(&verifieur), &c.defi) {
                return erreur_oauth(StatusCode::BAD_REQUEST, "invalid_grant");
            }
            let Some(compte) = etat.stockage.compte(&c.compte).filter(|x| x.banni.is_none()) else {
                return erreur_oauth(StatusCode::BAD_REQUEST, "invalid_grant");
            };
            let Some(r) = etat.stockage.emettre(&compte.id, client.id, None) else {
                return erreur_oauth(StatusCode::SERVICE_UNAVAILABLE, "temporarily_unavailable");
            };
            reponse_jetons(&etat, &compte, client.id, r)
        }
        "refresh_token" => {
            let Some(r) = f.refresh_token.filter(|r| forme_jeton(r)) else {
                return erreur_oauth(StatusCode::BAD_REQUEST, "invalid_request");
            };
            match etat.stockage.echanger(&r, client.id) {
                Some((compte, nouveau)) => reponse_jetons(&etat, &compte, client.id, nouveau),
                None => erreur_oauth(StatusCode::BAD_REQUEST, "invalid_grant"),
            }
        }
        _ => erreur_oauth(StatusCode::BAD_REQUEST, "unsupported_grant_type"),
    }
}

#[derive(Deserialize)]
pub struct Revocation {
    token: String,
}

/// `POST /oauth/revoke` : répond toujours 200 (RFC 7009), qu'il ait existé ou non.
pub async fn revoquer(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Revocation>) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    if forme_jeton(&f.token) {
        etat.stockage.revoquer(&f.token);
    }
    StatusCode::OK.into_response()
}

/// Le compte d'un jeton d'accès (`Authorization: Bearer`), s'il est valide et le compte pas banni.
fn porteur(etat: &Etat, entetes: &HeaderMap) -> Option<(Compte, String)> {
    let v = entetes.get(header::AUTHORIZATION)?.to_str().ok()?;
    let jeton = v.strip_prefix("Bearer ")?;
    let r = etat.cle.verifier(jeton, maintenant())?;
    if r["iss"].as_str() != Some(etat.config.url.as_str()) || r["aud"].as_str() != Some(AUDIENCE) {
        return None;
    }
    let client = r["client_id"].as_str()?.to_string();
    let c = etat.stockage.compte(r["sub"].as_str()?)?;
    c.banni.is_none().then_some((c, client))
}

/// `GET /api/me`
pub async fn moi(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, _)) = porteur(&etat, &entetes) else { return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token") };
    let mc: Vec<Value> = c.pseudos.iter().map(|p| json!({ "name": p, "uuid": uuid_hors_ligne(p) })).collect();
    Json(json!({ "id": c.id, "name": c.nom, "minecraft": mc })).into_response()
}

/// `POST /api/minecraft { "name": "…" }` : lie ce pseudo hors ligne au compte (vérifié chez
/// Mojang : pas un compte premium). Répond avec un jeton d'accès à jour (qui contient le pseudo).
pub async fn lier_pseudo(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    let ip = adresse(&entetes);
    if !etat.debit.compter(Sorte::Jeton, &ip) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, client)) = porteur(&etat, &entetes) else { return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token") };
    let pseudo = corps["name"].as_str().unwrap_or("").trim();
    match pages::ajouter_pseudo_au_compte(&etat, &c.id, pseudo, &ip).await {
        Ok(()) => {
            let Some(c) = etat.stockage.compte(&c.id) else { return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token") };
            Json(json!({ "access_token": jeton_acces(&etat, &c, &client), "expires_in": DUREE_ACCES })).into_response()
        }
        Err(e) => {
            let statut = match e {
                "mojang" => StatusCode::SERVICE_UNAVAILABLE,
                "slow" => StatusCode::TOO_MANY_REQUESTS,
                _ => StatusCode::CONFLICT,
            };
            (statut, Json(json!({ "error": e }))).into_response()
        }
    }
}

pub async fn jwks(State(etat): State<Arc<Etat>>) -> Response {
    Json(etat.cle.jwks()).into_response()
}

pub async fn metadonnees(State(etat): State<Arc<Etat>>) -> Response {
    let u = &etat.config.url;
    Json(json!({
        "issuer": u,
        "authorization_endpoint": format!("{u}/oauth/authorize"),
        "token_endpoint": format!("{u}/oauth/token"),
        "revocation_endpoint": format!("{u}/oauth/revoke"),
        "jwks_uri": format!("{u}/.well-known/jwks.json"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retours_du_launcher_seulement() {
        assert!(retour_valide("http://127.0.0.1:53682/callback"));
        assert!(!retour_valide("http://127.0.0.1:80/callback"));
        assert!(!retour_valide("http://localhost:53682/callback"));
        assert!(!retour_valide("http://127.0.0.1:53682/callback?x=1"));
        assert!(!retour_valide("http://127.0.0.1:53682/callback/../evil"));
        assert!(!retour_valide("http://127.0.0.1:53682@evil.com/callback"));
        assert!(!retour_valide("https://evil.com/callback"));
        assert!(!retour_valide("http://127.0.0.1:99999/callback"));
    }

    #[test]
    fn formes_pkce() {
        assert!(defi_valide("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(!defi_valide("court"));
        assert!(verifieur_valide("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert!(!verifieur_valide("trop-court"));
    }
}
