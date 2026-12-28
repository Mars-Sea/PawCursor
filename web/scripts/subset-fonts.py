"""Run with fonttools[woff]==4.69.1 and brotli==1.2.1 after changing site copy.
Usage: python scripts/subset-fonts.py PlusJakartaSans[wght].ttf SourceHanSansCN-VF.ttf
Upstream files:
https://github.com/google/fonts/tree/main/ofl/plusjakartasans
https://github.com/adobe-fonts/source-han-sans/tree/release/Variable/TTF/Subset
Keep the corresponding OFL notices in public/licenses.
"""
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

root = Path(__file__).resolve().parents[1]
out = root / "src/fonts"
latin = TTFont(sys.argv[1])
latin.flavor = "woff2"
latin.save(out / "plus-jakarta-sans.woff2")

paths = [root / "index.html"]
for folder in ("src", "shared"):
    paths.extend((root / folder).rglob("*.ts"))
    paths.extend((root / folder).rglob("*.tsx"))
chars = {ord(c) for path in paths for c in path.read_text(encoding="utf8")
         if 0x3000 <= ord(c) <= 0x9fff or 0xff00 <= ord(c) <= 0xffef
         or c in "·—‘’“”…"}
font = TTFont(sys.argv[2])
options = subset.Options()
options.name_IDs = ["*"]
options.layout_features = []
subsetter = subset.Subsetter(options)
subsetter.populate(unicodes=chars)
subsetter.subset(font)

# Adobe reserves "Source" for unmodified fonts, including instance names.
for record in font["name"].names:
    if record.nameID in (1, 3, 4, 6, 16, 25) or record.nameID >= 256:
        name = record.toUnicode().replace("Source Han Sans CN", "PawCursor Han")
        name = name.replace("SourceHanSansCN", "PawCursorHan")
        record.string = name.encode(record.getEncoding())
font.flavor = "woff2"
font.save(out / "pawcursor-han.woff2")
coverage = TTFont(out / "pawcursor-han.woff2").getBestCmap()
print(len(coverage), "characters, missing:", "".join(map(chr, sorted(chars - coverage.keys()))))
