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
//! Pages du tableau de bord de l'équipe, en anglais. Elles ne font que mettre en forme ce que le
//! site a envoyé (`modeles.rs`) : chacune prend les données de sa page.

use maud::{DOCTYPE, Markup, PreEscaped, html};
use serde_json::Value;
use std::collections::HashMap;

use super::modeles::{self as m, Choix, Filtres, nom as nom_choix};
use super::{VERSION, icons};
use crate::outils::uuid_hors_ligne;
use crate::pages::{SCENE, SITE};
use crate::stockage::Stockage;

const DISCORD_URL: &str = "https://discord.mistly.cc";
const GITHUB_URL: &str = "https://github.com/Mistly-MC";
const STATUS_URL: &str = "https://status.mistly.cc";

/// La page `nom`, avec les données du site. None : vue inconnue, ou données d'une autre forme.
pub fn page(nom: &str, donnees: Value, flash: &Flash, stockage: &Stockage) -> Option<Markup> {
    fn lire<T: serde::de::DeserializeOwned>(v: Value) -> Option<T> {
        serde_json::from_value(v).inspect_err(|e| eprintln!("Tableau de bord : données illisibles ({e})")).ok()
    }
    Some(match nom {
        "accueil" => accueil(flash, &lire(donnees)?),
        "joueurs" => {
            let mut d: m::Joueurs = lire(donnees)?;
            if d.lignes.iter().any(|l| l.fiche.name.is_none()) {
                let connus = comptes(stockage);
                for l in d.lignes.iter_mut().filter(|l| l.fiche.name.is_none()) {
                    l.fiche.name = connus.get(&l.uuid).map(|c| c.0.clone());
                }
            }
            joueurs(flash, &d)
        }
        "fiche" => {
            let mut d: m::Joueur = lire(donnees)?;
            let mist_id = comptes(stockage).remove(&d.uuid);
            if let (None, Some((pseudo, _))) = (&d.fiche.name, &mist_id) {
                d.fiche.name = Some(pseudo.clone());
            }
            fiche(flash, &d, mist_id.map(|c| c.1).as_deref())
        }
        "cosmetiques" => cosmetiques(flash, &lire(donnees)?),
        "boutique" => boutique(flash, &lire(donnees)?),
        "docs" => docs(&lire(donnees)?),
        "todo" => todo(flash, &lire(donnees)?),
        "avis" => avis(flash, &lire(donnees)?),
        "rapports" => rapports(flash, &lire(donnees)?),
        "bugs" => bugs(flash, &lire(donnees)?),
        "bug" => bug(flash, &lire(donnees)?),
        "journal" => journal(&lire(donnees)?),
        "base" => base(flash, &lire(donnees)?),
        _ => return None,
    })
}

/// Les comptes Minecraft liés à un Mist ID : UUID (32 chiffres) → pseudo et nom d'utilisateur. Un
/// joueur qui n'a pas encore lancé Mistly n'a pas de pseudo sur le site : il est retrouvé ici.
fn comptes(stockage: &Stockage) -> HashMap<String, (String, String)> {
    let mut l = HashMap::new();
    for c in stockage.tous() {
        for p in &c.pseudos {
            l.insert(uuid_hors_ligne(p).replace('-', ""), (p.clone(), c.utilisateur.clone()));
        }
        for p in &c.premium {
            l.insert(p.uuid.replace('-', ""), (p.nom.clone(), c.utilisateur.clone()));
        }
    }
    l
}

pub struct Flash<'a> {
    pub ok: Option<&'a str>,
    pub err: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Onglet {
    Accueil,
    Joueurs,
    MistId,
    Cosmetiques,
    Boutique,
    Docs,
    Todo,
    Avis,
    Rapports,
    Bugs,
    Journal,
    Base,
}

// ---------- Mise en forme ----------

const MOIS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// « 16 nov. 2026, 14:03 » (UTC).
fn date(secs: u64) -> String {
    // jours depuis 1970 → année, mois et jour du calendrier grégorien (années qui commencent en mars)
    let z = secs / 86_400 + 719_468;
    let (siecles, je) = (z / 146_097, z % 146_097);
    let ae = (je - je / 1_460 + je / 36_524 - je / 146_096) / 365;
    let ja = je - (365 * ae + ae / 4 - ae / 100);
    let mp = (5 * ja + 2) / 153;
    let jour = ja - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let annee = ae + siecles * 400 + u64::from(mois <= 2);
    format!("{} {jour}, {annee}, {:02}:{:02}", MOIS[mois as usize - 1], secs % 86_400 / 3600, secs % 3600 / 60)
}

/// « il y a 3 h », « il y a 2 j ».
pub(super) fn il_y_a(secs: u64) -> String {
    let ecart = crate::outils::maintenant().saturating_sub(secs);
    match ecart {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", ecart / 60),
        3600..86_400 => format!("{} h ago", ecart / 3600),
        86_400..2_592_000 => format!("{} d ago", ecart / 86_400),
        _ => format!("{} mo ago", ecart / 2_592_000),
    }
}

/// « 1 h 05 », « 12 min ».
fn duree(secs: u64) -> String {
    if secs < 60 {
        "< 1 min".into()
    } else if secs < 3600 {
        format!("{} min", secs / 60)
    } else {
        format!("{} h {:02}", secs / 3600, secs % 3600 / 60)
    }
}

/// Un UUID de 32 chiffres, avec ses tirets.
fn avec_tirets(u: &str) -> String {
    if u.len() == 32 && u.is_ascii() { format!("{}-{}-{}-{}-{}", &u[..8], &u[8..12], &u[12..16], &u[16..20], &u[20..]) } else { u.to_string() }
}

/// Première connexion à Mistly. Sans date : une tenue choisie sur la page Mist ID avant d'avoir
/// lancé Mistly, ou un compte ajouté par l'équipe.
fn premiere_fois(f: &m::Fiche) -> String {
    match f.first_seen {
        Some(t) => date(t),
        None if f.outfit.is_some() => "from the Mist ID page".into(),
        None => "added by hand".into(),
    }
}

/// Une adresse du site.
fn site(chemin: &str) -> String {
    format!("{SITE}{chemin}")
}

/// Tête du joueur, dessinée par admin.js depuis son skin (`/skin/<pseudo>`).
pub(super) fn tete(nom: Option<&str>, taille: u32) -> Markup {
    html! {
        canvas.head width="8" height="8" data-name=[nom] style=(format!("width:{taille}px;height:{taille}px")) aria-hidden="true" {}
    }
}

/// Quels comptes Minecraft afficher (`type`) : les deux cases du tableau de bord.
pub(super) fn comptes_affiches(valeur: &str) -> &'static str {
    match valeur {
        "cracked" => "cracked",
        "premium" => "premium",
        _ => "all",
    }
}

/// Les cases « Cracked » et « Premium », et le choix liste ou grille. `lien` : l'adresse de la page
/// avec ces comptes et cet affichage. Décocher la dernière case recoche les deux (jamais une page vide).
pub(super) fn affichage(comptes: &str, grille: bool, lien: impl Fn(&str, bool) -> String) -> Markup {
    let case = |nom: &str, autre: &str| {
        let cochee = comptes != autre;
        html! {
            a.check role="checkbox" aria-checked=(cochee) href=(lien(if comptes == "all" { autre } else { "all" }, grille)) {
                span.box { @if cochee { (icons::check()) } } (nom)
            }
        }
    };
    html! {
        div.display {
            (case("Cracked", "premium"))
            (case("Premium", "cracked"))
            div.views {
                a href=(lien(comptes, false)) aria-current=[(!grille).then_some("true")] aria-label="List" title="List" { (icons::list()) }
                a href=(lien(comptes, true)) aria-current=[grille.then_some("true")] aria-label="Grid" title="Grid" { (icons::grid()) }
            }
        }
    }
}

fn nom_ou_uuid(nom: Option<&str>, uuid: &str) -> String {
    nom.map_or_else(|| uuid.chars().take(8).collect::<String>() + "…", str::to_string)
}

// ---------- Squelette ----------

impl Onglet {
    /// Le titre de la page, son icône et son groupe dans le menu.
    fn titre(self) -> &'static str {
        match self {
            Onglet::Accueil => "Overview",
            Onglet::Joueurs => "Players",
            Onglet::MistId => "Mist ID users",
            Onglet::Cosmetiques => "Cosmetics",
            Onglet::Boutique => "Shop",
            Onglet::Docs => "Docs",
            Onglet::Todo => "To-do",
            Onglet::Avis => "Reviews",
            Onglet::Rapports => "Reports",
            Onglet::Bugs => "Bugs",
            Onglet::Journal => "Log",
            Onglet::Base => "Database",
        }
    }
    fn icone(self) -> Markup {
        match self {
            Onglet::Accueil => icons::grid(),
            Onglet::Joueurs => icons::user(),
            Onglet::MistId => icons::id_card(),
            Onglet::Cosmetiques => icons::sparkles(),
            Onglet::Boutique => icons::bag(),
            Onglet::Docs => icons::bolt(),
            Onglet::Todo => icons::check(),
            Onglet::Avis => icons::smile(),
            Onglet::Rapports => icons::alert(),
            Onglet::Bugs => icons::bug(),
            Onglet::Journal => icons::notes(),
            Onglet::Base => icons::archive(),
        }
    }
    fn lien(self) -> &'static str {
        match self {
            Onglet::Accueil => "/admin",
            Onglet::Joueurs => "/admin/players",
            Onglet::MistId => "/admin/mistid",
            Onglet::Cosmetiques => "/admin/cosmetics",
            Onglet::Boutique => "/admin/shop",
            Onglet::Docs => "/admin/docs",
            Onglet::Todo => "/admin/todo",
            Onglet::Avis => "/admin/reviews",
            Onglet::Rapports => "/admin/reports",
            Onglet::Bugs => "/admin/bugs",
            Onglet::Journal => "/admin/log",
            Onglet::Base => "/admin/database",
        }
    }
}

pub(super) fn shell(titre: &str, onglet: Option<Onglet>, flash: Option<&Flash>, corps: Markup) -> Markup {
    let v = VERSION.as_str();
    let onglets = [Onglet::Accueil, Onglet::Todo, Onglet::Joueurs, Onglet::MistId, Onglet::Cosmetiques, Onglet::Boutique, Onglet::Rapports, Onglet::Bugs, Onglet::Avis, Onglet::Journal, Onglet::Base, Onglet::Docs];
    html! {
        (DOCTYPE)
        html lang="en" data-theme="dark" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                meta name="color-scheme" content="dark";
                title { (titre) " · Mistly Admin" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href=(format!("/css/base.css?v={v}"));
                link rel="stylesheet" href=(format!("/css/admin.css?v={v}"));
                script src=(format!("/js/admin.js?v={v}")) defer {}
            }
            body.admin {
                div.frame {
                    // La barre latérale : des icônes, leur nom en bulle au survol
                    aside.rail {
                        a.rail-logo href="/admin" title="Mistly Admin" {
                            img src="/assets/icone.png" alt="" width="34" height="34";
                            span { "MISTLY" }
                        }
                        nav.rail-nav aria-label="Dashboard" {
                            // le rond rose : un seul, qui glisse d'une icône à l'autre (admin.js)
                            span.rail-pill aria-hidden="true" {}
                            @for o in onglets {
                                a href=(o.lien()) aria-current=[(onglet == Some(o)).then_some("page")] aria-label=(o.titre()) {
                                    (o.icone())
                                    span.tip { (o.titre()) }
                                }
                            }
                        }
                        div.rail-foot {
                            a href=(site("/")) target="_blank" rel="noopener" aria-label="View site" { (icons::globe()) span.tip { "View site" } }
                        }
                    }
                    main.content {
                        header.topbar {
                            h1.tb-title { @if let Some(o) = onglet { (o.titre()) } @else { (titre) } }
                            form.tb-search method="get" action="/admin/players" role="search" {
                                input #tb-q type="search" name="q" placeholder="Search for a player…" aria-label="Search for a player" autocomplete="off";
                                (icons::search())
                            }
                            div.tb-right {
                                span.tb-live title="Session" { i {} code #uptime { "00:00:00" } }
                                span.tb-av { img src="/assets/icone.png" alt="" width="22" height="22"; }
                                form method="post" action="/admin/logout" {
                                    button.tb-out type="submit" aria-label="Sign out" title="Sign out" { (icons::arrow_right()) }
                                }
                            }
                        }
                        div.scroll {
                            @if let Some(f) = flash {
                                @if let Some(m) = f.ok { div.flash.ok role="status" { (icons::check()) span { (m) } } }
                                @if let Some(m) = f.err { div.flash.err role="alert" { (icons::alert()) span { (m) } } }
                            }
                            div.page { (corps) }
                        }
                    }
                }
            }
        }
    }
}

/// Sous la barre du haut (qui porte déjà le titre) : la phrase qui présente la page.
pub(super) fn entete(_titre: &str, sous: Option<&str>) -> Markup {
    html! {
        @if let Some(s) = sous { p.page-sub { (s) } }
    }
}

// ---------- Connexion ----------

/// La connexion, comme une session SSH : les lignes s'écrivent l'une après l'autre (admin.js),
/// puis l'invite du mot de passe. Sans JavaScript, tout est affiché d'un coup.
/// Connexion : à gauche le nom et le mot de passe, à droite le paysage du launcher (pixel art) sous
/// une brume de caractères.
pub fn connexion(erreur: Option<&str>) -> Markup {
    let v = VERSION.as_str();
    let lien = |href: &str, titre: &str, icone: Markup| {
        html! { a href=(href) target="_blank" rel="noopener" aria-label=(titre) title=(titre) { (icone) } }
    };
    html! {
        (DOCTYPE)
        html lang="en" data-theme="dark" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                meta name="color-scheme" content="dark";
                title { "Sign in · Mistly Admin" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href=(format!("/css/base.css?v={v}"));
                link rel="stylesheet" href=(format!("/css/admin.css?v={v}"));
                script src=(format!("/js/admin.js?v={v}")) defer {}
            }
            body.admin.login-page {
                div.lg {
                    section.lg-side {
                        span.lg-host { i {} "a0.mistly.cc" }
                        div.lg-main {
                            img.lg-logo src="/assets/icone.png" alt="" width="56" height="56";
                            h1 { "Mistly " strong { "Admin" } }
                            p.lg-sub { "The team password, then your Mist ID." }
                            form.lg-form #login method="post" action="/admin/login" data-error=[erreur.map(|_| "1")] {
                                label.sr for="pw" { "Password" }
                                div.lg-field {
                                    (icons::lock())
                                    input #pw type="password" name="password" placeholder="Password" autocomplete="current-password" required autofocus spellcheck="false";
                                    button.lg-eye type="button" aria-label="Show the password" aria-pressed="false" { "show" }
                                }
                                @if let Some(e) = erreur { p.lg-err role="alert" { (icons::alert()) (e) } }
                                button.lg-btn.solid type="submit" {
                                    span.t { "Continue with Mist ID" }
                                    (icons::arrow_right())
                                }
                            }
                            a.lg-btn href="https://github.com/Mistly-MC/Mistly-ID" target="_blank" rel="noopener" {
                                span.t { "View the code" }
                                span.lg-gh { (icons::github()) "GitHub" }
                            }
                            div.lg-social {
                                (lien(DISCORD_URL, "Discord", icons::discord()))
                                (lien(GITHUB_URL, "GitHub", icons::github()))
                                (lien(STATUS_URL, "Status", icons::globe()))
                                (lien(&site("/"), "Website", icons::external()))
                            }
                        }
                        nav.lg-foot {
                            a href=(site("/privacy?lang=en")) { "Privacy" }
                            a href=(site("/terms?lang=en")) { "Terms" }
                            a href=(STATUS_URL) { "Status" }
                        }
                    }
                    div.lg-art aria-hidden="true" {
                        div.lg-sky { (PreEscaped(SCENE.as_str())) }
                        canvas.adm-bg {}
                        div.lg-badge { img src="/assets/icone.png" alt="" width="18" height="18"; span { "Team access only" } }
                        p.lg-quote { "Light as the mist." }
                    }
                }
            }
        }
    }
}

// ---------- Panne ----------

/// Le site n'a pas pu remplir la page.
pub fn panne(message: &str) -> Markup {
    let flash = Flash { ok: None, err: Some(message) };
    shell("Unavailable", None, Some(&flash), html! { p { a.btn.sm href="/admin" { "Back to the overview" } } })
}

// ---------- Vue d'ensemble ----------

fn accueil(flash: &Flash, d: &m::Accueil) -> Markup {
    let m::Accueil { chiffres: c, en_ligne, historique, telemetrie, journal, catalogue } = d;
    // Une grande carte pastel : l'icône dans un rond, le titre, le chiffre en direct, des détails
    let carte = |teinte: &str, icone: Markup, titre: &str, valeur: String, id: Option<&str>, details: Vec<(Markup, String)>| {
        html! {
            div.ov-card.(teinte) {
                div.ov-card-head {
                    span.ov-ic { (icone) }
                    span { (titre) }
                }
                strong.ov-num id=[id] { (valeur) }
                @if let Some(i) = id { svg.mini data-spark=(i) viewBox="0 0 120 32" preserveAspectRatio="none" aria-hidden="true" {} }
                ul {
                    @for (ic, texte) in details { li { (ic) span { (texte) } } }
                }
            }
        }
    };
    shell(
        "Overview",
        Some(Onglet::Accueil),
        Some(flash),
        html! {
            div.ov {
                div.ov-main {
                    div.ov-cards {
                        (carte("p-lilac", icons::download(), "Open launchers", c.launchers.to_string(), Some("n-launchers"), vec![
                            (icons::check(), format!("{} in game right now", c.en_partie)),
                            // un launcher sans profil : compte hors ligne, pas encore connecté au
                            // réseau Mistly, ou version d'avant le réseau dans le launcher
                            (icons::check(), format!("{} with a Mistly profile, {} anonymous", c.identifies.min(c.launchers), c.launchers.saturating_sub(c.identifies))),
                            (icons::check(), format!("Record: {} launchers open at the same time", c.record)),
                            (icons::check(), format!("Version {}", c.version.as_deref().unwrap_or("?"))),
                        ]))
                        (carte("p-pink", icons::user(), "Mistly Client", c.client.to_string(), Some("n-client"), vec![
                            (icons::check(), format!("{} players in the database", c.joueurs)),
                            (icons::check(), format!("{} active in 24 h", c.actifs_24h)),
                            (icons::check(), format!("{} banned", c.bannis)),
                        ]))
                        (carte("p-peach", icons::sparkles(), "Growth", format!("+{}", c.nouveaux_24h), None, vec![
                            (icons::check(), "new players in 24 h".into()),
                            (icons::check(), format!("+{} in 7 days", c.nouveaux_7j)),
                        ]))
                    }
                    (joueurs_par_jour(historique))
                    @if let Some(t) = telemetrie { (telemetrie_bloc(t)) } @else {
                        section.ov-panel { p.empty { "Telemetry is not available." } }
                    }
                }
                aside.ov-side {
                    div.side-sec {
                        div.side-head { h2 { "Online now" } span.live { i {} "live" } }
                        (liste_en_ligne(en_ligne, catalogue))
                    }
                    div.side-sec {
                        div.side-head { h2 { "Latest changes" } a.more href="/admin/log" { "View all" } }
                        @if journal.is_empty() {
                            p.empty { "No changes yet." }
                        } @else {
                            ul.msgs {
                                @for e in journal.iter().take(6) {
                                    li {
                                        span.msg-ic { (icons::notes()) }
                                        div { strong { (e.text) } time { (il_y_a(e.at)) } }
                                    }
                                }
                            }
                        }
                    }
                    @if let Some(t) = telemetrie { (repartition(t)) }
                    div.side-sec {
                        div.side-head { h2 { "Mist ID" } a.more href="/admin/mistid" { "All users" } }
                        p.empty { "Every Mist ID account: Minecraft names, launcher, bans and the admin role. The website never gets these accounts." }
                    }
                    div.side-sec {
                        div.side-head { h2 { "Open a report" } }
                        form.quick method="get" action="/admin/reports" {
                            input type="text" name="code" placeholder="MR-ABCD234" aria-label="Report code" autocomplete="off" spellcheck="false";
                            button type="submit" aria-label="Open" { (icons::arrow_right()) }
                        }
                    }
                }
            }
        },
    )
}

/// Les joueurs en jeu : une ligne par joueur (tête, pseudo, ce qu'il porte, depuis quand).
/// admin.js la remplace toutes les 15 secondes avec le même gabarit.
fn liste_en_ligne(en_ligne: &[m::Ligne], catalogue: &[Choix]) -> Markup {
    html! {
        div #online {
            @if en_ligne.is_empty() {
                p.empty { "Nobody is online (game or launcher)." }
            } @else {
                ul.msgs {
                    @for l in en_ligne {
                        li {
                            (tete(l.nom.as_deref(), 34))
                            a href=(format!("/admin/players/{}", l.uuid)) {
                                strong {
                                    (nom_ou_uuid(l.nom.as_deref(), &l.uuid))
                                    @if l.launcher.is_some() { " " span.tag.where-launcher { "launcher" } } @else { " " span.tag.on { "in-game" } }
                                    @if l.note { " " span.tag title="Has a note" { "note" } }
                                }
                                span {
                                    @if let Some(page) = &l.launcher {
                                        "Page: " (page)
                                    } @else {
                                        @let porte: Vec<&str> = [&l.cosmetique, &l.chapeau].into_iter().filter(|c| !c.is_empty()).map(|c| nom_choix(catalogue, c)).collect();
                                        @if porte.is_empty() { "—" } @else { (porte.join(" + ")) }
                                    }
                                }
                            }
                            span.since { (duree(l.depuis)) }
                        }
                    }
                }
            }
        }
    }
}

/// La répartition (versions du launcher, parties par loader), dans la colonne de droite.
fn repartition(t: &Value) -> Markup {
    let paires = |v: &Value| -> Vec<(String, u64)> {
        let mut l: Vec<(String, u64)> = v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
        l.sort_by_key(|x| std::cmp::Reverse(x.1));
        l
    };
    let versions = paires(&t["launcher_versions"]);
    let loaders = paires(&t["games_by_loader"]);
    let crashs = paires(&t["crashes_by_loader"]);
    let ligne = |teinte: &str, ic: Markup, nom: &str, detail: String, pastille: String| {
        html! {
            li.rep {
                span.rep-ic.(teinte) { (ic) }
                div { strong { (nom) } span { (detail) } }
                span.pill.(teinte) { (pastille) }
            }
        }
    };
    html! {
        div.side-sec {
            div.side-head { h2 { "Launcher versions" } }
            @if versions.is_empty() { p.empty { "—" } }
            ul.reps { @for (k, n) in versions.iter().take(3) { (ligne("p-lilac", icons::tag(), &format!("Launcher {k}"), format!("{n} install(s)"), format!("{n}"))) } }
        }
        div.side-sec {
            div.side-head { h2 { "Games by loader" } }
            @if loaders.is_empty() { p.empty { "—" } }
            ul.reps {
                @for (k, n) in loaders.iter().take(3) {
                    @let c = crashs.iter().find(|x| x.0 == *k).map_or(0, |x| x.1);
                    (ligne(if c > 0 { "p-pink" } else { "p-mint" }, icons::package(), k, format!("{c} crash(es)"), format!("{n}")))
                }
            }
        }
    }
}

/// Joueurs par jour (tous les launchers, télémétrie ou non) : launchers différents ouverts dans la
/// journée, et le plus ouverts en même temps.
fn joueurs_par_jour(historique: &[(String, m::Jour)]) -> Markup {
    let series = serde_json::json!({
        "labels": historique.iter().map(|j| j.0.clone()).collect::<Vec<_>>(),
        "a": historique.iter().map(|j| j.1.vus).collect::<Vec<_>>(),
        "b": historique.iter().map(|j| j.1.pic).collect::<Vec<_>>(),
        "na": "launchers opened",
        "nb": "launchers open at the same time (busiest moment)",
    });
    let jours_connus: Vec<_> = historique.iter().filter(|j| j.1.vus > 0 || j.1.pic > 0).collect();
    let moyenne = if jours_connus.is_empty() { 0 } else { jours_connus.iter().map(|j| j.1.vus).sum::<usize>() / jours_connus.len() };
    let meilleur = historique.iter().map(|j| j.1.vus).max().unwrap_or(0);
    html! {
        section.ov-panel.ov-chart {
            div.chart-head {
                div {
                    h2 { "Launchers per day" }
                    div.legend-line {
                        span.k-a { i {} "Launchers opened that day" }
                        span.k-b { i {} "Most launchers open at the same time" }
                    }
                    p.chart-note { "Blue: how many times the launcher was opened that day (each start counts once, so someone who opens it twice counts twice). Cyan: the busiest moment of the day, how many launchers were open together." }
                }
                div.tabs role="group" aria-label="Range" {
                    button type="button" data-jours="7" { "7 days" }
                    button type="button" data-jours="14" { "14 days" }
                    button type="button" data-jours="30" aria-pressed="true" { "30 days" }
                }
            }
            div.chart-box data-series=(series.to_string()) {
                @if jours_connus.len() < 2 { p.empty { "Not enough days yet to draw a curve: the count started with this version of the site." } }
            }
            div.ov-mini {
                div { span { "Launchers opened today" } strong { (historique.last().map_or(0, |j| j.1.vus)) } }
                div { span { "Per day (average)" } strong { (moyenne) } }
                div { span { "Busiest day" } strong { (meilleur) } }
                div { span { "Most in game at the same time" } strong { (historique.iter().map(|j| j.1.pic_jeu).max().unwrap_or(0)) } }
            }
        }
    }
}

fn telemetrie_bloc(t: &Value) -> Markup {
    let paires = |v: &Value| -> Vec<(String, u64)> {
        let mut l: Vec<(String, u64)> = v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
        l.sort_by_key(|x| std::cmp::Reverse(x.1));
        l
    };
    // Les deux courbes (installations et événements par jour), dessinées par admin.js
    let jours: Vec<(String, u64, u64)> = t["per_day"]
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.clone(), v["installs"].as_u64().unwrap_or(0), v["events"].as_u64().unwrap_or(0))).collect())
        .unwrap_or_default();
    let series = serde_json::json!({
        "labels": jours.iter().map(|j| j.0.clone()).collect::<Vec<_>>(),
        "a": jours.iter().map(|j| j.1).collect::<Vec<_>>(),
        "b": jours.iter().map(|j| j.2).collect::<Vec<_>>(),
        "na": "launchers sent telemetry",
        "nb": "events (games started, crashes, reports…)",
    });
    let plantages: u64 = paires(&t["crashes_by_loader"]).iter().map(|x| x.1).sum();
    html! {
        section.ov-panel.ov-chart {
            div.chart-head {
                div {
                    h2 { "Activity" }
                    div.legend-line {
                        span.k-a { i {} "Launchers that sent telemetry" }
                        span.k-b { i {} "Events sent" }
                    }
                    p.chart-note { "Only launchers that share telemetry. Blue: how many sent something that day. Cyan: how many things they sent (games started, crashes, reports…)." }
                }
                div.tabs role="group" aria-label="Range" {
                    button type="button" data-jours="7" { "7 days" }
                    button type="button" data-jours="14" { "14 days" }
                    button type="button" data-jours="30" aria-pressed="true" { "30 days" }
                }
            }
            div.chart-box data-series=(series.to_string()) {
                @if jours.len() < 2 { p.empty { "Not enough days yet to draw a curve." } }
            }
            div.ov-mini {
                div { span { "Launchers with telemetry" } strong { (t["installs"].as_u64().unwrap_or(0)) } }
                div { span { "Games started" } strong { (t["events"]["game_start"].as_u64().unwrap_or(0)) } }
                div { span { "Crashes" } strong { (plantages) } }
                div { span { "Reports" } strong { (t["reports"].as_u64().unwrap_or(0)) } }
            }
        }

    }
}

// ---------- Joueurs ----------

fn joueurs(flash: &Flash, d: &m::Joueurs) -> Markup {
    let m::Joueurs { q, filtre, lignes, total, page, pages, catalogue, comptes, grille } = d;
    let (total, page, pages) = (*total, *page, *pages);
    let (comptes, grille) = (comptes_affiches(comptes), *grille);
    let filtres = [("all", "All"), ("online", "Online"), ("granted", "Changed cosmetics"), ("banned", "Banned"), ("staff", "Staff"), ("notes", "With a note"), ("manual", "Added by hand")];
    let lien = |filtre: &str, comptes: &str, grille: bool, p: usize| {
        format!("/admin/players?q={}&filter={}&type={comptes}&view={}&page={p}", crate::outils::encoder(q), crate::outils::encoder(filtre), if grille { "grid" } else { "list" })
    };
    let lien_page = |p: usize| lien(filtre, comptes, grille, p);
    shell(
        "Players",
        Some(Onglet::Joueurs),
        Some(flash),
        html! {
            (entete("Players", Some("Every account seen by Mistly Client, and those added by hand.")))
            div.toolbar {
                form.search method="get" action="/admin/players" {
                    (icons::search())
                    input type="search" name="q" value=(q) placeholder="Username or UUID…" aria-label="Search for a player";
                    input type="hidden" name="filter" value=(filtre);
                    input type="hidden" name="type" value=(comptes);
                    input type="hidden" name="view" value=(if grille { "grid" } else { "list" });
                }
                form.add method="post" action="/admin/players/add" {
                    input type="text" name="name" placeholder="Username or UUID to add" aria-label="Add a player" required;
                    button.btn.sm type="submit" { "Add" }
                }
            }
            div.filters {
                div.chips {
                    @for (code, nom) in filtres {
                        a href=(lien(code, comptes, grille, 1)) aria-current=[(code == filtre).then_some("true")] { (nom) }
                    }
                }
                (affichage(comptes, grille, |c, g| lien(filtre, c, g, 1)))
            }
            section.panel.flush {
                @if lignes.is_empty() {
                    p.empty { "No player matches." }
                } @else if grille {
                    ul.heads {
                        @for l in lignes {
                            @let f = &l.fiche;
                            li { a href=(format!("/admin/players/{}", l.uuid)) title=(avec_tirets(&l.uuid)) {
                                (tete(f.name.as_deref(), 72))
                                strong { (nom_ou_uuid(f.name.as_deref(), &l.uuid)) }
                                small { @match f.last_seen { Some(t) => (il_y_a(t)), None => "never seen" } }
                                span.marks {
                                    @if l.en_ligne { span.tag.on { "online" } }
                                    @if f.banned { span.tag.bad { "banned" } }
                                    @if f.staff { span.tag.on { "staff" } }
                                }
                            } }
                        }
                    }
                } @else {
                    table.tbl {
                        thead { tr { th { "Player" } th { "Cosmetics" } th { "First seen" } th { "Last seen" } th.num { "Sign-ins" } } }
                        tbody {
                            @for l in lignes {
                                @let f = &l.fiche;
                                tr {
                                    td {
                                        a.who href=(format!("/admin/players/{}", l.uuid)) {
                                            (tete(f.name.as_deref(), 28))
                                            span {
                                                strong { (nom_ou_uuid(f.name.as_deref(), &l.uuid)) }
                                                small.mono { (avec_tirets(&l.uuid)) }
                                            }
                                        }
                                        @if l.en_ligne { span.tag.on { "online" } }
                                        @if f.banned { span.tag.bad { "banned" } }
                                        @if f.staff { span.tag.on { "staff" } }
                                        @if !f.note.is_empty() { span.tag title=(f.note) { "note" } }
                                    }
                                    td.muted {
                                        @for c in &f.granted { span.tag.give { "+ " (nom_choix(catalogue, c)) } }
                                        @for c in &f.revoked { span.tag.take { "− " (nom_choix(catalogue, c)) } }
                                        @if f.granted.is_empty() && f.revoked.is_empty() { "—" }
                                    }
                                    td.muted { (premiere_fois(f)) }
                                    td.muted { @match f.last_seen { Some(t) => (il_y_a(t)), None => "never" } }
                                    td.num.muted { (f.logins) }
                                }
                            }
                        }
                    }
                }
            }
            div.pager {
                span.muted { (total) " player(s)" }
                @if pages > 1 {
                    div {
                        @if page > 1 { a.btn.sm href=(lien_page(page - 1)) { "Previous" } }
                        span.muted { "page " (page) " / " (pages) }
                        @if page < pages { a.btn.sm href=(lien_page(page + 1)) { "Next" } }
                    }
                }
            }
        },
    )
}

// ---------- Fiche d'un joueur ----------

fn fiche(flash: &Flash, d: &m::Joueur, mist_id: Option<&str>) -> Markup {
    let m::Joueur { uuid, fiche: f, en_ligne, cosmetiques, early_avant, journal, regles, max_note } = d;
    let nom = f.name.as_deref();
    let action = format!("/admin/players/{uuid}");
    let bouton = |act: &str, cos: &str, texte: &str, classe: &str| {
        html! {
            form method="post" action=(action) {
                input type="hidden" name="action" value=(act);
                input type="hidden" name="cosmetic" value=(cos);
                button class=(format!("btn sm {classe}")) type="submit" { (texte) }
            }
        }
    };
    let early_ok = match (*early_avant, f.first_seen) {
        (None, _) => true,
        (Some(l), Some(v)) => v < l,
        _ => false,
    };
    shell(
        nom.unwrap_or("Player"),
        Some(Onglet::Joueurs),
        Some(flash),
        html! {
            nav.crumbs { a href="/admin/players" { "Players" } span { "/" } span { (nom_ou_uuid(nom, uuid)) } }
            section.profile.panel {
                div.avatar { (tete(nom, 96)) }
                div.who-big {
                    h1 {
                        (nom.unwrap_or("Unknown username"))
                        @if en_ligne.is_some() { span.tag.on { "online" } }
                        @if f.banned { span.tag.bad { "banned" } }
                        @if f.staff { span.tag.on { "staff" } }
                    }
                    button.uuid type="button" data-copy=(avec_tirets(uuid)) title="Copy the UUID" { code { (avec_tirets(uuid)) } (icons::copy()) }
                    div.facts {
                        div { span { "First seen" } strong { (premiere_fois(f)) } }
                        div { span { "Last seen" } strong { @match f.last_seen { Some(t) => (il_y_a(t)), None => "never" } } }
                        div { span { "Sign-ins" } strong { (f.logins) } }
                        div { span { "Early player" } strong { @if early_ok { "yes" } @else { "no" } } }
                        div { span { "Account" } strong { @if uuid.as_bytes().get(12) == Some(&b'3') { "offline" } @else { "premium" } } }
                        @if let Some(u) = mist_id { div { span { "Mist ID" } strong { a href=(format!("/admin/mistid?q={u}")) { "@" (u) } } } }
                        @if let Some(depuis) = en_ligne { div { span { "Playing for" } strong { (duree(*depuis)) } } }
                    }
                    @if let Some(n) = nom {
                        div.links {
                            a href=(site(&format!("/shop?player={n}"))) target="_blank" rel="noopener" { "3D preview" (icons::external()) }
                            a href=(format!("https://namemc.com/profile/{n}")) target="_blank" rel="noopener" { "NameMC" (icons::external()) }
                        }
                    }
                }
                div.actions {
                    @if en_ligne.is_some() {
                        form method="post" action=(action) { input type="hidden" name="action" value="kick"; button.btn.sm type="submit" { "Kick from the network" } }
                    }
                    @if f.staff {
                        form method="post" action=(action) { input type="hidden" name="action" value="unstaff"; button.btn.sm type="submit" { "Remove the staff badge" } }
                    } @else {
                        form method="post" action=(action) data-confirm="Show a blue staff check next to this player in the launcher?" {
                            input type="hidden" name="action" value="staff"; button.btn.sm type="submit" { "Make staff" }
                        }
                    }
                    @if f.banned {
                        form method="post" action=(action) { input type="hidden" name="action" value="unban"; button.btn.sm type="submit" { "Lift the ban" } }
                    } @else {
                        form method="post" action=(action) data-confirm="Ban this player from the Mistly network? They lose their cosmetics and can no longer connect." {
                            input type="hidden" name="action" value="ban"; button.btn.sm.danger type="submit" { "Ban" }
                        }
                    }
                }
            }

            div.grid2 {
                section.panel {
                    div.panel-head { h2 { (icons::sparkles()) "Cosmetics" } a.more href="/admin/cosmetics" { "Rules" (icons::arrow_right()) } }
                    @if f.banned { p.note-bad { "Banned: no cosmetic is relayed while the ban lasts." } }
                    table.tbl.cos {
                        thead { tr { th { "Cosmetic" } th { "Status" } th {} } }
                        tbody {
                            @for e in cosmetiques {
                                tr {
                                    td {
                                        strong { (e.c.nom) }
                                        small.muted { (match e.c.place.as_str() { "tete" => "head", "ailes" => "wings", "familier" => "pet", _ => "back" }) " · rule: " (nom_choix(regles, &e.regle)) }
                                    }
                                    td {
                                        @if e.permis { span.state.yes { "can wear it" } } @else { span.state.no { "cannot" } }
                                        @if e.donne { span.tag.give { "given" } }
                                        @if e.retire { span.tag.take { "taken" } }
                                        @if e.porte { span.tag.on { "wears it" } }
                                    }
                                    td.btns {
                                        @if !e.donne { (bouton("grant", &e.c.id, "Give", "")) }
                                        @if !e.retire { (bouton("revoke", &e.c.id, "Take", "danger")) }
                                        @if e.donne || e.retire { (bouton("default", &e.c.id, "Default", "ghost")) }
                                    }
                                }
                            }
                        }
                    }
                }
                section.panel {
                    div.panel-head { h2 { (icons::notes()) "Team note" } }
                    form.note method="post" action=(action) {
                        input type="hidden" name="action" value="note";
                        textarea name="note" rows="6" maxlength=(max_note) placeholder="Only visible here." { (f.note) }
                        button.btn.sm type="submit" { "Save the note" }
                    }
                    div.panel-head.sub { h2 { (icons::refresh()) "History" } }
                    @if journal.is_empty() {
                        p.empty { "No changes on this player." }
                    } @else {
                        ul.log { @for e in journal { li { time title=(date(e.at)) { (il_y_a(e.at)) } span { (e.text) } code.ip title="IP address" { (e.ip.as_deref().unwrap_or("")) } } } }
                    }
                }
            }

            section.panel.danger-zone {
                div { strong { "Delete the record" } p.muted { "Forgets this account: dates, given or taken cosmetics, note. If they play again, a new record is created (without the early player cape if the date has passed)." } }
                form method="post" action=(action) data-confirm="Permanently delete this player's record?" {
                    input type="hidden" name="action" value="forget"; button.btn.sm.danger type="submit" { "Delete" }
                }
            }
        },
    )
}

// ---------- Cosmétiques ----------

fn cosmetiques(flash: &Flash, d: &m::Cosmetiques) -> Markup {
    let m::Cosmetiques { lignes, early, regles } = d;
    shell(
        "Cosmetics",
        Some(Onglet::Cosmetiques),
        Some(flash),
        html! {
            (entete("Cosmetics", Some("Who can wear each cosmetic. A cosmetic given to or taken from a player on their page overrides the rule (except “Disabled”).")))
            section.panel.flush {
                table.tbl {
                    thead { tr { th { "Cosmetic" } th { "Rule" } th.num { "Given" } th.num { "Taken" } th.num { "Worn now" } } }
                    tbody {
                        @for l in lignes {
                            tr {
                                td { strong { (l.c.nom) } small.muted.mono { (l.c.id) } }
                                td {
                                    form.rule method="post" action="/admin/cosmetics" {
                                        input type="hidden" name="cosmetic" value=(l.c.id);
                                        select name="rule" aria-label=(format!("Rule for {}", l.c.nom)) data-autosubmit {
                                            @for r in regles {
                                                option value=(r.code) selected[r.code == l.regle] { (r.nom) @if r.code == l.c.regle_par_defaut { " (default)" } }
                                            }
                                        }
                                        noscript { button.btn.sm type="submit" { "OK" } }
                                    }
                                }
                                td.num { (l.donnes) }
                                td.num { (l.retires) }
                                td.num { (l.portes) }
                            }
                        }
                    }
                }
            }
            dl.legend {
                @for r in regles {
                    div {
                        dt { (r.nom) }
                        dd { (match r.code.as_str() {
                            "everyone" => "Every Mistly Client player.",
                            "early" => "Accounts seen before the early players date.",
                            "granted" => "Only players it was given to.",
                            "team" => "The Mistly team (staff badge), and players it was given to.",
                            "off" => "Nobody, not even those it was given to.",
                            _ => "",
                        }) }
                    }
                }
            }
            section.panel {
                div.panel-head { h2 { (icons::crown()) "Early players date" } }
                p.muted {
                    "Accounts first seen before this date get the cosmetics set to “Early players” (the early player cape). "
                    @match &early.date {
                        Some(d) => { "Current date: " strong { (d) } @if !early.depuis_la_base { " (EARLY_BEFORE variable)" } "." }
                        None => { "No date: everyone gets it." }
                    }
                    @if let Some(n) = early.eligibles { " " (n) " player(s) get it." }
                }
                form.inline method="post" action="/admin/cosmetics" {
                    input type="date" name="early_before" value=[early.date.as_deref()] aria-label="Early players date";
                    button.btn.sm type="submit" { "Save" }
                    @if early.depuis_la_base {
                        button.btn.sm.ghost type="submit" name="early_before" value="" { "Back to EARLY_BEFORE" }
                    }
                }
            }
        },
    )
}

// ---------- Boutique ----------

/// Les réglages de la boutique : une ligne par article (prix, statut, nouveautés, populaires,
/// caché), enregistrées d'un coup.
fn boutique(flash: &Flash, d: &m::Boutique) -> Markup {
    shell(
        "Shop",
        Some(Onglet::Boutique),
        Some(flash),
        html! {
            (entete("Shop", Some("Prices, status and where each item shows up in the shop. Leave a price empty to show none; “Auto” keeps the status set in the code.")))
            form.shopcfg method="post" action="/admin/shop" {
                section.panel.flush {
                    table.tbl {
                        thead { tr { th { "Item" } th { "Status" } th { "Price (€)" } th.c { "New" } th.c { "Popular" } th.c { "Hidden" } th {} } }
                        tbody {
                            @for l in &d.lignes {
                                tr.hidden-row[l.cache] {
                                    td {
                                        strong { (l.nom) }
                                        small.muted { (l.categorie) " · " code { (l.cle) } }
                                    }
                                    td {
                                        select name=(format!("{}.statut", l.cle)) aria-label=(format!("Status of {}", l.nom)) {
                                            option value="" selected[l.statut.is_none()] { "Auto (" (l.statut_defaut) ")" }
                                            @for s in &d.statuts {
                                                option value=(s.code) selected[l.statut.as_ref() == Some(&s.code)] { (s.nom) }
                                            }
                                        }
                                    }
                                    td {
                                        input.price type="text" inputmode="decimal" name=(format!("{}.prix", l.cle)) placeholder="—"
                                            value=(l.prix)
                                            aria-label=(format!("Price of {}", l.nom));
                                    }
                                    td.c { label.switch { input type="checkbox" name=(format!("{}.nouveau", l.cle)) value="1" checked[l.nouveau]; span {} } }
                                    td.c { label.switch { input type="checkbox" name=(format!("{}.populaire", l.cle)) value="1" checked[l.populaire]; span {} } }
                                    td.c { label.switch.danger { input type="checkbox" name=(format!("{}.cache", l.cle)) value="1" checked[l.cache]; span {} } }
                                    td.num { a.more href=(site(&format!("/shop/item/{}", l.cle))) target="_blank" rel="noopener" { "View" (icons::external()) } }
                                }
                            }
                        }
                    }
                }
                div.savebar {
                    p.muted { "If no item is ticked in “New” or “Popular”, the shop uses its default selection." }
                    button.btn.play type="submit" { (icons::check()) "Save the shop" }
                }
            }
        },
    )
}

// ---------- Docs de l'équipe ----------

/// Une route de l'API : méthode, chemin, qui peut l'appeler, ce qu'elle fait.
type Route = (&'static str, &'static str, &'static str, &'static str);
/// Les routes de l'API, par groupe, pour la page Docs.
const API: [(&str, &[Route]); 5] = [
    ("Website & launcher", &[
        ("GET", "/api/latest", "public", "Latest launcher release: version, date, notes and file sizes. Used by the launcher's updater and the website. 503 while GitHub was never reached."),
        ("GET", "/api/client/release", "public", "Latest Mistly Client release for the launcher (?pre=true: pre-releases too, ?channel=dev: the dev build): tag, misty-client.json and the URL of each jar, on this server once copied. Read from the site cache, so launchers never call GitHub. 503 while unknown."),
        ("GET", "/download/client/{file}", "public", "A Mistly Client jar from the copy on this server, or a redirect to GitHub."),
        ("GET", "/download/{setup|portable|linux}", "public", "Downloads the latest launcher file: server copy first, then relayed from GitHub, then a redirect to GitHub."),
        ("GET", "/api/online", "public", "Launchers open right now (seen in the last 3 minutes) and how many are in a game."),
        ("GET", "/api/online/history?days=30", "public", "Players per day (7 to 365 days): launchers opened that day, peak at once and peak in game. Numbers only."),
        ("POST", "/api/packs", "launcher", "Creates a modpack share code (8 characters, 24 h) from a profile description: a modrinth.index.json with Modrinth / CurseForge / GitHub downloads only. Mods themselves are never stored."),
        ("GET", "/api/packs/{code}", "launcher", "The profile description behind a share code, for 24 hours."),
        ("POST", "/api/presence", "launcher", "Heartbeat sent every 60 s by each open launcher: a random per-launch session id and whether a game is running. Kept in memory only."),
        ("GET", "/skin/{name} · /head/{name} · /cape/{name} · /player/{name}", "public", "Minecraft skin, cape and profile relayed from Mojang (fallback mc-heads.net), for the shop's 3D preview and player heads."),
    ]),
    ("Mistly Client (in game)", &[
        ("POST", "/api/client/login", "game", "The game proves its account like on a Minecraft server (joinServer / hasJoined at Mojang) and gets a token. The Minecraft token never leaves the game."),
        ("POST", "/api/client/login/mistid", "launcher", "An offline Minecraft account linked to a Mist ID (id.mistly.cc) gets a token: the Mist ID access token is checked with the Mistly ID public key only."),
        ("POST", "/api/client/presence", "token", "Heartbeat every minute with what the player wears (back: cape or elytra; head: hat) where the player is (activity: menu, singleplayer, lan, server or hidden), the server played on (empty unless on a server the player shows) and whether they appear to the Mistly players of that server (nearby)."),
        ("GET", "/api/client/nearby", "token", "The Mistly players in game on the same server network as the player (lobby and minigames together), with whether each is a friend or has a pending request."),
        ("GET", "/api/client/profile/{uuid}", "token", "A player's profile: name, friend or request, in game (session length, activity) or in the launcher or offline, mutual friends, and the server played on for friends only."),
        ("POST", "/api/client/players", "token", "Among the given players (those on the same server), who plays with Mistly and what they wear."),
        ("GET", "/api/client/early/{uuid}", "public", "Whether this account gets the early player cape."),
        ("GET", "/api/client/cosmetics/{uuid}", "public", "The cosmetics this account may wear (rules, given or taken cosmetics, bans), and those disabled for everyone."),
        ("GET", "/api/client/outfit", "token", "The outfit this account chose in the launcher or the game, on any PC."),
        ("POST", "/api/client/outfit", "token", "Saves the outfit just chosen (back, hat, wings and colour, pet and shoulder); the latest one wins."),
    ]),
    ("Telemetry", &[
        ("POST", "/api/telemetry", "launcher", "One event (game start, game end or crash, update…) from players who accepted telemetry."),
        ("POST", "/api/telemetry/report", "launcher", "The last console lines of a game (sent by the player, or after a crash). Answers the report code (MR-XXXXXXX)."),
        ("GET", "/api/telemetry/summary", "TELEMETRY_TOKEN", "30-day summary: installs, events, versions, games and crashes by loader, reports. Bearer token."),
        ("GET", "/api/telemetry/report/{code}", "TELEMETRY_TOKEN", "One log report. Bearer token. Also readable here in Reports."),
    ]),
    ("Pages & search engines", &[
        ("GET", "/docs/search.json", "public", "Full-text index of the documentation, for the docs search box."),
        ("GET", "/sitemap.xml · /robots.txt · /indexnow.txt", "public", "Search engines. IndexNow announces new pages to Bing and Yandex when INDEXNOW_KEY is set."),
        ("GET", "/site.webmanifest", "public", "Web app manifest (icon, name, colors)."),
    ]),
    ("Dashboard (a0.mistly.cc, in the Mist ID container)", &[
        ("GET/POST", "/login · /auth · /logout", "password + admin Mist ID", "The team password, then a Mist ID with the admin role, checked again on every request. Session kept in memory by Mist ID (hashed token, HttpOnly, Secure, SameSite=Strict, 5 min without activity). 5 wrong passwords block the address for 15 minutes, then longer."),
        ("GET", "/online.json", "session", "Live numbers of the overview, refreshed every 15 s."),
        ("GET/POST", "/mistid", "session", "Every Mist ID account: search, ban, admin role (owners only). This data is in the Mist ID container."),
        ("GET/POST", "/…", "session", "Every other page of this dashboard. These paths start at the secret address (MISTID_PANEL_PATH); anything else answers 404. Mist ID asks the website for the data and draws the page."),
        ("GET/POST", "/api/staff/… (on mistly.cc)", "Mist ID signature", "The data behind each page. Only answers requests signed with the Mist ID private key (EdDSA): valid 30 s, once, for one exact method, path and body. 404 for everyone else."),
    ]),
];

fn docs(d: &m::Diag) -> Markup {
    let pastille = |ok: bool, oui: &str, non: &str| html! { @if ok { span.tag.on { (oui) } } @else { span.tag.bad { (non) } } };
    let taille = |o: u64| if o < 1024 { format!("{o} B") } else if o < 1024 * 1024 { format!("{:.1} KB", o as f64 / 1024.0) } else { format!("{:.1} MB", o as f64 / 1048576.0) };
    shell(
        "Docs",
        Some(Onglet::Docs),
        None,
        html! {
            (entete("Docs", Some("For the team: the live state of the site, every API endpoint, how telemetry works and where data is kept. Secrets are never shown here, only whether they are set.")))
            nav.doc-toc {
                a href="#diag" { "Live diagnostics" } a href="#api" { "API endpoints" } a href="#telemetry" { "Telemetry" }
                a href="#data" { "Data files" } a href="#settings" { "Settings" } a href="#domains" { "Domains" }
            }

            section.panel #diag {
                div.panel-head { h2 { (icons::bolt()) "Live diagnostics" } span.live { i {} "live" } }
                div.diag {
                    div.diag-card {
                        h3 { "Mistly network" }
                        dl {
                            div { dt { "Open launchers" } dd { (d.launchers) " · " (d.en_partie) " in game" } }
                            div { dt { "Mistly Client players online" } dd { (d.client) } }
                            div { dt { "Player records" } dd { (d.fiches) } }
                            div { dt { "Service status" } dd { a href=(STATUS_URL) { "status.mistly.cc" } } }
                        }
                    }
                    div.diag-card {
                        h3 { "GitHub data" }
                        @for (nom, repo, s) in &d.github {
                            div.gh-row {
                                div {
                                    strong { (nom) }
                                    small.mono { (repo) }
                                }
                                @if s.versions > 0 && s.echecs == 0 { span.tag.on { "OK" } } @else if s.versions > 0 { span.tag.take { "stale" } } @else { span.tag.bad { "no data" } }
                            }
                            p.gh-detail {
                                (s.versions) " release(s) · latest " code { (s.derniere.as_deref().unwrap_or("—")) }
                                " · last fetched " (s.depuis.map_or_else(|| "never".into(), |x| if x < 60 { "just now".into() } else { format!("{} min ago", x / 60) }))
                                @if s.echecs > 0 { " · " span.bad-txt { (s.echecs) " failure(s) in a row" } }
                                @if let Some(e) = &s.erreur { br; span.bad-txt.mono { (e) } }
                            }
                        }
                        div.gh-row {
                            div { strong { "Contributor stats (footer)" } small.mono { "stats/contributors" } }
                            (pastille(d.contributeurs, "loaded", "not yet"))
                        }
                        div.gh-row {
                            div { strong { "GITHUB_TOKEN" } small { "5,000 requests/h instead of 60" } }
                            (pastille(d.github.first().is_some_and(|g| g.2.jeton), "set", "not set"))
                        }
                    }
                    div.diag-card {
                        h3 { "Data folder" }
                        p.gh-detail {
                            @match &d.dossier {
                                Some(dir) => { code { (dir) } " · must be a persistent volume (Coolify: Persistent Storage), or everything below is lost on each deploy." }
                                None => { span.bad-txt { "MISTY_CACHE_DIR is not set: nothing is saved to disk." } }
                            }
                        }
                        ul.files {
                            @for (nom, role, t) in &d.fichiers {
                                li {
                                    code { (nom) }
                                    span { (role) }
                                    @match t { Some(o) => span.tag.on { (taille(*o)) }, None => span.tag { "missing" } }
                                }
                            }
                        }
                    }
                }
            }

            section.panel #api {
                div.panel-head { h2 { (icons::layers()) "API endpoints" } span.muted { "Base: https://mistly.cc (the old misty-launcher.online still serves the API and downloads)" } }
                @for (groupe, routes) in API {
                    h3.api-g { (groupe) }
                    table.tbl.api {
                        tbody {
                            @for (methode, chemin, qui, quoi) in routes.iter() {
                                tr {
                                    td.m { span.verb.(methode.split('/').next().unwrap_or("").to_lowercase()) { (methode) } }
                                    td { code { (chemin) } p { (quoi) } }
                                    td.acces { span.tag.give { (qui) } }
                                }
                            }
                        }
                    }
                }
                p.muted.note-small { "Rate limits (per address, in memory): telemetry 240 events and 12 reports per hour, Mistly Client a few calls per minute. No IP address is stored by the public API; only dashboard actions record the IP of the team member who made them, in the log." }
            }

            section.panel #telemetry {
                div.panel-head { h2 { (icons::bolt()) "Telemetry" } }
                div.cols2 {
                    div {
                        h3 { "What is sent" }
                        ul.dots {
                            li { "Only from players who said yes on the launcher's Privacy screen (Settings → Privacy shows exactly what is sent)." }
                            li { "Only these fields are kept, anything else is dropped: a random installation id (players can draw a new one), the launcher version, the system, the RAM and the language." }
                            li { "Events: a short name and a few flat fields. Counted here: " code { "game_start" } " (with the loader), " code { "game_end" } " (crashed or not) and " code { "update" } "." }
                            li { "Log reports: the last console lines, when the player clicks “Send logs” or after a crash. Each gets a code like " code { "MR-ABCD234" } " the player gives on Discord." }
                            li { "Never kept: IP addresses (only used in memory to limit the rate)." }
                        }
                    }
                    div {
                        h3 { "Where it goes" }
                        ul.dots {
                            li { code { "telemetry/events-YYYY-MM-DD.jsonl" } " : one line per event, one file per day." }
                            li { code { "telemetry/reports/MR-XXXXXXX.json" } " : one file per report (log capped at 700 KB)." }
                            li { "Everything older than 90 days is deleted automatically." }
                            li { "On disk now: " strong { (d.telemetrie.0) } " day(s) of events, " strong { (d.telemetrie.1) } " report(s)." }
                            li { "Read with " code { "TELEMETRY_TOKEN" } " (" (if d.telemetrie.2 { "set" } else { "not set: the read endpoints answer 404" }) "), or here: Overview and Reports." }
                            li { "With " code { "DISCORD_WEBHOOK" } ", each report and a daily summary (8 am, Paris) are posted to the team's Discord channel." }
                        }
                    }
                }
            }

            section.panel #data {
                div.panel-head { h2 { (icons::archive()) "Data files" } }
                p.muted { "Everything lives in the data folder of the website, above. joueurs.json and boutique.json are written on every change; new players are saved every 20 s and when the container stops." }
            }

            section.panel #settings {
                div.panel-head { h2 { (icons::tag()) "Settings (environment variables)" } span.muted { "of the website, set in Coolify; values are never shown" } }
                table.tbl {
                    tbody {
                        @for (nom, ok, role) in &d.reglages {
                            tr {
                                td { code { (nom) } }
                                td.muted { (role) }
                                td.num { @if *ok { span.tag.on { "set" } } @else { span.tag { "not set" } } }
                            }
                        }
                    }
                }
            }

            section.panel #domains {
                div.panel-head { h2 { (icons::globe()) "Domains" } }
                table.tbl {
                    tbody {
                        tr { td { code { "mistly.cc" } } td.muted { "The website. It has no dashboard, password or staff session." } }
                        tr { td { code { "id.mistly.cc" } } td.muted { "Mist ID, the players' accounts." } }
                        tr { td { code { "a0.mistly.cc" } } td.muted { "This dashboard, served by the Mist ID container." } }
                        tr { td { code { "status.mistly.cc" } } td.muted { "Status page, outside this server (Mistly-Status repo). /status redirects there." } }
                        tr { td { code { "shop.mistly.cc" } } td.muted { "The shop at the root, /capes, /item/<id>… (SHOP_URL)." } }
                        tr { td { code { "docs.mistly.cc" } } td.muted { "The documentation at the root (DOCS_URL)." } }
                        tr { td { code { "misty-launcher.online" } } td.muted { "Old domain: pages redirect to mistly.cc, the API and downloads still answer (old launchers)." } }
                    }
                }
            }
        },
    )
}

// ---------- To-do ----------

/// La liste des choses à faire : une colonne par projet (et une pour les cosmétiques). Dans chacune, un champ pour ajouter, les
/// tâches à faire (bouton « Done ») puis celles terminées (on peut les rouvrir).
fn todo(flash: &Flash, d: &m::Todo) -> Markup {
    // la couleur et l'icône de chaque projet (un projet inconnu en a aussi)
    let allure = |code: &str| match code {
        "launcher" => ("p-lilac", icons::download()),
        "client" => ("p-pink", icons::sparkles()),
        "web" => ("p-peach", icons::globe()),
        "installer" => ("p-amber", icons::package()),
        "id" => ("p-coral", icons::id_card()),
        "cosmetics" => ("p-mint", icons::shirt()),
        _ => ("p-lilac", icons::tag()),
    };
    let bouton = |action: &str, id: u64, classe: &str, titre: &str, contenu: Markup| {
        html! {
            form method="post" action="/admin/todo" {
                input type="hidden" name="action" value=(action);
                input type="hidden" name="id" value=(id);
                button class=(classe) type="submit" title=(titre) aria-label=(titre) { (contenu) }
            }
        }
    };
    shell(
        "To-do",
        Some(Onglet::Todo),
        Some(flash),
        html! {
            (entete("To-do", Some("What's left to do on each project. Every change goes to the log with who made it.")))
            div.todo {
                @for p in &d.projets {
                    @let (teinte, ic) = allure(&p.code);
                    @let a_faire: Vec<&m::Tache> = d.taches.iter().filter(|t| t.projet == p.code && t.fait.is_none()).collect();
                    @let faites: Vec<&m::Tache> = { let mut f: Vec<_> = d.taches.iter().filter(|t| t.projet == p.code && t.fait.is_some()).collect(); f.sort_by_key(|t| std::cmp::Reverse(t.fait)); f };
                    section.todo-col.(teinte) {
                        header {
                            span.ov-ic { (ic) }
                            h2 { (p.nom) }
                            span.todo-n { (a_faire.len()) " to do" }
                        }
                        @let total = a_faire.len() + faites.len();
                        div.todo-bar title=(format!("{} / {} done", faites.len(), total)) {
                            i style=(format!("width:{}%", (faites.len() * 100).checked_div(total).unwrap_or(0))) {}
                        }
                        form.todo-add method="post" action="/admin/todo" {
                            input type="hidden" name="action" value="add";
                            input type="hidden" name="projet" value=(p.code);
                            input type="text" name="texte" placeholder="Add a task…" maxlength=(d.max_texte) required aria-label=(format!("New task for {}", p.nom));
                            button type="submit" aria-label="Add" { (icons::arrow_right()) }
                        }
                        @if a_faire.is_empty() { p.empty { "Nothing left to do." } }
                        ul.todo-list {
                            @for t in &a_faire {
                                li {
                                    (bouton("done", t.id, "todo-check", "Done", html! { (icons::check()) }))
                                    div { span { (t.texte) } small { "added " (il_y_a(t.cree)) } }
                                    (bouton("delete", t.id, "todo-del", "Delete", html! { "✕" }))
                                }
                            }
                        }
                        @if !faites.is_empty() {
                            details.todo-done {
                                summary { "Done" span { (faites.len()) } }
                                ul.todo-list {
                                    @for t in &faites {
                                        li.fait {
                                            (bouton("undo", t.id, "todo-check on", "Reopen", html! { (icons::check()) }))
                                            div { span { (t.texte) } small { "done " (il_y_a(t.fait.unwrap_or(t.cree))) } }
                                            (bouton("delete", t.id, "todo-del", "Delete", html! { "✕" }))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    )
}

// ---------- Avis ----------

/// Les avis des joueurs : la note moyenne, la répartition des étoiles, puis chaque avis (le plus
/// récent d'abord), avec son auteur quand il était connecté au réseau Mistly.
fn avis(flash: &Flash, d: &m::Avis) -> Markup {
    let m::Avis { avis, noms } = d;
    let total = avis.len();
    let moyenne = if total == 0 { 0.0 } else { avis.iter().map(|a| a.note as f64).sum::<f64>() / total as f64 };
    let etoiles = |n: u8| "★".repeat(n.min(5) as usize) + &"☆".repeat(5usize.saturating_sub(n as usize));
    shell(
        "Reviews",
        Some(Onglet::Avis),
        Some(flash),
        html! {
            (entete("Reviews", Some("What players think of Mistly, from the window shown after the patch notes. One review per player: a new one replaces the old.")))
            section.panel {
                div.panel-head { h2 { "Summary" } }
                div.facts {
                    div { span { "Reviews" } strong { (total) } }
                    div { span { "Average" } strong { @if total == 0 { "—" } @else { (format!("{moyenne:.2} / 5")) } } }
                    div { span { "With a comment" } strong { (avis.iter().filter(|a| !a.texte.is_empty()).count()) } }
                    div { span { "From a Mistly account" } strong { (avis.iter().filter(|a| a.uuid.is_some()).count()) } }
                }
                div.review-bars {
                    @for n in (1..=5u8).rev() {
                        @let c = avis.iter().filter(|a| a.note == n).count();
                        div.review-bar {
                            span.review-stars { (etoiles(n)) }
                            div.todo-bar { i style=(format!("width:{}%", (c * 100).checked_div(total).unwrap_or(0))) {} }
                            span.muted { (c) }
                        }
                    }
                }
            }
            section.panel {
                div.panel-head { h2 { "All reviews" } }
                @if avis.is_empty() { p.empty { "No review yet." } }
                ul.review-list {
                    @for (a, nom) in avis.iter().zip(noms) {
                        li {
                            div.review-head {
                                span.review-stars title=(format!("{} / 5", a.note)) { (etoiles(a.note)) }
                                @if let Some(u) = &a.uuid {
                                    a href=(format!("/admin/players/{u}")) { (nom_ou_uuid(nom.as_deref(), u)) }
                                } @else {
                                    span.muted { "Anonymous" }
                                }
                                @if !a.version.is_empty() { span.mono.muted { (a.version) } }
                                @if !a.langue.is_empty() { span.mono.muted { (a.langue) } }
                                @if a.envois > 1 { span.muted title="Reviews sent by this player (only the last one is kept)" { "×" (a.envois) } }
                                span.muted { (il_y_a(a.date)) }
                                form method="post" action="/admin/reviews" data-confirm="Delete this review?" {
                                    input type="hidden" name="id" value=(a.id);
                                    button.todo-del type="submit" title="Delete" aria-label="Delete" { "✕" }
                                }
                            }
                            @if !a.texte.is_empty() { p.review-text { (a.texte) } }
                        }
                    }
                }
            }
        },
    )
}

// ---------- Rapports ----------

fn rapports(flash: &Flash, d: &m::Rapports) -> Markup {
    let (recents, detail) = (&d.recents, d.detail.as_ref());
    let filtres: &Filtres = &d.filtres;
    let nom_cause = |c: &str| nom_choix(&d.causes, c).to_string();
    let nom_tri = |c: &str| d.tris.iter().find(|t| t.code == c).map(|t| t.nom.clone());
    // une puce de filtre : son nom, son nombre, et l'adresse qui l'active (ou la retire si active)
    let puce = |filtre: &'static str, valeur: Option<&str>, nom: &str, actif: bool| {
        let n = filtres.compte(filtre, valeur.unwrap_or(""));
        html! {
            a.tag.(if actif { "on" } else { "" }) href=(filtres.lien(filtre, valeur)) { (nom) " " span.muted { (n) } }
        }
    };
    shell(
        "Log reports",
        Some(Onglet::Rapports),
        Some(flash),
        html! {
            (entete("Log reports", Some("Sent by players with “Send logs” in the console, or automatically after a crash.")))
            form.search.wide method="get" action="/admin/reports" {
                (icons::search())
                input type="search" name="code" placeholder="Report code, for example MR-ABCD234" aria-label="Report code" autofocus[detail.is_none()];
                button.btn.sm type="submit" { "Open" }
            }
            @if let Some(r) = detail {
                section.panel {
                    div.panel-head {
                        h2.mono { (r["code"].as_str().unwrap_or("?")) }
                        a.more href="/admin/reports" { "All reports" (icons::arrow_right()) }
                    }
                    div.facts {
                        @for (cle, libelle) in [("reason", "Reason"), ("version", "Launcher"), ("game", "Game"), ("os", "Windows"), ("ram_mo", "RAM (MB)"), ("langue", "Language"), ("id", "Installation")] {
                            @if let Some(v) = r.get(cle).filter(|v| !v.is_null()) {
                                div { span { (libelle) } strong.mono { (v.as_str().map_or_else(|| v.to_string(), str::to_string)) } }
                            }
                        }
                        @if let Some(t) = r["received"].as_u64() { div { span { "Received" } strong { (date(t)) } } }
                        div { span { "Cause" } strong { (nom_cause(r["cause"].as_str().unwrap_or("other"))) @if let Some(m) = r["culprit"].as_str() { " · " span.mono { (m) } } } }
                    }
                    @let code = r["code"].as_str().unwrap_or("");
                    @let tri = r["triage"].as_str().unwrap_or("");
                    div.toolbar {
                        span.muted { "Sorted: " strong { (nom_tri(tri).unwrap_or_else(|| "not yet".into())) } }
                        div {
                            @for Choix { code: t, nom } in &d.tris {
                                form method="post" action="/admin/reports" style="display:inline" {
                                    input type="hidden" name="code" value=(code);
                                    input type="hidden" name="triage" value=(if tri == t { "" } else { t.as_str() });
                                    button.btn.sm.(if tri == t { "on" } else { "" }) type="submit" { @if tri == t { "Unmark " (nom) } @else { "Mark " (nom) } }
                                }
                                " "
                            }
                        }
                    }
                    div.logbar {
                        span.muted { "Log" }
                        div {
                            label.check { input type="checkbox" data-filter-errors; " Errors only" }
                            button.btn.sm type="button" data-copy-log { "Copy" }
                        }
                    }
                    pre.logview { (r["log"].as_str().unwrap_or("")) }
                }
            } @else {
                div.toolbar {
                    span.muted {
                        (puce("reason", None, "All", filtres.reason.is_none()))
                        " " (puce("reason", Some("crash"), "Crash", filtres.reason.as_deref() == Some("crash")))
                        " " (puce("reason", Some("manual"), "Manual", filtres.reason.as_deref() == Some("manual")))
                    }
                    a.btn.sm href="/admin/reports.zip" download { (icons::download()) "Download all reports (zip)" }
                }
                div.toolbar { span.muted {
                    (puce("triage", None, "Any status", filtres.triage.is_none()))
                    " " (puce("triage", Some("open"), "To sort", filtres.triage.as_deref() == Some("open")))
                    @for Choix { code: t, nom } in &d.tris {
                        " " (puce("triage", Some(t), nom, filtres.triage.as_ref() == Some(t)))
                    }
                } }
                div.toolbar { span.muted {
                    (puce("cause", None, "Every cause", filtres.cause.is_none()))
                    @for Choix { code: c, nom } in &d.causes {
                        @if filtres.compte("cause", c) > 0 || filtres.cause.as_ref() == Some(c) {
                            " " (puce("cause", Some(c), nom, filtres.cause.as_ref() == Some(c)))
                        }
                    }
                } }
                section.panel.flush {
                    @if recents.is_empty() {
                        p.empty { "No reports." }
                    } @else {
                        @if filtres.total > recents.len() { p.muted { "Showing the " (recents.len()) " most recent of " (filtres.total) "." } }
                        table.tbl {
                            thead { tr { th { "Code" } th { "Reason" } th { "Cause" } th { "Sorted" } th { "Game" } th { "Last line" } th.num { "Received" } } }
                            tbody {
                                @for r in recents {
                                    @let code = r["code"].as_str().unwrap_or("?");
                                    tr {
                                        td { a.mono href=(format!("/admin/reports?code={code}")) { (code) } }
                                        td { span.tag.(if r["reason"].as_str() == Some("crash") { "bad" } else { "" }) { (r["reason"].as_str().unwrap_or("—")) } }
                                        td.muted { (nom_cause(r["cause"].as_str().unwrap_or("other"))) @if let Some(m) = r["culprit"].as_str() { br; span.mono { (m) } } }
                                        td { @if let Some(n) = r["triage"].as_str().and_then(nom_tri) { span.tag.(if r["triage"].as_str() == Some("fixed") { "on" } else { "" }) { (n) } } @else { span.muted { "—" } } }
                                        td.muted { (r["game"].as_str().unwrap_or("—")) }
                                        td.muted.clip.mono { (r["last"].as_str().unwrap_or("")) }
                                        td.num.muted { @if let Some(t) = r["received"].as_u64() { (il_y_a(t)) } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    )
}

// ---------- Bug tracker ----------

/// La liste des bugs signalés sur le site, et les comptes bannis du bug tracker.
fn bugs(flash: &Flash, d: &m::Bugs) -> Markup {
    let m::Bugs { liste, statut, bannis, actif, statuts, categories } = d;
    shell(
        "Bugs",
        Some(Onglet::Bugs),
        Some(flash),
        html! {
            (entete("Bugs", Some("Reports sent from mistly.cc/report-bug (Mist ID sign-in). Change their status, reply publicly, hide, delete or ban the author.")))
            @if !actif {
                div.flash.err role="alert" { (icons::alert()) span { "Mist ID sign-in is not set (MISTID_PUBLIC_KEY): players can't report bugs yet." } }
            }
            div.toolbar {
                span.muted {
                    a.tag.(if statut.is_none() { "on" } else { "" }) href="/admin/bugs" { "All" }
                    @for s in statuts {
                        " " a.tag.(if statut.as_ref() == Some(&s.code) { "on" } else { "" }) href=(format!("/admin/bugs?status={}", s.code)) { (s.nom) }
                    }
                }
                a.btn.sm href=(site("/bugs")) target="_blank" rel="noopener" { (icons::external()) "Public page" }
            }
            section.panel.flush {
                @if liste.is_empty() {
                    p.empty { "No bugs." }
                } @else {
                    table.tbl {
                        thead { tr { th { "#" } th { "Title" } th { "Status" } th { "Area" } th { "Author" } th.num { "Sent" } } }
                        tbody {
                            @for b in liste {
                                tr {
                                    td.mono { a href=(format!("/admin/bugs/{}", b.id)) { "#" (b.id) } }
                                    td.clip {
                                        a href=(format!("/admin/bugs/{}", b.id)) { (b.titre) }
                                        @if b.masque { " " span.tag.bad { "hidden" } }
                                        @if !b.images.is_empty() { " " span.tag { (b.images.len()) " img" } }
                                    }
                                    td { span.tag.(if b.statut == "fixed" { "on" } else if b.statut == "open" { "bad" } else { "" }) { (nom_choix(statuts, &b.statut)) } }
                                    td.muted { (nom_choix(categories, &b.categorie)) }
                                    td.muted { (b.auteur.nom) }
                                    td.num.muted { (il_y_a(b.cree)) }
                                }
                            }
                        }
                    }
                }
            }
            section.panel {
                div.panel-head { h2 { "Banned from the bug tracker" } }
                @if bannis.is_empty() {
                    p.empty { "Nobody is banned." }
                } @else {
                    table.tbl {
                        thead { tr { th { "Account" } th { "Discord ID" } th { "Reason" } th.num { "Since" } th {} } }
                        tbody {
                            @for (id, b) in bannis {
                                tr {
                                    td { (b.nom) }
                                    td.mono.muted { (id) }
                                    td.muted { (b.raison) }
                                    td.num.muted { (il_y_a(b.quand)) }
                                    td.num {
                                        form method="post" action="/admin/bugs/unban" {
                                            input type="hidden" name="discord" value=(id);
                                            button.btn.sm type="submit" { "Unban" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    )
}

/// Un bug : ses détails, ses images et les actions de l'équipe.
fn bug(flash: &Flash, d: &m::UnBug) -> Markup {
    let m::UnBug { bug: b, banni, statuts, categories, max_reponse } = d;
    let action = |nom: &str, libelle: &str, classe: &str, confirmer: Option<&str>| {
        html! {
            form method="post" action=(format!("/admin/bugs/{}", b.id)) data-confirm=[confirmer] {
                input type="hidden" name="action" value=(nom);
                button class=(format!("btn sm {classe}")) type="submit" { (libelle) }
            }
        }
    };
    shell(
        &format!("Bug #{}", b.id),
        Some(Onglet::Bugs),
        Some(flash),
        html! {
            section.panel {
                div.panel-head {
                    h2 { "#" (b.id) " · " (b.titre) }
                    a.more href="/admin/bugs" { "All bugs" (icons::arrow_right()) }
                }
                div.facts {
                    div { span { "Status" } strong { (nom_choix(statuts, &b.statut)) } }
                    div { span { "Area" } strong { (nom_choix(categories, &b.categorie)) } }
                    div { span { "Version" } strong.mono { (b.version.as_deref().unwrap_or("—")) } }
                    div { span { "Author" } strong { (b.auteur.nom) } }
                    div { span { "Author ID" } strong.mono { (b.auteur.id) } }
                    div { span { "Sent" } strong { (date(b.cree)) } }
                    div { span { "Updated" } strong { (date(b.maj)) } }
                    div { span { "Visible" } strong { @if b.masque { "Hidden" } @else { "Yes" } } }
                    div { span { "GitHub" } strong { @if let Some(u) = b.issue.as_ref().filter(|u| u.starts_with("https://github.com/")) { a href=(u) target="_blank" rel="noopener" { "Issue #" (u.rsplit('/').next().unwrap_or("")) } } @else { "—" } } }
                }
                pre.logview.bug-text { (b.description) }
                @if !b.images.is_empty() {
                    div.bug-shots {
                        @for n in &b.images {
                            a href=(site(&format!("/bugs/img/{n}"))) target="_blank" rel="noopener" { img src=(site(&format!("/bugs/img/{n}"))) alt="Screenshot" loading="lazy"; }
                        }
                    }
                }
            }
            section.panel {
                div.panel-head { h2 { "Status and public reply" } }
                form.bug-edit method="post" action=(format!("/admin/bugs/{}", b.id)) {
                    input type="hidden" name="action" value="save";
                    label { span.muted { "Status" }
                        select name="status" {
                            @for s in statuts { option value=(s.code) selected[s.code == b.statut] { (s.nom) } }
                        }
                    }
                    label { span.muted { "Reply shown on the public page (empty: none)" }
                        textarea name="reply" rows="5" maxlength=(max_reponse) { (b.reponse.as_deref().unwrap_or("")) }
                    }
                    button.btn.play.sm type="submit" { "Save" }
                }
            }
            section.panel {
                div.panel-head { h2 { "Moderation" } }
                div.bug-actions {
                    @if b.masque { (action("show", "Show on the site", "", None)) } @else { (action("hide", "Hide from the site", "", None)) }
                    (action("delete", "Delete the report and its images", "danger", Some("Delete this report for good?")))
                    a.btn.sm href=(site(&format!("/bugs/{}", b.id))) target="_blank" rel="noopener" { (icons::external()) "Public page" }
                }
                @if *banni {
                    p.muted { (b.auteur.nom) " is banned from the bug tracker." }
                    form method="post" action="/admin/bugs/unban" {
                        input type="hidden" name="discord" value=(b.auteur.id);
                        button.btn.sm type="submit" { "Unban " (b.auteur.nom) }
                    }
                } @else {
                    form.bug-ban method="post" action=(format!("/admin/bugs/{}", b.id)) data-confirm=(format!("Ban {} from the bug tracker?", b.auteur.nom)) {
                        input type="hidden" name="action" value="ban";
                        input type="text" name="reason" maxlength="300" placeholder="Reason (shown to them)" aria-label="Reason";
                        label.check { input type="checkbox" name="hide_all" value="1" checked; " Hide all their reports" }
                        button.btn.sm.danger type="submit" { "Ban " (b.auteur.nom) }
                    }
                }
            }
        },
    )
}

// ---------- Journal ----------

fn journal(d: &m::Journal) -> Markup {
    let log = &d.log;
    shell(
        "Log",
        Some(Onglet::Journal),
        None,
        html! {
            (entete("Log", Some("Everything changed from the dashboard, newest first.")))
            section.panel {
                @if log.is_empty() {
                    p.empty { "The log is empty." }
                } @else {
                    ul.log.full { @for e in log.iter().rev() { li { time { (date(e.at)) } span { (e.text) } code.ip title="IP address" { (e.ip.as_deref().unwrap_or("")) } } } }
                }
            }
        },
    )
}

// ---------- Base de données ----------

fn base(flash: &Flash, d: &m::Base) -> Markup {
    let m::Base { json, joueurs, journal, dossier, catalogue } = d;
    shell(
        "Database",
        Some(Onglet::Base),
        Some(flash),
        html! {
            (entete("Database", Some("The content of joueurs.json: player records, cosmetic rules and the early players date.")))
            div.toolbar {
                span.muted {
                    (joueurs) " record(s) · " (journal) " log entries (not editable here) · data folder: "
                    @match dossier { Some(d) => code { (d) }, None => strong.bad-txt { "none, nothing is saved to disk" } }
                }
                a.btn.sm href="/admin/database.json" download { (icons::download()) "Download a backup" }
            }
            section.panel {
                form.dbedit method="post" action="/admin/database" data-confirm="Replace the whole database with this content? Download a backup first." {
                    textarea name="json" spellcheck="false" autocomplete="off" aria-label="Database JSON content" { (json) }
                    div.dbbar {
                        p.muted {
                            "UUID as key (32 hex digits, no dashes). "
                            "Cosmetics: " @for (i, c) in catalogue.iter().enumerate() { @if i > 0 { ", " } code { (c.code) } } ". "
                            "Rules: " code { "everyone" } ", " code { "early" } ", " code { "granted" } ", " code { "team" } ", " code { "off" } "."
                        }
                        span #json-state.muted {}
                        button.btn.play.sm type="submit" { "Save the database" }
                    }
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "Jan 1, 1970, 00:00");
        assert_eq!(date(951_782_400), "Feb 29, 2000, 00:00");
        assert_eq!(date(1_798_212_239), "Dec 25, 2026, 15:23");
        assert_eq!(date(1_798_761_599), "Dec 31, 2026, 23:59");
    }

    #[test]
    fn donnees_vides_ou_inconnues() {
        let (s, dossier) = Stockage::temporaire();
        let flash = Flash { ok: None, err: None };
        for vue in ["accueil", "joueurs", "fiche", "cosmetiques", "boutique", "docs", "todo", "avis", "rapports", "bugs", "bug", "journal", "base"] {
            assert!(page(vue, serde_json::json!({}), &flash, &s).is_some(), "{vue}");
        }
        assert!(page("autre", Value::Null, &flash, &s).is_none());
        let _ = std::fs::remove_dir_all(dossier);
    }
}
