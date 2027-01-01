#!/usr/bin/env python3
"""Exact reviewed source SVG and offline rendered asset integrity."""
import hashlib,json,unittest,xml.etree.ElementTree as ET
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]/'assets'
ASSETS=ROOT/'assembly-guide'
PINS={
'42-key.png':'c187da3d031ea5063b4abb920b55d817eda1ec1f998afef64056f551f96e3300',
'42-key.svg':'c0d6f589a4c486322586833bcd8f206c50bd17977b9702a707f929b14bead4f3',
'portajohn-outer-envelope.png':'b7b85afcb3fc7ba4bfb198b27668e3fa98c76a24c54d0513b81732f305ce84aa',
'portajohn-outer-envelope.svg':'413681adf3459277f303b4e3cd24b60aabed49d7bb54f0f258b47572798c7dfb',
'power-reset-reference.png':'a2a45ba7bb1d0a17ef724084c168c5db231a67e65538d31676fdfef1a9a9491d',
'power-reset-reference.svg':'b13f29126edc141aef9ced81419c66568e131c08ed99fdb155ac2b7a9299bfb3',
'source-provenance.json':'5bae964cca5407084a8ac318b5d9b5db5ade8cfa307095ffe333778f183a2f43',
'wyatt-macro15.png':'e59f34c0bed412d352706f7812d00847403398f784747a4b5510127f23918732',
'wyatt-macro15.svg':'4f9c5804b981d401cb60a7ee64f70eb2941ebc29201b764de99f17189d37abf6',
}
def verify(files):
    if set(files)!=set(PINS):raise ValueError("Unexpected guide asset inventory")
    for n,p in PINS.items():
        if hashlib.sha256(files[n]).hexdigest()!=p:raise ValueError(f"Guide asset digest mismatch: {n}")
    receipt=json.loads(files['source-provenance.json'])
    for n in ('42-key.svg','wyatt-macro15.svg','power-reset-reference.svg'):
        b=files[n];p=receipt['sources'][n]
        if p['sha256']!=PINS[n] or p['git_blob_sha1']!=hashlib.sha1(f'blob {len(b)}\0'.encode()+b).hexdigest():
            raise ValueError('Public source schematic digest mismatch')
    original=ROOT/'portajohn-original42-outline.json'
    if hashlib.sha256(original.read_bytes()).hexdigest()!='2022981fadde561d9004f8a171798ebf097061ae2e607bbda787106426babe9b':
        raise ValueError('CAD source outline digest mismatch')
    outline=json.loads(original.read_bytes())['outline']
    root=ET.fromstring(files['portajohn-outer-envelope.svg'])
    points=[list(map(float,x.split(',')))for x in root.find('{http://www.w3.org/2000/svg}polygon').get('points').split()]
    if len(points)!=104 or any(abs(a-b)>5.1e-5 for p,q in zip(points,outline)for a,b in zip(p,q)):raise ValueError('CAD outline vertices changed')
class Tests(unittest.TestCase):
    def files(self):return {p.name:p.read_bytes() for p in ASSETS.iterdir() if p.name!='README.md'}
    def test_exact_assets(self):verify(self.files())
    def test_modified_asset_rejected(self):
        f=self.files();f['42-key.svg']+=b' '
        with self.assertRaisesRegex(ValueError,'digest mismatch'):verify(f)
    def test_unreviewed_model_rejected(self):
        f=self.files();f['tmk-sam-rev1.svg']=b'example'
        with self.assertRaisesRegex(ValueError,'inventory'):verify(f)
if __name__=='__main__':unittest.main()
