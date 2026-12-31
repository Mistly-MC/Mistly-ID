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
//! Les vignettes de la garde-robe : le joueur (son skin) qui porte un cosmétique, dessiné ici en
//! PNG. La page n'a donc ni script, ni des centaines de faces 3D : une image par cosmétique.
//!
//! Un petit rendu 3D : projection orthographique, tampon de profondeur, textures au plus proche
//! (pixel art), deux fois trop grand puis réduit pour des bords lisses.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::profil::Skin;
use crate::tenue::{self, Affine, Face, S};

/// Côté de la vignette, en pixels.
const COTE: usize = 240;
const DUREE_CACHE: Duration = Duration::from_secs(600);
const MAX_CACHE: usize = 1_000;

pub struct Image {
    largeur: usize,
    hauteur: usize,
    pixels: Vec<[u8; 4]>,
}

impl Image {
    /// Décode un PNG (8 bits par couleur à la sortie), de 4096 pixels de côté au plus.
    pub fn lire(png: &[u8]) -> Option<Image> {
        let mut d = png::Decoder::new_with_limits(Cursor::new(png), png::Limits { bytes: 8 * 1024 * 1024 });
        d.set_transformations(png::Transformations::normalize_to_color8());
        let mut r = d.read_info().ok()?;
        if r.info().width > 4096 || r.info().height > 4096 {
            return None;
        }
        let mut octets = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut octets).ok()?;
        let octets = &octets[..info.buffer_size()];
        let pixels = match info.color_type {
            png::ColorType::Rgba => octets.as_chunks::<4>().0.to_vec(),
            png::ColorType::Rgb => octets.as_chunks::<3>().0.iter().map(|&[r, v, b]| [r, v, b, 255]).collect(),
            png::ColorType::GrayscaleAlpha => octets.as_chunks::<2>().0.iter().map(|&[g, a]| [g, g, g, a]).collect(),
            png::ColorType::Grayscale => octets.iter().map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return None,
        };
        Some(Image { largeur: info.width as usize, hauteur: info.height as usize, pixels })
    }

    /// Sans skin (mistly.cc injoignable) : un mannequin gris.
    fn mannequin() -> Image {
        Image { largeur: 64, hauteur: 64, pixels: (0..64 * 64).map(|i| if i % 64 >= 32 && i / 64 < 16 || (32..48).contains(&(i / 64)) || i / 64 >= 48 && !(16..48).contains(&(i % 64)) { [0; 4] } else { [104, 112, 138, 255] }).collect() }
    }

    fn png(&self) -> Option<Vec<u8>> {
        let mut sortie = Vec::new();
        let mut e = png::Encoder::new(&mut sortie, self.largeur as u32, self.hauteur as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().ok()?;
        w.write_image_data(self.pixels.as_flattened()).ok()?;
        w.finish().ok()?;
        Some(sortie)
    }
}

/// Un vieux skin (64×32) au format d'aujourd'hui (64×64), comme le fait le jeu : le bras et la jambe
/// gauches copient les droits, retournés, et une couche du chapeau sans aucune transparence (toute
/// noire) disparaît.
pub fn moderniser(png: &[u8]) -> Option<Vec<u8>> {
    let mut i = Image::lire(png).filter(|i| (i.largeur, i.hauteur) == (64, 32))?;
    let chapeau = |n: &usize| n % 64 >= 32 && n / 64 < 16;
    if !(0..i.pixels.len()).filter(chapeau).any(|n| i.pixels[n][3] < 128) {
        (0..i.pixels.len()).filter(chapeau).for_each(|n| i.pixels[n] = [0; 4]);
    }
    i.hauteur = 64;
    i.pixels.resize(64 * 64, [0; 4]);
    // x, y, décalage en x et en y, largeur, hauteur
    for (x, y, dx, dy, l, h) in [
        (4, 16, 16, 32, 4, 4),
        (8, 16, 16, 32, 4, 4),
        (0, 20, 24, 32, 4, 12),
        (4, 20, 16, 32, 4, 12),
        (8, 20, 8, 32, 4, 12),
        (12, 20, 16, 32, 4, 12),
        (44, 16, -8, 32, 4, 4),
        (48, 16, -8, 32, 4, 4),
        (40, 20, 0, 32, 4, 12),
        (44, 20, -8, 32, 4, 12),
        (48, 20, -16, 32, 4, 12),
        (52, 20, -8, 32, 4, 12),
    ] {
        for (a, b) in (0..h).flat_map(|b| (0..l).map(move |a| (a, b))) {
            let vers = (y + dy + b) * 64 + (x as i32 + dx) as usize + l - 1 - a;
            i.pixels[vers] = i.pixels[(y + b) * 64 + x + a];
        }
    }
    i.png()
}

/// Une série de faces avec sa texture (`largeur` : celle du patron, la texture peut être plus fine).
struct Objet<'a> {
    faces: &'a [Face],
    texture: &'a Image,
    largeur: f32,
    /// la couche de base du skin n'est jamais transparente, comme dans le jeu
    opaque: bool,
}

/// D'où on regarde : tourné autour de y puis de x (radians).
struct Vue {
    lacet: f32,
    tangage: f32,
}

impl Vue {
    fn voir(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (s, c) = self.lacet.sin_cos();
        let (x, z) = (c * x + s * z, c * z - s * x);
        let (s, c) = self.tangage.sin_cos();
        [x, c * y - s * z, s * y + c * z]
    }
}

/// Les coins d'une face, vus.
fn cadre(vue: &Vue, faces: &[Face], boite: &mut [f32; 4]) {
    for f in faces {
        let m = &f.matrice;
        for (a, b) in [(0.0, 0.0), (f.largeur, 0.0), (0.0, f.hauteur), (f.largeur, f.hauteur)] {
            let p = vue.voir([0, 1, 2].map(|i| m[12 + i] + a * m[i] + b * m[4 + i]));
            *boite = [boite[0].min(p[0]), boite[1].min(p[1]), boite[2].max(p[0]), boite[3].max(p[1])];
        }
    }
}

/// Dessine les objets, cadrés sur `boite` (dans la vue), avec une marge.
fn dessiner(vue: &Vue, objets: &[Objet], boite: [f32; 4]) -> Image {
    const N: usize = COTE * 2;
    let taille = (boite[2] - boite[0]).max(boite[3] - boite[1]).max(1.0);
    let k = N as f32 * 0.84 / taille;
    let (cx, cy) = ((boite[0] + boite[2]) / 2.0, (boite[1] + boite[3]) / 2.0);
    let mut couleur = vec![[0f32; 4]; N * N];
    let mut profondeur = vec![f32::MIN; N * N];
    // les pixels translucides (auréole, ailes de brume) : après tout le reste, du fond vers l'avant
    let mut voiles: Vec<(usize, f32, [f32; 4])> = Vec::new();
    for o in objets {
        let pas = o.texture.largeur as f32 / o.largeur;
        for f in o.faces {
            let m = &f.matrice;
            let sens = |i: usize| vue.voir([m[i], m[i + 1], m[i + 2]]);
            let (p0, ex, ey) = (vue.voir([m[12], m[13], m[14]]), sens(0), sens(4));
            let origine = [(p0[0] - cx) * k + N as f32 / 2.0, (p0[1] - cy) * k + N as f32 / 2.0];
            let (ux, uy, vx, vy) = (ex[0] * k, ex[1] * k, ey[0] * k, ey[1] * k);
            let det = ux * vy - uy * vx;
            if det.abs() < 1e-5 {
                continue;
            }
            let (l, h) = (f.largeur, f.hauteur);
            let xs = [0.0, ux * l, vx * h, ux * l + vx * h].map(|x| x + origine[0]);
            let ys = [0.0, uy * l, vy * h, uy * l + vy * h].map(|y| y + origine[1]);
            let bornes = |v: [f32; 4]| {
                let (min, max) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
                (min.floor().clamp(0.0, N as f32) as usize, max.ceil().clamp(0.0, N as f32) as usize)
            };
            let ((x0, x1), (y0, y1)) = (bornes(xs), bornes(ys));
            // lumière d'en haut à gauche, un peu devant ; une face vue de dos est éclairée pareil
            let n = [ex[1] * ey[2] - ex[2] * ey[1], ex[2] * ey[0] - ex[0] * ey[2], ex[0] * ey[1] - ex[1] * ey[0]];
            let norme = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() * if n[2] < 0.0 { -1.0 } else { 1.0 };
            let lumiere = 0.66 + 0.38 * ((n[0] * -0.35 + n[1] * -0.62 + n[2] * 0.70) / norme).max(0.0);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (dx, dy) = (x as f32 + 0.5 - origine[0], y as f32 + 0.5 - origine[1]);
                    let (a, b) = ((dx * vy - dy * vx) / det, (dy * ux - dx * uy) / det);
                    if a < 0.0 || b < 0.0 || a >= l || b >= h {
                        continue;
                    }
                    let (tx, ty) = (((f.u + a) / S * pas) as usize, ((f.v + b) / S * pas) as usize);
                    let Some(&[r, v, bl, al]) = o.texture.pixels.get(ty * o.texture.largeur + tx).filter(|_| tx < o.texture.largeur && ty < o.texture.hauteur) else { continue };
                    let al = if o.opaque { 255 } else { al };
                    let z = p0[2] + a * ex[2] + b * ey[2];
                    let i = y * N + x;
                    if al < 12 || z < profondeur[i] {
                        continue;
                    }
                    let c = [r, v, bl].map(|c| (c as f32 / 255.0 * lumiere).min(1.0));
                    if al > 240 {
                        profondeur[i] = z;
                        couleur[i] = [c[0], c[1], c[2], 1.0];
                    } else {
                        let al = al as f32 / 255.0;
                        voiles.push((i, z, [c[0] * al, c[1] * al, c[2] * al, al]));
                    }
                }
            }
        }
    }
    voiles.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (i, z, c) in voiles {
        if z >= profondeur[i] {
            let sous = couleur[i];
            couleur[i] = [0, 1, 2, 3].map(|j| c[j] + sous[j] * (1.0 - c[3]));
        }
    }
    let mut pixels = Vec::with_capacity(COTE * COTE);
    for y in 0..COTE {
        for x in 0..COTE {
            let mut somme = [0f32; 4];
            for i in [0, 1, N, N + 1] {
                let c = couleur[y * 2 * N + x * 2 + i];
                (0..4).for_each(|j| somme[j] += c[j] / 4.0);
            }
            let a = somme[3].max(1e-4);
            pixels.push([somme[0] / a, somme[1] / a, somme[2] / a, somme[3]].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8));
        }
    }
    Image { largeur: COTE, hauteur: COTE, pixels }
}

/// Les textures du mod, décodées une fois.
fn texture(fichier: &str) -> Option<Arc<Image>> {
    static T: OnceLock<Mutex<HashMap<String, Arc<Image>>>> = OnceLock::new();
    let mut t = T.get_or_init(Default::default).lock().unwrap();
    if let Some(i) = t.get(fichier) {
        return Some(i.clone());
    }
    let i = Arc::new(Image::lire(tenue::texture(fichier)?)?);
    t.insert(fichier.to_string(), i.clone());
    Some(i)
}

/// La vignette (PNG) de ce cosmétique, porté avec ce skin. `familier` : le skin choisi pour le Minime
/// (sinon celui du joueur). None : cosmétique inconnu.
pub fn vignette(skin: Option<&Skin>, id: &str, option: &str, familier: Option<&Skin>) -> Option<Vec<u8>> {
    let (fin, ancien) = skin.map_or((false, false), |s| (s.fin, s.ancien));
    let peindre = |s: Option<&Skin>| s.and_then(|s| Image::lire(&s.png)).filter(|i| i.largeur == 64 && (i.hauteur == 64 || i.hauteur == 32)).unwrap_or_else(Image::mannequin);
    let peau = peindre(skin);
    let (base, dessus) = tenue::corps(fin, ancien, false, &Affine::ID);
    let mut objets = vec![
        Objet { faces: &base, texture: &peau, largeur: 64.0, opaque: true },
        Objet { faces: &dessus, texture: &peau, largeur: 64.0, opaque: false },
    ];
    let degres = |lacet: f32, tangage: f32| Vue { lacet: lacet.to_radians(), tangage: tangage.to_radians() };
    let mut boite = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    if id == "minime" {
        let gauche = option == "left";
        let sien = familier.or(skin);
        let peau_petit = peindre(sien);
        let (petit, petit_dessus) = tenue::minime_debout(sien.is_some_and(|s| s.fin), sien.is_some_and(|s| s.ancien), gauche);
        let vue = degres(if gauche { -24.0 } else { 24.0 }, -10.0);
        cadre(&vue, &petit, &mut boite);
        cadre(&vue, &base[..6], &mut boite);
        objets.push(Objet { faces: &petit, texture: &peau_petit, largeur: 64.0, opaque: true });
        objets.push(Objet { faces: &petit_dessus, texture: &peau_petit, largeur: 64.0, opaque: false });
        return dessiner(&vue, &objets, boite).png();
    }
    let (faces, largeur, fichier) = tenue::debout(id, option)?;
    let image = texture(&fichier)?;
    let tete = !tenue::dans_le_dos(id);
    // les chapeaux de face, ce qui se porte dans le dos de derrière
    let vue = if id == "halo" { degres(28.0, -28.0) } else if tete { degres(28.0, -12.0) } else { degres(if id.ends_with("wings") { 192.0 } else { 208.0 }, -8.0) };
    cadre(&vue, faces, &mut boite);
    if tete {
        cadre(&vue, &base[..6], &mut boite);
    }
    objets.push(Objet { faces, texture: &image, largeur, opaque: false });
    dessiner(&vue, &objets, boite).png()
}

/// (pseudo, cosmétique, option et pseudo du familier)
type Cle = (String, String, String);
/// Le PNG, et quand il a été dessiné.
type Dessin = (Instant, Arc<Vec<u8>>);

/// Les vignettes déjà dessinées, gardées aussi longtemps que les skins.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<Cle, Dessin>>);

impl Cache {
    /// La vignette de `id` sur le compte Minecraft `pseudo`. `familier` : le pseudo et le skin choisis
    /// pour le Minime.
    pub async fn vignette(&self, pseudo: &str, skin: Option<Arc<Skin>>, id: &str, option: &str, familier: Option<(&str, Arc<Skin>)>) -> Option<Arc<Vec<u8>>> {
        let cle = (pseudo.to_ascii_lowercase(), id.to_string(), format!("{option}/{}", familier.as_ref().map_or("", |f| f.0)));
        if let Some((quand, png)) = self.0.lock().unwrap().get(&cle)
            && quand.elapsed() < DUREE_CACHE
        {
            return Some(png.clone());
        }
        let sans_skin = skin.is_none();
        let (id, option, familier) = (id.to_string(), option.to_string(), familier.map(|f| f.1));
        let png = Arc::new(tokio::task::spawn_blocking(move || vignette(skin.as_deref(), &id, &option, familier.as_deref())).await.ok()??);
        // le mannequin ne reste pas : le vrai skin prendra sa place dès que mistly.cc répond
        if !sans_skin {
            let mut c = self.0.lock().unwrap();
            if c.len() >= MAX_CACHE {
                c.retain(|_, (q, _)| q.elapsed() < DUREE_CACHE);
                if c.len() >= MAX_CACHE {
                    c.clear();
                }
            }
            c.insert(cle, (Instant::now(), png.clone()));
        }
        Some(png)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vignettes() {
        for id in ["misty_cape", "misty_elytra", "early_cape", "team_cape", "shattered_cape", "cloudly", "bunny", "christmas_hat", "witch_hat", "demon_horns", "halo", "dark_shades", "mist_wings", "demon_wings", "angel_wings", "minime"] {
            let png = vignette(None, id, "", None).unwrap();
            let i = Image::lire(&png).unwrap();
            assert_eq!((i.largeur, i.hauteur), (COTE, COTE), "{id}");
            // le cosmétique n'est pas gris comme le mannequin
            let colores = i.pixels.iter().filter(|p| p[3] > 200).count();
            assert!(colores > COTE * COTE / 10, "{id} : {colores}");
        }
        assert!(vignette(None, "inconnu", "", None).is_none());
        assert!(Image::lire(b"pas un png").is_none());
        // vieux skin sans transparence : le chapeau disparaît, la jambe gauche est la droite retournée
        let mut vieux = Image { largeur: 64, hauteur: 32, pixels: vec![[9, 9, 9, 255]; 64 * 32] };
        vieux.pixels[20 * 64 + 4] = [200, 0, 0, 255];
        let i = Image::lire(&moderniser(&vieux.png().unwrap()).unwrap()).unwrap();
        assert_eq!((i.largeur, i.hauteur), (64, 64));
        assert_eq!((i.pixels[40][3], i.pixels[8][3]), (0, 255));
        assert_eq!(i.pixels[52 * 64 + 23], [200, 0, 0, 255]);
        assert!(moderniser(&i.png().unwrap()).is_none());
    }
}
