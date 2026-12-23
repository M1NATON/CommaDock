"""Render the original vector geometry to PNG and a multi-size ICO.
Run with Pillow; runtime does not need Python.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter
ROOT = Path(__file__).parent
S=64
points=[]
def move(x,y):
    points.append((x,y))
def line(x,y):
    points.append((x,y))
def curve(x1,y1,x2,y2,x3,y3):
    x0,y0=points[-1]
    for i in range(1,65):
        t=i/64;u=1-t
        points.append((u**3*x0+3*u*u*t*x1+3*u*t*t*x2+t**3*x3,u**3*y0+3*u*u*t*y1+3*u*t*t*y2+t**3*y3))
move(15.9,2.3);curve(22.15,2.3,26.65,7.07,26.65,13.2);curve(26.65,20.48,20.35,26.12,13.35,29.7)
line(6.5,29.7);line(14.2,20.45);curve(8.11,20.14,4.65,16.65,4.65,11.6);curve(4.65,6.1,9.18,2.3,15.9,2.3)
cut=[(11.3,6.9),(20,6.9),(20,9.5),(17.2,9.5),(17.2,15.2),(20,15.2),(20,17.8),(11.3,17.8),(11.3,15.2),(14.1,15.2),(14.1,9.5),(11.3,9.5)]
mask=Image.new("L",(32*S,32*S),0);d=ImageDraw.Draw(mask)
def scale(p):return [(round(x*S),round(y*S)) for x,y in p]
d.polygon(scale(points),fill=255);d.polygon(scale(cut),fill=0)
base=Image.new("RGBA",mask.size,"#9EC2FF");base.putalpha(mask)
base.resize((512,512),Image.Resampling.LANCZOS).save(ROOT/"brand.png")
# ICO uses an unobtrusive dark rim for readability on light and dark taskbars.
# Each output scale is rendered directly from the high-resolution mark.
fg=base.resize((256,256),Image.Resampling.LANCZOS)
rim=Image.new("RGBA",(256,256),"#253A60")
rim.putalpha(fg.getchannel("A").filter(ImageFilter.MaxFilter(15)))
ico=Image.alpha_composite(rim,fg)
ico.save(ROOT/"brand.ico",sizes=[(16,16),(20,20),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
