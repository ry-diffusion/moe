import re,sys,glob
files=glob.glob('crates/moe/src/app/characterization/*.rs')+['crates/moe/src/app/write.rs','crates/moe/src/app/read.rs']
pat=re.compile(r'\b(m|me)\.host\.')
def scan_end(s,i):
    d=0
    while i<len(s):
        c=s[i]
        if c in '([{': d+=1
        elif c in ')]}':
            if d==0: return i
            d-=1
        elif c in ';,' and d==0: return i
        elif c=='"':
            i+=1
            while s[i]!='"':
                if s[i]=='\\': i+=1
                i+=1
        i+=1
    return i
for f in files:
    s=open(f).read();o=s;pos=0;out=[]
    while True:
        m=pat.search(s,pos)
        if not m: out.append(s[pos:]);break
        var=m.group(1)
        end=scan_end(s,m.end())
        chain=s[m.end():end]
        out.append(s[pos:m.start()])
        out.append(f'{var}.with_host(|h| h.{chain})')
        pos=end
    n=''.join(out)
    if n!=o:
        open(f,'w').write(n);print(f)
