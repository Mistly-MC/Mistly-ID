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
//! Introduction du premier passage sur id.mistly.cc : nom, nom d'utilisateur, compte Minecraft,
//! synchronisation du launcher, statistiques anonymes et avis. Les étapes s'enchaînent en CSS
//! (boutons radio cachés, aucun script) et partent ensemble dans un seul formulaire.

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

use crate::Etat;
use crate::outils::{adresse, nettoyer, redirection};
use crate::pages::{
    Connecte, SCENE, SITE, ajouter_pseudo_au_compte, formulaire_ok, francais, icone, message,
    refuse, t,
};
use crate::stockage::{Compte, MAX_PSEUDOS, Refus};

const ETAPES: u8 = 7;
/// Longueur maximale d'un avis (la même que mistly.cc).
pub const MAX_AVIS: usize = 2_000;

/// Ce que le joueur a déjà tapé, remis dans le formulaire après une erreur.
#[derive(Default)]
pub struct Saisie {
    nom: Option<String>,
    utilisateur: Option<String>,
    pseudo: String,
}

pub fn page(
    fr: bool,
    s: &Connecte,
    etape: u8,
    erreur: Option<&str>,
    saisie: &Saisie,
    msg: Option<(bool, &str)>,
) -> Response {
    let c = &s.compte;
    let etape = etape.clamp(1, ETAPES);
    let prenom = c
        .nom
        .split_whitespace()
        .next()
        .unwrap_or(&c.nom)
        .to_string();
    let suivant = |n: u8, texte: &str| html! { label.bouton.suivant for={ "e" (n) } { span { (texte) } (icone::fleche()) } };
    let retour = |n: u8| html! { label.retour for={ "e" (n) } { (t(fr, "Retour", "Back")) } };
    let flash = |n: u8| {
        html! {
            @if n == etape && let Some(e) = erreur { div.flash.err role="alert" { (icone::alerte()) span { (e) } } }
        }
    };
    let choix = |nom: &str, valeur: &str, coche: bool, ic: Markup, titre: &str, texte: &str| {
        html! {
            label.option {
                input type="radio" name=(nom) value=(valeur) checked[coche];
                span.option-ic { (ic) }
                span.option-txt { strong { (titre) } span { (texte) } }
                span.option-rond {}
            }
        }
    };
    let corps = html! {
        div.intro-page {
            div.lg-sky aria-hidden="true" { (PreEscaped(SCENE.as_str())) }
            div.intro-halo aria-hidden="true" {}
            // en dehors du formulaire de l'introduction (pas de formulaire dans un formulaire)
            form.intro-passer method="post" action="/welcome/skip" {
                input type="hidden" name="csrf" value=(s.csrf);
                button type="submit" { (t(fr, "Passer l'introduction", "Skip intro")) }
            }
            form.intro method="post" action="/welcome" {
                // Entrée dans un champ ne termine pas l'introduction : le bouton par défaut est désactivé
                button type="submit" disabled hidden {}
                input type="hidden" name="csrf" value=(s.csrf);
                @for n in 1..=ETAPES {
                    input.pas type="radio" name="etape" value=(n) id={ "e" (n) } checked[n == etape] aria-label={ (t(fr, "Étape ", "Step ")) (n) };
                }
                div.progression aria-hidden="true" { @for _ in 1..=ETAPES { i {} } }
                div.etapes {
                    // 1 · Bienvenue
                    section.etape.etape-1 {
                        div.intro-logo { img src="/assets/icone.png" alt="" width="84" height="84"; }
                        @if let Some((ok, texte)) = msg {
                            div class={ "flash " (if ok { "ok" } else { "err" }) } role="status" { (if ok { icone::coche() } else { icone::alerte() }) span { (texte) } }
                        }
                        h1.intro-titre { (t(fr, "Bienvenue, ", "Welcome, ")) span.brille { (prenom) } }
                        p.intro-texte { (t(fr, "Ton Mist ID est prêt. Six petites étapes et tout est réglé : ton nom, ton compte Minecraft, la synchronisation du launcher…",
                                            "Your Mist ID is ready. Six quick steps and you're all set: your name, your Minecraft account, launcher sync…")) }
                        div.intro-actions.centre { (suivant(2, t(fr, "Commencer", "Get started"))) }
                    }
                    // 2 · Nom
                    section.etape.etape-2 {
                        span.intro-ic { (icone::utilisateur()) }
                        h2.intro-titre { (t(fr, "Comment on t'appelle ?", "What should we call you?")) }
                        p.intro-texte { (t(fr, "Ton nom s'affiche sur ton profil et pour tes amis. Ton @nom d'utilisateur est unique.", "Your name shows on your profile and to your friends. Your @username is unique.")) }
                        (flash(2))
                        label.champ {
                            span { (t(fr, "Nom affiché", "Display name")) }
                            input type="text" name="nom" value=(saisie.nom.as_deref().unwrap_or(&c.nom)) maxlength="32" autocomplete="nickname";
                        }
                        label.champ {
                            span { (t(fr, "Nom d'utilisateur", "Username")) }
                            span.avec-prefixe {
                                span.prefixe { "@" }
                                input type="text" name="utilisateur" value=(saisie.utilisateur.as_deref().unwrap_or(&c.utilisateur)) maxlength="20" spellcheck="false" autocapitalize="off" autocomplete="username";
                            }
                            small { (t(fr, "3 à 20 caractères : a-z, 0-9, _ et point.", "3 to 20 characters: a-z, 0-9, _ and dot.")) }
                        }
                        div.intro-actions { (retour(1)) (suivant(3, t(fr, "Suivant", "Next"))) }
                    }
                    // 3 · Minecraft
                    section.etape.etape-3 {
                        span.intro-ic { (icone::cape()) }
                        h2.intro-titre { (t(fr, "Ton compte Minecraft", "Your Minecraft account")) }
                        p.intro-texte { (t(fr, "Pour ton skin, tes cosmétiques et le réseau Mistly (amis, messages).", "For your skin, your cosmetics and the Mistly network (friends, messages).")) }
                        (flash(3))
                        div.carte-info {
                            strong { "Premium (Microsoft)" }
                            span { (t(fr, "Connecte ton Mist ID dans le Mistly Launcher avec ton compte Microsoft : il est lié tout seul, vérifié par Mojang.",
                                       "Sign in to your Mist ID in the Mistly Launcher with your Microsoft account: it gets linked by itself, checked by Mojang.")) }
                            @for p in &c.premium { span.badge.ok { (icone::coche()) (p.nom) } }
                        }
                        @if c.pseudos.len() < MAX_PSEUDOS {
                            label.champ {
                                span { (t(fr, "Pseudo hors ligne (facultatif)", "Offline username (optional)")) }
                                input type="text" name="pseudo" value=(saisie.pseudo) maxlength="16" pattern="[A-Za-z0-9_]{3,16}" spellcheck="false" autocapitalize="off" placeholder="Steve_42";
                            }
                        }
                        @for p in &c.pseudos { span.badge { (p) } }
                        div.intro-actions { (retour(2)) (suivant(4, t(fr, "Suivant", "Next"))) }
                    }
                    // 4 · Synchronisation
                    section.etape.etape-4 {
                        div.synchro-anim aria-hidden="true" {
                            span.appareil { (icone::ecran()) }
                            span.flux { i {} i {} i {} }
                            span.nuage-icone { img src="/assets/icone.png" alt="" width="40" height="40"; }
                            span.flux.inverse { i {} i {} i {} }
                            span.appareil { (icone::ecran()) }
                        }
                        h2.intro-titre { (t(fr, "Synchroniser le launcher", "Sync the launcher")) }
                        p.intro-texte { (t(fr, "Tes réglages et tes profils sont gardés dans ton Mist ID : sur un nouveau PC, connecte-toi et tout revient. Tu peux aussi les régler d'ici.",
                                            "Your settings and profiles are kept in your Mist ID: on a new PC, sign in and everything comes back. You can also change them from here.")) }
                        div.options {
                            (choix("synchro", "1", true, icone::synchro(), t(fr, "Activer la synchronisation", "Turn on sync"), t(fr, "Recommandé. Jamais tes mots de passe ni tes jetons.", "Recommended. Never your passwords or tokens.")))
                            (choix("synchro", "0", false, icone::pause(), t(fr, "Pas maintenant", "Not now"), t(fr, "Tu pourras l'activer plus tard sur ton profil.", "You can turn it on later from your profile.")))
                        }
                        div.intro-actions { (retour(3)) (suivant(5, t(fr, "Suivant", "Next"))) }
                    }
                    // 5 · Statistiques anonymes
                    section.etape.etape-5 {
                        span.intro-ic { (icone::graphique()) }
                        h2.intro-titre { (t(fr, "Aider à améliorer Mistly ?", "Help improve Mistly?")) }
                        p.intro-texte { (t(fr, "Le launcher peut envoyer des données anonymes : version de Mistly et de Windows, RAM, parties lancées et, quand le jeu plante, ses dernières lignes de logs (sans ton pseudo ni tes dossiers). Jamais ton compte ni ton e-mail.",
                                            "The launcher can send anonymous data: Mistly and Windows versions, RAM, games launched and, when the game crashes, its last log lines (without your username or folders). Never your account or your email.")) }
                        div.options {
                            (choix("telemetrie", "1", c.telemetrie == Some(true), icone::coeur(), t(fr, "Partager des données anonymes", "Share anonymous data"), t(fr, "Plantages et utilisation, jamais ton compte.", "Crashes and usage, never your account.")))
                            (choix("telemetrie", "0", c.telemetrie == Some(false), icone::cadenas(), t(fr, "Ne rien partager", "Share nothing"), t(fr, "Tu peux changer d'avis sur ton profil ou dans le launcher.", "You can change your mind on your profile or in the launcher.")))
                        }
                        div.intro-actions { (retour(4)) (suivant(6, t(fr, "Suivant", "Next"))) }
                    }
                    // 6 · Avis
                    section.etape.etape-6 {
                        span.intro-ic { (icone::etoile()) }
                        h2.intro-titre { (t(fr, "Qu'est-ce qu'on peut améliorer ?", "What can we do better?")) }
                        p.intro-texte { (t(fr, "Ton avis sur Mistly, lu par l'équipe. Facultatif.", "Your opinion on Mistly, read by the team. Optional.")) }
                        fieldset.etoiles {
                            legend { (t(fr, "Ta note", "Your rating")) }
                            div.rangee {
                                @for n in (1..=5u8).rev() {
                                    input type="radio" name="note" value=(n) id={ "n" (n) };
                                    label for={ "n" (n) } title=(n) { (icone::etoile()) span.lecteur { (n) "/5" } }
                                }
                            }
                        }
                        textarea name="avis" rows="3" maxlength="2000" placeholder=(t(fr, "Une idée, un bug, ce que tu aimes…", "An idea, a bug, what you like…")) aria-label=(t(fr, "Ton avis", "Your feedback")) {}
                        div.intro-actions {
                            (retour(5))
                            span.actions-droite {
                                label.retour for="e7" { (t(fr, "Passer", "Skip")) }
                                (suivant(7, t(fr, "Suivant", "Next")))
                            }
                        }
                    }
                    // 7 · Prêt
                    section.etape.etape-7 {
                        div.coche-anim aria-hidden="true" {
                            svg viewBox="0 0 52 52" { circle cx="26" cy="26" r="24" {} path d="M15 27l7 7 15-16" {} }
                        }
                        h2.intro-titre { (t(fr, "Tout est prêt !", "You're all set!")) }
                        p.intro-texte { (t(fr, "Ouvre le Mistly Launcher et connecte ton Mist ID dans Paramètres › Compte.", "Open the Mistly Launcher and sign in to your Mist ID in Settings › Account.")) }
                        // protocole `mistly:` enregistré par le launcher : il s'ouvre (ou montre sa fenêtre)
                        a.bouton.ouvrir href="mistly://open" { img src="/assets/icone.png" alt="" width="20" height="20"; span { (t(fr, "Ouvrir Mistly Launcher", "Open Mistly Launcher")) } }
                        p.intro-petit { (t(fr, "Pas encore installé ?", "Not installed yet?")) }
                        div.telechargements {
                            a.bouton.secondaire href={ (SITE) "/download/setup" } { (icone::telecharger()) span { "Windows" } }
                            a.bouton.secondaire href={ (SITE) "/download/macos" } { (icone::telecharger()) span { "macOS" } }
                            a.bouton.secondaire href={ (SITE) "/download/linux" } { (icone::telecharger()) span { "Linux" } }
                        }
                        div.intro-actions { (retour(6)) button.bouton.suivant type="submit" { span { (t(fr, "Terminer", "Finish")) } (icone::coche()) } }
                    }
                }
            }
        }
    };
    let page = html! {
        (DOCTYPE)
        html lang=(t(fr, "fr", "en")) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="robots" content="noindex, nofollow";
                meta name="color-scheme" content="dark";
                title { (t(fr, "Bienvenue", "Welcome")) " · Mistly ID" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href="/style.css";
            }
            body { (corps) }
        }
    };
    let mut res = page.into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    res
}

#[derive(Deserialize)]
pub struct Reponses {
    csrf: String,
    #[serde(default)]
    nom: String,
    #[serde(default)]
    utilisateur: String,
    #[serde(default)]
    pseudo: String,
    #[serde(default)]
    synchro: String,
    #[serde(default)]
    telemetrie: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    avis: String,
}

/// `POST /welcome` : applique les réponses. Une erreur ramène à son étape, le reste déjà gardé.
pub async fn envoyer(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(r): Form<Reponses>,
) -> Response {
    let fr = francais(&entetes);
    let Some(s) = formulaire_ok(&etat, &entetes, &r.csrf) else {
        return refuse(fr);
    };
    // une seule fois, juste après la connexion et son captcha : ensuite ces réglages se changent
    // sur la page du compte, qui a le sien
    if s.compte.intro {
        return redirection("/");
    }
    let id = s.compte.id.clone();
    let saisie = Saisie {
        nom: Some(r.nom.clone()),
        utilisateur: Some(r.utilisateur.clone()),
        pseudo: r.pseudo.trim().to_string(),
    };
    let erreur = |etape: u8, texte: &str| {
        let s = crate::pages::connecte(&etat, &entetes).unwrap_or(Connecte {
            cookie: s.cookie.clone(),
            compte: s.compte.clone(),
            csrf: s.csrf.clone(),
        });
        page(fr, &s, etape, Some(texte), &saisie, None)
    };
    let nom = nettoyer(&r.nom, 32);
    if nom.chars().count() < 2 {
        return erreur(
            2,
            t(
                fr,
                "Ton nom doit avoir au moins 2 caractères.",
                "Your name needs at least 2 characters.",
            ),
        );
    }
    if nom != s.compte.nom {
        let _ = etat.stockage.renommer(&id, &nom);
    }
    let utilisateur = r
        .utilisateur
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    if utilisateur != s.compte.utilisateur {
        let code = match etat.stockage.changer_utilisateur(&id, &utilisateur) {
            Ok(()) => None,
            Err(Refus::UtilisateurPris) => Some("username_taken"),
            Err(Refus::TropTot) => Some("username_soon"),
            Err(_) => Some("username_invalid"),
        };
        if let Some(code) = code {
            return erreur(2, message(fr, code).map_or("", |m| m.1));
        }
    }
    if !saisie.pseudo.is_empty()
        && !s
            .compte
            .pseudos
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&saisie.pseudo))
        && let Err(code) =
            ajouter_pseudo_au_compte(&etat, &id, &saisie.pseudo, &adresse(&entetes)).await
    {
        return erreur(3, message(fr, code).map_or("", |m| m.1));
    }
    match r.synchro.as_str() {
        "1" if !s.compte.synchro => etat.stockage.regler_synchro(&id, true),
        "0" if s.compte.synchro => etat.stockage.regler_synchro(&id, false),
        _ => {}
    }
    match r.telemetrie.as_str() {
        "1" => {
            etat.stockage.regler_telemetrie(&id, true);
        }
        "0" => {
            etat.stockage.regler_telemetrie(&id, false);
        }
        _ => {}
    }
    if let Some(note) = r.note.parse::<u8>().ok().filter(|n| (1..=5).contains(n))
        && let Some(c) = etat.stockage.compte(&id)
    {
        let texte: String = nettoyer(&r.avis, MAX_AVIS);
        let etat = etat.clone();
        tokio::spawn(async move { transmettre_avis(&etat, &c, note, &texte, fr).await });
    }
    etat.stockage.finir_intro(&id);
    redirection("/?msg=welcome")
}

/// `POST /welcome/skip`
pub async fn passer(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Csrf>,
) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    etat.stockage.finir_intro(&s.compte.id);
    redirection("/")
}

#[derive(Deserialize)]
pub struct Csrf {
    csrf: String,
}

/// L'avis part sur mistly.cc (le tableau de bord de l'équipe), avec un jeton d'accès Mist ID.
pub async fn transmettre_avis(etat: &Etat, c: &Compte, note: u8, texte: &str, fr: bool) -> bool {
    let jeton = crate::oauth::jeton_acces(etat, c, "mistly-id");
    let corps =
        json!({ "rating": note, "text": texte, "lang": t(fr, "fr", "en"), "version": "Mist ID" });
    let envoi = etat
        .http
        .post(format!("{}/api/mistid/feedback", etat.config.site))
        .bearer_auth(jeton)
        .json(&corps)
        .timeout(Duration::from_secs(8))
        .send()
        .await;
    let ok = envoi.is_ok_and(|r| r.status().is_success());
    if ok {
        etat.stockage.noter_avis(&c.id);
    } else {
        eprintln!("Avis non transmis à mistly.cc");
    }
    ok
}

/// Ce joueur a-t-il déjà donné son avis, ici ou dans le launcher ? None : mistly.cc ne répond pas.
pub async fn avis_donne(etat: &Etat, c: &Compte) -> Option<bool> {
    if c.avis_donne {
        return Some(true);
    }
    let jeton = crate::oauth::jeton_acces(etat, c, "mistly-id");
    let r = etat.http.get(format!("{}/api/mistid/feedback", etat.config.site)).bearer_auth(jeton).timeout(Duration::from_secs(4)).send().await.ok()?;
    let fait = r.json::<serde_json::Value>().await.ok()?["done"].as_bool()?;
    if fait {
        etat.stockage.noter_avis(&c.id);
    }
    Some(fait)
}
