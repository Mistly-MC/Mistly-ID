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
//! des boutons radio, chaque bouton un formulaire avec son jeton anti-CSRF, et les vignettes des
//! cosmétiques des images dessinées par `apercu.rs`.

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

const THEMES: [(&str, &str); 3] = [("Brume (clair)", "Mist (light)"), ("Nuit (sombre)", "Night (dark)"), ("Comme Windows", "Like Windows")];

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
    let suite = if x.option.is_empty() { String::new() } else { format!("?o={}", encoder(&x.option)) };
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
                            div.tuiles { @for x in ici { (vignette(fr, csrf, pseudo, x, essai == Some(x.id.as_str()))) } }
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
    let (skin, cosmetiques) = match pseudo {
        Some(p) => tokio::join!(profil::skin(etat, p), profil::cosmetiques(etat, c, p)),
        None => (None, None),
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
                        @let tenue: Vec<Markup> = portes.iter().filter_map(|x| crate::tenue::porte(&x.id, &x.option, (&url, sk.fin))).collect();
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
            @if !comptes.is_empty() {
                nav.persos aria-label=(t(fr, "Compte Minecraft affiché", "Minecraft account shown")) {
                    @for (p, _) in &comptes {
                        a href={ "/?mc=" (p) } aria-current=[(Some(p.as_str()) == pseudo).then_some("true")] title=(p) { (profil::tete(&url_skin(p))) span { (p) } }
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
                @if let Some(r) = d.rafraichir { meta http-equiv="refresh" content=(r); }
                title { (t(fr, "Mon compte", "My account")) " · Mist ID" }
                link rel="icon" href="/assets/icone.png";
                link rel="preload" href="/assets/Geist-latin.woff2" as="font" type="font/woff2" crossorigin;
                link rel="stylesheet" href={ "/style.css?v=" (VERSION_STYLE.as_str()) };
            }
            body.compte-page {
                header.barre {
                    a.marque href="/" { img src="/assets/icone.png" alt="" width="28" height="28"; "Mist ID" }
                    details.menu {
                        summary.btn { (icone::telecharger()) span { (t(fr, "Télécharger le launcher", "Get the launcher")) } }
                        div.menu-liste {
                            a href={ (SITE) "/download/setup" } { "Windows" }
                            a href={ (SITE) "/download/linux" } { "Linux" }
                        }
                    }
                    a.btn.discret-mobile href={ (SITE) "/report-bug" } { (icone::alerte()) span { (t(fr, "Signaler un bug", "Report a bug")) } }
                    div.moi {
                        @match pseudo { Some(p) => (profil::tete(&url_skin(p))), None => {} }
                        div { strong { (c.nom) } span { "@" (c.utilisateur) } }
                    }
                    (action(csrf, "/logout", &[], html! { button.btn.sortir type="submit" aria-label=(t(fr, "Se déconnecter", "Sign out")) title=(t(fr, "Se déconnecter", "Sign out")) { (icone::sortie()) } }))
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
    html! {
        p.intro-vue { (t(fr, "Les comptes avec lesquels tu joues. Chacun a sa propre tenue.", "The accounts you play with. Each one has its own outfit.")) }
        div.groupe {
            @for p in &c.premium {
                (rangee(Some(profil::tete(&url_skin(&p.nom))), &p.nom,
                    html! { span.bon { (icone::coche()) (t(fr, "Compte Microsoft vérifié", "Verified Microsoft account")) } },
                    action(csrf, "/account/premium/remove", &[("uuid", &p.uuid)], petit_bouton(retirer))))
            }
            @for p in &c.pseudos {
                (rangee(Some(profil::tete(&url_skin(p))), p,
                    html! { (t(fr, "Pseudo hors ligne, réservé à ton Mist ID", "Offline username, reserved for your Mist ID")) },
                    action(csrf, "/account/minecraft/remove", &[("pseudo", p)], petit_bouton(retirer))))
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
                        action(csrf, &format!("/account/{}/{}", if lie { "unlink" } else { "link" }, f.code()), &[], petit_bouton(if lie { t(fr, "Retirer", "Remove") } else { t(fr, "Lier", "Link") })),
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
                html! { @if launchers > 0 { (action(csrf, "/account/signout-everywhere", &[], petit_bouton(deconnecter))) } }))
            (rangee(Some(logo_mistly()), "mistly.cc",
                html! { @if c.site_vu > 0 { (t(fr, "Signalements de bugs, connecté ", "Bug reports, signed in ")) (il_y_a(fr, c.site_vu)) } @else { (t(fr, "Ton skin et tes cosmétiques", "Your skin and cosmetics")) } },
                html! { @if c.site_vu > 0 { (action(csrf, "/account/site/signout", &[], petit_bouton(deconnecter))) } }))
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
                    html! { @if ouvert { (action(csrf, "/account/dashboard/signout", &[], petit_bouton(deconnecter))) } }))
            }
        }
    }
}

// ───────────── Réglages ─────────────

/// Une ligne qui s'ouvre pour modifier sa valeur (`<details>`, sans script).
fn modifiable(fr: bool, titre: &str, valeur: &str, contenu: Markup) -> Markup {
    html! {
        details.rangee-ouvre {
            summary.rangee {
                div.rangee-txt { strong { (titre) } span { (valeur) } }
                div.rangee-fin { span.btn { span.ferme { (t(fr, "Modifier", "Change")) } span.ouvert { (t(fr, "Annuler", "Cancel")) } } }
            }
            div.rangee-corps { (contenu) }
        }
    }
}

fn reglages(etat: &Etat, fr: bool, s: &Connecte) -> Markup {
    let (c, csrf) = (&s.compte, s.csrf.as_str());
    let synchro = c.synchro.then(|| etat.stockage.lire_synchro(&c.id)).flatten();
    let enregistrer = t(fr, "Enregistrer", "Save");
    // jours avant le prochain changement de nom d'utilisateur (le premier est libre)
    let attente = (c.utilisateur_change != 0).then(|| (c.utilisateur_change + DELAI_UTILISATEUR).saturating_sub(maintenant())).filter(|r| *r > 0).map(|r| r.div_ceil(86_400));
    let (nom, utilisateur) = (t(fr, "Nom affiché", "Display name"), t(fr, "Nom d'utilisateur", "Username"));
    html! {
        h3 { (t(fr, "Ton profil", "Your profile")) }
        div.groupe {
            (modifiable(fr, nom, &c.nom, html! {
                form.saisie method="post" action="/account/name" {
                    input type="hidden" name="csrf" value=(csrf);
                    input type="text" name="nom" value=(c.nom) maxlength="32" minlength="2" required aria-label=(nom);
                    button.btn.plein type="submit" { (enregistrer) }
                }
            }))
            (modifiable(fr, utilisateur, &format!("@{}", c.utilisateur), html! {
                @if let Some(j) = attente {
                    p { (t(fr, "Tu pourras le changer dans ", "You can change it again in ")) (j) (t(fr, " jour(s).", " day(s).")) }
                } @else {
                    form.saisie method="post" action="/account/username" {
                        input type="hidden" name="csrf" value=(csrf);
                        input type="text" name="utilisateur" value=(c.utilisateur) maxlength="20" minlength="3" pattern="[a-z0-9_.]{3,20}" required spellcheck="false" autocapitalize="off" aria-label=(utilisateur);
                        button.btn.plein type="submit" { (enregistrer) }
                    }
                    p { (t(fr, "3 à 20 caractères : lettres minuscules, chiffres, _ et point. Un changement tous les 7 jours.", "3 to 20 characters: lowercase letters, digits, _ and dot. One change every 7 days.")) }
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
                    (interrupteur(csrf, "/account/sync", t(fr, "Synchroniser mes réglages", "Sync my settings"), c.synchro))
                }))
            @if let Some(sy) = &synchro {
                @let r = &sy.donnees["reglages"];
                @let langue = r["langue"].as_str().unwrap_or("");
                @let theme = r["theme"].as_i64().unwrap_or(1);
                @let profils = sy.donnees["profils"].as_array().map_or(0, |l| l.len());
                (modifiable(fr, t(fr, "Langue", "Language"), LANGUES.iter().find(|(l, _)| *l == langue).map_or("English", |(_, n)| *n), html! {
                    form.saisie method="post" action="/account/launcher" {
                        input type="hidden" name="csrf" value=(csrf);
                        input type="hidden" name="cle" value="langue";
                        select name="valeur" aria-label=(t(fr, "Langue", "Language")) { @for (code, nom) in LANGUES { option value=(code) selected[code == langue] { (nom) } } }
                        button.btn.plein type="submit" { (enregistrer) }
                    }
                }))
                (modifiable(fr, t(fr, "Thème", "Theme"), usize::try_from(theme).ok().and_then(|i| THEMES.get(i)).map_or("", |th| t(fr, th.0, th.1)), html! {
                    form.saisie method="post" action="/account/launcher" {
                        input type="hidden" name="csrf" value=(csrf);
                        input type="hidden" name="cle" value="theme";
                        select name="valeur" aria-label=(t(fr, "Thème", "Theme")) { @for (i, th) in THEMES.iter().enumerate() { option value=(i) selected[i as i64 == theme] { (t(fr, th.0, th.1)) } } }
                        button.btn.plein type="submit" { (enregistrer) }
                    }
                }))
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
            details.rangee-ouvre.danger {
                summary.rangee {
                    div.rangee-txt { strong { (t(fr, "Supprimer mon Mist ID", "Delete my Mist ID")) } span { (t(fr, "Efface ton compte pour toujours", "Erases your account for good")) } }
                    div.rangee-fin { span.btn { span.ferme { (t(fr, "Supprimer", "Delete")) } span.ouvert { (t(fr, "Annuler", "Cancel")) } } }
                }
                div.rangee-corps {
                    p { (t(fr, "Tape SUPPRIMER pour confirmer. C'est définitif.", "Type DELETE to confirm. This can't be undone.")) }
                    form.saisie method="post" action="/account/delete" {
                        input type="hidden" name="csrf" value=(csrf);
                        input type="text" name="confirmation" required autocomplete="off" aria-label=(t(fr, "Confirmation", "Confirmation"));
                        button.btn.rouge type="submit" { (t(fr, "Supprimer", "Delete")) }
                    }
                }
            }
        }
    }
}
