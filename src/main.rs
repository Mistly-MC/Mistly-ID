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
//! Mistly ID (`id.mistly.cc`) : le compte Mistly, pour se connecter avec Google ou Discord aux
//! services Mistly (launcher, réseau, site). Service à part du site : ses secrets, ses données et
//! son conteneur ne sont pas ceux de mistly.cc. Voir `README.md` pour les variables
//! d'environnement et `SECURITY.md` pour les protections.

mod admin;
mod captcha;
mod cle;
mod compte;
mod config;
mod debit;
mod fournisseurs;
mod intro;
mod oauth;
mod outils;
mod pages;
mod panel;
mod profil;
mod scene;
mod stockage;
mod apercu;
mod appels;
mod synchro;
mod tenue;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::{get, post};
use std::sync::Arc;
use std::time::Duration;

pub struct Etat {
    pub config: config::Config,
    pub stockage: stockage::Stockage,
    pub cle: cle::Cle,
    pub http: reqwest::Client,
    pub debit: debit::Debit,
    pub profil: profil::Cache,
    /// « Synchroniser » : les demandes au launcher (en mémoire)
    pub appels: appels::Appels,
    /// Tableau de bord de l'équipe (a0.mistly.cc) : mot de passe et sessions
    pub panel: panel::Panel,
}

/// La CSP de toutes les pages : aucun script, aucun style en ligne, aucune image ou police
/// d'ailleurs ; les formulaires (et leurs redirections) ne vont que chez nous, chez Google et
/// Discord (connexion), vers le launcher (127.0.0.1) et vers mistly.cc (`site`, retour exact du
/// bug tracker après l'autorisation) et le tableau de bord de l'équipe (`panel`, idem).
///
/// `captcha` : le script et le cadre de Cloudflare Turnstile, sur les trois pages qui l'affichent.
fn csp(site: &str, panel: &str, captcha: bool) -> String {
    let turnstile = if captcha { format!("script-src {0}; frame-src {0}; ", captcha::ORIGINE) } else { String::new() };
    format!(
        "default-src 'none'; {turnstile} style-src 'self'; img-src 'self' data:; font-src 'self'; form-action 'self' https://accounts.google.com https://discord.com http://127.0.0.1:* {site} {panel}; \
         frame-ancestors 'none'; base-uri 'none'"
    )
}

/// Sans et avec captcha.
static CSP: std::sync::OnceLock<[HeaderValue; 2]> = std::sync::OnceLock::new();

/// En-têtes de sécurité de toutes les réponses.
async fn securite(req: Request, next: Next) -> Response {
    let style = req.uri().path() == "/style.css" || req.uri().path().starts_with("/assets/");
    // le skin d'un compte (et ses vignettes) : public chez Mojang, gardé par ce navigateur seulement
    let skin = ["/account/skin/", "/account/preview/"].iter().any(|p| req.uri().path().starts_with(p));
    let mut res = next.run(req).await;
    // une erreur ne se garde pas : pendant un déploiement, l'ancienne version répond 404 pour un
    // fichier de la nouvelle, et Cloudflare le garderait un jour
    let trouve = res.status().is_success();
    let captcha = res.extensions().get::<captcha::AvecCaptcha>().is_some();
    let h = res.headers_mut();
    if let Some(csp) = CSP.get() {
        h.insert("content-security-policy", csp[usize::from(captcha)].clone());
    }
    let mut mettre = |nom: &'static str, valeur: &'static str| {
        h.insert(nom, HeaderValue::from_static(valeur));
    };
    mettre("strict-transport-security", "max-age=63072000; includeSubDomains");
    mettre("x-content-type-options", "nosniff");
    mettre("x-frame-options", "DENY");
    // les codes et états des adresses ne partent jamais dans un Referer vers un autre site.
    // Pas `no-referrer` : le navigateur enverrait alors `Origin: null` avec nos propres
    // formulaires, et la vérification de l'origine les refuserait tous.
    mettre("referrer-policy", "same-origin");
    mettre("cross-origin-opener-policy", "same-origin");
    mettre("cross-origin-resource-policy", "same-origin");
    mettre("permissions-policy", "camera=(), microphone=(), geolocation=(), payment=(), usb=(), interest-cohort=()");
    if style && trouve {
        mettre("cache-control", "public, max-age=86400");
    } else if skin && trouve {
        mettre("cache-control", "private, max-age=600");
    } else {
        // rien d'un compte ne reste dans un cache
        mettre("cache-control", "no-store");
        mettre("pragma", "no-cache");
    }
    h.remove(header::SERVER);
    res
}

/// `dev` : en local seulement, le site peut répondre en `http://`.
pub fn http(dev: bool) -> reqwest::Client {
    static TLS: std::sync::Once = std::sync::Once::new();
    TLS.call_once(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    reqwest::Client::builder()
        .user_agent("Mistly-ID/1.0 (+https://id.mistly.cc)")
        // pas de redirection suivie : Google, Discord et Mojang répondent directement
        .redirect(reqwest::redirect::Policy::none())
        .https_only(!dev)
        .connect_timeout(Duration::from_secs(5))
        .build()
        .expect("client HTTP")
}

pub fn routes(etat: Arc<Etat>) -> Router {
    // `site` vient de la configuration (https, sans `/` final) : jamais d'un texte reçu
    let _ = CSP.set([false, true].map(|captcha| HeaderValue::from_str(&csp(&etat.config.site, &etat.config.panel, captcha)).expect("CSP valide")));
    Router::new()
        .route("/", get(pages::accueil))
        .route("/style.css", get(pages::style))
        .route("/assets/{fichier}", get(pages::ressource))
        .route("/login/{fournisseur}", post(pages::commencer))
        .route("/login/{fournisseur}/callback", get(pages::rappel))
        .route("/logout", post(pages::deconnexion))
        .route("/account/name", post(pages::renommer))
        .route("/account/username", post(pages::changer_utilisateur))
        .route("/account/premium/remove", post(pages::retirer_premium))
        .route("/account/skin/{pseudo}", get(pages::skin))
        .route("/account/preview/{pseudo}/{id}", get(pages::apercu))
        .route("/account/companion", post(pages::minime))
        .route("/account/review", post(pages::avis))
        .route("/account/dashboard/signout", post(pages::deconnecter_panel))
        .route("/account/minecraft/add", post(pages::ajouter_pseudo))
        .route("/account/minecraft/remove", post(pages::retirer_pseudo))
        .route("/account/link/{fournisseur}", post(pages::lier))
        .route("/account/unlink/{fournisseur}", post(pages::delier))
        .route("/account/signout-everywhere", post(pages::partout))
        .route("/account/delete", post(pages::supprimer))
        .route("/account/export", get(pages::exporter))
        .route("/oauth/authorize", get(oauth::autoriser))
        .route("/oauth/continue", get(oauth::continuer))
        .route("/oauth/decision", post(oauth::decision))
        .route("/oauth/token", post(oauth::jeton))
        .route("/oauth/revoke", post(oauth::revoquer))
        .route("/api/me", get(oauth::moi))
        .route("/api/users/{nom}", get(oauth::chercher_utilisateur))
        .route("/api/minecraft", post(oauth::lier_pseudo).delete(oauth::delier_pseudo))
        .route("/api/minecraft/premium/challenge", post(oauth::defi_premium))
        .route("/api/minecraft/premium", post(oauth::lier_premium))
        // réglages et profils du launcher : plus que les 16 Kio des autres requêtes
        .route("/api/sync", get(synchro::lire).put(synchro::envoyer).layer(DefaultBodyLimit::max(stockage::MAX_SYNCHRO + 4096)))
        .route("/account/sync", post(synchro::regler))
        .route("/account/sync-now", post(synchro::demander))
        .route("/api/sync/wait", get(synchro::attendre))
        .route("/account/site/signout", post(pages::deconnecter_site))
        .route("/account/cosmetic", post(pages::cosmetique))
        .route("/account/telemetry", post(synchro::telemetrie))
        .route("/account/launcher", post(synchro::launcher))
        .route("/welcome", post(intro::envoyer))
        .route("/welcome/skip", post(intro::passer))
        .route("/.well-known/jwks.json", get(oauth::jwks))
        .route("/.well-known/oauth-authorization-server", get(oauth::metadonnees))
        .route("/admin/api/account", get(admin::compte))
        .route("/admin/api/ban", post(admin::bannir))
        .route("/admin/api/unban", post(admin::debannir))
        .route("/admin/api/stats", get(admin::stats))
        .route("/health", get(|| async { "ok" }))
        .fallback(pages::introuvable)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(axum::middleware::from_fn(securite))
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(axum::http::StatusCode::REQUEST_TIMEOUT, Duration::from_secs(30)))
        // en dernier, donc avant tout le reste : l'adresse du tableau de bord a ses propres pages
        .layer(axum::middleware::from_fn_with_state(etat.clone(), panel::aiguillage))
        .with_state(etat)
}

/// Ctrl+C, ou SIGTERM (arrêt du conteneur).
async fn arret() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests;

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--generate-key") {
        let graine = cle::Cle::nouvelle_graine();
        let c = cle::Cle::depuis_graine(&graine).expect("clé");
        println!("MISTID_SIGNING_KEY={graine}");
        println!("MISTID_PUBLIC_KEY={}  (pour mistly.cc)", c.publique());
        return;
    }
    let config = match config::Config::depuis_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Mistly ID : {e}");
            std::process::exit(1);
        }
    };
    let cle = match std::env::var("MISTID_SIGNING_KEY").ok().and_then(|k| cle::Cle::depuis_graine(&k)) {
        Some(c) => c,
        None if config.dev => {
            eprintln!("Mistly ID : clé de signature temporaire (MISTID_DEV=1)");
            cle::Cle::depuis_graine(&cle::Cle::nouvelle_graine()).expect("clé")
        }
        None => {
            eprintln!("Mistly ID : MISTID_SIGNING_KEY manquante ou invalide (mistly-id --generate-key en donne une)");
            std::process::exit(1);
        }
    };
    // la clé est lue : elle ne reste pas dans l'environnement du processus
    // SAFETY : un seul fil d'exécution pour l'instant (avant le serveur et les tâches)
    let panel = panel::Panel::new(std::env::var("ADMIN_PASSWORD").ok().as_deref().map(str::trim).filter(|m| !m.is_empty()));
    unsafe {
        std::env::remove_var("MISTID_SIGNING_KEY");
        std::env::remove_var("ADMIN_PASSWORD");
    }
    if config.google.is_none() && config.discord.is_none() {
        eprintln!("Mistly ID : ni Google ni Discord configuré, personne ne pourra se connecter");
    }
    if config.turnstile.is_none() {
        eprintln!("Mistly ID : pas de captcha (TURNSTILE_SITE_KEY et TURNSTILE_SECRET_KEY)");
    }
    let port = config.port;
    let etat = Arc::new(Etat { stockage: stockage::Stockage::ouvrir(config.dossier.clone()), http: http(config.dev), config, cle, debit: debit::Debit::default(), profil: profil::Cache::default(), appels: Default::default(), panel });
    println!("Mistly ID : clé publique {} (kid {}), {} comptes", etat.cle.publique(), etat.cle.kid, etat.stockage.nombre());

    if etat.panel.actif() && !etat.stockage.tous().iter().any(|c| admin::est_admin(&etat, c)) {
        eprintln!("Tableau de bord : aucun Mist ID admin, personne ne pourra entrer (MISTID_ADMINS)");
    }

    let menage = etat.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(600)).await;
            menage.stockage.menage();
            menage.debit.menage();
        }
    });

    let app = routes(etat);
    let ecoute = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.expect("port");
    println!("Mistly ID sur le port {port}");
    servir(ecoute, app, arret()).await;
}

/// Temps laissé aux requêtes en cours quand le serveur s'arrête.
const DELAI_ARRET: Duration = Duration::from_secs(2);

/// Sert jusqu'à `arret`, puis laisse au plus `DELAI_ARRET` aux requêtes en cours. Une seule requête
/// inachevée retiendrait sinon le processus 30 secondes : son port est déjà fermé, mais le proxy lui
/// envoie des visiteurs tant que son conteneur existe (erreurs 502 à chaque déploiement). Rien ne se
/// perd : chaque changement est déjà écrit sur le disque.
async fn servir(ecoute: tokio::net::TcpListener, app: Router, arret: impl Future<Output = ()> + Send + 'static) {
    let (prevenir, prevenu) = tokio::sync::oneshot::channel::<()>();
    let serveur = axum::serve(ecoute, app).with_graceful_shutdown(async move {
        arret.await;
        let _ = prevenir.send(());
    });
    tokio::select! {
        r = serveur.into_future() => r.expect("serveur"),
        () = async {
            let _ = prevenu.await;
            tokio::time::sleep(DELAI_ARRET).await;
        } => {}
    }
}
