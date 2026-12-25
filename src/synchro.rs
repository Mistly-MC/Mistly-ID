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
//! Synchronisation du launcher : ses réglages et ses profils gardés dans le Mist ID, pour les
//! retrouver sur un autre PC ou après une réinstallation, et en régler quelques-uns depuis le panel.
//!
//! - `GET /api/sync` (jeton d'accès) : `{ enabled, updated, device, data, telemetry, telemetry_at }`.
//! - `PUT /api/sync { data?, device?, telemetry? }` : `data` gardé si la synchronisation est activée
//!   (40 Kio au plus) ; `telemetry` (statistiques anonymes) toujours, c'est un choix du compte.
//! - Panel : `POST /account/sync`, `/account/telemetry`, `/account/launcher`.

use axum::Form;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::Etat;
use crate::debit::Sorte;
use crate::oauth::{erreur_oauth, porteur};
use crate::outils::{adresse, redirection};
use crate::pages::{formulaire_ok, francais, refuse};
use crate::stockage::MAX_SYNCHRO;

/// Langues du launcher (`crates/misty-core/lang`), avec leur nom.
pub const LANGUES: [(&str, &str); 15] = [
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("de", "Deutsch"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("id", "Bahasa Indonesia"),
    ("ko", "한국어"),
    ("zh", "中文"),
    ("ja", "日本語"),
];

/// Le drapeau d'une langue, le même que dans le launcher (`/assets/drapeau-fr.png`, liste fermée).
pub fn drapeau(langue: &str) -> Option<&'static [u8]> {
    Some(match langue {
        "en" => include_bytes!("../public/drapeaux/us.png"),
        "fr" => include_bytes!("../public/drapeaux/fr.png"),
        "es" => include_bytes!("../public/drapeaux/es.png"),
        "it" => include_bytes!("../public/drapeaux/it.png"),
        "pt" => include_bytes!("../public/drapeaux/pt.png"),
        "de" => include_bytes!("../public/drapeaux/de.png"),
        "nl" => include_bytes!("../public/drapeaux/nl.png"),
        "pl" => include_bytes!("../public/drapeaux/pl.png"),
        "tr" => include_bytes!("../public/drapeaux/tr.png"),
        "ru" => include_bytes!("../public/drapeaux/ru.png"),
        "uk" => include_bytes!("../public/drapeaux/ua.png"),
        "id" => include_bytes!("../public/drapeaux/id.png"),
        "ko" => include_bytes!("../public/drapeaux/kr.png"),
        "zh" => include_bytes!("../public/drapeaux/cn.png"),
        "ja" => include_bytes!("../public/drapeaux/jp.png"),
        _ => return None,
    })
}

/// `GET /api/sync`
pub async fn lire(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, _)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let s = if c.synchro {
        etat.stockage.lire_synchro(&c.id)
    } else {
        None
    };
    Json(json!({
        "enabled": c.synchro,
        "updated": s.as_ref().map_or(0, |s| s.maj),
        "device": s.as_ref().map(|s| s.appareil.as_str()),
        "data": s.as_ref().map(|s| &s.donnees),
        "telemetry": c.telemetrie,
        "telemetry_at": c.telemetrie_at,
        "launcher": c.launcher.as_ref().map(|l| json!({ "version": l.version, "os": l.systeme })),
    }))
    .into_response()
}

/// `PUT /api/sync`
pub async fn envoyer(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Json(corps): Json<Value>,
) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, _)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    let refus = |statut: StatusCode, e: &str| (statut, Json(json!({ "error": e }))).into_response();
    let mut reponse = json!({ "enabled": c.synchro, "telemetry_at": c.telemetrie_at });
    if let Some(v) = corps["telemetry"].as_bool()
        && c.telemetrie != Some(v)
    {
        reponse["telemetry_at"] = json!(etat.stockage.regler_telemetrie(&c.id, v));
    }
    // la version du launcher, affichée sur la page du compte
    if let (Some(version), Some(systeme)) = (corps["launcher"]["version"].as_str(), corps["launcher"]["os"].as_str()) {
        if !crate::stockage::version_valide(version) || !matches!(systeme, "Windows" | "Linux") {
            return refus(StatusCode::BAD_REQUEST, "invalid");
        }
        etat.stockage.noter_launcher(&c.id, version, systeme);
    }
    if let Some(donnees) = corps.get("data").filter(|d| !d.is_null())
        && c.synchro
    {
        if !donnees.is_object() {
            return refus(StatusCode::BAD_REQUEST, "invalid");
        }
        if serde_json::to_vec(donnees).map_or(usize::MAX, |v| v.len()) > MAX_SYNCHRO {
            return refus(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
        }
        match etat.stockage.ecrire_synchro(
            &c.id,
            donnees.clone(),
            corps["device"].as_str().unwrap_or(""),
        ) {
            Some(maj) => reponse["updated"] = json!(maj),
            None => return refus(StatusCode::BAD_REQUEST, "invalid"),
        }
    }
    Json(reponse).into_response()
}

#[derive(Deserialize)]
pub struct Choix {
    csrf: String,
    #[serde(default)]
    valeur: String,
    #[serde(default)]
    cle: String,
}

/// Panel : active ou coupe la synchronisation (`valeur` = `1` ou `0`).
pub async fn regler(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Choix>,
) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    let actif = f.valeur == "1";
    etat.stockage.regler_synchro(&s.compte.id, actif);
    redirection(if actif {
        "/?msg=sync_on"
    } else {
        "/?msg=sync_off"
    })
}

#[derive(Deserialize)]
pub struct Jeton {
    csrf: String,
}

/// Panel : « Synchroniser ». Le launcher qui attend (`/api/sync/wait`) se synchronise tout de
/// suite ; la page se recharge jusqu'à ce qu'il ait fini (`/?sync=<date>`).
pub async fn demander(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Form(f): Form<Jeton>) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    if !s.compte.synchro {
        return redirection("/");
    }
    let t = etat.appels.demander(&s.compte.id);
    redirection(&format!("/?sync={t}"))
}

/// `GET /api/sync/wait` (launcher) : reste ouverte jusqu'à une demande « Synchroniser » du
/// joueur, au plus 45 s. `{ "sync": true }` : se synchroniser puis revenir attendre.
pub async fn attendre(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if !etat.debit.compter(Sorte::Jeton, &adresse(&entetes)) {
        return erreur_oauth(StatusCode::TOO_MANY_REQUESTS, "slow_down");
    }
    let Some((c, client)) = porteur(&etat, &entetes) else {
        return erreur_oauth(StatusCode::UNAUTHORIZED, "invalid_token");
    };
    if client != "mistly-launcher" {
        return erreur_oauth(StatusCode::FORBIDDEN, "insufficient_scope");
    }
    let oui = etat.appels.attendre(&c.id, crate::appels::ATTENTE).await;
    Json(json!({ "sync": oui })).into_response()
}

/// Panel : statistiques anonymes du launcher (`valeur` = `1` ou `0`).
pub async fn telemetrie(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Choix>,
) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    etat.stockage
        .regler_telemetrie(&s.compte.id, f.valeur == "1");
    redirection("/?msg=saved")
}

/// La valeur d'un réglage du launcher modifiable depuis le panel, vérifiée.
fn valeur_launcher(cle: &str, valeur: &str) -> Option<Value> {
    match cle {
        "langue" => LANGUES
            .iter()
            .any(|(c, _)| *c == valeur)
            .then(|| json!(valeur)),
        "theme" => valeur
            .parse::<i64>()
            .ok()
            .filter(|t| (0..=2).contains(t))
            .map(|t| json!(t)),
        _ => None,
    }
}

/// Panel : langue ou thème du launcher, appliqué à sa prochaine synchronisation.
pub async fn launcher(
    State(etat): State<Arc<Etat>>,
    entetes: HeaderMap,
    Form(f): Form<Choix>,
) -> Response {
    let Some(s) = formulaire_ok(&etat, &entetes, &f.csrf) else {
        return refuse(francais(&entetes));
    };
    let Some(v) = valeur_launcher(&f.cle, &f.valeur) else {
        return redirection("/");
    };
    if !s.compte.synchro || !etat.stockage.regler_launcher(&s.compte.id, &f.cle, v) {
        return redirection("/?msg=sync_none");
    }
    redirection("/?msg=saved")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglages_du_panel_verifies() {
        assert_eq!(valeur_launcher("langue", "fr"), Some(json!("fr")));
        assert_eq!(valeur_launcher("langue", "../x"), None);
        assert!(LANGUES.iter().all(|(l, _)| drapeau(l).is_some()) && drapeau("xx").is_none());
        assert_eq!(valeur_launcher("theme", "2"), Some(json!(2)));
        assert_eq!(valeur_launcher("theme", "9"), None);
        assert_eq!(valeur_launcher("ram_mo", "4096"), None);
    }
}
