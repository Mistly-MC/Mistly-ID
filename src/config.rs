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
//! Réglages, lus dans les variables d'environnement au démarrage. Les secrets ne sont jamais
//! affichés ni écrits dans les logs (pas de `Debug`).

use std::path::PathBuf;

pub struct Fournisseur {
    pub client_id: String,
    pub secret: String,
}

/// Les clés du captcha Cloudflare Turnstile.
pub struct Turnstile {
    /// publique, écrite dans la page
    pub cle_site: String,
    pub secret: String,
}

pub struct Config {
    pub port: u16,
    /// Adresse publique, sans `/` final (`https://id.mistly.cc`) : émetteur (`iss`) des jetons,
    /// origine exigée des formulaires, adresses de retour de Google et Discord.
    pub url: String,
    pub dossier: PathBuf,
    /// Le site Mistly (`https://mistly.cc`) : skins et cosmétiques des comptes Minecraft.
    pub site: String,
    pub google: Option<Fournisseur>,
    pub discord: Option<Fournisseur>,
    /// Captcha de la connexion et des actions du compte (`captcha.rs`) ; None : pas de captcha.
    pub turnstile: Option<Turnstile>,
    /// Jeton de l'API d'administration (32 caractères ou plus), sinon pas d'administration.
    pub admin: Option<String>,
    /// Les propriétaires (`MISTID_ADMINS`, identifiants Mist ID séparés par des virgules) : toujours
    /// admins du tableau de bord, et les seuls à donner ou retirer ce rôle.
    pub admins: Vec<String>,
    /// Adresse du tableau de bord de l'équipe, sans `/` final (`https://a0.mistly.cc`) : la seule où
    /// il répond (voir `panel/mod.rs`).
    pub panel: String,
    /// Le chemin où il commence, sans `/` (`MISTID_PANEL_PATH`, `admin` par défaut). Jamais écrit
    /// dans le code, les logs ni une page publique : ce dépôt est public.
    pub chemin_panel: String,
    /// En local seulement : cookies sans `Secure` (http://localhost).
    pub dev: bool,
}

fn var(cle: &str) -> Option<String> {
    // sans espaces ni guillemets autour (collés par erreur dans l'interface de l'hébergeur)
    std::env::var(cle).ok().map(|v| v.trim().trim_matches(['"', '\'']).trim().to_string()).filter(|v| !v.is_empty())
}

fn fournisseur(prefixe: &str) -> Option<Fournisseur> {
    Some(Fournisseur { client_id: var(&format!("{prefixe}_CLIENT_ID"))?, secret: var(&format!("{prefixe}_CLIENT_SECRET"))? })
}

impl Config {
    pub fn depuis_env() -> Result<Self, String> {
        let dev = var("MISTID_DEV").as_deref() == Some("1");
        let url = var("MISTID_URL").unwrap_or_else(|| "https://id.mistly.cc".into()).trim_end_matches('/').to_string();
        if !dev && !url.starts_with("https://") {
            return Err("MISTID_URL doit commencer par https:// (MISTID_DEV=1 pour un essai en local)".into());
        }
        let site = var("MISTID_SITE").unwrap_or_else(|| "https://mistly.cc".into()).trim_end_matches('/').to_string();
        if !dev && !site.starts_with("https://") {
            return Err("MISTID_SITE doit commencer par https://".into());
        }
        let panel = var("MISTID_PANEL_URL").unwrap_or_else(|| "https://a0.mistly.cc".into()).trim_end_matches('/').to_ascii_lowercase();
        if (!dev && !panel.starts_with("https://")) || panel == url.to_ascii_lowercase() {
            return Err("MISTID_PANEL_URL doit commencer par https:// et n'être pas MISTID_URL".into());
        }
        let chemin_panel = match var("MISTID_PANEL_PATH").map(|c| c.trim_matches('/').to_string()) {
            None => "admin".to_string(),
            Some(c) if (6..=64).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') => c,
            Some(_) => return Err("MISTID_PANEL_PATH : 6 à 64 lettres, chiffres, - ou _".into()),
        };
        let admin = var("MISTID_ADMIN_TOKEN");
        if admin.as_ref().is_some_and(|a| a.len() < 32) {
            return Err("MISTID_ADMIN_TOKEN doit faire au moins 32 caractères".into());
        }
        let turnstile = match (var("TURNSTILE_SITE_KEY"), var("TURNSTILE_SECRET_KEY")) {
            (Some(cle_site), Some(secret)) => Some(Turnstile { cle_site, secret }),
            (None, None) => None,
            // une seule des deux : le captcha serait absent ou refuserait tout le monde
            _ => return Err("TURNSTILE_SITE_KEY et TURNSTILE_SECRET_KEY vont ensemble".into()),
        };
        Ok(Self {
            port: var("PORT").and_then(|p| p.parse().ok()).unwrap_or(3100),
            url,
            dossier: PathBuf::from(var("MISTID_DATA_DIR").unwrap_or_else(|| "data".into())),
            site,
            google: fournisseur("GOOGLE"),
            discord: fournisseur("DISCORD"),
            turnstile,
            admin,
            admins: var("MISTID_ADMINS")
                .map(|v| v.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect())
                .unwrap_or_default(),
            panel,
            chemin_panel,
            dev,
        })
    }

    /// Attributs communs des cookies : `__Host-` exige `Secure`, `Path=/` et aucun `Domain` :
    /// le cookie ne peut être ni posé ni lu par un autre sous-domaine de mistly.cc.
    pub fn cookie(&self, nom: &str, valeur: &str, max_age: u64) -> String {
        if self.dev {
            format!("{nom}={valeur}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax")
        } else {
            format!("__Host-{nom}={valeur}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax")
        }
    }

    pub fn nom_cookie(&self, nom: &str) -> String {
        if self.dev { nom.to_string() } else { format!("__Host-{nom}") }
    }
}
