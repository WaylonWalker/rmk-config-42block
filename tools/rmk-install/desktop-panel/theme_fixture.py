import os,sys,json
from pathlib import Path
os.environ.setdefault("QT_QPA_PLATFORM","offscreen")
os.environ.setdefault("QT_QUICK_BACKEND","software")
from PySide6.QtCore import QUrl,QObject,QRect
from PySide6.QtGui import QGuiApplication,QImage,QPainter,QColor
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

root=Path(__file__).resolve().parent
app=QGuiApplication([])
view=QQuickView()
view.engine().addImportPath(str(root/"quickshell"))
view.setSource(QUrl.fromLocalFile(str(root/"quickshell"/"ThemeFixture.qml")))
assert view.status()==QQuickView.Status.Ready,[e.toString() for e in view.errors()]
view.resize(350,520);view.show()
panel=view.rootObject().findChild(QObject,"themePanel")
assert panel is not None
close=panel.findChild(QObject,"closePanel");assert close is not None
close.forceActiveFocus();app.processEvents();assert close.property("activeFocus")
def lum(c):
    lin=lambda v:v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4
    return .2126*lin(c.redF())+.7152*lin(c.greenF())+.0722*lin(c.blueF())
def ratio(a,b):
    x,y=lum(a),lum(b);return (max(x,y)+.05)/(min(x,y)+.05)
out=Path(sys.argv[1]);out.mkdir(parents=True,exist_ok=True)
for mode in ("olive","light","night"):
    view.rootObject().setProperty("fixtureTheme",mode)
    QTest.qWait(250);app.processEvents()
    ink,surface,raised,muted,accent,edge=[panel.property(k) for k in ("safeInk","surface","raised","muted","safeAccent","edge")]
    assert ratio(ink,surface)>=4.49,(mode,"ink",ratio(ink,surface))
    assert ratio(muted,surface)>=4.49,(mode,"muted",ratio(muted,surface))
    assert ratio(accent,surface)>=4.49,(mode,"accent",ratio(accent,surface))
    assert ratio(edge,raised)>=2.99,(mode,"edge",ratio(edge,raised))
    image=view.grabWindow();assert not image.isNull()
    assert image.save(str(out/(mode+".png")))
    if mode=="olive":
        # Actual dark panel should not have a large white native control surface.
        bright=sum(1 for y in range(image.height()) for x in range(image.width())
                   if min(image.pixelColor(x,y).red(),image.pixelColor(x,y).green(),image.pixelColor(x,y).blue())>245)
        assert bright<image.width()*image.height()*0.09,bright
    print(mode,{"ink":ratio(ink,surface),"muted":ratio(muted,surface),"accent":ratio(accent,surface),"edge":ratio(edge,raised)})

feed=view.rootObject().findChild(QObject,"feedPanel");assert feed is not None
view.rootObject().setProperty("feedTheme",{"key":"miasma","mode":"explicit","roles":{"canvas":"#222222","ink":"#c2c2b0","accent":"#979f74"}})
QTest.qWait(40);assert feed.property("surface").name()=="#222222" and feed.property("ink").name()=="#c2c2b0"
view.rootObject().setProperty("feedTheme",{"key":"paper","mode":"explicit","roles":{"canvas":"#f5f5ef","ink":"#242923","accent":"#557507"}})
QTest.qWait(40);assert feed.property("surface").name()=="#f5f5ef"
print("Shared explicit theme feed live update verified")
catalog=json.loads((root.parent.parent/"shared-themes/catalog.json").read_text())
rows=catalog["themes"]
sheet=QImage(10*180,10*286,QImage.Format.Format_RGB32);sheet.fill(QColor("#202020"))
painter=QPainter(sheet)
for i,row in enumerate(rows):
    roles=row["roles"]
    view.rootObject().setProperty("fixtureColors",{"surface":roles["canvas"],"ink":roles["ink"],"accent":roles["accent"]})
    QTest.qWait(40);app.processEvents()
    ink,surface,raised,muted,accent,edge=[panel.property(k) for k in ("safeInk","surface","raised","muted","safeAccent","edge")]
    assert ratio(ink,surface)>=4.49,(row["id"],"ink")
    assert ratio(muted,surface)>=4.49,(row["id"],"muted")
    assert ratio(accent,surface)>=4.49,(row["id"],"accent")
    assert ratio(edge,raised)>=2.99,(row["id"],"edge")
    image=view.grabWindow();assert not image.isNull()
    x=(i%10)*180;y=(i//10)*286
    painter.drawImage(QRect(x+3,y+3,174,258),image)
    painter.setPen(QColor("#ffffff"));painter.drawText(x+4,y+278,row["label"][:26])
painter.end()
assert sheet.save(str(out/"all-94-actual-palettes.png"))
print("Actual Qt batch rendered",len(rows),"palettes")
