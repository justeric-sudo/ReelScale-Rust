"""Create ReelScale's original film-reel/upscale icon at Windows shell sizes."""
from PIL import Image, ImageDraw
from math import cos, sin, pi
from pathlib import Path
import io, struct

HERE=Path(__file__).resolve().parent
NAVY='#111a56'; DARK='#070d32'; SILVER='#bec4d2'; WHITE='#f4f5ff'
STEEL='#78859e'; TEAL='#30ded0'; TEAL_DARK='#006b72'

def icon(size):
    # The glyph is deliberately drawn as simple, chunky geometry: a film
    # reel + ascending arrow. Shape stays legible at 16-pixel shell size.
    s=4
    im=Image.new('RGBA',(size*s,size*s),(0,0,0,0)); d=ImageDraw.Draw(im)
    def p(v): return round(v*size*s/256)
    def box(x): return tuple(p(v) for v in x)
    def poly(points,fill): d.polygon([(p(x),p(y)) for x,y in points],fill=fill)
    def rect(b,fill): d.rectangle(box(b),fill=fill)
    def ellipse(b,fill): d.ellipse(box(b),fill=fill)
    # Angled retro desktop tile, with stepped bevels.
    poly([(22,14),(218,14),(242,38),(242,218),(218,242),(38,242),(14,218),(14,38)],DARK)
    poly([(26,20),(216,20),(235,40),(235,215),(215,235),(40,235),(21,215),(21,40)],NAVY)
    poly([(26,20),(216,20),(228,32),(32,32),(32,215),(21,204),(21,40)],'#596799')
    poly([(235,52),(235,215),(215,235),(50,235),(40,225),(212,225),(225,212),(225,52)],'#070c34')
    # Film reel, offset left so arrow is unambiguous when icons are tiny.
    ellipse((35,39,172,176),DARK)
    ellipse((40,35,174,169),STEEL)
    ellipse((43,34,174,165),WHITE)
    ellipse((48,39,168,159),SILVER)
    cx,cy=108,99
    for n in range(5):
        a=-pi/2+n*2*pi/5
        x,y=cx+37*cos(a),cy+37*sin(a)
        ellipse((x-15,y-15,x+15,y+15),DARK)
    ellipse((98,89,118,109),STEEL)
    ellipse((102,93,114,105),DARK)
    # A short film tail under the reel.
    poly([(57,165),(88,176),(128,176),(128,194),(84,194),(57,181)],STEEL)
    rect((89,179,101,187),DARK);rect((111,179,122,187),DARK)
    # Arrow up and right; navy shadow separates the silhouette from reel.
    contour=[(130,180),(173,137),(149,137),(149,94),(211,94),(211,156),(184,156),(184,139),(151,193)]
    poly([(x+4,y+4) for x,y in contour],DARK)
    poly(contour,TEAL_DARK)
    poly([(136,177),(179,132),(155,132),(155,100),(205,100),(205,150),(190,150),(190,131),(146,185)],TEAL)
    poly([(155,100),(205,100),(205,107),(162,107),(162,126),(155,132)],'#affff0')
    return im.resize((size,size),Image.Resampling.LANCZOS)

sizes=(16,24,32,48,64,128,256)
images=[icon(n) for n in sizes]
images[-1].save(HERE/'ReelScale-Icon.png')
# ICO directory with individually rendered PNG images (Windows Vista+).
payload=[]
for image in images:
    b=io.BytesIO(); image.save(b,format='PNG');payload.append(b.getvalue())
offset=6+16*len(sizes)
with (HERE/'ReelScale.ico').open('wb') as f:
    f.write(struct.pack('<HHH',0,1,len(sizes)))
    for n,b in zip(sizes,payload):
        f.write(struct.pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(b),offset));offset+=len(b)
    for b in payload:f.write(b)
