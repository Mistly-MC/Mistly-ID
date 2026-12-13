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
//! Le profil Minecraft d'un Mist ID : son skin en 3D (CSS seul, aucun script) et ses cosmétiques
//! Mistly, lus sur mistly.cc.
//!
//! - Le skin passe par Mistly ID (`/account/skin/{pseudo}`) : la page ne charge rien d'un autre
//!   site (CSP), et seuls les pseudos du compte connecté sont servis (pas un relais ouvert).
//! - Les cosmétiques viennent de `GET {site}/api/mistid/cosmetics`, avec un jeton d'accès Mist ID
//!   tout juste signé pour ce compte : mistly.cc le vérifie avec la clé publique, comme pour le
//!   launcher. Aucun secret partagé entre les deux services.

use maud::{Markup, html};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::Etat;
use crate::stockage::Compte;

/// Taille d'un pixel du skin, en pixels CSS.
const S: f32 = 10.0;
const DUREE_CACHE: Duration = Duration::from_secs(600);
const MAX_CACHE: usize = 5_000;
const MAX_PNG: usize = 64 * 1024;

pub struct Skin {
    pub png: Vec<u8>,
    /// Bras fins (modèle « Alex »)
    pub fin: bool,
    /// Ancien format 64×32 (sans bras ni jambe gauches)
    pub ancien: bool,
}

#[derive(Default)]
pub struct Cache {
    skins: Mutex<HashMap<String, (Instant, Arc<Skin>)>>,
}

/// Les comptes Minecraft d'un Mist ID, premium d'abord : (pseudo, premium).
pub fn comptes_minecraft(c: &Compte) -> Vec<(String, bool)> {
    c.premium.iter().map(|p| (p.nom.clone(), true)).chain(c.pseudos.iter().map(|p| (p.clone(), false))).collect()
}

/// Largeur et hauteur d'un PNG (en-tête IHDR), s'il en est un.
fn dimensions_png(o: &[u8]) -> Option<(u32, u32)> {
    if o.len() < 24 || &o[..8] != b"\x89PNG\r\n\x1a\n" || &o[12..16] != b"IHDR" {
        return None;
    }
    Some((u32::from_be_bytes(o[16..20].try_into().ok()?), u32::from_be_bytes(o[20..24].try_into().ok()?)))
}

/// Le skin de `pseudo`, depuis mistly.cc (gardé 10 minutes).
pub async fn skin(etat: &Etat, pseudo: &str) -> Option<Arc<Skin>> {
    let cle = pseudo.to_ascii_lowercase();
    if let Some((quand, s)) = etat.profil.skins.lock().unwrap().get(&cle)
        && quand.elapsed() < DUREE_CACHE
    {
        return Some(s.clone());
    }
    let site = &etat.config.site;
    let r = etat.http.get(format!("{site}/skin/{pseudo}")).timeout(Duration::from_secs(6)).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    let png = r.bytes().await.ok()?;
    if png.len() > MAX_PNG {
        return None;
    }
    let ancien = match dimensions_png(&png)? {
        (64, 64) => false,
        (64, 32) => true,
        _ => return None,
    };
    let fin = match etat.http.get(format!("{site}/player/{pseudo}")).timeout(Duration::from_secs(6)).send().await {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.ok().and_then(|v| v["slim"].as_bool()).unwrap_or(false),
        _ => false,
    };
    let s = Arc::new(Skin { png: png.to_vec(), fin, ancien });
    let mut cache = etat.profil.skins.lock().unwrap();
    if cache.len() >= MAX_CACHE {
        cache.retain(|_, (q, _)| q.elapsed() < DUREE_CACHE);
        if cache.len() >= MAX_CACHE {
            cache.clear();
        }
    }
    cache.insert(cle, (Instant::now(), s.clone()));
    Some(s)
}

// ───────────── Cosmétiques ─────────────

pub struct Cosmetique {
    pub nom: String,
    /// `back`, `head`, `wings` ou `pet`
    pub place: String,
    pub debloque: bool,
    pub equipe: bool,
    pub desactive: bool,
}

/// Les cosmétiques Mistly du compte Minecraft `pseudo` de ce Mist ID. `None` : mistly.cc
/// injoignable.
pub async fn cosmetiques(etat: &Etat, c: &Compte, pseudo: &str) -> Option<Vec<Cosmetique>> {
    let jeton = crate::oauth::jeton_acces(etat, c, "mistly-id");
    let r = etat.http.get(format!("{}/api/mistid/cosmetics?name={}", etat.config.site, crate::outils::encoder(pseudo))).bearer_auth(jeton).timeout(Duration::from_secs(6)).send().await.ok()?;
    if !r.status().is_success() {
        return None;
    }
    let v: Value = r.json().await.ok()?;
    let liste = |cle: &str| -> HashSet<String> { v[cle].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let debloques = liste("unlocked");
    let desactives = liste("disabled");
    let tenue = &v["outfit"];
    let equipes: HashSet<&str> = ["cosmetic", "hat", "wings", "pet"].iter().filter_map(|k| tenue[*k].as_str()).filter(|s| !s.is_empty()).collect();
    let texte = |x: &Value, max: usize| x.as_str().map(|s| crate::outils::nettoyer(s, max)).unwrap_or_default();
    Some(
        v["catalogue"]
            .as_array()?
            .iter()
            .take(200)
            .filter_map(|x| {
                let id = x["id"].as_str().filter(|i| i.len() <= 40 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))?;
                Some(Cosmetique {
                    nom: texte(&x["name"], 48),
                    place: texte(&x["place"], 12),
                    debloque: debloques.contains(id),
                    equipe: equipes.contains(id) && debloques.contains(id) && !desactives.contains(id),
                    desactive: desactives.contains(id),
                })
            })
            .collect(),
    )
}

// ───────────── Le joueur en 3D ─────────────

/// Une boîte du modèle : centre (x, y, z) en pixels du skin (y vers le bas, 0 en haut de la tête),
/// taille (l, h, p) et origine (u, v) de son patron dans la texture.
struct Boite {
    nom: &'static str,
    centre: (f32, f32, f32),
    taille: (f32, f32, f32),
    uv: (f32, f32),
    /// couche extérieure (chapeau, veste, manches, pantalon) : un demi-pixel plus grande de chaque côté
    dessus: bool,
    /// patron retourné (ancien format : le bras et la jambe gauches copient les droits)
    miroir: bool,
}

/// Une face : nom, position (u, v) et taille dans la texture, transformation.
type Face = (&'static str, (f32, f32), (f32, f32), String);

fn faces(b: &Boite) -> [Face; 6] {
    let (l, h, p) = b.taille;
    let (u, v) = b.uv;
    [
        ("dessus", (u + p, v), (l, p), format!("rotateX(90deg) translateZ({}px)", h / 2.0 * S)),
        ("dessous", (u + p + l, v), (l, p), format!("rotateX(-90deg) translateZ({}px)", h / 2.0 * S)),
        ("droite", (u, v + p), (p, h), format!("rotateY(-90deg) translateZ({}px)", l / 2.0 * S)),
        ("avant", (u + p, v + p), (l, h), format!("translateZ({}px)", p / 2.0 * S)),
        ("gauche", (u + p + l, v + p), (p, h), format!("rotateY(90deg) translateZ({}px)", l / 2.0 * S)),
        ("arriere", (u + 2.0 * p + l, v + p), (l, h), format!("rotateY(180deg) translateZ({}px)", p / 2.0 * S)),
    ]
}

fn boites(fin: bool, ancien: bool) -> Vec<Boite> {
    let bras = if fin { 3.0 } else { 4.0 };
    let xb = 4.0 + bras / 2.0;
    let b = |nom, centre, taille, uv, dessus, miroir| Boite { nom, centre, taille, uv, dessus, miroir };
    let mut v = vec![
        b("tete", (0.0, 4.0, 0.0), (8.0, 8.0, 8.0), (0.0, 0.0), false, false),
        b("corps", (0.0, 14.0, 0.0), (8.0, 12.0, 4.0), (16.0, 16.0), false, false),
        b("bras-d", (-xb, 14.0, 0.0), (bras, 12.0, 4.0), (40.0, 16.0), false, false),
        b("jambe-d", (-2.0, 26.0, 0.0), (4.0, 12.0, 4.0), (0.0, 16.0), false, false),
        b("chapeau", (0.0, 4.0, 0.0), (8.0, 8.0, 8.0), (32.0, 0.0), true, false),
    ];
    if ancien {
        v.push(b("bras-g", (xb, 14.0, 0.0), (bras, 12.0, 4.0), (40.0, 16.0), false, true));
        v.push(b("jambe-g", (2.0, 26.0, 0.0), (4.0, 12.0, 4.0), (0.0, 16.0), false, true));
    } else {
        v.extend([
            b("bras-g", (xb, 14.0, 0.0), (bras, 12.0, 4.0), (32.0, 48.0), false, false),
            b("jambe-g", (2.0, 26.0, 0.0), (4.0, 12.0, 4.0), (16.0, 48.0), false, false),
            b("veste", (0.0, 14.0, 0.0), (8.0, 12.0, 4.0), (16.0, 32.0), true, false),
            b("manche-d", (-xb, 14.0, 0.0), (bras, 12.0, 4.0), (40.0, 32.0), true, false),
            b("manche-g", (xb, 14.0, 0.0), (bras, 12.0, 4.0), (48.0, 48.0), true, false),
            b("pantalon-d", (-2.0, 26.0, 0.0), (4.0, 12.0, 4.0), (0.0, 32.0), true, false),
            b("pantalon-g", (2.0, 26.0, 0.0), (4.0, 12.0, 4.0), (0.0, 48.0), true, false),
        ]);
    }
    v
}

/// Les variantes du modèle : classique ou bras fins, format actuel ou ancien.
const VARIANTES: [(&str, bool, bool); 4] = [("c", false, false), ("f", true, false), ("ca", false, true), ("fa", true, true)];

fn variante(fin: bool, ancien: bool) -> &'static str {
    VARIANTES.iter().find(|(_, f, a)| *f == fin && *a == ancien).map_or("c", |(n, _, _)| n)
}

/// Les règles CSS du modèle (servies avec `style.css`) : une classe par face, aucune valeur dans
/// la page (la CSP n'y permet aucun style).
pub fn css() -> String {
    let mut s = String::new();
    for (var, fin, ancien) in VARIANTES {
        for b in boites(fin, ancien) {
            let (x, y, z) = b.centre;
            let (l, h, p) = b.taille;
            let mut t = format!("translate3d({}px,{}px,{}px)", x * S, (y - 16.0) * S, z * S);
            if b.dessus {
                let _ = write!(t, " scale3d({},{},{})", (l + 1.0) / l, (h + 1.0) / h, (p + 1.0) / p);
            }
            if b.miroir {
                t.push_str(" scaleX(-1)");
            }
            let _ = write!(s, ".j-{var} .m-{}{{transform:{t}}}", b.nom);
            for (face, (fu, fv), (fl, fh), tr) in faces(&b) {
                let _ = write!(
                    s,
                    ".j-{var} .m-{n} .f-{face}{{width:{w}px;height:{hh}px;margin:{mt}px 0 0 {ml}px;transform:{tr}}}.j-{var} .m-{n} .f-{face} img{{left:{il}px;top:{it}px}}",
                    n = b.nom,
                    w = fl * S,
                    hh = fh * S,
                    mt = -fh / 2.0 * S,
                    ml = -fl / 2.0 * S,
                    il = -fu * S,
                    it = -fv * S,
                );
            }
        }
    }
    s
}

/// Le joueur en 3D, habillé de `skin` (adresse servie par Mistly ID).
pub fn joueur(url: &str, s: &Skin) -> Markup {
    let var = variante(s.fin, s.ancien);
    let liste = boites(s.fin, s.ancien);
    html! {
        div class={ "joueur j-" (var) } aria-hidden="true" {
            @for b in &liste {
                div class={ "m m-" (b.nom) } {
                    @for (face, _, _, _) in faces(b) {
                        div class={ "f f-" (face) } { img src=(url) alt="" draggable="false"; }
                    }
                }
            }
            div.ombre {}
        }
    }
}

/// La tête du joueur, de face, en 2D (visage et chapeau).
pub fn tete(url: &str) -> Markup {
    html! {
        span.tete aria-hidden="true" { img.visage src=(url) alt=""; img.coiffe src=(url) alt=""; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_reconnu() {
        let mut o = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        o.extend(64u32.to_be_bytes());
        o.extend(32u32.to_be_bytes());
        assert_eq!(dimensions_png(&o), Some((64, 32)));
        assert_eq!(dimensions_png(b"GIF89a"), None);
    }

    #[test]
    fn modele_complet() {
        // format actuel : 12 boîtes de 6 faces ; ancien : 7 boîtes (pas de couche extérieure hors chapeau)
        assert_eq!(boites(false, false).len(), 12);
        assert_eq!(boites(true, true).len(), 7);
        let css = css();
        assert!(css.contains(".j-f .m-bras-d{transform:translate3d(-55px"));
        assert!(css.contains(".j-c .m-tete .f-avant img{left:-80px;top:-80px}"));
        assert!(!css.contains("NaN"));
    }
}
