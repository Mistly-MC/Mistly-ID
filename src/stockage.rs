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

use crate::outils::{aleatoire, empreinte, maintenant};

/// Pseudos Minecraft hors ligne par Mist ID.
pub const MAX_PSEUDOS: usize = 3;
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
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refus {
    DejaLie,
    DernierLien,
    TropDePseudos,
    PseudoPris,
    PseudoInvalide,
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
        let mut d = Donnees { comptes: p.comptes, bannis, jetons, ..Default::default() };
        d.reindexer();
        Self { dossier, donnees: Mutex::new(d), memoire: Mutex::new(Memoire::default()) }
    }

    #[cfg(test)]
    pub fn temporaire() -> (Self, PathBuf) {
        let dossier = std::env::temp_dir().join(format!("mistly-id-test-{}", aleatoire(9)));
        (Self::ouvrir(dossier.clone()), dossier)
    }

    fn sauver_comptes(&self, d: &Donnees) {
        let p = serde_json::json!({ "comptes": d.comptes });
        ecrire(&self.dossier.join("comptes.json"), p.to_string().as_bytes());
        ecrire(&self.dossier.join("bannis.json"), serde_json::to_vec(&d.bannis).unwrap_or_default().as_slice());
    }

    fn sauver_jetons(&self, d: &Donnees) {
        ecrire(&self.dossier.join("jetons.json"), serde_json::to_vec(&d.jetons).unwrap_or_default().as_slice());
    }

    // ───────────── Comptes ─────────────

    pub fn compte(&self, id: &str) -> Option<Compte> {
        self.donnees.lock().unwrap().comptes.get(id).cloned()
    }

    pub fn par_pseudo(&self, pseudo: &str) -> Option<Compte> {
        let d = self.donnees.lock().unwrap();
        d.index_pseudos.get(&pseudo.to_ascii_lowercase()).and_then(|id| d.comptes.get(id)).cloned()
    }

    pub fn nombre(&self) -> usize {
        self.donnees.lock().unwrap().comptes.len()
    }

    /// Le compte lié à cet identifiant Google ou Discord, sinon un nouveau compte. Refusé si
    /// l'identifiant appartient à un compte banni, même supprimé depuis.
    /// Rend aussi `true` si le compte vient d'être créé.
    pub fn connexion(&self, f: Fournisseur, id_externe: &str, nom: &str, creation_permise: bool) -> Result<(Compte, bool), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let cle = cle_lien(f, id_externe);
        if d.bannis.contains(&empreinte(&cle)) {
            return Err(Refus::Banni);
        }
        if let Some(id) = d.index_liens.get(&cle) {
            let c = d.comptes.get(id).cloned().ok_or(Refus::Inconnu)?;
            return if c.banni.is_some() { Err(Refus::Banni) } else { Ok((c, false)) };
        }
        if d.comptes.len() >= MAX_COMPTES || !creation_permise {
            return Err(Refus::Plein);
        }
        let mut c = Compte {
            id: aleatoire(16),
            nom: if nom.is_empty() { format!("Joueur {}", aleatoire(3)) } else { nom.to_string() },
            cree: maintenant(),
            google: None,
            discord: None,
            pseudos: Vec::new(),
            banni: None,
        };
        *c.lien_mut(f) = Some(id_externe.to_string());
        d.index_liens.insert(cle, c.id.clone());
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
        let liens = Fournisseur::TOUS.iter().filter(|x| c.lien(**x).is_some()).count();
        if liens <= 1 {
            return Err(Refus::DernierLien);
        }
        let Some(id) = c.lien_mut(f).take() else { return Ok(()) };
        d.index_liens.remove(&cle_lien(f, &id));
        self.sauver_comptes(&d);
        Ok(())
    }

    pub fn renommer(&self, compte: &str, nom: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?.nom = nom.to_string();
        self.sauver_comptes(&d);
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
        self.fermer_sessions(compte, None);
    }

    pub fn bannir(&self, compte: &str, raison: &str) -> Result<(), Refus> {
        let mut d = self.donnees.lock().unwrap();
        let c = d.comptes.get_mut(compte).ok_or(Refus::Inconnu)?;
        c.banni = Some(Ban { raison: raison.to_string(), date: maintenant() });
        let liens: Vec<String> = Fournisseur::TOUS.iter().filter_map(|f| c.lien(*f).map(|id| empreinte(&cle_lien(*f, id)))).collect();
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
        let liens: Vec<String> = Fournisseur::TOUS.iter().filter_map(|f| c.lien(*f).map(|id| empreinte(&cle_lien(*f, id)))).collect();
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
        let mut familles: Vec<(String, u64)> =
            d.jetons.values().filter(|j| j.compte == compte && !j.remplace).map(|j| (j.famille.clone(), j.expire)).collect();
        if famille.is_none() && familles.len() >= MAX_JETONS_PAR_COMPTE {
            familles.sort_by_key(|f| f.1);
            let trop: BTreeSet<String> = familles.iter().take(familles.len() + 1 - MAX_JETONS_PAR_COMPTE).map(|f| f.0.clone()).collect();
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

    pub fn connexions_actives(&self, compte: &str) -> usize {
        let t = maintenant();
        let d = self.donnees.lock().unwrap();
        d.jetons.values().filter(|j| j.compte == compte && !j.remplace && j.expire > t).count()
    }

    // ───────────── Mémoire : sessions, codes, connexions en cours ─────────────

    fn place(m: &mut Memoire) -> bool {
        let t = maintenant();
        let total = |m: &Memoire| m.sessions.len() + m.codes.len() + m.connexions.len() + m.demandes.len();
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
        m.sessions.insert(empreinte(&s), SessionWeb { compte: compte.to_string(), csrf: aleatoire(24), expire: maintenant() + DUREE_SESSION });
        Some(s)
    }

    /// (compte, jeton anti-CSRF) de cette session, si elle est valide et le compte pas banni.
    pub fn session(&self, s: &str) -> Option<(Compte, String)> {
        if !crate::outils::forme_jeton(s) {
            return None;
        }
        let (compte, csrf) = {
            let m = self.memoire.lock().unwrap();
            let x = m.sessions.get(&empreinte(s)).filter(|x| x.expire > maintenant())?;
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
        self.memoire.lock().unwrap().sessions.retain(|k, s| s.compte != compte || Some(k) == garder.as_ref());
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
        self.memoire.lock().unwrap().codes.remove(&empreinte(c)).filter(|x| x.expire > maintenant())
    }

    /// Commence une connexion chez Google ou Discord : rend (état, valeur du cookie de lien).
    pub fn commencer_connexion(&self, fournisseur: Fournisseur, verifieur: String, nonce: String, but: But) -> Option<(String, String)> {
        let mut m = self.memoire.lock().unwrap();
        if !Self::place(&mut m) {
            return None;
        }
        let etat = aleatoire(24);
        let lien = aleatoire(24);
        m.connexions.insert(
            empreinte(&etat),
            ConnexionEnCours { fournisseur, verifieur, nonce, lien: empreinte(&lien), but, expire: maintenant() + DUREE_CONNEXION },
        );
        Some((etat, lien))
    }

    /// La connexion de cet état, retirée (usage unique), si le cookie de lien correspond.
    pub fn finir_connexion(&self, etat: &str, lien: &str) -> Option<ConnexionEnCours> {
        if !crate::outils::forme_jeton(etat) || !crate::outils::forme_jeton(lien) {
            return None;
        }
        let c = self.memoire.lock().unwrap().connexions.remove(&empreinte(etat))?;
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
        self.memoire.lock().unwrap().demandes.get(id).filter(|d| d.expire > maintenant()).cloned()
    }

    pub fn prendre_demande(&self, id: &str) -> Option<Demande> {
        self.memoire.lock().unwrap().demandes.remove(id).filter(|d| d.expire > maintenant())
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
    fn reindexer(&mut self) {
        self.index_liens.clear();
        self.index_pseudos.clear();
        for c in self.comptes.values() {
            for f in Fournisseur::TOUS {
                if let Some(id) = c.lien(f) {
                    self.index_liens.insert(cle_lien(f, id), c.id.clone());
                }
            }
            for p in &c.pseudos {
                self.index_pseudos.insert(p.to_ascii_lowercase(), c.id.clone());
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
        let a = s.connexion(Fournisseur::Discord, "123", "Alex", true).unwrap().0;
        let b = s.connexion(Fournisseur::Discord, "123", "Autre nom", true).unwrap().0;
        assert_eq!(a.id, b.id);
        let c = s.connexion(Fournisseur::Google, "123", "", true).unwrap().0;
        assert_ne!(a.id, c.id);
        // relu depuis le disque
        let s2 = Stockage::ouvrir(dossier.clone());
        assert_eq!(s2.connexion(Fournisseur::Discord, "123", "", true).unwrap().0.id, a.id);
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
        assert_eq!(s.delier(&b.id, Fournisseur::Google), Err(Refus::DernierLien));
        assert_eq!(s.delier(&a.id, Fournisseur::Discord), Ok(()));
        assert_eq!(s.connexion(Fournisseur::Google, "g2", "", true).unwrap().0.id, a.id);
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
        assert_eq!(s.ajouter_pseudo(&a.id, "Steve_4"), Err(Refus::TropDePseudos));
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
        assert_eq!(s.connexion(Fournisseur::Discord, "1", "", true).unwrap_err(), Refus::Banni);
        // supprimé : on ne revient pas pour autant avec le même Discord
        s.supprimer(&a.id);
        assert_eq!(s.connexion(Fournisseur::Discord, "1", "", true).unwrap_err(), Refus::Banni);
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn codes_a_usage_unique() {
        let (s, dossier) = Stockage::temporaire();
        let c = s
            .nouveau_code(Code { compte: "a".into(), client: "c".into(), redirection: "r".into(), defi: "d".into(), expire: maintenant() + 60 })
            .unwrap();
        assert!(s.prendre_code(&c).is_some());
        assert!(s.prendre_code(&c).is_none());
        let _ = std::fs::remove_dir_all(dossier);
    }

    #[test]
    fn connexion_liee_au_navigateur() {
        let (s, dossier) = Stockage::temporaire();
        let (etat, lien) = s.commencer_connexion(Fournisseur::Discord, "v".into(), "n".into(), But::Connexion { demande: None }).unwrap();
        // un autre navigateur (autre cookie) : refusé, et l'état ne sert plus
        assert!(s.finir_connexion(&etat, &aleatoire(24)).is_none());
        assert!(s.finir_connexion(&etat, &lien).is_none());
        let (etat, lien) = s.commencer_connexion(Fournisseur::Discord, "v".into(), "n".into(), But::Connexion { demande: None }).unwrap();
        assert!(s.finir_connexion(&etat, &lien).is_some());
        let _ = std::fs::remove_dir_all(dossier);
    }
}
