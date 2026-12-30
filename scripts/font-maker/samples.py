import os,sys; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from make import build,H0
from PIL import Image,ImageDraw,ImageFont
o=H0+'/'
for w,s in(('Light',44),('Regular',74),('Bold',118)): build('Bhippi Sans',w,o+f'sans-{w}.ttf',s=s,R=.5,weight={'Light':300,'Regular':400,'Bold':700}[w])
build('Bhippi Apex','Bold',o+'apex-Bold.ttf',s=128,corner='cut',R=.26,slant=12,wide=1.12,side=34,caps=True,weight=800)
build('Bhippi Apex','Cut',o+'apex-Cut.ttf',s=128,corner='cut',R=.26,slant=12,wide=1.12,side=34,caps=True,cut=26,weight=800)
build('Bhippi Grid','Medium',o+'grid-Medium.ttf',s=84,corner='cut',R=.2,wide=1.05,side=48,weight=500)
im=Image.new('RGB',(1600,1010),(17,18,20)); d=ImageDraw.Draw(im); y=26
def row(f,sz,t,c=(240,240,242)):
    global y
    F=ImageFont.truetype(o+f,sz); d.text((40,y),t,font=F,fill=c); y+=int(sz*1.22)
row('apex-Bold.ttf',92,'FINAL LAP 214 KM/H'); row('apex-Cut.ttf',92,'NITRO 3RD 0:54.87',(255,138,60)); row('grid-Medium.ttf',58,'Gear 6  Position 2/6  Best 58:91'); row('grid-Medium.ttf',34,'ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz'); y+=12
row('sans-Light.ttf',70,'Quick brown fox jumps'); row('sans-Regular.ttf',70,'Quick brown fox jumps'); row('sans-Bold.ttf',70,'Quick brown fox jumps'); row('sans-Regular.ttf',36,"ABCDEFGHIJKLMNOPQRSTUVWXYZ 0123456789 (&?!%#+=/,.:')"); row('sans-Regular.ttf',36,'abcdefghijklmnopqrstuvwxyz over the lazy dog'); row('sans-Regular.ttf',20,'Small text at 20: Loading your projects, 12 of 48 files, press Enter to start the race.')
y+=10
row('apex-Bold.ttf',60,'0 1 2 3 4 5 6 7 8 9  80 08 88'); row('sans-Bold.ttf',60,'0123456789 80 08 88 B8 B3')
im.save(o+'samples.png')
