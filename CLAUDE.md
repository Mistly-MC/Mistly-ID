# Mistly ID

Le compte Mistly (`id.mistly.cc`) : connexion Google / Discord, OAuth 2.0 pour le launcher, comptes Minecraft hors ligne rattachés. Rust (axum, maud). Repo : Mistly-MC/Mistly-ID. Lis `README.md` et `SECURITY.md`.

- **Service à part de mistly.cc, et il doit le rester** : pas de code, de secret, de volume ni de conteneur partagés avec Mistly-Web. mistly.cc ne reçoit que la clé publique.
- **Le tableau de bord de l'équipe est ici** (`src/panel/`, `a0.mistly.cc`), pas dans Mistly-Web, qui ne garde que les données (`/api/staff/…`, requêtes signées par Mist ID). Les données d'une page changent des deux côtés : `src/admin.rs` de Mistly-Web et `src/panel/modeles.rs` ici (champs tolérants : un côté peut être déployé avant l'autre). Le dépôt est public : la valeur de `MISTID_PANEL_PATH` (l'adresse secrète) ne s'écrit nulle part ici, ni dans un commit ou une PR ; dans le code et les vues, écrire `/admin/…`, remplacé à la sortie (`panel/mod.rs`). On y entre avec le mot de passe puis un Mist ID admin. Une page du tableau de bord et une page des comptes ne partagent ni adresse, ni cookie, ni CSP.
- **Page du compte** : `src/compte.rs` et `public/compte.css` (quatre onglets en boutons radio, sans script). Textes simples, pour un joueur qui n'y connaît rien. Un nouveau cosmétique de Mistly-Client demande sa forme et sa texture dans `public/cosmetiques/` et une ligne dans `src/tenue.rs` (joueur 3D et vignettes de `src/apercu.rs`).
- Identifiants et commentaires en français, en-tête ASCII Mistly en tête de chaque `.rs`.
- Avant chaque commit : `cargo clippy --all-targets -- -D warnings` et `cargo test` (dont `src/tests.rs`, le parcours complet du launcher).
- Règles de sécurité à ne jamais affaiblir (voir `SECURITY.md`) :
  - ne garder un secret (jeton, code, session) que par son empreinte SHA-256 ;
  - ne jamais logguer un jeton, un code, un secret ni un identifiant Google ou Discord ;
  - aucun script dans les pages des comptes (`id.mistly.cc`), sauf celui de Turnstile sur la connexion, l'autorisation d'une application et la page de vérification (`src/captcha.rs`), jamais sur la page du compte ; sur `a0`, seulement `admin.js`, jamais en ligne ; chaque formulaire vérifie `Origin` et son jeton anti-CSRF ;
  - PKCE S256 obligatoire, adresse de retour exacte, pas de redirection ouverte ;
  - jeton d'accès : seul `alg: EdDSA` est accepté.
- Nouvelle application cliente : l'ajouter à `APPLICATIONS` (`src/oauth.rs`), sans secret, avec une règle d'adresse de retour exacte.
- Changer le format des jetons d'accès (`jeton_acces`) demande de changer aussi leur vérification dans Mistly-Web (`src/mistid.rs`).
- Branches : seule `main`, PR depuis une branche temporaire (règles communes de l'espace de travail). Toujours demander avant de pousser.
