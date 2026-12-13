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
//! Les pages : connexion, compte (nom, pseudos Minecraft hors ligne, Google et Discord liés,
//! déconnexion partout, export et suppression des données). Aucun script : des formulaires
//! seulement, chacun avec son jeton anti-CSRF, envoyés depuis notre origine.

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, html};
use serde::Deserialize;
use std::sync::Arc;

use crate::Etat;
use crate::debit::Sorte;
use crate::fournisseurs;
use crate::outils::{adresse, ajouter_cookie, aleatoire, cookie, egal, meme_origine, nettoyer, pseudo_valide, redirection};
use crate::stockage::{But, Compte, Fournisseur, MAX_PSEUDOS, Refus};

pub const COOKIE_SESSION: &str = "mistid";
const COOKIE_LIEN: &str = "mistid-login";

// ───────────── Langue ─────────────

/// Français si le navigateur le préfère, sinon anglais.
pub fn francais(entetes: &HeaderMap) -> bool {
    entetes
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|l| l.trim().to_ascii_lowercase().starts_with("fr"))
}

pub fn t<'a>(fr: bool, francais: &'a str, anglais: &'a str) -> &'a str {
    if fr { francais } else { anglais }
}

// ───────────── Gabarit ─────────────

pub const STYLE: &str = include_str!("../public/style.css");

pub async fn style() -> Response {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE).into_response()
}

pub fn gabarit(fr: bool, titre: &str, contenu: Markup) -> Response {
    let page = html! {
        (DOCTYPE)
        html lang=(t(fr, "fr", "en")) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                title { (titre) " · Mistly ID" }
                link rel="stylesheet" href="/style.css";
            }
            body {
                main {
                    div class="marque" { span class="logo" { "◆" } " Mistly ID" }
                    (contenu)
                }
                footer {
                    a href="https://mistly.cc/legal/privacy" { (t(fr, "Confidentialité", "Privacy")) }
                    " · "
                    a href="https://mistly.cc" { "mistly.cc" }
                }
            }
        }
    };
    let mut res = page.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res
}

pub fn erreur(fr: bool, statut: StatusCode, message: &str) -> Response {
    let mut res = gabarit(
        fr,
        t(fr, "Erreur", "Error"),
        html! {
            h1 { (t(fr, "Oups", "Oops")) }
            p class="erreur" { (message) }
            a class="bouton secondaire" href="/" { (t(fr, "Retour", "Back")) }
        },
    );
    *res.status_mut() = statut;
    res
}

pub async fn introuvable(entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    erreur(fr, StatusCode::NOT_FOUND, t(fr, "Cette page n'existe pas.", "This page doesn't exist."))
}

// ───────────── Session ─────────────

pub struct Connecte {
    pub cookie: String,
    pub compte: Compte,
    pub csrf: String,
}

pub fn connecte(etat: &Etat, entetes: &HeaderMap) -> Option<Connecte> {
    let c = cookie(entetes, &etat.config.nom_cookie(COOKIE_SESSION))?;
    let (compte, csrf) = etat.stockage.session(&c)?;
    Some(Connecte { cookie: c, compte, csrf })
}

/// Formulaire envoyé par une page à nous, avec le bon jeton anti-CSRF.
fn formulaire_ok(etat: &Etat, entetes: &HeaderMap, csrf: &str) -> Option<Connecte> {
    if !meme_origine(entetes, &etat.config.url) {
        return None;
    }
    let s = connecte(etat, entetes)?;
    egal(&s.csrf, csrf).then_some(s)
}

fn refuse(fr: bool) -> Response {
    erreur(fr, StatusCode::FORBIDDEN, t(fr, "Session expirée : recharge la page et réessaie.", "Session expired: reload the page and try again."))
}

// ───────────── Pages ─────────────

#[derive(Deserialize, Default)]
pub struct Message {
    msg: Option<String>,
}

/// Messages connus seulement (jamais de texte venu de l'adresse).
fn message(fr: bool, code: &str) -> Option<(bool, &'static str)> {
    Some(match code {
        "linked" => (true, if fr { "Compte lié." } else { "Account linked." }),
        "unlinked" => (true, if fr { "Compte retiré." } else { "Account removed." }),
        "renamed" => (true, if fr { "Nom changé." } else { "Name changed." }),
        "added" => (true, if fr { "Pseudo ajouté." } else { "Username added." }),
        "removed" => (true, if fr { "Pseudo retiré." } else { "Username removed." }),
        "everywhere" => (true, if fr { "Tous tes appareils ont été déconnectés." } else { "All your devices were signed out." }),
        "already_linked" => (false, if fr { "Ce compte est déjà lié à un autre Mist ID." } else { "This account is already linked to another Mist ID." }),
        "last_link" => (false, if fr { "Garde au moins un moyen de te connecter." } else { "Keep at least one way to sign in." }),
        "too_many" => (false, if fr { "3 pseudos au maximum." } else { "3 usernames at most." }),
        "taken" => (false, if fr { "Ce pseudo est déjà pris par un autre Mist ID." } else { "This username is already taken by another Mist ID." }),
        "premium" => (false, if fr { "Ce pseudo appartient à un compte Minecraft premium : il ne peut pas être ajouté." } else { "This username belongs to a premium Minecraft account: it can't be added." }),
        "invalid" => (false, if fr { "Pseudo invalide (3 à 16 lettres, chiffres ou _)." } else { "Invalid username (3 to 16 letters, digits or _)." }),
        "mojang" => (false, if fr { "Mojang ne répond pas : réessaie dans un moment." } else { "Mojang isn't answering: try again in a moment." }),
        "slow" => (false, if fr { "Trop d'essais : réessaie plus tard." } else { "Too many tries: try again later." }),
        "login_failed" => (false, if fr { "La connexion a échoué. Réessaie." } else { "Sign-in failed. Try again." }),
        _ => return None,
    })
}

pub async fn accueil(State(etat): State<Arc<Etat>>, Query(q): Query<Message>, entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return erreur(fr, StatusCode::TOO_MANY_REQUESTS, t(fr, "Trop de requêtes.", "Too many requests."));
    }
    let msg = q.msg.as_deref().and_then(|m| message(fr, m));
    match connecte(&etat, &entetes) {
        Some(s) => page_compte(&etat, fr, &s, msg),
        None => page_connexion(&etat, fr, None, msg),
    }
}

/// Boutons Google / Discord. `demande` : une application attend (launcher).
pub fn page_connexion(etat: &Etat, fr: bool, demande: Option<(&str, &str)>, msg: Option<(bool, &str)>) -> Response {
    gabarit(
        fr,
        t(fr, "Connexion", "Sign in"),
        html! {
            h1 { (t(fr, "Connexion", "Sign in")) }
            @if let Some((_, app)) = demande {
                p { (app) " " (t(fr, "veut se connecter à ton Mist ID.", "wants to connect to your Mist ID.")) }
            } @else {
                p class="discret" { (t(fr, "Un seul compte pour le launcher, le réseau et le site Mistly.", "One account for the Mistly launcher, network and website.")) }
            }
            (bandeau(msg))
            @for f in Fournisseur::TOUS {
                @if fournisseurs::actif(&etat.config, f) {
                    form method="post" action={ "/login/" (f.code()) } {
                        @if let Some((id, _)) = demande { input type="hidden" name="demande" value=(id); }
                        button class={ "bouton " (f.code()) } type="submit" { (t(fr, "Continuer avec ", "Continue with ")) (f.nom()) }
                    }
                }
            }
            p class="discret petit" {
                (t(fr, "Mistly ne reçoit que l'identifiant de ton compte Google ou Discord : ni mot de passe, ni email.",
                      "Mistly only gets the id of your Google or Discord account: no password, no email."))
            }
        },
    )
}

fn bandeau(msg: Option<(bool, &str)>) -> Markup {
    html! {
        @if let Some((ok, texte)) = msg {
            p class=(if ok { "succes" } else { "erreur" }) { (texte) }
        }
    }
}

fn page_compte(etat: &Etat, fr: bool, s: &Connecte, msg: Option<(bool, &str)>) -> Response {
    let c = &s.compte;
    let csrf = &s.csrf;
    let appareils = etat.stockage.connexions_actives(&c.id);
    gabarit(
        fr,
        t(fr, "Mon compte", "My account"),
        html! {
            h1 { (c.nom) }
            p class="discret petit" { "Mist ID · " code { (c.id) } }
            (bandeau(msg))

            section {
                h2 { (t(fr, "Nom affiché", "Display name")) }
                form method="post" action="/account/name" class="ligne" {
                    input type="hidden" name="csrf" value=(csrf);
                    input type="text" name="nom" value=(c.nom) maxlength="32" minlength="2" required;
                    button class="bouton petit" type="submit" { (t(fr, "Enregistrer", "Save")) }
                }
            }

            section {
                h2 { (t(fr, "Comptes Minecraft hors ligne", "Offline Minecraft accounts")) }
                p class="discret petit" {
                    (t(fr, "Les pseudos hors ligne liés ici ont accès au réseau Mistly (amis, messages). Un pseudo de compte premium ne peut pas être pris. ",
                          "Offline usernames linked here get the Mistly network (friends, messages). A premium account's username can't be taken. "))
                    (MAX_PSEUDOS) (t(fr, " au maximum.", " at most."))
                }
                ul class="liste" {
                    @for p in &c.pseudos {
                        li {
                            span { (p) " " span class="badge" { (t(fr, "non vérifié", "unverified")) } }
                            form method="post" action="/account/minecraft/remove" {
                                input type="hidden" name="csrf" value=(csrf);
                                input type="hidden" name="pseudo" value=(p);
                                button class="bouton petit secondaire" type="submit" { (t(fr, "Retirer", "Remove")) }
                            }
                        }
                    }
                }
                @if c.pseudos.len() < MAX_PSEUDOS {
                    form method="post" action="/account/minecraft/add" class="ligne" {
                        input type="hidden" name="csrf" value=(csrf);
                        input type="text" name="pseudo" placeholder=(t(fr, "Pseudo", "Username")) maxlength="16" minlength="3" pattern="[A-Za-z0-9_]{3,16}" required;
                        button class="bouton petit" type="submit" { (t(fr, "Ajouter", "Add")) }
                    }
                }
            }

            section {
                h2 { (t(fr, "Connexion", "Sign-in")) }
                ul class="liste" {
                    @for f in Fournisseur::TOUS {
                        @if fournisseurs::actif(&etat.config, f) || c.lien(f).is_some() {
                            li {
                                span { (f.nom()) @if c.lien(f).is_some() { " " span class="badge ok" { (t(fr, "lié", "linked")) } } }
                                @if c.lien(f).is_some() {
                                    form method="post" action={ "/account/unlink/" (f.code()) } {
                                        input type="hidden" name="csrf" value=(csrf);
                                        button class="bouton petit secondaire" type="submit" { (t(fr, "Retirer", "Remove")) }
                                    }
                                } @else {
                                    form method="post" action={ "/account/link/" (f.code()) } {
                                        input type="hidden" name="csrf" value=(csrf);
                                        button class="bouton petit" type="submit" { (t(fr, "Lier", "Link")) }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            section {
                h2 { (t(fr, "Appareils", "Devices")) }
                p class="discret petit" {
                    (appareils) " " (t(fr, "launcher(s) connecté(s).", "launcher(s) signed in."))
                }
                form method="post" action="/account/signout-everywhere" {
                    input type="hidden" name="csrf" value=(csrf);
                    button class="bouton petit secondaire" type="submit" { (t(fr, "Déconnecter partout", "Sign out everywhere")) }
                }
            }

            section {
                h2 { (t(fr, "Mes données", "My data")) }
                a class="bouton petit secondaire" href="/account/export" { (t(fr, "Télécharger mes données", "Download my data")) }
                details {
                    summary { (t(fr, "Supprimer mon Mist ID", "Delete my Mist ID")) }
                    form method="post" action="/account/delete" {
                        input type="hidden" name="csrf" value=(csrf);
                        p class="discret petit" { (t(fr, "Tape SUPPRIMER pour confirmer. C'est définitif.", "Type DELETE to confirm. This can't be undone.")) }
                        input type="text" name="confirmation" required autocomplete="off";
                        button class="bouton petit danger" type="submit" { (t(fr, "Supprimer", "Delete")) }
                    }
                }
            }

            form method="post" action="/logout" {
                input type="hidden" name="csrf" value=(csrf);
                button class="bouton secondaire" type="submit" { (t(fr, "Se déconnecter", "Sign out")) }
            }
        },
    )
}

// ───────────── Connexion chez Google ou Discord ─────────────

#[derive(Deserialize, Default)]
pub struct Commencer {
    demande: Option<String>,
}

/// `POST /login/{fournisseur}` : part chez Google ou Discord.
pub async fn commencer(State(etat): State<Arc<Etat>>, Path(f): Path<String>, entetes: HeaderMap, Form(c): Form<Commencer>) -> Response {
    let fr = francais(&entetes);
    if !meme_origine(&entetes, &etat.config.url) {
        return refuse(fr);
    }
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return erreur(fr, StatusCode::TOO_MANY_REQUESTS, t(fr, "Trop de requêtes.", "Too many requests."));
    }
    let Some(f) = Fournisseur::depuis(&f).filter(|f| fournisseurs::actif(&etat.config, *f)) else {
        return introuvable(entetes).await;
    };
    let demande = c.demande.filter(|d| etat.stockage.demande(d).is_some());
    partir(&etat, fr, f, But::Connexion { demande })
}

fn partir(etat: &Etat, fr: bool, f: Fournisseur, but: But) -> Response {
    let verifieur = aleatoire(48);
    let nonce = aleatoire(24);
    let Some((etat_oauth, lien)) = etat.stockage.commencer_connexion(f, verifieur.clone(), nonce.clone(), but) else {
        return erreur(fr, StatusCode::SERVICE_UNAVAILABLE, t(fr, "Réessaie dans un moment.", "Try again in a moment."));
    };
    let Some(url) = fournisseurs::url_autorisation(&etat.config, f, &etat_oauth, &verifieur, &nonce) else {
        return introuvable_sync(fr);
    };
    let mut res = redirection(&url);
    ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_LIEN, &lien, crate::stockage::DUREE_CONNEXION));
    res
}

fn introuvable_sync(fr: bool) -> Response {
    erreur(fr, StatusCode::NOT_FOUND, t(fr, "Cette page n'existe pas.", "This page doesn't exist."))
}

#[derive(Deserialize)]
pub struct Rappel {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// `GET /login/{fournisseur}/callback` : retour de Google ou Discord.
pub async fn rappel(State(etat): State<Arc<Etat>>, Path(f): Path<String>, Query(r): Query<Rappel>, entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    let ip = adresse(&entetes);
    let effacer = |mut res: Response| {
        ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_LIEN, "", 0));
        res
    };
    if !etat.debit.compter(Sorte::Page, &ip) {
        return effacer(erreur(fr, StatusCode::TOO_MANY_REQUESTS, t(fr, "Trop de requêtes.", "Too many requests.")));
    }
    let Some(f) = Fournisseur::depuis(&f) else { return introuvable_sync(fr) };
    let lien = cookie(&entetes, &etat.config.nom_cookie(COOKIE_LIEN)).unwrap_or_default();
    let Some(en_cours) = r.state.as_deref().and_then(|s| etat.stockage.finir_connexion(s, &lien)) else {
        return effacer(redirection("/?msg=login_failed"));
    };
    if en_cours.fournisseur != f || r.error.is_some() {
        return effacer(retour_echec(&en_cours.but));
    }
    let Some(code) = r.code else { return effacer(retour_echec(&en_cours.but)) };
    let identite = match fournisseurs::identite(&etat.config, &etat.http, f, &code, &en_cours.verifieur, &en_cours.nonce).await {
        Ok(i) => i,
        Err(e) => {
            // l'erreur ne contient ni code ni jeton
            eprintln!("Connexion {} : {e}", f.nom());
            return effacer(retour_echec(&en_cours.but));
        }
    };
    match en_cours.but {
        But::Connexion { demande } => {
            let creation = !etat.debit.bloque(Sorte::Creation, &ip);
            let compte = match etat.stockage.connexion(f, &identite.id, &identite.nom, creation) {
                Ok((c, nouveau)) => {
                    if nouveau {
                        etat.debit.compter(Sorte::Creation, &ip);
                    }
                    c
                }
                Err(Refus::Banni) => {
                    return effacer(erreur(fr, StatusCode::FORBIDDEN, t(fr, "Ce compte est banni de Mistly.", "This account is banned from Mistly.")));
                }
                Err(Refus::Plein) if !creation => {
                    return effacer(erreur(fr, StatusCode::TOO_MANY_REQUESTS, t(fr, "Trop de comptes créés depuis cette adresse : réessaie plus tard.", "Too many accounts created from this address: try again later.")));
                }
                Err(_) => return effacer(redirection("/?msg=login_failed")),
            };
            // l'ancienne session de ce navigateur, s'il y en avait une, est fermée
            if let Some(ancien) = cookie(&entetes, &etat.config.nom_cookie(COOKIE_SESSION)) {
                etat.stockage.fermer_session(&ancien);
            }
            let Some(session) = etat.stockage.ouvrir_session(&compte.id) else {
                return effacer(erreur(fr, StatusCode::SERVICE_UNAVAILABLE, t(fr, "Réessaie dans un moment.", "Try again in a moment.")));
            };
            let suite = match demande {
                Some(d) => format!("/oauth/continue?demande={}", crate::outils::encoder(&d)),
                None => "/".into(),
            };
            let mut res = effacer(redirection(&suite));
            ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_SESSION, &session, crate::stockage::DUREE_SESSION));
            res
        }
        But::Lier { compte } => {
            // toujours le même compte connecté dans ce navigateur
            if connecte(&etat, &entetes).is_none_or(|s| s.compte.id != compte) {
                return effacer(redirection("/?msg=login_failed"));
            }
            let msg = match etat.stockage.lier(&compte, f, &identite.id) {
                Ok(()) => "linked",
                Err(Refus::DejaLie) => "already_linked",
                Err(_) => "login_failed",
            };
            effacer(redirection(&format!("/?msg={msg}")))
        }
    }
}

fn retour_echec(but: &But) -> Response {
    match but {
        But::Connexion { demande: Some(d) } => redirection(&format!("/oauth/continue?demande={}&msg=login_failed", crate::outils::encoder(d))),
        _ => redirection("/?msg=login_failed"),
    }
}

// ───────────── Actions du compte ─────────────

#[derive(Deserialize)]
pub struct Csrf {
    csrf: String,
}

pub async fn deconnexion(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Csrf>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else { return refuse(fr) };
    etat.stockage.fermer_session(&s.cookie);
    let mut res = redirection("/");
    ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_SESSION, "", 0));
    res
}

#[derive(Deserialize)]
pub struct Nom {
    csrf: String,
    nom: String,
}

pub async fn renommer(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Nom>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else { return refuse(fr) };
    let nom = nettoyer(&f.nom, 32);
    if nom.chars().count() < 2 {
        return redirection("/");
    }
    let _ = etat.stockage.renommer(&s.compte.id, &nom);
    redirection("/?msg=renamed")
}

#[derive(Deserialize)]
pub struct Pseudo {
    csrf: String,
    pseudo: String,
}

/// Ajoute un pseudo hors ligne, après avoir vérifié chez Mojang qu'il n'est pas premium.
pub async fn ajouter_pseudo_au_compte(etat: &Etat, compte: &str, pseudo: &str, ip: &str) -> Result<(), &'static str> {
    if !pseudo_valide(pseudo) {
        return Err("invalid");
    }
    // déjà à ce compte : rien à vérifier
    if etat.stockage.par_pseudo(pseudo).is_some_and(|c| c.id == compte) {
        return Ok(());
    }
    if etat.stockage.par_pseudo(pseudo).is_some() {
        return Err("taken");
    }
    if etat.stockage.compte(compte).is_some_and(|c| c.pseudos.len() >= MAX_PSEUDOS) {
        return Err("too_many");
    }
    if !etat.debit.compter(Sorte::Pseudo, ip) {
        return Err("slow");
    }
    match fournisseurs::pseudo_premium(&etat.http, pseudo).await {
        Some(true) => return Err("premium"),
        Some(false) => {}
        None => return Err("mojang"),
    }
    match etat.stockage.ajouter_pseudo(compte, pseudo) {
        Ok(()) => Ok(()),
        Err(Refus::PseudoPris) => Err("taken"),
        Err(Refus::TropDePseudos) => Err("too_many"),
        Err(_) => Err("invalid"),
    }
}

pub async fn ajouter_pseudo(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Pseudo>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else { return refuse(fr) };
    let msg = match ajouter_pseudo_au_compte(&etat, &s.compte.id, f.pseudo.trim(), &adresse(&entetes)).await {
        Ok(()) => "added",
        Err(e) => e,
    };
    redirection(&format!("/?msg={msg}"))
}

pub async fn retirer_pseudo(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Pseudo>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else { return refuse(fr) };
    let _ = etat.stockage.retirer_pseudo(&s.compte.id, f.pseudo.trim());
    redirection("/?msg=removed")
}

pub async fn lier(State(etat): State<Arc<Etat>>, Path(f): Path<String>, entetes: HeaderMap, Form(c): Form<Csrf>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else { return refuse(fr) };
    let Some(f) = Fournisseur::depuis(&f).filter(|f| fournisseurs::actif(&etat.config, *f)) else { return introuvable_sync(fr) };
    partir(&etat, fr, f, But::Lier { compte: s.compte.id })
}

pub async fn delier(State(etat): State<Arc<Etat>>, Path(f): Path<String>, entetes: HeaderMap, Form(c): Form<Csrf>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else { return refuse(fr) };
    let Some(f) = Fournisseur::depuis(&f) else { return introuvable_sync(fr) };
    match etat.stockage.delier(&s.compte.id, f) {
        Ok(()) => redirection("/?msg=unlinked"),
        Err(_) => redirection("/?msg=last_link"),
    }
}

pub async fn partout(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(c): Form<Csrf>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else { return refuse(fr) };
    etat.stockage.tout_revoquer(&s.compte.id, Some(&s.cookie));
    redirection("/?msg=everywhere")
}

#[derive(Deserialize)]
pub struct Suppression {
    csrf: String,
    confirmation: String,
}

pub async fn supprimer(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Suppression>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else { return refuse(fr) };
    let mot = f.confirmation.trim().to_uppercase();
    if mot != "SUPPRIMER" && mot != "DELETE" {
        return redirection("/");
    }
    etat.stockage.supprimer(&s.compte.id);
    let mut res = gabarit(
        fr,
        t(fr, "Compte supprimé", "Account deleted"),
        html! {
            h1 { (t(fr, "Mist ID supprimé", "Mist ID deleted")) }
            p { (t(fr, "Ton compte et ses données ont été effacés.", "Your account and its data were erased.")) }
        },
    );
    ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_SESSION, "", 0));
    res
}

/// `GET /account/export` : les données du compte, en JSON.
pub async fn exporter(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    let Some(s) = connecte(&etat, &entetes) else { return redirection("/") };
    let _ = fr;
    let c = &s.compte;
    let donnees = serde_json::json!({
        "mist_id": c.id,
        "name": c.nom,
        "created": c.cree,
        "google_id": c.google,
        "discord_id": c.discord,
        "offline_minecraft_usernames": c.pseudos,
        "signed_in_launchers": etat.stockage.connexions_actives(&c.id),
    });
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"mist-id.json\""),
        ],
        serde_json::to_string_pretty(&donnees).unwrap_or_default(),
    )
        .into_response()
}
