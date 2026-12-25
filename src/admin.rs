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
//! API d'administration (équipe Mistly), avec `Authorization: Bearer <MISTID_ADMIN_TOKEN>`.
//! Sans `MISTID_ADMIN_TOKEN`, elle répond 404. Après 5 essais ratés en une heure, une adresse
//! n'est plus écoutée pendant l'heure.
//!
//! - `GET /admin/api/account?id=…` ou `?minecraft=<pseudo>` : un compte
//! - `POST /admin/api/ban { "id" | "minecraft", "reason" }` : bannit (connexions fermées, jetons
//!   révoqués ; ses comptes Google et Discord ne peuvent plus créer de Mist ID)
//! - `POST /admin/api/unban { "id" }`
//! - `GET /admin/api/stats` : nombre de comptes

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::Etat;
use crate::debit::Sorte;
use crate::outils::{adresse, egal, empreinte, nettoyer};
use crate::stockage::Compte;

fn autorise(etat: &Etat, entetes: &HeaderMap) -> Result<(), Response> {
    let Some(attendu) = &etat.config.admin else { return Err(StatusCode::NOT_FOUND.into_response()) };
    let ip = adresse(entetes);
    if etat.debit.bloque(Sorte::EchecAdmin, &ip) {
        return Err(StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    let donne = entetes.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    // empreintes comparées : même longueur, temps constant
    if egal(&empreinte(donne), &empreinte(attendu)) {
        Ok(())
    } else {
        etat.debit.compter(Sorte::EchecAdmin, &ip);
        eprintln!("Admin : essai refusé");
        Err(StatusCode::UNAUTHORIZED.into_response())
    }
}

fn vue(c: &Compte, etat: &Etat) -> Value {
    json!({
        "id": c.id,
        "name": c.nom,
        "created": c.cree,
        "google": c.google.is_some(),
        "discord": c.discord,
        "minecraft": c.pseudos,
        "banned": c.banni.as_ref().map(|b| json!({ "reason": b.raison, "date": b.date })),
        "launchers": etat.stockage.connexions_actives(&c.id),
    })
}

#[derive(Deserialize)]
pub struct Recherche {
    id: Option<String>,
    minecraft: Option<String>,
}

fn trouver(etat: &Etat, id: Option<&str>, minecraft: Option<&str>) -> Option<Compte> {
    match (id, minecraft) {
        (Some(id), _) => etat.stockage.compte(id),
        (None, Some(p)) => etat.stockage.par_pseudo(p),
        _ => None,
    }
}

pub async fn compte(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Query(q): Query<Recherche>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    match trouver(&etat, q.id.as_deref(), q.minecraft.as_deref()) {
        Some(c) => Json(vue(&c, &etat)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn bannir(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    let Some(c) = trouver(&etat, corps["id"].as_str(), corps["minecraft"].as_str()) else { return StatusCode::NOT_FOUND.into_response() };
    let raison = nettoyer(corps["reason"].as_str().unwrap_or(""), 200);
    let _ = etat.stockage.bannir(&c.id, &raison);
    eprintln!("Admin : Mist ID {} banni", c.id);
    Json(json!({ "banned": c.id })).into_response()
}

pub async fn debannir(State(etat): State<Arc<Etat>>, entetes: HeaderMap, Json(corps): Json<Value>) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    let Some(c) = trouver(&etat, corps["id"].as_str(), corps["minecraft"].as_str()) else { return StatusCode::NOT_FOUND.into_response() };
    let _ = etat.stockage.debannir(&c.id);
    eprintln!("Admin : Mist ID {} débanni", c.id);
    Json(json!({ "unbanned": c.id })).into_response()
}

pub async fn stats(State(etat): State<Arc<Etat>>, entetes: HeaderMap) -> Response {
    if let Err(r) = autorise(&etat, &entetes) {
        return r;
    }
    Json(json!({ "accounts": etat.stockage.nombre() })).into_response()
}

// ───────────── Rôle admin ─────────────

/// Un propriétaire (`MISTID_ADMINS`) : admin quoi qu'il arrive, et le seul à donner ce rôle.
pub fn proprietaire(etat: &Etat, id: &str) -> bool {
    etat.config.admins.iter().any(|a| egal(a, id))
}

/// Ce compte ouvre-t-il le tableau de bord (avec le mot de passe de l'équipe) ?
pub fn est_admin(etat: &Etat, c: &Compte) -> bool {
    c.banni.is_none() && (c.admin || proprietaire(etat, &c.id))
}
