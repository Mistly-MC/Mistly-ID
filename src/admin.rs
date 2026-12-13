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
//! API d'administration (équipe Mistly), avec `Authorization: Bearer <MISTID_ADMIN_TOKEN>`.
//! Sans `MISTID_ADMIN_TOKEN`, elle répond 404. Après 5 essais ratés en une heure, une adresse
//! n'est plus écoutée pendant l'heure.
//!
//! - `GET /admin/api/account?id=…` ou `?minecraft=<pseudo>` : un compte
//! - `POST /admin/api/ban { "id" | "minecraft", "reason" }` : bannit (connexions fermées, jetons
//!   révoqués ; ses comptes Google et Discord ne peuvent plus créer de Mist ID)
//! - `POST /admin/api/unban { "id" }`
//! - `GET /admin/api/stats` : nombre de comptes

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::Etat;
use crate::debit::Sorte;
use crate::outils::{adresse, egal, empreinte, nettoyer};
use crate::stockage::Compte;

fn autorise(etat: &Etat, entetes: &HeaderMap) -> Result<(), Response> {
    let Some(attendu) = &etat.config.admin else { return Err(StatusCode::NOT_FOUND.into_response()) };
    let ip = adresse(entetes);
    if etat.debit.bloque(Sorte::EchecAdmin, &ip) {
        return Err(StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    let donne = entetes.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    // empreintes comparées : même longueur, temps constant
    if egal(&empreinte(donne), &empreinte(attendu)) {
        Ok(())
    } else {
        etat.debit.compter(Sorte::EchecAdmin, &ip);
        eprintln!("Admin : essai refusé");
        Err(StatusCode::UNAUTHORIZED.into_response())
    }
}

fn vue(c: &Compte, etat: &Etat) -> Value {
    json!({
        "id": c.id,
        "name": c.nom,
        "created": c.cree,
        "google": c.google.is_some(),
        "discord": c.discord,
        "minecraft": c.pseudos,
        "banned": c.banni.as_ref().map(|b| json!({ "reason": b.raison, "date": b.date })),
        "launchers": etat.stockage.connexions_actives(&c.id),
    })
}

#[derive(Deserialize)]
pub struct Recherche {
    id: Option<String>,
    minecraft: Option<String>,
}

fn trouver(etat: &Etat, id: Option<&str>, minecraft: Option<&str>) -> Option<Compte> {
    match (id, minecraft) {
        (Some(id), _) => etat.stockage.compte(id),
        (None, Some(p)) => etat.stockage.par_pseudo(p),
        _ => None,
    }
}

pub async fn compte(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Query(q): Query<Recherche>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    match trouver(&etat, q.id.as_deref(), q.minecraft.as_deref()) {
        Some(c) => Json(vue(&c, &etat)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn bannir(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    let Some(c) = trouver(&etat, corps["id"].as_str(), corps["minecraft"].as_str()) else { return StatusCode::NOT_FOUND.into_response() };
    let raison = nettoyer(corps["reason"].as_str().unwrap_or(""), 200);
    let _ = etat.stockage.bannir(&c.id, &raison);
    eprintln!("Admin : Mist ID {} banni", c.id);
    Json(json!({ "banned": c.id })).into_response()
}

pub async fn debannir(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    let Some(c) = trouver(&etat, corps["id"].as_str(), corps["minecraft"].as_str()) else { return StatusCode::NOT_FOUND.into_response() };
    let _ = etat.stockage.debannir(&c.id);
    eprintln!("Admin : Mist ID {} débanni", c.id);
    Json(json!({ "unbanned": c.id })).into_response()
}

pub async fn stats(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    Json(json!({ "accounts": etat.stockage.nombre() })).into_response()
}

// ───────────── Page de l'équipe : tous les Mist ID ─────────────
//
// `GET /admin` : la liste de tous les comptes (recherche, pages de 50), pour les Mist ID de
// l'équipe seulement (`MISTID_ADMINS`, identifiants séparés par des virgules), connectés comme
// tout le monde (Google ou Discord). Pour les autres, la page n'existe pas (404). Bannir et
// débannir passent par des formulaires vérifiés (origine et jeton anti-CSRF). Aucun identifiant
// Google ou Discord n'est affiché : seulement lequel des deux sert à se connecter.

use axum::Form;
use maud::{DOCTYPE, Markup, html};

const PAR_PAGE: usize = 50;

/// L'équipier connecté, sinon None.
fn equipier(etat: &Etat, entetes: &HeaderMap) -> Option<crate::pages::Connecte> {
    let s = crate::pages::connecte(etat, entetes)?;
    etat.config.admins.iter().any(|a| egal(a, &s.compte.id)).then_some(s)
}

#[derive(Deserialize)]
pub struct Filtre {
    q: Option<String>,
    page: Option<usize>,
    msg: Option<String>,
}

fn correspond(c: &Compte, q: &str) -> bool {
    let q = q.to_lowercase();
    c.id.to_lowercase() == q
        || c.nom.to_lowercase().contains(&q)
        || c.utilisateur.contains(&q)
        || c.pseudos.iter().any(|p| p.to_lowercase().contains(&q))
        || c.premium.iter().any(|p| p.nom.to_lowercase().contains(&q) || p.uuid == q)
}

pub async fn page(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Query(f): Query<Filtre>) -> Response {
    let Some(s) = equipier(&etat, &entetes) else {
        return crate::pages::introuvable(entetes).await;
    };
    let fr = crate::pages::francais(&entetes);
    let t = |a: &'static str, b: &'static str| if fr { a } else { b };
    let mut tous = etat.stockage.tous();
    tous.sort_by_key(|c| std::cmp::Reverse(c.cree));
    let total = tous.len();
    let bannis = tous.iter().filter(|c| c.banni.is_some()).count();
    let premium = tous.iter().filter(|c| !c.premium.is_empty()).count();
    let synchro = tous.iter().filter(|c| c.synchro).count();
    let launchers = tous.iter().filter(|c| etat.stockage.connexions_actives(&c.id) > 0).count();
    let q = f.q.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(|q| nettoyer(q, 64));
    let liste: Vec<&Compte> = tous.iter().filter(|c| q.as_deref().is_none_or(|q| correspond(c, q))).collect();
    let pages = liste.len().div_ceil(PAR_PAGE).max(1);
    let page = f.page.unwrap_or(1).clamp(1, pages);
    let lien = |p: usize| match &q {
        Some(q) => format!("/admin?q={}&page={p}", crate::outils::encoder(q)),
        None => format!("/admin?page={p}"),
    };
    let message = match f.msg.as_deref() {
        Some("banned") => Some(t("Compte banni : ses connexions sont fermées.", "Account banned: its sessions are closed.")),
        Some("unbanned") => Some(t("Compte débanni.", "Account unbanned.")),
        _ => None,
    };
    let stat = |n: usize, texte: &str| html! { div.stat { strong { (n) } span { (texte) } } };
    let contenu = html! {
        header.admin-haut {
            a.admin-logo href="/" { img src="/assets/icone.png" alt="" width="28" height="28"; span { "Mist ID · " (t("Équipe", "Team")) } }
            a.lien-action href={ (crate::pages::SITE) "/admin" } { "mistly.cc/admin" }
        }
        @if let Some(m) = message { p.flash.ok { (m) } }
        div.stats {
            (stat(total, t("comptes", "accounts")))
            (stat(premium, t("avec un compte premium", "with a premium account")))
            (stat(launchers, t("connectés à un launcher", "signed in to a launcher")))
            (stat(synchro, t("synchro activée", "sync on")))
            (stat(bannis, t("bannis", "banned")))
        }
        form.admin-recherche method="get" action="/admin" {
            input type="search" name="q" value=[q.as_deref()] placeholder=(t("Nom, @utilisateur, pseudo Minecraft ou Mist ID", "Name, @username, Minecraft name or Mist ID")) aria-label=(t("Rechercher", "Search"));
            button.bouton.secondaire type="submit" { (t("Rechercher", "Search")) }
        }
        p.discret { (liste.len()) " " (t("résultat(s)", "result(s)")) " · page " (page) " / " (pages) }
        div.admin-liste {
            @for c in liste.iter().skip((page - 1) * PAR_PAGE).take(PAR_PAGE) {
                @let n = etat.stockage.connexions_actives(&c.id);
                article class={ "admin-compte" @if c.banni.is_some() { " banni" } } {
                    div.admin-qui {
                        strong { (c.nom) }
                        span.discret { "@" (c.utilisateur) }
                        code { (c.id) }
                    }
                    div.admin-infos {
                        span { (if c.google.is_some() { "Google" } else if c.discord.is_some() { "Discord" } else { "—" }) " · " (t("créé ", "created ")) (crate::pages::il_y_a(fr, c.cree)) }
                        span {
                            @for p in &c.premium { span.badge.ok { (p.nom) } " " }
                            @for p in &c.pseudos { span.badge { (p) } " " }
                            @if c.premium.is_empty() && c.pseudos.is_empty() { span.discret { (t("aucun compte Minecraft", "no Minecraft account")) } }
                        }
                        span {
                            @if let Some(l) = &c.launcher { "v" (l.version) " · " (l.systeme) " · " (crate::pages::il_y_a(fr, l.vu)) }
                            @else { span.discret { (t("launcher jamais synchronisé", "launcher never synced")) } }
                            " · " (n) " " (t("connexion(s)", "session(s)"))
                            @if c.synchro { " · " (t("synchro", "sync")) }
                        }
                        @if let Some(b) = &c.banni { span.err { (t("Banni : ", "Banned: ")) (b.raison) } }
                    }
                    @if c.banni.is_some() {
                        form method="post" action="/admin/unban" {
                            input type="hidden" name="csrf" value=(s.csrf);
                            input type="hidden" name="id" value=(c.id);
                            button.lien-action type="submit" { (t("Débannir", "Unban")) }
                        }
                    } @else if c.id != s.compte.id {
                        details.admin-ban {
                            summary.lien-action.danger { (t("Bannir", "Ban")) }
                            form method="post" action="/admin/ban" {
                                input type="hidden" name="csrf" value=(s.csrf);
                                input type="hidden" name="id" value=(c.id);
                                input type="text" name="raison" maxlength="200" required placeholder=(t("Raison", "Reason"));
                                button.bouton.danger type="submit" { (t("Bannir", "Ban")) }
                            }
                        }
                    }
                }
            }
        }
        @if pages > 1 {
            nav.admin-pages {
                @if page > 1 { a.lien-action href=(lien(page - 1)) { (t("Précédente", "Previous")) } }
                @if page < pages { a.lien-action href=(lien(page + 1)) { (t("Suivante", "Next")) } }
            }
        }
    };
    page_equipe(fr, contenu)
}

fn page_equipe(fr: bool, contenu: Markup) -> Response {
    let page = html! {
        (DOCTYPE)
        html lang=(if fr { "fr" } else { "en" }) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                meta name="color-scheme" content="dark";
                title { "Mist ID · Admin" }
                link rel="icon" href="/assets/icone.png";
                link rel="stylesheet" href="/style.css";
            }
            body.admin { main.admin-main { (contenu) } }
        }
    };
    let mut res = page.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, axum::http::HeaderValue::from_static("text/html; charset=utf-8"));
    res.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    res
}

#[derive(Deserialize)]
pub struct Action {
    csrf: String,
    id: String,
    #[serde(default)]
    raison: String,
}

/// `POST /admin/ban` et `/admin/unban` : depuis la page de l'équipe.
async fn agir(etat: &Etat, entetes: &HeaderMap, f: &Action, bannir: bool) -> Response {
    let fr = crate::pages::francais(entetes);
    let Some(s) = crate::pages::formulaire_ok(etat, entetes, &f.csrf).filter(|s| etat.config.admins.iter().any(|a| egal(a, &s.compte.id))) else {
        return crate::pages::refuse(fr);
    };
    let Some(c) = etat.stockage.compte(&f.id) else { return crate::outils::redirection("/admin") };
    if bannir {
        if c.id == s.compte.id {
            return crate::outils::redirection("/admin");
        }
        let _ = etat.stockage.bannir(&c.id, &nettoyer(&f.raison, 200));
        eprintln!("Admin : Mist ID {} banni par {}", c.id, s.compte.id);
        crate::outils::redirection("/admin?msg=banned")
    } else {
        let _ = etat.stockage.debannir(&c.id);
        eprintln!("Admin : Mist ID {} débanni par {}", c.id, s.compte.id);
        crate::outils::redirection("/admin?msg=unbanned")
    }
}

pub async fn bannir_page(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Action>) -> Response {
    agir(&etat, &entetes, &f, true).await
}

pub async fn debannir_page(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Action>) -> Response {
    agir(&etat, &entetes, &f, false).await
}
