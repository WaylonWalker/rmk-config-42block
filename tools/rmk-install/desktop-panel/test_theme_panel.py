import importlib.machinery,importlib.util,json,os,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_loader("panel",importlib.machinery.SourceFileLoader("panel",str(HERE/"tmk-panel")))
panel=importlib.util.module_from_spec(spec);spec.loader.exec_module(panel)
class ThemeRead(unittest.TestCase):
 def test_local_preference_and_alias_no_write(self):
  with tempfile.TemporaryDirectory() as td:
   home=Path(td);cfg=home/".config";p=cfg/"ticklemykeys/workbench-theme"
   with patch.dict(os.environ,{"HOME":td,"XDG_CONFIG_HOME":str(cfg),"XDG_CURRENT_DESKTOP":"","XDG_SESSION_DESKTOP":""},clear=True):
    self.assertEqual(panel.local_theme()["key"],"system");self.assertFalse(cfg.exists())
    p.parent.mkdir(parents=True);p.write_text("miasma\n")
    self.assertEqual(json.loads(panel._EMBEDDED_THEME_CATALOG),json.loads((HERE.parent.parent/"shared-themes/catalog.json").read_text()))
    s=panel.local_theme();self.assertEqual(s["mode"],"explicit");self.assertEqual(s["roles"]["canvas"],"#222222")
    p.write_text("markata-light\n");s=panel.local_theme();self.assertEqual(s["mode"],"explicit");self.assertEqual(s["roles"]["canvas"],"#f9fafb")
    p.write_text("paper\n");self.assertEqual(panel.local_theme()["roles"]["canvas"],"#f5f5ef")
    p.write_text("unknown\n");self.assertEqual(panel.local_theme()["key"],"system")
    p.unlink();other=home/"unrelated";other.write_text("paper\n");p.symlink_to(other)
    self.assertEqual(panel.local_theme()["key"],"system");self.assertEqual(other.read_text(),"paper\n")
 def test_follow_exact_desktop_palette_and_invalid_fallback(self):
  with tempfile.TemporaryDirectory() as td:
   home=Path(td);theme=home/".local/state/omarchy/current/theme/colors.toml";theme.parent.mkdir(parents=True)
   theme.write_text('background = "#454c26"\nforeground = "#181a12"\naccent = "#778349"\n')
   with patch.dict(os.environ,{"HOME":td,"XDG_CURRENT_DESKTOP":"Hyprland"},clear=True):
    s=panel.local_theme();self.assertEqual(s["mode"],"follow-system");self.assertEqual(s["roles"]["canvas"],"#454c26")
    theme.write_text('background = "#123456"\nbackground = "#ffff00"\nforeground = "#181a12"\naccent = "#778349"\n')
    self.assertIsNone(panel.local_theme()["roles"])
   with patch.dict(os.environ,{"HOME":td,"XDG_CURRENT_DESKTOP":"KDE"},clear=True):
    self.assertIsNone(panel.local_theme()["roles"])
if __name__=="__main__":unittest.main()
