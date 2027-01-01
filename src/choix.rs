//! Décisions « garder / retirer », enregistrées à côté des packs.

use crate::catalogue::est_pack;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Garder,
    Retirer,
}

#[derive(Serialize, Deserialize)]
struct Fichier {
    version: u32,
    choix: BTreeMap<String, Decision>,
    /// Vêtements à ne jamais alléger.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    intacts: BTreeSet<String>,
}

pub struct Choix {
    pub chemin: PathBuf,
    pub decisions: BTreeMap<String, Decision>,
    pub intacts: BTreeSet<String>,
    pub avertissement: Option<String>,
}

/// Le fichier va dans le dossier ouvert, ou à côté si ce dossier est lui-même un pack.
pub fn emplacement(racine: &Path) -> PathBuf {
    if est_pack(racine) {
        if let (Some(parent), Some(nom)) = (racine.parent(), racine.file_name()) {
            return parent.join(format!("superclothes-choix-{}.json", nom.to_string_lossy()));
        }
    }
    racine.join("superclothes-choix.json")
}

impl Choix {
    pub fn charger(racine: &Path) -> Self {
        let chemin = emplacement(racine);
        let mut c = Choix { chemin, decisions: BTreeMap::new(), intacts: BTreeSet::new(), avertissement: None };
        let Ok(texte) = std::fs::read_to_string(&c.chemin) else { return c };
        match serde_json::from_str::<Fichier>(&texte) {
            Ok(f) => (c.decisions, c.intacts) = (f.choix, f.intacts),
            Err(e) => {
                // On met le fichier de côté : il ne doit jamais être écrasé par un fichier vide.
                let secours = c.chemin.with_extension("illisible.json");
                let _ = std::fs::rename(&c.chemin, &secours);
                c.avertissement =
                    Some(format!("Choix précédents illisibles ({e}). Ancien fichier mis de côté : {}", secours.display()));
            }
        }
        c
    }

    pub fn de(&self, cle: &str) -> Option<Decision> {
        self.decisions.get(cle).copied()
    }

    pub fn fixer(&mut self, cle: &str, d: Option<Decision>) {
        match d {
            Some(d) => self.decisions.insert(cle.to_string(), d),
            None => self.decisions.remove(cle),
        };
    }

    pub fn enregistrer(&self) -> Result<()> {
        let f = Fichier { version: 1, choix: self.decisions.clone(), intacts: self.intacts.clone() };
        let provisoire = self.chemin.with_extension("json.tmp");
        std::fs::write(&provisoire, serde_json::to_string_pretty(&f)?)
            .and_then(|_| std::fs::rename(&provisoire, &self.chemin))
            .with_context(|| format!("impossible d'enregistrer {}", self.chemin.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choix_conserves_et_fichier_abime_mis_de_cote() {
        let d = std::env::temp_dir().join(format!("superclothes-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut c = Choix::charger(&d);
        c.fixer("a", Some(Decision::Garder));
        c.fixer("b", Some(Decision::Retirer));
        c.fixer("c", Some(Decision::Retirer));
        c.fixer("c", None);
        c.intacts.insert("a".into());
        c.enregistrer().unwrap();
        let c = Choix::charger(&d);
        assert_eq!((c.de("a"), c.de("b"), c.de("c")), (Some(Decision::Garder), Some(Decision::Retirer), None));
        assert!(c.intacts.contains("a") && c.intacts.len() == 1);
        std::fs::write(&c.chemin, "{").unwrap();
        let c = Choix::charger(&d);
        assert!(c.avertissement.is_some() && d.join("superclothes-choix.illisible.json").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
