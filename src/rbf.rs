//! Format RBF : arbre binaire utilisé par `mp_creaturemetadata_*.ymt`.
//!
//! Ce fichier associe à un numéro de vêtement des réglages comme la hauteur des
//! talons. Si les numéros changent, il doit changer avec eux.

use anyhow::{bail, ensure, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum Noeud {
    Structure { nom: String, reserve: [u8; 4], attributs: u16, enfants: Vec<Noeud> },
    Valeur { nom: String, genre: u8, octets: Vec<u8> },
    Octets(Vec<u8>),
}

impl Noeud {
    pub fn nom(&self) -> &str {
        match self {
            Self::Structure { nom, .. } | Self::Valeur { nom, .. } => nom,
            Self::Octets(_) => "",
        }
    }

    pub fn enfants(&self) -> &[Noeud] {
        match self {
            Self::Structure { enfants, .. } => enfants,
            _ => &[],
        }
    }

    pub fn entier(&self, champ: &str) -> Option<u32> {
        self.enfants().iter().find_map(|e| match e {
            Self::Valeur { nom, genre: 0x10, octets } if nom == champ => {
                Some(u32::from_le_bytes(octets[..].try_into().ok()?))
            }
            _ => None,
        })
    }

    pub fn fixer_entier(&mut self, champ: &str, valeur: u32) {
        if let Self::Structure { enfants, .. } = self {
            for e in enfants {
                if let Self::Valeur { nom, octets, .. } = e {
                    if nom == champ {
                        *octets = valeur.to_le_bytes().to_vec();
                    }
                }
            }
        }
    }
}

struct Curseur<'a>(&'a [u8]);

impl<'a> Curseur<'a> {
    fn prendre(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.0.len(), "fichier RBF tronqué");
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.prendre(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.prendre(2)?.try_into()?))
    }
}

pub fn lire(octets: &[u8]) -> Result<Noeud> {
    ensure!(octets.starts_with(b"RBF0"), "en-tête RBF absent");
    let mut c = Curseur(&octets[4..]);
    let mut noms: Vec<String> = Vec::new();
    let mut pile: Vec<Noeud> = Vec::new();
    loop {
        let index = c.u8()?;
        let noeud = match index {
            0xFF => {
                ensure!(c.u8()? == 0xFF, "fin de structure invalide");
                match pile.pop() {
                    Some(n) if pile.is_empty() => return Ok(n),
                    Some(n) => n,
                    None => bail!("structure fermée en trop"),
                }
            }
            0xFD => {
                ensure!(c.u8()? == 0xFF, "bloc d'octets invalide");
                let n = u32::from_le_bytes(c.prendre(4)?.try_into()?) as usize;
                Noeud::Octets(c.prendre(n)?.to_vec())
            }
            _ => {
                let genre = c.u8()?;
                if index as usize == noms.len() {
                    let n = c.u16()? as usize;
                    noms.push(String::from_utf8_lossy(c.prendre(n)?).into_owned());
                }
                let Some(nom) = noms.get(index as usize).cloned() else {
                    bail!("nom de champ {index} inconnu");
                };
                let taille = match genre {
                    0 => {
                        ensure!(pile.len() < 64, "structures trop imbriquées");
                        let reserve = c.prendre(4)?.try_into()?;
                        let attributs = c.u16()?;
                        pile.push(Noeud::Structure { nom, reserve, attributs, enfants: Vec::new() });
                        continue;
                    }
                    0x10 | 0x40 => 4,
                    0x20 | 0x30 => 0,
                    0x50 => 12,
                    0x60 => c.u16()? as usize,
                    _ => bail!("type de champ {genre:#x} inconnu"),
                };
                Noeud::Valeur { nom, genre, octets: c.prendre(taille)?.to_vec() }
            }
        };
        match pile.last_mut() {
            Some(Noeud::Structure { enfants, .. }) => enfants.push(noeud),
            _ => bail!("valeur hors structure"),
        }
    }
}

pub fn ecrire(racine: &Noeud) -> Vec<u8> {
    fn entete(s: &mut Vec<u8>, noms: &mut Vec<String>, nom: &str, genre: u8) {
        match noms.iter().position(|n| n == nom) {
            Some(i) => s.extend([i as u8, genre]),
            None => {
                s.extend([noms.len() as u8, genre]);
                s.extend((nom.len() as u16).to_le_bytes());
                s.extend(nom.as_bytes());
                noms.push(nom.to_string());
            }
        }
    }
    fn noeud(s: &mut Vec<u8>, noms: &mut Vec<String>, n: &Noeud) {
        match n {
            Noeud::Structure { nom, reserve, attributs, enfants } => {
                entete(s, noms, nom, 0);
                s.extend(reserve);
                s.extend(attributs.to_le_bytes());
                for e in enfants {
                    noeud(s, noms, e);
                }
                s.extend([0xFF, 0xFF]);
            }
            Noeud::Valeur { nom, genre, octets } => {
                entete(s, noms, nom, *genre);
                if *genre == 0x60 {
                    s.extend((octets.len() as u16).to_le_bytes());
                }
                s.extend(octets);
            }
            Noeud::Octets(o) => {
                s.extend([0xFD, 0xFF]);
                s.extend((o.len() as u32).to_le_bytes());
                s.extend(o);
            }
        }
    }
    let mut s = b"RBF0".to_vec();
    noeud(&mut s, &mut Vec::new(), racine);
    s
}
