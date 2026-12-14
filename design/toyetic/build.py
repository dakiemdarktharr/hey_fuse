"""Build one portable HTML from local CSS/JS and canonical Tia SVG geometry.
No network, packages or generated raster artwork. Original mascot SVGs are untouched.
"""
from pathlib import Path
import json
import re
import xml.etree.ElementTree as ET

HERE = Path(__file__).parent
NS = '{http://www.w3.org/2000/svg}'
ET.register_namespace('', 'http://www.w3.org/2000/svg')
art = {}
for path in (HERE.parent / 'mascots' / 'tia').glob('*.svg'):
    root = ET.fromstring(path.read_text(encoding='utf-8'))
    children = list(root)
    tail = ET.Element(NS+'g', {'class':'tia-tail'})
    head = ET.Element(NS+'g', {'class':'tia-head'})
    for element in children:
        root.remove(element)
        if element.tag in (NS+'title', NS+'style'):
            continue
        if element.tag == NS+'g':
            for item in list(element):
                head.append(item)
        else:
            tail.append(element)
    root.set('aria-hidden','true')
    root.attrib.pop('role', None)
    root.extend([tail,head])
    svg=ET.tostring(root, encoding='unicode')
    svg=svg.replace('#43160A','var(--iron)').replace('#FF7417','var(--orange)').replace('#FFC93C','var(--flame-core)').replace('#F3E9DC','var(--paper)').replace('#B4552A','var(--iron)')
    svg=re.sub(r' class="(?:run|chew)"', '', svg)
    art[path.stem]=svg

html=(HERE/'template.html').read_text(encoding='utf-8')
html=html.replace('/* INLINE_CSS */',(HERE/'toyetic.css').read_text(encoding='utf-8'))
html=html.replace('/* INLINE_ART */','const TIA_ART = '+json.dumps(art,ensure_ascii=False)+';')
html=html.replace('/* INLINE_JS */',(HERE/'toyetic.js').read_text(encoding='utf-8'))
(HERE/'index.html').write_text(html,encoding='utf-8')
print('Built design/toyetic/index.html — self-contained HTML')
