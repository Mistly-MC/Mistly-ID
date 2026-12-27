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
//! mistly.cc (client `mistly-web`, connexion du bug tracker) suit le même chemin, avec une seule
//! adresse de retour exacte (`<site>/bugs/auth/callback`, en https) et sans jeton de
//! rafraîchissement : il ne reçoit qu'un jeton d'accès, le temps d'ouvrir sa propre session.
//!
//! Le jeton d'accès porte `sub` (Mist ID), `name`, et `mc` : les pseudos hors ligne liés et leur
//! UUID. mistly.cc le vérifie avec la clé publique seule (`aud` = `mistly`).
//! `GET /api/me` et `POST /api/minecraft { "name" }` (lier un pseudo depuis le launcher) prennent
//! le jeton d'accès en `Authorization: Bearer`.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use maud::html;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::Etat;
use crate::captcha;
use crate::debit::Sorte;
use crate::fournisseurs;
use crate::outils::{adresse, egal, forme_jeton, maintenant, redirection, uuid_hors_ligne};
use crate::pages::{self, francais, gabarit, t};
use crate::stockage::{Code, Compte, DUREE_CODE, DUREE_CONNEXION, Demande, Refus};

/// Audience des jetons d'accès : les services Mistly (mistly.cc).
pub const AUDIENCE: &str = "mistly";
/// Durée d'un jeton d'accès. Un compte banni perd l'accès au plus tard après ce temps.
pub const DUREE_ACCES: u64 = 15 * 60;

/// Applications connues. Aucune n'a de secret (une application installée ne peut pas en garder) :
/// PKCE et l'adresse de retour exacte les protègent.
pub struct Application {
    pub id: &'static str,
    pub nom: &'static str,
    pub retour: Retour,
    /// Reçoit un jeton de rafraîchissement (une connexion qui dure, listée sur la page du compte).
    pub rafraichir: bool,
}

/// Où une application peut revenir.
pub enum Retour {
    /// Application installée : `http://127.0.0.1:<port>/callback` (voir [`retour_valide`]).
    Boucle,
    /// Ce chemin du site Mistly (`MISTID_SITE`, toujours en https), exactement.
    Site(&'static str),
    /// Le tableau de bord de l'équipe, servi par Mistly ID : il crée ses demandes et prend ses codes
    /// lui-même (`panel/mod.rs`). Personne ne peut en demander par l'adresse publique.
    Interne,
}

/// Le tableau de bord de l'équipe (voir [`Retour::Interne`]).
pub const PANEL: &str = "mistly-panel";

pub const APPLICATIONS: [Application; 3] = [
    Application { id: "mistly-launcher", nom: "Mistly Launcher", retour: Retour::Boucle, rafraichir: true },
    Application { id: "mistly-web", nom: "mistly.cc", retour: Retour::Site("/bugs/auth/callback"), rafraichir: false },
    Application { id: PANEL, nom: "Mistly Admin", retour: Retour::Interne, rafraichir: false },
];

fn application(id: &str) -> Option<&'static Application> {
    APPLICATIONS.iter().find(|a| a.id == id)
}

/// L'adresse de retour est-elle exactement celle permise à cette application ?
fn retour_permis(app: &Application, site: &str, uri: &str) -> bool {
    match app.retour {
        Retour::Boucle => retour_valide(uri),
        Retour::Site(chemin) => site.starts_with("https://") && uri.strip_prefix(site) == Some(chemin),
        Retour::Interne => false,
    }
}

/// Adresse de retour du launcher : exactement `http://127.0.0.1:<port>/callback` (RFC 8252 §7.3),
/// rien d'autre (ni autre hôte, ni `localhost`, ni chemin ou paramètre en plus).
pub fn retour_valide(uri: &str) -> bool {
    let Some(reste) = uri.strip_prefix("http://127.0.0.1:") else {
        return false;
    };
    let Some(port) = reste.strip_suffix("/callback") else {
        return false;
    };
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
    if !application(&client).is_some_and(|a| retour_permis(a, &etat.config.site, &retour)) {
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
        return pages::erreur(fr, StatusCode::BAD_REQUEST, t(fr, "Cette demande a expiré : recommence la connexion.", "This request expired: start signing in again."));
    };
    let app = application(&d.client).map_or("?", |a| a.nom);
    let installee = application(&d.client).is_some_and(|a| a.rafraichir);
    let Some(session) = pages::connecte(&etat, &entetes) else {
        let msg = s.msg.as_deref().filter(|m| matches!(*m, "login_failed" | "captcha")).and_then(|m| pages::message(fr, m));
        return pages::page_connexion(&etat, fr, Some((&id, app)), msg);
    };
    let c = &session.compte;
    let avatar = match crate::profil::comptes_minecraft(c).first() {
        Some((p, _)) => crate::profil::tete(&format!("/account/skin/{p}")),
        None => html! { span.initiale { (c.nom.chars().next().unwrap_or('?')) } },
    };
    let droit = |ic: maud::Markup, titre: &str, texte: &str| {
        html! { li { span.droit-ic { (ic) } div { strong { (titre) } span { (texte) } } } }
    };
    let msg = s.msg.as_deref().filter(|m| *m == "captcha").and_then(|m| pages::message(fr, m));
    let mut res = gabarit(
        fr,
        t(fr, "Autoriser", "Authorize"),
        html! {
            div.paire aria-hidden="true" {
                img.paire-app src="/assets/icone.png" alt="" width="56" height="56";
                span.liaison { i {} i {} i {} }
                span.paire-moi { (avatar) }
            }
            h1.titre-app { (app) }
            p.lg-sub { (t(fr, "veut accéder à ton Mist ID", "wants to access your Mist ID")) }
            (pages::bandeau(msg))
            div.qui {
                div { strong { (c.nom) } span { "@" (c.utilisateur) } }
                form method="post" action="/logout" {
                    input type="hidden" name="csrf" value=(session.csrf);
                    input type="hidden" name="suite" value=(id);
                    button.lien-action type="submit" { (t(fr, "Changer", "Switch")) }
                }
            }
            ul.droits {
                (droit(pages::icone::utilisateur(), t(fr, "Voir ton profil", "See your profile"),
                    t(fr, "Ton nom, ton @nom d'utilisateur et tes comptes Minecraft.", "Your name, your @username and your Minecraft accounts.")))
                @if installee {
                    (droit(pages::icone::lien(), t(fr, "Lier ton compte Minecraft", "Link your Minecraft account"),
                        t(fr, "Le pseudo hors ligne avec lequel tu joues, ou ton compte premium (vérifié par Mojang).", "The offline username you play with, or your premium account (verified by Mojang).")))
                    (droit(pages::icone::amis(), t(fr, "Te connecter au réseau Mistly", "Sign you in to the Mistly network"),
                        t(fr, "Amis, messages et statut en ligne.", "Friends, messages and online status.")))
                } @else if d.client == PANEL {
                    (droit(pages::icone::couronne(), t(fr, "Vérifier ton rôle", "Check your role"),
                        t(fr, "Seuls les Mist ID admins ouvrent le tableau de bord de l'équipe.", "Only admin Mist IDs can open the team dashboard.")))
                } @else {
                    (droit(pages::icone::alerte(), t(fr, "Signaler des bugs en ton nom", "Report bugs under your name"),
                        t(fr, "Ton nom s'affiche sur les bugs que tu signales. Rien d'autre n'est gardé.", "Your name shows on the bugs you report. Nothing else is kept.")))
                }
            }
            // un seul formulaire, donc un seul captcha ; refuser n'en demande pas
            form.accord.a-verifier method="post" action="/oauth/decision" {
                input type="hidden" name="csrf" value=(session.csrf);
                input type="hidden" name="demande" value=(id);
                (captcha::widget(&etat.config, fr, captcha::AUTORISATION))
                div.choix {
                    button.bouton.secondaire type="submit" name="accepter" value="0" { (t(fr, "Refuser", "Deny")) }
                    button.bouton type="submit" name="accepter" value="1" { (t(fr, "Autoriser", "Allow")) }
                }
            }
            p.lg-note {
                (pages::icone::cadenas())
                span { (t(fr, "Ton mot de passe Google ou Discord n'est jamais partagé. Retire l'accès quand tu veux : « Déconnecter partout » sur id.mistly.cc.",
                          "Your Google or Discord password is never shared. Remove access anytime: \u{201c}Sign out everywhere\u{201d} on id.mistly.cc.")) }
            }
        },
    );
    if etat.config.turnstile.is_some() {
        res.extensions_mut().insert(captcha::AvecCaptcha);
    }
    res
}

#[derive(Deserialize)]
pub struct Decision {
    csrf: String,
    demande: String,
    accepter: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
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
    // avant de prendre la demande : un captcha raté ne la perd pas
    if f.accepter == "1" && !captcha::verifier(&etat, f.captcha.as_deref(), captcha::AUTORISATION).await {
        return redirection(&format!("/oauth/continue?demande={}&msg=captcha", crate::outils::encoder(&f.demande)));
    }
    let Some(d) = etat.stockage.prendre_demande(&f.demande) else {
        return pages::erreur(fr, StatusCode::BAD_REQUEST, t(fr, "Cette demande a expiré : recommence la connexion.", "This request expired: start signing in again."));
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

pub(crate) fn erreur_oauth(statut: StatusCode, code: &str) -> Response {
    (statut, Json(json!({ "error": code }))).into_response()
}

pub fn jeton_acces(etat: &Etat, c: &Compte, client: &str) -> String {
    let t = maintenant();
    let mc: Vec<Value> = c.pseudos.iter().map(|p| json!({ "name": p, "uuid": uuid_hors_ligne(p) })).collect();
    let premium: Vec<Value> = c.premium.iter().map(|p| json!({ "name": p.nom, "uuid": p.uuid })).collect();
    etat.cle.signer(&json!({
        "iss": etat.config.url,
        "sub": c.id,
        "aud": AUDIENCE,
        "iat": t,
        "exp": t + DUREE_ACCES,
        "client_id": client,
        "name": c.nom,
        "username": c.utilisateur,
        "mc": mc,
        "premium": premium,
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
    let Some(client) = f.client_id.as_deref().and_then(application).filter(|a| !matches!(a.retour, Retour::Interne)) else {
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
            if !client.rafraichir {
                etat.stockage.noter_site(&compte.id);
                // le site : un jeton d'accès seulement, rien qui dure
                return Json(json!({ "access_token": jeton_acces(&etat, &compte, client.id), "token_type": "Bearer", "expires_in": DUREE_ACCES })).into_response();
            }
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
pub(crate) fn porteur(etat: &Etat, entetes: &HeaderMap) -> Option<(Compte, String)> {
    let v = entetes.get(header::AUTHORIZATION)?.to_str().ok()?;
    let jeton = v.strip_prefix("Bearer ")?;
    let r = etat.cle.verifier(jeton, maintenant())?;
    if r["iss"].as_str() != Some(etat.config.url.as_str()) || r["aud"].as_str() != Some(AUDIENCE) {
        return None;
    }
    let client = r["client_id"].as_str()?.to_string();
    // seulement les applications installées (le launcher) : un jeton fait pour mistly.cc (connexion
    // du bug tracker, ou envoyé par Mistly ID lui-même) ne lit ni ne change rien ici
    if !APPLICATIONS.iter().any(|a| a.id == client && a.rafraichir) {
        return None;
    }
    let c = etat.stockage.compte(r["sub"].as_str()?)?;
    c.banni.is_none().then_some((c, client))
}

/// `GET /api/me`
pub async fn moi(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, _)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let mc: Vec<Value> = c.pseudos.iter().map(|p| json!({ "name": p, "uuid": uuid_hors_ligne(p) })).collect();
    let premium: Vec<Value> = c.premium.iter().map(|p| json!({ "name": p.nom, "uuid": p.uuid })).collect();
    Json(json!({ "id": c.id, "name": c.nom, "username": c.utilisateur, "minecraft": mc, "premium": premium })).into_response()
}

/// `GET /api/users/{nom}` → `{ "username", "name", "minecraft": { "uuid", "name", "premium" } | null }` :
/// le joueur que le launcher ajoute en ami par son nom d'utilisateur (`@nom`), et le compte
/// Minecraft qui le représente sur le réseau Mistly (le premier compte premium prouvé, sinon le
/// premier pseudo hors ligne). Rien d'autre (ni Google, ni Discord, ni les autres comptes).
/// 404 pour un nom inconnu ou un compte banni ; 20 recherches par minute et par adresse.
pub async fn chercher_utilisateur(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Path(nom): Path<String>) -> Response {
    if !etat.debit.compter(Sorte::Recherche, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let introuvable = || (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response();
    let nom = nom.trim().trim_start_matches('@').to_ascii_lowercase();
    if !crate::stockage::utilisateur_valide(&nom) {
        return introuvable();
    }
    let Some(c) = etat.stockage.par_utilisateur(&nom).filter(|c| c.banni.is_none()) else {
        return introuvable();
    };
    let minecraft = c
        .premium
        .first()
        .map(|p| json!({ "uuid": p.uuid, "name": p.nom, "premium": true }))
        .or_else(|| c.pseudos.first().map(|p| json!({ "uuid": uuid_hors_ligne(p), "name": p, "premium": false })));
    let mut r = Json(json!({ "username": c.utilisateur, "name": c.nom, "minecraft": minecraft })).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    r
}

/// `POST /api/minecraft/premium/challenge` → `{ "serverId": "<40 hex>" }` : le launcher rejoint ce
/// « serveur » chez Mojang avec son compte Microsoft (le jeton Minecraft ne quitte jamais le
/// launcher), puis appelle `/api/minecraft/premium`.
pub async fn defi_premium(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, _)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    match etat.stockage.nouveau_defi(&c.id) {
        Some(d) => Json(json!({ "serverId": d })).into_response(),
        None => erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down"),
    }
}

/// `POST /api/minecraft/premium { "name": "…", "serverId": "…" }` : lie le compte premium que Mojang
/// confirme (`hasJoined`). Répond avec un jeton d'accès à jour.
pub async fn lier_premium(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    let ip = adresse(&entetes);
    if !etat.debit.compter(Sorte::Jeton, &ip) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, client)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let nom = corps["name"].as_str().unwrap_or("").trim();
    let defi = corps["serverId"].as_str().unwrap_or("");
    let refus = |statut: StatusCode, e: &str| (statut, Json(json!({ "error": e }))).into_response();
    if !crate::outils::pseudo_valide(nom) || !etat.stockage.prendre_defi(defi, &c.id) {
        return refus(StatusCode::BAD_REQUEST, "invalid");
    }
    let (nom, uuid) = match fournisseurs::a_rejoint(&etat.http, nom, defi).await {
        Ok(Some(x)) => x,
        Ok(None) => return refus(StatusCode::FORBIDDEN, "not_verified"),
        Err(()) => return refus(StatusCode::SERVICE_UNAVAILABLE, "mojang"),
    };
    match etat.stockage.lier_premium(&c.id, &nom, &uuid) {
        Ok(()) => {
            let Some(c) = etat.stockage.compte(&c.id) else {
                return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
            };
            Json(json!({ "access_token": jeton_acces(&etat, &c, &client), "expires_in": DUREE_ACCES, "name": nom, "uuid": uuid })).into_response()
        }
        Err(Refus::DejaLie) => refus(StatusCode::CONFLICT, "taken"),
        Err(Refus::TropDePseudos) => refus(StatusCode::CONFLICT, "too_many"),
        Err(_) => refus(StatusCode::FORBIDDEN, "denied"),
    }
}

/// `POST /api/minecraft { "name": "…" }` : lie ce pseudo hors ligne au compte (vérifié chez
/// Mojang : pas un compte premium). Répond avec un jeton d'accès à jour (qui contient le pseudo).
pub async fn lier_pseudo(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    let ip = adresse(&entetes);
    if !etat.debit.compter(Sorte::Jeton, &ip) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, client)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let pseudo = corps["name"].as_str().unwrap_or("").trim();
    match pages::ajouter_pseudo_au_compte(&etat, &c.id, pseudo, &ip).await {
        Ok(()) => {
            let Some(c) = etat.stockage.compte(&c.id) else {
                return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
            };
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

/// `DELETE /api/minecraft { "name": "…" }` : le launcher retire ce pseudo hors ligne du Mist ID
/// (le joueur l'a supprimé de ses comptes). Répond avec un jeton d'accès à jour.
pub async fn delier_pseudo(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, client)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let pseudo = corps["name"].as_str().unwrap_or("").trim();
    let _ = etat.stockage.retirer_pseudo(&c.id, pseudo);
    let Some(c) = etat.stockage.compte(&c.id) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    Json(json!({ "access_token": jeton_acces(&etat, &c, &client), "expires_in": DUREE_ACCES })).into_response()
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
    fn retour_exact_du_site() {
        let site = APPLICATIONS.iter().find(|a| a.id == "mistly-web").unwrap();
        let launcher = APPLICATIONS.iter().find(|a| a.id == "mistly-launcher").unwrap();
        assert!(retour_permis(site, "https://mistly.cc", "https://mistly.cc/bugs/auth/callback"));
        assert!(!retour_permis(site, "https://mistly.cc", "https://mistly.cc/bugs/auth/callback?x=1"));
        assert!(!retour_permis(site, "https://mistly.cc", "https://mistly.cc.evil.com/bugs/auth/callback"));
        assert!(!retour_permis(site, "https://mistly.cc", "https://mistly.cc/admin"));
        assert!(!retour_permis(site, "https://mistly.cc", "http://127.0.0.1:53682/callback"));
        assert!(!retour_permis(site, "http://mistly.cc", "http://mistly.cc/bugs/auth/callback"));
        assert!(!retour_permis(launcher, "https://mistly.cc", "https://mistly.cc/bugs/auth/callback"));
        assert!(retour_permis(launcher, "https://mistly.cc", "http://127.0.0.1:53682/callback"));
    }

    #[test]
    fn formes_pkce() {
        assert!(defi_valide("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(!defi_valide("court"));
        assert!(verifieur_valide("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert!(!verifieur_valide("trop-court"));
    }
}
