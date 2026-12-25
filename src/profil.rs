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

/// Quand il a été lu, et le skin (None : ce pseudo n'en a pas).
type SkinLu = (Instant, Option<Arc<Skin>>);

#[derive(Default)]
pub struct Cache {
    skins: Mutex<HashMap<String, SkinLu>>,
    /// le pseudo choisi pour le Minime de chaque compte Minecraft (en minuscules) : son skin est servi
    /// au titulaire du compte
    familiers: Mutex<HashMap<String, String>>,
    /// les vignettes de la garde-robe
    pub apercus: crate::apercu::Cache,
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

/// Un compte sans skin (hors ligne le plus souvent) porte celui de Steve, comme dans le jeu.
const SANS_SKIN: &str = "MHF_Steve";

/// Ce compte peut-il voir le skin de `pseudo` ? Les siens, et ceux de ses Minimes.
pub fn skin_permis(etat: &Etat, c: &Compte, pseudo: &str) -> bool {
    let comptes = comptes_minecraft(c);
    let familiers = etat.profil.familiers.lock().unwrap();
    comptes.iter().any(|(p, _)| p == pseudo || familiers.get(&p.to_ascii_lowercase()).is_some_and(|f| f == pseudo))
}

/// Le skin à montrer pour `pseudo` : le sien, sinon celui par défaut. None : mistly.cc injoignable.
pub async fn skin(etat: &Etat, pseudo: &str) -> Option<Arc<Skin>> {
    match skin_exact(etat, pseudo).await? {
        Some(s) => Some(s),
        None => skin_exact(etat, SANS_SKIN).await?,
    }
}

/// Le skin de `pseudo`, depuis mistly.cc (gardé 10 minutes). `Some(None)` : il n'en a pas ; None :
/// mistly.cc injoignable.
pub async fn skin_exact(etat: &Etat, pseudo: &str) -> Option<Option<Arc<Skin>>> {
    let cle = pseudo.to_ascii_lowercase();
    if let Some((quand, s)) = etat.profil.skins.lock().unwrap().get(&cle)
        && quand.elapsed() < DUREE_CACHE
    {
        return Some(s.clone());
    }
    let site = &etat.config.site;
    let r = etat.http.get(format!("{site}/skin/{pseudo}")).timeout(Duration::from_secs(6)).send().await.ok()?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        garder(etat, cle, None);
        return Some(None);
    }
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
    let moderne = ancien.then(|| crate::apercu::moderniser(&png)).flatten();
    let ancien = ancien && moderne.is_none();
    let s = Arc::new(Skin { png: moderne.unwrap_or_else(|| png.to_vec()), fin, ancien });
    garder(etat, cle, Some(s.clone()));
    Some(Some(s))
}

fn garder(etat: &Etat, cle: String, s: Option<Arc<Skin>>) {
    let mut cache = etat.profil.skins.lock().unwrap();
    if cache.len() >= MAX_CACHE {
        cache.retain(|_, (q, _)| q.elapsed() < DUREE_CACHE);
        if cache.len() >= MAX_CACHE {
            cache.clear();
        }
    }
    cache.insert(cle, (Instant::now(), s));
}

// ───────────── Cosmétiques ─────────────

pub struct Cosmetique {
    /// Identifiant du catalogue de mistly.cc (`misty_cape`…)
    pub id: String,
    pub nom: String,
    /// `back`, `head`, `wings` ou `pet`
    pub place: String,
    pub debloque: bool,
    pub equipe: bool,
    pub desactive: bool,
    /// Couleur choisie (ailes) ou épaule (Minime), sinon vide
    pub option: String,
    /// Pseudo dont le Minime prend le skin, sinon vide (celui du joueur)
    pub skin: String,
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
    let familier = tenue["petSkin"].as_str().filter(|p| crate::outils::pseudo_valide(p)).unwrap_or("");
    {
        let mut f = etat.profil.familiers.lock().unwrap();
        if familier.is_empty() {
            f.remove(&pseudo.to_ascii_lowercase());
        } else {
            if f.len() >= MAX_CACHE {
                f.clear();
            }
            f.insert(pseudo.to_ascii_lowercase(), familier.to_string());
        }
    }
    Some(
        v["catalogue"]
            .as_array()?
            .iter()
            .take(200)
            .filter_map(|x| {
                let id = x["id"].as_str().filter(|i| i.len() <= 40 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))?;
                Some(Cosmetique {
                    id: id.to_string(),
                    nom: texte(&x["name"], 48),
                    place: texte(&x["place"], 12),
                    debloque: debloques.contains(id),
                    equipe: equipes.contains(id) && debloques.contains(id) && !desactives.contains(id),
                    desactive: desactives.contains(id),
                    option: match x["place"].as_str() {
                        Some("wings") if id == "mist_wings" => texte(&tenue["wingsTint"], 16),
                        Some("pet") => texte(&tenue["petSide"], 8),
                        _ => String::new(),
                    },
                    skin: if x["place"] == "pet" { familier.to_string() } else { String::new() },
                })
            })
            .collect(),
    )
}

/// Équipe ou retire un cosmétique du compte Minecraft `pseudo` de ce Mist ID, sur mistly.cc (qui
/// vérifie que le compte est à ce Mist ID et qu'il a le droit de le porter). Le launcher et le jeu
/// reprennent la tenue du site, la plus récente gagne.
pub async fn equiper(etat: &Etat, c: &Compte, pseudo: &str, id: &str, porter: bool) -> bool {
    envoyer_tenue(etat, c, serde_json::json!({ "name": pseudo, "id": id, "equip": porter })).await
}

/// Porte le Minime, sur l'épaule `cote` (`left` ou `right`), avec le skin de `skin` (vide : celui du
/// joueur).
pub async fn regler_minime(etat: &Etat, c: &Compte, pseudo: &str, cote: &str, skin: &str) -> bool {
    envoyer_tenue(etat, c, serde_json::json!({ "name": pseudo, "id": "minime", "equip": true, "petSide": cote, "petSkin": skin })).await
}

async fn envoyer_tenue(etat: &Etat, c: &Compte, corps: Value) -> bool {
    let jeton = crate::oauth::jeton_acces(etat, c, "mistly-id");
    let r = etat.http.post(format!("{}/api/mistid/outfit", etat.config.site)).bearer_auth(jeton).json(&corps).timeout(Duration::from_secs(8)).send().await;
    r.is_ok_and(|r| r.status().is_success())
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

/// Pivot, angle autour de x, angle autour de z, balancement (de, à) des jambes.
type Pose = (Vec3, f32, f32, Option<(f32, f32)>);

/// Pose assise au bord du nuage (dessinée dans Blockbench) : les jambes pendent dans le vide et
/// se balancent (pivot aux hanches), les bras tombent un peu en arrière et écartés, les mains
/// posées sur le nuage (pivot aux épaules). Rend le pivot (x, y, z), l'angle autour de x et
/// celui autour de z, et pour une jambe son balancement (angles autour de x, de-à).
fn pose_assise(nom: &str, centre: Vec3) -> Option<Pose> {
    let (x, _, z) = centre;
    let droite = x < 0.0;
    if nom.starts_with("jambe") || nom.starts_with("pantalon") {
        let balance = if droite { (14.0, 32.0) } else { (30.0, 12.0) };
        Some(((x, 20.0, z), balance.0, 0.0, Some(balance)))
    } else if nom.starts_with("bras") || nom.starts_with("manche") {
        Some(((x, 10.0, z), -6.0, if droite { 4.0 } else { -4.0 }, None))
    } else {
        None
    }
}

/// Le nuage, cube par cube, tel que dessiné dans Blockbench (de, à), en pixels de Blockbench :
/// y vers le haut, les pieds debout à 0, l'avant vers -z. Le joueur est assis sur son bord avant.
type Vec3 = (f32, f32, f32);
const NUAGE: [(Vec3, Vec3); 15] = [
    // le bord où il est assis : sous lui (au-dessus des hanches), derrière l'avant des cuisses
    ((-10.0, 12.0, 0.5 - RECUL), (10.0, 13.2, 4.0)),
    ((-14.0, 4.0, 2.2), (14.0, 12.0, 16.0)),
    ((-17.0, 6.0, 4.0), (-13.0, 11.0, 14.0)),
    ((13.0, 5.0, 3.0), (17.0, 10.0, 12.0)),
    ((-12.0, 12.0, 6.0), (-5.0, 15.0, 13.0)),
    ((6.0, 12.0, 8.0), (12.0, 14.0, 14.0)),
    ((-4.0, 12.0, 10.0), (5.0, 16.0, 16.0)),
    ((-9.0, 2.0, 5.0), (8.0, 4.0, 13.0)),
    ((-16.0, 7.0, 0.5), (-8.0, 12.0, 2.2)),
    ((8.0, 6.0, 0.5), (15.0, 11.5, 2.2)),
    ((-6.0, 5.0, 1.0), (7.0, 9.0, 2.2)),
    ((-13.0, 2.5, 3.0), (-3.0, 4.0, 12.0)),
    ((-15.0, 11.0, 5.0), (-11.0, 13.0, 12.0)),
    ((-11.0, 5.0, 16.0), (10.0, 11.0, 19.0)),
    ((-9.0, 14.0, 12.0), (-2.0, 17.0, 17.0)),
];

/// Un cube de Blockbench en centre et taille, en pixels du skin (y vers le bas, la tête en haut à
/// 0, l'avant vers +z).
/// Le nuage est reculé de `RECUL` (vers l'arrière) : son bord avant passe derrière les jambes, qui
/// pendent devant lui sans le traverser.
const RECUL: f32 = 2.6;

fn cube_du_nuage((de, a): (Vec3, Vec3)) -> (Vec3, Vec3) {
    (
        (-(de.0 + a.0) / 2.0, 32.0 - (de.1 + a.1) / 2.0, -(de.2 + a.2) / 2.0 - RECUL),
        (a.0 - de.0, a.1 - de.1, a.2 - de.2),
    )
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
            if let Some(((px, py, pz), rx, rz, balance)) = pose_assise(b.nom, b.centre) {
                let pose = |rx: f32| {
                    let mut a = format!(
                        "translate3d({}px,{}px,{}px) rotateX({rx}deg) rotateZ({rz}deg) translate3d({}px,{}px,{}px)",
                        px * S,
                        (py - 16.0) * S,
                        pz * S,
                        (x - px) * S,
                        (y - py) * S,
                        (z - pz) * S
                    );
                    if b.dessus {
                        let _ = write!(a, " scale3d({},{},{})", (l + 1.0) / l, (h + 1.0) / h, (p + 1.0) / p);
                    }
                    if b.miroir {
                        a.push_str(" scaleX(-1)");
                    }
                    a
                };
                let _ = write!(s, ".assis.j-{var} .m-{}{{transform:{}}}", b.nom, pose(rx));
                // les jambes qui pendent se balancent, l'une après l'autre
                if let Some((de, a)) = balance {
                    let _ = write!(
                        s,
                        "@keyframes bal-{var}-{n}{{from{{transform:{}}}to{{transform:{}}}}}.assis.j-{var} .m-{n}{{animation:bal-{var}-{n} 2.6s ease-in-out infinite alternate}}",
                        pose(de),
                        pose(a),
                        n = b.nom
                    );
                }
            }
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
    for (i, ((x, y, z), (l, h, p))) in NUAGE.iter().map(|c| cube_du_nuage(*c)).enumerate() {
        let _ = write!(s, ".nb-{i}{{transform:translate3d({}px,{}px,{}px)}}", x * S, (y - 16.0) * S, z * S);
        let faces = [
            ("dessus", l, p, format!("rotateX(90deg) translateZ({}px)", h / 2.0 * S)),
            ("dessous", l, p, format!("rotateX(-90deg) translateZ({}px)", h / 2.0 * S)),
            ("droite", p, h, format!("rotateY(-90deg) translateZ({}px)", l / 2.0 * S)),
            ("avant", l, h, format!("translateZ({}px)", p / 2.0 * S)),
            ("gauche", p, h, format!("rotateY(90deg) translateZ({}px)", l / 2.0 * S)),
            ("arriere", l, h, format!("rotateY(180deg) translateZ({}px)", p / 2.0 * S)),
        ];
        for (face, fl, fh, tr) in faces {
            let _ = write!(
                s,
                ".nb-{i} .nf-{face}{{width:{w}px;height:{hh}px;margin:{mt}px 0 0 {ml}px;transform:{tr}}}",
                w = fl * S,
                hh = fh * S,
                mt = -fh / 2.0 * S,
                ml = -fl / 2.0 * S,
            );
        }
    }
    s
}

/// Le nuage en voxels, sous le joueur assis.
fn nuage() -> Markup {
    html! {
        div.nuage {
            @for i in 0..NUAGE.len() {
                div class={ "nb nb-" (i) } {
                    @for face in ["dessus", "dessous", "droite", "avant", "gauche", "arriere"] { div class={ "nf nf-" (face) } {} }
                }
            }
        }
    }
}

/// Le joueur en 3D, habillé de `skin` (adresse servie par Mistly ID).
/// `portes` : les cosmétiques qu'il porte (`tenue::porte`).
pub fn joueur(url: &str, s: &Skin, portes: &[Markup]) -> Markup {
    let var = variante(s.fin, s.ancien);
    let liste = boites(s.fin, s.ancien);
    html! {
        // assis sur un nuage qui flotte
        div.flotte aria-hidden="true" {
            div class={ "joueur assis j-" (var) } {
                @for b in &liste {
                    div class={ "m m-" (b.nom) } {
                        @for (face, _, _, _) in faces(b) {
                            div class={ "f f-" (face) } { img src=(url) alt="" draggable="false"; }
                        }
                    }
                }
                @for c in portes { (c) }
                (nuage())
            }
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
        // assis : les jambes pendent depuis les hanches et se balancent
        assert!(css.contains(".assis.j-c .m-jambe-d{transform:translate3d(-20px,40px,0px) rotateX(14deg) rotateZ(0deg) translate3d(0px,60px,0px)}"));
        assert!(css.contains("@keyframes bal-c-jambe-g{"));
        assert!(css.contains(".nb-0 .nf-dessus{"));
    }
}
