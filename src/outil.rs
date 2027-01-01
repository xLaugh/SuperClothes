//! Outil en ligne de commande : mêmes fonctions que le logiciel, sans fenêtre.

use anyhow::{anyhow, bail, Result};
use superclothes::allegement::{alleger, comparer, peser, Niveau, Perte, SEUIL};
use superclothes::catalogue::{lister, Catalogue};
use superclothes::choix::{Choix, Decision};
use superclothes::export::{self, Avancement, Mode, Options};
use superclothes::rendu::{cadrer, rendre, Mips, Scene, Vue};
use superclothes::retouche::{Couleurs, Retouche, Retouches};
use superclothes::{modele, rbf, rsc7, texture, verification, ymt};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;

const AIDE: &str = "superclothes-outil <commande>
  formats  <dossier>                       lit chaque fichier et compte les formats
  lister   <dossier>                       packs, vêtements et problèmes
  planche  <dossier> <filtre> <image.png>  planche de vignettes des clés contenant le filtre
  exporter <dossier> <parent> <nom> <fusion|parpack|numeros> [indecis] [autres] [choix=<cles.json>] [alleger=<signales|tous|reduits>]
  cles     <dossier>                       toutes les clés, une par ligne
  verifier <pack exporté>
  essai-allegement <dossier> <signales|tous|reduits> <un fichier sur N> [filtre]  allège en mémoire et compare
  essai-retouche <dossier> <un fichier sur N>  recolore en mémoire, relit, et compare";

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| a.get(i).map(String::as_str).ok_or_else(|| anyhow!("{AIDE}"));
    let debut = std::time::Instant::now();
    match arg(0)? {
        "formats" => formats(Path::new(arg(1)?)),
        "lister" => inventaire(Path::new(arg(1)?))?,
        "planche" => planche(Path::new(arg(1)?), arg(2)?, arg(3)?, a.get(4).and_then(|x| x.parse().ok()))?,
        "exporter" => {
            let c = Catalogue::ouvrir(Path::new(arg(1)?))?;
            let o = Options {
                parent: arg(2)?.into(),
                nom: arg(3)?.into(),
                mode: match arg(4)? {
                    "fusion" => Mode::Fusion,
                    "parpack" => Mode::ParPack,
                    "numeros" => Mode::ParPackNumerosGardes,
                    _ => bail!("{AIDE}"),
                },
                inclure_indecis: a.iter().any(|x| x == "indecis"),
                autres_fichiers: a.iter().any(|x| x == "autres"),
                allegement: a.iter().find_map(|x| x.strip_prefix("alleger=")).map(niveau).transpose()?.unwrap_or_default(),
            };
            let mut choix = Choix::charger(&c.racine);
            if let Some(f) = a.iter().find_map(|x| x.strip_prefix("choix=")) {
                choix.decisions = serde_json::from_slice::<BTreeMap<String, Decision>>(&std::fs::read(f)?)?;
            }
            let plan = export::preparer(&c, &choix, &Retouches::charger(&c.racine), &o)?;
            println!("{} gardés, {} images, {} places vides, {} déplacés, {} Mo", plan.gardes, plan.images, plan.vides, plan.deplaces, plan.octets >> 20);
            plan.avertissements.iter().for_each(|x| println!("  ! {x}"));
            let avancement = Avancement::default();
            let d = export::executer(&c, &plan, &o, &avancement)?;
            println!("{:?}", avancement.allegement.lock().unwrap());
            println!("écrit dans {} en {:?}", d.display(), debut.elapsed());
            rapport(&d)?;
        }
        "cles" => {
            Catalogue::ouvrir(Path::new(arg(1)?))?.vetements.iter().for_each(|v| println!("{}", v.cle));
            return Ok(());
        }
        "essai-allegement" => essai_allegement(Path::new(arg(1)?), niveau(arg(2)?)?, arg(3)?.parse()?, a.get(4).map_or("", |x| x))?,
        "essai-retouche" => essai_retouche(Path::new(arg(1)?), arg(2)?.parse()?),
        "verifier" => rapport(Path::new(arg(1)?))?,
        _ => bail!("{AIDE}"),
    }
    println!("{:?}", debut.elapsed());
    Ok(())
}

fn niveau(x: &str) -> Result<Niveau> {
    Ok(match x {
        "signales" => Niveau::Signales,
        "tous" => Niveau::Tous,
        "reduits" => Niveau::Reduits,
        _ => bail!("{AIDE}"),
    })
}

/// Rien n'est écrit : chaque fichier est allégé en mémoire, relu, et comparé à l'original.
fn essai_allegement(d: &Path, n: Niveau, pas: usize, filtre: &str) -> Result<()> {
    let mut liste = Vec::new();
    lister(d, 16, &mut liste);
    liste.retain(|p| {
        p.extension().is_some_and(|e| e == "ytd" || e == "ydd")
            && p.to_string_lossy().contains(filtre)
            && (n != Niveau::Signales || peser(p).is_some_and(|x| x.textures > SEUIL))
    });
    let liste: Vec<_> = liste.into_iter().step_by(pas.max(1)).collect();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(12).build()?;
    let r: Vec<_> = pool.install(|| {
        liste
            .par_iter()
            .map(|p| {
                let o = rsc7::lire_fichier(p)?;
                let avant = peser(p).unwrap_or_default().textures;
                let Some(x) = alleger(&o, n)? else { return Ok((avant, avant, None, 0, f64::INFINITY)) };
                let (diff, psnr) = comparer(&o, &x.octets)?;
                if p.extension().is_some_and(|e| e == "ydd") {
                    let (a, b) = (modele::lire_ydd(&o, 64)?, modele::lire_ydd(&x.octets, 64)?);
                    if a.triangles() != b.triangles() || a.min != b.min || a.max != b.max {
                        bail!("modèle changé");
                    }
                }
                Ok((x.avant, x.apres, Some(x.perte), diff, psnr))
            })
            .collect::<Vec<Result<_>>>()
    });
    let mut par_perte: BTreeMap<Option<Perte>, (usize, usize, usize, usize, f64)> = BTreeMap::new();
    let mut restent = 0;
    for (p, x) in liste.iter().zip(r) {
        match x {
            Err(e) => println!("  ! {} : {e:#}", p.file_name().unwrap().to_string_lossy()),
            Ok((avant, apres, perte, diff, psnr)) => {
                let c = par_perte.entry(perte).or_insert((0, 0, 0, 0, f64::INFINITY));
                *c = (c.0 + 1, c.1 + avant, c.2 + apres, c.3 + diff, c.4.min(psnr));
                if apres > SEUIL {
                    restent += 1;
                    println!("  reste à {} Mo : {}", apres >> 20, p.file_name().unwrap().to_string_lossy());
                }
                if psnr < 30.0 {
                    println!("  {psnr:.1} dB : {}", p.file_name().unwrap().to_string_lossy());
                }
            }
        }
    }
    println!("{} fichiers, {restent} encore au-dessus de 16 Mo", liste.len());
    for (p, (n, a, b, d, q)) in par_perte {
        println!("  {p:?} : {n} fichiers, {} Mo -> {} Mo, {d} pixels différents, pire {q:.1} dB", a >> 20, b >> 20);
    }
    Ok(())
}

/// Rien n'est écrit. Réécrire sans rien changer mesure la perte ; recolorer vérifie le résultat.
fn essai_retouche(d: &Path, pas: usize) {
    let mut liste = Vec::new();
    lister(d, 16, &mut liste);
    liste.retain(|p| p.extension().is_some_and(|e| e == "ytd"));
    let liste: Vec<_> = liste.into_iter().step_by(pas.max(1)).collect();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(12).build().unwrap();
    let r: Vec<_> = pool.install(|| {
        liste
            .par_iter()
            .map(|p| {
                let o = rsc7::lire_fichier(p)?;
                let (_, psnr) = comparer(&o, &superclothes::allegement::remplacer_image(&o, Ok)?)?;
                let c = Couleurs { teinte: 90.0, contraste: 20.0, recolorer: Some([180, 30, 40]), ..Default::default() };
                let neuf = Retouche { couleurs: c, ..Default::default() }.appliquer(Path::new(""), &o)?;
                let (mut voulu, lu) = (texture::lire_ytd(&o, usize::MAX)?.image, texture::lire_ytd(&neuf, usize::MAX)?.image);
                c.appliquer(&mut voulu);
                let (mut erreur, mut poids) = (0.0, 0.0);
                for (a, b) in voulu.rgba.chunks_exact(4).zip(lu.rgba.chunks_exact(4)) {
                    let w = a[3] as f64 / 255.0;
                    erreur += (0..3).map(|k| (a[k] as f64 - b[k] as f64).powi(2)).sum::<f64>() * w / 3.0;
                    poids += w;
                }
                Ok((psnr, 10.0 * (65025.0 * poids.max(1.0) / erreur.max(1e-9)).log10()))
            })
            .collect::<Vec<Result<(f64, f64)>>>()
    });
    let mut refus: BTreeMap<String, usize> = BTreeMap::new();
    let (mut n, mut pires) = (0, Vec::new());
    for (p, x) in liste.iter().zip(r) {
        match x {
            Err(e) => *refus.entry(format!("{e:#}")).or_default() += 1,
            Ok((a, b)) => {
                n += 1;
                pires.push((a.min(b), a, b, p.file_name().unwrap().to_string_lossy().into_owned()));
            }
        }
    }
    println!("{} fichiers, {n} retouchés, refus : {refus:?}", liste.len());
    pires.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("médiane {:.1} dB", pires.get(pires.len() / 2).map_or(0.0, |x| x.0));
    pires.iter().take(6).for_each(|(_, a, b, nom)| println!("  réécrit {a:.1} dB, recoloré {b:.1} dB : {nom}"));
}

fn rapport(d: &Path) -> Result<()> {
    let r = verification::verifier(d, &Avancement::default())?;
    println!(
        "{} ressource(s), {} vêtements, {} images, {} textures, {} fichiers, {} erreur(s), {} avertissement(s)",
        r.ressources, r.vetements, r.images, r.textures, r.fichiers, r.erreurs.len(), r.avertissements.len()
    );
    r.erreurs.iter().take(20).for_each(|x| println!("  ERREUR {x}"));
    r.avertissements.iter().take(20).for_each(|x| println!("  ! {x}"));
    if !r.erreurs.is_empty() {
        bail!("le pack contient des erreurs");
    }
    Ok(())
}

fn inventaire(d: &Path) -> Result<()> {
    let c = Catalogue::ouvrir(d)?;
    let choix = Choix::charger(d);
    for (p, pack) in c.packs.iter().enumerate() {
        println!("{} : {} autres fichiers", pack.nom, pack.autres.len());
        pack.problemes.iter().for_each(|x| println!("  ! {x}"));
        let mut n = BTreeMap::new();
        for v in c.vetements.iter().filter(|v| v.pack == p) {
            *n.entry((v.sexe, v.remplace, v.emplacement.code())).or_insert(0) += 1;
            v.problemes.iter().for_each(|x| println!("  ! {} : {x}", v.cle));
        }
        println!("  {n:?}");
    }
    let n = |d| choix.decisions.values().filter(|x| **x == d).count();
    println!("{} vêtements et images, {} gardés, {} retirés", c.vetements.len(), n(Decision::Garder), n(Decision::Retirer));
    Ok(())
}

fn planche(d: &Path, filtre: &str, sortie: &str, lacet: Option<f32>) -> Result<()> {
    const COTE: usize = 240;
    const COLONNES: usize = 8;
    let c = Catalogue::ouvrir(d)?;
    let liste: Vec<_> = c.vetements.iter().filter(|v| !v.est_image() && v.cle.contains(filtre)).collect();
    let pas = liste.len().div_ceil(40).max(1);
    let liste: Vec<_> = liste.into_iter().step_by(pas).collect();
    let vue = Vue { lacet: lacet.unwrap_or(Vue::default().lacet), ..Default::default() };
    let images: Vec<_> = liste
        .par_iter()
        .map(|v| {
            let m = modele::ouvrir_ydd(v.modele().ok_or_else(|| anyhow!("sans modèle"))?, 512)?;
            let t = v.textures.first().map(|t| texture::ouvrir_ytd(&t.chemin, 512)).transpose()?;
            let t = t.map(|t| Mips::new(t.image));
            let s = Scene::new(m, v.emplacement.sur_la_tete());
            let vue = cadrer(&s, vue, COTE as f32, COTE as f32);
            Ok(rendre(&s, t.as_ref(), vue, COTE, COTE, 2, [196, 194, 188]))
        })
        .collect::<Vec<Result<Vec<u8>>>>();
    let lignes = images.len().div_ceil(COLONNES).max(1);
    let mut p = image::RgbaImage::new((COTE * COLONNES) as u32, (COTE * lignes) as u32);
    for (i, (v, r)) in liste.iter().zip(images).enumerate() {
        match r {
            Ok(r) => {
                let im = image::RgbaImage::from_raw(COTE as u32, COTE as u32, r).unwrap();
                image::imageops::replace(&mut p, &im, (i % COLONNES * COTE) as i64, (i / COLONNES * COTE) as i64);
            }
            Err(e) => println!("{} : {e:#}", v.cle),
        }
    }
    p.save(sortie)?;
    println!("{} vignettes", liste.len());
    Ok(())
}

fn formats(d: &Path) {
    let mut liste = Vec::new();
    lister(d, 16, &mut liste);
    let r: Vec<(String, String)> = liste
        .par_iter()
        .filter_map(|p| {
            let nom = p.file_name()?.to_string_lossy().into_owned();
            let ext = p.extension()?.to_string_lossy().into_owned();
            let court = nom.rsplit('^').next()?.rsplit_once('.')?.0.to_string();
            let verdict = match ext.as_str() {
                "ydd" => modele::ouvrir_ydd(p, 64).map(|m| {
                    let t = m.triangles();
                    format!(
                        "ok empreinte={} incluse={} lourd={}",
                        m.empreintes == [rsc7::joaat(&court)],
                        m.maillages.iter().any(|x| x.texture_incluse.is_some()),
                        if t > 100_000 { ">100k" } else if t > 30_000 { ">30k" } else { "non" }
                    )
                }),
                "ytd" => texture::ouvrir_ytd(p, 64).map(|t| {
                    format!("ok {} nom_identique={}", t.format, t.nom.eq_ignore_ascii_case(&court))
                }),
                "ymt" => {
                    let o = std::fs::read(p).ok()?;
                    if o.starts_with(b"RBF0") {
                        rbf::lire(&o).map(|n| {
                            for e in n.enfants() {
                                println!("{nom} {} {} {:?}", e.nom(), e.enfants().len(), e.enfants().first());
                            }
                            format!("ok rbf identique={}", rbf::ecrire(&n) == o)
                        })
                    } else {
                        ymt::Variations::ouvrir(p).map(|v| {
                            let w = rsc7::Ressource::lire(&v.ecrire()).and_then(|r| ymt::Variations::lire(&r));
                            let c: Vec<_> = v.composants.iter().map(|c| c.as_ref().map_or(0, |c| c.len())).collect();
                            let ac: Vec<_> = v.accessoires.iter().map(|a| (a.0, a.1.len())).collect();
                            let mut masques = BTreeMap::new();
                            for d in v.composants.iter().flatten().flatten() {
                                *masques.entry((d.masque, d.alternatives, d.tissu, d.textures.first().map(|t| t.0), d.infos.len())).or_insert(0) += 1;
                            }
                            println!("{nom} {:?} {c:?} {ac:?} {:?}\n    {masques:?}", v.drapeaux, v.remarques);
                            format!("ok aller-retour={}", w.is_ok_and(|w| w == v))
                        })
                    }
                }
                _ => return None,
            };
            Some((ext, verdict.unwrap_or_else(|e| format!("ERREUR {e:#} : {nom}"))))
        })
        .collect();
    let mut comptes = BTreeMap::new();
    for x in r {
        *comptes.entry(x).or_insert(0) += 1;
    }
    for ((e, v), n) in comptes {
        println!("{n:6} {e} {v}");
    }
}
