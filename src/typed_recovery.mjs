// Explicit bounded scalar recovery profile; no actor or general Error lowering.
// All emitted identifiers are compiler-generated; no user text enters RTL.
const LOW=-(1n<<63n), HIGH=(1n<<63n)-1n;
const reserved=new Set('pub fnc int return try catch finally if else fi throw is type ArithmeticOverflowError Error true false main'.split(' '));
const deny=reason=>{throw new Error('HDL_TYPED_RECOVERY_V1: '+reason);};
const literal=v=>"64'sh"+BigInt.asUintN(64,v).toString(16).padStart(16,'0');

function parse(source) {
  if(typeof source!=='string'||source.length>16384||!/^[\x09\x0a\x0d\x20-\x7e]*$/.test(source)) deny('source budget or encoding');
  const tokens=[];const re=/[ \t\r\n]+|[A-Za-z_][A-Za-z0-9_]*|[0-9]+|[(){};,:+*/-]/gy;
  for(let at=0;at<source.length;){
    re.lastIndex=at;const m=re.exec(source);if(!m)deny('unsupported token');at=re.lastIndex;
    if(!/^[ \t\r\n]+$/.test(m[0]))tokens.push(m[0]);
    if(tokens.length>4096)deny('token budget');
  }
  let i=0, nodes=0, count=0, main=null, caught=false;
  const funcs=new Map();
  const peek=()=>tokens[i];
  const eat=t=>peek()===t?(++i,true):false;
  const need=t=>{if(!eat(t))deny('expected '+t+' at token '+i);};
  function name(){const n=peek();if(!n||! /^[A-Za-z_][A-Za-z0-9_]*$/.test(n)||reserved.has(n))deny('invalid identifier');++i;return n;}
  function num(neg){const n=peek();if(!n||! /^[0-9]+$/.test(n)||n.length>19)deny('literal range');++i;
    const v=BigInt(n)*(neg?-1n:1n);if(v<LOW||v>HIGH)deny('literal range');return v;}
  const node=(n,depth=1)=>{if(++nodes>1024||depth>32)deny('expression budget');return {...n,depth};};
  const binary=(op,left,right)=>node({op,left,right},Math.max(left.depth,right.depth)+1);
  function primary(params,depth){
    if(depth>32)deny('expression depth');
    if(eat('-')){
      if(/^[0-9]+$/.test(peek()??''))return node({op:'const',v:num(true)});
      return binary('-',node({op:'const',v:0n}),primary(params,depth+1));
    }
    if(eat('(')){const e=expr(params,depth+1);need(')');return e;}
    if(/^[0-9]+$/.test(peek()??''))return node({op:'const',v:num(false)});
    const n=name();
    if(eat('(')){
      if(params.includes(n)||!funcs.has(n))deny('unknown, recursive or shadowed callee');
      const args=[];if(!eat(')')){do{if(args.length===4)deny('arity');args.push(expr(params,depth+1));}while(eat(','));need(')');}
      const fn=funcs.get(n);if(args.length!==fn.params.length)deny('arity');
      return node({op:'call',fn,args},1+Math.max(0,...args.map(x=>x.depth)));
    }
    const slot=params.indexOf(n);if(slot<0)deny('unbound scalar');return node({op:'param',slot});
  }
  function product(p,d){let x=primary(p,d);while(peek()==='*'||peek()==='/'){const op=tokens[i++];x=binary(op,x,primary(p,d));}return x;}
  function expr(p,d=0){let x=product(p,d);while(peek()==='+'||peek()==='-'){const op=tokens[i++];x=binary(op,x,product(p,d));}return x;}
  while(i<tokens.length){
    if(main||++count>16)deny('entry last or function budget');
    const pub=eat('pub');need('fnc');const entry=eat('main');const n=entry?'main':name();
    if(pub!==entry||funcs.has(n))deny('visibility or duplicate');
    need('(');const params=[];
    if(!eat(')')){do{if(params.length===4)deny('arity');let p;if(eat('int'))p=name();else{p=name();need(':');need('int');}
      if(params.includes(p))deny('duplicate parameter');params.push(p);}while(eat(','));need(')');}
    need(':');need('int');need('{');const region=eat('try');if(region)need('{');
    need('return');const body=expr(params);need(';');let fallback=null;
    if(region){
      caught=true;need('}');need('catch');need('(');const binder=name();need(')');
      if(params.includes(binder))deny('catch shadow');
      need('{');need('if');need(binder);need('is');need('type');need('ArithmeticOverflowError');
      need('{');need('return');fallback=num(eat('-'));need(';');need('}');
      need('else');need('{');need('throw');need(binder);need(';');need('}');eat('fi');
      need('}');need('finally');need('{');need('}');
    }
    need('}');const f={params,body,fallback};if(entry)main=f;else funcs.set(n,f);
  }
  if(!main||!caught)deny('missing entry or region');
  return main;
}

export function compileTypedRecoverySource(source){
  const main=parse(source), lines=[];let next=0, steps=0;
  const fresh=()=>{if(++steps>1024)deny('expanded RTL budget');return next++;};
  const wire=(bits,signed,name,expression)=>{lines.push('    wire '+(signed?'signed ':'')+'['+(bits-1)+':0] '+name+' = '+expression+';');return name;};
  const status=(i,expression)=>wire(2,false,'s_'+i,expression);
  const value=(i,expression)=>wire(64,true,'v_'+i,expression);
  const priorFault=(a,b)=>a+' != 2\'d0 ? '+a+' : '+b;
  function lowerFunction(fn,params){
    const r=lower(fn.body,params);
    if(fn.fallback===null)return r;
    const i=fresh();
    return {v:value(i,r.s+" == 2'd1 ? "+literal(fn.fallback)+' : '+r.v),
      s:status(i,r.s+" == 2'd1 ? 2'd0 : "+r.s)};
  }
  function lower(n,params){
    if(n.op==='param')return params[n.slot];
    if(n.op==='const'){const i=fresh();return {v:value(i,literal(n.v)),s:status(i,"2'd0")};}
    if(n.op==='call'){
      const args=n.args.map(x=>lower(x,params));
      const r=lowerFunction(n.fn,args.map(a=>({v:a.v,s:"2'd0"})));
      const i=fresh();let s=r.s;
      for(let j=args.length-1;j>=0;j--)s=priorFault(args[j].s,'('+s+')');
      return {v:r.v,s:status(i,s)};
    }
    const a=lower(n.left,params),b=lower(n.right,params),i=fresh();
    const ext=x=>'$signed({{64{'+x+'[63]}},'+x+'})';
    let v, fault;
    if(n.op==='/'){
      const zero=b.v+" == 64'sd0", over=a.v+" == 64'sh8000000000000000 && "+b.v+" == -64'sd1";
      v=value(i,'('+zero+' || ('+over+")) ? 64'sd0 : $signed("+a.v+') / $signed('+b.v+')');
      fault='('+zero+") ? 2'd2 : ("+over+") ? 2'd1 : 2'd0";
    }else{
      const w=wire(128,true,'w_'+i,ext(a.v)+' '+n.op+' '+ext(b.v));
      v=value(i,w+'[63:0]');fault='('+w+' != '+ext(v)+") ? 2'd1 : 2'd0";
    }
    return {v,s:status(i,priorFault(a.s,'('+priorFault(b.s,'('+fault+')')+')'))};
  }
  const r=lowerFunction(main,['a','b','c','d'].slice(0,main.params.length).map(v=>({v,s:"2'd0"})));
  return '// Bounded source-compiled scalar recovery; explicit status and prior slot.\n'+
    'module atto_nested_recovery_ref(input wire signed [63:0] a,b,c,d,prior, output wire signed [63:0] result, output wire [1:0] status);\n'+
    lines.join('\n')+'\n    assign status = '+r.s+';\n    assign result = status == 0 ? '+r.v+' : prior;\nendmodule\n';
}
