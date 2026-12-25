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
//! Le tableau de bord de l'équipe (`a0.mistly.cc`), sur sa propre adresse (`MISTID_PANEL_URL`).
//!
//! Les pages, la connexion et les sessions sont ici ; les données (joueurs, boutique, rapports,
//! bugs…) restent sur mistly.cc, qui les donne en JSON sur `/api/staff/…`. Chaque requête vers le
//! site porte un jeton signé par la clé privée de Mistly ID (audience `mistly-staff`), qui ne vaut
//! que pour cette requête (méthode, chemin, empreinte du corps), 30 secondes et une seule fois. Le
//! site n'a que la clé publique : aucun secret n'est partagé, et une faille du site public ne
//! donne ni mot de passe ni session de l'équipe.
//!
//! L'adresse du tableau de bord et celle des comptes ne se mélangent pas : une requête pour
//! `a0.mistly.cc` n'atteint jamais les routes des comptes, et l'inverse. Leurs cookies `__Host-`
//! sont propres à chaque adresse. Les scripts du tableau de bord n'existent que sur la sienne.
//!
//! Pour entrer : le mot de passe de l'équipe (`ADMIN_PASSWORD`), puis un Mist ID qui a le rôle admin
//! (même parcours que « Se connecter avec Mist ID » : code à usage unique, PKCE, lié au navigateur
//! qui a donné le mot de passe). Le rôle est revérifié à chaque requête.
//!
//! Tout commence à `/<MISTID_PANEL_PATH>` ; le reste de l'adresse répond 404, sans rien dire. Dans
//! le code et les vues, ce chemin s'écrit toujours `/admin` : il est remplacé à la sortie
//! ([`habiller`] et [`aiguillage`]).
//!
//! Sans `ADMIN_PASSWORD` (12 caractères ou plus), tout répond 404.

mod comptes;
mod icons;
mod modeles;
mod session;
mod vue;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use maud::Markup;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use crate::Etat;
use crate::admin::est_admin;
use crate::fournisseurs::defi;
use crate::outils::{adresse, aleatoire, ajouter_cookie, cookie, egal, encoder, formulaire, hex, maintenant, meme_origine, pseudo_valide, redirection};

use crate::stockage::Demande;

pub use session::Panel;

const COOKIE: &str = "mistly_staff";
/// Entre le mot de passe et Mist ID.
const COOKIE_ETAPE: &str = "mistly_staff_step";
/// Audience des jetons envoyés au site (celle des joueurs est `mistly`).
const AUDIENCE: &str = "mistly-staff";
/// Durée de vie d'un jeton (secondes).
const DUREE_JETON: u64 = 30;
/// Le plus gros formulaire : la base entière, depuis son éditeur.
const MAX_CORPS: usize = 64 * 1024 * 1024;
/// La plus grosse réponse du site : l'archive de tous les rapports.
const MAX_REPONSE: usize = 512 * 1024 * 1024;
/// En-tête des requêtes du rafraîchissement automatique (admin.js) : elles ne prolongent pas la
/// session.
const AUTO: &str = "x-mistly-auto";

const BASE_CSS: &str = include_str!("../../public/panel/base.css");
const ADMIN_CSS: &str = include_str!("../../public/panel/admin.css");
const ADMIN_JS: &str = include_str!("../../public/panel/admin.js");

/// Version des fichiers (`?v=`) : elle change avec leur contenu, le navigateur peut donc les garder.
static VERSION: LazyLock<String> = LazyLock::new(|| crate::outils::empreinte(&format!("{BASE_CSS}{ADMIN_CSS}{ADMIN_JS}"))[..10].to_string());

/// L'hôte demandé, en minuscules (avec son port s'il en a un).
fn hote(req: &Request) -> Option<String> {
    req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).map(str::to_string).or_else(|| req.uri().authority().map(|a| a.to_string())).map(|h| h.to_ascii_lowercase())
}

/// Avant les routes des comptes : ce qui arrive sur l'adresse du tableau de bord reste ici.
pub async fn aiguillage(State(etat): State<Arc<Etat>>, req: Request, suite: Next) -> Response {
    let ici = etat.config.panel.split_once("://").map(|(_, h)| h);
    if ici.is_none() || hote(&req).as_deref() != ici {
        return suite.run(req).await;
    }
    let fixe = req.uri().query().is_some_and(|q| q.starts_with("v=")) || req.uri().path().contains("/assets/");
    let mut res = match tokio::time::timeout(Duration::from_secs(60), servir(etat.clone(), req)).await {
        Ok(r) => r,
        Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    let fixe = fixe && res.status().is_success();
    let h = res.headers_mut();
    if let Some(suite) = h.get(header::LOCATION).and_then(|l| l.to_str().ok()).and_then(|l| l.strip_prefix("/admin"))
        && let Ok(l) = HeaderValue::from_str(&format!("/{}{suite}", etat.config.chemin_panel))
    {
        h.insert(header::LOCATION, l);
    }
    entetes(&etat, h, fixe);
    res
}

/// En-têtes de sécurité : scripts de cette adresse seulement (aucun en ligne), jamais en cache,
/// jamais indexé, jamais dans un cadre. Les images des bugs viennent du site.
fn entetes(etat: &Etat, h: &mut HeaderMap, fixe: bool) {
    let csp = format!(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: {}; font-src 'self'; connect-src 'self'; \
         form-action 'self' {}; frame-ancestors 'none'; base-uri 'none'",
        etat.config.site, etat.config.url
    );
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    let cache = if fixe { "public, max-age=31536000, immutable" } else { "no-store" };
    for (nom, valeur) in [
        ("cache-control", cache),
        ("strict-transport-security", "max-age=63072000; includeSubDomains"),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("x-robots-tag", "noindex, nofollow"),
        ("referrer-policy", "same-origin"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        ("permissions-policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=()"),
    ] {
        h.insert(nom, HeaderValue::from_static(valeur));
    }
}

fn texte(genre: &'static str, contenu: &'static str) -> Response {
    ([(header::CONTENT_TYPE, genre)], contenu).into_response()
}

async fn servir(etat: Arc<Etat>, req: Request) -> Response {
    let p = &etat.panel;
    if !p.actif() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let complet = req.uri().path().to_string();
    let Some(reste) = complet.strip_prefix('/').and_then(|c| c.strip_prefix(etat.config.chemin_panel.as_str())).filter(|r| r.is_empty() || r.starts_with('/')) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let reste = if reste == "/" { "" } else { reste };
    let get = req.method() == Method::GET;
    if !get && req.method() != Method::POST {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let entetes = req.headers().clone();
    // un formulaire vient toujours de nos pages (connexion comprise)
    if !get && !meme_origine(&entetes, &etat.config.panel) {
        return (StatusCode::FORBIDDEN, "Origin refused").into_response();
    }
    if get {
        match reste {
            "/css/base.css" => return texte("text/css; charset=utf-8", BASE_CSS),
            "/css/admin.css" => return texte("text/css; charset=utf-8", ADMIN_CSS),
            "/js/admin.js" => return texte("text/javascript; charset=utf-8", ADMIN_JS),
            _ => {}
        }
        if let Some(f) = reste.strip_prefix("/assets/") {
            return crate::pages::ressource(Path(f.to_string())).await;
        }
    }
    let jeton = cookie(&entetes, &etat.config.nom_cookie(COOKIE));
    let session = jeton.as_deref().and_then(|j| p.session(j, get && entetes.contains_key(AUTO))).and_then(|(id, csrf)| {
        // rôle retiré, compte banni ou supprimé : la session ne vaut plus rien
        etat.stockage.compte(&id).filter(|c| est_admin(&etat, c)).map(|c| (c, csrf))
    });
    if reste == "/login" {
        return match (get, session) {
            (true, Some(_)) => redirection("/admin"),
            (true, None) => habiller(&etat, vue::connexion(parametre(req.uri(), "err").as_deref()), None),
            _ => connexion(&etat, &entetes, req).await,
        };
    }
    if get && reste == "/auth" {
        return retour_mist_id(&etat, &entetes, req.uri());
    }
    let (Some(jeton), Some((moi, csrf))) = (jeton, session) else { return redirection("/admin/login") };
    if get && let Some(pseudo) = reste.strip_prefix("/skin/") {
        return skin(&etat, pseudo).await;
    }
    if !chemin_simple(reste) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let ip = adresse(&entetes);
    let mut res = if get && reste == "/mistid" {
        habiller(&etat, comptes::page(&etat, &moi, req.uri()), Some(&csrf))
    } else if get {
        let requete = requete_du_site(req.uri());
        match demander(&etat, Method::GET, &format!("{reste}{requete}"), String::new(), &ip).await {
            Ok(r) => rendre(&etat, r, req.uri(), &csrf).await,
            Err(e) => panne(&etat, &csrf, e),
        }
    } else {
        // les champs de nos formulaires, sans le jeton anti-CSRF (il ne quitte pas Mistly ID)
        let Ok(corps) = axum::body::to_bytes(req.into_body(), MAX_CORPS).await else { return StatusCode::PAYLOAD_TOO_LARGE.into_response() };
        let champs = lire_formulaire(&corps);
        if !champs.iter().any(|(k, v)| k == "csrf" && egal(v, &csrf)) {
            return retour("/admin", false, "This page had expired: try again.");
        }
        if reste == "/logout" {
            p.fermer(&jeton);
            noter(&etat, &ip, &format!("Signed out (@{})", moi.utilisateur));
            let mut res = redirection("/admin/login");
            ajouter_cookie(&mut res, &poser(&etat, "", 0));
            return res;
        }
        let paires: Vec<(&str, &str)> = champs.iter().filter(|(k, _)| k != "csrf").map(|(k, v)| (k.as_str(), v.as_str())).collect();
        if reste == "/mistid" {
            comptes::agir(&etat, &moi, &ip, &paires)
        } else {
            match demander(&etat, Method::POST, reste, formulaire(&paires), &ip).await {
                Ok(r) => rendre(&etat, r, &Uri::from_static("/admin"), &csrf).await,
                Err(e) => panne(&etat, &csrf, e),
            }
        }
    };
    // chaque page ou action prolonge la session ; le rafraîchissement automatique, non
    if !entetes.contains_key(AUTO) {
        ajouter_cookie(&mut res, &poser(&etat, &jeton, session::INACTIVITE));
    }
    res
}

/// Le cookie de session : `__Host-` (cette adresse seulement), illisible des scripts, jamais
/// envoyé depuis un autre site.
fn poser(etat: &Etat, valeur: &str, max_age: u64) -> String {
    poser_nom(etat, COOKIE, valeur, max_age)
}

fn poser_nom(etat: &Etat, nom: &str, valeur: &str, max_age: u64) -> String {
    let secure = if etat.config.dev { "" } else { "; Secure" };
    format!("{}={valeur}; Path=/; Max-Age={max_age}; HttpOnly{secure}; SameSite=Strict", etat.config.nom_cookie(nom))
}

// ───────────── Connexion ─────────────

async fn connexion(etat: &Arc<Etat>, entetes: &HeaderMap, req: Request) -> Response {
    let ip = adresse(entetes);
    let p = &etat.panel;
    if let Some(reste) = p.bloquee(&ip) {
        let minutes = reste.as_secs().div_ceil(60);
        return retour("/admin/login", false, &format!("Too many wrong passwords: this address is blocked for {minutes} more minute(s)."));
    }
    let Ok(corps) = axum::body::to_bytes(req.into_body(), 4 * 1024).await else { return StatusCode::PAYLOAD_TOO_LARGE.into_response() };
    let essai = lire_formulaire(&corps).into_iter().find(|(k, _)| k == "password").map(|(_, v)| v).unwrap_or_default();
    if !p.mot_de_passe_juste(&essai) {
        eprintln!("Tableau de bord : mot de passe refusé");
        noter(etat, &ip, "Failed sign-in (wrong password)");
        if let Some(d) = p.rate(&ip) {
            let minutes = d.as_secs() / 60;
            noter(etat, &ip, &format!("Address blocked for {minutes} min (too many wrong passwords)"));
            return retour("/admin/login", false, &format!("Too many wrong passwords: this address is blocked for {minutes} minutes."));
        }
        return retour("/admin/login", false, "Wrong password.");
    }
    p.reussi(&ip);
    // deuxième étape : prouver son Mist ID, dans ce navigateur
    let (etat_app, verifieur) = (aleatoire(24), aleatoire(32));
    let demande = Demande {
        client: crate::oauth::PANEL.into(),
        redirection: adresse_retour(etat),
        etat: etat_app.clone(),
        defi: defi(&verifieur),
        expire: maintenant() + session::DUREE_ETAPE,
    };
    let Some(id) = etat.stockage.nouvelle_demande(demande) else { return retour("/admin/login", false, "Too busy: try again in a moment.") };
    let mut res = redirection(&format!("{}/oauth/continue?demande={id}", etat.config.url));
    ajouter_cookie(&mut res, &poser_nom(etat, COOKIE_ETAPE, &p.commencer_etape(etat_app, verifieur), session::DUREE_ETAPE));
    res
}

/// Où Mist ID renvoie après l'accord du compte.
fn adresse_retour(etat: &Etat) -> String {
    format!("{}/{}/auth", etat.config.panel, etat.config.chemin_panel)
}

/// `GET /auth` : retour de Mist ID. La session ne s'ouvre que pour le navigateur qui a donné le mot
/// de passe, avec un code à usage unique, et un compte qui a le rôle admin.
fn retour_mist_id(etat: &Arc<Etat>, entetes: &HeaderMap, uri: &Uri) -> Response {
    let refus = |message: &str| {
        let mut res = retour("/admin/login", false, message);
        ajouter_cookie(&mut res, &poser_nom(etat, COOKIE_ETAPE, "", 0));
        res
    };
    let etape = cookie(entetes, &etat.config.nom_cookie(COOKIE_ETAPE)).and_then(|j| etat.panel.prendre_etape(&j));
    let Some(etape) = etape.filter(|e| parametre(uri, "state").is_some_and(|s| egal(&s, &e.etat))) else {
        return refus("This sign-in expired: start again.");
    };
    if parametre(uri, "error").is_some() {
        return refus("Sign-in cancelled.");
    }
    let code = parametre(uri, "code").and_then(|c| etat.stockage.prendre_code(&c));
    let compte = code
        .filter(|c| c.client == crate::oauth::PANEL && c.redirection == adresse_retour(etat) && egal(&c.defi, &defi(&etape.verifieur)))
        .and_then(|c| etat.stockage.compte(&c.compte));
    let Some(c) = compte else { return refus("This sign-in expired: start again.") };
    let ip = adresse(entetes);
    if !est_admin(etat, &c) {
        noter(etat, &ip, &format!("Sign-in refused: right password, but @{} is not an admin", c.utilisateur));
        return refus("This Mist ID is not an admin.");
    }
    noter(etat, &ip, &format!("Signed in to the dashboard (@{})", c.utilisateur));
    etat.stockage.noter_panel(&c.id);
    let mut res = redirection("/admin");
    ajouter_cookie(&mut res, &poser_nom(etat, COOKIE_ETAPE, "", 0));
    ajouter_cookie(&mut res, &poser(etat, &etat.panel.ouvrir(&c.id), session::INACTIVITE));
    res
}

/// Note au journal du tableau de bord (gardé avec les données du site), sans attendre la réponse.
fn noter(etat: &Arc<Etat>, ip: &str, quoi: &str) {
    let (etat, ip, corps) = (etat.clone(), ip.to_string(), formulaire(&[("text", quoi)]));
    tokio::spawn(async move {
        if demander(&etat, Method::POST, "/log", corps, &ip).await.is_err() {
            eprintln!("Tableau de bord : journal du site injoignable");
        }
    });
}

// ───────────── Le site ─────────────

/// Pourquoi une page n'a pas pu être remplie.
#[derive(Clone, Copy)]
enum Panne {
    /// mistly.cc ne répond pas
    Injoignable,
    /// mistly.cc ne reconnaît pas nos jetons, ou n'a pas cette page
    Refus,
    /// Réponse d'une autre version du site
    Illisible,
}

/// Les revendications d'un ordre de l'équipe, pour une requête exacte.
fn ordre(etat: &Etat, methode: &Method, chemin: &str, corps: &[u8], ip: &str) -> String {
    let t = maintenant();
    etat.cle.signer(&json!({
        "iss": etat.config.url, "aud": AUDIENCE, "sub": "staff", "iat": t, "exp": t + DUREE_JETON, "jti": aleatoire(18),
        "htm": methode.as_str(), "htu": chemin, "ip": ip,
        "bh": hex(ring::digest::digest(&ring::digest::SHA256, corps).as_ref()),
    }))
}

/// Une requête signée vers `/api/staff…` du site.
async fn demander(etat: &Etat, methode: Method, chemin: &str, corps: String, ip: &str) -> Result<reqwest::Response, Panne> {
    let url = reqwest::Url::parse(&format!("{}/api/staff{chemin}", etat.config.site)).map_err(|_| Panne::Refus)?;
    // l'adresse signée est celle qui part vraiment (après encodage)
    let exact = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_string(),
    };
    let jeton = ordre(etat, &methode, &exact, corps.as_bytes(), ip);
    let mut r = etat.http.request(methode.clone(), url).bearer_auth(jeton).timeout(Duration::from_secs(50));
    if methode == Method::POST {
        r = r.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(corps);
    }
    let r = r.send().await.map_err(|_| Panne::Injoignable)?;
    match r.status() {
        s if s.is_success() => Ok(r),
        s if s.is_server_error() => Err(Panne::Injoignable),
        _ => Err(Panne::Refus),
    }
}

/// La réponse du site, en page : une vue à remplir, un retour avec un message, ou un fichier.
async fn rendre(etat: &Etat, mut r: reqwest::Response, uri: &Uri, csrf: &str) -> Response {
    let genre = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let fichier = r.headers().get(header::CONTENT_DISPOSITION).cloned();
    let mut octets = Vec::new();
    loop {
        match r.chunk().await {
            Ok(Some(c)) if octets.len() + c.len() <= MAX_REPONSE => octets.extend_from_slice(&c),
            Ok(None) => break,
            _ => return panne(etat, csrf, Panne::Injoignable),
        }
    }
    if let Some(f) = fichier {
        // seulement les deux archives, toujours téléchargées (jamais affichées)
        let genre = if genre.starts_with("application/zip") { "application/zip" } else { "application/json" };
        let mut res = ([(header::CONTENT_TYPE, genre)], Bytes::from(octets)).into_response();
        if f.as_bytes().starts_with(b"attachment") {
            res.headers_mut().insert(header::CONTENT_DISPOSITION, f);
        }
        return res;
    }
    let Ok(v) = serde_json::from_slice::<Value>(&octets) else { return panne(etat, csrf, Panne::Illisible) };
    if let Some(vers) = v["to"].as_str() {
        // seulement une page du tableau de bord
        let vers = if vers.starts_with("/admin") && !vers.contains(['\\', '\r', '\n']) { vers } else { "/admin" };
        return retour(vers, v["ok"].as_bool().unwrap_or(false), v["message"].as_str().unwrap_or(""));
    }
    let Some(nom) = v["view"].as_str() else {
        // les chiffres en direct (admin.js)
        return ([(header::CONTENT_TYPE, "application/json")], Body::from(octets)).into_response();
    };
    let (ok, err) = (parametre(uri, "ok"), parametre(uri, "err"));
    let flash = vue::Flash { ok: ok.as_deref(), err: err.as_deref() };
    match vue::page(nom, v["data"].clone(), &flash, &etat.stockage) {
        Some(m) => habiller(etat, m, Some(csrf)),
        None => panne(etat, csrf, Panne::Illisible),
    }
}

fn panne(etat: &Etat, csrf: &str, p: Panne) -> Response {
    let (statut, message) = match p {
        Panne::Injoignable => (StatusCode::BAD_GATEWAY, "mistly.cc isn't answering. Try again in a moment."),
        Panne::Refus => (StatusCode::NOT_FOUND, "mistly.cc doesn't know this page, or refused the request. If every page says this, check MISTID_PUBLIC_KEY on the website."),
        Panne::Illisible => (StatusCode::BAD_GATEWAY, "Unexpected answer from mistly.cc: the website and this dashboard may be on different versions."),
    };
    let mut res = habiller(etat, vue::panne(message), Some(csrf));
    *res.status_mut() = statut;
    res
}

/// Une page prête à partir : le jeton anti-CSRF dans chaque formulaire POST, et le vrai chemin du
/// tableau de bord devant chaque adresse. Le texte des joueurs est échappé par maud : `<form` et
/// `="` ne peuvent venir que de nos vues.
fn habiller(etat: &Etat, page: Markup, csrf: Option<&str>) -> Response {
    let chemin = &etat.config.chemin_panel;
    let mut html = page.into_string();
    for (avant, apres) in [("=\"/admin", ""), ("=\"/css/", "/css/"), ("=\"/js/", "/js/"), ("=\"/assets/", "/assets/")] {
        html = html.replace(avant, &format!("=\"/{chemin}{apres}"));
    }
    let csrf = csrf.unwrap_or_default();
    let mut sortie = String::with_capacity(html.len() + 2048);
    let mut reste = html.as_str();
    while let Some(i) = reste.find("<form") {
        let Some(fin) = reste[i..].find('>').map(|f| i + f + 1) else { break };
        sortie.push_str(&reste[..fin]);
        if !csrf.is_empty() && reste[i..fin].contains("method=\"post\"") {
            sortie.push_str(&format!("<input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">"));
        }
        reste = &reste[fin..];
    }
    sortie.push_str(reste);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], sortie).into_response()
}

/// La tête d'un joueur : son skin, relayé par le site (pour l'équipe connectée seulement).
async fn skin(etat: &Etat, pseudo: &str) -> Response {
    if !pseudo_valide(pseudo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match crate::profil::skin(etat, pseudo).await {
        Some(s) => ([(header::CONTENT_TYPE, "image/png")], s.png.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ───────────── Adresses et formulaires ─────────────

/// Retour à une page avec un message (`?ok=` ou `?err=`).
fn retour(chemin: &str, ok: bool, message: &str) -> Response {
    let sep = if chemin.contains('?') { '&' } else { '?' };
    redirection(&format!("{chemin}{sep}{}={}", if ok { "ok" } else { "err" }, encoder(message)))
}

/// Un chemin du tableau de bord : lettres, chiffres, `-`, `_`, `.` et `/`, sans remonter.
fn chemin_simple(c: &str) -> bool {
    c.len() <= 200 && !c.contains("..") && !c.contains("//") && c.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

/// La requête à transmettre au site, sans nos messages (`ok`, `err`).
fn requete_du_site(uri: &Uri) -> String {
    let q: Vec<&str> = uri.query().unwrap_or("").split('&').filter(|p| !p.is_empty() && !p.starts_with("ok=") && !p.starts_with("err=")).collect();
    if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) }
}

fn parametre(uri: &Uri, nom: &str) -> Option<String> {
    lire_formulaire(uri.query()?.as_bytes()).into_iter().find(|(k, _)| k == nom).map(|(_, v)| v)
}

/// Champs d'un corps `application/x-www-form-urlencoded`, dans l'ordre.
fn lire_formulaire(o: &[u8]) -> Vec<(String, String)> {
    fn decoder(o: &[u8]) -> String {
        let chiffre = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        let mut s = Vec::with_capacity(o.len());
        let mut i = 0;
        while i < o.len() {
            match (o[i], o.get(i + 1).copied().and_then(chiffre), o.get(i + 2).copied().and_then(chiffre)) {
                (b'%', Some(a), Some(b)) => {
                    s.push(a << 4 | b);
                    i += 2;
                }
                (b'+', ..) => s.push(b' '),
                (b, ..) => s.push(b),
            }
            i += 1;
        }
        String::from_utf8_lossy(&s).into_owned()
    }
    o.split(|b| *b == b'&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let i = p.iter().position(|b| *b == b'=').unwrap_or(p.len());
            (decoder(&p[..i]), decoder(p.get(i + 1..).unwrap_or(&[])))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use maud::html;

    #[test]
    fn formulaires() {
        let l = lire_formulaire("a=1+2&b=%C3%A9%26&c&a=x%3Dy&d=50%".as_bytes());
        let l: Vec<(&str, &str)> = l.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(l, [("a", "1 2"), ("b", "é&"), ("c", ""), ("a", "x=y"), ("d", "50%")]);
        // aller-retour
        assert_eq!(lire_formulaire(formulaire(&[("t", "a&b=c +é\n")]).as_bytes()), [("t".to_string(), "a&b=c +é\n".to_string())]);
    }

    #[test]
    fn chemins() {
        assert!(chemin_simple("") && chemin_simple("/players/abc") && chemin_simple("/reports.zip"));
        assert!(!chemin_simple("/../client/login") && !chemin_simple("//evil") && !chemin_simple("/%2e%2e") && !chemin_simple("/@evil"));
        assert_eq!(requete_du_site(&"/admin/players?q=a&ok=Saved&page=2".parse().unwrap()), "?q=a&page=2");
        assert_eq!(requete_du_site(&"/admin?err=x".parse().unwrap()), "");
    }

    #[tokio::test]
    async fn habiller_les_pages() {
        let (etat, dossier) = crate::tests::etat();
        let page = html! { a href="/admin/players" { "=\"/admin" } form method="get" { } form.x method="post" action="/admin/a" { p { "<form method=\"post\">" } } };
        let res = habiller(&etat, page, Some("JETON"));
        let corps = axum::body::to_bytes(res.into_body(), 4096).await.unwrap();
        let html = String::from_utf8_lossy(&corps);
        // un seul jeton : les formulaires POST de nos vues, pas le texte échappé
        assert_eq!(html.matches("JETON").count(), 1);
        assert!(html.contains("action=\"/secret-1234/a\"><input type=\"hidden\" name=\"csrf\""));
        // le vrai chemin dans les adresses, le texte intact
        assert!(html.contains("href=\"/secret-1234/players\"") && html.contains("=&quot;/admin"));
        let _ = std::fs::remove_dir_all(dossier);
    }
}
