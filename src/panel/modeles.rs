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
//! Ce que mistly.cc envoie pour chaque page (mêmes champs que `src/admin.rs` de Mistly-Web).
//!
//! Tout champ absent prend sa valeur par défaut : le site et le tableau de bord se déploient l'un
//! sans l'autre. Les listes de choix (statuts, règles, projets) viennent du site avec leurs noms :
//! en ajouter un là-bas ne demande rien ici.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

/// Un choix d'une liste : son code et son nom affiché.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Choix {
    pub code: String,
    pub nom: String,
}

/// Le nom d'un code (le code lui-même s'il est inconnu).
pub fn nom<'a>(liste: &'a [Choix], code: &'a str) -> &'a str {
    liste.iter().find(|c| c.code == code).map_or(code, |c| &c.nom)
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Fiche {
    pub name: Option<String>,
    pub first_seen: Option<u64>,
    pub last_seen: Option<u64>,
    pub logins: u64,
    pub granted: BTreeSet<String>,
    pub revoked: BTreeSet<String>,
    pub banned: bool,
    pub staff: bool,
    pub note: String,
    pub outfit: Option<Value>,
}

/// Une ligne du journal.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Entree {
    pub at: u64,
    pub text: String,
    pub ip: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Cosmetique {
    pub id: String,
    pub nom: String,
    /// `dos`, `tete`, `ailes` ou `familier`
    pub place: String,
    pub regle_par_defaut: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Chiffres {
    pub launchers: usize,
    pub en_partie: usize,
    pub record: usize,
    pub identifies: usize,
    pub client: usize,
    pub joueurs: usize,
    pub nouveaux_24h: usize,
    pub nouveaux_7j: usize,
    pub actifs_24h: usize,
    pub bannis: usize,
    pub version: Option<String>,
}

/// Un joueur en ligne.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Ligne {
    pub uuid: String,
    pub nom: Option<String>,
    pub cosmetique: String,
    pub chapeau: String,
    pub depuis: u64,
    pub note: bool,
    /// Seulement le launcher ouvert (pas en jeu) : la page ouverte.
    pub launcher: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Jour {
    pub pic: usize,
    pub pic_jeu: usize,
    pub vus: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Accueil {
    pub chiffres: Chiffres,
    pub en_ligne: Vec<Ligne>,
    pub historique: Vec<(String, Jour)>,
    pub telemetrie: Option<Value>,
    pub journal: Vec<Entree>,
    pub catalogue: Vec<Choix>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LigneJoueur {
    pub uuid: String,
    pub fiche: Fiche,
    pub en_ligne: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Joueurs {
    pub q: String,
    pub filtre: String,
    pub lignes: Vec<LigneJoueur>,
    pub total: usize,
    pub page: usize,
    pub pages: usize,
    pub catalogue: Vec<Choix>,
    /// Comptes affichés : `cracked`, `premium`, ou tous
    pub comptes: String,
    pub grille: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EtatCosmetique {
    pub c: Cosmetique,
    pub regle: String,
    pub donne: bool,
    pub retire: bool,
    pub permis: bool,
    pub porte: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Joueur {
    pub uuid: String,
    pub fiche: Fiche,
    /// Secondes depuis le début de la session de jeu
    pub en_ligne: Option<u64>,
    pub cosmetiques: Vec<EtatCosmetique>,
    pub early_avant: Option<u64>,
    pub journal: Vec<Entree>,
    pub regles: Vec<Choix>,
    pub max_note: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RegleCosmetique {
    pub c: Cosmetique,
    pub regle: String,
    pub donnes: usize,
    pub retires: usize,
    pub portes: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Early {
    pub date: Option<String>,
    pub depuis_la_base: bool,
    pub eligibles: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Cosmetiques {
    pub lignes: Vec<RegleCosmetique>,
    pub early: Early,
    pub regles: Vec<Choix>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Article {
    pub cle: String,
    pub nom: String,
    pub categorie: String,
    pub statut_defaut: String,
    pub prix: String,
    pub statut: Option<String>,
    pub nouveau: bool,
    pub populaire: bool,
    pub cache: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Boutique {
    pub lignes: Vec<Article>,
    pub statuts: Vec<Choix>,
}

/// L'état des données GitHub du site.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Sante {
    pub versions: usize,
    pub derniere: Option<String>,
    pub echecs: u32,
    pub depuis: Option<u64>,
    pub erreur: Option<String>,
    pub jeton: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Diag {
    pub launchers: usize,
    pub en_partie: usize,
    pub client: usize,
    pub fiches: usize,
    pub dossier: Option<String>,
    /// (fichier ou dossier, rôle, taille en octets s'il existe)
    pub fichiers: Vec<(String, String, Option<u64>)>,
    /// (nom, dépôt, état)
    pub github: Vec<(String, String, Sante)>,
    pub contributeurs: bool,
    /// (jours de télémétrie sur le disque, rapports gardés, lecture par jeton possible)
    pub telemetrie: (usize, usize, bool),
    /// (variable, réglée, rôle)
    pub reglages: Vec<(String, bool, String)>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Tache {
    pub id: u64,
    pub projet: String,
    pub texte: String,
    pub cree: u64,
    pub fait: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Todo {
    pub taches: Vec<Tache>,
    pub projets: Vec<Choix>,
    pub max_texte: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UnAvis {
    pub id: u64,
    pub uuid: Option<String>,
    pub note: u8,
    pub texte: String,
    pub version: String,
    pub langue: String,
    pub date: u64,
    pub envois: u32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Avis {
    pub avis: Vec<UnAvis>,
    pub noms: Vec<Option<String>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Filtres {
    pub reason: Option<String>,
    pub triage: Option<String>,
    pub cause: Option<String>,
    /// (filtre, valeur, nombre de rapports)
    pub comptes: Vec<(String, String, usize)>,
    pub total: usize,
}

impl Filtres {
    /// L'adresse de la liste avec un filtre changé (None : retiré), les autres gardés.
    pub fn lien(&self, filtre: &str, valeur: Option<&str>) -> String {
        let p: Vec<String> = [("reason", &self.reason), ("triage", &self.triage), ("cause", &self.cause)]
            .into_iter()
            .filter_map(|(nom, v)| Some(format!("{nom}={}", crate::outils::encoder(if nom == filtre { valeur? } else { v.as_deref()? }))))
            .collect();
        if p.is_empty() { "/admin/reports".to_string() } else { format!("/admin/reports?{}", p.join("&")) }
    }

    pub fn compte(&self, filtre: &str, valeur: &str) -> usize {
        self.comptes.iter().find(|(f, v, _)| f == filtre && v == valeur).map_or(0, |c| c.2)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Rapports {
    pub recents: Vec<Value>,
    pub detail: Option<Value>,
    pub filtres: Filtres,
    pub causes: Vec<Choix>,
    pub tris: Vec<Choix>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Auteur {
    pub id: String,
    pub nom: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Bug {
    pub id: u64,
    pub titre: String,
    pub description: String,
    pub categorie: String,
    pub version: Option<String>,
    pub statut: String,
    pub auteur: Auteur,
    pub images: Vec<String>,
    pub cree: u64,
    pub maj: u64,
    pub masque: bool,
    pub reponse: Option<String>,
    pub issue: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Banni {
    pub nom: String,
    pub raison: String,
    pub quand: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Bugs {
    pub liste: Vec<Bug>,
    pub statut: Option<String>,
    pub bannis: Vec<(String, Banni)>,
    pub actif: bool,
    pub statuts: Vec<Choix>,
    pub categories: Vec<Choix>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UnBug {
    pub bug: Bug,
    pub banni: bool,
    pub statuts: Vec<Choix>,
    pub categories: Vec<Choix>,
    pub max_reponse: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Journal {
    pub log: Vec<Entree>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Base {
    pub json: String,
    pub joueurs: usize,
    pub journal: usize,
    pub dossier: Option<String>,
    pub catalogue: Vec<Choix>,
}
