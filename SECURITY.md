# Sécurité de Mistly ID

Une faille se signale en privé à hi@mistly.cc (pas d'issue publique).

## Ce qui est gardé, et comment

| Donnée | Où | Forme |
|---|---|---|
| Mist ID, nom affiché, pseudos hors ligne | `comptes.json` | en clair (pas sensibles) |
| Compte Google / Discord lié | `comptes.json` | identifiant seulement (`sub` Google, id Discord) : **ni email, ni nom réel, ni jeton** |
| Jetons de rafraîchissement du launcher | `jetons.json` | **empreinte SHA-256** seulement |
| Comptes bannis | `bannis.json` | empreintes SHA-256 des identifiants Google / Discord |
| Sessions du site, codes d'autorisation, connexions en cours | mémoire | empreintes SHA-256, perdues au redémarrage |

Une copie des fichiers ou de la mémoire ne donne donc aucun jeton ni aucune session utilisable. Les fichiers sont écrits de façon atomique, avec les droits 600 (dossier 700), par un utilisateur non root dans le conteneur.

La clé privée (`MISTID_SIGNING_KEY`) n'existe que dans Mistly ID ; elle est retirée de l'environnement du processus après lecture. mistly.cc n'a que la clé publique, réglée à la main (jamais téléchargée).

## Connexion chez Google et Discord

- Code d'autorisation + PKCE S256, `state` aléatoire à usage unique (10 min), lié au navigateur par un cookie `__Host-` : un lien piégé ne peut pas connecter quelqu'un à un autre compte.
- Google : portée `openid` seule ; jeton d'identité reçu directement de Google en TLS ; émetteur, audience, expiration et `nonce` vérifiés.
- Discord : portée `identify` seule ; jeton Discord révoqué aussitôt.
- Le client HTTP ne suit aucune redirection et n'utilise que HTTPS.

## Applications (launcher)

- OAuth 2.0 pour applications natives (RFC 8252) : PKCE S256 **obligatoire**, adresse de retour exactement `http://127.0.0.1:<port>/callback` pour le launcher, exactement `<MISTID_SITE>/bugs/auth/callback` (https) pour mistly.cc (client `mistly-web`, connexion du bug tracker : jeton d'accès seulement, jamais de jeton de rafraîchissement). Une demande invalide s'arrête sur une page d'erreur : jamais de redirection ouverte.
- L'API (`/api/me`, `/api/minecraft` et son `DELETE`, `/api/sync`, `/api/sync/wait`) n'accepte que les jetons d'une application installée (le launcher) : un jeton fait pour mistly.cc n'y lit ni n'y change rien.
- `/api/users/{nom}` (ajout d'un ami par son `@nom`) est public mais limité à 20 recherches par minute et par adresse, et ne donne que le nom d'utilisateur, le nom affiché et un seul compte Minecraft (le premier premium, sinon le premier pseudo hors ligne) : jamais l'identifiant interne, Google, Discord ni les autres comptes. Un compte banni n'est pas trouvé.
- Le joueur doit cliquer « Autoriser » (formulaire avec jeton anti-CSRF, page interdite en iframe).
- Code : 60 s, usage unique, lié au client, à l'adresse de retour et au défi PKCE ; consommé même si l'échange échoue.
- Jeton d'accès : JWT EdDSA (Ed25519), 15 min, `iss` et `aud` vérifiés ; seul `alg: EdDSA` est accepté.
- Jeton de rafraîchissement : 60 jours, **rotation à chaque usage** ; un jeton déjà échangé qui revient (vol, copie) révoque toute la connexion. 10 connexions au plus par compte.

## Site

- Aucun script (CSP `default-src 'none'`, `script-src` absent), styles du site seulement, `frame-ancestors 'none'`, `form-action` limité à nous, Google, Discord et 127.0.0.1.
- Cookies `__Host-` : `Secure`, `HttpOnly`, `SameSite=Lax`, sans `Domain` : aucun autre sous-domaine de mistly.cc ne peut les lire ni les poser.
- Chaque formulaire : en-tête `Origin` obligatoire et égal à `MISTID_URL`, plus un jeton anti-CSRF propre à la session.
- Nouvel identifiant de session à chaque connexion (pas de fixation) ; « Déconnecter partout » ; bannissement = sessions fermées et jetons révoqués.
- `Cache-Control: no-store`, `Referrer-Policy: same-origin` (les codes ne partent pas dans un Referer vers un autre site ; pas `no-referrer`, qui ferait envoyer `Origin: null` à nos propres formulaires), HSTS, `nosniff`, COOP/CORP.
- Corps de requête limité à 16 Kio, délai de 30 s par requête.
- Profil : le skin passe par `/account/skin/{pseudo}`, servi seulement pour les pseudos du compte connecté (pas un relais ouvert) ; PNG 64×64 ou 64×32 vérifié, 64 Kio au plus, gardé 10 min en mémoire. Le joueur en 3D est fait de CSS (classes générées, aucun style en ligne). Les cosmétiques sont lus sur mistly.cc avec un jeton d'accès Mist ID signé pour ce compte (client `mistly-id`, 15 min) : aucun secret partagé entre les deux services. Équiper ou retirer un cosmétique (`/account/cosmetic`, formulaire vérifié) passe par le même jeton : mistly.cc vérifie que le compte Minecraft est à ce Mist ID et qu'il a le droit de le porter.
- Noms affichés nettoyés : caractères de contrôle, de direction et signes combinants (« zalgo ») retirés.

## Abus

- Limites par adresse : pages 60/min, jetons 30/min, **5 créations de compte par heure**, 10 vérifications de pseudo par heure, API d'administration bloquée 1 h après 5 échecs.
- Introduction (premier passage) : un seul formulaire (Origin + anti-CSRF), étapes en CSS sans script ; Entrée dans un champ ne l'envoie pas (bouton par défaut désactivé).
- Synchronisation du launcher (`/api/sync`, jeton d'accès) : activée par le joueur seulement, 40 Kio au plus par compte, un fichier par compte (`synchro/<id>.json`, nom tiré de l'identifiant aléatoire, jamais d'un texte reçu), effacé quand elle est coupée ou le compte supprimé, inclus dans l'export. Le launcher n'y met jamais de jeton ni de mot de passe. Le panel ne peut changer que des réglages listés et vérifiés (langue, thème). La version du launcher (chiffres, lettres, `.`, `-`, `+`, 32 caractères au plus) et son système (Windows ou Linux) sont gardés pour la page du compte.
- « Synchroniser » (formulaire vérifié) : une demande en mémoire seulement ; le launcher qui attend (`/api/sync/wait`, jeton du launcher, 45 s au plus) se synchronise, et la page se recharge avec `<meta http-equiv="refresh">`, sans script.
- Déconnecter mistly.cc (formulaire vérifié) : Mist ID appelle `/api/mistid/signout` du site avec un jeton d'accès de ce compte ; le site oublie les sessions du bug tracker ouvertes avant. Rien d'autre ne passe.
- Page de l'équipe (`/admin`) : seulement pour les Mist ID de `MISTID_ADMINS`, 404 pour les autres ; bannir et débannir par des formulaires vérifiés (origine et jeton anti-CSRF). Aucun identifiant Google ou Discord n'y est montré.
- Avis de l'introduction : transmis à mistly.cc avec un jeton d'accès Mist ID (`/api/mistid/feedback`), sans autre donnée que la note, le texte et la langue.
- Noms d'utilisateur (`@nom`) : uniques, `a-z 0-9 _ .`, des noms réservés (admin, mistly, support…), un changement tous les 7 jours.
- Comptes premium : liés seulement après une preuve Mojang (`hasJoined` sur un défi de 40 caractères hexadécimaux, 2 min, usage unique, lié au Mist ID). Le jeton Minecraft ne quitte jamais le launcher : il ne va que chez Mojang. Un compte premium n'appartient qu'à un Mist ID ; 3 au plus.
- Pseudos hors ligne : 3 par Mist ID, uniques, et **jamais le pseudo d'un compte premium** (vérifié chez Mojang) : personne ne se fait passer pour un vrai joueur.
- Un compte banni ne peut pas revenir en supprimant son Mist ID : les empreintes de ses comptes Google et Discord restent bannies.

## Données personnelles

Le joueur peut télécharger ses données (`/account/export`) et supprimer son Mist ID (`/account/delete`) depuis sa page. Les logs ne contiennent ni jeton, ni code, ni identifiant Google ou Discord.
