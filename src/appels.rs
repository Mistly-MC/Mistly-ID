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
//! « Synchroniser » sur id.mistly.cc : le launcher attend une demande (`GET /api/sync/wait`, une
//! requête qui reste ouverte jusqu'à 45 s), se synchronise dès qu'elle arrive, puis revient
//! attendre : c'est ce retour qui dit à la page que c'est fait. Tout reste en mémoire (une demande
//! perdue au redémarrage ne coûte qu'un clic).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

use crate::outils::maintenant;

/// Combien de temps une attente du launcher reste ouverte.
pub const ATTENTE: Duration = Duration::from_secs(45);

#[derive(Default)]
struct Appel {
    /// une demande que le launcher n'a pas encore prise
    en_attente: bool,
    /// le launcher a pris une demande et se synchronise
    servie: bool,
    /// fin de la dernière synchronisation demandée
    fait: u64,
    cloche: Arc<Notify>,
}

#[derive(Default)]
pub struct Appels {
    comptes: Mutex<HashMap<String, Appel>>,
}

impl Appels {
    /// Le joueur demande une synchronisation : rend sa date.
    pub fn demander(&self, compte: &str) -> u64 {
        let mut m = self.comptes.lock().unwrap();
        let a = m.entry(compte.to_string()).or_default();
        a.en_attente = true;
        a.cloche.notify_waiters();
        maintenant()
    }

    /// Date de fin de la dernière synchronisation demandée (0 : aucune).
    pub fn fait(&self, compte: &str) -> u64 {
        self.comptes.lock().unwrap().get(compte).map_or(0, |a| a.fait)
    }

    /// Prend la demande en attente, s'il y en a une ; note la fin de la précédente.
    fn prendre(&self, compte: &str, revient: bool) -> (bool, Arc<Notify>) {
        let mut m = self.comptes.lock().unwrap();
        let a = m.entry(compte.to_string()).or_default();
        if revient && a.servie {
            a.servie = false;
            a.fait = maintenant();
        }
        if a.en_attente {
            a.en_attente = false;
            a.servie = true;
            return (true, a.cloche.clone());
        }
        (false, a.cloche.clone())
    }

    /// Le launcher attend une demande, au plus `duree` : `true` s'il doit se synchroniser.
    pub async fn attendre(&self, compte: &str, duree: Duration) -> bool {
        let (oui, cloche) = self.prendre(compte, true);
        if oui {
            return true;
        }
        let sonne = cloche.notified();
        tokio::pin!(sonne);
        sonne.as_mut().enable();
        // une demande arrivée entre-temps
        if self.prendre(compte, false).0 {
            return true;
        }
        let _ = tokio::time::timeout(duree, sonne).await;
        self.prendre(compte, false).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demande_puis_fin() {
        let a = Arc::new(Appels::default());
        // rien de demandé : l'attente finit sans rien
        assert!(!a.attendre("c", Duration::from_millis(20)).await);
        // une demande réveille le launcher qui attend
        let b = a.clone();
        let attente = tokio::spawn(async move { b.attendre("c", Duration::from_secs(5)).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        a.demander("c");
        assert!(attente.await.unwrap());
        assert_eq!(a.fait("c"), 0);
        // il revient attendre : la synchronisation est faite
        assert!(!a.attendre("c", Duration::from_millis(10)).await);
        assert!(a.fait("c") > 0);
        // une demande faite sans launcher qui attend est gardée pour son retour
        a.demander("autre");
        assert!(a.attendre("autre", Duration::from_millis(10)).await);
    }
}
