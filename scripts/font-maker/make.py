"""Bhippi's own fonts (docs/ui-fixes-plan.md U56): one skeleton of strokes for each
letter, and pens (width, corners, slant, cuts) that turn it into families.
Needs: pip install --target scripts/font-maker/lib fonttools shapely
Run:   python scripts/font-maker/samples.py  (writes .ttf files and samples.png beside it)
"""
import sys,os,math; H0=os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0,H0+'/lib')
from shapely.geometry import LineString,Polygon,box,Point
from shapely.ops import unary_union
from shapely import affinity
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
# a stroke: "x,y x,y* ..." ; * = a corner the pen may round or cut. x in 0..1 of the letter's width.
# y names: b baseline, t cap top, x x-height, m middle, d descender, or a number (share of the cap height)
G={}
def g(ch,w,*s): G[ch]=(w,s)
g('A',.62,'0,b .5,t 1,b','.17,.3 .83,.3'); g('B',.56,'0,b 0,t .92,t* .92,.53* 0,.53','.5,.53 1,.53* 1,b* 0,b'); g('C',.56,'1,.74 1,t* 0,t* 0,b* 1,b* 1,.26')
g('D',.58,'0,b 0,t 1,t* 1,b* 0,b 0,.1'); g('E',.5,'1,t 0,t 0,b 1,b','0,m .85,m'); g('F',.5,'1,t 0,t 0,b','0,m .85,m'); g('G',.58,'1,.76 1,t* 0,t* 0,b* 1,b* 1,m .55,m')
g('H',.58,'0,b 0,t','1,b 1,t','0,m 1,m'); g('I',.1,'0,b 0,t'); g('J',.48,'1,t 1,b* 0,b* 0,.28'); g('K',.56,'0,b 0,t','1,t .1,m 1,b'); g('L',.48,'0,t 0,b 1,b')
g('M',.74,'0,b 0,t','1,b 1,t','0,t .5,.22 1,t'); g('N',.6,'0,b 0,t','1,b 1,t','0,t 1,b'); g('O',.58,'.5,t 1,t* 1,b* 0,b* 0,t* .5,t'); g('P',.54,'0,b 0,t 1,t* 1,.42* 0,.42')
g('Q',.58,'.5,t 1,t* 1,b* 0,b* 0,t* .5,t','.62,.27 1.02,-.02'); g('R',.56,'0,b 0,t 1,t* 1,.42* 0,.42','.5,.42 1,b'); g('S',.54,'1,.76 1,t* 0,t* 0,m* 1,m* 1,b* 0,b* 0,.24')
g('T',.56,'0,t 1,t','.5,t .5,b'); g('U',.58,'0,t 0,b* 1,b* 1,t'); g('V',.6,'0,t .5,b 1,t'); g('W',.86,'0,t .25,b .5,.8 .75,b 1,t'); g('X',.58,'0,t 1,b','1,t 0,b'); g('Y',.58,'0,t .5,.4 1,t','.5,.42 .5,b'); g('Z',.54,'0,t 1,t 0,b 1,b')
g('a',.46,'.08,x .5,x 1,x* 1,b','1,.42 .3,.42 0,.42* 0,b* .3,b 1,b'); g('b',.48,'0,t 0,b 1,b* 1,x* 0,x'); g('c',.44,'1,.52 1,x* 0,x* 0,b* 1,b* 1,.2'); g('d',.48,'1,t 1,b 0,b* 0,x* 1,x')
g('e',.48,'0,.36 1,.36 1,x* 0,x* 0,b* 1,b* 1,.15'); g('f',.32,'.4,b .4,t* 1,t','0,x .95,x'); g('g',.48,'1,x 0,x* 0,b* 1,b','1,x 1,d* .1,d'); g('h',.48,'0,b 0,t','0,x 1,x* 1,b'); g('i',.1,'0,b 0,x','0,.93 0,t'); g('j',.24,'1,x 1,d* 0,d','1,.93 1,t')
g('k',.46,'0,b 0,t','1,x .1,.36 1,b'); g('l',.2,'0,t 0,b* 1,b'); g('m',.76,'0,b 0,x .5,x* .5,b','.4,x 1,x* 1,b'); g('n',.48,'0,b 0,x 1,x* 1,b'); g('o',.48,'.5,x 1,x* 1,b* 0,b* 0,x* .5,x'); g('p',.48,'0,d 0,x 1,x* 1,b* 0,b'); g('q',.48,'1,d 1,x 0,x* 0,b* 1,b')
g('r',.32,'0,b 0,x 1,x'); g('s',.44,'1,.55 1,x* 0,x* 0,.36* 1,.36* 1,b* 0,b* 0,.17'); g('t',.34,'.3,.92 .3,b* 1,b','0,x 1,x'); g('u',.48,'0,x 0,b* 1,b','1,x 1,b'); g('v',.48,'0,x .5,b 1,x'); g('w',.7,'0,x .25,b .5,.6 .75,b 1,x'); g('x',.46,'0,x 1,b','1,x 0,b'); g('y',.48,'0,x 0,b* 1,b','1,x 1,d* .1,d'); g('z',.44,'0,x 1,x 0,b 1,b')
g('0',.56,'.5,t 1,t* 1,b* 0,b* 0,t* .5,t','.5,.42 .5,.58'); g('1',.3,'0,.8 .7,t 1,t 1,b'); g('2',.54,'0,.76 0,t* 1,t* 1,m* 0,m* 0,b 1,b'); g('3',.54,'0,t .93,t* .93,.53* .25,.53','.5,.53 1,.53* 1,b* 0,b'); g('4',.56,'.55,t 0,.26 1,.26','.76,.55 .76,b'); g('5',.54,'1,t 0,t 0,m 1,m* 1,b* 0,b'); g('6',.56,'.95,t 0,t* 0,b* 1,b* 1,m* 0,m'); g('7',.52,'0,t 1,t .35,b'); g('8',.56,'.5,t .93,t* .93,.53* .07,.53* .07,t* .5,t','.5,.53 1,.53* 1,b* 0,b* 0,.53* .5,.53'); g('9',.56,'.05,b 1,b* 1,t* 0,t* 0,m* 1,m')
g('.',.1,'0,b 0,.02'); g(',',.1,'0,.03 -.4,-.12'); g(':',.1,'0,b 0,.02','0,.5 0,.52'); g('-',.34,'0,m 1,m'); g('/',.44,'0,b 1,t'); g('!',.1,'0,.3 0,t','0,b 0,.02'); g('?',.5,'0,.76 0,t* 1,t* 1,m* .5,m* .5,.28','.5,b .5,.02'); g("'",.1,'0,.78 0,t'); g('%',.8,'.12,b .88,t','0,.68 .24,.68 .24,t 0,t 0,.68','.76,b 1,b 1,.32 .76,.32 .76,b'); g('+',.44,'0,m 1,m','.5,.27 .5,.73'); g('(',.24,'1,t 0,t* 0,b* 1,b'); g(')',.24,'0,t 1,t* 1,b* 0,b'); g('#',.62,'.3,b .3,t','.7,b .7,t','0,.32 1,.32','0,.68 1,.68'); g('&',.62,'1,.42 1,b* 0,b* 0,m* .85,m','.12,m .12,t* .75,t* .75,.72'); g('=',.44,'0,.36 1,.36','0,.62 1,.62'); g('_',.5,'0,-.1 1,-.1')
def build(name,style,out,s=90,H=700,XH=500,D=190,wide=1.0,corner='round',R=.5,slant=0,side=55,caps=False,cut=0,fam=None,weight=400):
    fam=fam or name
    def Y(v):
        return {'b':s/2,'t':H-s/2,'x':XH-s/2,'m':H/2,'d':-D+s/2}.get(v) if v in 'btxmd' else float(v)*H
    def shape(ch):
        w,ss=G[ch]; inner=max(0,w*1000*wide-s*.35) if w>.12 else 0; parts=[]
        for st in ss:
            P=[]
            for t in st.split():
                c=t.endswith('*'); a,b=t.rstrip('*').split(','); P.append([s/2+float(a)*inner,Y(b),c])
            closed=P[0][:2]==P[-1][:2]
            if closed is False:
                for i,j in((0,1),(-1,-2)):
                    dx,dy=P[i][0]-P[j][0],P[i][1]-P[j][1]; L=math.hypot(dx,dy) or 1; diag=abs(dx)>1 and abs(dy)>1; edge=abs(P[i][1]-Y('b'))<1 or abs(P[i][1]-Y('t'))<1 or abs(P[i][1]-Y('x'))<1; e=(s*1.2 if edge else 0) if diag and ch not in ',2' else s/2
                    if diag and ch in 'KRQYk' and i==0 and P[0][0]>s: pass
                    P[i][0]+=dx/L*e; P[i][1]+=dy/L*e
            pts=[]
            for i,(x,y,c) in enumerate(P):
                if not c or i in(0,len(P)-1): pts.append((x,y)); continue
                a,b=P[i-1],P[i+1]; la=math.hypot(a[0]-x,a[1]-y); lb=math.hypot(b[0]-x,b[1]-y); r=min(R*inner,la*(.5 if a[2] else .98),lb*(.5 if b[2] else .98),R*(XH if ch.islower() else H)*.62)
                p=(x+(a[0]-x)/la*r,y+(a[1]-y)/la*r); q=(x+(b[0]-x)/lb*r,y+(b[1]-y)/lb*r)
                if corner=='cut': pts+=[p,q]
                elif corner=='square': pts.append((x,y))
                else:
                    k=.5523+.06
                    c1=(p[0]+(x-p[0])*k,p[1]+(y-p[1])*k); c2=(q[0]+(x-q[0])*k,q[1]+(y-q[1])*k)
                    pts+=[tuple((1-t)**3*p[n]+3*(1-t)**2*t*c1[n]+3*(1-t)*t*t*c2[n]+t**3*q[n] for n in(0,1)) for t in [i/14 for i in range(15)]]
            clean=[pts[0]]+[b for a,b in zip(pts,pts[1:]) if math.dist(a,b)>.01]
            parts.append(LineString(clean).buffer(s/2,cap_style='flat',join_style='mitre',mitre_limit=5))
        sh=unary_union(parts); lo=-D if any('d' in x.split(',')[1][:1] for q in ss for x in q.split()) else (-D if ch in ',_Q' else 0)
        top=XH if ch in 'acegmnopqrsuvwxyz' else H
        sh=sh.intersection(box(0 if ch in 'NMKRk' else -500,lo,inner+s if ch in 'NMZz127' else 3000,top))
        if cut and ch not in ".,:'!-_/I1il":  # a racing slit through the letter
            y=H*.36; sh=sh.difference(LineString([(-200,y),(3000,y+cut*0)]).buffer(cut/2,cap_style='flat'))
        adv=inner+s+2*side
        if w<=.12: adv=s+2*side
        sh=affinity.translate(sh,side,0)
        if slant: sh=affinity.affine_transform(sh,[1,math.tan(math.radians(slant)),0,1,-math.tan(math.radians(slant))*H*.3,0])
        return sh.simplify(.6),round(adv)
    names={}; gl={}; mt={}
    def pen_of(sh):
        pen=TTGlyphPen(None); ps=[sh] if isinstance(sh,Polygon) else [p for p in getattr(sh,'geoms',[]) if isinstance(p,Polygon)]
        for p in ps:
            for ring,cw in[(p.exterior,True)]+[(i,False) for i in p.interiors]:
                c=list(ring.coords)[:-1]
                if ring.is_ccw==cw: c=c[::-1]
                c=[(round(x),round(y)) for x,y in c]; pen.moveTo(c[0]); [pen.lineTo(q) for q in c[1:]]; pen.closePath()
        return pen.glyph()
    e=TTGlyphPen(None); e.moveTo((50,0));e.lineTo((50,700));e.lineTo((450,700));e.lineTo((450,0));e.closePath(); gl['.notdef']=e.glyph(); mt['.notdef']=(500,50)
    gl['space']=TTGlyphPen(None).glyph(); mt['space']=(260,0); names[32]='space'
    for ch in G:
        src=ch.upper() if caps and ch.islower() else ch
        sh,adv=shape(src); n='u%04X'%ord(ch); names[ord(ch)]=n; gl[n]=pen_of(sh); mt[n]=(adv,0)
    save(fam,style,weight,out,names,gl,mt,H,D)
def save(fam,style,weight,out,names,gl,mt,H=700,D=190):
    fb=FontBuilder(1000,isTTF=True); fb.setupGlyphOrder(list(gl)); fb.setupCharacterMap(names); fb.setupGlyf(gl)
    fb.setupHorizontalMetrics({k:(a,fb.font['glyf'][k].xMin if getattr(fb.font['glyf'][k],'numberOfContours',0) else 0) for k,(a,_) in mt.items()})
    fb.setupHorizontalHeader(ascent=H+180,descent=-(D+40)); fb.setupNameTable({'familyName':fam,'styleName':style,'fullName':fam+' '+style,'psName':(fam+'-'+style).replace(' ',''),'version':'0.1','copyright':'Bhippi OS'})
    fb.setupOS2(sTypoAscender=H+180,sTypoDescender=-(D+40),usWinAscent=H+200,usWinDescent=D+60,usWeightClass=weight,sCapHeight=H,sxHeight=500); fb.setupPost(); fb.save(out)
