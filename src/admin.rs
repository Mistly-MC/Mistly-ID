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
    use crate::pages::icone;
    let stat = |ic: Markup, n: usize, texte: &str, sorte: &str| {
        html! { div class={ "adm-stat " (sorte) } { span.adm-stat-ic { (ic) } div { strong { (n) } span { (texte) } } } }
    };
    let contenu = html! {
        header.adm-hero {
            div.adm-ciel aria-hidden="true" { (maud::PreEscaped(crate::pages::SCENE.as_str())) }
            div.adm-barre {
                a.adm-logo href="/" { img src="/assets/icone.png" alt="" width="30" height="30"; span { "Mist ID" } span.badge.ok { (t("Équipe", "Team")) } }
                nav.adm-liens {
                    a href={ (crate::pages::SITE) "/admin" } { "mistly.cc/admin" }
                    a href="/" { (t("Mon profil", "My profile")) }
                }
            }
            div.adm-titre {
                h1 { (t("Utilisateurs", "Users")) }
                p { (t("Tous les Mist ID : comptes Minecraft, launcher, bannissements.", "Every Mist ID: Minecraft accounts, launcher, bans.")) }
            }
            div.adm-stats {
                (stat(icone::amis(), total, t("comptes", "accounts"), ""))
                (stat(icone::couronne(), premium, t("avec un compte premium", "with a premium account"), ""))
                (stat(icone::ecran(), launchers, t("connectés à un launcher", "signed in to a launcher"), ""))
                (stat(icone::synchro(), synchro, t("synchro activée", "sync on"), ""))
                (stat(icone::alerte(), bannis, t("bannis", "banned"), if bannis > 0 { "rouge" } else { "" }))
            }
        }
        @if let Some(m) = message { div.flash.ok role="status" { (icone::coche()) span { (m) } } }
        form.adm-recherche method="get" action="/admin" role="search" {
            label.adm-champ {
                (icone::loupe())
                input type="text" name="q" value=[q.as_deref()] placeholder=(t("Nom, @utilisateur, pseudo Minecraft ou Mist ID", "Name, @username, Minecraft name or Mist ID")) aria-label=(t("Rechercher", "Search")) autocomplete="off" spellcheck="false";
            }
            button.bouton.petit type="submit" { (t("Rechercher", "Search")) }
            @if q.is_some() { a.adm-effacer href="/admin" { (t("Effacer", "Clear")) } }
        }
        p.adm-compte { strong { (liste.len()) } " " (t("compte(s)", "account(s)")) @if pages > 1 { " · page " (page) " / " (pages) } }
        div.adm-table {
            div.adm-entete {
                span { (t("Utilisateur", "User")) }
                span { (t("Connexion", "Sign-in")) }
                span { "Minecraft" }
                span { "Launcher" }
                span {}
            }
            @if liste.is_empty() { p.adm-vide { (t("Aucun compte ne correspond.", "No account matches.")) } }
            @for c in liste.iter().skip((page - 1) * PAR_PAGE).take(PAR_PAGE) {
                @let n = etat.stockage.connexions_actives(&c.id);
                @let initiale = c.nom.chars().find(|x| x.is_alphanumeric()).map_or('?', |x| x.to_ascii_uppercase());
                article class={ "adm-ligne" @if c.banni.is_some() { " banni" } } {
                    div.adm-qui {
                        span.adm-av aria-hidden="true" { (initiale) }
                        div {
                            strong { (c.nom) @if c.id == s.compte.id { " " span.badge { (t("toi", "you")) } } }
                            span { "@" (c.utilisateur) }
                            code { (c.id) }
                        }
                    }
                    div.adm-col {
                        span.adm-fourn {
                            @if c.google.is_some() { (icone::google()) "Google" } @else if c.discord.is_some() { (icone::discord()) "Discord" } @else { "—" }
                        }
                        span.adm-discret { (t("créé ", "created ")) (crate::pages::il_y_a(fr, c.cree)) }
                    }
                    div.adm-col.adm-mc {
                        @for p in &c.premium { span.badge.ok title="premium" { (p.nom) } }
                        @for p in &c.pseudos { span.badge title=(t("hors ligne", "offline")) { (p) } }
                        @if c.premium.is_empty() && c.pseudos.is_empty() { span.adm-discret { "—" } }
                    }
                    div.adm-col {
                        @if let Some(l) = &c.launcher {
                            span { "v" (l.version) span.adm-discret { " · " (l.systeme) } }
                            span.adm-discret { (crate::pages::il_y_a(fr, l.vu)) " · " (n) " " (t("connexion(s)", "session(s)")) @if c.synchro { " · sync" } }
                        } @else {
                            span.adm-discret { (t("jamais synchronisé", "never synced")) }
                            span.adm-discret { (n) " " (t("connexion(s)", "session(s)")) }
                        }
                    }
                    div.adm-actions {
                        @if let Some(b) = &c.banni {
                            span.adm-raison title=(b.raison) { (t("Banni", "Banned")) @if !b.raison.is_empty() { " : " (b.raison) } }
                            form method="post" action="/admin/unban" {
                                input type="hidden" name="csrf" value=(s.csrf);
                                input type="hidden" name="id" value=(c.id);
                                button.lien-action type="submit" { (t("Débannir", "Unban")) }
                            }
                        } @else if c.id != s.compte.id {
                            details.adm-ban {
                                summary.lien-action.danger { (t("Bannir", "Ban")) }
                                form method="post" action="/admin/ban" {
                                    input type="hidden" name="csrf" value=(s.csrf);
                                    input type="hidden" name="id" value=(c.id);
                                    input type="text" name="raison" maxlength="200" required placeholder=(t("Raison", "Reason")) aria-label=(t("Raison", "Reason"));
                                    button.bouton.petit.danger type="submit" { (t("Bannir", "Ban")) }
                                }
                            }
                        }
                    }
                }
            }
        }
        @if pages > 1 {
            nav.adm-pages {
                @if page > 1 { a.bouton.petit.secondaire href=(lien(page - 1)) { (t("← Précédente", "← Previous")) } } @else { span {} }
                @if page < pages { a.bouton.petit.secondaire href=(lien(page + 1)) { (t("Suivante →", "Next →")) } }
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
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href="/style.css";
            }
            body.admin { main.adm { (contenu) } }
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
