// Desenha as telas de "mover uma conversa" em mudar-maquina.figcraft, com as variáveis e peças de ../moe.figcraft.
// Num script do Moe:
// const AF=Object.getPrototypeOf(async()=>{}).constructor; await new AF('file','moe','$',await file('design/mudar-maquina/desenhar.js').text())(file,moe,$)
const DIR='design/mudar-maquina/', ARQ=DIR+'mudar-maquina.figcraft', PAG='Mudar de máquina';
const CLI='/Applications/FigCraft.app/Contents/MacOS/figcraft-cli';
if(!await file(ARQ).exists()){await $`mkdir -p ${DIR}`;await $`cp design/moe.figcraft ${ARQ}`}
const run=async cmds=>{const r=await moe.design_run({path:ARQ,commands:cmds});const t=typeof r==='string'?r:JSON.stringify(r);const i=t.indexOf('\n[');if(i<0)throw Error(t.slice(0,1500));return JSON.parse(t.slice(i+1,t.lastIndexOf(']')+1)).map(x=>x.result)};
const batch=async c=>{const out=[];for(let i=0;i<c.length;i+=5000){const [r]=await run([{command:'command.batch',params:{commands:c.slice(i,i+5000)}}]);out.push(...(r.results??r))}return out};
const [comps]=await run([{command:'component.list'}]);
const ID=n=>{const c=comps.find(c=>c.name===n);if(c)return c.id;throw Error('sem '+n)};
const variantes={};for(const s of ['Botão','Botão de ícone']){const [g]=await run([{command:'node.get',params:{id:ID(s),depth:1}}]);for(const c of g.children)variantes[s+' / '+c.name]=c.id}
const [vl]=await run([{command:'variable.list'}]);
const num=n=>{const v=vl.variables.find(x=>x.name===n);if(!v)throw Error('var '+n);return Object.values(v.values)[0].value};
const ESP={0:'kit/0',2:'SEGMENT_GAP',4:'SP_1',6:'kit/6',8:'SHEET_GAP',10:'SP_2',14:'SP_3',19:'SP_4',29:'SP_5',38:'SP_6'};

// ---- peças ----
const F=(o,...c)=>({k:'f',dir:'v',gap:0,pad:0,...o,c:c.flat().filter(Boolean)});
const H=(o,...c)=>F({dir:'h',cross:'center',...o},...c);
const T=(s,est='ui',cor='text',o={})=>({k:'t',s,est,cor,...o});
const W=(s,est='ui',cor='text',o={})=>T(s,est,cor,{fill:true,...o});
const B=(s,tipo='cheio',alt='38.4',o={})=>({k:'i',comp:'Botão / Tipo='+tipo+', Altura='+alt+', Ícone=não, Estado='+(o.off?'desligado':'normal'),s,...o});
const BI=(icone,t='33.6')=>({k:'i',comp:'Botão de ícone / Tipo=sem fundo, Tamanho='+t+', Estado=normal',icone});
const I=(nome,cor='muted',t='IC_SM')=>({k:'i',comp:'Ícone/'+nome,t,cor});
const grow=()=>F({name:'espaço',fill:true,h:'kit/1'});
const alto=()=>F({name:'espaço',fill:true,alto:true});
const DOT=(cor)=>F({wd:'DOT_ROW',h:'DOT_ROW',bg:cor,rad:'redondo'});

// ---- a janela atrás ----
const ladrilho=(l,cor)=>H({wd:'GCOL_TILE',h:'GCOL_TILE',rad:'RAD_BASE',bg:cor,main:'center'},T(l,'ui_bold','branco'));
const linhaConv=(nome,o={})=>H({fill:true,h:'ROW_LIST',rad:'redondo',pad:[0,10],gap:10,bg:o.on?'m3/container_highest':null,op:o.op},
  I('agente-claude','agente'),W(nome,'ui',o.on?'text':'muted'),o.aviso?T(o.aviso,'small',o.cor||'muted'):null);
const lateral=(L)=>[
  F({wd:'GCOL_W',alto:true,gap:10,pad:[10,0],cross:'center'},BI('house'),ladrilho('L','inicial/1'),ladrilho('P','inicial/4'),BI('plus')),
  F({wd:'SIDEBAR_W',alto:true,gap:2,pad:[10,10]},
    H({fill:true,h:'ROW_MAIN',rad:'redondo',bg:'m3/container',pad:[0,14],gap:10},I('magnifying-glass','muted','IC_MD'),W('Buscar','ui','muted'),T('⌘K','small','muted')),
    H({fill:true,h:'ROW_LIST',pad:[0,10],gap:6},I('laptop'),W(L.aqui||'Este computador','ui_semibold','muted')),
    H({fill:true,h:'ROW_PLACE',pad:[0,10],gap:6},I('caret-down','muted','IC_CARET'),T('loja-exemplo','ui_semibold')),
    linhaConv('Cupom de frete grátis',{on:true,aviso:L.aviso,cor:L.cor,op:L.op}),
    linhaConv('Fotos na vitrine',{aviso:'18m'}),
    linhaConv('Carrinho no celular',{aviso:'2d'})),
];
const barra=(mob)=>mob
  ? H({fill:true,h:'BAR_H',gap:6,pad:[0,10]},BI('caret-left','44'),F({fill:true},W('Cupom de frete grátis','ui_semibold'),W('loja-exemplo','small','muted')),BI('dots-three','44'))
  : H({fill:true,h:'BAR_H',gap:6,pad:[0,19]},T('loja-exemplo  /','ui','muted'),T('Cupom de frete grátis','ui_semibold'),grow(),BI('magnifying-glass'),BI('dots-three'));
const balao=(s,mob)=>H({fill:true,main:'max',pad:[0,0,0,mob?38:0]},F({rad:'RAD_BUBBLE',bg:'bubble',pad:[10,14],fill:mob},W(s)));
const dito=(mob)=>[
  balao('O cupom FRETE tem que valer acima de R$ 150.',mob),
  W('Feito. O frete fica grátis quando os produtos passam de R$ 150. A entrega expressa continua paga.'),
  H({gap:6},T('Mudou','ui','muted'),T('cupom do carrinho','ui_medium'),I('caret-right','muted','IC_CARET')),
  balao('E com o carrinho vazio?',mob),
  W('Agora o cupom não aparece com o carrinho vazio. Rodei os testes da loja e todos passaram.'),
];
const escrever=(texto,mob,travada)=>H({fill:true,h:'ROW_AGENT',rad:'redondo',bg:travada?'m3/container_low':'m3/container',pad:[0,19],gap:10},
  I(travada?'arrows-left-right':'plus','muted','IC_MD'),W(texto,mob?'small':'ui','muted'));
const conversa=(mob,baixo,lado={},quem)=>{
  const corpo=F({name:'conversa',fill:true,alto:true,rad:mob?null:'RAD_LG',bg:'content',clip:true,cross:'center'},
    barra(mob),
    F({fill:true,alto:true,clip:true,gap:14,pad:mob?[4,14]:[10,29],main:'max'},...dito(mob)),
    F({fill:true,gap:8,pad:mob?[8,10,19,10]:[10,19,14,19]},...baixo));
  return mob?[corpo]:[...lateral(lado),F({fill:true,alto:true,pad:[8,8,8,0]},corpo)];
};

// ---- caixa (Mac) e folha (celular) ----
const titulo=(s,sub,mob)=>F({fill:true,gap:4},
  H({fill:true,gap:10,cross:'min'},W(s,mob?'heading_2':'heading_1'),BI('x',mob?'44':'33.6')),
  sub?W(sub,'ui','muted'):null);
const caixa=(mob,...c)=>mob
  ? [F({fill:true,alto:true,bg:'scrim',main:'max'},F({fill:true,bg:'card',rad:'RAD_LG',pad:[10,19,19,19],gap:14},H({fill:true,main:'center'},F({wd:'GLYPH_LG',h:'kit/4',rad:'redondo',bg:'handle'})),...c))]
  : [F({fill:true,alto:true,bg:'scrim',main:'center',cross:'center'},F({wd:'DIALOG_W',bg:'card',rad:'RAD_LG',pad:[29,29],gap:14},...c))];
const maquina=(marca,nome,pasta,o={})=>H({fill:true,rad:'RAD_MD',pad:[10,14],gap:14,bg:o.on?'m3/container_highest':'m3/container_low',op:o.off?'meio':null},
  I(marca,o.on?'acc':'muted','IC_MD'),F({fill:true},W(nome,'ui_semibold'),W(pasta,'small','muted')),o.on?I('check-circle','acc','IC_MD'):o.off?T('Desligada','small_semibold','muted'):null);
const seg=(...c)=>F({fill:true,gap:2,rad:'RAD_MD',clip:true},...c);
const item=(icone,nome,que,o={})=>H({fill:true,rad:'RAD_XS',bg:'m3/container_low',pad:[o.fino?6:10,14],gap:14},
  I(icone,o.cor||'muted'),F({fill:true},W(nome,o.fino?'ui':'ui_semibold'),que?W(que,'small','muted'):null));
const pe=(mob,nota,principal,outro)=>mob
  ? F({fill:true,gap:6},nota?W(nota,'small','muted'):null,{...principal,fill:true},outro?{...outro,fill:true}:null)
  : H({fill:true,gap:10},W(nota||'','small','muted'),outro,principal);

const d1=mob=>caixa(mob,
  titulo('Mover conversa para…',null,mob),
  seg(maquina('apple-logo','Notebook','~/projetos/loja-exemplo',{on:true}),
      maquina('windows-logo','Oficina','C:\\projetos\\loja-exemplo',{off:true})),
  W('Vai junto','small_semibold','muted'),
  seg(item('check','O que foi dito',null,{fino:true,cor:'green'}),
      item('check','O código como está agora',  'Até o que ainda não foi guardado.',{fino:true,cor:'green'}),
      item('check','A memória do agente','Com as instruções que ele recebeu.',{fino:true,cor:'green'})),
  H({fill:true,rad:'RAD_MD',pad:[10,14],gap:14,bg:'m3/container_low'},I('caret-right'),F({fill:true},W('3 itens ficam aqui','ui_semibold'),W('.env, node_modules, fotos/','small','muted'))),
  pe(mob,'Cerca de 48 MB',B('Mover','cheio',mob?'44':'38.4'),mob?null:B('Cancelar','texto')));
const d2=mob=>caixa(mob,
  titulo('Ainda não dá para mover','Termine o que está em andamento. Esta tela atualiza sozinha.',mob),
  seg(item('chat-circle','O agente está respondendo','Espere a resposta terminar.',{cor:'amber'}),
      item('list-checks','Uma tarefa está rodando','“Testes da loja”. Espere ou pare a tarefa.',{cor:'amber'}),
      item('terminal-window','Um terminal está aberto','Feche o terminal “servidor da loja”.',{cor:'amber'}),
      item('question','Uma pergunta sem resposta','Responda o agente na conversa.',{cor:'amber'})),
  pe(mob,'Faltam 4 coisas para liberar.',B('Mover','cheio','38.4',{off:true}),B('Fechar','texto')));
const d3=mob=>caixa(mob,
  titulo('No Notebook a conta é outra',null,mob),
  W('Quem administra a conta da loja poderá ler esta conversa.','ui_semibold'),
  seg(item('user','Aqui: sua conta pessoal',null,{fino:true}),item('user','No Notebook: conta da loja',null,{fino:true})),
  F({fill:true,gap:4},{...B('Levar só um resumo','cheio','44'),fill:true},W('A conta da loja recebe um resumo, não a conversa.','small','muted',{centro:true})),
  F({fill:true,gap:4},{...B('Levar a conversa inteira','tonal','44'),fill:true},W('A conta da loja recebe tudo o que foi dito.','small','muted',{centro:true})),
  {...B('Não mover','texto','44'),fill:true});
const d4=mob=>caixa(mob,
  titulo('O Notebook não tem o Claude','Lá a conversa continua com o Codex, a partir de um resumo.',mob),
  H({fill:true,rad:'RAD_MD',pad:[10,14],gap:14,bg:'m3/container_low'},I('agente-codex','text','IC_MD'),F({fill:true},W('Continua com o Codex','ui_semibold'),W('No Notebook','small','muted'))),
  W('O que se perde','small_semibold','muted'),
  seg(item('minus','Os detalhes da conversa','O Codex sabe só o que o resumo disser.',{cor:'amber'}),
      item('minus','A memória do Claude','O que ele leu e aprendeu não passa.',{cor:'amber'})),
  W('O que foi dito continua na tela. O código vai como está agora.','small','muted'),
  pe(mob,'',B('Mover com resumo','cheio',mob?'44':'38.4'),B('Cancelar','texto',mob?'44':'38.4')));

// ---- na conversa ----
const passo=(nome,estado)=>H({gap:6},estado==='feito'?I('check','green','IC_XS'):DOT(estado==='agora'?'acc':'subtle'),T(nome,estado==='agora'?'small_semibold':'small',estado==='depois'?'muted':'text'));
const cartao=(...c)=>F({fill:true,rad:'RAD_LG',bg:'m3/container_high',pad:[19,19],gap:10},...c);
const andando=mob=>{const trilho=mob?332:660,sair=B('Desistir','tonal','44');return conversa(mob,[
  cartao(
    H({fill:true,gap:10},F({fill:true},W('Levando para o Notebook · 40%','ui_semibold'),W('A conversa está saindo deste computador.','small','muted')),mob?null:sair),
    H({wd:trilho,h:'kit/6',rad:'redondo',bg:'m3/container_highest',clip:true},F({wd:Math.round(trilho*.4),h:'kit/6',rad:'redondo',bg:'acc'})),
    H({gap:19},passo('Preparando','feito'),passo('Levando 40%','agora'),passo('Chegando','depois')),
    mob?{...sair,fill:true}:null),
  escrever(mob?'Travada enquanto a conversa muda.':'Não dá para escrever enquanto a conversa muda de computador.',mob,true),
],{aviso:'mudando',cor:'acc'})};
const mudou=mob=>conversa(mob,[
  cartao(H({fill:true,gap:14},I('apple-logo','text','GLYPH_MD'),F({fill:true},W('Continua no Notebook','heading_2'),W('Aqui fica só para ler.','small','muted')),B('Abrir no Notebook','cheio','44'))),
],{aviso:'Notebook',op:'meio'});
const meio=(semVolta)=>mob=>{
  const acoes=[B('Terminar a mudança','cheio','44'),semVolta?null:B('Trazer de volta','tonal','44')];
  return conversa(mob,[cartao(
    H({fill:true,gap:10},I('warning-circle','amber','IC_MD'),W('A mudança parou no meio','heading_2')),
    W('A ligação com o Notebook caiu. Nada se perdeu.'),
    W(semVolta?'Não dá mais para trazer de volta: este computador já entregou a conversa. Falta o Notebook abrir.':'Até terminar, ninguém responde nesta conversa, nem aqui nem lá.','ui_semibold'),
    mob?F({fill:true,gap:6},acoes.map(a=>a&&{...a,fill:true})):H({gap:10},...acoes)),
  ],{aviso:'parada',cor:'amber'});
};
const esperando=mob=>conversa(mob,[
  cartao(H({fill:true,gap:14},I('clock','acc','GLYPH_MD'),F({fill:true},W('A conversa chegou','heading_2'),W('Esperando o outro computador liberar. Não precisa fazer nada: ela abre sozinha.','ui')))),
  escrever('Você escreve aqui quando o outro liberar.',mob,true),
],{aqui:'Notebook',aviso:'chegou',cor:'acc'});
const comCaixa=d=>mob=>{const base=conversa(mob,[escrever('Escreva uma mensagem',mob)]);return {base,topo:d(mob)}};

// ---- desenhar ----
const TELAS=[['1-escolher',comCaixa(d1)],['2-ainda-nao',comCaixa(d2)],['3-outra-conta',comCaixa(d3)],['4-com-resumo',comCaixa(d4)],['5-andando',andando],['6-mudou',mudou],['7-no-meio',meio(false)],['7b-sem-volta',meio(true)],['8-esperando',esperando]];
const CEL=['1-escolher','3-outra-conta','5-andando','7-no-meio','7b-sem-volta'];
const lista=[...TELAS.map(([n,f])=>[n,f,false]),...TELAS.filter(t=>CEL.includes(t[0])).map(([n,f])=>[n+'-celular',f,true])];

const [pgs]=await run([{command:'page.list'}]);
const velhas=pgs.filter(p=>p.name==='Telas no Mac'||p.name===PAG);
const [pg]=await run([{command:'page.add',params:{name:PAG}}]);
await run([{command:'page.select',params:{id:pg.id}},...velhas.map(p=>({command:'page.delete',params:{id:p.id}}))]);
let cmds=[],binds=[],textos=[],n=0;
const pads=p=>{p=[].concat(p);return [p[0],p[1]??p[0],p[2]??p[0],p[3]??p[1]??p[0]]};
function emite(s,parent,horizontal){
  const as='n'+(n++),par={parent:{$ref:parent}};
  if(s.k==='t'){
    cmds.push({command:'node.create',as,params:{type:'text',...par,characters:s.s,name:s.s.slice(0,30),select:false,props:{textAutoResize:s.fill?'height':'widthAndHeight',...(s.centro?{textAlignHorizontal:'center'}:{})}}});
    cmds.push({command:'style.apply',params:{ids:[{$ref:as}],style:'letra/'+s.est}});
    cmds.push({command:'node.set',params:{ids:[{$ref:as}],fill:{$var:s.cor},...(s.fill?{sizingH:'fill'}:{}),...(s.fill?{wrapStyle:'pretty'}:{})}});
  }else if(s.k==='i'){
    const icone=s.comp.startsWith('Ícone/');
    const id=icone?ID(s.comp):variantes[s.comp];if(!id)throw Error('sem '+s.comp);
    cmds.push({command:'instance.create',as,params:{component:id,...par}});
    if(icone){cmds.push({command:'node.set',params:{ids:[{$ref:as}],width:num(s.t),height:num(s.t)}});binds.push([as,'width',s.t],[as,'height',s.t])}
    if(s.fill)cmds.push({command:'node.set',params:{ids:[{$ref:as}],sizingH:'fill'}});
    textos.push({as,s,icone});
  }else{
    const p=pads(s.pad),h=s.dir==='h';
    const wv=typeof s.wd==='string'?s.wd:null,w=wv?num(wv):s.wd,hv=s.h,hh=hv?num(hv):null;
    cmds.push({command:'node.create',as,params:{type:'frame',name:s.name||(h?'linha':'coluna'),...par,width:w||10,height:hh||10,select:false,props:{fill:s.bg?{$var:s.bg}:null,clip:!!s.clip,layout:h?'horizontal':'vertical',gap:num(ESP[s.gap]),paddingTop:num(ESP[p[0]]),paddingRight:num(ESP[p[1]]),paddingBottom:num(ESP[p[2]]),paddingLeft:num(ESP[p[3]]),crossAlign:s.cross||'min',mainAlign:s.main||'min',sizingH:s.fill?'fill':w?'fixed':'hug',sizingV:hh?'fixed':'hug',...(s.rad?{cornerRadius:num(s.rad)}:{}),...(s.op?{opacity:.5}:{})}}});
    binds.push([as,'gap',ESP[s.gap]],[as,'paddingTop',ESP[p[0]]],[as,'paddingRight',ESP[p[1]]],[as,'paddingBottom',ESP[p[2]]],[as,'paddingLeft',ESP[p[3]]]);
    if(s.rad)binds.push([as,'cornerRadius',s.rad]);if(wv)binds.push([as,'width',wv]);if(hv)binds.push([as,'height',hv]);
    for(const c of s.c)emite(c,as,h);
    if(s.alto)cmds.push({command:'node.set',params:{ids:[{$ref:as}],sizingV:'fill'}});
  }
}
let x=0,y=0,mobAntes=false;const raizes=[];
for(const [nome,monta,mob] of lista){
  if(mob&&!mobAntes){x=0;y=940;mobAntes=true}
  const as='r'+raizes.length,w=mob?390:1100,h=mob?844:760;
  let tela=monta(mob);const camada=!Array.isArray(tela);
  const raiz=(filhos,nomeR,pai,extra)=>{cmds.push({command:'node.create',as:nomeR,params:{type:'frame',name:nome+extra,...pai,width:w,height:h,select:false,props:{fill:extra?null:{$var:mob?'content':'chrome'},clip:true,layout:mob?'vertical':'horizontal',gap:0,padding:0,sizingH:'fixed',sizingV:'fixed'}}});for(const c of filhos)emite(c,nomeR,!mob)};
  if(camada){
    // a caixa fica por cima da conversa: duas camadas soltas no mesmo quadro
    cmds.push({command:'node.create',as,params:{type:'frame',name:nome,x,y,width:w,height:h,select:false,props:{fill:{$var:'chrome'},clip:true}}});
    raiz(tela.base,as+'a',{parent:{$ref:as},x:0,y:0},' · atrás');
    raiz(tela.topo,as+'b',{parent:{$ref:as},x:0,y:0},' · caixa');
  }else{raiz(tela,as,{x,y},'')}
  raizes.push({as,nome});x+=w+80;
}
for(const [as,field,variable] of binds)cmds.push({command:'variable.bind',params:{ids:[{$ref:as}],field,variable}});
const res=await batch(cmds);
const idDe={};cmds.forEach((c,i)=>{if(c.as)idDe[c.as]=res[i]?.id??res[i]?.ids?.[0]});
// o texto de cada botão, o desenho e a cor de cada ícone
const infos=[];for(let i=0;i<textos.length;i+=40)infos.push(...await run(textos.slice(i,i+40).map(t=>({command:'node.get',params:{id:idDe[t.as],depth:1}}))));
const depois=[];textos.forEach((t,i)=>{const f=infos[i].children[0];
  if(t.icone)depois.push({command:'node.set',params:{ids:[f.id],fill:{$var:t.s.cor}}});
  else if(t.s.s)depois.push({command:'node.set',params:{ids:[f.id],characters:t.s.s}});
  else if(t.s.icone){if(!/instance/i.test(f.type))throw Error('botão de ícone sem ícone');depois.push({command:'instance.swap',params:{ids:[f.id],component:ID('Ícone/'+t.s.icone)}})}
});
await batch(depois);
await moe.design_save({path:ARQ});
const foto=async(nome,suf)=>{const out=DIR+nome+suf+'.png';await $`${CLI} export ${ARQ} --page ${PAG} --node ${nome} --scale 2 --out ${out}`;return out};
const saidas=[];for(const r of raizes)saidas.push(await foto(r.nome,'-escuro'));
const claro=raizes.find(r=>r.nome==='1-escolher');
await run([{command:'variable.setMode',params:{ids:[idDe[claro.as]],collection:'Cores',mode:'Claro'}}]);await moe.design_save({path:ARQ});
saidas.push(await foto(claro.nome,'-claro'));
await run([{command:'variable.setMode',params:{ids:[idDe[claro.as]],collection:'Cores',mode:null}}]);await moe.design_save({path:ARQ});
return saidas;
