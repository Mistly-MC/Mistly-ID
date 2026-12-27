# Mistly ID security

Report a vulnerability privately to hi@mistly.cc (no public issue).

## What is stored, and how

| Data | Where | Form |
|---|---|---|
| Mist ID, display name, offline usernames | `comptes.json` | plain text (not sensitive) |
| Linked Google / Discord account | `comptes.json` | identifier only (`sub` for Google, Discord id): **no email, no real name, no token** |
| Launcher refresh tokens | `jetons.json` | **SHA-256 hash** only |
| Banned accounts | `bannis.json` | SHA-256 hashes of the Google / Discord identifiers |
| Dashboard password (`ADMIN_PASSWORD`), dashboard sessions | memory | SHA-256 hashes, sessions lost on restart |
| Website sessions, authorization codes, sign-ins in progress | memory | SHA-256 hashes, lost on restart |

A copy of the files or of the memory therefore gives no usable token or session. Files are written atomically, with 600 permissions (folder 700), by a non-root user in the container.

The private key (`MISTID_SIGNING_KEY`) only exists in Mistly ID; it is removed from the environment of the process once read. mistly.cc only has the public key, set by hand (never downloaded).

## Signing in with Google and Discord

- Authorization code + PKCE S256, random single-use `state` (10 min), tied to the browser by a `__Host-` cookie: a malicious link cannot sign someone in to another account.
- Google: `openid` scope only; ID token received directly from Google over TLS; issuer, audience, expiry and `nonce` checked.
- Discord: `identify` scope only; Discord token revoked right away.
- The HTTP client follows no redirect and only uses HTTPS.

## Applications (launcher)

- OAuth 2.0 for native apps (RFC 8252): PKCE S256 **required**, redirect address exactly `http://127.0.0.1:<port>/callback` for the launcher, exactly `<MISTID_SITE>/bugs/auth/callback` (https) for mistly.cc (client `mistly-web`, bug tracker sign-in: access token only, never a refresh token). An invalid request stops on an error page: never an open redirect.
- The API (`/api/me`, `/api/minecraft` and its `DELETE`, `/api/sync`, `/api/sync/wait`) only accepts the tokens of an installed application (the launcher): a token made for mistly.cc can neither read nor change anything there.
- `/api/users/{nom}` (adding a friend by their `@name`) is public but limited to 20 searches per minute and per address, and only gives the username, the display name and a single Minecraft account (the first premium one, otherwise the first offline username): never the internal identifier, Google, Discord or the other accounts. A banned account is not found.
- The player has to click "Allow" (form with an anti-CSRF token, page forbidden in iframes).
- Code: 60 s, single use, tied to the client, the redirect address and the PKCE challenge; consumed even if the exchange fails.
- Access token: EdDSA (Ed25519) JWT, 15 min, `iss` and `aud` checked; only `alg: EdDSA` is accepted.
- Refresh token: 60 days, **rotated on every use**; a token already exchanged that comes back (theft, copy) revokes the whole sign-in. 10 sign-ins at most per account.

## Website

- No script (CSP `default-src 'none'`, no `script-src`), styles from the site only, `frame-ancestors 'none'`, `form-action` limited to us, Google, Discord and 127.0.0.1.
- `__Host-` cookies: `Secure`, `HttpOnly`, `SameSite=Lax`, no `Domain`: no other subdomain of mistly.cc can read or set them.
- Every form: `Origin` header required and equal to `MISTID_URL`, plus an anti-CSRF token specific to the session.
- New session identifier on every sign-in (no fixation); "Sign out everywhere"; ban = sessions closed and tokens revoked.
- `Cache-Control: no-store`, `Referrer-Policy: same-origin` (codes do not leave in a Referer to another site; not `no-referrer`, which would send `Origin: null` to our own forms), HSTS, `nosniff`, COOP/CORP.
- Request body limited to 16 KiB, 30 s timeout per request.
- Profile: the skin goes through `/account/skin/{pseudo}`, served only for the usernames of the signed-in account and the ones its Minime wears, as mistly.cc keeps them (not an open relay); 64×64 or 64×32 PNG checked, 64 KiB at most, kept 10 min in memory. Previews of the wardrobe (`/account/preview/{pseudo}/{cosmetic}`) are PNG images drawn here from that skin, under the same rule: the same usernames, closed list of cosmetics and options, bounded memory cache, decoding limited in size. The 3D player is made of CSS (generated classes, no inline style). Cosmetics are read from mistly.cc with a Mist ID access token signed for this account (client `mistly-id`, 15 min): no secret shared between the two services. Equipping or removing a cosmetic (`/account/cosmetic`, checked form) uses the same token: mistly.cc checks that the Minecraft account belongs to this Mist ID and that it may wear it.
- Display names cleaned up: control characters, direction characters and combining marks ("zalgo") removed.

## Team dashboard (`a0.mistly.cc`)

- Served by this container, on its own address (`MISTID_PANEL_URL`). A request for that host never reaches the account pages, and the accounts host never serves the dashboard: separate cookies (`__Host-`), pages and CSP. Without `ADMIN_PASSWORD` (12 characters or more), that address answers 404.
- Secret path (`MISTID_PANEL_PATH`): anything else on that address, scripts and styles included, answers an empty 404, so the address alone does not show that a dashboard exists. This only keeps scanners away; the two steps below are the protection.
- Signing in takes two steps: the team password, then a Mist ID with the admin role. The second step is an ordinary Mist ID authorization (single-use code, `state`, PKCE S256, 10 min) tied to the browser that gave the password; the password alone opens nothing. Its client (`mistly-panel`) is internal: `/oauth/authorize` and `/oauth/token` refuse it. The role is checked again on every request: removing it, banning or deleting the account closes the dashboard at once.
- Roles: owners (`MISTID_ADMINS`) are set on the server and cannot be banned or demoted from the dashboard; only they give or remove the admin role, or ban an admin. Admins ban and unban players. A ban removes the role. Every action, sign-in and refused Mist ID is written in the log with its author. No Google or Discord identifier is shown.
- Password removed from the environment once read, kept as a hash, compared in constant time. 5 wrong passwords block the address for 15 min, then twice as long each time (24 h at most).
- Session: random token kept as a hash, `HttpOnly`, `Secure`, `SameSite=Strict`, closed after 5 min without activity and after 12 h in any case. An admin sees it among the connected services of their own Mist ID and can close it there; "Sign out everywhere" closes it too. That page never shows the dashboard's address. Every form: exact `Origin` and an anti-CSRF token.
- Scripts: one file from this address (`script-src 'self'`), nothing inline. Everything written by players is escaped. Never cached, never indexed, never framed.
- The data stays on mistly.cc, which only gives it to requests signed with the Mist ID private key: EdDSA JWT, audience `mistly-staff` (a player's token is refused), 30 s, single use, tied to the exact method, path and body. mistly.cc only has the public key: it holds no staff password, session or page, and answers 404 to everyone else.
- mistly.cc is not trusted with more than data: its answers are escaped, can only redirect inside the dashboard, and files are only ever downloaded, never displayed.

## Abuse

- Captcha (Cloudflare Turnstile, `src/captcha.rs`): asked to sign in, to allow an application (launcher, mistly.cc, team dashboard), and before changing the name or the `@username`, adding an offline username, linking a Google or Discord account and sending a review. Checked by the server with Cloudflare on every request (single-use answer, our hostname, the expected action); if Cloudflare doesn't answer, the request is refused. The player's address is not sent by Mist ID.
- Its script only runs on the three pages that show it, the sign-in page, the authorization page and the check page, whose CSP allows `https://challenges.cloudflare.com` and nothing else. The account page has no script: its forms lead to the check page. The introduction can only be sent once, right after signing in, so it doesn't get around the captcha.
- Limits per address: pages 60/min, tokens 30/min, **5 account creations per hour**, 10 username checks per hour, administration API blocked for 1 h after 5 failures.
- Introduction (first visit): a single form (Origin + anti-CSRF), steps in CSS without script; Enter in a field does not send it (default button disabled).
- Launcher sync (`/api/sync`, access token): only turned on by the player, 40 KiB at most per account, one file per account (`synchro/<id>.json`, name taken from the random identifier, never from received text), deleted when sync is turned off or the account deleted, included in the export. The launcher never puts a token or a password in it. The panel can only change listed and checked settings (language, theme). The launcher version (digits, letters, `.`, `-`, `+`, 32 characters at most) and its system (Windows or Linux) are kept for the account page.
- "Sync" (checked form): a request in memory only; the waiting launcher (`/api/sync/wait`, launcher token, 45 s at most) syncs, and the page reloads with `<meta http-equiv="refresh">`, without script.
- Signing out of mistly.cc (checked form): Mist ID calls `/api/mistid/signout` on the website with an access token of this account; the website forgets the bug tracker sessions opened before. Nothing else is sent.
- Introduction feedback: passed on to mistly.cc with a Mist ID access token (`/api/mistid/feedback`), with no other data than the rating, the text and the language.
- Usernames (`@name`): unique, `a-z 0-9 _ .`, reserved names (admin, mistly, support…), one change every 7 days.
- Premium accounts: linked only after a Mojang proof (`hasJoined` on a challenge of 40 hexadecimal characters, 2 min, single use, tied to the Mist ID). The Minecraft token never leaves the launcher: it only goes to Mojang. A premium account belongs to a single Mist ID; 3 at most.
- Offline usernames: 3 per Mist ID, unique, and **never the username of a premium account** (checked with Mojang): nobody can pass for a real player.
- A banned account cannot come back by deleting its Mist ID: the hashes of its Google and Discord accounts stay banned.

## Personal data

The player can download their data (`/account/export`) and delete their Mist ID (`/account/delete`) from their page. Logs contain no token, no code and no Google or Discord identifier.
