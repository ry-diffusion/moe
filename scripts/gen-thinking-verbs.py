"""Gerund lists for Moe's thinking indicator.

English: every -ing verb form that /usr/share/dict/words lists. Portuguese: the gerund of every verb in the fserb/pt-br list (MIT).
Removed: the words of LDNOOBW's lists (CC-BY-4.0, used only as a filter, not shipped) and a short list of the serious ones
(death, violence, sexual violence). Kept on purpose: a list of rude but funny verbs, added even when the dictionary lacks them.
Usage: gen.py <en-dict> <pt-verbs> <ldnoobw-en> <ldnoobw-pt> <out-dir>
"""
import re
import sys

en_dict, pt_verbs, bad_en, bad_pt, out_dir = sys.argv[1:6]


def lines(path: str) -> set[str]:
    with open(path, encoding="utf-8") as f:
        return {l.strip().lower() for l in f if l.strip()}


LDNOOBW = lines(bad_en) | lines(bad_pt)
# Not funny in any context: these stay out even if a list misses them.
SERIOUS = set("""
kill murder die slay slaughter massacre strangle suffocate drown lynch execute assassinate stab shoot torture maim mutilate behead
decapitate rape molest abuse bleed suicide poison kidnap enslave stalk crucify exterminate eviscerate disembowel assault grope
grieve mourn starve
matar morrer assassinar estuprar violentar torturar esfaquear enforcar afogar sufocar envenenar sangrar mutilar decapitar
chacinar massacrar suicidar sequestrar espancar escravizar agredir abusar violar estrangular degolar fuzilar linchar exterminar
falecer definhar
""".split())
# Words of hateful origin: out of every list, curated or generated (the gerunds are listed too, since the filter also runs on the output).
HATE = {"judiar", "judiando", "denegrir", "denegrindo"}
# Rude but funny: always in.
FUNNY_EN = """Farting Burping Belching Swearing Cursing Grumbling Sulking Moping Whining Bickering Gossiping Procrastinating Loafing
Slacking Dawdling Snoring Drooling Sneezing Scheming Plotting Conniving Meddling Pestering Nagging Heckling Mooching Freeloading
Bumbling Fumbling Blundering Bungling Snooping Eavesdropping Grousing Kvetching Hoarding Doomscrolling""".split()
FUNNY_PT = """Peidando Arrotando Xingando Resmungando Emburrando Fofocando Procrastinando Enrolando Vagabundeando Cochilando Roncando
Babando Espirrando Aprontando Bisbilhotando Pentelhando Azucrinando Encrencando Embromando Sacaneando Zoando Cagando Fuxicando
Matutando Gambiarrando Choramingando Embaçando Moscando""".split()


CURATED_EN = 'Thinking|Noodling|Razzmatazzing|Cogitating|Pondering|Contemplating|Brewing|Cooking|Flibbertigibbeting|Percolating|Mulling|Ruminating|Simmering|Marinating|Tinkering|Puttering|Doodling|Moseying|Schlepping|Finagling|Discombobulating|Bamboozling|Hornswoggling|Lollygagging|Dillydallying|Kerfuffling|Wrangling|Conjuring|Concocting|Whittling|Spelunking|Moonwalking|Boondoggling|Gallivanting|Hullaballooing|Skedaddling|Zigzagging|Jitterbugging|Shimmying|Bebopping|Kneading|Fermenting|Distilling|Alchemizing|Transmuting|Tessellating|Untangling|Unfurling|Crystallizing|Synthesizing|Scheming|Plotting|Hatching|Cerebrating|Deliberating|Woolgathering|Daydreaming|Philosophizing|Gesticulating|Befuddling|Frolicking|Canoodling|Hobnobbing|Shenaniganing|Tomfoolering|Whatchamacalliting'
CURATED_PT = 'Pensando|Matutando|Cogitando|Ponderando|Contemplando|Refletindo|Cozinhando|Fuçando|Futucando|Esmiuçando|Destrinchando|Garimpando|Maquinando|Tramando|Arquitetando|Engendrando|Fermentando|Marinando|Temperando|Remexendo|Rebolando|Sambando|Gingando|Batucando|Rabiscando|Desenrolando|Desembaraçando|Fuxicando|Bisbilhotando|Xeretando|Caraminholando|Elucubrando|Divagando|Devaneando|Filosofando|Bolando|Inventando|Destilando|Lapidando|Burilando|Garatujando|Perambulando|Zanzando|Ziguezagueando|Fervilhando|Borbulhando|Chocando|Encafifando|Peneirando|Costurando|Tricotando|Bordando|Amassando|Sovando|Assando|Ruminando|Conjurando|Alquimiando|Mandingando|Arrumando a casa|Quebrando a cuca|Puxando o fio|Juntando as peças|Fazendo arte'


def bad(word: str, verbs: list[str]) -> bool:
    w = word.lower()
    return w in LDNOOBW or w in HATE or any(v in LDNOOBW or v in SERIOUS or v in HATE for v in verbs)


def english() -> set[str]:
    with open(en_dict, encoding="utf-8") as f:  # lowercase entries only: capitalized ones are proper nouns
        words = {l.strip() for l in f if l.strip().isalpha() and l.strip().islower()}
    out = set()
    for w in words:
        if not w.endswith("ing") or len(w) < 5:
            continue
        stem = w[:-3]
        cands = [stem, stem + "e"]
        if len(stem) > 2 and stem[-1] == stem[-2]:
            cands.append(stem[:-1])  # run-n-ing
        if stem.endswith("y"):
            cands.append(stem[:-1] + "ie")  # ly-ing -> lie
        if stem.endswith("ck"):
            cands.append(stem[:-1])  # picnick-ing -> picnic
        # Function words are in the dictionary too ("th" + "e" = "the" would let "thing" in).
        verbs = [c for c in cands if c in words and len(c) >= 3 and c not in {"the", "she", "thee", "whe", "ere", "nor"}]
        if verbs and not bad(w, verbs):
            out.add(w.capitalize())
    return out


def portuguese() -> set[str]:
    out = set()
    for v in lines(pt_verbs):
        if not re.fullmatch(r"[a-zà-ÿç]+", v):
            continue
        for end, ger in (("ar", "ando"), ("er", "endo"), ("ir", "indo"), ("ôr", "ondo"), ("or", "ondo")):
            if v.endswith(end):
                g = v[: -len(end)] + ger
                if not bad(g, [v]):
                    out.add(g.capitalize())
                break
    return out


en = english() | set(FUNNY_EN) | set(CURATED_EN.split("|"))
pt = portuguese() | set(FUNNY_PT) | set(CURATED_PT.split("|"))

en = {w for w in en if w.lower() not in HATE}
pt = {w for w in pt if w.lower() not in HATE}

for good in ["Thinking", "Pondering", "Brewing", "Running", "Lying", "Farting", "Razzmatazzing"]:
    assert good in en, good
for nope in ["Killing", "Dying", "King", "Thing", "Raping"]:
    assert nope not in en, nope
for good in ["Pensando", "Fazendo", "Construindo", "Compondo", "Peidando", "Fofocando", "Matutando"]:
    assert good in pt, good
for nope in ["Matando", "Morrendo", "Estuprando"]:
    assert nope not in pt, nope

for name, words in (("en", en), ("pt-BR", pt)):
    with open(f"{out_dir}/{name}.txt", "w", encoding="utf-8") as f:
        f.write("\n".join(sorted(words)) + "\n")
    print(name, len(words))
