#!/usr/bin/env python3
"""
Aligne les champs MPN / Manufacturer / Mouser du schéma KiCad sur le panier
Mouser final v1.2.5 (+ les pièces prises dans le stock MakerStorage).

- Source : mouser-bom-v1.2.5.csv (colonne Customer Part Number = références)
  + table STOCK ci-dessous (pièces retirées du panier car déjà en stock).
- Remplace aussi l'ancien MPN partout où il apparaît dans les autres champs
  du symbole (Description, Datasheet...), pour éviter les descriptions périmées.
- Ajoute le champ « Sachet » (emplacement MakerStorage, ex. B-19) pour l'iBOM :
  InteractiveHtmlBom > Fields > cocher « Sachet », ou --extra-fields "Sachet".
- Ne touche JAMAIS aux empreintes ni au .kicad_pcb. Ensuite, dans KiCad :
  PCB > Mettre à jour le PCB depuis le schéma (F8) pour propager les champs.

Usage (schéma fermé dans KiCad) :
  python3 kicad_update_mpn_v125.py fan-controller.kicad_sch fans.kicad_sch            # simulation
  python3 kicad_update_mpn_v125.py fan-controller.kicad_sch fans.kicad_sch --write    # écrit (.bak)
Python 3.8+, bibliothèque standard.
"""
import argparse, csv, os, re, shutil, sys

HERE = os.path.dirname(os.path.abspath(__file__))
SYMBOL_RE = re.compile(r"\n\t\(symbol\n(.*?)\n\t\)", re.S)
PROP_RE = re.compile(r'\n\t\t\(property "([^"]*)" "((?:[^"\\]|\\.)*)"')

# Pièces prises dans le stock MakerStorage (absentes du panier v1.2.5).
STOCK = {
    "R22 R27 R33 R37": ("RC0402FR-071KL", "Yageo", "603-RC0402FR-071KL"),
    "J1": ("DX07S016JA1R1500", "JAE", "656-DX07S016JA1R1500"),
    "SW1 SW2": ("KMR231GLFS", "C&K", "611-KMR231G-LFS"),   # stock A-10 : KMR231 au lieu de KMR221
}

# Sachet MakerStorage par MPN (lu dans MakerStorage le 13/12/2026).
# Écrit dans le champ « Sachet » pour l'afficher dans l'iBOM (--extra-fields Sachet).
BAGS = {
    "CC0402KRX7R9BB104": "B-1", "CC0402JRNPO9BN100": "B-2", "CC0402KRX7R9BB333": "B-3",
    "CC0603KRX7R8BB105": "C-1", "CC0402JRNPO9BN101": "C-8", "CC0402JRNPO9BN102": "C-5",
    "CC1206KKX7R8BB106": "B-18", "CC1206MKX5R8BB226": "B-19", "APXN160ARA101MF61G": "B-34",
    "RC0402FR-0731K6L": "B-7", "RC0402FR-0710KL": "A-54", "RC0402FR-07140KL": "B-8",
    "RC0402FR-1352K3L": "B-9", "RC0402FR-0722K1L": "B-10", "RC0402FR-07100KL": "B-11",
    "RC0402FR-07100RL": "B-12", "RC0402FR-07200KL": "B-13", "RC0402FR-0710RL": "B-14",
    "RC0402FR-072K2L": "C-7", "RC0402FR-075K1L": "C-3", "RC0402FR-071KL": "A-45",
    "RC0402FR-0747RL": "B-17", "PE1206FRM7W0R005L": "B-27", "NCU15XH103F60RC": "B-25",
    "LTST-C281KRKT": "B-20", "DX07S016JA1R1500": "A-14", "61300411121": "C-6", "47053-1000": "B-22",
    "7843844020022": "B-23", "7843844020033": "B-24", "DMN3009SFG-7": "A-3", "2N7002-7-F": "C-4",
    "KMR231GLFS": "A-10", "TPS62933DRLR": "B-28", "PCA9306DP,118": "C-2", "AP33772SDKZ-13": "A-2",
    "ESP32-C3-MINI-1U-N4X": "B-30", "SN74AHCT125DGVR": "B-31", "TPD2E2U06QDCKRQ1": "B-32",
}

# Anciens MPN v1.2.0 -> nouveaux, pour corriger le texte des autres champs.
OLD_TO_NEW = {
    "CC1206KKX7RGBB106": "CC1206KKX7R8BB106",
    "CC1206KKX5RGBB106": "CC1206KKX7R8BB106",
    "CC1206KKX5R8BB226": "CC1206MKX5R8BB226",
    "CC0603KRX7R9BB105": "CC0603KRX7R8BB105",
    "APXG160ARA101ME61G": "APXN160ARA101MF61G",
    "XAL4030-222MEC": "7843844020022",
    "XAL4030-332MEC": "7843844020033",
    "NCP15XH103F03RC": "NCU15XH103F60RC",
    "2N7002LT1G": "2N7002-7-F",
    "RC0402FR-0752K3L": "RC0402FR-1352K3L",
    "WSLP12065L000FEA": "PE1206FRM7W0R005L",
    "ESP32-C3-MINI-1U-N4X": "ESP32-C3-MINI-1U-N4X",   # garde-fou (évite N4X -> N4XX)
    "ESP32-C3-MINI-1U-N4": "ESP32-C3-MINI-1U-N4X",
    "TPD2E2U06DCKR": "TPD2E2U06QDCKRQ1",
    "KMR221GLFS": "KMR231GLFS",
}


# Panier v1.2.5 intégré : le script fonctionne seul, sans le CSV à côté.
BOM_V125 = """Manufacturer Part Number,Manufacturer,Quantity,Mouser Part Number,Customer Part Number
CC0402KRX7R9BB104,Yageo,100,603-CC402KRX7R9BB104,C1 C2 C5 C9 C12 C16 C21 C24 C25 C28 C30 C35 C38
CC0402JRNPO9BN100,Yageo,50,603-CC402JRNPO9BN100,C6 C13
CC0402KRX7R9BB333,Yageo,50,603-CC0402KRX79BB333,C17 C18
CC0603KRX7R8BB105,Yageo,50,603-CC603KRX7R8BB105,C22 C26
CC0402JRNPO9BN101,Yageo,50,603-CC402JRNPO9BN101,C23
CC0402JRNPO9BN102,Yageo,50,603-CC402JRNPO9BN102,C31 C36 C39
RC0402FR-0731K6L,Yageo,50,603-RC0402FR-0731K6L,R1
RC0402FR-0710KL,Yageo,100,603-RC0402FR-0710KL,R2 R5 R6 R8 R13 R24 R25 R31 R32 R35 R36 R38 R39
RC0402FR-07140KL,Yageo,50,603-RC0402FR-07140KL,R3
RC0402FR-1352K3L,Yageo,20,603-RC0402FR-1352K3L,R4
RC0402FR-0722K1L,Yageo,50,603-RC0402FR-0722K1L,R7
RC0402FR-07100KL,Yageo,50,603-RC0402FR-07100KL,R10 R21
RC0402FR-07100RL,Yageo,50,603-RC0402FR-07100RL,R11 R23 R30 R34
RC0402FR-07200KL,Yageo,50,603-RC0402FR-07200KL,R12
RC0402FR-0710RL,Yageo,50,603-RC0402FR-0710RL,R14
RC0402FR-072K2L,Yageo,50,603-RC0402FR-072K2L,R15 R16 R17 R18
RC0402FR-075K1L,Yageo,50,603-RC0402FR-075K1L,R19 R20
RC0402FR-0747RL,Yageo,50,603-RC0402FR-0747RL,R26 R28 R29
CC1206KKX7R8BB106,Yageo,30,603-CC126KKX7R8BB106,C3 C4 C10 C11 C19 C20
CC1206MKX5R8BB226,Yageo,35,603-CC1206MKX58BB226,C7 C8 C14 C15 C29 C34 C37
APXN160ARA101MF61G,Chemi-Con,15,661-XN160ARA101MF61G,C27 C32 C33
LTST-C281KRKT,Lite-On,50,859-LTST-C281KRKT,D1 D2 D3 D4
61300411121,Würth Elektronik,15,710-61300411121,J2 J4 J6
47053-1000,Molex,15,538-47053-1000,J3 J5 J7
7843844020022,Würth Elektronik,5,710-7843844020022,L1
7843844020033,Würth Elektronik,5,710-7843844020033,L2
NCU15XH103F60RC,Murata,10,81-NCU15XH103F60RC,NTC1
DMN3009SFG-7,Diodes Inc.,6,621-DMN3009SFG-7,Q1 Q2
2N7002-7-F,Diodes Inc.,15,621-2N7002-F,Q3 Q4 Q5
PE1206FRM7W0R005L,Yageo,10,603-PE1206FRM7W0R005,R9
TPS62933DRLR,Texas Instruments,10,595-TPS62933DRLR,U1 U2
"PCA9306DP,118",NXP,5,771-PCA9306DP-T,U3
AP33772SDKZ-13,Diodes Inc.,3,621-P33772SDKZ13FA01,U4
ESP32-C3-MINI-1U-N4X,Espressif,5,356-ESP32C3MINI1UN4X,U5
SN74AHCT125DGVR,Texas Instruments,5,595-SN74AHCT125DGVR,U7
TPD2E2U06QDCKRQ1,Texas Instruments,10,595-TPD2E2U06QDCKRQ1,U8 U9"""


def load_target(csv_path):
    t = {}
    if csv_path and os.path.exists(csv_path):
        src = open(csv_path, encoding="utf-8").read()
    else:
        src = BOM_V125
    import io
    with io.StringIO(src) as f:
        for row in csv.DictReader(f):
            for ref in row["Customer Part Number"].split():
                t[ref] = (row["Manufacturer Part Number"], row["Manufacturer"], row["Mouser Part Number"])
    for refs, v in STOCK.items():
        for ref in refs.split():
            t.setdefault(ref, v)
    return t


def esc(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')


def set_prop(block, name, val, at):
    m = re.search(r'(\n\t\t\(property "%s" ")((?:[^"\\]|\\.)*)(")' % re.escape(name), block)
    if m:
        if m.group(2) == esc(val):
            return block, None
        return block[:m.start(2)] + esc(val) + block[m.end(2):], "%s %s -> %s" % (name, m.group(2) or "(vide)", val)
    last = list(re.finditer(r"\n\t\t\(property ", block))[-1]
    end = block.index("\n\t\t)", last.start()) + len("\n\t\t)")
    new = ('\n\t\t(property "%s" "%s"\n\t\t\t(at %s)\n\t\t\t(hide yes)\n\t\t\t(show_name no)\n'
           '\t\t\t(do_not_autoplace no)\n\t\t\t(effects\n\t\t\t\t(font\n\t\t\t\t\t(size 1.27 1.27)\n'
           '\t\t\t\t)\n\t\t\t)\n\t\t)' % (name, esc(val), at))
    return block[:end] + new + block[end:], "%s = %s" % (name, val)


def fix_text(block):
    """Remplace les anciens MPN dans les valeurs des autres champs (Description...)."""
    changes = []
    def repl(m):
        name, val = m.group(1), m.group(2)
        if name in ("MPN", "Manufacturer", "Mouser", "Sachet", "Reference", "Value", "Footprint"):
            return m.group(0)
        new = val
        for old in sorted(OLD_TO_NEW, key=len, reverse=True):
            if old in new and OLD_TO_NEW[old] != old:
                new = re.sub(re.escape(old) + r"(?![A-Z0-9])", OLD_TO_NEW[old], new)
        if new != val:
            changes.append("%s : « %s » -> « %s »" % (name, val, new))
        return m.group(0).replace('"%s"' % val, '"%s"' % new, 1) if new != val else m.group(0)
    block = re.sub(r'\n\t\t\(property "([^"]*)" "((?:[^"\\]|\\.)*)"', repl, block)
    return block, changes


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("sheets", nargs="+")
    ap.add_argument("--bom", default=None, help="CSV du panier (par défaut : panier v1.2.5 intégré)")
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args()
    target = load_target(a.bom)
    seen, nchg = set(), 0
    for path in a.sheets:
        text = open(path, encoding="utf-8").read()
        out, pos = [], 0
        for m in SYMBOL_RE.finditer(text):
            block = m.group(0)
            props = dict(PROP_RE.findall(block))
            ref = props.get("Reference", "?")
            if ref.startswith("#") or "(in_bom no)" in block or ref not in target:
                continue
            seen.add(ref)
            mpn, mfr, mouser = target[ref]
            at = re.search(r"\n\t\t\(at ([^)]*)\)", block).group(1)
            changes = []
            fields = [("MPN", mpn), ("Manufacturer", mfr), ("Mouser", mouser)]
            if BAGS.get(mpn):
                fields.append(("Sachet", BAGS[mpn]))
            else:
                print("%-6s ! pas de sachet connu pour %s" % (ref, mpn))
            for name, val in fields:
                block, c = set_prop(block, name, val, at)
                if c:
                    changes.append(c)
            block, c2 = fix_text(block)
            changes += c2
            if changes:
                nchg += 1
                print("%-6s %s" % (ref, "\n       ".join(changes)))
            out.append(text[pos:m.start()] + block); pos = m.end()
        out.append(text[pos:])
        new_text = "".join(out)
        if new_text.count("(") != new_text.count(")"):
            sys.exit("ERREUR : parenthèses déséquilibrées dans %s, rien n'est écrit." % path)
        if a.write and new_text != text:
            shutil.copy2(path, path + ".bak")
            open(path, "w", encoding="utf-8").write(new_text)
        print("== %s : %s" % (path, "modifié" if (a.write and new_text != text) else
                                ("à modifier (simulation)" if new_text != text else "rien à changer")))
    missing = sorted(set(target) - seen)
    print("\n%d symboles modifiés. Références du panier absentes du schéma : %s" % (nchg, " ".join(missing) or "aucune"))
    if not a.write:
        print("Simulation : relancer avec --write (schéma fermé dans KiCad).")


if __name__ == "__main__":
    main()
