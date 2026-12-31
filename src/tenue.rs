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
//! Les cosmétiques portés, en 3D CSS sur le joueur de la page du compte. Leurs formes sont les
//! modèles Blockbench de mistly.cc (`public/models/*.bbmodel` de Mistly-Web, ceux que le mod
//! reprend), copiés dans `public/cosmetiques/` sans leur texture (géométrie seulement), et leurs
//! textures celles du mod. Rien n'est lu ailleurs : tout est compilé dans le binaire.
//! Les cornes, l'auréole et les ailes d'ange et de démon n'existent que dans le mod : leur forme est
//! celle de son `Shapes.java` (parties et boîtes, y vers le bas, le cou à 0, l'avant vers -z).
//! Les mêmes faces servent aux vignettes de la garde-robe (`apercu.rs`).
//!
//! Chaque face d'un cube devient un `div` posé par une `matrix3d` calculée ici (rotations des
//! groupes et des cubes de Blockbench, ordre ZYX), avec la texture découpée par les UV du modèle.
//! Blockbench a y vers le haut et l'avant vers -z ; la page a y vers le bas et l'avant vers +z :
//! (x, y, z) devient (-x, 16 - y, -z), en pixels du skin (S px chacun).

use maud::{Markup, html};
use serde_json::Value;
use std::fmt::Write;
use std::sync::OnceLock;

/// Pixels CSS par pixel du skin (comme `profil.rs`).
pub const S: f32 = 10.0;

pub type V3 = [f32; 3];

/// Une transformation affine : rotation puis translation.
#[derive(Clone, Copy)]
pub struct Affine {
    r: [[f32; 3]; 3],
    t: V3,
}

impl Affine {
    pub const ID: Affine = Affine { r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };

    fn dir(&self, d: V3) -> V3 {
        let r = &self.r;
        [
            r[0][0] * d[0] + r[0][1] * d[1] + r[0][2] * d[2],
            r[1][0] * d[0] + r[1][1] * d[1] + r[1][2] * d[2],
            r[2][0] * d[0] + r[2][1] * d[1] + r[2][2] * d[2],
        ]
    }

    fn point(&self, p: V3) -> V3 {
        let d = self.dir(p);
        [d[0] + self.t[0], d[1] + self.t[1], d[2] + self.t[2]]
    }

    /// `self` après `o` (o d'abord).
    fn apres(&self, o: &Affine) -> Affine {
        let mut r = [[0.0; 3]; 3];
        for (i, ligne) in r.iter_mut().enumerate() {
            for (j, case) in ligne.iter_mut().enumerate() {
                *case = (0..3).map(|k| self.r[i][k] * o.r[k][j]).sum();
            }
        }
        Affine { r, t: self.point(o.t) }
    }

    /// Rotation de Blockbench (degrés, ordre ZYX : x d'abord) autour de `origine`.
    pub fn pivot(origine: V3, rotation: V3) -> Affine {
        let rot = Affine::rotation(rotation.map(f32::to_radians));
        let vers = Affine { t: origine, ..Affine::ID };
        let retour = Affine { t: origine.map(|v| -v), ..Affine::ID };
        vers.apres(&rot).apres(&retour)
    }

    /// Plus petit, posé en `t` (le Minime).
    pub fn echelle(k: f32, t: V3) -> Affine {
        Affine { r: [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], t }
    }

    /// Rotation en radians, x d'abord, puis y, puis z.
    fn rotation([a, b, c]: V3) -> Affine {
        let rx = [[1.0, 0.0, 0.0], [0.0, a.cos(), -a.sin()], [0.0, a.sin(), a.cos()]];
        let ry = [[b.cos(), 0.0, b.sin()], [0.0, 1.0, 0.0], [-b.sin(), 0.0, b.cos()]];
        let rz = [[c.cos(), -c.sin(), 0.0], [c.sin(), c.cos(), 0.0], [0.0, 0.0, 1.0]];
        let m = |r| Affine { r, t: [0.0; 3] };
        m(rz).apres(&m(ry)).apres(&m(rx))
    }
}

/// Une face posée : sa `matrix3d`, sa taille et son coin dans la texture (en pixels CSS).
pub struct Face {
    pub matrice: [f32; 16],
    pub largeur: f32,
    pub hauteur: f32,
    pub u: f32,
    pub v: f32,
}

impl Face {
    /// La face dont les coins A (u1, v1), B (u2, v1) et D (u1, v2) sont donnés dans la page, avec sa
    /// normale. None : aire nulle.
    fn poser([a, b, d]: [V3; 3], n: V3, [u1, v1, u2, v2]: [f32; 4]) -> Option<Face> {
        let nul = |p: V3| (0..3).all(|i| (p[i] - a[i]).abs() < 1e-3);
        if (u2 - u1).abs() < 1e-4 || (v2 - v1).abs() < 1e-4 || nul(b) || nul(d) {
            return None;
        }
        let point = |uu: f32, vv: f32| {
            let (su, sv) = ((uu - u1) / (u2 - u1), (vv - v1) / (v2 - v1));
            [0, 1, 2].map(|i| a[i] + su * (b[i] - a[i]) + sv * (d[i] - a[i]))
        };
        let (umin, umax, vmin, vmax) = (u1.min(u2), u1.max(u2), v1.min(v2), v1.max(v2));
        let (p0, pu, pv) = (point(umin, vmin), point(umax, vmin), point(umin, vmax));
        let (largeur, hauteur) = ((umax - umin) * S, (vmax - vmin) * S);
        let x = [0, 1, 2].map(|i| (pu[i] - p0[i]) / largeur);
        let y = [0, 1, 2].map(|i| (pv[i] - p0[i]) / hauteur);
        Some(Face {
            matrice: [x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, n[0], n[1], n[2], 0.0, p0[0], p0[1], p0[2], 1.0],
            largeur,
            hauteur,
            u: umin * S,
            v: vmin * S,
        })
    }
}

struct Modele {
    nom: &'static str,
    largeur_texture: f32,
    faces: Vec<Face>,
}

fn v3(v: &Value) -> V3 {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap_or(0.0) as f32)
}

/// Les coins A (u1, v1), B (u2, v1), D (u1, v2) d'une face de Blockbench et sa normale.
fn coins(face: &str, f: V3, t: V3) -> Option<(V3, V3, V3, V3)> {
    let [fx, fy, fz] = f;
    let [tx, ty, tz] = t;
    Some(match face {
        "north" => ([tx, ty, fz], [fx, ty, fz], [tx, fy, fz], [0.0, 0.0, -1.0]),
        "south" => ([fx, ty, tz], [tx, ty, tz], [fx, fy, tz], [0.0, 0.0, 1.0]),
        "east" => ([tx, ty, tz], [tx, ty, fz], [tx, fy, tz], [1.0, 0.0, 0.0]),
        "west" => ([fx, ty, fz], [fx, ty, tz], [fx, fy, fz], [-1.0, 0.0, 0.0]),
        "up" => ([fx, ty, fz], [tx, ty, fz], [fx, ty, tz], [0.0, 1.0, 0.0]),
        "down" => ([fx, fy, tz], [tx, fy, tz], [fx, fy, fz], [0.0, -1.0, 0.0]),
        _ => return None,
    })
}

/// Un cube devient ses faces visibles (aire non nulle).
fn faces_du_cube(e: &Value, m: &Affine, faces: &mut Vec<Face>) {
    let gonfle = e["inflate"].as_f64().unwrap_or(0.0) as f32;
    let f = v3(&e["from"]).map(|v| v - gonfle);
    let t = v3(&e["to"]).map(|v| v + gonfle);
    let m = m.apres(&Affine::pivot(v3(&e["origin"]), v3(&e["rotation"])));
    let page = |p: V3| [-p[0] * S, (16.0 - p[1]) * S, -p[2] * S];
    for nom in ["north", "south", "east", "west", "up", "down"] {
        let Some(uv) = e["faces"][nom]["uv"].as_array() else { continue };
        let uv: Vec<f32> = uv.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).collect();
        let [u1, v1, u2, v2] = uv[..] else { continue };
        let Some((a, b, d, n)) = coins(nom, f, t) else { continue };
        let n = m.dir(n).map(|v| -v);
        faces.extend(Face::poser([a, b, d].map(|p| page(m.point(p))), n, [u1, v1, u2, v2]));
    }
}

/// Une partie du modèle du jeu : son parent (-1 : aucun), son pivot depuis celui du parent et sa
/// rotation (radians).
pub type Partie = (i32, V3, V3);

/// Une boîte du modèle du jeu, dans sa partie.
pub struct Boite {
    pub partie: usize,
    pub uv: (f32, f32),
    pub miroir: bool,
    pub coin: V3,
    pub taille: V3,
    pub gonfle: f32,
}

/// Les faces d'un modèle du jeu (patron de texture des boîtes de Minecraft).
pub fn faces_du_jeu(parties: &[Partie], boites: &[Boite], base: &Affine) -> Vec<Face> {
    let mut poses: Vec<Affine> = Vec::with_capacity(parties.len());
    for (parent, pivot, rotation) in parties {
        let ici = Affine { t: *pivot, ..Affine::rotation(*rotation) };
        poses.push(usize::try_from(*parent).ok().and_then(|p| poses.get(p)).unwrap_or(base).apres(&ici));
    }
    let mut faces = Vec::new();
    for b in boites {
        let m = &poses[b.partie];
        let [w, h, d] = b.taille;
        let (de, a) = (b.coin.map(|c| c - b.gonfle), [0, 1, 2].map(|i| b.coin[i] + b.taille[i] + b.gonfle));
        let (x0, x1) = if b.miroir { (a[0], de[0]) } else { (de[0], a[0]) };
        let (u, v) = b.uv;
        let (haut, bas) = (v + d, v + d + h);
        // coins (u1, v1), (u2, v1), (u1, v2), normale, patron
        let six = [
            ([[x0, de[1], a[2]], [x1, de[1], a[2]], [x0, de[1], de[2]]], [0.0, -1.0, 0.0], [u + d, v, u + d + w, haut]),
            ([[x0, a[1], de[2]], [x1, a[1], de[2]], [x0, a[1], a[2]]], [0.0, 1.0, 0.0], [u + d + w, haut, u + d + 2.0 * w, v]),
            ([[x0, de[1], a[2]], [x0, de[1], de[2]], [x0, a[1], a[2]]], [-1.0, 0.0, 0.0], [u, haut, u + d, bas]),
            ([[x0, de[1], de[2]], [x1, de[1], de[2]], [x0, a[1], de[2]]], [0.0, 0.0, -1.0], [u + d, haut, u + d + w, bas]),
            ([[x1, de[1], de[2]], [x1, de[1], a[2]], [x1, a[1], de[2]]], [1.0, 0.0, 0.0], [u + d + w, haut, u + 2.0 * d + w, bas]),
            ([[x1, de[1], a[2]], [x0, de[1], a[2]], [x1, a[1], a[2]]], [0.0, 0.0, 1.0], [u + 2.0 * d + w, haut, u + 2.0 * d + 2.0 * w, bas]),
        ];
        // une membrane sans épaisseur : une seule face, visible des deux côtés
        for (coins, n, uv) in six.into_iter().take(if d == 0.0 { 5 } else { 6 }) {
            let page = |p: V3| {
                let [x, y, z] = m.point(p);
                [x * S, (y - 8.0) * S, -z * S]
            };
            let [nx, ny, nz] = m.dir(n);
            faces.extend(Face::poser(coins.map(page), [nx, ny, -nz], uv));
        }
    }
    faces
}

/// Parcourt l'arbre de Blockbench : groupes (avec leur rotation) et cubes. Ce qui sert seulement
/// de repère dans Blockbench (`ref…`, l'aperçu des élytres) n'est pas gardé.
fn parcourir(noeud: &Value, modele: &Value, m: &Affine, faces: &mut Vec<Face>) {
    let ignore = |nom: &str| nom.starts_with("ref") || nom.starts_with("elytra");
    if let Some(uuid) = noeud.as_str() {
        if let Some(e) = modele["elements"].as_array().and_then(|l| l.iter().find(|e| e["uuid"] == uuid))
            && !ignore(e["name"].as_str().unwrap_or(""))
            && e["export"].as_bool() != Some(false)
        {
            faces_du_cube(e, m, faces);
        }
        return;
    }
    let uuid = noeud["uuid"].as_str().unwrap_or("");
    let groupe = modele["groups"].as_array().and_then(|l| l.iter().find(|g| g["uuid"] == uuid)).unwrap_or(noeud);
    if ignore(groupe["name"].as_str().unwrap_or("")) || groupe["export"].as_bool() == Some(false) {
        return;
    }
    let m = m.apres(&Affine::pivot(v3(&groupe["origin"]), v3(&groupe["rotation"])));
    for enfant in noeud["children"].as_array().into_iter().flatten() {
        parcourir(enfant, modele, &m, faces);
    }
}

fn charger(nom: &'static str, json: &str, base: Affine) -> Modele {
    let modele: Value = serde_json::from_str(json).expect("modèle de cosmétique");
    let mut faces = Vec::new();
    for noeud in modele["outliner"].as_array().into_iter().flatten() {
        parcourir(noeud, &modele, &base, &mut faces);
    }
    let largeur_texture = modele["resolution"]["width"].as_f64().unwrap_or(64.0) as f32 * S;
    Modele { nom, largeur_texture, faces }
}

/// Un modèle du mod (`{"texture":[l,h],"parts":[[parent,x,y,z,rx,ry,rz]…],"boxes":[[partie,u,v,miroir,x,y,z,l,h,p]…]}`).
fn charger_du_jeu(nom: &'static str, json: &str) -> Modele {
    let modele: Value = serde_json::from_str(json).expect("modèle de cosmétique");
    let lignes = |cle: &str| -> Vec<Vec<f32>> { modele[cle].as_array().into_iter().flatten().map(|l| l.as_array().into_iter().flatten().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).collect() };
    let parties: Vec<Partie> = lignes("parts").iter().map(|l| (l[0] as i32, [l[1], l[2], l[3]], [l[4], l[5], l[6]])).collect();
    let boites: Vec<Boite> = lignes("boxes")
        .iter()
        .map(|l| Boite { partie: l[0] as usize, uv: (l[1], l[2]), miroir: l[3] != 0.0, coin: [l[4], l[5], l[6]], taille: [l[7], l[8], l[9]], gonfle: 0.0 })
        .collect();
    let largeur_texture = modele["texture"][0].as_f64().unwrap_or(64.0) as f32 * S;
    Modele { nom, largeur_texture, faces: faces_du_jeu(&parties, &boites, &Affine::ID) }
}

/// Les élytres repliées, comme au repos dans le jeu (textures des capes, 64×32).
fn elytres(nom: &'static str, base: &Affine) -> Modele {
    let aile = |x: f32, rz: f32| (-1, [x, 0.0, 2.0], [0.2618, 0.0, rz]);
    let boite = |partie: usize, x: f32| Boite { partie, uv: (22.0, 0.0), miroir: partie == 1, coin: [x, 0.0, 0.0], taille: [10.0, 20.0, 2.0], gonfle: 1.0 };
    Modele { nom, largeur_texture: 64.0 * S, faces: faces_du_jeu(&[aile(5.0, -0.2618), aile(-5.0, 0.2618)], &[boite(0, -10.0), boite(1, 0.0)], base) }
}

/// Le corps d'un joueur dans le modèle du jeu : (partie, boîte de base ou couche du dessus).
/// `assis` : la pose du Minime sur l'épaule.
pub fn corps(fin: bool, ancien: bool, assis: bool, base: &Affine) -> (Vec<Face>, Vec<Face>) {
    let l = if fin { 3.0 } else { 4.0 };
    let (bras, bras_z, jambe, jambe_z) = if assis { (-0.75, 0.12, -1.25, 0.38) } else { (0.0, 0.06, 0.0, 0.0) };
    let parties: [Partie; 6] = [
        (-1, [0.0; 3], [0.0; 3]),
        (-1, [0.0; 3], [0.0; 3]),
        (-1, [-5.0, 2.0, 0.0], [bras, 0.0, bras_z]),
        (-1, [5.0, 2.0, 0.0], [bras, 0.0, -bras_z]),
        (-1, [-2.0, 12.0, 0.0], [jambe, 0.0, jambe_z]),
        (-1, [2.0, 12.0, 0.0], [jambe, 0.0, -jambe_z]),
    ];
    // partie, coin, taille, patron de base, patron du dessus
    type Forme = (usize, V3, V3, (f32, f32), (f32, f32));
    let formes: [Forme; 6] = [
        (0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], (0.0, 0.0), (32.0, 0.0)),
        (1, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], (16.0, 16.0), (16.0, 32.0)),
        (2, [1.0 - l, -2.0, -2.0], [l, 12.0, 4.0], (40.0, 16.0), (40.0, 32.0)),
        (3, [-1.0, -2.0, -2.0], [l, 12.0, 4.0], if ancien { (40.0, 16.0) } else { (32.0, 48.0) }, (48.0, 48.0)),
        (4, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], (0.0, 16.0), (0.0, 32.0)),
        (5, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], if ancien { (0.0, 16.0) } else { (16.0, 48.0) }, (0.0, 48.0)),
    ];
    let faire = |dessus: bool| {
        let boites: Vec<Boite> = formes
            .iter()
            // l'ancien format n'a de couche du dessus que sur la tête
            .filter(|f| !dessus || !ancien || f.0 == 0)
            .map(|&(partie, coin, taille, uv, uv2)| Boite {
                partie,
                uv: if dessus { uv2 } else { uv },
                miroir: ancien && !dessus && (partie == 3 || partie == 5),
                coin,
                taille,
                gonfle: if !dessus { 0.0 } else if partie == 0 { 0.5 } else { 0.25 },
            })
            .collect();
        faces_du_jeu(&parties, &boites, base)
    };
    (faire(false), faire(true))
}

/// Où est assis le Minime : ses hanches sur l'épaule (`cote` : 1 la gauche, -1 la droite).
fn epaule(cote: f32) -> Affine {
    const K: f32 = 0.38;
    Affine::echelle(K, [7.0 * cote, -0.4 - 12.0 * K, 0.6])
}

fn minime(nom: &'static str, fin: bool, cote: f32) -> Modele {
    let (mut faces, dessus) = corps(fin, false, true, &epaule(cote));
    faces.extend(dessus);
    Modele { nom, largeur_texture: 64.0 * S, faces }
}

/// Une cape attachée aux épaules, levée de `angle` degrés. Retournée : le modèle a son dessin du
/// côté du dos, le jeu le montre à l'extérieur.
fn cape(angle: f32) -> Affine {
    Affine::pivot([0.0, 24.0, 2.5], [angle, 0.0, 0.0]).apres(&Affine::pivot([0.0, 0.0, 2.5], [0.0, 180.0, 0.0]))
}

fn modeles() -> &'static [Modele] {
    static M: OnceLock<Vec<Modele>> = OnceLock::new();
    M.get_or_init(|| {
        // la cape, assis : rabattue vers l'arrière depuis les épaules, posée sur le nuage
        let cape = cape(-38.0);
        let elytres_assis = Affine::pivot([0.0, 0.0, 2.5], [38.0, 0.0, 0.0]);
        let mut animee = charger("cape_animee", include_str!("../public/cosmetiques/early_cape.json"), cape);
        // ces textures ne gardent que la cape (22×17), une image sous l'autre
        animee.largeur_texture = 22.0 * S;
        vec![
            animee,
            elytres("elytres", &elytres_assis),
            charger_du_jeu("demon_horns", include_str!("../public/cosmetiques/demon_horns.json")),
            charger_du_jeu("halo", include_str!("../public/cosmetiques/halo.json")),
            charger_du_jeu("dark_shades", include_str!("../public/cosmetiques/dark_shades.json")),
            charger_du_jeu("demon_wings", include_str!("../public/cosmetiques/demon_wings.json")),
            charger_du_jeu("angel_wings", include_str!("../public/cosmetiques/angel_wings.json")),
            minime("minime-cg", false, 1.0),
            minime("minime-cd", false, -1.0),
            minime("minime-fg", true, 1.0),
            minime("minime-fd", true, -1.0),
            charger("cape", include_str!("../public/cosmetiques/early_cape.json"), cape),
            charger("bunny", include_str!("../public/cosmetiques/bunny.json"), Affine::ID),
            charger("christmas_hat", include_str!("../public/cosmetiques/christmas_hat.json"), Affine::ID),
            charger("cloudly", include_str!("../public/cosmetiques/cloudly.json"), Affine::ID),
            charger("witch_hat", include_str!("../public/cosmetiques/witch_hat.json"), Affine::ID),
            charger("mist_wings", include_str!("../public/cosmetiques/mist_wings.json"), Affine::ID),
        ]
    })
}

/// Couleurs des ailes (celles du site et du mod).
const TEINTES: [&str; 7] = ["misty", "crimson", "amethyst", "jade", "gold", "shadow", "snow"];

/// Le modèle et la texture (servie par `/assets/…`) d'un cosmétique du catalogue. None : inconnu
/// ici (ou le Minime, qui prend le skin du joueur).
fn forme(id: &str, teinte: &str) -> Option<(&'static str, String)> {
    let teinte = TEINTES.iter().find(|t| **t == teinte).unwrap_or(&TEINTES[0]);
    Some(match id {
        "misty_cape" | "early_cape" => ("cape", format!("cosm-{id}.png")),
        "team_cape" | "shattered_cape" => ("cape_animee", format!("cosm-{id}.png")),
        "misty_elytra" => ("elytres", "cosm-misty_cape.png".into()),
        "bunny" | "christmas_hat" | "cloudly" | "witch_hat" | "demon_horns" | "halo" | "dark_shades" | "demon_wings" | "angel_wings" => (modeles().iter().find(|m| m.nom == id)?.nom, format!("cosm-{id}.png")),
        "mist_wings" => ("mist_wings", format!("cosm-mist_wings-{teinte}.png")),
        _ => return None,
    })
}

/// Le cosmétique `id` porté par le joueur en 3D (à mettre dans son `.joueur`). `option` : la couleur
/// des ailes, ou l'épaule du Minime ; `skin` : l'adresse du skin du joueur et ses bras (fins ou non).
pub fn porte(id: &str, option: &str, skin: (&str, bool)) -> Option<Markup> {
    let (nom, image, texture) = if id == "minime" {
        let nom = match (skin.1, option == "left") {
            (false, true) => "minime-cg",
            (false, false) => "minime-cd",
            (true, true) => "minime-fg",
            (true, false) => "minime-fd",
        };
        (nom, skin.0.to_string(), "")
    } else {
        let (nom, texture) = forme(id, option)?;
        (nom, format!("/assets/{texture}?v={}", crate::pages::VERSION_STYLE.as_str()), id)
    };
    let m = modeles().iter().find(|m| m.nom == nom)?;
    Some(html! {
        div class={ "cz cz-" (nom) " ct-" (texture) } {
            @for i in 0..m.faces.len() {
                div class={ "cf cf-" (i) } { img src=(image) alt="" draggable="false"; }
            }
        }
    })
}

/// Pour les vignettes : les faces du cosmétique sur un joueur debout, et sa texture. Une cape tombe
/// presque droite (sur la page, le joueur est assis : elle est rabattue).
pub fn debout(id: &str, teinte: &str) -> Option<(&'static [Face], f32, String)> {
    static DEBOUT: OnceLock<[Modele; 3]> = OnceLock::new();
    let (nom, texture) = forme(id, teinte)?;
    let [cape, animee, elytre] = DEBOUT.get_or_init(|| {
        let json = include_str!("../public/cosmetiques/early_cape.json");
        let base = cape(-9.0);
        let mut animee = charger("cape_animee", json, base);
        animee.largeur_texture = 22.0 * S;
        [charger("cape", json, base), animee, elytres("elytres", &Affine::ID)]
    });
    let m = match nom {
        "cape" => cape,
        "cape_animee" => animee,
        "elytres" => elytre,
        _ => modeles().iter().find(|m| m.nom == nom)?,
    };
    Some((&m.faces, m.largeur_texture / S, texture))
}

/// Le Minime sur l'épaule d'un joueur debout : sa base et sa couche du dessus.
pub fn minime_debout(fin: bool, ancien: bool, gauche: bool) -> (Vec<Face>, Vec<Face>) {
    corps(fin, ancien, true, &epaule(if gauche { 1.0 } else { -1.0 }))
}

/// Un cosmétique qui a une forme ici ?
pub fn connu(id: &str) -> bool {
    id == "minime" || forme(id, "").is_some()
}

/// Se porte dans le dos : une cape, des élytres ou des ailes ?
pub fn dans_le_dos(id: &str) -> bool {
    id.ends_with("_cape") || id.ends_with("_elytra") || id.ends_with("_wings")
}

/// Une option de ce cosmétique : une couleur d'ailes, ou une épaule du Minime ?
pub fn option_connue(id: &str, option: &str) -> bool {
    match id {
        "mist_wings" => TEINTES.contains(&option),
        "minime" => matches!(option, "left" | "right"),
        _ => false,
    }
}

/// Les règles CSS des cosmétiques (servies avec `style.css`).
pub fn css() -> String {
    let mut s = String::from(
        ".cz{position:absolute;left:0;top:0;transform-style:preserve-3d}.cz .cf{position:absolute;left:0;top:0;transform-origin:0 0;overflow:hidden}.cz .cf img{position:absolute;max-width:none;image-rendering:pixelated;user-select:none;pointer-events:none}\
         @keyframes cape-animee{to{transform:translateY(-100%)}}.ct-team_cape img{animation:cape-animee 1.68s steps(24) infinite}.ct-shattered_cape img{animation:cape-animee 1.68s steps(12) infinite}",
    );
    let n = |v: f32| {
        let r = (v * 10000.0).round() / 10000.0;
        if r == 0.0 { "0".to_string() } else { r.to_string() }
    };
    for m in modeles() {
        let _ = write!(s, ".cz-{} .cf img{{width:{}px}}", m.nom, n(m.largeur_texture));
        for (i, f) in m.faces.iter().enumerate() {
            let matrice: Vec<String> = f.matrice.iter().map(|v| n(*v)).collect();
            let _ = write!(
                s,
                ".cz-{nom} .cf-{i}{{width:{w}px;height:{h}px;transform:matrix3d({mat})}}.cz-{nom} .cf-{i} img{{left:{l}px;top:{t}px}}",
                nom = m.nom,
                w = n(f.largeur),
                h = n(f.hauteur),
                mat = matrice.join(","),
                l = n(-f.u),
                t = n(-f.v),
            );
        }
    }
    s
}

/// La texture d'un cosmétique (`/assets/cosm-…png`, liste fermée).
pub fn texture(fichier: &str) -> Option<&'static [u8]> {
    Some(match fichier {
        "cosm-misty_cape.png" => include_bytes!("../public/cosmetiques/misty_cape.png"),
        "cosm-early_cape.png" => include_bytes!("../public/cosmetiques/early_cape.png"),
        "cosm-team_cape.png" => include_bytes!("../public/cosmetiques/team_cape.png"),
        "cosm-shattered_cape.png" => include_bytes!("../public/cosmetiques/shattered_cape.png"),
        "cosm-demon_horns.png" => include_bytes!("../public/cosmetiques/demon_horns.png"),
        "cosm-halo.png" => include_bytes!("../public/cosmetiques/halo.png"),
        "cosm-dark_shades.png" => include_bytes!("../public/cosmetiques/dark_shades.png"),
        "cosm-demon_wings.png" => include_bytes!("../public/cosmetiques/demon_wings.png"),
        "cosm-angel_wings.png" => include_bytes!("../public/cosmetiques/angel_wings.png"),
        "cosm-bunny.png" => include_bytes!("../public/cosmetiques/bunny.png"),
        "cosm-christmas_hat.png" => include_bytes!("../public/cosmetiques/christmas_hat.png"),
        "cosm-cloudly.png" => include_bytes!("../public/cosmetiques/cloudly.png"),
        "cosm-witch_hat.png" => include_bytes!("../public/cosmetiques/witch_hat.png"),
        "cosm-mist_wings-misty.png" => include_bytes!("../public/cosmetiques/mist_wings-misty.png"),
        "cosm-mist_wings-crimson.png" => include_bytes!("../public/cosmetiques/mist_wings-crimson.png"),
        "cosm-mist_wings-amethyst.png" => include_bytes!("../public/cosmetiques/mist_wings-amethyst.png"),
        "cosm-mist_wings-jade.png" => include_bytes!("../public/cosmetiques/mist_wings-jade.png"),
        "cosm-mist_wings-gold.png" => include_bytes!("../public/cosmetiques/mist_wings-gold.png"),
        "cosm-mist_wings-shadow.png" => include_bytes!("../public/cosmetiques/mist_wings-shadow.png"),
        "cosm-mist_wings-snow.png" => include_bytes!("../public/cosmetiques/mist_wings-snow.png"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modeles_charges() {
        for m in modeles() {
            assert!(!m.faces.is_empty(), "{}", m.nom);
        }
        // la cape : un cube de 10×16×1, 6 faces ; les repères de Blockbench ne sont pas gardés
        assert_eq!(modeles().iter().find(|m| m.nom == "cape").unwrap().faces.len(), 6);
        let css = css();
        assert!(!css.contains("NaN") && !css.replace("infinite", "").contains("inf"));
        let skin = ("/account/skin/Kim", false);
        // tout le catalogue de mistly.cc a une forme ici
        for id in ["misty_cape", "misty_elytra", "early_cape", "team_cape", "shattered_cape", "cloudly", "bunny", "christmas_hat", "witch_hat", "demon_horns", "halo", "dark_shades", "mist_wings", "demon_wings", "angel_wings", "minime"] {
            assert!(porte(id, "", skin).is_some(), "{id}");
            assert!(id == "minime" || texture(&debout(id, "").unwrap().2).is_some(), "{id}");
        }
        assert!(porte("inconnu", "", skin).is_none());
        assert!(porte("minime", "left", skin).unwrap().into_string().contains("cz-minime-cg"));
        assert!(porte("mist_wings", "<x>", skin).unwrap().into_string().contains("cosm-mist_wings-misty.png"));
        assert!(texture("../secret").is_none());
    }

    #[test]
    fn pivot_zyx() {
        // 90° autour de x : +y devient +z
        let m = Affine::pivot([0.0; 3], [90.0, 0.0, 0.0]);
        let p = m.point([0.0, 1.0, 0.0]);
        assert!(p[1].abs() < 1e-5 && (p[2] - 1.0).abs() < 1e-5);
    }
}
