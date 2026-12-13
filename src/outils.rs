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
//! Petits outils : aléatoire, empreintes, comparaison en temps constant, cookies, adresse du
//! client, encodage des formulaires.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use std::net::IpAddr;
use std::time::{SystemTime, UNIX_EPOCH};

/// Secondes depuis 1970.
pub fn maintenant() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `n` octets du générateur du système (CSPRNG), en base64url sans `=`.
pub fn aleatoire(n: usize) -> String {
    URL_SAFE_NO_PAD.encode(octets(n))
}

pub fn octets(n: usize) -> Vec<u8> {
    let mut o = vec![0u8; n];
    SystemRandom::new().fill(&mut o).expect("générateur aléatoire du système");
    o
}

/// Empreinte SHA-256 en base64url : c'est elle qui est gardée, jamais le secret (jeton, code,
/// session). Une fuite des fichiers ou de la mémoire ne donne donc aucun jeton utilisable.
pub fn empreinte(secret: &str) -> String {
    URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()))
}

/// Comparaison en temps constant (longueurs publiques).
pub fn egal(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Un jeton aléatoire tel qu'on en émet (base64url, longueur bornée) : tout le reste est refusé
/// avant même d'être haché.
pub fn forme_jeton(t: &str) -> bool {
    (16..=128).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn cookie(entetes: &HeaderMap, nom: &str) -> Option<String> {
    entetes.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).filter_map(|p| p.trim().split_once('=')).find(|(k, _)| *k == nom).map(|(_, v)| v.to_string())
}

pub fn ajouter_cookie(res: &mut Response, valeur: &str) {
    if let Ok(v) = HeaderValue::from_str(valeur) {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
}

/// Redirection 303 (après un formulaire, le navigateur suit en GET).
pub fn redirection(vers: &str) -> Response {
    let mut res = StatusCode::SEE_OTHER.into_response();
    match HeaderValue::from_str(vers) {
        Ok(v) => {
            res.headers_mut().insert(header::LOCATION, v);
        }
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    }
    res
}

/// Un formulaire (POST) doit venir de nos pages : l'en-tête `Origin` est obligatoire et doit être
/// exactement notre adresse. Avec les cookies `SameSite=Lax` et le jeton anti-CSRF de chaque
/// formulaire, une autre page ne peut rien faire au nom du joueur.
pub fn meme_origine(entetes: &HeaderMap, site: &str) -> bool {
    entetes.get(header::ORIGIN).and_then(|v| v.to_str().ok()).is_some_and(|o| o == site)
}

/// Pourcentage-encodage (RFC 3986) d'une valeur de requête ou de formulaire.
pub fn encoder(texte: &str) -> String {
    texte
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Corps `application/x-www-form-urlencoded`.
pub fn formulaire(champs: &[(&str, &str)]) -> String {
    champs.iter().map(|(k, v)| format!("{}={}", encoder(k), encoder(v))).collect::<Vec<_>>().join("&")
}

/// Pseudo Minecraft valide : 3 à 16 lettres, chiffres ou `_`.
pub fn pseudo_valide(p: &str) -> bool {
    (3..=16).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// UUID d'un compte hors ligne, comme le calcule Minecraft (`OfflinePlayer:<pseudo>`, MD5, version 3).
pub fn uuid_hors_ligne(pseudo: &str) -> String {
    let mut o = md5::compute(format!("OfflinePlayer:{pseudo}")).0;
    o[6] = (o[6] & 0x0f) | 0x30;
    o[8] = (o[8] & 0x3f) | 0x80;
    let h: String = o.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// Texte affiché (nom) : sans caractères de contrôle ni d'inversion de sens, espaces réduits,
/// coupé à `max` caractères.
/// Signes combinants (accents empilés, « zalgo », cercles décoratifs comme `꙰`) : ils
/// débordent sur les lignes voisines. Les lettres accentuées précomposées (é, ñ…) restent.
fn combinant(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{0483}'..='\u{0489}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}' | '\u{A66F}'..='\u{A67D}' | '\u{A69E}'..='\u{A69F}')
}

/// Hexadécimal en minuscules.
pub fn hex(o: &[u8]) -> String {
    o.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn nettoyer(texte: &str, max: usize) -> String {
    let propre: String =
        texte.chars().filter(|c| !c.is_control() && !matches!(*c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}') && !combinant(*c)).collect();
    propre.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// Adresse du client, seulement pour limiter le débit (jamais gardée).
///
/// Le dernier élément de `X-Forwarded-For` est ajouté par notre proxy (ou par Cloudflare) : c'est
/// la machine qui s'est vraiment connectée. Les éléments précédents et `CF-Connecting-IP` peuvent
/// être inventés par n'importe qui : `CF-Connecting-IP` n'est cru que si cette machine est
/// Cloudflare (ou un conteneur voisin).
pub fn adresse(entetes: &HeaderMap) -> String {
    let lire = |nom: &str| entetes.get(nom).and_then(|v| v.to_str().ok());
    let pair = lire("x-forwarded-for").and_then(|v| v.rsplit(',').next()).or_else(|| lire("x-real-ip")).map(str::trim).filter(|s| !s.is_empty());
    let cloudflare = lire("cf-connecting-ip").map(str::trim).filter(|s| s.parse::<IpAddr>().is_ok());
    match (pair, cloudflare) {
        (Some(p), Some(c)) if p.parse().is_ok_and(|ip| relais_de_confiance(&ip)) => c.to_string(),
        (Some(p), _) => p.to_string(),
        (None, _) => "?".into(),
    }
}

/// Plages de Cloudflare (https://www.cloudflare.com/ips/) et adresses privées (tunnel, conteneur).
fn relais_de_confiance(ip: &IpAddr) -> bool {
    const V4: [(u32, u8); 15] = [
        (0xADF5_3000, 20), // 173.245.48.0
        (0x6715_F400, 22), // 103.21.244.0
        (0x6716_C800, 22), // 103.22.200.0
        (0x671F_0400, 22), // 103.31.4.0
        (0x8D65_4000, 18), // 141.101.64.0
        (0x6CA2_C000, 18), // 108.162.192.0
        (0xBE5D_F000, 20), // 190.93.240.0
        (0xBC72_6000, 20), // 188.114.96.0
        (0xC5EA_F000, 22), // 197.234.240.0
        (0xC629_8000, 17), // 198.41.128.0
        (0xA29E_0000, 15), // 162.158.0.0
        (0x6810_0000, 13), // 104.16.0.0
        (0x6818_0000, 14), // 104.24.0.0
        (0xAC40_0000, 13), // 172.64.0.0
        (0x8300_4800, 22), // 131.0.72.0
    ];
    const V6: [(u128, u8); 7] =
        [(0x2400_cb00 << 96, 32), (0x2606_4700 << 96, 32), (0x2803_f800 << 96, 32), (0x2405_b500 << 96, 32), (0x2405_8100 << 96, 32), (0x2a06_98c0 << 96, 29), (0x2c0f_f248 << 96, 32)];
    match ip {
        IpAddr::V4(v4) => {
            let n = u32::from(*v4);
            v4.is_private() || v4.is_loopback() || V4.iter().any(|&(base, l)| n >> (32 - l) == base >> (32 - l))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return relais_de_confiance(&IpAddr::V4(v4));
            }
            let n = u128::from(*v6);
            v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00 || V6.iter().any(|&(base, l)| n >> (128 - l) == base >> (128 - l))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_comme_minecraft() {
        // valeur connue : OfflinePlayer:Notch
        assert_eq!(uuid_hors_ligne("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    }

    #[test]
    fn pseudos() {
        assert!(pseudo_valide("Steve_42"));
        assert!(!pseudo_valide("ab"));
        assert!(!pseudo_valide("trop_long_pseudo_x"));
        assert!(!pseudo_valide("é-accent"));
    }

    #[test]
    fn noms_nettoyes() {
        assert_eq!(nettoyer("  a\u{202E}b \n c ", 10), "ab c");
        assert_eq!(nettoyer("abcdef", 3), "abc");
        assert_eq!(nettoyer("A\u{A670}Endɘr\u{0336}Mythɘx", 32), "AEndɘrMythɘx");
        assert_eq!(nettoyer("Éloïse", 32), "Éloïse");
    }

    #[test]
    fn jetons_bien_formes() {
        assert!(forme_jeton(&aleatoire(32)));
        assert!(!forme_jeton("court"));
        assert!(!forme_jeton(&"a".repeat(200)));
        assert!(!forme_jeton("aaaaaaaaaaaaaaaaaaaa.b"));
    }

    #[test]
    fn adresse_non_falsifiable() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", "1.2.3.4".parse().unwrap());
        h.insert("x-forwarded-for", "5.6.7.8, 198.51.100.9".parse().unwrap());
        assert_eq!(adresse(&h), "198.51.100.9");
        h.insert("x-forwarded-for", "203.0.113.7, 162.158.1.2".parse().unwrap());
        assert_eq!(adresse(&h), "1.2.3.4");
    }
}
