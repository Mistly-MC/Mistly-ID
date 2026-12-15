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
//! Limites de débit par adresse (en mémoire, rien n'est gardé).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::outils::maintenant;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sorte {
    /// Pages et débuts de connexion : 60 par minute.
    Page,
    /// Échanges de jetons (launcher) : 30 par minute.
    Jeton,
    /// Créations de compte : 5 par heure.
    Creation,
    /// Pseudos vérifiés chez Mojang : 10 par heure.
    Pseudo,
    /// Échecs de l'API d'administration : 5 par heure, puis plus rien.
    EchecAdmin,
    /// Recherches d'un joueur par son nom d'utilisateur (ajout d'un ami) : 20 par minute.
    Recherche,
}

impl Sorte {
    fn regle(self) -> (u64, u32) {
        match self {
            Sorte::Page => (60, 60),
            Sorte::Jeton => (60, 30),
            Sorte::Creation => (3600, 5),
            Sorte::Pseudo => (3600, 10),
            Sorte::EchecAdmin => (3600, 5),
            Sorte::Recherche => (60, 20),
        }
    }
}

#[derive(Default)]
pub struct Debit {
    compteurs: Mutex<HashMap<(Sorte, String), (u64, u32)>>,
}

const MAX_ENTREES: usize = 200_000;

impl Debit {
    /// Compte une requête : `false` si la limite est dépassée.
    pub fn compter(&self, sorte: Sorte, adresse: &str) -> bool {
        let (fenetre, max) = sorte.regle();
        let t = maintenant();
        let mut c = self.compteurs.lock().unwrap();
        if c.len() >= MAX_ENTREES {
            c.retain(|(s, _), (debut, _)| t < *debut + s.regle().0);
        }
        let e = c.entry((sorte, adresse.to_string())).or_insert((t, 0));
        if t >= e.0 + fenetre {
            *e = (t, 0);
        }
        e.1 += 1;
        e.1 <= max
    }

    /// Sans compter : la limite est-elle déjà atteinte ?
    pub fn bloque(&self, sorte: Sorte, adresse: &str) -> bool {
        let (fenetre, max) = sorte.regle();
        let t = maintenant();
        self.compteurs.lock().unwrap().get(&(sorte, adresse.to_string())).is_some_and(|e| t < e.0 + fenetre && e.1 >= max)
    }

    pub fn menage(&self) {
        let t = maintenant();
        self.compteurs.lock().unwrap().retain(|(s, _), (debut, _)| t < *debut + s.regle().0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limite() {
        let d = Debit::default();
        for _ in 0..5 {
            assert!(d.compter(Sorte::Creation, "1.2.3.4"));
        }
        assert!(!d.compter(Sorte::Creation, "1.2.3.4"));
        assert!(d.bloque(Sorte::Creation, "1.2.3.4"));
        assert!(d.compter(Sorte::Creation, "5.6.7.8"));
    }
}
