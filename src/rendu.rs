//! Rendu 3D logiciel, commun aux vignettes et à la grande vue.

use crate::modele::Modele;
use crate::texture::Image;
use rayon::prelude::*;

/// Texture et ses réductions successives, pour éviter le scintillement de loin.
pub struct Mips(Vec<Image>);

impl Mips {
    pub fn new(image: Image) -> Self {
        let mut n = vec![image];
        while let Some(d) = n.last().filter(|d| d.largeur > 1 || d.hauteur > 1) {
            let (l, h) = ((d.largeur / 2).max(1), (d.hauteur / 2).max(1));
            let mut rgba = Vec::with_capacity(l * h * 4);
            for y in 0..h {
                for x in 0..l {
                    let (x0, y0) = (x * 2, y * 2);
                    let (x1, y1) = ((x0 + 1).min(d.largeur - 1), (y0 + 1).min(d.hauteur - 1));
                    for c in 0..4 {
                        let s: u32 = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                            .iter()
                            .map(|(x, y)| d.rgba[(y * d.largeur + x) * 4 + c] as u32)
                            .sum();
                        rgba.push((s / 4) as u8);
                    }
                }
            }
            n.push(Image { largeur: l, hauteur: h, rgba });
        }
        Self(n)
    }

    pub fn base(&self) -> &Image {
        &self.0[0]
    }

    fn lire(&self, niveau: usize, u: f32, v: f32) -> [f32; 4] {
        let i = &self.0[niveau.min(self.0.len() - 1)];
        let (l, h) = (i.largeur as i32, i.hauteur as i32);
        let (x, y) = ((u - u.floor()) * l as f32 - 0.5, (v - v.floor()) * h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let px = |x: i32, y: i32| {
            let k = ((y.rem_euclid(h) * l + x.rem_euclid(l)) * 4) as usize;
            &i.rgba[k..k + 4]
        };
        let (x0, y0) = (x0 as i32, y0 as i32);
        let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
        std::array::from_fn(|k| {
            let haut = a[k] as f32 * (1.0 - fx) + b[k] as f32 * fx;
            let bas = c[k] as f32 * (1.0 - fx) + d[k] as f32 * fx;
            haut * (1.0 - fy) + bas * fy
        })
    }
}

/// Modèle prêt à afficher : ses textures incluses sont déjà réduites.
pub struct Scene {
    pub modele: Modele,
    incluses: Vec<Mips>,
}

impl Scene {
    /// `tete` : accessoire accroché à l'os de la tête, dont l'axe vertical est X.
    pub fn new(mut modele: Modele, tete: bool) -> Self {
        if tete {
            let redresser = |v: &mut [f32; 3]| *v = [v[2], -v[1], v[0]];
            for m in &mut modele.maillages {
                m.positions.iter_mut().chain(&mut m.normales).for_each(redresser);
            }
            let (min, max) = (modele.min, modele.max);
            modele.min = [min[2], -max[1], min[0]];
            modele.max = [max[2], -min[1], max[0]];
        }
        let triangles = modele.maillages.iter().flat_map(|m| {
            m.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|i| m.positions[t[i] as usize]))
        });
        if let Some((min, max)) = bornes(triangles) {
            (modele.min, modele.max) = (min, max);
        }
        let utiles: Vec<_> = modele.maillages.iter().filter_map(|m| m.texture_incluse).collect();
        let incluses = std::mem::take(&mut modele.textures)
            .into_iter()
            .enumerate()
            .map(|(i, (_, image))| Mips::new(if utiles.contains(&i) { image } else { gris() }))
            .collect();
        Self { modele, incluses }
    }
}

/// Étendue du modèle, axe par axe. Quelques fichiers ont un triangle perdu loin du
/// vêtement : il est écarté du cadrage quand il l'agrandirait nettement à lui seul.
fn bornes<const N: usize>(triangles: impl Iterator<Item = [[f32; N]; 3]>) -> Option<([f32; N], [f32; N])> {
    let triangles: Vec<_> = triangles
        .filter(|t| t.iter().flatten().all(|c| c.is_finite()))
        .map(|t| {
            let [u, v] = [1, 2].map(|k| std::array::from_fn::<f32, N, _>(|i| t[k][i] - t[0][i]));
            let point = |a: &[f32; N], b: &[f32; N]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
            (t, (point(&u, &u) * point(&v, &v) - point(&u, &v).powi(2)).max(0.0).sqrt())
        })
        .collect();
    if triangles.is_empty() {
        return None;
    }
    let seuil = triangles.iter().map(|t| t.1 as f64).sum::<f64>() * 0.0005;
    let bord = |axe: usize, signe: f32| {
        let mut v: Vec<(f32, f32)> = triangles
            .iter()
            .map(|(t, aire)| (t.iter().map(|p| p[axe] * signe).fold(f32::MAX, f32::min), *aire))
            .collect();
        v.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut cumul = 0.0;
        let utile = v.iter().find(|x| {
            cumul += x.1 as f64;
            cumul > seuil
        });
        (v[0].0 * signe, utile.unwrap_or(&v[0]).0 * signe)
    };
    let axes: [[f32; 2]; N] = std::array::from_fn(|i| {
        let ((min, min_utile), (max, max_utile)) = (bord(i, 1.0), bord(i, -1.0));
        if max_utile > min_utile && max - min > 1.3 * (max_utile - min_utile) {
            [min_utile, max_utile]
        } else {
            [min, max]
        }
    });
    Some((axes.map(|a| a[0]), axes.map(|a| a[1])))
}

fn gris() -> Image {
    Image { largeur: 1, hauteur: 1, rgba: vec![170, 170, 170, 255] }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Vue {
    pub lacet: f32,
    pub tangage: f32,
    pub zoom: f32,
    /// Décalage en fraction de la hauteur de l'image.
    pub decalage: [f32; 2],
}

impl Default for Vue {
    fn default() -> Self {
        Self { lacet: std::f32::consts::PI - 0.4, tangage: 0.12, zoom: 1.0, decalage: [0.0; 2] }
    }
}

#[derive(Clone, Copy)]
struct Sommet {
    x: f32,
    y: f32,
    w: f32,
    u: f32,
    v: f32,
    lumiere: f32,
}

struct Triangle<'a> {
    s: [Sommet; 3],
    y_min: f32,
    y_max: f32,
    niveau: usize,
    texture: &'a Mips,
    transparent: bool,
}

/// Image RGB (4 octets par pixel, opaque) de `largeur` x `hauteur`.
/// `finesse` vaut 2 pour un rendu lissé, 1 pour un rendu rapide.
pub fn rendre(
    scene: &Scene,
    texture: Option<&Mips>,
    vue: Vue,
    largeur: usize,
    hauteur: usize,
    finesse: usize,
    fond: [u8; 3],
) -> Vec<u8> {
    let (l, h) = (largeur * finesse, hauteur * finesse);
    let defaut = Mips::new(gris());
    let triangles = projeter(scene, texture.unwrap_or(&defaut), vue, l as f32, h as f32);

    let mut couleur = vec![[fond[0] as f32, fond[1] as f32, fond[2] as f32]; l * h];
    let mut profondeur = vec![0f32; l * h];
    let bande = h.div_ceil((h / 48).clamp(1, 32));
    couleur
        .par_chunks_mut(l * bande)
        .zip(profondeur.par_chunks_mut(l * bande))
        .enumerate()
        .for_each(|(i, (c, p))| {
            let (haut, bas) = ((i * bande) as f32, (i * bande + c.len() / l) as f32);
            for passe in [false, true] {
                for t in &triangles {
                    if t.y_max >= haut && t.y_min <= bas && (!passe || t.transparent) {
                        remplir(t, c, p, l, i * bande, passe);
                    }
                }
            }
        });

    let mut sortie = vec![255u8; largeur * hauteur * 4];
    sortie.par_chunks_mut(largeur * 4).enumerate().for_each(|(y, ligne)| {
        for (x, px) in ligne.chunks_exact_mut(4).enumerate() {
            for (k, v) in px[..3].iter_mut().enumerate() {
                let mut s = 0.0;
                for j in 0..finesse {
                    for i in 0..finesse {
                        s += couleur[(y * finesse + j) * l + x * finesse + i][k];
                    }
                }
                *v = (s / (finesse * finesse) as f32 + 0.5) as u8;
            }
        }
    });
    sortie
}

/// Couleur de la texture sous un point de la vue, sans l'éclairage.
pub fn couleur_sous(scene: Option<&Scene>, texture: &Mips, vue: Vue, [l, h]: [usize; 2], point: [f32; 2]) -> Option<[u8; 3]> {
    let [x, y] = point;
    let (l, h) = (l as f32, h as f32);
    let lu = match scene {
        None => {
            let (tl, th) = (texture.base().largeur as f32, texture.base().hauteur as f32);
            let e = (l / tl).min(h / th) * vue.zoom;
            let u = (x - l / 2.0 - vue.decalage[0] * h) / (tl * e) + 0.5;
            let v = (y - h / 2.0 - vue.decalage[1] * h) / (th * e) + 0.5;
            ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then(|| texture.lire(0, u, v))
        }
        Some(s) => {
            let mut devant: Option<(f32, [f32; 4], bool)> = None;
            for t in projeter(s, texture, vue, l, h) {
                let [a, b, c] = t.s;
                let inverse = 1.0 / ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y));
                let kb = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) * inverse;
                let kc = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) * inverse;
                let ka = 1.0 - kb - kc;
                if ka < 0.0 || kb < 0.0 || kc < 0.0 {
                    continue;
                }
                let w = a.w * ka + b.w * kb + c.w * kc;
                if devant.is_some_and(|d| d.0 >= w) {
                    continue;
                }
                let px = t.texture.lire(0, (a.u * ka + b.u * kb + c.u * kc) / w, (a.v * ka + b.v * kb + c.v * kc) / w);
                if !t.transparent || px[3] >= 128.0 {
                    devant = Some((w, px, std::ptr::eq(t.texture, texture)));
                }
            }
            // Une partie du modèle peut porter sa propre image, que l'on ne modifie pas.
            devant.filter(|d| d.2).map(|d| d.1)
        }
    };
    lu.filter(|p| p[3] > 0.0).map(|p| [p[0] as u8, p[1] as u8, p[2] as u8])
}

/// Teint sur lequel les tatouages et maquillages sont posés.
const PEAU: [f32; 3] = [214.0, 172.0, 143.0];

/// Image seule, vue à plat sur une couleur de peau. Seuls le zoom et le décalage comptent ;
/// à zoom 1, l'image tient entière.
pub fn rendre_a_plat(texture: &Mips, vue: Vue, largeur: usize, hauteur: usize, fond: [u8; 3]) -> Vec<u8> {
    let (tl, th) = (texture.base().largeur as f32, texture.base().hauteur as f32);
    let (l, h) = (largeur as f32, hauteur as f32);
    let echelle = (l / tl).min(h / th) * vue.zoom;
    let coin = [l / 2.0 + vue.decalage[0] * h - tl * echelle / 2.0, h / 2.0 + vue.decalage[1] * h - th * echelle / 2.0];
    let niveau = (-echelle.log2()).round().max(0.0) as usize;
    let mut sortie = vec![255u8; largeur * hauteur * 4];
    sortie.par_chunks_mut(largeur * 4).enumerate().for_each(|(y, ligne)| {
        let v = (y as f32 + 0.5 - coin[1]) / (th * echelle);
        for (x, px) in ligne.chunks_exact_mut(4).enumerate() {
            let u = (x as f32 + 0.5 - coin[0]) / (tl * echelle);
            px[..3].copy_from_slice(&fond);
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let t = texture.lire(niveau, u, v);
                let o = t[3] / 255.0;
                for k in 0..3 {
                    px[k] = (PEAU[k] * (1.0 - o) + t[k] * o + 0.5) as u8;
                }
            }
        }
    });
    sortie
}

/// Zoom et décalage pour que le modèle occupe bien l'image, à l'orientation de `vue`.
pub fn cadrer(scene: &Scene, vue: Vue, largeur: f32, hauteur: f32) -> Vue {
    let neutre = Vue { zoom: 1.0, decalage: [0.0; 2], ..vue };
    let vide = Mips::new(gris());
    let triangles = projeter(scene, &vide, neutre, largeur, hauteur);
    let Some((min, max)) = bornes(triangles.iter().map(|t| t.s.map(|s| [s.x, s.y]))) else { return neutre };
    if min[0] >= max[0] || min[1] >= max[1] {
        return neutre;
    }
    let zoom = (0.86 * (largeur / (max[0] - min[0])).min(hauteur / (max[1] - min[1]))).clamp(0.2, 8.0);
    let centre = [(min[0] + max[0] - largeur) / 2.0, (min[1] + max[1] - hauteur) / 2.0];
    Vue { zoom, decalage: centre.map(|c| -c * zoom / hauteur), ..vue }
}

fn projeter<'a>(scene: &'a Scene, texture: &'a Mips, vue: Vue, l: f32, h: f32) -> Vec<Triangle<'a>> {
    let m = &scene.modele;
    let centre: [f32; 3] = std::array::from_fn(|i| (m.min[i] + m.max[i]) / 2.0);
    let rayon = (0..3).map(|i| (m.max[i] - m.min[i]).powi(2)).sum::<f32>().sqrt().max(1e-4) / 2.0;
    let (sl, cl) = vue.lacet.sin_cos();
    let (st, ct) = vue.tangage.sin_cos();
    // Repère caméra : x à droite, y vers le haut, z vers l'observateur.
    let tourner = |p: [f32; 3]| {
        let (x, y) = (p[0] * cl - p[1] * sl, p[0] * sl + p[1] * cl);
        [-x, p[2] * ct - y * st, y * ct + p[2] * st]
    };
    let distance = rayon * 4.5;
    let focale = l.min(h) * 2.15 * vue.zoom;
    let eclairer = |n: [f32; 3], transparent: bool| {
        let norme = n.iter().map(|c| c * c).sum::<f32>().sqrt();
        if norme < 1e-5 {
            return 0.9;
        }
        let mut n = tourner(n).map(|c| c / norme);
        let envers = n[2] < 0.0;
        if envers {
            n = n.map(|c| -c);
        }
        // Lumière principale en haut à gauche, appoint à droite.
        let clef = (n[0] * -0.45 + n[1] * 0.55 + n[2] * 0.70).max(0.0);
        let appoint = (n[0] * 0.80 + n[1] * 0.10 + n[2] * 0.59).max(0.0);
        (0.42 + 0.55 * clef + 0.18 * appoint) * if envers && !transparent { 0.75 } else { 1.0 }
    };

    let mut sortie = Vec::with_capacity(m.triangles());
    for g in &m.maillages {
        let tex = g.texture_incluse.and_then(|i| scene.incluses.get(i)).unwrap_or(texture);
        let texels = (tex.base().largeur * tex.base().hauteur) as f32;
        let sommets: Vec<Sommet> = g
            .positions
            .iter()
            .zip(&g.normales)
            .zip(&g.uv)
            .map(|((p, n), uv)| {
                let q = tourner(std::array::from_fn(|i| p[i] - centre[i]));
                let w = 1.0 / (distance - q[2]).max(rayon * 0.2);
                Sommet {
                    x: l / 2.0 + q[0] * w * focale + vue.decalage[0] * h,
                    y: h / 2.0 - q[1] * w * focale + vue.decalage[1] * h,
                    w,
                    u: uv[0] * w,
                    v: uv[1] * w,
                    lumiere: eclairer(*n, g.transparent),
                }
            })
            .collect();
        for t in g.indices.chunks_exact(3) {
            let s = [sommets[t[0] as usize], sommets[t[1] as usize], sommets[t[2] as usize]];
            let aire = (s[1].x - s[0].x) * (s[2].y - s[0].y) - (s[2].x - s[0].x) * (s[1].y - s[0].y);
            if aire.abs() < 1e-6 || !aire.is_finite() {
                continue;
            }
            let uv = [0, 1, 2].map(|i| g.uv[t[i] as usize]);
            let aire_uv = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]);
            let rapport = aire_uv.abs() * texels / aire.abs();
            let (mut y_min, mut y_max) = (f32::MAX, f32::MIN);
            for p in &s {
                y_min = y_min.min(p.y);
                y_max = y_max.max(p.y);
            }
            sortie.push(Triangle {
                s,
                y_min,
                y_max,
                niveau: if rapport > 1.0 { (rapport.log2() * 0.5).round() as usize } else { 0 },
                texture: tex,
                transparent: g.transparent,
            });
        }
    }
    sortie
}

fn remplir(t: &Triangle, couleur: &mut [[f32; 3]], profondeur: &mut [f32], l: usize, y0: usize, fondu: bool) {
    let [a, b, c] = t.s;
    let lignes = couleur.len() / l;
    let x_min = a.x.min(b.x).min(c.x).max(0.0) as usize;
    let x_max = (a.x.max(b.x).max(c.x).ceil().max(0.0) as usize).min(l);
    let haut = (t.y_min.max(y0 as f32) as usize).max(y0);
    let bas = (t.y_max.ceil().max(0.0) as usize).min(y0 + lignes);
    let inverse = 1.0 / ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y));
    for y in haut..bas {
        let py = y as f32 + 0.5;
        let ligne = (y - y0) * l;
        for x in x_min..x_max {
            let px = x as f32 + 0.5;
            let kb = ((px - a.x) * (c.y - a.y) - (c.x - a.x) * (py - a.y)) * inverse;
            let kc = ((b.x - a.x) * (py - a.y) - (px - a.x) * (b.y - a.y)) * inverse;
            let ka = 1.0 - kb - kc;
            if ka < 0.0 || kb < 0.0 || kc < 0.0 {
                continue;
            }
            let w = a.w * ka + b.w * kb + c.w * kc;
            let i = ligne + x;
            if w <= profondeur[i] {
                continue;
            }
            let (u, v) = ((a.u * ka + b.u * kb + c.u * kc) / w, (a.v * ka + b.v * kb + c.v * kc) / w);
            let tx = t.texture.lire(t.niveau, u, v);
            let lumiere = a.lumiere * ka + b.lumiere * kb + c.lumiere * kc;
            let teinte = [0, 1, 2].map(|k| (tx[k] * lumiere).min(255.0));
            if !t.transparent || (!fondu && tx[3] >= 128.0) {
                couleur[i] = teinte;
                profondeur[i] = w;
            } else if fondu && (10.0..128.0).contains(&tx[3]) {
                let o = tx[3] / 255.0;
                couleur[i] = std::array::from_fn(|k| couleur[i][k] * (1.0 - o) + teinte[k] * o);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::Maillage;

    #[test]
    fn une_image_se_pose_sur_la_peau() {
        // Moitié gauche noire, moitié droite transparente.
        let rgba = (0..64 * 64).flat_map(|i| [0, 0, 0, if i % 64 < 32 { 255 } else { 0 }]).collect();
        let m = Mips::new(Image { largeur: 64, hauteur: 64, rgba });
        let i = rendre_a_plat(&m, Vue::default(), 100, 50, [1, 2, 3]);
        let px = |x: usize| &i[(25 * 100 + x) * 4..][..3];
        assert_eq!((px(5), px(35), px(65)), (&[1, 2, 3][..], &[0, 0, 0][..], &[214, 172, 143][..]));
    }

    #[test]
    fn un_carre_se_dessine() {
        let m = Maillage {
            positions: vec![[-1., 0., -1.], [1., 0., -1.], [1., 0., 1.], [-1., 0., 1.]],
            normales: vec![[0., 1., 0.]; 4],
            uv: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        let s = Scene::new(Modele {
            maillages: vec![m],
            textures: vec![],
            empreintes: vec![],
            min: [-1., 0., -1.],
            max: [1., 0., 1.],
        }, false);
        let i = rendre(&s, None, Vue::default(), 64, 64, 1, [0, 0, 0]);
        let rouge = Mips::new(Image { largeur: 1, hauteur: 1, rgba: vec![200, 10, 20, 255] });
        assert_eq!(couleur_sous(Some(&s), &rouge, Vue::default(), [64, 64], [32.0, 32.0]), Some([200, 10, 20]));
        assert_eq!(couleur_sous(Some(&s), &rouge, Vue::default(), [64, 64], [0.0, 0.0]), None);
        assert!(i[(32 * 64 + 32) * 4] > 60, "le centre est couvert");
        assert_eq!(&i[..3], &[0, 0, 0], "le coin reste vide");
    }
}
