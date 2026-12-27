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
//! seulement, chacun avec son jeton anti-CSRF, envoyés depuis notre origine. Seule exception : le
//! captcha de la page de connexion et de la page de vérification (`captcha.rs`).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use serde::Deserialize;
use std::sync::{Arc, LazyLock};

use crate::Etat;
use crate::captcha;
use crate::debit::Sorte;
use crate::fournisseurs;
use crate::outils::maintenant;
use crate::outils::{
    adresse, ajouter_cookie, aleatoire, cookie, egal, meme_origine, nettoyer, pseudo_valide,
    redirection,
};
use crate::profil;
use crate::scene;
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

/// `style.css` et les règles du joueur en 3D (générées une fois).
static FEUILLE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "{STYLE}\n{}\n/* joueur en 3D (profil.rs) */\n{}\n/* cosmétiques portés (tenue.rs) */\n{}\n",
        include_str!("../public/compte.css"),
        profil::css(),
        crate::tenue::css()
    )
});

/// L'empreinte de la feuille, dans son adresse : une nouvelle version n'attend pas la fin du cache.
pub static VERSION_STYLE: LazyLock<String> = LazyLock::new(|| crate::outils::empreinte(FEUILLE.as_str()).chars().filter(char::is_ascii_alphanumeric).take(12).collect());

pub async fn style() -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        FEUILLE.as_str(),
    )
        .into_response()
}

/// `GET /assets/{fichier}` : l'icône, les polices, les textures et les drapeaux, compilés dans le binaire (liste fermée).
pub async fn ressource(Path(fichier): Path<String>) -> Response {
    let drapeau = fichier.strip_prefix("drapeau-").and_then(|f| f.strip_suffix(".png")).and_then(crate::synchro::drapeau);
    if let Some(png) = crate::tenue::texture(&fichier).or(drapeau) {
        return ([(header::CONTENT_TYPE, "image/png")], png).into_response();
    }
    let (genre, octets): (&str, &'static [u8]) = match fichier.as_str() {
        "icone.png" => ("image/png", include_bytes!("../public/assets/icone.png")),
        "Geist-latin.woff2" => (
            "font/woff2",
            include_bytes!("../public/assets/Geist-latin.woff2"),
        ),
        "Geist-latin-ext.woff2" => (
            "font/woff2",
            include_bytes!("../public/assets/Geist-latin-ext.woff2"),
        ),
        "GeistMono-latin.woff2" => (
            "font/woff2",
            include_bytes!("../public/assets/GeistMono-latin.woff2"),
        ),
        "Silkscreen-Regular.woff2" => (
            "font/woff2",
            include_bytes!("../public/assets/Silkscreen-Regular.woff2"),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, genre)], octets).into_response()
}

/// Le paysage en pixel art de mistly.cc, tiré une fois pour toutes.
pub(crate) static SCENE: LazyLock<String> = LazyLock::new(|| {
    scene::render(&scene::SceneOptions {
        seed: 7,
        moon_x: 0.7,
        moon_r: 44,
    })
});

pub(crate) const SITE: &str = "https://mistly.cc";

/// Icônes (traits, comme celles de mistly.cc).
pub mod icone {
    use maud::{Markup, PreEscaped};

    fn trait_(chemins: &str) -> Markup {
        PreEscaped(format!(
            r#"<svg class="ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{chemins}</svg>"#
        ))
    }
    pub fn cadenas() -> Markup {
        trait_(
            r#"<rect x="4" y="10.5" width="16" height="10.5" rx="2"/><path d="M8 10.5V7a4 4 0 0 1 8 0v3.5"/>"#,
        )
    }
    pub fn fleche() -> Markup {
        trait_(r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#)
    }
    pub fn alerte() -> Markup {
        trait_(r#"<path d="M12 3l10 18H2z"/><path d="M12 10v5M12 18h.01"/>"#)
    }
    pub fn coche() -> Markup {
        trait_(r#"<path d="M5 12l5 5 9-10"/>"#)
    }
    pub fn globe() -> Markup {
        trait_(
            r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>"#,
        )
    }
    pub fn utilisateur() -> Markup {
        trait_(r#"<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>"#)
    }
    pub fn lien() -> Markup {
        trait_(
            r#"<path d="M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-1 1"/><path d="M14 10a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l1-1"/>"#,
        )
    }
    pub fn amis() -> Markup {
        trait_(
            r#"<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0"/><path d="M16 4.5a3.5 3.5 0 0 1 0 7M18 14a6.5 6.5 0 0 1 3.5 6"/>"#,
        )
    }
    pub fn cape() -> Markup {
        trait_(r#"<path d="M8 3h8l1 3-1 15-4-2-4 2-1-15z"/><path d="M8 3l4 4 4-4"/>"#)
    }
    pub fn couronne() -> Markup {
        trait_(r#"<path d="M3 8l4 4 5-7 5 7 4-4-2 11H5z"/>"#)
    }
    pub fn ecran() -> Markup {
        trait_(r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#)
    }
    pub fn synchro() -> Markup {
        trait_(
            r#"<path d="M20 11a8 8 0 0 0-14.6-4.5L3 9"/><path d="M3 4v5h5"/><path d="M4 13a8 8 0 0 0 14.6 4.5L21 15"/><path d="M21 20v-5h-5"/>"#,
        )
    }
    pub fn pause() -> Markup {
        trait_(r#"<circle cx="12" cy="12" r="9"/><path d="M10 9v6M14 9v6"/>"#)
    }
    pub fn graphique() -> Markup {
        trait_(r#"<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>"#)
    }
    pub fn coeur() -> Markup {
        trait_(
            r#"<path d="M12 20s-7-4.4-9.2-9A5 5 0 0 1 12 6a5 5 0 0 1 9.2 5c-2.2 4.6-9.2 9-9.2 9z"/>"#,
        )
    }
    pub fn etoile() -> Markup {
        trait_(
            r#"<path d="M12 3l2.8 5.7 6.2.9-4.5 4.4 1 6.2L12 17.3 6.5 20.2l1-6.2L3 9.6l6.2-.9z"/>"#,
        )
    }
    pub fn telecharger() -> Markup {
        trait_(r#"<path d="M12 4v11M7 10l5 5 5-5M4 20h16"/>"#)
    }
    pub fn reglages() -> Markup {
        trait_(r#"<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.5"/><circle cx="8" cy="17" r="2.5"/>"#)
    }
    pub fn chevron() -> Markup {
        trait_(r#"<path d="M7 10l5 5 5-5"/>"#)
    }
    pub fn sortie() -> Markup {
        trait_(r#"<path d="M15 4h4a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-4M10 17l5-5-5-5M15 12H4"/>"#)
    }
    pub fn github() -> Markup {
        PreEscaped(r#"<svg class="ic" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 .5a11.5 11.5 0 0 0-3.6 22.4c.6.1.8-.3.8-.6v-2c-3.2.7-3.9-1.5-3.9-1.5-.5-1.3-1.3-1.7-1.3-1.7-1-.7.1-.7.1-.7 1.2.1 1.8 1.2 1.8 1.2 1 1.8 2.8 1.3 3.5 1 .1-.8.4-1.3.7-1.6-2.6-.3-5.3-1.3-5.3-5.7 0-1.3.5-2.3 1.2-3.1-.1-.3-.5-1.5.1-3.1 0 0 1-.3 3.2 1.2a11 11 0 0 1 5.8 0c2.2-1.5 3.2-1.2 3.2-1.2.6 1.6.2 2.8.1 3.1.8.8 1.2 1.8 1.2 3.1 0 4.4-2.7 5.4-5.3 5.7.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A11.5 11.5 0 0 0 12 .5z"/></svg>"#.into())
    }
    pub fn discord() -> Markup {
        PreEscaped(r#"<svg class="ic" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M20.32 4.37a19.8 19.8 0 0 0-4.89-1.52.07.07 0 0 0-.08.04c-.21.38-.44.86-.6 1.25a18.3 18.3 0 0 0-5.5 0 12.6 12.6 0 0 0-.61-1.25.08.08 0 0 0-.08-.04 19.7 19.7 0 0 0-4.88 1.52.07.07 0 0 0-.04.03C.53 9.05-.32 13.58.1 18.06a.08.08 0 0 0 .03.05 19.9 19.9 0 0 0 6 3.03.08.08 0 0 0 .08-.03c.46-.63.87-1.3 1.23-2a.08.08 0 0 0-.04-.1 13.1 13.1 0 0 1-1.88-.9.08.08 0 0 1 0-.12l.38-.3a.07.07 0 0 1 .07-.01c3.93 1.8 8.18 1.8 12.06 0a.07.07 0 0 1 .08.01l.37.3a.08.08 0 0 1 0 .12c-.6.35-1.22.65-1.88.9a.08.08 0 0 0-.04.1c.36.7.78 1.37 1.23 2a.08.08 0 0 0 .08.03 19.8 19.8 0 0 0 6-3.03.08.08 0 0 0 .04-.05c.5-5.18-.84-9.67-3.55-13.66a.06.06 0 0 0-.03-.03zM8.02 15.33c-1.18 0-2.16-1.08-2.16-2.42s.96-2.42 2.16-2.42c1.21 0 2.18 1.1 2.16 2.42 0 1.34-.96 2.42-2.16 2.42zm7.97 0c-1.18 0-2.15-1.08-2.15-2.42s.95-2.42 2.15-2.42c1.21 0 2.18 1.1 2.16 2.42 0 1.34-.95 2.42-2.16 2.42z"/></svg>"#.into())
    }
    pub fn google() -> Markup {
        PreEscaped(r##"<svg class="ic" viewBox="0 0 24 24" aria-hidden="true"><path fill="#4285F4" d="M23.5 12.27c0-.85-.08-1.67-.22-2.45H12v4.64h6.45a5.52 5.52 0 0 1-2.4 3.62v3h3.88c2.27-2.09 3.57-5.17 3.57-8.81z"/><path fill="#34A853" d="M12 24c3.24 0 5.96-1.07 7.94-2.9l-3.88-3.02c-1.07.72-2.45 1.15-4.06 1.15-3.12 0-5.77-2.11-6.71-4.95H1.3v3.11A12 12 0 0 0 12 24z"/><path fill="#FBBC05" d="M5.29 14.28a7.2 7.2 0 0 1 0-4.56V6.61H1.3a12 12 0 0 0 0 10.78z"/><path fill="#EA4335" d="M12 4.77c1.76 0 3.34.6 4.58 1.8l3.44-3.44A11.5 11.5 0 0 0 12 0 12 12 0 0 0 1.3 6.61l3.99 3.11C6.23 6.88 8.88 4.77 12 4.77z"/></svg>"##.into())
    }
}

/// Une page : à gauche le contenu, à droite le paysage (comme la connexion du tableau de bord).
pub fn gabarit(fr: bool, titre: &str, contenu: Markup) -> Response {
    let page = html! {
        (DOCTYPE)
        html lang=(t(fr, "fr", "en")) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                meta name="color-scheme" content="dark";
                title { (titre) " · Mistly ID" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href={ "/style.css?v=" (VERSION_STYLE.as_str()) };
            }
            body {
                div.lg {
                    section.lg-side {
                        a.lg-host href="/" { "id.mistly.cc" }
                        main.lg-main { (contenu) }
                        nav.lg-foot {
                            a href={ (SITE) "/privacy?lang=" (t(fr, "fr", "en")) } { (t(fr, "Confidentialité", "Privacy")) }
                            a href={ (SITE) "/terms?lang=" (t(fr, "fr", "en")) } { (t(fr, "Conditions", "Terms")) }
                            a href=(SITE) { "mistly.cc" }
                        }
                    }
                    div.lg-art {
                        div.lg-sky aria-hidden="true" { (PreEscaped(SCENE.as_str())) }
                        p.lg-quote aria-hidden="true" { "Light as the mist." }
                    }
                }
            }
        }
    };
    let mut res = page.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res
}

/// Le logo et « Mistly ID », en haut des petites pages.
pub(crate) fn marque(sous_titre: &str) -> Markup {
    html! {
        img.lg-logo src="/assets/icone.png" alt="" width="56" height="56";
        h1 { "Mistly " strong { "ID" } }
        p.lg-sub { (sous_titre) }
    }
}

pub fn erreur(fr: bool, statut: StatusCode, message: &str) -> Response {
    let mut res = gabarit(
        fr,
        t(fr, "Erreur", "Error"),
        html! {
            (marque(t(fr, "Oups, quelque chose a coincé.", "Oops, something went wrong.")))
            div.flash.err role="alert" { (icone::alerte()) span { (message) } }
            a.bouton href="/" { span { (t(fr, "Retour", "Back")) } (icone::fleche()) }
        },
    );
    *res.status_mut() = statut;
    res
}

pub async fn introuvable(entetes: HeaderMap) -> Response {
    let fr = francais(&entetes);
    erreur(
        fr,
        StatusCode::NOT_FOUND,
        t(fr, "Cette page n'existe pas.", "This page doesn't exist."),
    )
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
    Some(Connecte {
        cookie: c,
        compte,
        csrf,
    })
}

/// Formulaire envoyé par une page à nous, avec le bon jeton anti-CSRF.
pub(crate) fn formulaire_ok(etat: &Etat, entetes: &HeaderMap, csrf: &str) -> Option<Connecte> {
    if !meme_origine(entetes, &etat.config.url) {
        return None;
    }
    let s = connecte(etat, entetes)?;
    egal(&s.csrf, csrf).then_some(s)
}

pub(crate) fn refuse(fr: bool) -> Response {
    erreur(
        fr,
        StatusCode::FORBIDDEN,
        t(
            fr,
            "Session expirée : recharge la page et réessaie.",
            "Session expired: reload the page and try again.",
        ),
    )
}

// ───────────── Pages ─────────────

#[derive(Deserialize, Default)]
pub struct Message {
    msg: Option<String>,
    /// « Synchroniser » demandé à cette date : la page attend le launcher
    sync: Option<u64>,
    /// le compte Minecraft affiché (pseudo)
    mc: Option<String>,
    /// le cosmétique essayé, sans l'équiper
    #[serde(rename = "try")]
    essai: Option<String>,
    /// « back » : le joueur vu de dos
    view: Option<String>,
}

/// Messages connus seulement (jamais de texte venu de l'adresse).
pub(crate) fn message(fr: bool, code: &str) -> Option<(bool, &'static str)> {
    Some(match code {
        "linked" => (
            true,
            if fr {
                "Compte lié."
            } else {
                "Account linked."
            },
        ),
        "unlinked" => (
            true,
            if fr {
                "Compte retiré."
            } else {
                "Account removed."
            },
        ),
        "renamed" => (true, if fr { "Nom changé." } else { "Name changed." }),
        "username_changed" => (
            true,
            if fr {
                "Nom d'utilisateur changé."
            } else {
                "Username changed."
            },
        ),
        "username_invalid" => (
            false,
            if fr {
                "Nom d'utilisateur invalide (3 à 20 caractères : a-z, 0-9, _ et point)."
            } else {
                "Invalid username (3 to 20 characters: a-z, 0-9, _ and dot)."
            },
        ),
        "username_taken" => (
            false,
            if fr {
                "Ce nom d'utilisateur est déjà pris."
            } else {
                "This username is already taken."
            },
        ),
        "username_soon" => (
            false,
            if fr {
                "Un changement de nom d'utilisateur tous les 7 jours."
            } else {
                "One username change every 7 days."
            },
        ),
        "premium_removed" => (
            true,
            if fr {
                "Compte premium retiré."
            } else {
                "Premium account removed."
            },
        ),
        "added" => (
            true,
            if fr {
                "Pseudo ajouté."
            } else {
                "Username added."
            },
        ),
        "removed" => (
            true,
            if fr {
                "Pseudo retiré."
            } else {
                "Username removed."
            },
        ),
        "launcher" => (
            true,
            if fr {
                "Mistly Launcher est connecté à ton Mist ID : tu peux retourner au launcher."
            } else {
                "Mistly Launcher is signed in to your Mist ID: you can go back to the launcher."
            },
        ),
        "welcome" => (
            true,
            if fr {
                "Bienvenue sur Mist ID ! Tout est réglé."
            } else {
                "Welcome to Mist ID! You're all set."
            },
        ),
        "sync_on" => (
            true,
            if fr {
                "Synchronisation activée : le launcher enverra ses réglages à sa prochaine connexion."
            } else {
                "Sync is on: the launcher will send its settings next time it connects."
            },
        ),
        "sync_off" => (
            true,
            if fr {
                "Synchronisation coupée : les données gardées sont effacées."
            } else {
                "Sync is off: the stored data was deleted."
            },
        ),
        "sync_none" => (
            false,
            if fr {
                "Rien à régler pour l'instant : connecte le launcher avec la synchronisation activée."
            } else {
                "Nothing to change yet: connect the launcher with sync turned on."
            },
        ),
        "saved" => (
            true,
            if fr {
                "Enregistré : le launcher l'appliquera à sa prochaine synchronisation."
            } else {
                "Saved: the launcher will apply it at its next sync."
            },
        ),
        "outfit" => (true, if fr { "Tenue changée : le launcher et le jeu la reprennent dans quelques minutes." } else { "Outfit changed: the launcher and the game pick it up within a few minutes." }),
        "outfit_failed" => (false, if fr { "mistly.cc n'a pas pu changer la tenue : réessaie dans un moment." } else { "mistly.cc couldn't change the outfit: try again in a moment." }),
        "everywhere" => (
            true,
            if fr {
                "Tous tes appareils ont été déconnectés."
            } else {
                "All your devices were signed out."
            },
        ),
        "site_out" => (true, t(fr, "mistly.cc est déconnecté.", "mistly.cc is signed out.")),
        "companion" => (true, t(fr, "Minime réglé : le launcher et le jeu le reprennent dans quelques minutes.", "Minime updated: the launcher and the game pick it up within a few minutes.")),
        "companion_unknown" => (false, t(fr, "Aucun joueur Minecraft avec ce pseudo n'a de skin.", "No Minecraft player with that username has a skin.")),
        "review_sent" => (true, t(fr, "Merci ! L'équipe a reçu ton avis.", "Thank you! The team got your review.")),
        "review_rating" => (false, t(fr, "Choisis une note de 1 à 5 étoiles.", "Pick a rating from 1 to 5 stars.")),
        "review_failed" => (false, t(fr, "Ton avis n'est pas parti : réessaie dans un moment.", "Your review wasn't sent: try again in a moment.")),
        "dashboard_out" => (true, t(fr, "Mistly Admin est déconnecté.", "Mistly Admin is signed out.")),
        "site_fail" => (false, t(fr, "mistly.cc ne répond pas : réessaie dans un moment.", "mistly.cc isn't answering: try again in a moment.")),
        "syncing" => (true, t(fr, "Synchronisation avec ton launcher…", "Syncing with your launcher…")),
        "synced" => (true, t(fr, "Launcher synchronisé.", "Launcher synced.")),
        "sync_silent" => (
            false,
            t(
                fr,
                "Le launcher n'a pas répondu : ouvre-le, connecté à ce Mist ID, puis réessaie.",
                "The launcher didn't answer: open it, signed in to this Mist ID, then try again.",
            ),
        ),
        "already_linked" => (
            false,
            if fr {
                "Ce compte est déjà lié à un autre Mist ID."
            } else {
                "This account is already linked to another Mist ID."
            },
        ),
        "last_link" => (
            false,
            if fr {
                "Garde au moins un moyen de te connecter."
            } else {
                "Keep at least one way to sign in."
            },
        ),
        "too_many" => (
            false,
            if fr {
                "3 pseudos au maximum."
            } else {
                "3 usernames at most."
            },
        ),
        "taken" => (
            false,
            if fr {
                "Ce pseudo est déjà pris par un autre Mist ID."
            } else {
                "This username is already taken by another Mist ID."
            },
        ),
        "premium" => (
            false,
            if fr {
                "Ce pseudo appartient à un compte Minecraft premium : il ne peut pas être ajouté."
            } else {
                "This username belongs to a premium Minecraft account: it can't be added."
            },
        ),
        "invalid" => (
            false,
            if fr {
                "Pseudo invalide (3 à 16 lettres, chiffres ou _)."
            } else {
                "Invalid username (3 to 16 letters, digits or _)."
            },
        ),
        "mojang" => (
            false,
            if fr {
                "Mojang ne répond pas : réessaie dans un moment."
            } else {
                "Mojang isn't answering: try again in a moment."
            },
        ),
        "slow" => (
            false,
            if fr {
                "Trop d'essais : réessaie plus tard."
            } else {
                "Too many tries: try again later."
            },
        ),
        "login_failed" => (
            false,
            if fr {
                "La connexion a échoué. Réessaie."
            } else {
                "Sign-in failed. Try again."
            },
        ),
        "captcha" => (false, t(fr, "La vérification anti-robots n'est pas passée : réessaie.", "The anti-bot check didn't go through: try again.")),
        _ => return None,
    })
}

pub async fn accueil(
    State(etat): State<Arc<Etat>>,
    Query(q): Query<Message>,
    entetes: HeaderMap,
) -> Response {
    let fr = francais(&entetes);
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return erreur(
            fr,
            StatusCode::TOO_MANY_REQUESTS,
            t(fr, "Trop de requêtes.", "Too many requests."),
        );
    }
    let msg = q.msg.as_deref().and_then(|m| message(fr, m));
    match connecte(&etat, &entetes) {
        Some(s) if !s.compte.intro => crate::intro::page(fr, &s, 1, None, &Default::default(), msg),
        Some(s) => {
            // « Synchroniser » : fait, en attente du launcher (la page se recharge), ou sans réponse
            let (code, rafraichir) = match q.sync {
                Some(t) if etat.appels.fait(&s.compte.id) >= t => ("synced", None),
                Some(t) if maintenant().saturating_sub(t) < 25 => ("syncing", Some(format!("2;url=/?sync={t}"))),
                Some(_) => ("sync_silent", None),
                None => (q.msg.as_deref().unwrap_or(""), None),
            };
            let demande = crate::compte::Demande { code, message: message(fr, code), mc: q.mc.as_deref(), essai: q.essai.as_deref(), dos: q.view.as_deref() == Some("back"), rafraichir: rafraichir.as_deref() };
            crate::compte::page(&etat, fr, &s, demande).await
        }
        None => page_connexion(&etat, fr, None, msg),
    }
}

/// Boutons Google / Discord. `demande` : une application attend (launcher).
pub fn page_connexion(
    etat: &Etat,
    fr: bool,
    demande: Option<(&str, &str)>,
    msg: Option<(bool, &str)>,
) -> Response {
    let sous_titre = match demande {
        Some((_, app)) => format!(
            "{app} {}",
            t(
                fr,
                "veut se connecter à ton Mist ID.",
                "wants to connect to your Mist ID."
            )
        ),
        None => t(
            fr,
            "Un seul compte pour le launcher, le réseau et le site Mistly.",
            "One account for the Mistly launcher, network and website.",
        )
        .to_string(),
    };
    let mut res = gabarit(
        fr,
        t(fr, "Connexion", "Sign in"),
        html! {
            (marque(&sous_titre))
            (bandeau(msg))
            // un seul formulaire, donc un seul captcha : chaque bouton l'envoie à son adresse
            form.lg-form.a-verifier method="post" {
                @if let Some((id, _)) = demande { input type="hidden" name="demande" value=(id); }
                @for f in Fournisseur::TOUS {
                    @if fournisseurs::actif(&etat.config, f) {
                        button class={ "bouton " (f.code()) } type="submit" formaction={ "/login/" (f.code()) } {
                            @match f { Fournisseur::Google => (icone::google()), Fournisseur::Discord => (icone::discord()) }
                            span { (t(fr, "Continuer avec ", "Continue with ")) (f.nom()) }
                        }
                    }
                }
                (captcha::widget(&etat.config, fr, captcha::CONNEXION))
            }
            p.lg-note {
                (icone::cadenas())
                span { (t(fr, "Mistly ne reçoit que l'identifiant de ton compte Google ou Discord : ni mot de passe, ni email.",
                          "Mistly only gets the id of your Google or Discord account: no password, no email.")) }
            }
            div.lg-social {
                a href="https://discord.mistly.cc" aria-label="Discord" title="Discord" { (icone::discord()) }
                a href="https://github.com/Mistly-MC/Mistly-ID" aria-label="GitHub" title="GitHub" { (icone::github()) }
                a href=(SITE) aria-label="mistly.cc" title="mistly.cc" { (icone::globe()) }
            }
        },
    );
    if etat.config.turnstile.is_some() {
        res.extensions_mut().insert(captcha::AvecCaptcha);
    }
    res
}

/// Thèmes du launcher, dans l'ordre de `Reglages::theme`.
/// « il y a 5 min », « il y a 2 j »…
pub(crate) fn il_y_a(fr: bool, quand: u64) -> String {
    let s = maintenant().saturating_sub(quand);
    let (n, fr_u, en_u) = match s {
        0..60 => return t(fr, "à l'instant", "just now").to_string(),
        60..3600 => (s / 60, "min", "min"),
        3600..86_400 => (s / 3600, "h", "h"),
        _ => (s / 86_400, "j", "d"),
    };
    if fr {
        format!("il y a {n} {fr_u}")
    } else {
        format!("{n} {en_u} ago")
    }
}

pub(crate) fn bandeau(msg: Option<(bool, &str)>) -> Markup {
    html! {
        @if let Some((ok, texte)) = msg {
            @if ok {
                div.flash.ok role="status" { (icone::coche()) span { (texte) } }
            } @else {
                div.flash.err role="alert" { (icone::alerte()) span { (texte) } }
            }
        }
    }
}

// ───────────── Connexion chez Google ou Discord ─────────────

#[derive(Deserialize, Default)]
pub struct Commencer {
    demande: Option<String>,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

/// `POST /login/{fournisseur}` : part chez Google ou Discord.
pub async fn commencer(
    State(etat): State<Arc<Etat>>,
    Path(f): Path<String>,
    entetes: HeaderMap,
    Form(c): Form<Commencer>,
) -> Response {
    let fr = francais(&entetes);
    if !meme_origine(&entetes, &etat.config.url) {
        return refuse(fr);
    }
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return erreur(
            fr,
            StatusCode::TOO_MANY_REQUESTS,
            t(fr, "Trop de requêtes.", "Too many requests."),
        );
    }
    let Some(f) = Fournisseur::depuis(&f).filter(|f| fournisseurs::actif(&etat.config, *f)) else {
        return introuvable(entetes).await;
    };
    let demande = c.demande.filter(|d| etat.stockage.demande(d).is_some());
    if !captcha::verifier(&etat, c.captcha.as_deref(), captcha::CONNEXION).await {
        return retour_echec(&But::Connexion { demande }, "captcha");
    }
    partir(&etat, fr, f, But::Connexion { demande })
}

fn partir(etat: &Etat, fr: bool, f: Fournisseur, but: But) -> Response {
    let verifieur = aleatoire(48);
    let nonce = aleatoire(24);
    let Some((etat_oauth, lien)) =
        etat.stockage
            .commencer_connexion(f, verifieur.clone(), nonce.clone(), but)
    else {
        return erreur(
            fr,
            StatusCode::SERVICE_UNAVAILABLE,
            t(fr, "Réessaie dans un moment.", "Try again in a moment."),
        );
    };
    let Some(url) =
        fournisseurs::url_autorisation(&etat.config, f, &etat_oauth, &verifieur, &nonce)
    else {
        return introuvable_sync(fr);
    };
    let mut res = redirection(&url);
    ajouter_cookie(
        &mut res,
        &etat
            .config
            .cookie(COOKIE_LIEN, &lien, crate::stockage::DUREE_CONNEXION),
    );
    res
}

fn introuvable_sync(fr: bool) -> Response {
    erreur(
        fr,
        StatusCode::NOT_FOUND,
        t(fr, "Cette page n'existe pas.", "This page doesn't exist."),
    )
}

#[derive(Deserialize)]
pub struct Rappel {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Le nom d'un nouveau compte, que l'introduction propose de changer. Google n'en donne pas (on ne
/// lui demande que l'identifiant) : « Player … », dans la langue de la page.
fn nom_de_depart(fr: bool, nom: &str) -> String {
    if nom.is_empty() { format!("{} {}", t(fr, "Joueur", "Player"), crate::outils::aleatoire(3)) } else { nom.to_string() }
}

/// `GET /login/{fournisseur}/callback` : retour de Google ou Discord.
pub async fn rappel(
    State(etat): State<Arc<Etat>>,
    Path(f): Path<String>,
    Query(r): Query<Rappel>,
    entetes: HeaderMap,
) -> Response {
    let fr = francais(&entetes);
    let ip = adresse(&entetes);
    let effacer = |mut res: Response| {
        ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_LIEN, "", 0));
        res
    };
    if !etat.debit.compter(Sorte::Page, &ip) {
        return effacer(erreur(
            fr,
            StatusCode::TOO_MANY_REQUESTS,
            t(fr, "Trop de requêtes.", "Too many requests."),
        ));
    }
    let Some(f) = Fournisseur::depuis(&f) else {
        return introuvable_sync(fr);
    };
    let lien = cookie(&entetes, &etat.config.nom_cookie(COOKIE_LIEN)).unwrap_or_default();
    let Some(en_cours) = r
        .state
        .as_deref()
        .and_then(|s| etat.stockage.finir_connexion(s, &lien))
    else {
        return effacer(redirection("/?msg=login_failed"));
    };
    if en_cours.fournisseur != f || r.error.is_some() {
        return effacer(retour_echec(&en_cours.but, "login_failed"));
    }
    let Some(code) = r.code else {
        return effacer(retour_echec(&en_cours.but, "login_failed"));
    };
    let identite = match fournisseurs::identite(
        &etat.config,
        &etat.http,
        f,
        &code,
        &en_cours.verifieur,
        &en_cours.nonce,
    )
    .await
    {
        Ok(i) => i,
        Err(e) => {
            // l'erreur ne contient ni code ni jeton
            eprintln!("Connexion {} : {e}", f.nom());
            return effacer(retour_echec(&en_cours.but, "login_failed"));
        }
    };
    match en_cours.but {
        But::Connexion { demande } => {
            let creation = !etat.debit.bloque(Sorte::Creation, &ip);
            let nom = nom_de_depart(fr, &identite.nom);
            let compte = match etat
                .stockage
                .connexion(f, &identite.id, &nom, creation)
            {
                Ok((c, nouveau)) => {
                    if nouveau {
                        etat.debit.compter(Sorte::Creation, &ip);
                    }
                    c
                }
                Err(Refus::Banni) => {
                    return effacer(erreur(
                        fr,
                        StatusCode::FORBIDDEN,
                        t(
                            fr,
                            "Ce compte est banni de Mistly.",
                            "This account is banned from Mistly.",
                        ),
                    ));
                }
                Err(Refus::Plein) if !creation => {
                    return effacer(erreur(
                        fr,
                        StatusCode::TOO_MANY_REQUESTS,
                        t(
                            fr,
                            "Trop de comptes créés depuis cette adresse : réessaie plus tard.",
                            "Too many accounts created from this address: try again later.",
                        ),
                    ));
                }
                Err(_) => return effacer(redirection("/?msg=login_failed")),
            };
            // l'ancienne session de ce navigateur, s'il y en avait une, est fermée
            if let Some(ancien) = cookie(&entetes, &etat.config.nom_cookie(COOKIE_SESSION)) {
                etat.stockage.fermer_session(&ancien);
            }
            let Some(session) = etat.stockage.ouvrir_session(&compte.id) else {
                return effacer(erreur(
                    fr,
                    StatusCode::SERVICE_UNAVAILABLE,
                    t(fr, "Réessaie dans un moment.", "Try again in a moment."),
                ));
            };
            let suite = match demande {
                Some(d) => format!("/oauth/continue?demande={}", crate::outils::encoder(&d)),
                None => "/".into(),
            };
            let mut res = effacer(redirection(&suite));
            ajouter_cookie(
                &mut res,
                &etat
                    .config
                    .cookie(COOKIE_SESSION, &session, crate::stockage::DUREE_SESSION),
            );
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

/// `msg` : un code de `message`.
fn retour_echec(but: &But, msg: &str) -> Response {
    match but {
        But::Connexion { demande: Some(d) } => redirection(&format!(
            "/oauth/continue?demande={}&msg={msg}",
            crate::outils::encoder(d)
        )),
        _ => redirection(&format!("/?msg={msg}")),
    }
}

// ───────────── Actions du compte ─────────────

#[derive(Deserialize)]
pub struct Csrf {
    csrf: String,
}

#[derive(Deserialize)]
pub struct Deconnexion {
    csrf: String,
    /// une demande du launcher en cours : la reprendre avec un autre compte
    suite: Option<String>,
}

pub async fn deconnexion(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Deconnexion>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    etat.stockage.fermer_session(&s.cookie);
    // seulement une demande qui existe : jamais une adresse venue du formulaire
    let suite = f
        .suite
        .filter(|d| etat.stockage.demande(d).is_some())
        .map(|d| format!("/oauth/continue?demande={}", crate::outils::encoder(&d)));
    let mut res = redirection(suite.as_deref().unwrap_or("/"));
    ajouter_cookie(&mut res, &etat.config.cookie(COOKIE_SESSION, "", 0));
    res
}

#[derive(Deserialize)]
pub struct Nom {
    csrf: String,
    nom: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

#[derive(Deserialize)]
pub struct Utilisateur {
    csrf: String,
    utilisateur: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

#[derive(Deserialize)]
pub struct Lien {
    csrf: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

/// `POST /account/username`
pub async fn changer_utilisateur(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Utilisateur>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    if let Some(page) = captcha::exiger(&etat, fr, &s, f.captcha.as_deref(), "/account/username", &[("utilisateur", &f.utilisateur)]).await {
        return page;
    }
    redirection(
        match etat
            .stockage
            .changer_utilisateur(&s.compte.id, &f.utilisateur)
        {
            Ok(()) => "/?msg=username_changed",
            Err(Refus::UtilisateurPris) => "/?msg=username_taken",
            Err(Refus::TropTot) => "/?msg=username_soon",
            Err(_) => "/?msg=username_invalid",
        },
    )
}

#[derive(Deserialize)]
pub struct Uuid {
    csrf: String,
    uuid: String,
}

/// `POST /account/premium/remove`
pub async fn retirer_premium(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Uuid>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    let _ = etat.stockage.retirer_premium(&s.compte.id, &f.uuid);
    redirection("/?msg=premium_removed")
}

/// `GET /account/skin/{pseudo}` : le skin d'un compte Minecraft du Mist ID connecté (relayé
/// depuis mistly.cc : la page ne charge rien d'ailleurs).
pub async fn skin(
    State(etat): State<Arc<Etat>>,
    Path(pseudo): Path<String>,
    entetes: HeaderMap,
) -> Response {
    let Some(s) = connecte(&etat, &entetes) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !profil::skin_permis(&etat, &s.compte, &pseudo) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match profil::skin(&etat, &pseudo).await {
        Some(sk) => ([(header::CONTENT_TYPE, "image/png")], sk.png.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub struct Apercu {
    /// la couleur des ailes, ou l'épaule du Minime
    o: Option<String>,
    /// le pseudo dont le Minime prend le skin
    s: Option<String>,
}

/// `GET /account/preview/{pseudo}/{id}` : la vignette d'un cosmétique, porté par un compte Minecraft
/// du Mist ID connecté.
pub async fn apercu(State(etat): State<Arc<Etat>>, Path((pseudo, id)): Path<(String, String)>, Query(q): Query<Apercu>, entetes: HeaderMap) -> Response {
    let Some(s) = connecte(&etat, &entetes) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !profil::comptes_minecraft(&s.compte).iter().any(|(p, _)| *p == pseudo) || !crate::tenue::connu(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // liste fermée : une option inconnue ne remplit pas le cache
    let option = q.o.filter(|o| crate::tenue::option_connue(&id, o)).unwrap_or_default();
    let choisi = q.s.filter(|p| id == "minime" && profil::skin_permis(&etat, &s.compte, p));
    let familier = match &choisi {
        Some(p) => profil::skin_exact(&etat, p).await.flatten().map(|sk| (p.as_str(), sk)),
        None => None,
    };
    let skin = profil::skin(&etat, &pseudo).await;
    match etat.profil.apercus.vignette(&pseudo, skin, &id, &option, familier).await {
        Some(png) => ([(header::CONTENT_TYPE, "image/png")], png.to_vec()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub struct Equipement {
    csrf: String,
    mc: String,
    id: String,
    porter: String,
}

/// `POST /account/cosmetic` : équipe ou retire un cosmétique (mistly.cc garde la tenue).
pub async fn cosmetique(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Equipement>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return redirection("/");
    }
    let id_ok = !f.id.is_empty() && f.id.len() <= 40 && f.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let Some((pseudo, _)) = profil::comptes_minecraft(&s.compte).into_iter().find(|(p, _)| *p == f.mc).filter(|_| id_ok) else {
        return redirection("/");
    };
    let ok = profil::equiper(&etat, &s.compte, &pseudo, &f.id, f.porter == "1").await;
    // `id` : lettres, chiffres et `_` (vérifié plus haut) ; la page revient sur sa vignette
    let vue = if f.porter == "1" && crate::tenue::dans_le_dos(&f.id) { "&view=back" } else { "" };
    redirection(&format!("/?mc={pseudo}&msg={}{vue}#c-{}", if ok { "outfit" } else { "outfit_failed" }, f.id))
}

#[derive(Deserialize)]
pub struct Minime {
    csrf: String,
    mc: String,
    cote: String,
    #[serde(default)]
    skin: String,
}

/// `POST /account/companion` : l'épaule et le skin du Minime (mistly.cc garde la tenue, le launcher et
/// le jeu la reprennent).
pub async fn minime(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Minime>) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    if !etat.debit.compter(Sorte::Page, &adresse(&entetes)) {
        return redirection("/");
    }
    let Some((pseudo, _)) = profil::comptes_minecraft(&s.compte).into_iter().find(|(p, _)| *p == f.mc) else {
        return redirection("/");
    };
    let vers = |code: &str| redirection(&format!("/?mc={pseudo}&msg={code}#c-minime"));
    let cote = if f.cote == "left" { "left" } else { "right" };
    // son propre pseudo : le Minime suit alors son skin
    let skin = Some(f.skin.trim()).filter(|p| !p.eq_ignore_ascii_case(&pseudo)).unwrap_or("");
    if !skin.is_empty() {
        if !crate::outils::pseudo_valide(skin) {
            return vers("companion_unknown");
        }
        match profil::skin_exact(&etat, skin).await {
            Some(Some(_)) => {}
            Some(None) => return vers("companion_unknown"),
            None => return vers("outfit_failed"),
        }
    }
    let ok = profil::regler_minime(&etat, &s.compte, &pseudo, cote, skin).await;
    vers(if ok { "companion" } else { "outfit_failed" })
}

#[derive(Deserialize)]
pub struct Avis {
    csrf: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    avis: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

/// `POST /account/review` : l'avis du joueur, lu par l'équipe (gardé par mistly.cc).
pub async fn avis(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Avis>) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    let Some(note) = f.note.parse::<u8>().ok().filter(|n| (1..=5).contains(n)) else {
        return redirection("/?msg=review_rating");
    };
    if let Some(page) = captcha::exiger(&etat, fr, &s, f.captcha.as_deref(), "/account/review", &[("note", &f.note), ("avis", &f.avis)]).await {
        return page;
    }
    let ok = crate::intro::transmettre_avis(&etat, &s.compte, note, &nettoyer(&f.avis, crate::intro::MAX_AVIS), fr).await;
    redirection(if ok { "/?msg=review_sent" } else { "/?msg=review_failed" })
}

pub async fn renommer(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Nom>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    let nom = nettoyer(&f.nom, 32);
    if nom.chars().count() < 2 {
        return redirection("/");
    }
    if let Some(page) = captcha::exiger(&etat, fr, &s, f.captcha.as_deref(), "/account/name", &[("nom", &nom)]).await {
        return page;
    }
    let _ = etat.stockage.renommer(&s.compte.id, &nom);
    redirection("/?msg=renamed")
}

#[derive(Deserialize)]
pub struct Pseudo {
    csrf: String,
    pseudo: String,
    #[serde(rename = "cf-turnstile-response")]
    captcha: Option<String>,
}

/// Ajoute un pseudo hors ligne, après avoir vérifié chez Mojang qu'il n'est pas premium.
pub async fn ajouter_pseudo_au_compte(
    etat: &Etat,
    compte: &str,
    pseudo: &str,
    ip: &str,
) -> Result<(), &'static str> {
    if !pseudo_valide(pseudo) {
        return Err("invalid");
    }
    // déjà à ce compte : rien à vérifier
    if etat
        .stockage
        .par_pseudo(pseudo)
        .is_some_and(|c| c.id == compte)
    {
        return Ok(());
    }
    if etat.stockage.par_pseudo(pseudo).is_some() {
        return Err("taken");
    }
    if etat
        .stockage
        .compte(compte)
        .is_some_and(|c| c.pseudos.len() >= MAX_PSEUDOS)
    {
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

pub async fn ajouter_pseudo(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Pseudo>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    if let Some(page) = captcha::exiger(&etat, fr, &s, f.captcha.as_deref(), "/account/minecraft/add", &[("pseudo", f.pseudo.trim())]).await {
        return page;
    }
    let msg =
        match ajouter_pseudo_au_compte(&etat, &s.compte.id, f.pseudo.trim(), &adresse(&entetes))
            .await
        {
            Ok(()) => "added",
            Err(e) => e,
        };
    redirection(&format!("/?msg={msg}"))
}

pub async fn retirer_pseudo(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Pseudo>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
    let _ = etat.stockage.retirer_pseudo(&s.compte.id, f.pseudo.trim());
    redirection("/?msg=removed")
}

pub async fn lier(
    State(etat): State<Arc<Etat>>,
    Path(f): Path<String>,
    entetes: HeaderMap,
    Form(c): Form<Lien>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else {
        return refuse(fr);
    };
    let Some(f) = Fournisseur::depuis(&f).filter(|f| fournisseurs::actif(&etat.config, *f)) else {
        return introuvable_sync(fr);
    };
    if let Some(page) = captcha::exiger(&etat, fr, &s, c.captcha.as_deref(), &format!("/account/link/{}", f.code()), &[]).await {
        return page;
    }
    partir(
        &etat,
        fr,
        f,
        But::Lier {
            compte: s.compte.id,
        },
    )
}

pub async fn delier(
    State(etat): State<Arc<Etat>>,
    Path(f): Path<String>,
    entetes: HeaderMap,
    Form(c): Form<Csrf>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else {
        return refuse(fr);
    };
    let Some(f) = Fournisseur::depuis(&f) else {
        return introuvable_sync(fr);
    };
    match etat.stockage.delier(&s.compte.id, f) {
        Ok(()) => redirection("/?msg=unlinked"),
        Err(_) => redirection("/?msg=last_link"),
    }
}

/// Services connectés : déconnecte ce Mist ID du bug tracker de mistly.cc (le site oublie ses
/// sessions, `/api/mistid/signout`).
pub async fn deconnecter_site(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(c): Form<Csrf>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else {
        return refuse(fr);
    };
    let jeton = crate::oauth::jeton_acces(&etat, &s.compte, "mistly-id");
    let r = etat
        .http
        .post(format!("{}/api/mistid/signout", etat.config.site))
        .bearer_auth(jeton)
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await;
    if r.is_ok_and(|r| r.status().is_success()) {
        etat.stockage.oublier_site(&s.compte.id);
        redirection("/?msg=site_out")
    } else {
        redirection("/?msg=site_fail")
    }
}

/// Services connectés : ferme les sessions de ce Mist ID sur le tableau de bord de l'équipe.
pub async fn deconnecter_panel(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(c): Form<Csrf>) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else {
        return refuse(francais(&entetes));
    };
    etat.panel.fermer_compte(&s.compte.id);
    redirection("/?msg=dashboard_out")
}

pub async fn partout(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(c): Form<Csrf>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &c.csrf) else {
        return refuse(fr);
    };
    etat.stockage.tout_revoquer(&s.compte.id, Some(&s.cookie));
    etat.panel.fermer_compte(&s.compte.id);
    redirection("/?msg=everywhere")
}

#[derive(Deserialize)]
pub struct Suppression {
    csrf: String,
    confirmation: String,
}

pub async fn supprimer(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Suppression>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(fr);
    };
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
    let Some(s) = connecte(&etat, &entetes) else {
        return redirection("/");
    };
    let _ = fr;
    let c = &s.compte;
    let donnees = serde_json::json!({
        "mist_id": c.id,
        "name": c.nom,
        "created": c.cree,
        "google_id": c.google,
        "discord_id": c.discord,
        "username": c.utilisateur,
        "offline_minecraft_usernames": c.pseudos,
        "premium_minecraft_accounts": c.premium.iter().map(|p| serde_json::json!({ "name": p.nom, "uuid": p.uuid, "linked": p.lie })).collect::<Vec<_>>(),
        "signed_in_launchers": etat.stockage.connexions_actives(&c.id),
        "launcher_telemetry": c.telemetrie,
        "launcher_sync": c.synchro,
        "mistly_cc_last_sign_in": c.site_vu,
        "admin": c.admin,
        "dashboard_last_sign_in": c.panel_vu,
        "launcher": c.launcher.as_ref().map(|l| serde_json::json!({ "version": l.version, "os": l.systeme, "seen": l.vu })),
        "review_given": c.avis_donne,
        "launcher_sync_data": etat.stockage.lire_synchro(&c.id).map(|s| serde_json::json!({ "updated": s.maj, "device": s.appareil, "data": s.donnees })),
    });
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"mist-id.json\"",
            ),
        ],
        serde_json::to_string_pretty(&donnees).unwrap_or_default(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nom_dans_la_langue_de_la_page() {
        assert!(nom_de_depart(false, "").starts_with("Player "));
        assert!(nom_de_depart(true, "").starts_with("Joueur "));
        assert_eq!(nom_de_depart(false, "Léa"), "Léa");
    }
}
