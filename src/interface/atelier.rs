//! Travail en arrière-plan : vignettes et grande vue.

use crate::allegement::{alleger, peser, Niveau, Perte, Poids};
use crate::catalogue::{Catalogue, Vetement};
use crate::modele::{lire_ydd, ouvrir_ydd};
use crate::rendu::{cadrer, rendre, rendre_a_plat, couleur_sous, Mips, Scene, Vue};
use crate::rsc7::lire_fichier;
use crate::retouche::{Entree, Retouches};
use crate::texture::{lire_ytd, ouvrir_ytd, Image};
use anyhow::{anyhow, Result};
use eframe::egui::{ColorImage, Context};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, RwLock};

/// Lues par les fils de travail, modifiées par l'interface.
pub type Partage = Arc<RwLock<Retouches>>;

/// (vêtement, rang de la texture, variantes comprises)
pub type Cle = (usize, usize);

/// Couleur derrière le vêtement ; elle fait partie de l'image et change avec le thème.
pub type Fond = [u8; 3];

pub const COTE_VIGNETTE: usize = 192;

/// Un fichier piégé ne doit pas faire tomber le logiciel : une panique devient une erreur.
fn protege<T>(f: impl FnOnce() -> Result<T>) -> Result<T, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r.map_err(|e| format!("{e:#}")),
        Err(_) => Err("fichier abîmé".into()),
    }
}

/// `None` pour un tatouage ou un maquillage, qui se regarde à plat.
fn charger(v: &Vetement, cote: usize) -> Result<Option<Scene>> {
    if v.est_image() {
        return Ok(None);
    }
    let m = ouvrir_ydd(v.modele().ok_or_else(|| anyhow!("modèle 3D absent"))?, cote)?;
    Ok(Some(Scene::new(m, v.emplacement.sur_la_tete())))
}

fn cadrage(s: Option<&Scene>, l: usize, h: usize) -> Vue {
    s.map_or(Vue::default(), |s| cadrer(s, Vue::default(), l as f32, h as f32))
}

fn peindre(s: Option<&Scene>, t: Option<&Mips>, vue: Vue, [l, h]: [usize; 2], finesse: usize, fond: Fond) -> Result<Vec<u8>> {
    match (s, t) {
        (Some(s), t) => Ok(rendre(s, t, vue, l, h, finesse, fond)),
        (None, Some(t)) => Ok(rendre_a_plat(t, vue, l, h, fond)),
        (None, None) => Err(anyhow!("image absente")),
    }
}

fn charger_texture(v: &Vetement, e: Option<&Entree>, dossier: &Path, cote: usize) -> Result<Option<Mips>> {
    let Some(e) = e else { return Ok(None) };
    let mut i = ouvrir_ytd(&v.textures[e.base].chemin, cote)?.image;
    if let Some(r) = &e.retouche {
        i = r.depart(dossier, i)?;
        r.couleurs.appliquer(&mut i);
    }
    Ok(Some(Mips::new(i)))
}

fn cote_a_cote(gauche: &[u8], droite: &[u8], largeur: usize) -> Vec<u8> {
    let lignes = gauche.chunks_exact(largeur * 4).zip(droite.chunks_exact(largeur * 4));
    lignes.flat_map(|(a, b)| a.iter().chain(b)).copied().collect()
}

/// Pour chaque vêtement, la mémoire de son fichier le plus lourd.
pub fn peser_tout(c: Arc<Catalogue>, ctx: &Context) -> Receiver<Vec<Poids>> {
    let (envoi, recu) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let poids = |v: &Vetement| {
            let chemins = v.modeles.iter().map(|m| &m.1).chain(v.textures.iter().map(|t| &t.chemin));
            chemins.filter_map(|p| peser(p)).fold(Poids::default(), |a, b| Poids {
                textures: a.textures.max(b.textures),
                modele: a.modele.max(b.modele),
            })
        };
        // Surtout de l'attente du disque : peu de fils suffisent.
        let Ok(fils) = rayon::ThreadPoolBuilder::new().num_threads(6).build() else { return };
        let _ = envoi.send(fils.install(|| c.vetements.par_iter().map(poids).collect()));
        ctx.request_repaint();
    });
    recu
}

/// Un fichier avant et après : mémoire graphique, et ce que l'image a subi.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gain {
    pub avant: usize,
    pub apres: usize,
    pub perte: Option<Perte>,
}

/// Les deux versions d'un fichier, prêtes à afficher. `apres` est absent si rien ne change.
struct Deux<T> {
    avant: T,
    apres: Option<T>,
    gain: Gain,
}

fn deux<T>(chemin: &std::path::Path, n: Niveau, lire: impl Fn(&[u8]) -> Result<T>) -> Result<Deux<T>> {
    let octets = lire_fichier(chemin)?;
    let avant = lire(&octets)?;
    // Un fichier que l'allègement refuse serait exporté tel quel.
    Ok(match alleger(&octets, n).unwrap_or(None) {
        Some(x) => Deux {
            avant,
            apres: Some(lire(&x.octets)?),
            gain: Gain { avant: x.avant, apres: x.apres, perte: Some(x.perte) },
        },
        None => {
            let m = peser(chemin).unwrap_or_default().textures;
            Deux { avant, apres: None, gain: Gain { avant: m, apres: m, perte: None } }
        }
    })
}

type File = Arc<(Mutex<Vec<(Cle, Fond)>>, Condvar)>;

/// Vignette faite, avec la version de la retouche qu'elle montre.
pub type Faite = (Cle, Fond, u64, Result<ColorImage, String>);

pub struct Vignettes {
    file: File,
    recu: Receiver<Faite>,
}

impl Vignettes {
    pub fn new(c: Arc<Catalogue>, retouches: Partage, ctx: &Context) -> Self {
        let file: File = Default::default();
        let (envoi, recu) = channel();
        // La moitié des cœurs : le serveur de développement tourne souvent sur la même machine.
        let nb = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 12);
        for _ in 0..nb {
            let (file, c, envoi, ctx) = (Arc::downgrade(&file), c.clone(), envoi.clone(), ctx.clone());
            let retouches = retouches.clone();
            std::thread::spawn(move || loop {
                // Une référence faible : les fils s'arrêtent quand le catalogue est fermé.
                let Some(f) = file.upgrade() else { return };
                let demande = {
                    let garde = f.0.lock().unwrap();
                    let (mut garde, _) =
                        f.1.wait_timeout_while(garde, std::time::Duration::from_millis(400), |l| l.is_empty()).unwrap();
                    garde.pop()
                };
                drop(f);
                let Some((cle, fond)) = demande else { continue };
                let v = &c.vetements[cle.0];
                let (entree, dossier) = {
                    let r = retouches.read().unwrap();
                    (r.liste(v).into_iter().nth(cle.1), r.dossier.clone())
                };
                let version = entree.as_ref().and_then(|e| e.retouche.as_ref()).map_or(0, |r| r.version);
                let image = protege(|| {
                    let s = charger(v, 256)?;
                    let t = charger_texture(v, entree.as_ref(), &dossier, 256)?;
                    let n = COTE_VIGNETTE;
                    let px = peindre(s.as_ref(), t.as_ref(), cadrage(s.as_ref(), n, n), [n, n], 2, fond)?;
                    Ok(ColorImage::from_rgba_unmultiplied([n, n], &px))
                });
                if envoi.send((cle, fond, version, image)).is_err() {
                    return;
                }
                ctx.request_repaint();
            });
        }
        Self { file, recu }
    }

    /// Remplace la liste d'attente : seules les vignettes à l'écran comptent, la première d'abord.
    pub fn demander(&self, cles: Vec<Cle>, fond: Fond) {
        let vide = cles.is_empty();
        *self.file.0.lock().unwrap() = cles.into_iter().rev().map(|c| (c, fond)).collect();
        if !vide {
            self.file.1.notify_all();
        }
    }

    pub fn recevoir(&self) -> impl Iterator<Item = Faite> + '_ {
        self.recu.try_iter()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Demande {
    pub cle: Cle,
    /// `None` : cadrage automatique.
    pub vue: Option<Vue>,
    pub taille: [usize; 2],
    pub finesse: usize,
    pub fond: Fond,
    /// Vue coupée en deux : avant à gauche, après à droite.
    pub comparer: Option<Niveau>,
    /// Version de la retouche affichée.
    pub version: u64,
    /// Point dont on veut la couleur d'origine.
    pub pointe: Option<[usize; 2]>,
}

pub struct Apercu {
    pub demande: Demande,
    pub vue: Vue,
    pub image: Result<ColorImage, String>,
    pub triangles: usize,
    pub texture: String,
    /// Gains sur la texture affichée et sur le modèle, en mode comparaison.
    pub gains: Option<[Gain; 2]>,
    pub pointee: Option<[u8; 3]>,
}

impl Apercu {
    fn vide(d: Demande) -> Self {
        Self {
            demande: d,
            vue: d.vue.unwrap_or_default(),
            image: Err(String::new()),
            triangles: 0,
            texture: String::new(),
            gains: None,
            pointee: None,
        }
    }
}

struct Comparaison {
    scene: Option<Deux<Scene>>,
    texture: Option<Deux<(Mips, String)>>,
}

impl Comparaison {
    fn new(v: &Vetement, rang: usize, n: Niveau) -> Result<Self> {
        // Taille réelle : en dessous, une image réduite paraîtrait identique.
        const COTE: usize = 4096;
        let tete = v.emplacement.sur_la_tete();
        let scene = match v.est_image() {
            true => None,
            false => {
                let chemin = v.modele().ok_or_else(|| anyhow!("modèle 3D absent"))?;
                Some(deux(chemin, n, |o| Ok(Scene::new(lire_ydd(o, COTE)?, tete)))?)
            }
        };
        let lire = |o: &[u8]| {
            let t = lire_ytd(o, COTE)?;
            let infos = format!("{} x {}, {}", t.largeur, t.hauteur, t.format);
            Ok((Mips::new(t.image), infos))
        };
        let texture = v.textures.get(rang).map(|t| deux(&t.chemin, n, lire)).transpose()?;
        Ok(Self { scene, texture })
    }

    fn apercu(&self, d: Demande) -> Apercu {
        let [l, h] = d.taille;
        let demi = l / 2;
        let s = self.scene.as_ref();
        let (s_avant, s_apres) = (s.map(|s| &s.avant), s.map(|s| s.apres.as_ref().unwrap_or(&s.avant)));
        let vue = d.vue.unwrap_or_else(|| cadrage(s_avant, demi, h));
        let t = self.texture.as_ref();
        let avant = t.map(|t| &t.avant);
        let apres = t.map(|t| t.apres.as_ref().unwrap_or(&t.avant));
        let image = protege(|| {
            let moitie = |s: Option<&Scene>, t: Option<&(Mips, String)>| {
                peindre(s, t.map(|t| &t.0), vue, [demi, h], d.finesse, d.fond)
            };
            let gauche = moitie(s_avant, avant)?;
            let droite = moitie(s_apres, apres)?;
            Ok(ColorImage::from_rgba_unmultiplied([demi * 2, h], &cote_a_cote(&gauche, &droite, demi)))
        });
        let texture = match (avant, apres) {
            (Some(a), Some(b)) if a.1 != b.1 => format!("{}, puis {}", a.1, b.1),
            (Some(a), _) => a.1.clone(),
            _ => String::new(),
        };
        let rien = Gain { avant: 0, apres: 0, perte: None };
        let gains = Some([t.map_or(rien, |t| t.gain), s.map_or(rien, |s| s.gain)]);
        Apercu { vue, image, triangles: s_avant.map_or(0, |s| s.modele.triangles()), texture, gains, pointee: None, demande: d }
    }
}

/// Grande vue : un seul fil, qui ne traite que la dernière demande.
pub struct GrandeVue {
    demande: Arc<(Mutex<Option<Demande>>, Condvar)>,
    recu: Receiver<Apercu>,
}

impl GrandeVue {
    pub fn new(c: Arc<Catalogue>, retouches: Partage, ctx: &Context) -> Self {
        let demande: Arc<(Mutex<Option<Demande>>, Condvar)> = Default::default();
        let (envoi, recu) = channel();
        let (attente, ctx) = (Arc::downgrade(&demande), ctx.clone());
        std::thread::spawn(move || boucle(attente, c, retouches, envoi, ctx));
        Self { demande, recu }
    }

    pub fn demander(&self, d: Demande) {
        *self.demande.0.lock().unwrap() = Some(d);
        self.demande.1.notify_one();
    }

    pub fn recevoir(&self) -> Option<Apercu> {
        self.recu.try_iter().last()
    }
}

type Attente = std::sync::Weak<(Mutex<Option<Demande>>, Condvar)>;

/// Textures gardées en mémoire pour le vêtement affiché.
#[derive(Default)]
struct Reserve {
    /// Rang → image du pack, et image de départ de la retouche avec sa révision.
    sources: HashMap<usize, Result<Source, String>>,
    departs: HashMap<usize, (u64, Result<Image, String>)>,
    /// (rang, retouchée) → version, texture prête.
    pretes: HashMap<(usize, bool), (u64, Result<Mips, String>)>,
}

struct Source {
    image: Image,
    infos: String,
}

impl Reserve {
    fn source(&mut self, v: &Vetement, rang: usize, e: &Entree) -> &Result<Source, String> {
        self.sources.entry(rang).or_insert_with(|| {
            protege(|| {
                let t = ouvrir_ytd(&v.textures[e.base].chemin, 2048)?;
                Ok(Source { infos: format!("{} x {}, {}", t.largeur, t.hauteur, t.format), image: t.image })
            })
        })
    }

    /// Prépare la texture, telle qu'elle est dans le pack ou retouchée.
    fn preparer(&mut self, v: &Vetement, rang: usize, e: &Entree, dossier: &Path, retouchee: bool) {
        let r = e.retouche.as_ref().filter(|_| retouchee);
        let version = r.map_or(0, |r| r.version);
        if self.pretes.get(&(rang, retouchee)).is_some_and(|p| p.0 == version) {
            return;
        }
        let image = match (self.source(v, rang, e), r) {
            (Err(e), _) => Err(e.clone()),
            (Ok(s), None) => Ok(s.image.clone()),
            (Ok(s), Some(r)) => {
                let s = s.image.clone();
                let d = self.departs.entry(rang).or_insert_with(|| (0, Err(String::new())));
                if d.0 != r.revision {
                    *d = (r.revision, protege(|| r.depart(dossier, s)));
                }
                d.1.clone().map(|mut i| {
                    r.couleurs.appliquer(&mut i);
                    i
                })
            }
        };
        self.pretes.insert((rang, retouchee), (version, image.map(Mips::new)));
    }
}

fn boucle(attente: Attente, c: Arc<Catalogue>, retouches: Partage, envoi: Sender<Apercu>, ctx: Context) {
    let mut scene: Option<(usize, Result<Option<Scene>, String>)> = None;
    let mut reserve = Reserve::default();
    let mut comparaison: Option<(Cle, Niveau, Result<Comparaison, String>)> = None;
    while let Some(a) = attente.upgrade() {
        let d = {
            let garde = a.0.lock().unwrap();
            let (mut garde, _) =
                a.1.wait_timeout_while(garde, std::time::Duration::from_millis(400), |d| d.is_none()).unwrap();
            garde.take()
        };
        drop(a);
        let Some(d) = d else { continue };
        let v = &c.vetements[d.cle.0];
        let (entree, dossier) = {
            let r = retouches.read().unwrap();
            (r.liste(v).into_iter().nth(d.cle.1), r.dossier.clone())
        };
        let retouchee = entree.as_ref().is_some_and(|e| e.retouche.is_some());
        // `Aucun` compare la retouche au pack ; les autres niveaux, l'allègement du fichier du pack.
        if let Some(n) = d.comparer.filter(|n| *n != Niveau::Aucun) {
            if comparaison.as_ref().is_none_or(|x| (x.0, x.1) != (d.cle, n)) {
                comparaison = Some((d.cle, n, protege(|| Comparaison::new(v, entree.as_ref().map_or(0, |e| e.base), n))));
            }
            let apercu = match &comparaison.as_ref().unwrap().2 {
                Ok(x) => x.apercu(d),
                Err(e) => Apercu { image: Err(e.clone()), ..Apercu::vide(d) },
            };
            if envoi.send(apercu).is_err() {
                return;
            }
            ctx.request_repaint();
            continue;
        }
        comparaison = None;
        if scene.as_ref().is_none_or(|s| s.0 != d.cle.0) {
            scene = Some((d.cle.0, protege(|| charger(v, 2048))));
            reserve = Reserve::default();
        }
        if let Some(e) = &entree {
            reserve.preparer(v, d.cle.1, e, &dossier, retouchee);
            if d.comparer.is_some() || d.pointe.is_some() {
                reserve.preparer(v, d.cle.1, e, &dossier, false);
            }
        }
        let texture = |retouchee: bool| match reserve.pretes.get(&(d.cle.1, retouchee)) {
            Some((_, Ok(m))) => Ok(Some(m)),
            Some((_, Err(e))) => Err(e.clone()),
            None => Ok(None),
        };
        let mut apercu = Apercu::vide(d);
        if let Some(Ok(s)) = reserve.sources.get(&d.cle.1) {
            apercu.texture = s.infos.clone();
        }
        match (&scene.as_ref().unwrap().1, texture(retouchee)) {
            (Err(e), _) => apercu.image = Err(e.clone()),
            // Une retouche illisible doit se voir ; une texture de pack abîmée laisse voir le modèle.
            (Ok(s), Err(e)) if s.is_none() || retouchee => apercu.image = Err(e),
            (Ok(s), t) => {
                let [l, h] = d.taille;
                let s = s.as_ref();
                let moitie = if d.comparer.is_some() { l / 2 } else { l };
                let vue = d.vue.unwrap_or_else(|| cadrage(s, moitie, h));
                if let Err(e) = &t {
                    apercu.texture = format!("texture illisible : {e}");
                }
                let t = t.unwrap_or(None);
                apercu.vue = vue;
                apercu.triangles = s.map_or(0, |s| s.modele.triangles());
                apercu.image = protege(|| {
                    if d.comparer.is_some() {
                        let avant = peindre(s, texture(false).unwrap_or(None), vue, [moitie, h], d.finesse, d.fond)?;
                        let apres = peindre(s, t, vue, [moitie, h], d.finesse, d.fond)?;
                        return Ok(ColorImage::from_rgba_unmultiplied([moitie * 2, h], &cote_a_cote(&avant, &apres, moitie)));
                    }
                    Ok(ColorImage::from_rgba_unmultiplied([l, h], &peindre(s, t, vue, [l, h], d.finesse, d.fond)?))
                });
                if let (Some(p), Ok(Some(m))) = (d.pointe, texture(false)) {
                    apercu.pointee = couleur_sous(s, m, vue, d.taille, p.map(|x| x as f32));
                }
            }
        }
        if envoi.send(apercu).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}
