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
//! Connexion chez Google et Discord (OAuth 2.0, code d'autorisation + PKCE).
//!
//! On ne demande que le strict nécessaire :
//! - Google : `openid` seul. L'identifiant (`sub`) vient du jeton d'identité reçu directement de
//!   Google en TLS (OpenID Connect Core 3.1.3.7 : la signature peut alors être remplacée par la
//!   vérification TLS), dont on vérifie l'émetteur, l'audience, l'expiration et le `nonce`. Ni
//!   email, ni nom, ni photo.
//! - Discord : `identify` seul : l'id et le pseudo. Le jeton Discord est révoqué aussitôt.
//!
//! Aucun jeton de Google ou Discord n'est gardé.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use std::time::Duration;

use crate::config::Config;
use crate::outils::{encoder, formulaire, maintenant, nettoyer};
use crate::stockage::Fournisseur;

pub struct Identite {
    pub id: String,
    pub nom: String,
}

pub fn retour(config: &Config, f: Fournisseur) -> String {
    format!("{}/login/{}/callback", config.url, f.code())
}

/// Défi PKCE (S256) d'un vérificateur.
pub fn defi(verifieur: &str) -> String {
    URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifieur.as_bytes()))
}

pub fn actif(config: &Config, f: Fournisseur) -> bool {
    match f {
        Fournisseur::Google => config.google.is_some(),
        Fournisseur::Discord => config.discord.is_some(),
    }
}

pub fn url_autorisation(config: &Config, f: Fournisseur, etat: &str, verifieur: &str, nonce: &str) -> Option<String> {
    let retour = encoder(&retour(config, f));
    let defi = defi(verifieur);
    match f {
        Fournisseur::Google => {
            let g = config.google.as_ref()?;
            Some(format!(
                "https://accounts.google.com/o/oauth2/v2/auth?response_type=code&scope=openid&prompt=select_account\
                 &client_id={}&redirect_uri={retour}&state={etat}&nonce={nonce}&code_challenge={defi}&code_challenge_method=S256",
                encoder(&g.client_id)
            ))
        }
        Fournisseur::Discord => {
            let d = config.discord.as_ref()?;
            Some(format!(
                "https://discord.com/oauth2/authorize?response_type=code&scope=identify&prompt=consent\
                 &client_id={}&redirect_uri={retour}&state={etat}&code_challenge={defi}&code_challenge_method=S256",
                encoder(&d.client_id)
            ))
        }
    }
}

/// Le refus de Google ou Discord, pour le journal : le statut et le code d'erreur OAuth
/// (`invalid_client` : identifiant ou secret de l'application faux ; `invalid_grant` : code
/// expiré ou adresse de retour différente). Seulement ce code, choisi dans une liste : jamais
/// le reste de la réponse.
async fn refus(qui: &str, r: reqwest::Response) -> String {
    let statut = r.status();
    let corps: Value = r.json().await.unwrap_or_default();
    let code = corps["error"].as_str().filter(|c| CODES.contains(c)).unwrap_or("?");
    let aide = match code {
        "invalid_client" => " : identifiant ou secret de l'application faux (variables *_CLIENT_ID et *_CLIENT_SECRET)",
        "invalid_grant" => " : code expiré, déjà utilisé, ou adresse de retour différente de celle de l'application",
        _ => "",
    };
    format!("{qui} : {statut} {code}{aide}")
}

const CODES: [&str; 6] = ["invalid_request", "invalid_client", "invalid_grant", "unauthorized_client", "unsupported_grant_type", "invalid_scope"];

/// Échange le code de Google ou Discord contre l'identité du joueur.
pub async fn identite(config: &Config, http: &reqwest::Client, f: Fournisseur, code: &str, verifieur: &str, nonce: &str) -> Result<Identite, String> {
    if code.is_empty() || code.len() > 512 {
        return Err("code invalide".into());
    }
    let retour = retour(config, f);
    match f {
        Fournisseur::Google => {
            let g = config.google.as_ref().ok_or("Google non configuré")?;
            let r = http
                .post("https://oauth2.googleapis.com/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(formulaire(&[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("client_id", &g.client_id),
                    ("client_secret", &g.secret),
                    ("redirect_uri", &retour),
                    ("code_verifier", verifieur),
                ]))
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .map_err(|e| format!("Google injoignable : {}", e.without_url()))?;
            if !r.status().is_success() {
                return Err(refus("Google", r).await);
            }
            let v: Value = r.json().await.map_err(|_| "Google : réponse illisible")?;
            let jeton = v["id_token"].as_str().ok_or("Google : pas de jeton d'identité")?;
            let r = revendications_google(jeton, &g.client_id, nonce, maintenant())?;
            Ok(Identite { id: r, nom: String::new() })
        }
        Fournisseur::Discord => {
            let d = config.discord.as_ref().ok_or("Discord non configuré")?;
            let r = http
                .post("https://discord.com/api/oauth2/token")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(formulaire(&[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("client_id", &d.client_id),
                    ("client_secret", &d.secret),
                    ("redirect_uri", &retour),
                    ("code_verifier", verifieur),
                ]))
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .map_err(|e| format!("Discord injoignable : {}", e.without_url()))?;
            if !r.status().is_success() {
                return Err(refus("Discord", r).await);
            }
            let v: Value = r.json().await.map_err(|_| "Discord : réponse illisible")?;
            let jeton = v["access_token"].as_str().ok_or("Discord : pas de jeton")?.to_string();
            let moi = http.get("https://discord.com/api/users/@me").bearer_auth(&jeton).timeout(Duration::from_secs(10)).send().await;
            // plus utile : révoqué tout de suite
            let _ = http
                .post("https://discord.com/api/oauth2/token/revoke")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(formulaire(&[("token", &jeton), ("client_id", &d.client_id), ("client_secret", &d.secret)]))
                .timeout(Duration::from_secs(10))
                .send()
                .await;
            let moi: Value = match moi {
                Ok(r) if r.status().is_success() => r.json().await.map_err(|_| "Discord : profil illisible")?,
                _ => return Err("Discord : profil indisponible".into()),
            };
            let id = moi["id"].as_str().filter(|i| (1..=25).contains(&i.len()) && i.bytes().all(|b| b.is_ascii_digit())).ok_or("Discord : id invalide")?;
            let nom = moi["global_name"].as_str().or(moi["username"].as_str()).unwrap_or("");
            Ok(Identite { id: id.to_string(), nom: nettoyer(nom, 32) })
        }
    }
}

/// Le `sub` d'un jeton d'identité Google reçu directement du point de jeton de Google (TLS).
fn revendications_google(jeton: &str, client_id: &str, nonce: &str, t: u64) -> Result<String, String> {
    let corps = jeton.split('.').nth(1).ok_or("Google : jeton d'identité mal formé")?;
    let v: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(corps).map_err(|_| "Google : jeton illisible")?).map_err(|_| "Google : jeton illisible")?;
    let iss = v["iss"].as_str().unwrap_or("");
    if iss != "https://accounts.google.com" && iss != "accounts.google.com" {
        return Err("Google : émetteur inattendu".into());
    }
    let aud_ok = match &v["aud"] {
        Value::String(a) => a == client_id,
        Value::Array(l) => l.iter().any(|a| a.as_str() == Some(client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err("Google : audience inattendue".into());
    }
    if v["exp"].as_u64().is_none_or(|e| e <= t) {
        return Err("Google : jeton expiré".into());
    }
    if !crate::outils::egal(v["nonce"].as_str().unwrap_or(""), nonce) {
        return Err("Google : nonce inattendu".into());
    }
    let sub = v["sub"].as_str().filter(|s| (1..=255).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())).ok_or("Google : sub invalide")?;
    Ok(sub.to_string())
}

/// Ce pseudo est-il celui d'un compte Minecraft premium ? `Some(true)` : oui (refusé comme pseudo
/// hors ligne : personne ne prend le nom d'un vrai joueur), `None` : Mojang ne répond pas.
pub async fn pseudo_premium(http: &reqwest::Client, pseudo: &str) -> Option<bool> {
    for url in [format!("https://api.mojang.com/users/profiles/minecraft/{pseudo}"), format!("https://api.minecraftservices.com/minecraft/profile/lookup/name/{pseudo}")] {
        match http.get(url).timeout(Duration::from_secs(8)).send().await {
            Ok(r) if r.status().is_success() && r.status() != reqwest::StatusCode::NO_CONTENT => {
                return Some(true);
            }
            Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND || r.status() == reqwest::StatusCode::NO_CONTENT => {
                return Some(false);
            }
            _ => continue,
        }
    }
    None
}

/// Mojang confirme-t-il que `pseudo` vient de rejoindre le « serveur » `defi` ? Rend le pseudo
/// exact et l'UUID avec tirets du compte premium. `Err` : Mojang injoignable.
pub async fn a_rejoint(http: &reqwest::Client, pseudo: &str, defi: &str) -> Result<Option<(String, String)>, ()> {
    let url = format!("https://sessionserver.mojang.com/session/minecraft/hasJoined?username={}&serverId={}", encoder(pseudo), encoder(defi));
    let r = http.get(url).timeout(Duration::from_secs(8)).send().await.map_err(|_| ())?;
    if r.status() == reqwest::StatusCode::NO_CONTENT || r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(());
    }
    let v: Value = r.json().await.map_err(|_| ())?;
    let nom = v["name"].as_str().filter(|n| crate::outils::pseudo_valide(n));
    let id = v["id"].as_str().filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok(match (nom, id) {
        (Some(n), Some(i)) => {
            let i = i.to_ascii_lowercase();
            Some((n.to_string(), format!("{}-{}-{}-{}-{}", &i[..8], &i[8..12], &i[12..16], &i[16..20], &i[20..])))
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jeton(v: serde_json::Value) -> String {
        format!("e30.{}.sig", URL_SAFE_NO_PAD.encode(v.to_string()))
    }

    #[test]
    fn jeton_google_verifie() {
        let ok = jeton(serde_json::json!({ "iss": "https://accounts.google.com", "aud": "cid", "exp": 200, "nonce": "n", "sub": "1234" }));
        assert_eq!(revendications_google(&ok, "cid", "n", 100).unwrap(), "1234");
        assert!(revendications_google(&ok, "autre", "n", 100).is_err());
        assert!(revendications_google(&ok, "cid", "x", 100).is_err());
        assert!(revendications_google(&ok, "cid", "n", 300).is_err());
        let faux = jeton(serde_json::json!({ "iss": "https://evil.example", "aud": "cid", "exp": 200, "nonce": "n", "sub": "1" }));
        assert!(revendications_google(&faux, "cid", "n", 100).is_err());
    }

    #[test]
    fn defi_pkce() {
        // exemple de la RFC 7636
        assert_eq!(defi("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
