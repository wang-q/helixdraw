# SVG and PDF font fixture

`cff-subset.otf` is a four-letter subset of Adobe's Source Han Sans SC
Regular 2.004, distributed under the [SIL Open Font License 1.1](OFL.txt).
The subset is named **HelixDraw CFF Test**. It retains the original
copyright, credit and license records. The renderer uses it only in tests.

The built-in text fonts have TrueType outlines. This fixture exercises the
other PDF embedding path, which extracts a bare `CFF ` table from OpenType.
SVG can embed the entire file or use its outlines. Its TrueType subset
writer rejects this fixture. The font covers `Hello` and deliberately
lacks `x` so tests can detect accidental fallback to a different font.

To reproduce the fixture, start with the original `SourceHanSansSC-Regular.otf`
in a temporary directory and use fontTools.

```sh
python3 -m fontTools.subset SourceHanSansSC-Regular.otf --text="Helo" \
    --output-file=cff-subset.otf --no-hinting --desubroutinize \
    --drop-tables+=GSUB,GPOS,GDEF,DSIG
```

Run the following in the same directory to rename the subset, then copy
`cff-subset.otf` here.

```python
from fontTools.ttLib import TTFont

font = TTFont("cff-subset.otf", recalcTimestamp=False)
family = "HelixDraw CFF Test"
postscript = "HelixDrawCFFTest-Regular"
names = {1: family, 3: "2.004;" + postscript, 4: family + " Regular", 6: postscript}
for record in font["name"].names:
    if record.nameID in names:
        record.string = names[record.nameID].encode(record.getEncoding())
cff = font["CFF "].cff
cff.fontNames[0] = postscript
top = cff.topDictIndex[0]
top.FamilyName = family
top.FullName = names[4]
for index, dictionary in enumerate(top.FDArray):
    dictionary.FontName = f"{postscript}-{index}"
font.save("cff-subset.otf")
```
