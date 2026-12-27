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
//! Captcha Cloudflare Turnstile : à la connexion, pour autoriser une application, et avant les actions qu'un robot répéterait (nom,
//! nom d'utilisateur, pseudo hors ligne, compte lié, avis).
//!
//! Turnstile a besoin de son script : il n'est permis que sur les trois pages qui affichent le
//! captcha (`AvecCaptcha`, lu par `main::securite` pour la CSP) : la connexion, l'autorisation
//! d'une application et la vérification.
//! La page du compte reste sans aucun script : son formulaire mène à la page de vérification, qui
//! le renvoie avec la réponse du captcha.
//!
//! Sans `TURNSTILE_SITE_KEY` ni `TURNSTILE_SECRET_KEY`, pas de captcha.

use axum::response::Response;
use maud::{Markup, html};
use serde_json::Value;
use std::time::Duration;

use crate::Etat;
use crate::config::Config;
use crate::outils::formulaire;
use crate::pages::{Connecte, bandeau, gabarit, icone, marque, message, t};

pub const ORIGINE: &str = "https://challenges.cloudflare.com";
/// L'action de chaque page (connexion, autorisation, vérification) : une réponse obtenue sur l'une
/// ne sert pas à l'autre.
pub const CONNEXION: &str = "login";
pub const AUTORISATION: &str = "authorize";
const VERIFICATION: &str = "account";
/// Longueur maximale d'une réponse de Turnstile.
const MAX_REPONSE: usize = 2048;

/// Posé sur une réponse qui affiche le captcha : sa CSP permet alors le script de Cloudflare.
#[derive(Clone, Copy)]
pub struct AvecCaptcha;

/// Le captcha, dans un formulaire : le script y ajoute le champ `cf-turnstile-response`.
pub fn widget(config: &Config, fr: bool, action: &str) -> Markup {
    html! {
        @if let Some(c) = &config.turnstile {
            div.cf-turnstile data-sitekey=(c.cle_site) data-action=(action) data-theme="dark" data-size="flexible" data-language=(t(fr, "fr", "en")) {}
            noscript { p.lg-note { (icone::alerte()) span { (t(fr, "Active JavaScript pour passer la vérification anti-robots.", "Turn on JavaScript to pass the anti-bot check.")) } } }
            script src={ (ORIGINE) "/turnstile/v0/api.js" } async defer {}
        }
    }
}

/// La réponse de Cloudflare est-elle bonne, pour notre adresse et cette action ? Les clés d'essai
/// de Cloudflare répondent toujours `example.com`, sans action : acceptées en local seulement.
fn accepte(v: &Value, hote: &str, action: &str, dev: bool) -> bool {
    v["success"].as_bool() == Some(true) && (dev || (v["hostname"].as_str() == Some(hote) && v["action"].as_str() == Some(action)))
}

/// Le captcha est-il réussi ? Toujours vrai quand il n'est pas réglé. Cloudflare injoignable : non
/// (sinon le bloquer suffirait à passer). L'adresse du joueur n'est pas envoyée.
pub async fn verifier(etat: &Etat, reponse: Option<&str>, action: &str) -> bool {
    let Some(c) = &etat.config.turnstile else {
        return true;
    };
    let Some(reponse) = reponse.filter(|r| !r.is_empty() && r.len() <= MAX_REPONSE) else {
        return false;
    };
    let envoi = etat
        .http
        .post(format!("{ORIGINE}/turnstile/v0/siteverify"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(formulaire(&[("secret", &c.secret), ("response", reponse)]))
        .timeout(Duration::from_secs(8))
        .send()
        .await;
    let v: Value = match envoi {
        Ok(r) => r.json().await.unwrap_or_default(),
        Err(e) => {
            eprintln!("Turnstile injoignable : {}", e.without_url());
            return false;
        }
    };
    // une clé secrète fausse refuserait tout le monde : à voir dans le journal
    if v["error-codes"].as_array().is_some_and(|l| l.iter().any(|e| e == "invalid-input-secret" || e == "missing-input-secret")) {
        eprintln!("Turnstile : TURNSTILE_SECRET_KEY refusée par Cloudflare");
    }
    let hote = etat.config.url.split("://").nth(1).unwrap_or("").split([':', '/']).next().unwrap_or("");
    accepte(&v, hote, action, etat.config.dev)
}

/// Avant une action du compte (jeton anti-CSRF déjà vérifié). `None` : captcha réussi, l'action
/// peut se faire. Sinon la page de vérification, qui renvoie le même formulaire à `vers`.
pub async fn exiger(etat: &Etat, fr: bool, s: &Connecte, reponse: Option<&str>, vers: &str, champs: &[(&str, &str)]) -> Option<Response> {
    if verifier(etat, reponse, VERIFICATION).await {
        return None;
    }
    let msg = reponse.and_then(|_| message(fr, "captcha"));
    let mut res = gabarit(
        fr,
        t(fr, "Vérification", "Check"),
        html! {
            (marque(t(fr, "Une petite vérification avant de continuer.", "One quick check before you continue.")))
            (bandeau(msg))
            form.lg-form.a-verifier method="post" action=(vers) {
                input type="hidden" name="csrf" value=(s.csrf);
                @for (nom, valeur) in champs { input type="hidden" name=(nom) value=(valeur); }
                (widget(&etat.config, fr, VERIFICATION))
                button.bouton type="submit" { span { (t(fr, "Continuer", "Continue")) } (icone::fleche()) }
                a.bouton.secondaire href="/" { (t(fr, "Annuler", "Cancel")) }
            }
        },
    );
    res.extensions_mut().insert(AvecCaptcha);
    Some(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reponse_de_cloudflare() {
        let bonne = json!({ "success": true, "hostname": "id.mistly.cc", "action": "login" });
        assert!(accepte(&bonne, "id.mistly.cc", "login", false));
        // une réponse obtenue pour une autre action, ou sur un autre site
        assert!(!accepte(&bonne, "id.mistly.cc", "account", false));
        assert!(!accepte(&bonne, "evil.example", "login", false));
        // les clés d'essai : en local seulement
        let essai = json!({ "success": true, "hostname": "example.com" });
        assert!(accepte(&essai, "127.0.0.1", "login", true));
        assert!(!accepte(&essai, "id.mistly.cc", "login", false));
        for refus in [json!({ "success": false }), json!({}), Value::Null] {
            assert!(!accepte(&refus, "id.mistly.cc", "login", true));
        }
    }
}
