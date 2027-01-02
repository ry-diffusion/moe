// Desenha as telas da issue em issue-pr.figcraft. No Moe:
// const AF=Object.getPrototypeOf(async()=>{}).constructor; await new AF('file','moe','$','show',await file('design/issue-pr/desenhar.js').text())(file,moe,$,show)
const ARQ='design/issue-pr/issue-pr.figcraft';
const run=async cmds=>{const r=await moe.design_run({path:ARQ,commands:cmds});const t=typeof r==='string'?r:JSON.stringify(r);const i=t.indexOf('\n[');if(i<0)throw Error(t.slice(0,1500));return JSON.parse(t.slice(i+1,t.lastIndexOf(']')+1)).map(x=>x.result)};
const batch=async c=>{const out=[];for(let i=0;i<c.length;i+=5000){const [r]=await run([{command:'command.batch',params:{commands:c.slice(i,i+5000)}}]);out.push(...(r.results??r))}return out};
const [comps]=await run([{command:'component.list'}]);
const ID=n=>{const c=comps.find(c=>c.name===n);if(c)return c.id;throw Error('sem '+n)};
const [sets]=await run([{command:'node.find',params:{type:'component',limit:10000,root:comps.find(c=>c.name==='Botão').id}}]);
const variantes={};for(const s of ['Botão','Etiqueta','Aba']){const [g]=await run([{command:'node.get',params:{id:ID(s),depth:1}}]);for(const c of g.children)variantes[s+' / '+c.name]=c.id;}
const [vl]=await run([{command:'variable.list'}]);
const col=n=>vl.collections.find(c=>c.name===n).id;
const valor=v=>Object.values(v.values)[0].value;
const ESP={0:'kit/0',2:'SEGMENT_GAP',4:'SP_1',6:'kit/6',10:'SP_2',14:'SP_3',19:'SP_4',29:'SP_5',38:'SP_6'};
const num=n=>{const v=vl.variables.find(x=>x.name===n);if(!v)throw Error('var '+n);return valor(v)};

// ---- peças ----
const F=(o,...c)=>({k:'f',dir:'v',gap:0,pad:0,...o,c:c.flat().filter(Boolean)});
const H=(o,...c)=>F({dir:'h',cross:'center',...o},...c);
const T=(s,est='ui',cor='text',o={})=>({k:'t',s,est,cor,...o});
const W=(s,est='ui',cor='text',o={})=>T(s,est,cor,{fill:true,...o});
const B=(s,tipo='tonal',alt='38.4',o={})=>({k:'i',comp:'Botão / Tipo='+tipo+', Altura='+alt+', Ícone=não, Estado='+(o.off?'desligado':'normal'),s});
const E=(s,tom)=>({k:'i',comp:'Etiqueta / Tom='+tom+', Ícone=não',s});
const A=(s,on)=>({k:'i',comp:'Aba / Estado='+(on?'escolhida':'normal')+', Altura=33.6',s});
const I=(nome,t=16,cor='muted')=>({k:'i',comp:'Ícone/'+nome,t,cor});
const grow=()=>F({name:'espaço',fill:true,h:1});
const card=(o,...c)=>F({bg:'m3/container',rad:'RAD_MD',pad:[14,19],gap:6,fill:true,...o},...c);
const seg=(...c)=>F({gap:2,fill:true,rad:'RAD_MD',clip:true},...c);
const item=(o,...c)=>H({bg:'m3/container',rad:'RAD_XS',pad:[4,14],gap:10,fill:true,...o},...c);

// ---- topo ----
function topo(mob,estado,tom,frase,vez,aba){
  return [
    mob? H({gap:10,fill:true},I('caret-left',20,'text'),T('LOJ-42','ui_semibold','muted'),grow(),I('dots-three',20))
      : H({gap:10,fill:true},H({bg:'m3/container',rad:'redondo',pad:[6,14],gap:10},T('Loja  /  Issues  /','small','muted'),T('LOJ-42','small_semibold')),grow(),I('x',20)),
    W('Cupom de frete grátis no carrinho',mob?'heading_2':'heading_1'),
    mob? F({gap:4,fill:true},H({gap:10,fill:true},E(estado,tom),T(vez,'small_semibold','muted')),W(frase,'ui_semibold'))
      : H({gap:10,fill:true},E(estado,tom),W(frase,'ui_semibold'),T(vez,'small_semibold','muted')),
    H({gap:4,bg:'m3/container',rad:'redondo',pad:[4,4]},A('Conversa',aba===0),A('Código',aba===1),A('Revisão',aba===2)),
  ];
}
const fala=(quem,quando,texto,extra,o={})=>card(o,H({gap:10,fill:true},T(quem,'small_semibold'),T(quando,'small','muted'),extra),W(texto,'ui'));

// ---- conversa ----
const conversa=mob=>[
  ...topo(mob,'Verificando','trabalhando','Wren está arrumando 2 de 5 comentários.','Vez de Wren',0),
  F({name:'espaço',gap:mob?10:14,fill:true,clip:true},
  card({},T('O que foi pedido','small_semibold','muted'),W('Frete grátis com o cupom FRETE em compras acima de R$ 150. Não soma com outro cupom.')),
  fala('Lia','há 3 h','Vale só para entrega comum. A expressa continua paga.'),
  card({},H({gap:10,fill:true},T('Rodada 1','small_semibold'),T('há 40 min','small','muted')),
    W(mob?'Commit a1f3c9e · 12 testes passaram':'Commit a1f3c9e  ·  12 testes passaram','small','muted'),
    W('Noa pediu mudança: o cupom vale até com o carrinho vazio.','ui_semibold')),
  fala('Wren','há 20 min','O carrinho vazio não recebe mais o cupom.',E('Arrumei · 7be02d1','certo')),
  fala('Wren','há 18 min','O valor mínimo já é conferido no pagamento. Repetir aqui daria dois avisos.',E('Discordo','espera você'))),
  H({bg:'m3/container',rad:'redondo',pad:[10,10,10,19],gap:10,fill:true},W('Escreva um comentário','ui','muted'),B('Comentar','cheio')),
];

// ---- revisão ----
const quem=(n,papel,v,tom,nota,mob)=>item({},T(n,'small_semibold'),mob?null:T(papel,'small','muted'),W(nota,'small','muted'),E(v,tom));
const teste=(ok,nome,tempo,msg,mob)=>item({},F({gap:2,fill:true},H({gap:10,fill:true},T(ok?'Passou':'Falhou','small_semibold',ok?'green':'red'),W(nome,'small'),T(tempo,'small','muted')),msg?W(msg,'mono_small','red'):null,ok||!mob?null:B('Rodar de novo','tonal','30')),ok||mob?null:B('Rodar de novo','tonal','30'));
const falta=(ok,nome,que,mob)=>item({},T(ok?'Pronto':'Falta','small_semibold',ok?'green':'amber',{w:48}),T(nome,'small_semibold','text',{w:mob?108:168}),W(que,'small','muted'));
const revisores=mob=>seg(
  quem('Noa','revisor','Pediu mudança','espera você','2 comentários',mob),
  quem('Duda','conselho','Recusou','erro','aceita cupom vencido',mob),
  quem('Bento','conselho','Aprovou','certo','',mob),
  quem('Iris','conselho','Revisando','trabalhando','há 4 min',mob),
  quem('Caio','adversário','Falhou','neutro','parou sem responder',mob));
const testes=mob=>seg(
  teste(false,'Carrinho vazio não ganha cupom','1,2 s','esperava R$ 0,00, veio R$ 15,00',mob),
  teste(true,'Frete é somado depois do cupom','0,4 s',null,mob),
  teste(true,'Resumo mostra o desconto','0,8 s',null,mob));
const rodadas=()=>F({gap:6,fill:true},
  H({gap:10,fill:true,pad:[0,14]},I('caret-right',14),T('Rodada 1','small_semibold','muted'),W('Noa pediu mudança · há 40 min','small','muted')),
  H({gap:10,fill:true,pad:[0,14]},I('caret-down',14,'text'),T('Rodada 2, a de agora','small_semibold'),W('commit 7be02d1','small','muted')));

const revisaoFalta=mob=>mob?[
  ...topo(mob,'Verificando','trabalhando','Wren está arrumando 2 de 5 comentários.','Vez de Wren',2),
  rodadas(),revisores(true),testes(true),
]:[
  ...topo(mob,'Verificando','trabalhando','Wren está arrumando 2 de 5 comentários.','Vez de Wren',2),
  rodadas(),revisores(false),testes(false),
  card({gap:6,pad:0,bg:null,rad:null},T('Para integrar faltam 4 coisas','ui_bold'),
    seg(falta(false,'Testes','1 falhou. Wren arruma.'),
      falta(false,'Revisões','Noa e Duda não aprovaram. Esperar Iris.'),
      falta(false,'Comentários','2 abertos. Wren responde.'),
      falta(true,'Conflito com a base','Não há.'),
      falta(false,'Leitura do orquestrador','Mexe em pagamento. Falta ele ler.'),
      falta(true,'Impacto','Relatório deste commit está feito.')),
    H({gap:14,fill:true},B('Integrar','cheio','38.4',{off:true}),W('Desligado: o teste que falhou vem primeiro. É a vez de Wren.','small','muted'))),
];

const revisaoPronta=()=>[
  ...topo(false,'Pronta','certo','Tudo certo. Só falta você integrar.','Sua vez',2),
  H({gap:10,fill:true,pad:[0,14]},I('caret-down',14,'text'),T('Rodada 3, a de agora','small_semibold'),W('commit c52a8f0 · 13 testes passaram','small','muted')),
  seg(quem('Noa','revisor','Aprovou','certo',''),quem('Bento','conselho','Aprovou','certo','')),
  card({gap:6,pad:0,bg:null,rad:null},T('Pronta para integrar','ui_bold','green'),
    seg(falta(true,'Testes','13 passaram.'),falta(true,'Revisões','Noa e Bento aprovaram.'),falta(true,'Comentários','5 fechados.'),
      falta(true,'Conflito com a base','Não há.'),falta(true,'Leitura do orquestrador','Leu a mudança de pagamento.'),falta(true,'Impacto','Relatório deste commit está feito.')),
    H({gap:14,fill:true},B('Integrar','cheio'),W('Junta a mudança na base, roda todos os testes nela e publica na próxima versão.','small','muted'))),
  card({gap:10},T('Sua opinião','small_semibold'),
    H({gap:10},B('Aprovar','tonal','30'),B('Pedir mudança','tonal','30'),B('Recusar','texto','30')),
    W('Você pode passar por cima do revisor. Aprovar aceita como está e fecha os comentários. Recusar devolve a issue para rascunho.','small','muted')),
];

const integrada=()=>[
  ...topo(false,'Feita','certo','Entrou na loja. Não falta nada.','Ninguém precisa agir',2),
  card({gap:10,pad:[19,19]},T('Integrada hoje às 14:32','heading_2','green'),
    seg(item({bg:'m3/container_high'},T('Versão','small','muted',{w:96}),W('3.8.0','ui_semibold')),
      item({bg:'m3/container_high'},T('Commit','small','muted',{w:96}),W('9d4e2aa','mono')),
      item({bg:'m3/container_high'},T('Quem integrou','small','muted',{w:96}),W('Você','ui_semibold'))),
    H({gap:14,fill:true},B('Desfazer','tonal','44'),W('Tira a mudança da base com um novo commit. A issue volta a ficar aberta.','small','muted'))),
  T('Como chegou aqui','small_semibold','muted'),
  seg(item({},T('Rodada 1','small_semibold'),W('Noa pediu mudança','small','muted'),T('13:05','small','muted')),
    item({},T('Rodada 2','small_semibold'),W('Um teste falhou','small','muted'),T('13:41','small','muted')),
    item({},T('Rodada 3','small_semibold'),W('Noa e Bento aprovaram','small','muted'),T('14:20','small','muted'))),
];

const linha=(n,s,tipo,extra)=>H({gap:10,fill:true,pad:[2,14],h:28,bg:tipo==='+'?'tint/green':tipo==='-'?'tint/red':tipo==='hover'?'hover':null},
  T(String(n),'mono_small','muted',{w:24}),T(tipo==='+'?'+':tipo==='-'?'−':' ','mono_small',tipo==='+'?'green':tipo==='-'?'red':'muted',{w:10}),W(s,'mono_small'),extra);
const nota=(...c)=>F({pad:[10,14,10,38],fill:true},card({bg:'m3/container_high',gap:10,pad:[10,14]},...c));
const codigo=()=>[
  ...topo(false,'Verificando','trabalhando','Wren está arrumando 2 de 5 comentários.','Vez de Wren',1),
  H({gap:10,fill:true},I('file-text',16),T('carrinho/cupom.ts','small_semibold'),W('+7  −2','small','muted')),
  F({bg:'m3/container_low',rad:'RAD_MD',pad:[10,0],fill:true,clip:true},
    linha(11,'export function aplicaCupom(carrinho, cupom) {',' '),
    linha(12,'  if (cupom.codigo !== "FRETE") return carrinho',' '),
    linha(13,'  const total = soma(carrinho.itens)','-'),
    linha(13,'  const total = soma(carrinho.itens) + carrinho.frete','+'),
    linha(14,'  if (total < 150) return carrinho','+'),
    nota(H({gap:10,fill:true},T('Noa','small_semibold'),T('revisor · há 12 min','small','muted'),grow(),E('Aberto','espera você')),
      W('O mínimo é sobre os produtos. Somando o frete, R$ 140 já ganha o cupom.'),
      F({gap:2,fill:true,pad:[0,0,0,14]},T('Wren · há 2 min','small_semibold'),W('Certo. Estou tirando o frete da conta.'))),
    linha(15,'  if (carrinho.entrega === "expressa") return carrinho','+'),
    linha(16,'  return { ...carrinho, frete: 0 }','hover',B('Comentar','tonal','30')),
    linha(17,'}',' ')),
  H({bg:'m3/container',rad:'redondo',pad:[10,19],gap:10,fill:true},I('caret-right',14),T('Noa comentou na linha 9','small_semibold'),W('“Falta conferir carrinho vazio.”','small','muted'),E('Esta linha mudou','neutro')),
];

// ---- desenhar ----
const TELAS=[['1-conversa',conversa(false)],['2-revisao-falta',revisaoFalta(false)],['3-revisao-pronta',revisaoPronta()],['4-integrada',integrada()],['5-codigo',codigo()],
  ['1-conversa-celular',conversa(true),1],['2-revisao-falta-celular',revisaoFalta(true),1]];
const cmds=[],binds=[],textos=[];let n=0;
const pads=p=>{p=[].concat(p);return [p[0],p[1]??p[0],p[2]??p[0],p[3]??p[1]??p[0]]};
function emite(s,parent,horizontal){
  const as='n'+(n++),par={parent:{$ref:parent}};
  if(s.k==='t'){
    cmds.push({command:'node.create',as,params:{type:'text',...par,characters:s.s,name:s.s.slice(0,30),select:false,props:{textAutoResize:s.fill||s.w?'height':'widthAndHeight',...(s.w?{width:s.w}:{})}}});
    cmds.push({command:'style.apply',params:{ids:[{$ref:as}],style:'letra/'+s.est}});
    cmds.push({command:'node.set',params:{ids:[{$ref:as}],fill:{$var:s.cor},...(s.fill?{sizingH:'fill'}:{})}});
  }else if(s.k==='i'){
    const icone=s.comp.startsWith('Ícone/');
    const id=icone?ID(s.comp):variantes[s.comp];if(!id)throw Error('sem '+s.comp);
    cmds.push({command:'instance.create',as,params:{component:id,...par}});
    if(icone)cmds.push({command:'node.set',params:{ids:[{$ref:as}],width:s.t,height:s.t}});
    textos.push({as,s,icone});
  }else{
    const p=pads(s.pad),h=s.dir==='h';
    cmds.push({command:'node.create',as,params:{type:'frame',name:s.name||(h?'linha':'coluna'),...par,width:s.wd||10,height:s.h||10,select:false,props:{fill:s.bg?{$var:s.bg}:null,clip:!!s.clip,layout:h?'horizontal':'vertical',gap:num(ESP[s.gap]),paddingTop:num(ESP[p[0]]),paddingRight:num(ESP[p[1]]),paddingBottom:num(ESP[p[2]]),paddingLeft:num(ESP[p[3]]),crossAlign:s.cross||'min',sizingH:s.fill?'fill':'hug',sizingV:s.h?'fixed':'hug',...(s.rad?{cornerRadius:num(s.rad)}:{})}}});
    binds.push([as,'gap',ESP[s.gap]],[as,'paddingTop',ESP[p[0]]],[as,'paddingRight',ESP[p[1]]],[as,'paddingBottom',ESP[p[2]]],[as,'paddingLeft',ESP[p[3]]]);if(s.rad)binds.push([as,'cornerRadius',s.rad]);
    for(const c of s.c)emite(c,as,h);
    // o "espaço" que empurra o resto para o fim de uma coluna
    if(s.name==='espaço'&&!horizontal)cmds.push({command:'node.set',params:{ids:[{$ref:as}],sizingV:'fill'}});
  }
}
const [pgs]=await run([{command:'page.list'}]);
for(const p of pgs)if(p.name==='Telas no Mac'||p.name==='Issue'){await run([{command:'page.select',params:{id:pgs[0].id}},{command:'page.delete',params:{id:p.id}}])}
const [pg]=await run([{command:'page.add',params:{name:'Issue'}}]);
await run([{command:'page.select',params:{id:pg.id}}]);
let x=0;const raizes=[];
for(const [nome,filhos,mob] of TELAS){
  const as='r'+raizes.length,w=mob?390:900,h=mob?844:900,pad=mob?14:19,gap=10;
  cmds.push({command:'node.create',as,params:{type:'frame',name:nome,x,y:0,width:w,height:h,select:false,props:{fill:{$var:'content'},clip:true,layout:'vertical',gap:num(ESP[gap]),padding:num(ESP[pad]),sizingH:'fixed',sizingV:'fixed'}}});
  binds.push([as,'gap',ESP[gap]],...['Top','Right','Bottom','Left'].map(l=>[as,'padding'+l,ESP[pad]]));
  raizes.push({as,nome,i:cmds.length-1});x+=w+80;
  for(const c of filhos)emite(c,as,false);
  // celular: o botão de integrar fica preso embaixo, com o motivo
  if(nome==='2-revisao-falta-celular'){emite(grow(),as);emite(card({bg:'m3/container',gap:10,pad:[10,14]},
    T('Para integrar faltam 4 coisas','ui_bold'),W('Testes, revisões, comentários e leitura do orquestrador. Sem conflito; impacto pronto.','small','muted'),
    H({gap:14,fill:true},B('Integrar','cheio','38.4',{off:true}),W('Vez de Wren: arrumar o teste.','small','muted'))),as);}
}
for(const [as,field,variable] of binds)cmds.push({command:'variable.bind',params:{ids:[{$ref:as}],field,variable}});
const res=await batch(cmds);
const idDe={};cmds.forEach((c,i)=>{if(c.as)idDe[c.as]=res[i]?.id??res[i]?.ids?.[0]});
// o texto de cada peça e a cor de cada ícone
const com=textos.filter(t=>!t.icone);
const infos=await run(com.map(t=>({command:'node.get',params:{id:idDe[t.as],depth:1}})));
const segundo=com.map((t,i)=>({command:'node.set',params:{ids:[infos[i].children[0].id],characters:t.s.s}}));
const ic=textos.filter(t=>t.icone);
const infos2=await run(ic.map(t=>({command:'node.get',params:{id:idDe[t.as],depth:1}})));
ic.forEach((t,i)=>segundo.push({command:'node.set',params:{ids:[infos2[i].children[0].id],fill:{$var:t.s.cor}}}));
await batch(segundo);
await moe.design_save({path:ARQ});
const saidas=[];
const fotos=async(nome,sufixo)=>{const out='design/issue-pr/'+nome+sufixo+'.png';await $`/Applications/FigCraft.app/Contents/MacOS/figcraft-cli export ${ARQ} --page Issue --node ${nome} --scale 2 --out ${out}`;saidas.push(out)};
for(const r of raizes)await fotos(r.nome,'-escuro');
const claros=raizes.filter(r=>r.nome.startsWith('2-'));
await run(claros.map(r=>({command:'variable.setMode',params:{ids:[idDe[r.as]],collection:'Cores',mode:'Claro'}})));
await moe.design_save({path:ARQ});
for(const r of claros)await fotos(r.nome,'-claro');
await run(claros.map(r=>({command:'variable.setMode',params:{ids:[idDe[r.as]],collection:'Cores',mode:null}})));
await moe.design_save({path:ARQ});
return saidas;
