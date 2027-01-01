//! Mises à jour : cherche la dernière version publiée sur GitHub, la télécharge et prend sa place.
//!
//! Windows refuse d'écraser un programme lancé, mais accepte de le renommer : l'ancien est mis
//! de côté, le nouveau prend son nom, et le ménage se fait au démarrage suivant.

use anyhow::{anyhow, bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEPOT: &str = "https://github.com/xLaugh/SuperClothes";
const FICHIER: &str = "superclothes.exe";
const TAILLE_MAX: u64 = 200 << 20;

/// D'où viennent les versions, et le début que doit avoir toute adresse de téléchargement.
#[derive(Clone)]
pub struct Source {
    pub api: String,
    pub prefixe: String,
}

impl Source {
    pub fn officielle() -> Self {
        // Fixée à la compilation, pour essayer une mise à jour sans rien publier.
        if let Some(local) = option_env!("SUPERCLOTHES_SOURCE_ESSAI") {
            return Self { api: format!("{local}/latest"), prefixe: format!("{local}/") };
        }
        Self {
            api: "https://api.github.com/repos/xLaugh/SuperClothes/releases/latest".into(),
            prefixe: format!("{DEPOT}/releases/download/"),
        }
    }

    fn agent(&self, duree: Duration) -> ureq::Agent {
        use ureq::tls::{RootCerts, TlsConfig};
        ureq::Agent::config_builder()
            .https_only(self.api.starts_with("https://"))
            .http_status_as_error(false)
            .user_agent("SuperClothes")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(duree))
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .build()
            .into()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Nouvelle {
    pub version: String,
    pub taille: u64,
    url: String,
    empreinte: String,
}

#[derive(Debug, PartialEq)]
pub enum Recherche {
    AJour,
    /// Le dépôt n'a encore aucune version.
    Aucune,
    Nouvelle(Nouvelle),
}

#[derive(serde::Deserialize)]
struct Publication {
    tag_name: String,
    assets: Vec<Piece>,
}

#[derive(serde::Deserialize)]
struct Piece {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

fn numeros(v: &str) -> Option<[u32; 3]> {
    let l: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    l.try_into().ok()
}

pub fn chercher(s: &Source, actuelle: &str) -> Result<Recherche> {
    let mut r = s
        .agent(Duration::from_secs(30))
        .get(&s.api)
        .header("Accept", "application/vnd.github+json")
        .call()
        .context("GitHub ne répond pas")?;
    match r.status().as_u16() {
        200 => {}
        404 => return Ok(Recherche::Aucune),
        403 | 429 => bail!("GitHub demande d'attendre un peu avant de réessayer"),
        n => bail!("GitHub répond par l'erreur {n}"),
    }
    let texte = r.body_mut().with_config().limit(4 << 20).read_to_string()?;
    let p: Publication = serde_json::from_str(&texte).context("réponse de GitHub inattendue")?;
    let (Some(publiee), Some(ici)) = (numeros(&p.tag_name), numeros(actuelle)) else {
        bail!("numéro de version inattendu : {}", p.tag_name);
    };
    if publiee <= ici {
        return Ok(Recherche::AJour);
    }
    let version = publiee.map(|n| n.to_string()).join(".");
    let f = p.assets.into_iter().find(|a| a.name.eq_ignore_ascii_case(FICHIER));
    let f = f.ok_or_else(|| anyhow!("la version {version} est publiée sans {FICHIER}"))?;
    let empreinte = f.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_ascii_lowercase);
    let empreinte = empreinte.filter(|e| e.len() == 64).ok_or_else(|| anyhow!("la version {version} n'a pas d'empreinte"))?;
    ensure!(f.browser_download_url.starts_with(&s.prefixe), "adresse de téléchargement inattendue");
    ensure!(f.size > 0 && f.size <= TAILLE_MAX, "taille de téléchargement inattendue");
    Ok(Recherche::Nouvelle(Nouvelle { version, taille: f.size, url: f.browser_download_url, empreinte }))
}

fn voisin(exe: &Path, quoi: &str) -> PathBuf {
    let nom = exe.file_stem().unwrap_or_default().to_string_lossy();
    exe.with_file_name(format!("{nom}-{quoi}-{}.tmp", std::process::id()))
}

/// Télécharge la version, la contrôle, puis la met à la place de `exe`. En cas d'échec, `exe` ne change pas.
pub fn installer(s: &Source, n: &Nouvelle, exe: &Path, fait: &AtomicU64) -> Result<()> {
    let neuf = voisin(exe, "maj");
    let resultat = telecharger(s, n, &neuf, fait).and_then(|_| remplacer(exe, &neuf));
    if resultat.is_err() {
        let _ = std::fs::remove_file(&neuf);
    }
    resultat
}

fn telecharger(s: &Source, n: &Nouvelle, vers: &Path, fait: &AtomicU64) -> Result<()> {
    let mut r = s.agent(Duration::from_secs(1800)).get(&n.url).call().context("téléchargement impossible")?;
    ensure!(r.status().as_u16() == 200, "téléchargement refusé ({})", r.status().as_u16());
    let dossier = || format!("impossible d'écrire dans {}", vers.parent().unwrap_or(vers).display());
    let mut sortie = std::fs::File::create(vers).with_context(dossier)?;
    let mut entree = r.body_mut().with_config().limit(TAILLE_MAX).reader();
    let (mut calcul, mut total, mut tampon, mut debut) = (Sha256::new(), 0, vec![0; 1 << 16], [0; 2]);
    loop {
        let k = entree.read(&mut tampon).context("téléchargement interrompu")?;
        if k == 0 {
            break;
        }
        if total == 0 && k >= 2 {
            debut.copy_from_slice(&tampon[..2]);
        }
        total += k as u64;
        ensure!(total <= n.taille, "fichier plus long que prévu");
        calcul.update(&tampon[..k]);
        sortie.write_all(&tampon[..k]).with_context(dossier)?;
        fait.store(total, Ordering::Relaxed);
    }
    sortie.sync_all()?;
    let recue: String = calcul.finalize().iter().map(|o| format!("{o:02x}")).collect();
    ensure!(total == n.taille && recue == n.empreinte, "fichier reçu abîmé, rien n'a été changé");
    ensure!(debut == *b"MZ", "le fichier reçu n'est pas un programme Windows");
    Ok(())
}

fn remplacer(exe: &Path, neuf: &Path) -> Result<()> {
    let ancien = voisin(exe, "ancien");
    let _ = std::fs::remove_file(&ancien);
    std::fs::rename(exe, &ancien).context("impossible de mettre l'ancienne version de côté")?;
    if let Err(e) = std::fs::rename(neuf, exe) {
        std::fs::rename(&ancien, exe).context("ancienne version restée sous un autre nom")?;
        return Err(e).context("impossible de mettre la nouvelle version en place");
    }
    Ok(())
}

/// Efface les restes d'une mise à jour. Un fichier encore utilisé reste, pour la fois suivante.
pub fn nettoyer(exe: &Path) {
    let nom = exe.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Some(fichiers) = exe.parent().and_then(|d| std::fs::read_dir(d).ok()) else { return };
    for f in fichiers.flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        let Some(reste) = n.strip_prefix(&nom).and_then(|n| n.strip_suffix(".tmp")) else { continue };
        let numero = |p: &str| reste.strip_prefix(p).is_some_and(|k| !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()));
        // Un téléchargement récent est peut-être celui d'une autre fenêtre du logiciel.
        let vieux = || f.metadata().and_then(|m| m.modified()).ok().and_then(|d| d.elapsed().ok()).is_some_and(|d| d.as_secs() > 86400);
        if numero("-ancien-") || numero("-maj-") && vieux() {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Petit serveur local : `/latest` décrit la version, `/f.exe` la donne.
    fn serveur(version: &str, octets: &'static [u8], empreinte: Option<String>) -> Source {
        let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", ecoute.local_addr().unwrap());
        let description = serde_json::json!({
            "tag_name": version,
            "assets": [{"name": "superclothes.exe", "size": octets.len(), "browser_download_url": format!("{base}/f.exe"),
                "digest": empreinte.map(|e| format!("sha256:{e}"))}],
        })
        .to_string();
        std::thread::spawn(move || {
            for c in ecoute.incoming() {
                let mut c = c.unwrap();
                let mut demande = Vec::new();
                let mut o = [0];
                while !demande.ends_with(b"\r\n\r\n") && c.read(&mut o).unwrap() == 1 {
                    demande.push(o[0]);
                }
                let (code, corps) = match demande {
                    d if d.starts_with(b"GET /latest ") => ("200 OK", description.as_bytes()),
                    d if d.starts_with(b"GET /f.exe ") => ("200 OK", octets),
                    _ => ("404 Not Found", &b"{}"[..]),
                };
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corps.len());
                let _ = c.write_all(corps);
            }
        });
        Source { api: format!("{base}/latest"), prefixe: format!("{base}/") }
    }

    fn empreinte(o: &[u8]) -> Option<String> {
        Some(Sha256::digest(o).iter().map(|x| format!("{x:02x}")).collect())
    }

    #[test]
    fn versions() {
        assert!(numeros("v0.10.0") > numeros("0.9.9"));
        assert_eq!(numeros("v1.2"), None);
        assert_eq!(numeros("1.2.3-essai"), None);
        assert!(numeros(VERSION).is_some());
    }

    #[test]
    fn mettre_a_jour() {
        let d = std::env::temp_dir().join(format!("superclothes-maj-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("superclothes.exe");
        std::fs::write(&exe, b"MZ ancien").unwrap();
        let fait = AtomicU64::new(0);
        let neuf: &[u8] = b"MZ nouveau programme";

        let s = serveur("v0.2.0", neuf, empreinte(neuf));
        assert_eq!(chercher(&s, "0.2.0").unwrap(), Recherche::AJour);
        assert_eq!(chercher(&s, "0.3.0").unwrap(), Recherche::AJour, "jamais de retour en arrière");
        let Recherche::Nouvelle(n) = chercher(&s, "0.1.9").unwrap() else { panic!() };
        assert_eq!(n.version, "0.2.0");
        installer(&s, &n, &exe, &fait).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), neuf);
        assert_eq!(fait.load(Ordering::Relaxed), neuf.len() as u64);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "l'ancien attend à côté");
        std::fs::write(d.join("superclothes-ancien-notes.tmp"), b"pas a nous").unwrap();
        nettoyer(&exe);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "seul l'ancien programme est effacé");

        // Fichier abîmé, ou qui n'est pas un programme : rien ne change.
        for (octets, e) in [(&b"MZ autre"[..], empreinte(b"MZ prevu")), (&b"<html>"[..], empreinte(b"<html>"))] {
            let s = serveur("v0.3.0", octets, e);
            let Recherche::Nouvelle(n) = chercher(&s, "0.2.0").unwrap() else { panic!() };
            assert!(installer(&s, &n, &exe, &fait).is_err());
            assert_eq!(std::fs::read(&exe).unwrap(), neuf);
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        }
        // Sans empreinte, ou depuis une autre adresse : refus.
        assert!(chercher(&serveur("v0.3.0", neuf, None), "0.2.0").is_err());
        let ailleurs = Source { prefixe: Source::officielle().prefixe, ..serveur("v0.3.0", neuf, empreinte(neuf)) };
        assert!(chercher(&ailleurs, "0.2.0").is_err());
        let vide = Source { api: s.api.replace("latest", "rien"), ..s };
        assert_eq!(chercher(&vide, "0.1.0").unwrap(), Recherche::Aucune);
        std::fs::remove_dir_all(d).unwrap();
    }
}
