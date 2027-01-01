"""Dessine le logo SC : logo.svg, logo.png et logo.ico. Lancer depuis ce dossier."""
from PIL import Image, ImageDraw

ENCRE, PAPIER = (33, 31, 28), (250, 249, 246)
S = [(54, 23), (54, 12), (42, 0), (12, 0), (0, 12), (0, 34), (12, 46), (42, 46), (54, 58), (54, 80), (42, 92), (12, 92), (0, 80), (0, 69)]
C = [(54, 27), (54, 12), (42, 0), (12, 0), (0, 12), (0, 80), (12, 92), (42, 92), (54, 80), (54, 65)]


def contour(points, demi):
    """Transforme une ligne brisée en trait épais, aux angles vifs."""
    cotes = []
    for signe in (1, -1):
        cote = []
        for i, (x, y) in enumerate(points):
            normales = []
            for a, b in ((i - 1, i), (i, i + 1)):
                if 0 <= a and b < len(points):
                    dx, dy = points[b][0] - points[a][0], points[b][1] - points[a][1]
                    n = (dx * dx + dy * dy) ** 0.5
                    normales.append((-dy / n, dx / n))
            nx, ny = (sum(n[k] for n in normales) / len(normales) for k in (0, 1))
            f = signe * demi / (nx * nx + ny * ny)
            cote.append((x + nx * f, y + ny * f))
        cotes.append(cote)
    return cotes[0] + cotes[1][::-1]


def etiquette(marge, coupe):
    a, b = marge, 256 - marge
    return [(a + coupe, a), (b, a), (b, b), (a, b), (a, a + coupe)]


def formes(petit):
    """Polygones et couleurs, dans un carré de 256. La petite version grossit les lettres."""
    f = [(etiquette(4, 62 if not petit else 54), PAPIER), (etiquette(14 if not petit else 18, 58 if not petit else 48), ENCRE)]
    (ex, ey), demi, (x, y), ecart = ((1.16, 1.16), 14, (44, 98), 105) if not petit else ((1.28, 1.5), 16, (40, 72), 107)
    for k, lettre in enumerate((S, C)):
        points = [(x + k * ecart + px * ex, y + py * ey) for px, py in lettre]
        f.append((contour(points, demi), PAPIER))
    if not petit:
        # Couture de l'étiquette ; illisible en dessous de 48 pixels.
        f += [([(x, 50), (x + 24, 50), (x + 24, 59), (x, 59)], PAPIER) for x in (92, 130, 168, 206)]
    return f


def image(n):
    petit = n <= 32
    k = 8 * n / 256
    i = Image.new("RGBA", (8 * n, 8 * n), (*PAPIER, 0))
    d = ImageDraw.Draw(i)
    for points, couleur in formes(petit):
        d.polygon([(x * k, y * k) for x, y in points], fill=couleur)
    return i.resize((n, n), Image.LANCZOS)


if __name__ == "__main__":
    image(512).save("logo.png")
    tailles = [256, 128, 64, 48, 32, 24, 20, 16]
    images = [image(n) for n in tailles]
    images[0].save("logo.ico", sizes=[(n, n) for n in tailles], append_images=images[1:])
    hexa = lambda c: "#%02x%02x%02x" % c
    svg = "".join(
        '<polygon points="%s" fill="%s"/>' % (" ".join(f"{x:.1f},{y:.1f}" for x, y in p), hexa(c)) for p, c in formes(False)
    )
    open("logo.svg", "w", encoding="utf8").write(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" role="img" aria-label="SuperClothes">{svg}</svg>\n'
    )
