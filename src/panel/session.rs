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
//! La connexion au tableau de bord : le mot de passe de l'équipe (`ADMIN_PASSWORD`), l'étape vers
//! Mist ID (mot de passe juste, compte pas encore prouvé), les sessions et les blocages, en mémoire seulement (un redémarrage déconnecte tout le monde).
//!
//! Le mot de passe et les jetons de session ne sont gardés que par leur empreinte SHA-256. Une
//! session se ferme après 5 minutes sans activité, et au bout de 12 heures quoi qu'il arrive. Trop
//! de mots de passe faux depuis une adresse la bloquent, de plus en plus longtemps (15 minutes,
//! puis 30, 1 heure… jusqu'à 24 heures).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::outils::{aleatoire, egal, empreinte, forme_jeton};

/// Une session se ferme après ce temps sans activité (secondes).
pub const INACTIVITE: u64 = 5 * 60;
/// Et au bout de ce temps dans tous les cas.
const DUREE_MAX: Duration = Duration::from_secs(12 * 3600);
/// Mots de passe faux par adresse avant un blocage.
const MAX_ESSAIS: u32 = 5;
/// Premier blocage ; chaque blocage suivant dure deux fois plus (24 heures au plus).
const BLOCAGE: Duration = Duration::from_secs(15 * 60);
const BLOCAGE_MAX: Duration = Duration::from_secs(24 * 3600);
/// Les blocages passés sont oubliés après ce temps sans mot de passe faux.
const OUBLI: Duration = Duration::from_secs(24 * 3600);

/// Mot de passe juste : il reste à prouver son Mist ID, dans ce temps (secondes).
pub const DUREE_ETAPE: u64 = 10 * 60;

/// Ce que Mist ID doit rendre à ce navigateur, et à lui seul.
pub struct Etape {
    pub etat: String,
    pub verifieur: String,
    ouverte: Instant,
}

impl Etape {
    fn valide(&self) -> bool {
        self.ouverte.elapsed() < Duration::from_secs(DUREE_ETAPE)
    }
}

struct Session {
    /// Le Mist ID connecté : son rôle est revérifié à chaque requête
    compte: String,
    csrf: String,
    ouverte: Instant,
    vue: Instant,
}

impl Session {
    fn valide(&self) -> bool {
        self.vue.elapsed() < Duration::from_secs(INACTIVITE) && self.ouverte.elapsed() < DUREE_MAX
    }
}

/// Essais d'une adresse : mots de passe faux depuis le dernier blocage, blocages déjà subis, fin
/// du blocage en cours, dernier essai raté.
struct Essais {
    rates: u32,
    blocages: u32,
    bloque_jusqua: Option<Instant>,
    dernier: Instant,
}

#[derive(Default)]
pub struct Panel {
    /// Empreinte du mot de passe (None : pas de tableau de bord)
    mot_de_passe: Option<String>,
    /// Empreinte du jeton → session
    sessions: Mutex<HashMap<String, Session>>,
    /// Empreinte du jeton → étape en cours
    etapes: Mutex<HashMap<String, Etape>>,
    /// Adresse → ses essais ratés et ses blocages
    essais: Mutex<HashMap<String, Essais>>,
}

impl Panel {
    /// Avec le mot de passe de l'équipe (12 caractères ou plus, sinon pas de tableau de bord).
    pub fn new(mot_de_passe: Option<&str>) -> Self {
        let m = mot_de_passe.filter(|m| m.chars().count() >= 12);
        if mot_de_passe.is_some() && m.is_none() {
            eprintln!("ADMIN_PASSWORD trop court (12 caractères au moins) : tableau de bord désactivé");
        }
        Self { mot_de_passe: m.map(empreinte), ..Self::default() }
    }

    pub fn actif(&self) -> bool {
        self.mot_de_passe.is_some()
    }

    pub fn mot_de_passe_juste(&self, essai: &str) -> bool {
        self.mot_de_passe.as_deref().is_some_and(|m| egal(m, &empreinte(essai)))
    }

    /// Le mot de passe est juste : rend le jeton de l'étape (pour le cookie).
    pub fn commencer_etape(&self, etat: String, verifieur: String) -> String {
        let jeton = aleatoire(32);
        let mut e = self.etapes.lock().unwrap();
        e.retain(|_, x| x.valide());
        e.insert(empreinte(&jeton), Etape { etat, verifieur, ouverte: Instant::now() });
        jeton
    }

    /// L'étape de ce jeton, retirée : elle ne sert qu'une fois.
    pub fn prendre_etape(&self, jeton: &str) -> Option<Etape> {
        if !forme_jeton(jeton) {
            return None;
        }
        self.etapes.lock().unwrap().remove(&empreinte(jeton)).filter(Etape::valide)
    }

    /// Ouvre la session de ce Mist ID et rend son jeton (pour le cookie).
    pub fn ouvrir(&self, compte: &str) -> String {
        let jeton = aleatoire(32);
        let mut s = self.sessions.lock().unwrap();
        s.retain(|_, x| x.valide());
        s.insert(empreinte(&jeton), Session { compte: compte.to_string(), csrf: aleatoire(24), ouverte: Instant::now(), vue: Instant::now() });
        jeton
    }

    /// (Mist ID, jeton anti-CSRF) de cette session, si elle est ouverte. `auto` : une requête du
    /// rafraîchissement automatique, qui ne la prolonge pas.
    pub fn session(&self, jeton: &str, auto: bool) -> Option<(String, String)> {
        if !forme_jeton(jeton) {
            return None;
        }
        let mut s = self.sessions.lock().unwrap();
        let x = s.get_mut(&empreinte(jeton)).filter(|x| x.valide())?;
        if !auto {
            x.vue = Instant::now();
        }
        Some((x.compte.clone(), x.csrf.clone()))
    }

    /// Ce Mist ID a-t-il une session ouverte ?
    pub fn ouvert(&self, compte: &str) -> bool {
        self.sessions.lock().unwrap().values().any(|x| x.compte == compte && x.valide())
    }

    /// Ferme toutes les sessions de ce Mist ID.
    pub fn fermer_compte(&self, compte: &str) {
        self.sessions.lock().unwrap().retain(|_, x| x.compte != compte);
    }

    pub fn fermer(&self, jeton: &str) {
        self.sessions.lock().unwrap().remove(&empreinte(jeton));
    }

    /// Temps de blocage restant pour cette adresse (None : elle peut essayer).
    pub fn bloquee(&self, adresse: &str) -> Option<Duration> {
        let mut e = self.essais.lock().unwrap();
        e.retain(|_, x| x.dernier.elapsed() < OUBLI || x.bloque_jusqua.is_some_and(|f| f > Instant::now()));
        e.get(adresse)?.bloque_jusqua?.checked_duration_since(Instant::now())
    }

    /// Un mot de passe faux ; au bout de MAX_ESSAIS, l'adresse est bloquée (renvoie la durée).
    pub fn rate(&self, adresse: &str) -> Option<Duration> {
        let mut e = self.essais.lock().unwrap();
        let x = e.entry(adresse.to_string()).or_insert(Essais { rates: 0, blocages: 0, bloque_jusqua: None, dernier: Instant::now() });
        x.dernier = Instant::now();
        x.rates += 1;
        if x.rates < MAX_ESSAIS {
            return None;
        }
        let duree = BLOCAGE.saturating_mul(1 << x.blocages.min(10)).min(BLOCAGE_MAX);
        x.rates = 0;
        x.blocages += 1;
        x.bloque_jusqua = Some(Instant::now() + duree);
        Some(duree)
    }

    pub fn reussi(&self, adresse: &str) {
        self.essais.lock().unwrap().remove(adresse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions() {
        let p = Panel::new(Some("un-mot-de-passe-long"));
        let j = p.ouvrir("alex");
        let (compte, csrf) = p.session(&j, false).unwrap();
        assert_eq!(compte, "alex");
        assert_eq!(p.session(&j, true).unwrap().1, csrf);
        assert!(p.session(&p.ouvrir("alex"), false).unwrap().1 != csrf);
        // une étape n'est pas une session, et ne sert qu'une fois
        let e = p.commencer_etape("etat".into(), "verifieur".into());
        assert!(p.session(&e, false).is_none() && p.prendre_etape(&j).is_none());
        assert_eq!(p.prendre_etape(&e).unwrap().etat, "etat");
        assert!(p.prendre_etape(&e).is_none());
        assert!(p.session(&"a".repeat(43), false).is_none());
        // le jeton lui-même n'est gardé nulle part
        assert!(!p.sessions.lock().unwrap().contains_key(&j));
        p.fermer(&j);
        assert!(p.session(&j, false).is_none());
    }

    #[test]
    fn mot_de_passe_et_essais() {
        let p = Panel::new(Some("un-mot-de-passe-long"));
        assert!(p.mot_de_passe_juste("un-mot-de-passe-long"));
        assert!(!p.mot_de_passe_juste("un-mot-de-passe-lon"));
        assert!(!Panel::new(None).mot_de_passe_juste(""));
        assert!(!Panel::new(Some("court")).actif());
        for _ in 0..MAX_ESSAIS - 1 {
            assert!(p.rate("1.2.3.4").is_none() && p.bloquee("1.2.3.4").is_none());
        }
        // 5e mot de passe faux : 15 minutes, puis le double au blocage suivant
        assert_eq!(p.rate("1.2.3.4"), Some(BLOCAGE));
        assert!(p.bloquee("1.2.3.4").is_some() && p.bloquee("5.6.7.8").is_none());
        for _ in 0..MAX_ESSAIS - 1 {
            p.rate("1.2.3.4");
        }
        assert_eq!(p.rate("1.2.3.4"), Some(BLOCAGE * 2));
        p.reussi("1.2.3.4");
        assert!(p.bloquee("1.2.3.4").is_none());
    }
}
