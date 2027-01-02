import json,re,unittest
from pathlib import Path
CATALOG=Path(__file__).with_name("catalog.json")
def rgb(c):
    assert isinstance(c,str) and re.fullmatch(r"#[0-9a-f]{6}",c),c
    return tuple(int(c[i:i+2],16)/255 for i in (1,3,5))
def luminance(c):
    l=lambda v:v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4
    return sum(w*l(v) for w,v in zip((.2126,.7152,.0722),rgb(c)))
def ratio(a,b):
    x,y=luminance(a),luminance(b);return (max(x,y)+.05)/(min(x,y)+.05)
class ThemeCatalog(unittest.TestCase):
    def test_inventory_and_contrast(self):
        d=json.loads(CATALOG.read_text())
        self.assertEqual(d["schema"],"tmk.theme.catalog.v1")
        rows=d["themes"];self.assertEqual(len(rows),94)
        self.assertEqual(len({r["id"] for r in rows}),94)
        self.assertEqual(sum(r["source"]["repo"]=="omacom/omarchy" for r in rows),24)
        self.assertEqual(sum(r["source"]["repo"]=="WaylonWalker/markata-go" for r in rows),70)
        for r in rows:
            self.assertNotRegex(r["label"].lower(),r"omarchy|markata")
            self.assertRegex(r["source"]["revision"],r"^[a-f0-9]{40}$")
            self.assertTrue(r["source"]["path"].endswith(".toml"))
            self.assertTrue(r["source"]["license"])
            self.assertTrue(type(r["dark"]) is bool)
            c=r["roles"];self.assertEqual(set(c),{"canvas","surface","raised","ink","muted","accent","accent_ink","accent_fill","border","error","warning","success"})
            for fg in ("ink","muted","accent","error","warning","success"):
                for bg in ("canvas","surface","raised"):
                    self.assertGreaterEqual(ratio(c[fg],c[bg]),5.0,(r["id"],fg,bg))
            self.assertGreaterEqual(ratio(c["ink"],c["accent_fill"]),5.0,r["id"])
            self.assertGreaterEqual(ratio(c["accent_ink"],c["accent"]),5.0,r["id"])
            for bg in ("canvas","surface","raised","accent_fill"):
                self.assertGreaterEqual(ratio(c["border"],c[bg]),3,(r["id"],bg))
        generated="&[\n"+"\n".join("    CatalogEntry{id:"+json.dumps(r["id"],ensure_ascii=False)+",label:"+json.dumps(r["label"],ensure_ascii=False)+",dark:"+str(r["dark"]).lower()+",roles:CatalogRoles{"+",".join(k+":"+json.dumps(x,ensure_ascii=False) for k,x in r["roles"].items())+"}}," for r in rows)+"\n]\n"
        self.assertEqual(generated,CATALOG.with_name("catalog.generated.rs").read_text())
        self.assertEqual(d["aliases"],{"markata-dark":"default-dark","markata-light":"default-light"})
if __name__=="__main__":unittest.main()
