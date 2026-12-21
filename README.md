<div align="center">

<img src="https://mistly.cc/assets/icone.png" alt="Mistly" width="110" />

# Mistly ID

**Le compte Mistly, léger comme la brume.**

Rendu côté serveur en Rust : connexion Google ou Discord, profil, comptes Minecraft rattachés.

[![Mist ID](https://img.shields.io/badge/site-id.mistly.cc-8ab4f8?style=flat-square)](https://id.mistly.cc/)
[![Rust](https://img.shields.io/badge/written%20in-Rust-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![axum](https://img.shields.io/badge/server-axum-6f9cff?style=flat-square)](https://github.com/tokio-rs/axum)
[![Docker](https://img.shields.io/badge/deploy-Docker-2496ED?style=flat-square&logo=docker&logoColor=white)](Dockerfile)
[![Discord](https://img.shields.io/badge/Discord-join-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.mistly.cc)
[![License](https://img.shields.io/badge/license-Misty%20(no%20resale)-blue?style=flat-square)](LICENSE.txt)

[**Mist ID**](https://id.mistly.cc/) · [**Site**](https://mistly.cc/) · [**Sécurité**](SECURITY.md) · [**Discord**](https://discord.mistly.cc) · [**Contact**](mailto:hi@mistly.cc) · [**Launcher**](https://github.com/Mistly-MC/Mistly-Launcher)

</div>

Le compte Mistly (`https://id.mistly.cc`) : on se connecte avec **Google** ou **Discord**, et ce compte donne accès aux services Mistly (launcher, réseau Mistly, site). Les comptes Minecraft hors ligne y sont rattachés pour avoir le réseau Mistly sans pouvoir en abuser (un bannissement vise le Mist ID et ses comptes Google ou Discord, pas un pseudo qu'on change en 2 secondes).

Service **à part** de mistly.cc : son propre conteneur, ses propres secrets, son propre volume. Voir [SECURITY.md](SECURITY.md).

## Mettre en ligne (Coolify)

1. **Clé de signature** : `cargo run -- --generate-key` (ou `docker run --rm <image> mistly-id --generate-key`) donne deux lignes :
   - `MISTID_SIGNING_KEY=…` : secret, seulement dans Mistly ID ;
   - `MISTID_PUBLIC_KEY=…` : à mettre dans les variables de **mistly.cc** (Mistly-Web).
2. **Discord** (Developer Portal → l'application → OAuth2) : ajouter la redirection `https://id.mistly.cc/login/discord/callback`. Une application Discord à part de celle du bug tracker est préférable (secrets séparés).
3. **Google** (Google Cloud Console → APIs & Services → Credentials → OAuth client ID, type « Web application ») : redirection autorisée `https://id.mistly.cc/login/google/callback`. Écran de consentement : portée `openid` seulement.
4. **DNS** : `id.mistly.cc` vers le serveur (Cloudflare : proxy activé).
5. **Coolify** : nouvelle application depuis le repo `Mistly-MC/Mistly-ID` (Dockerfile), domaine `https://id.mistly.cc`, port 3100, **Persistent Storage** sur `/app/data` (à sauvegarder), et les variables ci-dessous.

## Variables d'environnement

| Variable | |
|---|---|
| `MISTID_SIGNING_KEY` | **Obligatoire.** Graine Ed25519 (base64url, 32 octets). Changer la clé déconnecte tous les launchers sous 15 min (jetons d'accès) et demande de changer `MISTID_PUBLIC_KEY` sur mistly.cc. |
| `MISTID_URL` | `https://id.mistly.cc` par défaut. Émetteur des jetons et seule origine acceptée pour les formulaires. |
| `MISTID_DATA_DIR` | `/app/data` dans l'image. |
| `DISCORD_CLIENT_ID`, `DISCORD_CLIENT_SECRET` | Connexion Discord. |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | Connexion Google. |
| `MISTID_SITE` | `https://mistly.cc` par défaut. Skins (`/skin`, `/player`) et cosmétiques (`/api/mistid/cosmetics`, avec un jeton d'accès Mist ID) des comptes Minecraft affichés sur le profil, avis donnés dans l'introduction (`/api/mistid/feedback`) et tenue changée depuis le profil (`/api/mistid/outfit`). Le bug tracker de ce site se connecte par Mist ID (client `mistly-web`, retour sur `<MISTID_SITE>/bugs/auth/callback`). |
| `MISTID_ADMIN_TOKEN` | Facultatif, 32 caractères ou plus : ouvre l'API d'administration (`src/admin.rs`). |
| `MISTID_ADMINS` | Facultatif : les Mist ID de l'équipe, séparés par des virgules. Eux seuls voient `/admin`, la liste de tous les comptes (recherche, bannir, débannir) ; pour tous les autres, la page n'existe pas (404). |
| `PORT` | 3100 par défaut. |
| `MISTID_DEV=1` | En local seulement : `http://`, cookies sans `Secure`, clé temporaire. |

## Administration

```sh
# un compte, par pseudo hors ligne
curl -H "Authorization: Bearer $MISTID_ADMIN_TOKEN" "https://id.mistly.cc/admin/api/account?minecraft=Pseudo"
# bannir
curl -H "Authorization: Bearer $MISTID_ADMIN_TOKEN" -H "content-type: application/json" \
     -d '{"minecraft":"Pseudo","reason":"triche"}' https://id.mistly.cc/admin/api/ban
```

## Développer

```sh
cargo test
cargo clippy --all-targets -- -D warnings
MISTID_DEV=1 MISTID_URL=http://127.0.0.1:3100 DISCORD_CLIENT_ID=… DISCORD_CLIENT_SECRET=… cargo run
```

Licence : Misty License 1.0 (`LICENSE.txt`).
