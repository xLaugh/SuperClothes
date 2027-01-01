//! Conteneur RSC7 : en-tête, décompression et lecture bornée.
//!
//! Les packs viennent de l'extérieur : aucune taille ni aucun pointeur du
//! fichier n'est utilisé sans être comparé à ce qui a vraiment été lu.

use anyhow::{anyhow, bail, ensure, Result};
use flate2::read::DeflateDecoder;
use std::io::Read;
use std::path::Path;

pub const VERSION_YDD: u32 = 165;
pub const VERSION_YTD: u32 = 13;
pub const VERSION_YMT: u32 = 2;

/// Au-delà, le fichier est refusé (protection contre les archives piégées).
const TAILLE_MAX: usize = 512 << 20;

pub struct Ressource {
    pub version: u32,
    pub(crate) systeme: Vec<u8>,
    pub(crate) graphique: Vec<u8>,
}

/// Taille d'un segment d'après ses drapeaux de pages.
pub fn taille_depuis_drapeaux(d: u32) -> usize {
    let pages = ((d >> 27) & 1)
        + (((d >> 26) & 1) << 1)
        + (((d >> 25) & 1) << 2)
        + (((d >> 24) & 1) << 3)
        + (((d >> 17) & 0x7F) << 4)
        + (((d >> 11) & 0x3F) << 5)
        + (((d >> 7) & 0xF) << 6)
        + (((d >> 5) & 3) << 7)
        + (((d >> 4) & 1) << 8);
    (0x200usize << (d & 0xF)) * pages as usize
}

/// Lit un fichier entier en refusant les tailles déraisonnables.
pub fn lire_fichier(chemin: &Path) -> Result<Vec<u8>> {
    let taille = std::fs::metadata(chemin)?.len();
    ensure!(taille as usize <= TAILLE_MAX, "fichier trop gros ({} Mo)", taille >> 20);
    Ok(std::fs::read(chemin)?)
}

impl Ressource {
    pub fn ouvrir(chemin: &Path, version: u32) -> Result<Self> {
        let r = Self::lire(&lire_fichier(chemin)?)?;
        ensure!(
            r.version == version,
            "version {} inattendue (attendu {})",
            r.version,
            version
        );
        Ok(r)
    }

    pub fn lire(octets: &[u8]) -> Result<Self> {
        ensure!(octets.len() >= 16, "fichier vide ou tronqué");
        let mot = |i: usize| u32::from_le_bytes(octets[i..i + 4].try_into().unwrap());
        if &octets[..4] != b"RSC7" {
            if &octets[..4] == b"RSC8" {
                bail!("format RSC8 (GTA V Enhanced), non pris en charge");
            }
            bail!("en-tête inconnu : fichier chiffré ou abîmé");
        }
        let systeme = taille_depuis_drapeaux(mot(8));
        let graphique = taille_depuis_drapeaux(mot(12));
        let total = systeme + graphique;
        ensure!(total <= TAILLE_MAX, "taille annoncée trop grande ({} Mo)", total >> 20);

        let mut tout = Vec::new();
        DeflateDecoder::new(&octets[16..])
            .take(total as u64)
            .read_to_end(&mut tout)
            .map_err(|_| anyhow!("contenu illisible : fichier chiffré ou abîmé"))?;
        ensure!(tout.len() >= systeme.min(0x40), "contenu tronqué");
        // Certains outils n'écrivent pas le remplissage de la dernière page.
        tout.resize(total, 0);
        let graphique = tout.split_off(systeme);
        Ok(Self { version: mot(4), systeme: tout, graphique })
    }

    pub fn octets(&self, pointeur: u64, longueur: usize) -> Result<&[u8]> {
        let segment = match pointeur >> 28 {
            5 => &self.systeme,
            6 => &self.graphique,
            _ => bail!("pointeur hors ressource ({pointeur:#x})"),
        };
        let debut = (pointeur & 0xFFF_FFFF) as usize;
        debut
            .checked_add(longueur)
            .and_then(|fin| segment.get(debut..fin))
            .ok_or_else(|| anyhow!("lecture hors du fichier ({pointeur:#x} + {longueur})"))
    }

    pub fn u8(&self, p: u64) -> Result<u8> {
        Ok(self.octets(p, 1)?[0])
    }
    pub fn u16(&self, p: u64) -> Result<u16> {
        Ok(u16::from_le_bytes(self.octets(p, 2)?.try_into()?))
    }
    pub fn u32(&self, p: u64) -> Result<u32> {
        Ok(u32::from_le_bytes(self.octets(p, 4)?.try_into()?))
    }
    pub fn u64(&self, p: u64) -> Result<u64> {
        Ok(u64::from_le_bytes(self.octets(p, 8)?.try_into()?))
    }

    /// Tableau de pointeurs 64 bits.
    pub fn pointeurs(&self, p: u64, nombre: usize) -> Result<Vec<u64>> {
        Ok(self
            .octets(p, nombre * 8)?
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }

    /// Chaîne terminée par un zéro, limitée à 256 caractères.
    pub fn chaine(&self, p: u64) -> Result<String> {
        let mut texte = Vec::new();
        for i in 0..256 {
            match self.u8(p + i)? {
                0 => break,
                c => texte.push(c),
            }
        }
        Ok(String::from_utf8_lossy(&texte).into_owned())
    }
}

/// Emballe un segment système unique (fichiers `.ymt`).
pub fn emballer_systeme(version: u32, mut contenu: Vec<u8>) -> Vec<u8> {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;
    // Une seule page de 4 unités, comme le font les outils d'origine.
    let mut decalage = 2;
    while (0x200usize << decalage) * 4 < contenu.len() {
        decalage += 1;
    }
    contenu.resize((0x200usize << decalage) * 4, 0);
    let mut sortie = b"RSC7".to_vec();
    for v in [version, (1 << 25) | decalage as u32, 0x2000_0000] {
        sortie.extend(v.to_le_bytes());
    }
    let mut z = DeflateEncoder::new(sortie, Compression::best());
    z.write_all(&contenu).expect("écriture en mémoire");
    z.finish().expect("écriture en mémoire")
}

/// Réécrit une ressource après avoir modifié son contenu sur place.
pub fn modifier(octets: &[u8], f: impl FnOnce(&mut Vec<u8>, usize) -> Result<()>) -> Result<Vec<u8>> {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;
    let r = Ressource::lire(octets)?;
    let limite = r.systeme.len();
    let mut tout = r.systeme;
    tout.extend(r.graphique);
    f(&mut tout, limite)?;
    let mut z = DeflateEncoder::new(octets[..16].to_vec(), Compression::best());
    z.write_all(&tout)?;
    Ok(z.finish()?)
}

/// Empreinte de noms utilisée par le jeu (Jenkins « one at a time », en minuscules).
pub fn joaat(texte: &str) -> u32 {
    let mut h = 0u32;
    for c in texte.bytes() {
        h = h.wrapping_add(c.to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_connue() {
        assert_eq!(joaat("adder"), 0xB779_A091);
        assert_eq!(joaat("ADDER"), 0xB779_A091);
    }

    #[test]
    fn aller_retour() {
        let f = emballer_systeme(2, (0..5000u32).map(|i| i as u8).collect());
        let r = Ressource::lire(&f).unwrap();
        assert_eq!(r.octets(0x5000_0000, 5000).unwrap()[4999], 4999u32 as u8);
        assert!(r.octets(0x5000_0000, 1 << 24).is_err());
        assert!(r.octets(0x1234, 4).is_err());
    }

    #[test]
    fn refuse_le_contenu_abime() {
        assert!(Ressource::lire(b"RSC7").is_err());
        assert!(Ressource::lire(&[0x42; 64]).is_err());
        let mut f = emballer_systeme(2, vec![7; 9000]);
        f[16..40].fill(0xFF);
        assert!(Ressource::lire(&f).is_err());
    }
}
