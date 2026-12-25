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
//! Les comptes et les jetons.
//!
//! Sur le disque (`MISTID_DATA_DIR`, droits 600, écriture atomique : fichier temporaire puis
//! renommage) :
//! - `comptes.json` : chaque Mist ID (identifiant aléatoire), son nom, les identifiants Google et
//!   Discord liés (le `sub` de Google, l'id de Discord : ni email, ni nom réel, ni jeton de ces
//!   services), ses pseudos Minecraft hors ligne, et un éventuel bannissement ;
//! - `bannis.json` : les empreintes SHA-256 des identifiants Google et Discord des comptes bannis,
//!   gardées même si le compte est supprimé (on ne revient pas en recréant un compte) ;
//! - `jetons.json` : les jetons de rafraîchissement du launcher, **par leur empreinte SHA-256**
//!   seulement.
//!
//! En mémoire seulement (perdus au redémarrage, c'est voulu) : les sessions du site, les codes
//! d'autorisation (60 s, à usage unique) et les connexions en cours chez Google ou Discord. Eux
//! aussi ne sont gardés que par leur empreinte.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::outils::{aleatoire, empreinte, hex, maintenant, nettoyer, octets};

/// Pseudos Minecraft hors ligne par Mist ID.
pub const MAX_PSEUDOS: usize = 3;
/// Comptes Minecraft premium liés à un même Mist ID (vérifiés chez Mojang).
pub const MAX_PREMIUM: usize = 3;
/// Délai entre deux changements de nom d'utilisateur (le premier est libre).
pub const DELAI_UTILISATEUR: u64 = 7 * 24 * 3600;
/// Durée d'un défi de preuve Minecraft premium.
pub const DUREE_DEFI: u64 = 120;
/// Taille maximale des données synchronisées d'un compte (réglages et profils du launcher).
pub const MAX_SYNCHRO: usize = 40 * 1024;
/// Noms d'utilisateur que personne ne peut prendre (ils feraient croire à un compte officiel).
const RESERVES: [&str; 22] = [
    "admin",
    "administrator",
    "root",
    "system",
    "mistly",
    "misty",
    "mist",
    "mistid",
    "mistlyid",
    "support",
    "help",
    "staff",
    "team",
    "moderator",
    "mod",
    "official",
    "security",
    "owner",
    "brumora",
    "minecraft",
    "mojang",
    "microsoft",
];
/// Durée d'une session du site (absolue).
pub const DUREE_SESSION: u64 = 30 * 24 * 3600;
/// Durée d'un jeton de rafraîchissement, prolongée à chaque usage (il change à chaque fois).
pub const DUREE_RAFRAICHISSEMENT: u64 = 60 * 24 * 3600;
/// Durée d'un code d'autorisation.
pub const DUREE_CODE: u64 = 60;
/// Durée d'une connexion en cours chez Google ou Discord, ou d'une demande d'autorisation.
pub const DUREE_CONNEXION: u64 = 10 * 60;

const MAX_COMPTES: usize = 2_000_000;
const MAX_JETONS: usize = 1_000_000;
const MAX_JETONS_PAR_COMPTE: usize = 10;
const MAX_EN_MEMOIRE: usize = 200_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fournisseur {
    Google,
    Discord,
}

impl Fournisseur {
    pub fn code(self) -> &'static str {
        match self {
            Fournisseur::Google => "google",
            Fournisseur::Discord => "discord",
        }
    }

    pub fn depuis(code: &str) -> Option<Self> {
        match code {
            "google" => Some(Fournisseur::Google),
            "discord" => Some(Fournisseur::Discord),
            _ => None,
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Fournisseur::Google => "Google",
            Fournisseur::Discord => "Discord",
        }
    }

    pub const TOUS: [Fournisseur; 2] = [Fournisseur::Google, Fournisseur::Discord];
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ban {
    pub raison: String,
    pub date: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Compte {
    pub id: String,
    pub nom: String,
    pub cree: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord: Option<String>,
    #[serde(default)]
    pub pseudos: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banni: Option<Ban>,
    /// Nom d'utilisateur (`@nom`) : unique, en minuscules.
    #[serde(default)]
    pub utilisateur: String,
    /// Date du dernier changement de `utilisateur` (0 : jamais changé).
    #[serde(default)]
    pub utilisateur_change: u64,
    /// Comptes Minecraft premium, prouvés par le launcher (Mojang `hasJoined`).
    #[serde(default)]
    pub premium: Vec<Premium>,
    /// Introduction (premier passage sur id.mistly.cc) terminée ou passée.
    #[serde(default)]
    pub intro: bool,
    /// Synchronisation du launcher activée par le joueur.
    #[serde(default)]
    pub synchro: bool,
    /// Statistiques anonymes du launcher : None pas encore choisi.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetrie: Option<bool>,
    /// Date du dernier choix de `telemetrie` (le launcher garde le plus récent).
    #[serde(default)]
    pub telemetrie_at: u64,
    /// Le dernier Mistly Launcher qui s'est synchronisé : version, système, quand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<Launcher>,
    /// Dernière connexion à mistly.cc avec ce Mist ID (bug tracker), 0 : jamais.
    #[serde(default)]
    pub site_vu: u64,
    /// Rôle admin : ouvre le tableau de bord de l'équipe, donné par un propriétaire.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin: bool,
    /// Dernière connexion au tableau de bord de l'équipe (0 : jamais).
    #[serde(default, skip_serializing_if = "nul")]
    pub panel_vu: u64,
    /// Son avis sur Mistly est donné : la page ne le demande plus.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub avis_donne: bool,
}

fn nul(n: &u64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Launcher {
    pub version: String,
    pub systeme: String,
    pub vu: u64,
}

/// Une version du launcher (`0.5.3`, `0.5.3-dev.42`…) : rien d'autre n'est gardé.
pub fn version_valide(v: &str) -> bool {
    (1..=32).contains(&v.len()) && v.as_bytes()[0].is_ascii_digit() && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

/// Les données synchronisées d'un compte (`synchro/<id>.json`) : le launcher en décide le contenu
/// (`{ "v": 1, "reglages": {…}, "profils": […] }`), Mistly ID n'en modifie que quelques réglages
/// depuis le panel.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Synchro {
    pub maj: u64,
    #[serde(default)]
    pub appareil: String,
    pub donnees: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Premium {
    pub nom: String,
    /// UUID avec tirets (version 4)
    pub uuid: String,
    pub lie: u64,
}

/// Nom d'utilisateur valide : 3 à 20 caractères `a-z`, `0-9`, `_` ou `.` (pas au bord, pas
/// deux de suite), et pas réservé.
pub fn utilisateur_valide(u: &str) -> bool {
    (3..=20).contains(&u.len())
        && u.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
        && !u.starts_with('.')
        && !u.ends_with('.')
        && !u.contains("..")
        && !RESERVES.contains(&u.trim_matches('_'))
}

impl Compte {
    pub fn lien(&self, f: Fournisseur) -> Option<&String> {
        match f {
            Fournisseur::Google => self.google.as_ref(),
            Fournisseur::Discord => self.discord.as_ref(),
        }
    }

    fn lien_mut(&mut self, f: Fournisseur) -> &mut Option<String> {
        match f {
            Fournisseur::Google => &mut self.google,
            Fournisseur::Discord => &mut self.discord,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rafraichissement {
    pub compte: String,
    pub client: String,
    /// Tous les jetons issus d'une même connexion : si un jeton déjà remplacé revient, il a été
    /// volé (ou copié), et toute la famille est révoquée.
    pub famille: String,
    pub expire: u64,
    #[serde(default)]
    pub remplace: bool,
}

pub struct SessionWeb {
    pub compte: String,
    /// Jeton anti-CSRF des formulaires de cette session.
    pub csrf: String,
    pub expire: u64,
}

pub struct Code {
    pub compte: String,
    pub client: String,
    pub redirection: String,
    pub defi: String,
    pub expire: u64,
}

/// Ce qu'on fait au retour de Google ou Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum But {
    /// Se connecter (et revenir à une demande d'autorisation en cours, s'il y en a une).
    Connexion { demande: Option<String> },
    /// Lier ce fournisseur au compte connecté.
    Lier { compte: String },
}

pub struct ConnexionEnCours {
    pub fournisseur: Fournisseur,
    pub verifieur: String,
    pub nonce: String,
    /// Empreinte du cookie posé dans le navigateur qui a commencé : le retour doit venir du même
    /// navigateur (pas de connexion forcée par un lien piégé).
    pub lien: String,
    pub but: But,
    pub expire: u64,
}

/// Une demande d'autorisation d'une application (le launcher), en attente de la décision du joueur.
#[derive(Clone)]
pub struct Demande {
    pub client: String,
    pub redirection: String,
    pub etat: String,
    pub defi: String,
    pub expire: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Persistant {
    comptes: BTreeMap<String, Compte>,
}

#[derive(Default)]
struct Donnees {
    comptes: BTreeMap<String, Compte>,
    /// `fournisseur:id` → Mist ID
    index_liens: HashMap<String, String>,
    /// pseudo en minuscules → Mist ID
    index_pseudos: HashMap<String, String>,
    /// nom d'utilisateur → Mist ID
    index_utilisateurs: HashMap<String, String>,
    /// UUID premium → Mist ID
    index_premium: HashMap<String, String>,
    /// empreintes `fournisseur:id` bannies
    bannis: BTreeSet<String>,
    /// empreinte du jeton → jeton
    jetons: HashMap<String, Rafraichissement>,
}

#[derive(Default)]
struct Memoire {
    sessions: HashMap<String, SessionWeb>,
    codes: HashMap<String, Code>,
    connexions: HashMap<String, ConnexionEnCours>,
    demandes: HashMap<String, Demande>,
    /// défi Minecraft premium (`serverId`) → (Mist ID, expiration)
    defis: HashMap<String, (String, u64)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refus {
    DejaLie,
    DernierLien,
    TropDePseudos,
    PseudoPris,
    PseudoInvalide,
    UtilisateurInvalide,
    UtilisateurPris,
    TropTot,
    Banni,
    Plein,
    Inconnu,
}

pub struct Stockage {
    dossier: PathBuf,
    donnees: Mutex<Donnees>,
    memoire: Mutex<Memoire>,
}

fn cle_lien(f: Fournisseur, id: &str) -> String {
    format!("{}:{id}", f.code())
}

fn lire<T: for<'a> Deserialize<'a> + Default>(chemin: &Path) -> T {
    match std::fs::read(chemin) {
        Ok(o) => match serde_json::from_slice(&o) {
            Ok(v) => v,
            // un fichier illisible n'est jamais écrasé en silence : on s'arrête
            Err(e) => panic!("{} illisible : {e}", chemin.display()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => T::default(),
        Err(e) => panic!("{} illisible : {e}", chemin.display()),
    }
}

/// Écriture atomique (temporaire, synchronisé, renommé), lisible par le seul propriétaire.
fn ecrire(chemin: &Path, contenu: &[u8]) {
    use std::io::Write;
    let tmp = chemin.with_extension("tmp");
    let resultat = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options.open(&tmp)?;
        f.write_all(contenu)?;
        f.sync_all()?;
        std::fs::rename(&tmp, chemin)
    })();
    if let Err(e) = resultat {
        eprintln!("Écriture de {} impossible : {e}", chemin.display());
    }
}

impl Stockage {
    pub fn ouvrir(dossier: PathBuf) -> Self {
        std::fs::create_dir_all(&dossier).expect("dossier des données");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dossier, std::fs::Permissions::from_mode(0o700));
        }
        let p: Persistant = lire(&dossier.join("comptes.json"));
        let bannis: BTreeSet<String> = lire(&dossier.join("bannis.json"));
        let jetons: HashMap<String, Rafraichissement> = lire(&dossier.join("jetons.json"));
        let mut d = Donnees {
            comptes: p.comptes,
            bannis,
            jetons,
            ..Default::default()
        };
        d.reindexer();
        let s = Self {
            dossier,
            donnees: Mutex::new(d),
            memoire: Mutex::new(Memoire::default()),
        };
        s.migrer();
        s
    }

    /// Comptes d'avant les noms d'utilisateur : un nom tiré de leur nom affiché, qui est aussi
    /// nettoyé (signes combinants).
    fn migrer(&self) {
        let mut d = self.donnees.lock().unwrap();
        let ids: Vec<String> = d.comptes.keys().cloned().collect();
        let mut change = false;
        for id in ids {
            let c = &d.comptes[&id];
            let propre = nettoyer(&c.nom, 32);
            let manque = c.utilisateur.is_empty();
            if propre == c.nom && !manque {
                continue;
            }
            let u = if manque {
                Some(d.proposer_utilisateur(&propre))
            } else {
                None
            };
            let c = d.comptes.get_mut(&id).unwrap();
            if !propre.is_empty() {
                c.nom = propre;
            }
            if let Some(u) = u {
                c.utilisateur = u.clone();
                d.index_utilisateurs.insert(u, id);
            }
            change = true;
        }
        if change {
            self.sauver_comptes(&d);
        }
    }

    #[cfg(test)]
    pub fn temporaire() -> (Self, PathBuf) {
        let dossier = std::env::temp_dir().join(format!("mistly-id-test-{}", aleatoire(9)));
        (Self::ouvrir(dossier.clone()), dossier)
    }

    fn sauver_comptes(&self, d: &Donnees) {
        let p = serde_json::json!({ "comptes": d.comptes });
        ecrire(&self.dossier.join("comptes.json"), p.to_string().as_bytes());
        ecrire(
            &self.dossier.join("bannis.json"),
            serde_json::to_vec(&d.bannis).unwrap_or_default().as_slice(),
        );
    }

    fn sauver_jetons(&self, d: &Donnees) {
        ecrire(
            &self.dossier.join("jetons.json"),
            serde_json::to_vec(&d.jetons).unwrap_or_default().as_slice(),
        );
    }

    // ───────────── Comptes ─────────────

    // ───────────── Introduction et synchronisation ─────────────

    fn modifier_compte(&self, compte: &str, f: impl FnOnce(&mut Compte)) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        f(d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?);
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn finir_intro(&self, compte: &str) {
        let _ = self.modifier_compte(compte, |c| c.intro = true);
    }

    /// Statistiques anonymes du launcher, choisies sur le panel ou dans le launcher.
    pub fn regler_telemetrie(&self, compte: &str, valeur: bool) -> u64 {
        let t = maintenant();
        let _ = self.modifier_compte(compte, |c| {
            c.telemetrie = Some(valeur);
            c.telemetrie_at = t;
        });
        t
    }

    /// Donne ou retire le rôle admin (tableau de bord de l'équipe).
    pub fn regler_admin(&self, compte: &str, admin: bool) -> Result<(), Refus> {
        self.modifier_compte(compte, |c| c.admin = admin)
    }

    pub fn noter_avis(&self, compte: &str) {
        let _ = self.modifier_compte(compte, |c| c.avis_donne = true);
    }

    /// Ce compte vient d'ouvrir le tableau de bord de l'équipe.
    pub fn noter_panel(&self, compte: &str) {
        let _ = self.modifier_compte(compte, |c| c.panel_vu = maintenant());
    }

    /// mistly.cc vient de connecter ce compte (bug tracker).
    pub fn noter_site(&self, compte: &str) {
        let _ = self.modifier_compte(compte, |c| c.site_vu = maintenant());
    }

    /// Le joueur a déconnecté mistly.cc depuis son profil.
    pub fn oublier_site(&self, compte: &str) {
        let _ = self.modifier_compte(compte, |c| c.site_vu = 0);
    }

    /// Le launcher qui vient de se synchroniser (version et système déjà vérifiés).
    pub fn noter_launcher(&self, compte: &str, version: &str, systeme: &str) {
        let _ = self.modifier_compte(compte, |c| {
            c.launcher = Some(Launcher { version: version.to_string(), systeme: systeme.to_string(), vu: maintenant() });
        });
    }

    fn chemin_synchro(&self, compte: &str) -> Option<PathBuf> {
        // identifiant tiré au hasard (base64url) : jamais de chemin venu d'ailleurs
        let sur = !compte.is_empty()
            && compte.len() <= 64
            && compte
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        sur.then(|| self.dossier.join("synchro").join(format!("{compte}.json")))
    }

    /// Active ou coupe la synchronisation. Coupée : les données gardées sont effacées.
    pub fn regler_synchro(&self, compte: &str, actif: bool) {
        let _ = self.modifier_compte(compte, |c| c.synchro = actif);
        if !actif && let Some(p) = self.chemin_synchro(compte) {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn lire_synchro(&self, compte: &str) -> Option<Synchro> {
        let texte = std::fs::read(self.chemin_synchro(compte)?).ok()?;
        serde_json::from_slice(&texte).ok()
    }

    /// Garde les données envoyées par le launcher (synchronisation activée seulement). Rend la date.
    pub fn ecrire_synchro(
        &self,
        compte: &str,
        donnees: serde_json::Value,
        appareil: &str,
    ) -> Option<u64> {
        let actif = self.compte(compte).is_some_and(|c| c.synchro);
        let chemin = self.chemin_synchro(compte)?;
        if !actif || !donnees.is_object() {
            return None;
        }
        let _ = std::fs::create_dir_all(chemin.parent()?);
        let s = Synchro {
            maj: maintenant(),
            appareil: nettoyer(appareil, 24),
            donnees,
        };
        let texte = serde_json::to_vec(&s).ok()?;
        if texte.len() > MAX_SYNCHRO + 256 {
            return None;
        }
        ecrire(&chemin, &texte);
        Some(s.maj)
    }

    /// Change un réglage du launcher depuis le panel : il l'appliquera à sa prochaine synchro.
    pub fn regler_launcher(&self, compte: &str, cle: &str, valeur: serde_json::Value) -> bool {
        let Some(mut s) = self.lire_synchro(compte) else {
            return false;
        };
        let Some(r) = s
            .donnees
            .get_mut("reglages")
            .and_then(|r| r.as_object_mut())
        else {
            return false;
        };
        r.insert(cle.to_string(), valeur);
        self.ecrire_synchro(compte, s.donnees, "id.mistly.cc")
            .is_some()
    }

    pub fn compte(&self, id: &str) -> Option<Compte> {
        self.donnees.lock().unwrap().comptes.get(id).cloned()
    }

    pub fn par_pseudo(&self, pseudo: &str) -> Option<Compte> {
        let d = self.donnees.lock().unwrap();
        d.index_pseudos
            .get(&pseudo.to_ascii_lowercase())
            .and_then(|id| d.comptes.get(id))
            .cloned()
    }

    /// Tous les comptes (page de l'équipe).
    pub fn tous(&self) -> Vec<Compte> {
        self.donnees.lock().unwrap().comptes.values().cloned().collect()
    }

    pub fn nombre(&self) -> usize {
        self.donnees.lock().unwrap().comptes.len()
    }

    /// Le compte lié à cet identifiant Google ou Discord, sinon un nouveau compte. Refusé si
    /// l'identifiant appartient à un compte banni, même supprimé depuis.
    /// Rend aussi `true` si le compte vient d'être créé.
    pub fn connexion(
        &self,
        f: Fournisseur,
        id_externe: &str,
        nom: &str,
        creation_permise: bool,
    ) -> Result<(Compte, bool), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let cle = cle_lien(f, id_externe);
        if d.bannis.contains(&empreinte(&cle)) {
            return Err(Refus::Banni);
        }
        if let Some(id) = d.index_liens.get(&cle) {
            let c = d.comptes.get(id).cloned().ok_or(Refus::Inconnu)?;
            return if c.banni.is_some() {
                Err(Refus::Banni)
            } else {
                Ok((c, false))
            };
        }
        if d.comptes.len() >= MAX_COMPTES || !creation_permise {
            return Err(Refus::Plein);
        }
        let nom = nettoyer(nom, 32);
        let utilisateur = d.proposer_utilisateur(&nom);
        let mut c = Compte {
            id: aleatoire(16),
            nom: if nom.is_empty() {
                format!("Player {}", aleatoire(3))
            } else {
                nom
            },
            cree: maintenant(),
            google: None,
            discord: None,
            pseudos: Vec::new(),
            banni: None,
            utilisateur,
            utilisateur_change: 0,
            premium: Vec::new(),
            intro: false,
            synchro: false,
            telemetrie: None,
            telemetrie_at: 0,
            launcher: None,
            site_vu: 0,
            admin: false,
            panel_vu: 0,
            avis_donne: false,
        };
        *c.lien_mut(f) = Some(id_externe.to_string());
        d.index_liens.insert(cle, c.id.clone());
        d.index_utilisateurs
            .insert(c.utilisateur.clone(), c.id.clone());
        d.comptes.insert(c.id.clone(), c.clone());
        self.sauver_comptes(&d);
        Ok((c, true))
    }

    pub fn lier(&self, compte: &str, f: Fournisseur, id_externe: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let cle = cle_lien(f, id_externe);
        if d.bannis.contains(&empreinte(&cle)) {
            return Err(Refus::Banni);
        }
        if d.index_liens.get(&cle).is_some_and(|id| id != compte) {
            return Err(Refus::DejaLie);
        }
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        if c.lien(f).is_some_and(|l| l != id_externe) {
            return Err(Refus::DejaLie);
        }
        *c.lien_mut(f) = Some(id_externe.to_string());
        d.index_liens.insert(cle, compte.to_string());
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn delier(&self, compte: &str, f: Fournisseur) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        let liens = Fournisseur::TOUS
            .iter()
            .filter(|x| c.lien(**x).is_some())
            .count();
        if liens <= 1 {
            return Err(Refus::DernierLien);
        }
        let Some(id) = c.lien_mut(f).take() else {
            return Ok(());
        };
        d.index_liens.remove(&cle_lien(f, &id));
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn renommer(&self, compte: &str, nom: &str) -> Result<(), Refus> {
        let nom = nettoyer(nom, 32);
        if nom.chars().count() < 2 {
            return Err(Refus::Inconnu);
        }
        let mut d = self.donnees.lock().unwrap();
        d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?.nom = nom;
        self.sauver_comptes(&d);
        Ok(())
    }

    /// Change le nom d'utilisateur : libre la première fois, puis une fois tous les 7 jours.
    pub fn changer_utilisateur(&self, compte: &str, nouveau: &str) -> Result<(), Refus> {
        let nouveau = nouveau.trim().trim_start_matches('@').to_ascii_lowercase();
        if !utilisateur_valide(&nouveau) {
            return Err(Refus::UtilisateurInvalide);
        }
        let mut d = self.donnees.lock().unwrap();
        match d.index_utilisateurs.get(&nouveau) {
            Some(id) if id == compte => return Ok(()),
            Some(_) => return Err(Refus::UtilisateurPris),
            None => {}
        }
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        if c.utilisateur_change != 0 && maintenant() < c.utilisateur_change + DELAI_UTILISATEUR {
            return Err(Refus::TropTot);
        }
        let ancien = std::mem::replace(&mut c.utilisateur, nouveau.clone());
        c.utilisateur_change = maintenant();
        d.index_utilisateurs.remove(&ancien);
        d.index_utilisateurs.insert(nouveau, compte.to_string());
        self.sauver_comptes(&d);
        Ok(())
    }

    /// Le compte de ce nom d'utilisateur.
    pub fn par_utilisateur(&self, u: &str) -> Option<Compte> {
        let d = self.donnees.lock().unwrap();
        d.index_utilisateurs
            .get(&u.trim_start_matches('@').to_ascii_lowercase())
            .and_then(|id| d.comptes.get(id))
            .cloned()
    }

    // ───────────── Minecraft premium ─────────────

    /// Un défi pour prouver un compte premium : le launcher rejoint ce `serverId` chez Mojang
    /// (comme pour un serveur), puis Mistly ID demande à Mojang si c'est fait (`hasJoined`).
    pub fn nouveau_defi(&self, compte: &str) -> Option<String> {
        let mut m = self.memoire.lock().unwrap();
        let t = maintenant();
        m.defis.retain(|_, (_, e)| *e > t);
        if m.defis.len() >= MAX_EN_MEMOIRE
            || m.defis.values().filter(|(c, _)| c == compte).count() >= 5
        {
            return None;
        }
        let defi = hex(&octets(20));
        m.defis
            .insert(defi.clone(), (compte.to_string(), t + DUREE_DEFI));
        Some(defi)
    }

    /// Consomme le défi : seulement pour ce compte, une fois, avant expiration.
    pub fn prendre_defi(&self, defi: &str, compte: &str) -> bool {
        let mut m = self.memoire.lock().unwrap();
        match m.defis.remove(defi) {
            Some((c, e)) => c == compte && e > maintenant(),
            None => false,
        }
    }

    /// Lie un compte premium (déjà prouvé chez Mojang). Déjà à ce compte : met son pseudo à jour.
    pub fn lier_premium(&self, compte: &str, nom: &str, uuid: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        match d.index_premium.get(uuid) {
            Some(id) if id != compte => return Err(Refus::DejaLie),
            _ => {}
        }
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        if c.banni.is_some() {
            return Err(Refus::Banni);
        }
        if let Some(p) = c.premium.iter_mut().find(|p| p.uuid == uuid) {
            p.nom = nom.to_string();
        } else {
            if c.premium.len() >= MAX_PREMIUM {
                return Err(Refus::TropDePseudos);
            }
            c.premium.push(Premium {
                nom: nom.to_string(),
                uuid: uuid.to_string(),
                lie: maintenant(),
            });
            d.index_premium.insert(uuid.to_string(), compte.to_string());
        }
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn retirer_premium(&self, compte: &str, uuid: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        let avant = c.premium.len();
        c.premium.retain(|p| p.uuid != uuid);
        if c.premium.len() != avant {
            d.index_premium.remove(uuid);
            self.sauver_comptes(&d);
        }
        Ok(())
    }

    /// Ajoute un pseudo hors ligne (déjà vérifié chez Mojang : pas un compte premium). Déjà à ce
    /// compte : rien à faire.
    pub fn ajouter_pseudo(&self, compte: &str, pseudo: &str) -> Result<(), Refus> {
        if !crate::outils::pseudo_valide(pseudo) {
            return Err(Refus::PseudoInvalide);
        }
        let mut d = self.donnees.lock().unwrap();
        let cle = pseudo.to_ascii_lowercase();
        match d.index_pseudos.get(&cle) {
            Some(id) if id == compte => return Ok(()),
            Some(_) => return Err(Refus::PseudoPris),
            None => {}
        }
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        if c.banni.is_some() {
            return Err(Refus::Banni);
        }
        if c.pseudos.len() >= MAX_PSEUDOS {
            return Err(Refus::TropDePseudos);
        }
        c.pseudos.push(pseudo.to_string());
        d.index_pseudos.insert(cle, compte.to_string());
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn retirer_pseudo(&self, compte: &str, pseudo: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        let avant = c.pseudos.len();
        c.pseudos.retain(|p| !p.eq_ignore_ascii_case(pseudo));
        if c.pseudos.len() != avant {
            d.index_pseudos.remove(&pseudo.to_ascii_lowercase());
            self.sauver_comptes(&d);
        }
        Ok(())
    }

    /// Supprime le compte et tout ce qui s'y rattache. Pour un compte banni, les empreintes de ses
    /// identifiants restent dans `bannis.json`.
    pub fn supprimer(&self, compte: &str) {
        let mut d = self.donnees.lock().unwrap();
        if d.comptes.remove(compte).is_none() {
            return;
        }
        d.jetons.retain(|_, j| j.compte != compte);
        d.reindexer();
        self.sauver_comptes(&d);
        self.sauver_jetons(&d);
        drop(d);
        if let Some(p) = self.chemin_synchro(compte) {
            let _ = std::fs::remove_file(p);
        }
        self.fermer_sessions(compte, None);
    }

    pub fn bannir(&self, compte: &str, raison: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        c.admin = false;
        c.banni = Some(Ban {
            raison: raison.to_string(),
            date: maintenant(),
        });
        let liens: Vec<String> = Fournisseur::TOUS
            .iter()
            .filter_map(|f| c.lien(*f).map(|id| empreinte(&cle_lien(*f, id))))
            .collect();
        d.bannis.extend(liens);
        d.jetons.retain(|_, j| j.compte != compte);
        self.sauver_comptes(&d);
        self.sauver_jetons(&d);
        drop(d);
        self.fermer_sessions(compte, None);
        Ok(())
    }

    pub fn debannir(&self, compte: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        c.banni = None;
        let liens: Vec<String> = Fournisseur::TOUS
            .iter()
            .filter_map(|f| c.lien(*f).map(|id| empreinte(&cle_lien(*f, id))))
            .collect();
        for l in liens {
            d.bannis.remove(&l);
        }
        self.sauver_comptes(&d);
        Ok(())
    }

    // ───────────── Jetons de rafraîchissement ─────────────

    /// Un nouveau jeton (nouvelle connexion : nouvelle famille).
    pub fn emettre(&self, compte: &str, client: &str, famille: Option<String>) -> Option<String> {
        let mut d = self.donnees.lock().unwrap();
        let t = maintenant();
        if d.jetons.len() >= MAX_JETONS {
            d.jetons.retain(|_, j| j.expire > t);
            if d.jetons.len() >= MAX_JETONS {
                return None;
            }
        }
        // au-delà de 10 connexions pour un compte, les plus anciennes partent
        let mut familles: Vec<(String, u64)> = d
            .jetons
            .values()
            .filter(|j| j.compte == compte && !j.remplace)
            .map(|j| (j.famille.clone(), j.expire))
            .collect();
        if famille.is_none() && familles.len() >= MAX_JETONS_PAR_COMPTE {
            familles.sort_by_key(|f| f.1);
            let trop: BTreeSet<String> = familles
                .iter()
                .take(familles.len() + 1 - MAX_JETONS_PAR_COMPTE)
                .map(|f| f.0.clone())
                .collect();
            d.jetons.retain(|_, j| !trop.contains(&j.famille));
        }
        let jeton = aleatoire(32);
        d.jetons.insert(
            empreinte(&jeton),
            Rafraichissement {
                compte: compte.to_string(),
                client: client.to_string(),
                famille: famille.unwrap_or_else(|| aleatoire(12)),
                expire: t + DUREE_RAFRAICHISSEMENT,
                remplace: false,
            },
        );
        self.sauver_jetons(&d);
        Some(jeton)
    }

    /// Échange un jeton contre un nouveau (rotation). Un jeton déjà échangé qui revient : toute sa
    /// famille est révoquée (vol probable).
    pub fn echanger(&self, jeton: &str, client: &str) -> Option<(Compte, String)> {
        let cle = empreinte(jeton);
        let mut d = self.donnees.lock().unwrap();
        let t = maintenant();
        let j = d.jetons.get(&cle)?.clone();
        if j.remplace {
            d.jetons.retain(|_, x| x.famille != j.famille);
            self.sauver_jetons(&d);
            return None;
        }
        if j.expire <= t || j.client != client {
            return None;
        }
        let compte = d.comptes.get(&j.compte).cloned()?;
        if compte.banni.is_some() {
            return None;
        }
        if let Some(x) = d.jetons.get_mut(&cle) {
            x.remplace = true;
            // gardé jusqu'à sa fin pour reconnaître un vol, pas plus
        }
        drop(d);
        let nouveau = self.emettre(&compte.id, client, Some(j.famille))?;
        Some((compte, nouveau))
    }

    /// Révoque la famille de ce jeton (déconnexion du launcher).
    pub fn revoquer(&self, jeton: &str) {
        let mut d = self.donnees.lock().unwrap();
        if let Some(j) = d.jetons.get(&empreinte(jeton)).cloned() {
            d.jetons.retain(|_, x| x.famille != j.famille);
            self.sauver_jetons(&d);
        }
    }

    /// Toutes les connexions du compte (launchers et autres sessions du site, sauf `garder`).
    pub fn tout_revoquer(&self, compte: &str, garder: Option<&str>) {
        let mut d = self.donnees.lock().unwrap();
        d.jetons.retain(|_, j| j.compte != compte);
        self.sauver_jetons(&d);
        drop(d);
        self.fermer_sessions(compte, garder);
    }

    /// Les applications connectées à ce compte : (client, connexions actives), par client.
    pub fn applications(&self, compte: &str) -> Vec<(String, usize)> {
        let t = maintenant();
        let d = self.donnees.lock().unwrap();
        let mut n = std::collections::BTreeMap::<String, usize>::new();
        for j in d
            .jetons
            .values()
            .filter(|j| j.compte == compte && !j.remplace && j.expire > t)
        {
            *n.entry(j.client.clone()).or_default() += 1;
        }
        n.into_iter().collect()
    }

    pub fn connexions_actives(&self, compte: &str) -> usize {
        let t = maintenant();
        let d = self.donnees.lock().unwrap();
        d.jetons
            .values()
            .filter(|j| j.compte == compte && !j.remplace && j.expire > t)
            .count()
    }

    // ───────────── Mémoire : sessions, codes, connexions en cours ─────────────

    fn place(m: &mut Memoire) -> bool {
        let t = maintenant();
        let total =
            |m: &Memoire| m.sessions.len() + m.codes.len() + m.connexions.len() + m.demandes.len();
        if total(m) >= MAX_EN_MEMOIRE {
            m.sessions.retain(|_, s| s.expire > t);
            m.codes.retain(|_, c| c.expire > t);
            m.connexions.retain(|_, c| c.expire > t);
            m.demandes.retain(|_, c| c.expire > t);
        }
        total(m) < MAX_EN_MEMOIRE
    }

    /// Une nouvelle session (toujours un nouvel identifiant : pas de fixation de session).
    pub fn ouvrir_session(&self, compte: &str) -> Option<String> {
        let mut m = self.memoire.lock().unwrap();
        if !Self::place(&mut m) {
            return None;
        }
        let s = aleatoire(32);
        m.sessions.insert(
            empreinte(&s),
            SessionWeb {
                compte: compte.to_string(),
                csrf: aleatoire(24),
                expire: maintenant() + DUREE_SESSION,
            },
        );
        Some(s)
    }

    /// (compte, jeton anti-CSRF) de cette session, si elle est valide et le compte pas banni.
    pub fn session(&self, s: &str) -> Option<(Compte, String)> {
        if !crate::outils::forme_jeton(s) {
            return None;
        }
        let (compte, csrf) = {
            let m = self.memoire.lock().unwrap();
            let x = m
                .sessions
                .get(&empreinte(s))
                .filter(|x| x.expire > maintenant())?;
            (x.compte.clone(), x.csrf.clone())
        };
        let c = self.compte(&compte).filter(|c| c.banni.is_none())?;
        Some((c, csrf))
    }

    pub fn fermer_session(&self, s: &str) {
        self.memoire.lock().unwrap().sessions.remove(&empreinte(s));
    }

    fn fermer_sessions(&self, compte: &str, garder: Option<&str>) {
        let garder = garder.map(empreinte);
        self.memoire
            .lock()
            .unwrap()
            .sessions
            .retain(|k, s| s.compte != compte || Some(k) == garder.as_ref());
    }

    pub fn nouveau_code(&self, code: Code) -> Option<String> {
        let mut m = self.memoire.lock().unwrap();
        if !Self::place(&mut m) {
            return None;
        }
        let c = aleatoire(32);
        m.codes.insert(empreinte(&c), code);
        Some(c)
    }

    /// Le code est retiré dès qu'on le présente, valide ou non : usage unique.
    pub fn prendre_code(&self, c: &str) -> Option<Code> {
        if !crate::outils::forme_jeton(c) {
            return None;
        }
        self.memoire
            .lock()
            .unwrap()
            .codes
            .remove(&empreinte(c))
            .filter(|x| x.expire > maintenant())
    }

    /// Commence une connexion chez Google ou Discord : rend (état, valeur du cookie de lien).
    pub fn commencer_connexion(
        &self,
        fournisseur: Fournisseur,
        verifieur: String,
        nonce: String,
        but: But,
    ) -> Option<(String, String)> {
        let mut m = self.memoire.lock().unwrap();
        if !Self::place(&mut m) {
            return None;
        }
        let etat = aleatoire(24);
        let lien = aleatoire(24);
        m.connexions.insert(
            empreinte(&etat),
            ConnexionEnCours {
                fournisseur,
                verifieur,
                nonce,
                lien: empreinte(&lien),
                but,
                expire: maintenant() + DUREE_CONNEXION,
            },
        );
        Some((etat, lien))
    }

    /// La connexion de cet état, retirée (usage unique), si le cookie de lien correspond.
    pub fn finir_connexion(&self, etat: &str, lien: &str) -> Option<ConnexionEnCours> {
        if !crate::outils::forme_jeton(etat) || !crate::outils::forme_jeton(lien) {
            return None;
        }
        let c = self
            .memoire
            .lock()
            .unwrap()
            .connexions
            .remove(&empreinte(etat))?;
        (c.expire > maintenant() && crate::outils::egal(&c.lien, &empreinte(lien))).then_some(c)
    }

    pub fn nouvelle_demande(&self, d: Demande) -> Option<String> {
        let mut m = self.memoire.lock().unwrap();
        if !Self::place(&mut m) {
            return None;
        }
        let id = aleatoire(18);
        m.demandes.insert(id.clone(), d);
        Some(id)
    }

    pub fn demande(&self, id: &str) -> Option<Demande> {
        self.memoire
            .lock()
            .unwrap()
            .demandes
            .get(id)
            .filter(|d| d.expire > maintenant())
            .cloned()
    }

    pub fn prendre_demande(&self, id: &str) -> Option<Demande> {
        self.memoire
            .lock()
            .unwrap()
            .demandes
            .remove(id)
            .filter(|d| d.expire > maintenant())
    }

    /// Ménage régulier de ce qui a expiré.
    pub fn menage(&self) {
        let t = maintenant();
        {
            let mut m = self.memoire.lock().unwrap();
            m.sessions.retain(|_, s| s.expire > t);
            m.codes.retain(|_, c| c.expire > t);
            m.connexions.retain(|_, c| c.expire > t);
            m.demandes.retain(|_, c| c.expire > t);
        }
        let mut d = self.donnees.lock().unwrap();
        let avant = d.jetons.len();
        d.jetons.retain(|_, j| j.expire > t);
        if d.jetons.len() != avant {
            self.sauver_jetons(&d);
        }
    }
}

impl Donnees {
    /// Un nom d'utilisateur libre, tiré du nom affiché (`Alex Dupont` → `alexdupont`), sinon
    /// avec des chiffres au bout.
    fn proposer_utilisateur(&self, nom: &str) -> String {
        let mut base: String = nom
            .chars()
            .filter_map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    Some(c.to_ascii_lowercase())
                } else {
                    None
                }
            })
            .take(15)
            .collect();
        if base.len() < 3 {
            base = "player".into();
        }
        let libre = |u: &str| utilisateur_valide(u) && !self.index_utilisateurs.contains_key(u);
        if libre(&base) {
            return base;
        }
        loop {
            let o = octets(3);
            let n = (u32::from(o[0]) << 16 | u32::from(o[1]) << 8 | u32::from(o[2])) % 10_000;
            let u = format!("{base}{n}");
            if libre(&u) {
                return u;
            }
        }
    }

    fn reindexer(&mut self) {
        self.index_liens.clear();
        self.index_pseudos.clear();
        self.index_utilisateurs.clear();
        self.index_premium.clear();
        for c in self.comptes.values() {
            if !c.utilisateur.is_empty() {
                self.index_utilisateurs
                    .insert(c.utilisateur.clone(), c.id.clone());
            }
            for p in &c.premium {
                self.index_premium.insert(p.uuid.clone(), c.id.clone());
            }
            for f in Fournisseur::TOUS {
                if let Some(id) = c.lien(f) {
                    self.index_liens.insert(cle_lien(f, id), c.id.clone());
                }
            }
            for p in &c.pseudos {
                self.index_pseudos
                    .insert(p.to_ascii_lowercase(), c.id.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connexion_puis_meme_compte() {
        let (s, dossier) = Stockage::temporaire();
        let a = s
            .connexion(Fournisseur::Discord, "123", "Alex", true)
            .unwrap()
            .0;
        let b = s
            .connexion(Fournisseur::Discord, "123", "Autre nom", true)
            .unwrap()
            .0;
        assert_eq!(a.id, b.id);
        let c = s.connexion(Fournisseur::Google, "123", "", true).unwrap().0;
        assert_ne!(a.id, c.id);
        assert!(c.nom.starts_with("Player ") && c.utilisateur == "player");
        // relu depuis le disque
        let s2 = Stockage::ouvrir(dossier.clone());
        assert_eq!(
            s2.connexion(Fournisseur::Discord, "123", "", true)
                .unwrap()
                .0
                .id,
            a.id
        );
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn liens() {
        let (s, dossier) = Stockage::temporaire();
        let a = s.connexion(Fournisseur::Discord, "1", "A", true).unwrap().0;
        let b = s.connexion(Fournisseur::Google, "g", "B", true).unwrap().0;
        // le Google de B ne peut pas être lié à A
        assert_eq!(s.lier(&a.id, Fournisseur::Google, "g"), Err(Refus::DejaLie));
        assert_eq!(s.lier(&a.id, Fournisseur::Google, "g2"), Ok(()));
        // le dernier lien ne se retire pas
        assert_eq!(
            s.delier(&b.id, Fournisseur::Google),
            Err(Refus::DernierLien)
        );
        assert_eq!(s.delier(&a.id, Fournisseur::Discord), Ok(()));
        assert_eq!(
            s.connexion(Fournisseur::Google, "g2", "", true)
                .unwrap()
                .0
                .id,
            a.id
        );
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn pseudos_uniques_et_limites() {
        let (s, dossier) = Stockage::temporaire();
        let a = s.connexion(Fournisseur::Discord, "1", "A", true).unwrap().0;
        let b = s.connexion(Fournisseur::Discord, "2", "B", true).unwrap().0;
        assert_eq!(s.ajouter_pseudo(&a.id, "Steve_1"), Ok(()));
        assert_eq!(s.ajouter_pseudo(&a.id, "steve_1"), Ok(()));
        assert_eq!(s.ajouter_pseudo(&b.id, "STEVE_1"), Err(Refus::PseudoPris));
        assert_eq!(s.ajouter_pseudo(&a.id, "x"), Err(Refus::PseudoInvalide));
        s.ajouter_pseudo(&a.id, "Steve_2").unwrap();
        s.ajouter_pseudo(&a.id, "Steve_3").unwrap();
        assert_eq!(
            s.ajouter_pseudo(&a.id, "Steve_4"),
            Err(Refus::TropDePseudos)
        );
        s.retirer_pseudo(&a.id, "STEVE_1").unwrap();
        assert_eq!(s.ajouter_pseudo(&b.id, "Steve_1"), Ok(()));
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn rotation_et_vol() {
        let (s, dossier) = Stockage::temporaire();
        let a = s.connexion(Fournisseur::Discord, "1", "A", true).unwrap().0;
        let j1 = s.emettre(&a.id, "mistly-launcher", None).unwrap();
        // un autre client ne peut pas s'en servir
        assert!(s.echanger(&j1, "autre").is_none());
        let (_, j2) = s.echanger(&j1, "mistly-launcher").unwrap();
        // j1 revient : volé, toute la famille part (j2 aussi)
        assert!(s.echanger(&j1, "mistly-launcher").is_none());
        assert!(s.echanger(&j2, "mistly-launcher").is_none());
        // aucun jeton en clair sur le disque
        let disque = std::fs::read_to_string(dossier.join("jetons.json")).unwrap();
        assert!(!disque.contains(&j1) && !disque.contains(&j2));
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn bannissement() {
        let (s, dossier) = Stockage::temporaire();
        let a = s.connexion(Fournisseur::Discord, "1", "A", true).unwrap().0;
        let j = s.emettre(&a.id, "mistly-launcher", None).unwrap();
        let session = s.ouvrir_session(&a.id).unwrap();
        s.bannir(&a.id, "triche").unwrap();
        assert!(s.echanger(&j, "mistly-launcher").is_none());
        assert!(s.session(&session).is_none());
        assert_eq!(
            s.connexion(Fournisseur::Discord, "1", "", true)
                .unwrap_err(),
            Refus::Banni
        );
        // supprimé : on ne revient pas pour autant avec le même Discord
        s.supprimer(&a.id);
        assert_eq!(
            s.connexion(Fournisseur::Discord, "1", "", true)
                .unwrap_err(),
            Refus::Banni
        );
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn codes_a_usage_unique() {
        let (s, dossier) = Stockage::temporaire();
        let c = s
            .nouveau_code(Code {
                compte: "a".into(),
                client: "c".into(),
                redirection: "r".into(),
                defi: "d".into(),
                expire: maintenant() + 60,
            })
            .unwrap();
        assert!(s.prendre_code(&c).is_some());
        assert!(s.prendre_code(&c).is_none());
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn connexion_liee_au_navigateur() {
        let (s, dossier) = Stockage::temporaire();
        let (etat, lien) = s
            .commencer_connexion(
                Fournisseur::Discord,
                "v".into(),
                "n".into(),
                But::Connexion { demande: None },
            )
            .unwrap();
        // un autre navigateur (autre cookie) : refusé, et l'état ne sert plus
        assert!(s.finir_connexion(&etat, &aleatoire(24)).is_none());
        assert!(s.finir_connexion(&etat, &lien).is_none());
        let (etat, lien) = s
            .commencer_connexion(
                Fournisseur::Discord,
                "v".into(),
                "n".into(),
                But::Connexion { demande: None },
            )
            .unwrap();
        assert!(s.finir_connexion(&etat, &lien).is_some());
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn noms_d_utilisateur() {
        let (s, dossier) = Stockage::temporaire();
        let (a, _) = s
            .connexion(Fournisseur::Discord, "1", "Alex Dupont", true)
            .unwrap();
        let (b, _) = s
            .connexion(Fournisseur::Discord, "2", "Alex Dupont", true)
            .unwrap();
        // tiré du nom affiché, unique
        assert_eq!(a.utilisateur, "alexdupont");
        assert!(b.utilisateur.starts_with("alexdupont") && b.utilisateur != a.utilisateur);
        // invalide, réservé, déjà pris
        for faux in [
            "ab",
            "al ex",
            ".alex",
            "alex.",
            "a..b",
            "admin",
            "_mistly_",
            "trop_long_pour_un_nom_x",
        ] {
            assert_eq!(
                s.changer_utilisateur(&a.id, faux),
                Err(Refus::UtilisateurInvalide),
                "{faux}"
            );
        }
        assert_eq!(
            s.changer_utilisateur(&a.id, &b.utilisateur),
            Err(Refus::UtilisateurPris)
        );
        // le premier changement est libre (avec ou sans @, en majuscules), le suivant attend 7 jours
        s.changer_utilisateur(&a.id, "@Ender.Mythex").unwrap();
        assert_eq!(s.par_utilisateur("ender.mythex").unwrap().id, a.id);
        assert_eq!(
            s.changer_utilisateur(&a.id, "autre_nom"),
            Err(Refus::TropTot)
        );
        // l'ancien nom est libéré
        s.donnees
            .lock()
            .unwrap()
            .comptes
            .get_mut(&b.id)
            .unwrap()
            .utilisateur_change = 0;
        s.changer_utilisateur(&b.id, "alexdupont").unwrap();
        // gardé après réouverture
        drop(s);
        let s = Stockage::ouvrir(dossier.clone());
        assert_eq!(s.par_utilisateur("ender.mythex").unwrap().id, a.id);
        assert_eq!(s.par_utilisateur("alexdupont").unwrap().id, b.id);
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn anciens_comptes_migres() {
        let (s, dossier) = Stockage::temporaire();
        let (a, _) = s.connexion(Fournisseur::Discord, "1", "Sam", true).unwrap();
        {
            let mut d = s.donnees.lock().unwrap();
            let c = d.comptes.get_mut(&a.id).unwrap();
            c.utilisateur.clear();
            c.nom = "A\u{A670}Sam\u{0336}".into();
            s.sauver_comptes(&d);
        }
        drop(s);
        let s = Stockage::ouvrir(dossier.clone());
        let c = s.compte(&a.id).unwrap();
        assert_eq!((c.nom.as_str(), c.utilisateur.as_str()), ("ASam", "asam"));
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn comptes_premium_et_defis() {
        let (s, dossier) = Stockage::temporaire();
        let (a, _) = s.connexion(Fournisseur::Discord, "1", "A", true).unwrap();
        let (b, _) = s.connexion(Fournisseur::Discord, "2", "B", true).unwrap();
        // un défi ne sert qu'une fois, et seulement à son compte
        let d = s.nouveau_defi(&a.id).unwrap();
        assert_eq!(d.len(), 40);
        assert!(!s.prendre_defi(&d, &b.id));
        let d = s.nouveau_defi(&a.id).unwrap();
        assert!(s.prendre_defi(&d, &a.id));
        assert!(!s.prendre_defi(&d, &a.id));
        // un compte premium n'appartient qu'à un Mist ID ; son pseudo suit les changements
        let notch = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
        s.lier_premium(&a.id, "Notch", notch).unwrap();
        assert_eq!(s.lier_premium(&b.id, "Notch", notch), Err(Refus::DejaLie));
        s.lier_premium(&a.id, "Notch2", notch).unwrap();
        assert_eq!(s.compte(&a.id).unwrap().premium.len(), 1);
        assert_eq!(s.compte(&a.id).unwrap().premium[0].nom, "Notch2");
        for i in 0..2 {
            s.lier_premium(
                &a.id,
                "X",
                &format!("00000000-0000-4000-8000-00000000000{i}"),
            )
            .unwrap();
        }
        assert_eq!(
            s.lier_premium(&a.id, "Y", "00000000-0000-4000-8000-000000000009"),
            Err(Refus::TropDePseudos)
        );
        // retiré : libre pour un autre Mist ID
        s.retirer_premium(&a.id, notch).unwrap();
        s.lier_premium(&b.id, "Notch", notch).unwrap();
        let _ = std::fs::remove_dir_all(dossier);
    }
}
