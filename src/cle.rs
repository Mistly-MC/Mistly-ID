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
//! Clé de signature des jetons d'accès (JWT EdDSA / Ed25519).
//!
//! Seul Mistly ID a la clé privée (`MISTID_SIGNING_KEY`, 32 octets en base64url). Les services qui
//! acceptent un Mist ID (mistly.cc) n'ont que la clé publique, réglée chez eux à la main (pas
//! téléchargée : un attaquant qui détournerait la requête ne pourrait pas en imposer une autre).
//! Le seul algorithme accepté est `EdDSA` : pas de `none`, pas de HMAC confondu avec la clé publique.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde_json::{Value, json};

pub struct Cle {
    paire: Ed25519KeyPair,
    /// Identifiant de la clé (`kid`) : début de l'empreinte de la clé publique.
    pub kid: String,
}

impl Cle {
    /// Depuis la graine de 32 octets (base64url, avec ou sans `=`).
    pub fn depuis_graine(b64: &str) -> Option<Self> {
        let graine = URL_SAFE_NO_PAD.decode(b64.trim().trim_end_matches('=')).ok()?;
        if graine.len() != 32 {
            return None;
        }
        let paire = Ed25519KeyPair::from_seed_unchecked(&graine).ok()?;
        let kid = crate::outils::empreinte(&URL_SAFE_NO_PAD.encode(paire.public_key().as_ref()))[..16].to_string();
        Some(Self { paire, kid })
    }

    /// Une nouvelle graine (`mistly-id --generate-key`).
    pub fn nouvelle_graine() -> String {
        URL_SAFE_NO_PAD.encode(crate::outils::octets(32))
    }

    /// Clé publique en base64url (à donner à mistly.cc : `MISTID_PUBLIC_KEY`).
    pub fn publique(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.paire.public_key().as_ref())
    }

    pub fn signer(&self, revendications: &Value) -> String {
        let entete = json!({ "alg": "EdDSA", "typ": "JWT", "kid": self.kid });
        let corps = format!("{}.{}", URL_SAFE_NO_PAD.encode(entete.to_string()), URL_SAFE_NO_PAD.encode(revendications.to_string()));
        let sig = self.paire.sign(corps.as_bytes());
        format!("{corps}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()))
    }

    /// Les revendications d'un jeton signé par cette clé, s'il est intact et pas expiré.
    pub fn verifier(&self, jeton: &str, maintenant: u64) -> Option<Value> {
        verifier(self.paire.public_key().as_ref(), jeton, maintenant)
    }

    pub fn jwks(&self) -> Value {
        json!({ "keys": [{ "kty": "OKP", "crv": "Ed25519", "alg": "EdDSA", "use": "sig", "kid": self.kid, "x": self.publique() }] })
    }
}

/// Vérifie un JWT EdDSA avec une clé publique : en-tête `alg` exactement `EdDSA`, signature,
/// expiration (`exp`) et date d'émission (`iat`, une minute d'avance tolérée).
pub fn verifier(publique: &[u8], jeton: &str, maintenant: u64) -> Option<Value> {
    if jeton.len() > 8192 {
        return None;
    }
    let mut parties = jeton.split('.');
    let (entete, corps, sig) = (parties.next()?, parties.next()?, parties.next()?);
    if parties.next().is_some() {
        return None;
    }
    let e: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(entete).ok()?).ok()?;
    if e["alg"].as_str() != Some("EdDSA") {
        return None;
    }
    let sig = URL_SAFE_NO_PAD.decode(sig).ok()?;
    UnparsedPublicKey::new(&ED25519, publique).verify(format!("{entete}.{corps}").as_bytes(), &sig).ok()?;
    let r: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(corps).ok()?).ok()?;
    let exp = r["exp"].as_u64()?;
    let iat = r["iat"].as_u64()?;
    (exp > maintenant && iat <= maintenant + 60).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signe_et_verifie() {
        let c = Cle::depuis_graine(&Cle::nouvelle_graine()).unwrap();
        let j = c.signer(&json!({ "sub": "a", "iat": 100, "exp": 200 }));
        assert_eq!(c.verifier(&j, 150).unwrap()["sub"], "a");
        // expiré
        assert!(c.verifier(&j, 200).is_none());
        // émis dans le futur
        assert!(c.verifier(&j, 30).is_none());
        // une autre clé
        let autre = Cle::depuis_graine(&Cle::nouvelle_graine()).unwrap();
        assert!(autre.verifier(&j, 150).is_none());
    }

    #[test]
    fn jeton_modifie_refuse() {
        let c = Cle::depuis_graine(&Cle::nouvelle_graine()).unwrap();
        let j = c.signer(&json!({ "sub": "a", "iat": 100, "exp": 200 }));
        let (debut, sig) = j.rsplit_once('.').unwrap();
        let (entete, _) = debut.split_once('.').unwrap();
        let faux = format!("{entete}.{}.{sig}", URL_SAFE_NO_PAD.encode(r#"{"sub":"b","iat":100,"exp":200}"#));
        assert!(c.verifier(&faux, 150).is_none());
        // alg: none
        let none = format!("{}.{}.", URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#), URL_SAFE_NO_PAD.encode(r#"{"sub":"a","iat":100,"exp":200}"#));
        assert!(c.verifier(&none, 150).is_none());
    }

    #[test]
    fn graine_invalide() {
        assert!(Cle::depuis_graine("trop-court").is_none());
        assert!(Cle::depuis_graine("").is_none());
    }
}
