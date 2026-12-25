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
//! La page du compte (`/`, connecté) : à gauche le joueur en 3D devant le paysage, à droite quatre
//! onglets (garde-robe, comptes Minecraft, connexions, réglages). Aucun script : les onglets sont
//! des boutons radio, les fenêtres (modifier, confirmer) des `popover` du navigateur, chaque bouton un
//! formulaire avec son jeton anti-CSRF, et les vignettes des cosmétiques des images dessinées par
//! `apercu.rs`.

use std::fmt::Write;

use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, PreEscaped, html};

use crate::Etat;
use crate::fournisseurs;
use crate::outils::{encoder, maintenant};
use crate::pages::{Connecte, SCENE, SITE, VERSION_STYLE, icone, il_y_a, t};
use crate::profil::{self, Cosmetique};
use crate::stockage::{DELAI_UTILISATEUR, Fournisseur, MAX_PSEUDOS};
use crate::synchro::LANGUES;

const THEMES: [(&str, &str); 3] = [("Brume (clair)", "Mist (light)"), ("Nuit (sombre)", "Night (dark)"), ("Comme ton ordinateur", "Like your computer")];

/// Ce que demande l'adresse de la page.
#[derive(Default)]
pub struct Demande<'a> {
    /// code du message (`?msg=`), pour ouvrir le bon onglet
    pub code: &'a str,
    pub message: Option<(bool, &'static str)>,
    /// compte Minecraft affiché (`?mc=`)
    pub mc: Option<&'a str>,
    /// cosmétique essayé sans l'équiper (`?try=`)
    pub essai: Option<&'a str>,
    /// montrer le joueur de dos (une cape ou des ailes viennent de changer)
    pub dos: bool,
    /// « Synchroniser » : la page se recharge en attendant le launcher
    pub rafraichir: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Onglet {
    GardeRobe,
    Minecraft,
    Connexions,
    Reglages,
}

impl Onglet {
    const TOUS: [Onglet; 4] = [Onglet::GardeRobe, Onglet::Minecraft, Onglet::Connexions, Onglet::Reglages];

    fn code(self) -> &'static str {
        match self {
            Onglet::GardeRobe => "garde",
            Onglet::Minecraft => "mc",
            Onglet::Connexions => "liens",
            Onglet::Reglages => "reglages",
        }
    }

    fn titre(self, fr: bool) -> &'static str {
        match self {
            Onglet::GardeRobe => t(fr, "Garde-robe", "Wardrobe"),
            Onglet::Minecraft => t(fr, "Comptes Minecraft", "Minecraft accounts"),
            Onglet::Connexions => t(fr, "Connexions", "Connections"),
            Onglet::Reglages => t(fr, "Réglages", "Settings"),
        }
    }

    fn icone(self) -> Markup {
        match self {
            Onglet::GardeRobe => icone::cape(),
            Onglet::Minecraft => icone::utilisateur(),
            Onglet::Connexions => icone::lien(),
            Onglet::Reglages => icone::reglages(),
        }
    }

    /// Après une action, la page revient sur l'onglet où elle a été faite.
    fn depuis(code: &str) -> Onglet {
        match code {
            "added" | "removed" | "premium_removed" | "too_many" | "taken" | "premium" | "invalid" | "mojang" | "slow" => Onglet::Minecraft,
            "linked" | "unlinked" | "already_linked" | "last_link" | "launcher" | "everywhere" | "site_out" | "site_fail" | "dashboard_out" => Onglet::Connexions,
            "renamed" | "username_changed" | "username_invalid" | "username_taken" | "username_soon" | "sync_on" | "sync_off" | "sync_none" | "saved" | "syncing" | "synced" | "sync_silent" => Onglet::Reglages,
            _ => Onglet::GardeRobe,
        }
    }
}

fn url_skin(pseudo: &str) -> String {
    format!("/account/skin/{pseudo}")
}

/// Le nom sans la place du catalogue : « Halo (hat) » → « Halo » (la page les range par place).
fn nom_court(nom: &str) -> &str {
    nom.strip_suffix(" (hat)").or(nom.strip_suffix(" (pet)")).unwrap_or(nom)
}

/// Comment débloquer un cosmétique, quand on le sait.
fn comment(fr: bool, id: &str) -> &'static str {
    match id {
        "shattered_cape" => t(fr, "Joue une fois sur shatteredsmp.net", "Play once on shatteredsmp.net"),
        "team_cape" => t(fr, "Réservée à l'équipe Mistly", "Mistly team only"),
        "early_cape" => t(fr, "Pour les premiers joueurs", "For the first players"),
        _ => t(fr, "Pas encore débloqué", "Not unlocked yet"),
    }
}

/// Un formulaire d'un seul bouton.
fn action(csrf: &str, vers: &str, champs: &[(&str, &str)], bouton: Markup) -> Markup {
    html! {
        form method="post" action=(vers) {
            input type="hidden" name="csrf" value=(csrf);
            @for (nom, valeur) in champs { input type="hidden" name=(nom) value=(valeur); }
            (bouton)
        }
    }
}

fn petit_bouton(texte: &str) -> Markup {
    html! { button.btn type="submit" { (texte) } }
}

/// Une fenêtre au milieu de la page, sans script : ouverte par un bouton `popovertarget`, fermée par
/// « Annuler », la touche Échap ou un clic à côté.
fn fenetre(id: &str, titre: &str, contenu: Markup) -> Markup {
    html! {
        div.fenetre id=(id) popover="auto" role="dialog" aria-labelledby={ (id) "-t" } {
            h2 id={ (id) "-t" } { (titre) }
            (contenu)
        }
    }
}

fn annuler(fr: bool, id: &str) -> Markup {
    html! { button.btn type="button" popovertarget=(id) popovertargetaction="hide" { (t(fr, "Annuler", "Cancel")) } }
}

/// Une action qui se confirme dans une fenêtre.
struct Confirmer<'a> {
    id: &'a str,
    vers: &'a str,
    champs: &'a [(&'a str, &'a str)],
    /// le bouton de la page, et celui qui confirme
    bouton: &'a str,
    titre: &'a str,
    /// ce qui va se passer, en une phrase
    texte: &'a str,
}

impl Confirmer<'_> {
    fn fenetre(&self, fr: bool, csrf: &str) -> Markup {
        fenetre(self.id, self.titre, html! {
            p { (self.texte) }
            div.fenetre-fin {
                (annuler(fr, self.id))
                (action(csrf, self.vers, self.champs, html! { button.btn.rouge type="submit" { (self.bouton) } }))
            }
        })
    }

    fn rendre(&self, fr: bool, csrf: &str) -> Markup {
        html! {
            button.btn type="button" popovertarget=(self.id) { (self.bouton) }
            (self.fenetre(fr, csrf))
        }
    }
}

/// Une ligne : une icône, un nom et ce qu'il veut dire, puis l'action.
fn rangee(icone: Option<Markup>, titre: &str, detail: Markup, fin: Markup) -> Markup {
    html! {
        div.rangee {
            @if let Some(i) = icone { span.rangee-ic { (i) } }
            div.rangee-txt { strong { (titre) } span { (detail) } }
            div.rangee-fin { (fin) }
        }
    }
}

fn logo_mistly() -> Markup {
    html! { img src="/assets/icone.png" alt="" width="22" height="22"; }
}

fn interrupteur(csrf: &str, vers: &str, nom: &str, allume: bool) -> Markup {
    action(csrf, vers, &[("valeur", if allume { "0" } else { "1" })], html! {
        button.inter type="submit" role="switch" aria-checked=(if allume { "true" } else { "false" }) aria-label=(nom) { i {} }
    })
}

// ───────────── Garde-robe ─────────────

fn vignette(fr: bool, csrf: &str, pseudo: &str, x: &Cosmetique, essaye: bool) -> Markup {
    let mut suite = if x.option.is_empty() { String::new() } else { format!("?o={}", encoder(&x.option)) };
    if !x.skin.is_empty() {
        let _ = write!(suite, "{}s={}", if suite.is_empty() { '?' } else { '&' }, x.skin);
    }
    let image = html! { span.tuile-img { img src={ "/account/preview/" (pseudo) "/" (x.id) (suite) } alt="" width="240" height="240" loading="lazy"; } };
    let ancre = format!("c-{}", x.id);
    html! {
        @if x.debloque {
            form.tuile-form method="post" action="/account/cosmetic" {
                input type="hidden" name="csrf" value=(csrf);
                input type="hidden" name="mc" value=(pseudo);
                input type="hidden" name="id" value=(x.id);
                input type="hidden" name="porter" value=(if x.equipe { "0" } else { "1" });
                button.tuile.portee[x.equipe] #(ancre) type="submit" aria-pressed=(if x.equipe { "true" } else { "false" }) {
                    (image)
                    span.tuile-nom { (nom_court(&x.nom)) }
                    @if x.equipe {
                        span.tuile-etat { span.repos { (icone::coche()) (t(fr, "Porté", "Wearing")) } span.survol { (t(fr, "Retirer", "Take off")) } }
                    } @else {
                        span.tuile-etat { (t(fr, "Porter", "Wear")) }
                    }
                }
            }
        } @else {
            // pas débloqué : on peut quand même le voir sur soi, sans l'équiper
            a.tuile.verrou.essayee[essaye] #(ancre) href={ "/?mc=" (pseudo) "&try=" (x.id) } {
                (image)
                span.tuile-nom { (icone::cadenas()) (nom_court(&x.nom)) }
                span.tuile-etat { span.repos { (comment(fr, &x.id)) } span.survol { (t(fr, "Essayer", "Try it on")) } }
            }
        }
    }
}

/// Le bouton des réglages du Minime, sur sa carte : son skin et son épaule.
fn reglage_minime(fr: bool, csrf: &str, pseudo: &str, x: &Cosmetique) -> Markup {
    let nom = t(fr, "Régler le Minime", "Minime settings");
    let gauche = x.option == "left";
    html! {
        button.btn.engrenage type="button" popovertarget="p-minime" aria-label=(nom) title=(nom) { (icone::reglages()) }
        (fenetre("p-minime", nom, html! {
            p { (t(fr, "Le petit joueur assis sur ton épaule. Tes choix arrivent aussi dans le launcher et en jeu.", "The little player sitting on your shoulder. Your choices also reach the launcher and the game.")) }
            form.fenetre-form method="post" action="/account/companion" {
                input type="hidden" name="csrf" value=(csrf);
                input type="hidden" name="mc" value=(pseudo);
                label.case for="minime-skin" { (t(fr, "Skin de quel joueur ?", "Whose skin?")) }
                input #minime-skin type="text" name="skin" value=(x.skin) placeholder=(pseudo) maxlength="16" minlength="3" pattern="[A-Za-z0-9_]{3,16}" autocomplete="off" spellcheck="false" autocapitalize="off" aria-describedby="minime-aide";
                p #minime-aide { (t(fr, "Un pseudo Minecraft. Laisse vide pour qu'il porte ton skin.", "A Minecraft username. Leave it empty to use your own skin.")) }
                fieldset.segments {
                    legend.case { (t(fr, "Sur quelle épaule ?", "Which shoulder?")) }
                    label { input type="radio" name="cote" value="left" checked[gauche]; span { (t(fr, "Gauche", "Left")) } }
                    label { input type="radio" name="cote" value="right" checked[!gauche]; span { (t(fr, "Droite", "Right")) } }
                }
                div.fenetre-fin {
                    (annuler(fr, "p-minime"))
                    button.btn.plein type="submit" { (if x.equipe { t(fr, "Enregistrer", "Save") } else { t(fr, "Enregistrer et porter", "Save and wear") }) }
                }
            }
        }))
    }
}

/// « Donner mon avis » : des étoiles et un mot, pour l'équipe.
fn fenetre_avis(fr: bool, csrf: &str) -> Markup {
    fenetre("p-avis", t(fr, "Ton avis sur Mistly", "Your review of Mistly"), html! {
        p { (t(fr, "L'équipe lit tous les avis.", "The team reads every review.")) }
        form.fenetre-form method="post" action="/account/review" {
            input type="hidden" name="csrf" value=(csrf);
            fieldset.etoiles {
                legend.lecteur { (t(fr, "Ta note", "Your rating")) }
                div.rangee {
                    @for n in (1..=5u8).rev() {
                        input type="radio" name="note" value=(n) id={ "n" (n) } required;
                        label for={ "n" (n) } title=(n) { (icone::etoile()) span.lecteur { (n) "/5" } }
                    }
                }
            }
            textarea name="avis" rows="4" maxlength=(crate::intro::MAX_AVIS) placeholder=(t(fr, "Ce que tu aimes, ce qui te manque (facultatif)", "What you like, what you miss (optional)")) aria-label=(t(fr, "Ton avis", "Your review")) {}
            div.fenetre-fin {
                (annuler(fr, "p-avis"))
                button.btn.plein type="submit" { (t(fr, "Envoyer", "Send")) }
            }
        }
    })
}

fn garde_robe(fr: bool, csrf: &str, choisi: Option<&str>, cosmetiques: Option<&[Cosmetique]>, essai: Option<&str>) -> Markup {
    let places = [
        ("back", t(fr, "Capes et élytres", "Capes and elytra")),
        ("head", t(fr, "Chapeaux", "Hats")),
        ("wings", t(fr, "Ailes", "Wings")),
        ("pet", t(fr, "Compagnon", "Companion")),
    ];
    html! {
        @match (choisi, cosmetiques) {
            (None, _) => {
                div.vide {
                    strong { (t(fr, "Ajoute d'abord un compte Minecraft", "Add a Minecraft account first")) }
                    p { (t(fr, "Ta garde-robe montre chaque cosmétique sur ton propre skin.", "Your wardrobe shows every cosmetic on your own skin.")) }
                    label.btn.plein for="o-mc" { (t(fr, "Ajouter un compte", "Add an account")) }
                }
            }
            (Some(_), None) => {
                div.vide {
                    strong { (t(fr, "La garde-robe ne répond pas", "The wardrobe isn't answering")) }
                    p { (t(fr, "Rien n'est perdu : recharge la page dans un moment.", "Nothing is lost: reload the page in a moment.")) }
                    a.btn.plein href="/" { (t(fr, "Recharger", "Reload")) }
                }
            }
            (Some(pseudo), Some(liste)) => {
                p.intro-vue {
                    (t(fr, "Clique sur un cosmétique pour le porter, un par catégorie. Tu le retrouves en jeu avec Mistly Client, en quelques minutes.",
                          "Click a cosmetic to wear it, one per category. It shows up in game with Mistly Client within a few minutes."))
                }
                @for (place, titre) in places {
                    @let ici: Vec<&Cosmetique> = liste.iter().filter(|x| !x.desactive && x.place == place).collect();
                    @if !ici.is_empty() {
                        section.rayon {
                            h3 { (titre) }
                            div.tuiles {
                                @for x in ici {
                                    @if x.id == "minime" && x.debloque {
                                        div.tuile-cadre { (vignette(fr, csrf, pseudo, x, false)) (reglage_minime(fr, csrf, pseudo, x)) }
                                    } @else {
                                        (vignette(fr, csrf, pseudo, x, essai == Some(x.id.as_str())))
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

// ───────────── La page ─────────────

pub async fn page(etat: &Etat, fr: bool, s: &Connecte, d: Demande<'_>) -> Response {
    let c = &s.compte;
    let csrf = s.csrf.as_str();
    let comptes = profil::comptes_minecraft(c);
    let choisi = d.mc.and_then(|n| comptes.iter().find(|(p, _)| p.eq_ignore_ascii_case(n))).or(comptes.first()).cloned();
    let pseudo = choisi.as_ref().map(|(p, _)| p.as_str());
    let joueur = async {
        match pseudo {
            Some(p) => tokio::join!(profil::skin(etat, p), profil::cosmetiques(etat, c, p)),
            None => (None, None),
        }
    };
    let ((skin, cosmetiques), avis_donne) = tokio::join!(joueur, crate::intro::avis_donne(etat, c));
    // le Minime dans le skin d'un autre joueur
    let familier = match cosmetiques.iter().flatten().find(|x| x.equipe && !x.skin.is_empty()) {
        Some(x) => profil::skin_exact(etat, &x.skin).await.flatten().map(|sk| (url_skin(&x.skin), sk.fin)),
        None => None,
    };
    // l'essai : un cosmétique du catalogue, à la place de celui porté au même endroit
    let essai = d.essai.and_then(|id| cosmetiques.iter().flatten().find(|x| x.id == id && !x.desactive && !x.equipe));
    let portes: Vec<&Cosmetique> = cosmetiques.iter().flatten().filter(|x| essai.map_or(x.equipe, |e| x.id == e.id || (x.equipe && x.place != e.place))).collect();
    let ouvert = Onglet::depuis(d.code);
    let dos = d.dos || essai.is_some_and(|e| crate::tenue::dans_le_dos(&e.id));

    let scene = html! {
        section.scenette aria-label=(t(fr, "Ton personnage", "Your character")) {
            div.lg-sky aria-hidden="true" { (PreEscaped(SCENE.as_str())) }
            @if skin.is_some() {
                input.o type="checkbox" id="dos" checked[dos];
                label.btn.tourner for="dos" { (icone::synchro()) span.face { (t(fr, "Voir de dos", "See the back")) } span.arriere { (t(fr, "Voir de face", "See the front")) } }
            }
            div.scenette-joueur {
                @match (pseudo, &skin) {
                    (Some(p), Some(sk)) => {
                        @let url = url_skin(p);
                        @let sien = familier.as_ref().map_or((url.as_str(), sk.fin), |(u, fin)| (u.as_str(), *fin));
                        @let tenue: Vec<Markup> = portes.iter().filter_map(|x| crate::tenue::porte(&x.id, &x.option, sien)).collect();
                        div.scene3d aria-hidden="true" { (profil::joueur(&url, sk, &tenue)) }
                    }
                    (Some(_), None) => p.scenette-vide { (t(fr, "Ton skin ne répond pas : recharge la page dans un moment.", "Your skin isn't answering: reload the page in a moment.")) },
                    (None, _) => p.scenette-vide { (t(fr, "Ajoute un compte Minecraft pour voir ton personnage ici.", "Add a Minecraft account to see your character here.")) },
                }
            }
            @if let (Some(e), Some(p)) = (essai, pseudo) {
                div.essai role="status" {
                    span { (t(fr, "Tu essaies : ", "Trying on: ")) strong { (nom_court(&e.nom)) } }
                    a.btn href={ "/?mc=" (p) "#c-" (e.id) } { (t(fr, "Arrêter", "Stop")) }
                }
            }
            // le compte affiché : une liste déroulante dès qu'il y en a plusieurs
            @if let Some(choisi) = pseudo {
                @if comptes.len() > 1 {
                    details.deroule.persos {
                        summary aria-label=(t(fr, "Changer de compte Minecraft", "Switch Minecraft account")) {
                            (profil::tete(&url_skin(choisi))) span.perso-nom { (choisi) } (icone::chevron())
                        }
                        nav.deroule-liste aria-label=(t(fr, "Tes comptes Minecraft", "Your Minecraft accounts")) {
                            @for (p, premium) in &comptes {
                                a href={ "/?mc=" (p) } aria-current=[(p == choisi).then_some("true")] {
                                    (profil::tete(&url_skin(p)))
                                    span.perso-nom { (p) small { (if *premium { t(fr, "Compte Microsoft", "Microsoft account") } else { t(fr, "Hors ligne", "Offline") }) } }
                                    @if p == choisi { (icone::coche()) }
                                }
                            }
                        }
                    }
                } @else {
                    div.persos { div.perso-seul { (profil::tete(&url_skin(choisi))) span.perso-nom { (choisi) } } }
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
                @if let Some(r) = d.rafraichir { meta http-equiv="refresh" content=(r); }
                title { (t(fr, "Mon compte", "My account")) " · Mist ID" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href={ "/style.css?v=" (VERSION_STYLE.as_str()) };
            }
            body.compte-page {
                header.barre {
                    a.marque href="/" { img src="/assets/icone.png" alt="" width="28" height="28"; "Mist ID" }
                    @if avis_donne == Some(false) {
                        button.btn.donner type="button" popovertarget="p-avis" { (icone::etoile()) span { (t(fr, "Donner mon avis", "Leave a review")) } }
                        (fenetre_avis(fr, csrf))
                    }
                    details.deroule.menu {
                        summary.btn { (icone::telecharger()) span { (t(fr, "Télécharger le launcher", "Get the launcher")) } }
                        div.deroule-liste {
                            a href={ (SITE) "/download/setup" } { "Windows" }
                            a href={ (SITE) "/download/macos" } { "macOS" }
                            a href={ (SITE) "/download/linux" } { "Linux" }
                        }
                    }
                    a.btn.discret-mobile href={ (SITE) "/report-bug" } { (icone::alerte()) span { (t(fr, "Signaler un bug", "Report a bug")) } }
                    div.moi {
                        @match pseudo { Some(p) => (profil::tete(&url_skin(p))), None => {} }
                        div { strong { (c.nom) } span { "@" (c.utilisateur) } }
                    }
                    button.btn.sortir type="button" popovertarget="p-sortir" aria-label=(t(fr, "Se déconnecter", "Sign out")) title=(t(fr, "Se déconnecter", "Sign out")) { (icone::sortie()) }
                    (Confirmer {
                        id: "p-sortir",
                        vers: "/logout",
                        champs: &[],
                        bouton: t(fr, "Se déconnecter", "Sign out"),
                        titre: t(fr, "Se déconnecter ?", "Sign out?"),
                        texte: t(fr, "Tu quittes Mist ID sur ce navigateur. Ton launcher reste connecté.", "You leave Mist ID in this browser. Your launcher stays signed in."),
                    }.fenetre(fr, csrf))
                }
                div.plateau {
                    (scene)
                    main.panneau {
                        h1.lecteur { (t(fr, "Mon compte", "My account")) }
                        @for o in Onglet::TOUS {
                            input.o type="radio" name="onglet" id={ "o-" (o.code()) } checked[o == ouvert];
                        }
                        div.onglets {
                            @for o in Onglet::TOUS { label for={ "o-" (o.code()) } { (o.icone()) span { (if o == Onglet::Minecraft { "Minecraft" } else { o.titre(fr) }) } } }
                        }
                        div.vues {
                            section.vue.v-garde { h2 { (Onglet::GardeRobe.titre(fr)) } (garde_robe(fr, csrf, pseudo, cosmetiques.as_deref(), essai.map(|e| e.id.as_str()))) }
                            section.vue.v-mc { h2 { (Onglet::Minecraft.titre(fr)) } (minecraft(fr, s)) }
                            section.vue.v-liens { h2 { (Onglet::Connexions.titre(fr)) } (connexions(etat, fr, s)) }
                            section.vue.v-reglages { h2 { (Onglet::Reglages.titre(fr)) } (reglages(etat, fr, s)) }
                        }
                        footer.pied {
                            a href={ (SITE) "/privacy?lang=" (t(fr, "fr", "en")) } { (t(fr, "Confidentialité", "Privacy")) }
                            a href={ (SITE) "/terms?lang=" (t(fr, "fr", "en")) } { (t(fr, "Conditions", "Terms")) }
                            a href=(SITE) { "mistly.cc" }
                        }
                    }
                }
                @if let Some((ok, texte)) = d.message {
                    div.bulle.erreur[!ok] role=(if ok { "status" } else { "alert" }) { (if ok { icone::coche() } else { icone::alerte() }) span { (texte) } }
                }
            }
        }
    };
    let mut res = page.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res
}

// ───────────── Comptes Minecraft ─────────────

fn minecraft(fr: bool, s: &Connecte) -> Markup {
    let (c, csrf) = (&s.compte, s.csrf.as_str());
    let retirer = t(fr, "Retirer", "Remove");
    let question = |p: &str| if fr { format!("Retirer {p} ?") } else { format!("Remove {p}?") };
    html! {
        p.intro-vue { (t(fr, "Les comptes avec lesquels tu joues. Chacun a sa propre tenue.", "The accounts you play with. Each one has its own outfit.")) }
        div.groupe {
            @for p in &c.premium {
                (rangee(Some(profil::tete(&url_skin(&p.nom))), &p.nom,
                    html! { span.bon { (icone::coche()) (t(fr, "Compte Microsoft vérifié", "Verified Microsoft account")) } },
                    Confirmer {
                        id: &format!("p-mc-{}", p.uuid),
                        vers: "/account/premium/remove",
                        champs: &[("uuid", &p.uuid)],
                        bouton: retirer,
                        titre: &question(&p.nom),
                        texte: t(fr, "Ce compte quitte ton Mist ID. Pour le remettre, reconnecte-toi avec dans le Mistly Launcher.", "This account leaves your Mist ID. To add it back, sign in with it in the Mistly Launcher."),
                    }.rendre(fr, csrf)))
            }
            @for p in &c.pseudos {
                (rangee(Some(profil::tete(&url_skin(p))), p,
                    html! { (t(fr, "Pseudo hors ligne, réservé à ton Mist ID", "Offline username, reserved for your Mist ID")) },
                    Confirmer {
                        id: &format!("p-mc-{p}"),
                        vers: "/account/minecraft/remove",
                        champs: &[("pseudo", p)],
                        bouton: retirer,
                        titre: &question(p),
                        texte: t(fr, "Ce pseudo n'est plus réservé : un autre joueur pourra le prendre.", "This username is no longer reserved: another player can take it."),
                    }.rendre(fr, csrf)))
            }
            @if c.premium.is_empty() && c.pseudos.is_empty() { p.rien { (t(fr, "Aucun compte pour l'instant.", "No account yet.")) } }
        }
        h3 { (t(fr, "Ajouter un compte", "Add an account")) }
        div.groupe {
            (rangee(Some(icone::coche()), t(fr, "Tu as acheté Minecraft", "You bought Minecraft"),
                html! { (t(fr, "Ouvre le Mistly Launcher, connecte-toi avec Microsoft puis avec ton Mist ID : le compte s'ajoute tout seul.",
                              "Open the Mistly Launcher, sign in with Microsoft, then with your Mist ID: the account adds itself.")) },
                html! {}))
            div.rangee.haute {
                span.rangee-ic { (icone::utilisateur()) }
                div.rangee-txt {
                    strong { (t(fr, "Tu joues hors ligne", "You play offline")) }
                    span { (t(fr, "Choisis un pseudo libre : personne d'autre ne pourra le prendre. ", "Pick a free username: nobody else can take it. ")) (c.pseudos.len()) " / " (MAX_PSEUDOS) (t(fr, " utilisés.", " used.")) }
                    @if c.pseudos.len() < MAX_PSEUDOS {
                        form.saisie method="post" action="/account/minecraft/add" {
                            input type="hidden" name="csrf" value=(csrf);
                            input type="text" name="pseudo" placeholder=(t(fr, "Pseudo", "Username")) aria-label=(t(fr, "Pseudo hors ligne", "Offline username")) maxlength="16" minlength="3" pattern="[A-Za-z0-9_]{3,16}" required autocomplete="off" spellcheck="false";
                            button.btn.plein type="submit" { (t(fr, "Ajouter", "Add")) }
                        }
                    }
                }
            }
        }
    }
}

// ───────────── Connexions ─────────────

fn connexions(etat: &Etat, fr: bool, s: &Connecte) -> Markup {
    let (c, csrf) = (&s.compte, s.csrf.as_str());
    let deconnecter = t(fr, "Déconnecter", "Sign out");
    let launchers = etat.stockage.applications(&c.id).iter().find(|(id, _)| id == "mistly-launcher").map_or(0, |(_, n)| *n);
    html! {
        p.intro-vue { (t(fr, "Comment tu te connectes, et où ton Mist ID est utilisé.", "How you sign in, and where your Mist ID is used.")) }
        h3 { (t(fr, "Pour te connecter", "Ways to sign in")) }
        div.groupe {
            @for f in Fournisseur::TOUS {
                @if fournisseurs::actif(&etat.config, f) || c.lien(f).is_some() {
                    @let lie = c.lien(f).is_some();
                    (rangee(
                        Some(match f { Fournisseur::Google => icone::google(), Fournisseur::Discord => html! { span.discord { (icone::discord()) } } }),
                        f.nom(),
                        html! { @if lie { span.bon { (icone::coche()) (t(fr, "Lié", "Linked")) } } @else { (t(fr, "Ajoute-le pour ne jamais perdre ton compte", "Add it so you never lose your account")) } },
                        if lie {
                            Confirmer {
                                id: &format!("p-lien-{}", f.code()),
                                vers: &format!("/account/unlink/{}", f.code()),
                                champs: &[],
                                bouton: t(fr, "Retirer", "Remove"),
                                titre: &if fr { format!("Retirer {} ?", f.nom()) } else { format!("Remove {}?", f.nom()) },
                                texte: &if fr { format!("Tu ne pourras plus te connecter à Mist ID avec {}.", f.nom()) } else { format!("You will no longer be able to sign in to Mist ID with {}.", f.nom()) },
                            }.rendre(fr, csrf)
                        } else {
                            action(csrf, &format!("/account/link/{}", f.code()), &[], petit_bouton(t(fr, "Lier", "Link")))
                        },
                    ))
                }
            }
        }
        h3 { (t(fr, "Services connectés", "Connected services")) }
        div.groupe {
            (rangee(Some(logo_mistly()), "Mistly Launcher",
                html! {
                    @if launchers > 0 {
                        (launchers) " " (t(fr, if launchers > 1 { "appareils" } else { "appareil" }, if launchers > 1 { "devices" } else { "device" }))
                        @if let Some(l) = &c.launcher { ", " (t(fr, "version ", "version ")) (l.version) (t(fr, " sur ", " on ")) (l.systeme) }
                    } @else { (t(fr, "Pas connecté", "Not signed in")) }
                },
                html! { @if launchers > 0 { (Confirmer {
                    id: "p-launcher",
                    vers: "/account/signout-everywhere",
                    champs: &[],
                    bouton: deconnecter,
                    titre: t(fr, "Déconnecter Mistly partout ?", "Sign out of Mistly everywhere?"),
                    texte: t(fr, "Le launcher se déconnecte sur tous tes appareils, et tes autres navigateurs aussi. Tu restes connecté ici.", "The launcher signs out on all your devices, and so do your other browsers. You stay signed in here."),
                }.rendre(fr, csrf)) } }))
            (rangee(Some(logo_mistly()), "mistly.cc",
                html! { @if c.site_vu > 0 { (t(fr, "Signalements de bugs, connecté ", "Bug reports, signed in ")) (il_y_a(fr, c.site_vu)) } @else { (t(fr, "Ton skin et tes cosmétiques", "Your skin and cosmetics")) } },
                html! { @if c.site_vu > 0 { (Confirmer {
                    id: "p-site",
                    vers: "/account/site/signout",
                    champs: &[],
                    bouton: deconnecter,
                    titre: t(fr, "Déconnecter mistly.cc ?", "Sign out of mistly.cc?"),
                    texte: t(fr, "Tu devras te reconnecter pour signaler un bug sur le site.", "You will need to sign in again to report a bug on the website."),
                }.rendre(fr, csrf)) } }))
            // le tableau de bord de l'équipe : seulement pour qui peut l'ouvrir. Son adresse est
            // secrète, elle n'est pas écrite ici.
            @if etat.panel.actif() && crate::admin::est_admin(etat, c) {
                @let ouvert = etat.panel.ouvert(&c.id);
                (rangee(Some(logo_mistly()), "Mistly Admin",
                    html! {
                        (t(fr, "Tableau de bord de l'équipe, ", "Team dashboard, "))
                        @if ouvert { (t(fr, "ouvert en ce moment", "open right now")) }
                        @else if c.panel_vu > 0 { (t(fr, "dernière connexion ", "last sign-in ")) (il_y_a(fr, c.panel_vu)) }
                        @else { (t(fr, "jamais ouvert", "never opened")) }
                    },
                    html! { @if ouvert { (Confirmer {
                    id: "p-panel",
                    vers: "/account/dashboard/signout",
                    champs: &[],
                    bouton: deconnecter,
                    titre: t(fr, "Déconnecter Mistly Admin ?", "Sign out of Mistly Admin?"),
                    texte: t(fr, "Le tableau de bord de l'équipe se ferme sur tous tes appareils.", "The team dashboard closes on all your devices."),
                }.rendre(fr, csrf)) } }))
            }
        }
    }
}

// ───────────── Réglages ─────────────

/// Une ligne dont la valeur se modifie dans une fenêtre.
fn modifiable(fr: bool, id: &str, titre: &str, valeur: Markup, contenu: Markup) -> Markup {
    rangee(None, titre, valeur, html! {
        button.btn type="button" popovertarget=(id) { (t(fr, "Modifier", "Change")) }
        (fenetre(id, titre, contenu))
    })
}

/// Le formulaire d'une valeur, dans sa fenêtre.
fn changer(fr: bool, csrf: &str, id: &str, vers: &str, champs: Markup) -> Markup {
    html! {
        form.fenetre-form method="post" action=(vers) {
            input type="hidden" name="csrf" value=(csrf);
            (champs)
            div.fenetre-fin { (annuler(fr, id)) button.btn.plein type="submit" { (t(fr, "Enregistrer", "Save")) } }
        }
    }
}

/// Un réglage du launcher choisi d'un clic, dans sa fenêtre : chaque case est un bouton d'envoi.
fn choisir(fr: bool, csrf: &str, id: &str, cle: &str, classe: &str, cases: Markup) -> Markup {
    html! {
        form method="post" action="/account/launcher" {
            input type="hidden" name="csrf" value=(csrf);
            input type="hidden" name="cle" value=(cle);
            div class=(classe) { (cases) }
        }
        div.fenetre-fin { (annuler(fr, id)) }
    }
}

fn drapeau(langue: &str) -> Markup {
    html! { img.drapeau src={ "/assets/drapeau-" (langue) ".png" } alt="" width="36" height="24"; }
}

fn reglages(etat: &Etat, fr: bool, s: &Connecte) -> Markup {
    let (c, csrf) = (&s.compte, s.csrf.as_str());
    let synchro = c.synchro.then(|| etat.stockage.lire_synchro(&c.id)).flatten();
    // jours avant le prochain changement de nom d'utilisateur (le premier est libre)
    let attente = (c.utilisateur_change != 0).then(|| (c.utilisateur_change + DELAI_UTILISATEUR).saturating_sub(maintenant())).filter(|r| *r > 0).map(|r| r.div_ceil(86_400));
    let (nom, utilisateur) = (t(fr, "Nom affiché", "Display name"), t(fr, "Nom d'utilisateur", "Username"));
    html! {
        h3 { (t(fr, "Ton profil", "Your profile")) }
        div.groupe {
            (modifiable(fr, "p-nom", nom, html! { (c.nom) }, changer(fr, csrf, "p-nom", "/account/name", html! {
                input type="text" name="nom" value=(c.nom) maxlength="32" minlength="2" required autofocus aria-label=(nom);
            })))
            (modifiable(fr, "p-utilisateur", utilisateur, html! { "@" (c.utilisateur) }, html! {
                @if let Some(j) = attente {
                    p { (t(fr, "Tu pourras le changer dans ", "You can change it again in ")) (j) (t(fr, " jour(s).", " day(s).")) }
                    div.fenetre-fin { button.btn.plein type="button" popovertarget="p-utilisateur" popovertargetaction="hide" { "OK" } }
                } @else {
                    p { (t(fr, "3 à 20 caractères : lettres minuscules, chiffres, _ et point. Un changement tous les 7 jours.", "3 to 20 characters: lowercase letters, digits, _ and dot. One change every 7 days.")) }
                    (changer(fr, csrf, "p-utilisateur", "/account/username", html! {
                        input type="text" name="utilisateur" value=(c.utilisateur) maxlength="20" minlength="3" pattern="[a-z0-9_.]{3,20}" required autofocus spellcheck="false" autocapitalize="off" aria-label=(utilisateur);
                    }))
                }
            }))
            (rangee(None, t(fr, "Numéro de ton Mist ID", "Your Mist ID number"),
                html! { (t(fr, "Donne-le à l'équipe si tu demandes de l'aide", "Give it to the team if you ask for help")) },
                html! { code { (c.id) } }))
        }
        h3 { "Mistly Launcher" }
        div.groupe {
            (rangee(None, t(fr, "Synchroniser mes réglages", "Sync my settings"),
                html! {
                    @match (c.synchro, &synchro) {
                        (true, Some(sy)) => { (t(fr, "Dernière fois ", "Last synced ")) (il_y_a(fr, sy.maj)) @if !sy.appareil.is_empty() { ", " (sy.appareil) } },
                        (true, None) => { (t(fr, "En attente du launcher", "Waiting for the launcher")) },
                        _ => { (t(fr, "Garde les mêmes réglages et profils sur tous tes PC", "Keep the same settings and profiles on all your PCs")) },
                    }
                },
                html! {
                    @if c.synchro { (action(csrf, "/account/sync-now", &[], petit_bouton(t(fr, "Synchroniser", "Sync now")))) }
                    @if c.synchro {
                        // la copie en ligne est effacée : à confirmer
                        button.inter type="button" role="switch" aria-checked="true" popovertarget="p-synchro" aria-label=(t(fr, "Synchroniser mes réglages", "Sync my settings")) { i {} }
                        (Confirmer {
                            id: "p-synchro",
                            vers: "/account/sync",
                            champs: &[("valeur", "0")],
                            bouton: t(fr, "Arrêter", "Turn off"),
                            titre: t(fr, "Arrêter la synchronisation ?", "Turn off sync?"),
                            texte: t(fr, "La copie de tes réglages et profils gardée avec ton Mist ID est effacée. Rien ne change sur tes PC.", "The copy of your settings and profiles kept with your Mist ID is erased. Nothing changes on your PCs."),
                        }.fenetre(fr, csrf))
                    } @else {
                        (interrupteur(csrf, "/account/sync", t(fr, "Synchroniser mes réglages", "Sync my settings"), false))
                    }
                }))
            @if let Some(sy) = &synchro {
                @let r = &sy.donnees["reglages"];
                @let langue = r["langue"].as_str().unwrap_or("");
                @let theme = r["theme"].as_i64().unwrap_or(1);
                @let profils = sy.donnees["profils"].as_array().map_or(0, |l| l.len());
                @let (code, langue) = LANGUES.iter().find(|(l, _)| *l == langue).unwrap_or(&LANGUES[0]);
                (modifiable(fr, "p-langue", t(fr, "Langue", "Language"), html! { (drapeau(code)) span.lecteur { (langue) } },
                    choisir(fr, csrf, "p-langue", "langue", "cases-langue", html! {
                        @for (l, nom) in LANGUES {
                            button type="submit" name="valeur" value=(l) title=(nom) aria-label=(nom) aria-current=[(l == *code).then_some("true")] { (drapeau(l)) }
                        }
                    })))
                (modifiable(fr, "p-theme", t(fr, "Thème", "Theme"), html! { (usize::try_from(theme).ok().and_then(|i| THEMES.get(i)).map_or("", |th| t(fr, th.0, th.1))) },
                    choisir(fr, csrf, "p-theme", "theme", "cases-theme", html! {
                        @for (i, th) in THEMES.iter().enumerate() {
                            button type="submit" name="valeur" value=(i) aria-current=[(i as i64 == theme).then_some("true")] { span class={ "teinte t" (i) } {} (t(fr, th.0, th.1)) }
                        }
                    })))
                (rangee(None, t(fr, "Profils sauvegardés", "Saved profiles"), html! { (t(fr, "Tes profils de jeu, gardés avec ton Mist ID", "Your game profiles, kept with your Mist ID")) }, html! { span.nombre { (profils) } }))
            }
            (rangee(None, t(fr, "Partager des statistiques anonymes", "Share anonymous statistics"),
                html! { (t(fr, "Aide l'équipe à améliorer le launcher", "Helps the team improve the launcher")) },
                interrupteur(csrf, "/account/telemetry", t(fr, "Partager des statistiques anonymes", "Share anonymous statistics"), c.telemetrie == Some(true))))
        }
        h3 { (t(fr, "Tes données", "Your data")) }
        div.groupe {
            (rangee(None, t(fr, "Télécharger mes données", "Download my data"),
                html! { (t(fr, "Un fichier avec tout ce que ton Mist ID contient", "One file with everything your Mist ID holds")) },
                html! { a.btn href="/account/export" { (t(fr, "Télécharger", "Download")) } }))
            div.danger {
                (rangee(None, t(fr, "Supprimer mon Mist ID", "Delete my Mist ID"),
                    html! { (t(fr, "Efface ton compte pour toujours", "Erases your account for good")) },
                    html! {
                        button.btn type="button" popovertarget="p-supprimer" { (t(fr, "Supprimer", "Delete")) }
                        (fenetre("p-supprimer", t(fr, "Supprimer ton Mist ID ?", "Delete your Mist ID?"), html! {
                            p { (t(fr, "Ton compte, tes pseudos réservés et tes réglages synchronisés sont effacés. C'est définitif. Tape SUPPRIMER pour confirmer.",
                                      "Your account, reserved usernames and synced settings are erased. This can't be undone. Type DELETE to confirm.")) }
                            form.fenetre-form method="post" action="/account/delete" {
                                input type="hidden" name="csrf" value=(csrf);
                                input type="text" name="confirmation" required autocomplete="off" placeholder=(t(fr, "SUPPRIMER", "DELETE")) aria-label=(t(fr, "Confirmation", "Confirmation"));
                                div.fenetre-fin { (annuler(fr, "p-supprimer")) button.btn.rouge type="submit" { (t(fr, "Supprimer", "Delete")) } }
                            }
                        }))
                    }))
            }
        }
    }
}
