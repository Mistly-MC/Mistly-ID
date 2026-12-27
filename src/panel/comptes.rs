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
//! L'onglet « Mist ID users » : tous les comptes Mist ID (recherche, pages de 50), bannir, débannir,
//! et le rôle admin. Ces données sont ici, dans Mistly ID : le site n'en reçoit rien, à part la
//! ligne de journal de chaque action.
//!
//! Un admin bannit et débannit les joueurs. Seul un propriétaire (`MISTID_ADMINS`) donne ou retire le
//! rôle admin, ou bannit un admin. Personne ne bannit un propriétaire, ni soi-même. Aucun identifiant
//! Google ou Discord n'est affiché : seulement lequel des deux sert à se connecter.

use axum::http::Uri;
use axum::response::Response;
use maud::{Markup, html};
use std::sync::Arc;

use super::{icons, noter, parametre, retour, vue};
use crate::Etat;
use crate::admin::{est_admin, proprietaire};
use crate::outils::{encoder, nettoyer, uuid_hors_ligne};
use crate::stockage::Compte;

const PAR_PAGE: usize = 50;
const FILTRES: [(&str, &str); 4] = [("all", "All"), ("admins", "Admins"), ("launcher", "Signed in to a launcher"), ("banned", "Banned")];

fn correspond(c: &Compte, q: &str) -> bool {
    let q = q.to_lowercase();
    let q = q.strip_prefix('@').unwrap_or(&q);
    let uuid = q.replace('-', "");
    c.id.to_lowercase() == q
        || c.nom.to_lowercase().contains(q)
        || c.utilisateur.contains(q)
        || c.pseudos.iter().any(|p| p.to_lowercase().contains(q) || uuid_hors_ligne(p).replace('-', "") == uuid)
        || c.premium.iter().any(|p| p.nom.to_lowercase().contains(q) || p.uuid.replace('-', "") == uuid)
}

/// Ce que `moi` peut faire à ce compte : (bannir, changer le rôle).
fn droits(etat: &Etat, moi: &Compte, c: &Compte) -> (bool, bool) {
    let chef = proprietaire(etat, &moi.id);
    if c.id == moi.id || proprietaire(etat, &c.id) {
        return (false, false);
    }
    (chef || !c.admin, chef && c.banni.is_none())
}

fn lien(q: &str, filtre: &str, comptes: &str, grille: bool, page: usize) -> String {
    format!("/admin/mistid?q={}&filter={filtre}&type={comptes}&view={}&page={page}", encoder(q), if grille { "grid" } else { "list" })
}

pub fn page(etat: &Etat, moi: &Compte, uri: &Uri) -> Markup {
    let q = nettoyer(parametre(uri, "q").unwrap_or_default().trim(), 64);
    let filtre = parametre(uri, "filter").and_then(|f| FILTRES.iter().find(|x| x.0 == f)).map_or("all", |f| f.0);
    let comptes = vue::comptes_affiches(&parametre(uri, "type").unwrap_or_default());
    let grille = parametre(uri, "view").as_deref() == Some("grid");
    let lien = |filtre: &str, comptes: &str, grille: bool, page: usize| lien(&q, filtre, comptes, grille, page);
    let mut tous = etat.stockage.tous();
    tous.sort_by_key(|c| std::cmp::Reverse(c.cree));
    let total = tous.len();
    let liste: Vec<&Compte> = tous
        .iter()
        .filter(|c| q.is_empty() || correspond(c, &q))
        .filter(|c| match filtre {
            "admins" => est_admin(etat, c),
            "launcher" => etat.stockage.connexions_actives(&c.id) > 0,
            "banned" => c.banni.is_some(),
            _ => true,
        })
        // les deux cases cochées : aussi les comptes sans aucun compte Minecraft
        .filter(|c| match comptes {
            "cracked" => !c.pseudos.is_empty(),
            "premium" => !c.premium.is_empty(),
            _ => true,
        })
        .collect();
    let pages = liste.len().div_ceil(PAR_PAGE).max(1);
    let page = parametre(uri, "page").and_then(|p| p.parse().ok()).unwrap_or(1).clamp(1, pages);
    let (ok, err) = (parametre(uri, "ok"), parametre(uri, "err"));
    let champs = |c: &Compte, action: &str| {
        html! {
            input type="hidden" name="id" value=(c.id);
            input type="hidden" name="action" value=(action);
            input type="hidden" name="q" value=(q);
            input type="hidden" name="filter" value=(filtre);
            input type="hidden" name="type" value=(comptes);
        }
    };
    vue::shell(
        "Mist ID users",
        Some(vue::Onglet::MistId),
        Some(&vue::Flash { ok: ok.as_deref(), err: err.as_deref() }),
        html! {
            (vue::entete("Mist ID users", Some("Every Mist ID account. Admins can open this dashboard with the team password; only owners give that role.")))
            div.toolbar {
                form.search method="get" action="/admin/mistid" {
                    (icons::search())
                    input type="search" name="q" value=(q) placeholder="Name, @username, Minecraft name, UUID or Mist ID…" aria-label="Search for a Mist ID";
                    input type="hidden" name="filter" value=(filtre);
                    input type="hidden" name="type" value=(comptes);
                    input type="hidden" name="view" value=(if grille { "grid" } else { "list" });
                }
            }
            div.filters {
                div.chips {
                    @for (code, nom) in FILTRES {
                        a href=(lien(code, comptes, grille, 1)) aria-current=[(code == filtre).then_some("true")] { (nom) }
                    }
                }
                (vue::affichage(comptes, grille, |c, g| lien(filtre, c, g, 1)))
            }
            section.panel.flush {
                @if liste.is_empty() {
                    p.empty { "No account matches." }
                } @else if grille {
                    // une carte ouvre ce compte dans la liste, avec ses actions
                    ul.heads {
                        @for c in liste.iter().skip((page - 1) * PAR_PAGE).take(PAR_PAGE) {
                            @let (premium, cracke) = (c.premium.first().map(|p| p.nom.as_str()), c.pseudos.first().map(String::as_str));
                            @let joueur = if comptes == "cracked" { cracke } else { premium.or(cracke) };
                            li { a href=(format!("/admin/mistid?q={}", encoder(&c.id))) title=(c.id) {
                                (vue::tete(joueur, 72))
                                strong { (c.nom) }
                                small { "@" (c.utilisateur) }
                                small { (joueur.unwrap_or("no Minecraft account")) }
                                span.marks {
                                    @if proprietaire(etat, &c.id) { span.tag.give { "owner" } } @else if c.admin { span.tag.give { "admin" } }
                                    @if c.banni.is_some() { span.tag.bad { "banned" } }
                                }
                            } }
                        }
                    }
                } @else {
                    table.tbl.mistid {
                        thead { tr { th { "User" } th { "Sign-in" } th { "Minecraft" } th { "Launcher" } th {} } }
                        tbody {
                            @for c in liste.iter().skip((page - 1) * PAR_PAGE).take(PAR_PAGE) {
                                @let (peut_bannir, peut_nommer) = droits(etat, moi, c);
                                @let sessions = etat.stockage.connexions_actives(&c.id);
                                tr {
                                    td {
                                        span.who { span {
                                            strong { (c.nom) }
                                            small { "@" (c.utilisateur) }
                                            small.mono { (c.id) }
                                        } }
                                        @if proprietaire(etat, &c.id) { span.tag.give { "owner" } } @else if c.admin { span.tag.give { "admin" } }
                                        @if c.id == moi.id { span.tag.on { "you" } }
                                        @if let Some(b) = &c.banni { span.tag.bad title=(b.raison) { "banned" @if !b.raison.is_empty() { ": " (b.raison) } } }
                                    }
                                    td.muted {
                                        @if c.google.is_some() { "Google" } @if c.google.is_some() && c.discord.is_some() { " + " } @if c.discord.is_some() { "Discord" }
                                        br; "created " (vue::il_y_a(c.cree))
                                    }
                                    td.muted {
                                        @for p in &c.premium { a.tag.on href=(format!("/admin/players/{}", p.uuid.replace('-', ""))) title="Premium account" { (p.nom) } }
                                        @for p in &c.pseudos { a.tag href=(format!("/admin/players/{}", uuid_hors_ligne(p).replace('-', ""))) title="Offline account" { (p) } }
                                        @if c.premium.is_empty() && c.pseudos.is_empty() { "—" }
                                    }
                                    td.muted {
                                        @if let Some(l) = &c.launcher {
                                            "v" (l.version) " on " (l.systeme) br; (vue::il_y_a(l.vu))
                                        } @else { "never synced" }
                                        @if sessions > 0 { br; (sessions) @if sessions == 1 { " session" } @else { " sessions" } }
                                    }
                                    td.btns {
                                        @if peut_nommer {
                                            form method="post" action="/admin/mistid" data-confirm=(if c.admin { format!("Remove the admin role from @{}?", c.utilisateur) } else { format!("Make @{} an admin? With the team password, they will open this whole dashboard.", c.utilisateur) }) {
                                                (champs(c, if c.admin { "unadmin" } else { "admin" }))
                                                button.btn.sm type="submit" { @if c.admin { "Remove admin" } @else { "Make admin" } }
                                            }
                                        }
                                        @if c.banni.is_some() {
                                            form method="post" action="/admin/mistid" {
                                                (champs(c, "unban"))
                                                button.btn.sm type="submit" { "Unban" }
                                            }
                                        } @else if peut_bannir {
                                            details.ban {
                                                summary.btn.sm.danger { "Ban" }
                                                form method="post" action="/admin/mistid" {
                                                    (champs(c, "ban"))
                                                    input type="text" name="reason" maxlength="200" required placeholder="Reason" aria-label="Reason" autocomplete="off";
                                                    button.btn.sm.danger type="submit" { "Confirm" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div.pager {
                span.muted { (liste.len()) @if liste.len() != total { " of " (total) } " account(s)" }
                @if pages > 1 {
                    div {
                        @if page > 1 { a.btn.sm href=(lien(filtre, comptes, grille, page - 1)) { "Previous" } }
                        span.muted { "page " (page) " / " (pages) }
                        @if page < pages { a.btn.sm href=(lien(filtre, comptes, grille, page + 1)) { "Next" } }
                    }
                }
            }
        },
    )
}

/// Un formulaire de cette page (origine et jeton anti-CSRF déjà vérifiés).
pub fn agir(etat: &Arc<Etat>, moi: &Compte, ip: &str, champs: &[(&str, &str)]) -> Response {
    let champ = |nom: &str| champs.iter().find(|(k, _)| *k == nom).map_or("", |(_, v)| *v);
    let filtre = FILTRES.iter().find(|f| f.0 == champ("filter")).map_or("all", |f| f.0);
    let vers = lien(&nettoyer(champ("q"), 64), filtre, vue::comptes_affiches(champ("type")), false, 1);
    let Some(c) = etat.stockage.compte(champ("id")) else { return retour(&vers, false, "This account no longer exists.") };
    let (peut_bannir, peut_nommer) = droits(etat, moi, &c);
    let nom = format!("@{}", c.utilisateur);
    let (resultat, fait) = match champ("action") {
        "ban" if peut_bannir => {
            let raison = nettoyer(champ("reason"), 200);
            (etat.stockage.bannir(&c.id, &raison), format!("Mist ID {nom} banned: {raison}"))
        }
        "unban" if c.banni.is_some() => (etat.stockage.debannir(&c.id), format!("Mist ID {nom} unbanned")),
        "admin" if peut_nommer => (etat.stockage.regler_admin(&c.id, true), format!("Mist ID {nom} is now an admin")),
        "unadmin" if peut_nommer => (etat.stockage.regler_admin(&c.id, false), format!("Mist ID {nom} is no longer an admin")),
        _ => return retour(&vers, false, "You can't do that to this account."),
    };
    if resultat.is_err() {
        return retour(&vers, false, "This account no longer exists.");
    }
    noter(etat, ip, &format!("{fait} (by @{})", moi.utilisateur));
    retour(&vers, true, &format!("{fait}."))
}
