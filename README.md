<div align="center">

<img src="https://mistly.cc/assets/icone.png" alt="Mistly" width="110" />

# Mistly ID

**The Mistly account, light as the mist.**

Rendered server-side in Rust: sign-in with Google or Discord, linked Minecraft accounts, connected services, and a wardrobe that shows every cosmetic on your own character. No script on the account page.

[![Mist ID](https://img.shields.io/badge/website-id.mistly.cc-8ab4f8?style=flat-square)](https://id.mistly.cc/)
[![Rust](https://img.shields.io/badge/written%20in-Rust-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![axum](https://img.shields.io/badge/server-axum-6f9cff?style=flat-square)](https://github.com/tokio-rs/axum)
[![Docker](https://img.shields.io/badge/deploy-Docker-2496ED?style=flat-square&logo=docker&logoColor=white)](Dockerfile)
[![Discord](https://img.shields.io/badge/Discord-join-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.mistly.cc)
[![License](https://img.shields.io/badge/license-Misty%20(no%20resale)-blue?style=flat-square)](LICENSE.txt)

[**Mist ID**](https://id.mistly.cc/) · [**Website**](https://mistly.cc/) · [**Security**](SECURITY.md) · [**Discord**](https://discord.mistly.cc) · [**Contact**](mailto:hi@mistly.cc) · [**Launcher**](https://github.com/Mistly-MC/Mistly-Launcher)

**Live status**

[![Status](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMistly-MC%2FMistly-Status%2Fmain%2Fbadges/status.json&style=flat-square)](https://mistly-mc.github.io/Mistly-Status)
[![Mist ID](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMistly-MC%2FMistly-Status%2Fmain%2Fbadges/mist-id.json&style=flat-square)](https://mistly-mc.github.io/Mistly-Status/history/mist-id)

</div>

The Mistly account (`https://id.mistly.cc`): you sign in with **Google** or **Discord**, and this account gives access to the Mistly services (launcher, Mistly network, website). Offline Minecraft accounts are linked to it so that they get the Mistly network without being able to abuse it (a ban targets the Mist ID and its Google or Discord accounts, not a username that can be changed in 2 seconds).

A service **separate** from mistly.cc: its own container, its own secrets, its own volume. See [SECURITY.md](SECURITY.md).

## Deploy (Coolify)

1. **Signing key**: `cargo run -- --generate-key` (or `docker run --rm <image> mistly-id --generate-key`) prints two lines:
   - `MISTID_SIGNING_KEY=…`: secret, only in Mistly ID;
   - `MISTID_PUBLIC_KEY=…`: goes in the variables of **mistly.cc** (Mistly-Web).
2. **Discord** (Developer Portal → the application → OAuth2): add the redirect `https://id.mistly.cc/login/discord/callback`. A Discord application separate from the bug tracker's is better (separate secrets).
3. **Google** (Google Cloud Console → APIs & Services → Credentials → OAuth client ID, type "Web application"): authorized redirect `https://id.mistly.cc/login/google/callback`. Consent screen: `openid` scope only.
4. **DNS**: `id.mistly.cc` to the server (Cloudflare: proxy on).
5. **Coolify**: new application from the `Mistly-MC/Mistly-ID` repository (Dockerfile), domain `https://id.mistly.cc`, port 3100, **Persistent Storage** on `/app/data` (to back up), and the variables below.

## Environment variables

| Variable | |
|---|---|
| `MISTID_SIGNING_KEY` | **Required.** Ed25519 seed (base64url, 32 bytes). Changing the key signs every launcher out within 15 min (access tokens) and requires changing `MISTID_PUBLIC_KEY` on mistly.cc. |
| `MISTID_URL` | `https://id.mistly.cc` by default. Issuer of the tokens and only origin accepted for the forms. |
| `MISTID_DATA_DIR` | `/app/data` in the image. |
| `DISCORD_CLIENT_ID`, `DISCORD_CLIENT_SECRET` | Discord sign-in. |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | Google sign-in. |
| `TURNSTILE_SITE_KEY`, `TURNSTILE_SECRET_KEY` | Cloudflare Turnstile captcha, asked to sign in, to allow an application and before the sensitive account changes. Create a widget (mode "Managed", hostname `id.mistly.cc`) in the Cloudflare dashboard → Turnstile. Both or neither: without them there is no captcha. |
| `MISTID_SITE` | `https://mistly.cc` by default. Skins (`/skin`, `/player`) and cosmetics (`/api/mistid/cosmetics`, with a Mist ID access token) of the Minecraft accounts shown on the profile, reviews given in the introduction or from the account page (`/api/mistid/feedback`) and outfit changed from the profile, Minime's skin and shoulder included (`/api/mistid/outfit`). The bug tracker of that site signs in through Mist ID (client `mistly-web`, back to `<MISTID_SITE>/bugs/auth/callback`). |
| `MISTID_ADMIN_TOKEN` | Optional, 32 characters or more: opens the administration API (`src/admin.rs`). |
| `MISTID_ADMINS` | The Mist IDs of the owners, separated by commas (a Mist ID is shown on its account page). Owners are always admins of the team dashboard, and only they give or remove the admin role. Without any owner nobody can open the dashboard. |
| `ADMIN_PASSWORD` | Optional, 12 characters or more: opens the team dashboard. Only here, never on mistly.cc. |
| `MISTID_PANEL_URL` | `https://a0.mistly.cc` by default: the only address where the dashboard answers. |
| `MISTID_PANEL_PATH` | The secret path where the dashboard starts (6 to 64 letters, digits, `-` or `_`; `admin` by default). Everything else on that address answers 404. Never write its value in this repository: it is public. |
| `PORT` | 3100 by default. |
| `MISTID_DEV=1` | Local use only: `http://`, cookies without `Secure`, temporary key. |

## Team dashboard

`https://a0.mistly.cc` is served by this container (`src/panel/`): players, Mist ID users, cosmetics, shop, reports, bugs, reviews, log. To open it: the secret address, the team password, then a Mist ID with the admin role. Owners give that role in the "Mist ID users" tab. The Mist ID accounts are in this container; the rest of the data stays on mistly.cc, which gives it only to requests signed by Mist ID (see [SECURITY.md](SECURITY.md)); mistly.cc needs `MISTID_PUBLIC_KEY`. To set it up: add `ADMIN_PASSWORD`, `MISTID_ADMINS` (at least your own Mist ID) and `MISTID_PANEL_PATH`, then the domain `https://a0.mistly.cc` next to `https://id.mistly.cc` in Coolify (same application, same port).

## Administration

```sh
# an account, by offline username
curl -H "Authorization: Bearer $MISTID_ADMIN_TOKEN" "https://id.mistly.cc/admin/api/account?minecraft=Username"
# ban
curl -H "Authorization: Bearer $MISTID_ADMIN_TOKEN" -H "content-type: application/json" \
     -d '{"minecraft":"Username","reason":"cheating"}' https://id.mistly.cc/admin/api/ban
```

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
MISTID_DEV=1 MISTID_URL=http://127.0.0.1:3100 DISCORD_CLIENT_ID=… DISCORD_CLIENT_SECRET=… cargo run
# with the captcha: Cloudflare's test keys (always pass)
TURNSTILE_SITE_KEY=1x00000000000000000000AA TURNSTILE_SECRET_KEY=1x0000000000000000000000000000000AA
```

License: Misty License 1.0 (`LICENSE.txt`).
