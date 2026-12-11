import re,sys
src=open('tmpw/host_door_orig.rs').read().split('\n')
out=[];i=0;flag=[]
sig=re.compile(r'^    pub\(crate\) fn (door_\w+)(<[^>]*>)?\((&self|&mut self)(.*)$')
while i<len(src):
    line=src[i]
    m=sig.match(line)
    if not m:
        out.append(line);i+=1;continue
    name,gen,recv,rest=m.groups()
    # collect signature until line ending with '{'
    sigl=[line]
    j=i
    while not sigl[-1].rstrip().endswith('{'):
        j+=1;sigl.append(src[j])
    # body until line == '    }'
    k=j+1;body=[]
    while src[k]!='    }':
        body.append(src[k]);k+=1
    btxt='\n'.join(body)
    manual = gen or ('self.' in btxt.replace('self.host','')) or 'self.host' not in btxt
    if manual or name in MANUAL if False else manual:
        flag.append(name)
        out.extend(sigl);out.extend(body);out.append('    }')
        i=k+1;continue
    new=btxt.replace('self.host','host')
    kind='hcall' if recv=='&mut self' else 'hread'
    out.extend(sigl)
    out.append(f'        self.{kind}("{name}", move |host| {{')
    out.extend(['    '+b if b.strip() else b for b in body] if False else [b.replace('self.host','host') for b in body])
    out.append('        })')
    out.append('    }')
    i=k+1
open('crates/moe/src/app/host_door.rs','w').write('\n'.join(out))
print('manual:',flag)
