import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync,writeFileSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {compileSource} from '../src/compiler.mjs';
import {emitIndexDeclarations,validIndexUnit} from '../src/index_declarations_v1.mjs';
const source='pub fnc add8(u8 a, u8 b): u8 {\n    return a + b;\n}\n';
const rows=s=>s.trimEnd().split('\n').map(JSON.parse);
test('checked declaration facts preserve exact widths and RTL',()=>{
  const before=compileSource(source).systemVerilog;
  const unit='src/日本😀/a "b';
  const [h,f,...p]=rows(emitIndexDeclarations(source,unit));
  assert.equal(h.unit,unit);
  assert.equal(h.source_sha256,createHash('sha256').update(source).digest('hex'));
  assert.deepEqual([f.id,f.ret,f.coverage,f.line],['add8/2','u8','partial',0]);
  assert.deepEqual(p.filter(x=>x.kind==='binding').map(x=>[x.id,x.type,x.param_index]),[['add8/2#a@0','u8',0],['add8/2#b@0','u8',1]]);
  assert.equal(compileSource(source).systemVerilog,before);
  for(let w=1;w<=64;w++){
    const s='fnc f(u'+w+' x): u'+w+' { return x; }';
    const [,,p]=rows(emitIndexDeclarations(s,'logical'));
    assert.equal(p.type,'u'+w);
  }
});
test('root-only facts fail closed without restricting ordinary namespace compile',()=>{
  const namespaced='use namespace example;\n'+source;
  assert.ok(compileSource(namespaced).systemVerilog);
  for(const s of [namespaced,'export pub fnc add8;\n'+source,
    'fnc f(u8 a): u8 { return missing; }','fnc f(u8 a,u16 b): u8 { return a+b; }',
    'fnc f(u8 a): u8 { return a; } fnc g(u8 a):u8{return a;}',
    'fnc main(): int { return 42; }','\ufeff'+source,source+'\0'])
    assert.throws(()=>emitIndexDeclarations(s,'unit'));
});
test('canonical logical key exhaustive scalar agreement',()=>{
  for(let cp=0;cp<=0x10ffff;cp++){
    const s='a'+String.fromCodePoint(cp)+'b';
    const expected=!(cp<=31||(cp>=127&&cp<=159)||(cp>=0xd800&&cp<=0xdfff)||cp===58||cp===92);
    if(validIndexUnit(s)!==expected)throw new Error('mismatch U+'+cp.toString(16));
  }
  for(const s of ['','/a','a/','a//b','.','..','a/../b','a/./b'])assert.equal(validIndexUnit(s),false);
  for(const s of ['main.ores','src/日本😀','logical','a'.repeat(4096),'a"b'])assert.equal(validIndexUnit(s),true);
});
test('real CLI exact source and fail closed output',()=>{
  const d=mkdtempSync(join(tmpdir(),'hdl-index-'));
  try{
    const input=join(d,'test.atto'),rtl=join(d,'test.sv');
    const cli=(...args)=>spawnSync(process.execPath,['bin/oreslang-hdl.mjs',...args],{encoding:'utf8',timeout:15000});
    writeFileSync(input,source);
    const a=cli(input,rtl);assert.equal(a.status,0,a.stderr);
    const out=cli('--index-facts-v1',input,'日本😀');
    assert.equal(out.status,0,out.stderr);
    assert.equal(out.stdout,emitIndexDeclarations(source,'日本😀'));
    assert.equal(readFileSync(rtl,'utf8'),compileSource(source).systemVerilog);
    for(const bad of [Buffer.concat([Buffer.from([0xef,0xbb,0xbf]),Buffer.from(source)]),Buffer.from([255]),Buffer.from('fnc f(u8 a): u8{return missing;}')]){
      writeFileSync(input,bad);
      const denied=cli('--index-facts-v1',input,'logical');
      assert.notEqual(denied.status,0);assert.equal(denied.stdout,'');
    }
  }finally{rmSync(d,{recursive:true,force:true});}
});

test('checked RTL input read multiplicity and output lineage for every width',()=>{
  for(let w=1;w<=64;w++){
    const t='u'+w,id='f/2',a=id+'#a@0',b=id+'#b@0';
    for(const [expression,reads,edges,rel] of [
      ['a',[a],[a],'COPIED_FROM'],
      ['a+b+a',[a,b,a],[a,b],'DERIVED_FROM'],
      ['b-a+b',[b,a,b],[b,a],'DERIVED_FROM'],
      ['0',[],[],'DERIVED_FROM'],
    ]){
      const s='fnc f('+t+' a,'+t+' b):'+t+' {return '+expression+';}';
      const before=compileSource(s).systemVerilog;
      const facts=rows(emitIndexDeclarations(s,'logical'));
      assert.deepEqual(facts.filter(x=>x.kind==='ref').map(x=>x.binding),reads);
      assert.deepEqual(facts.filter(x=>x.kind==='flow').map(x=>[x.src,x.dst,x.rel]),edges.map(k=>[k,id+'#return',rel]));
      assert.equal(compileSource(s).systemVerilog,before);
      assert.ok(facts.find(x=>x.kind==='function').gaps.includes('control-and-sites-not-exported'));
    }
  }
});

test('bounded compiler expression/lineage oracle across all unsigned widths',()=>{
  let cases=0,reads=0,edges=0,dedupWitness=0;
  for(let w=1;w<=64;w++){
    const atoms=[['a',['a']],['b',['b']],['0',[]]];
    const trees=[...atoms,...['+','-'].flatMap(op=>atoms.flatMap(([a,ra])=>atoms.map(([b,rb])=>['('+a+op+b+')',[...ra,...rb]])))];
    const domain=[...trees,...trees.flatMap(([a,ra])=>atoms.map(([b,rb])=>['('+a+'+'+b+')',[...ra,...rb]]))];
    for(const [expr,expected] of domain){
      const source='fnc f(u'+w+' a,u'+w+' b):u'+w+' {return '+expr+';}';
      const before=compileSource(source).systemVerilog;
      const facts=rows(emitIndexDeclarations(source,'logical'));
      const er=expected.map(x=>'f/2#'+x+'@0');
      const ef=[...new Set(er)].map(src=>[src,'f/2#return',expr==='a'||expr==='b'?'COPIED_FROM':'DERIVED_FROM']);
      assert.deepEqual(facts.filter(x=>x.kind==='ref').map(x=>x.binding),er);
      assert.deepEqual(facts.filter(x=>x.kind==='flow').map(x=>[x.src,x.dst,x.rel]),ef);
      assert.equal(compileSource(source).systemVerilog,before);
      cases++;reads+=er.length;edges+=ef.length;
      if(er.length!==new Set(er).size)dedupWitness++;
    }
  }
  assert.deepEqual([cases,reads,edges,dedupWitness],[5376,9344,6912,2176]);
});

test('all unsigned bitwise and arithmetic lineage compositions preserve occurrence order',()=>{
  // Independent source-leaf oracle, not the compiler AST or sidecar traversal.
  const atoms=[['a',['a']],['b',['b']],['0',[]]];
  const ops=['+','-','&','|','^^'];
  const triples=[['a','b','0'],['b','a','b'],['a','a','a']];
  const leaf=x=>x==='0'?[]:[x];
  const domain=[];
  for(const op of ops)for(const [a,ra] of atoms)for(const [b,rb] of atoms)
    domain.push([a+op+b,[...ra,...rb]]);
  for(const op of ops)for(const other of ops)for(const [a,b,c] of triples){
    const expected=[...leaf(a),...leaf(b),...leaf(c)];
    domain.push(['('+a+op+b+')'+other+c,expected]);
    domain.push([a+op+'('+b+other+c+')',expected]);
  }
  for(const [a,ra] of atoms)for(const [b,rb] of atoms)
    domain.push(['Integer.bit_xor('+a+','+b+')',[...ra,...rb]]);
  let cases=0;
  for(let w=1;w<=64;w++)for(const [expr,expected] of domain){
    const t='u'+w, id='f/2';
    const s='fnc f('+t+' a,'+t+' b):'+t+' {return '+expr+';}';
    const before=compileSource(s).systemVerilog;
    const facts=rows(emitIndexDeclarations(s,'logical'));
    const keys=expected.map(x=>id+'#'+x+'@0');
    assert.deepEqual(facts.filter(x=>x.kind==='ref').map(x=>x.binding),keys);
    assert.deepEqual(facts.filter(x=>x.kind==='flow').map(x=>[x.src,x.dst,x.rel]),
      [...new Set(keys)].map(src=>[src,id+'#return','DERIVED_FROM']));
    assert.equal(facts.find(x=>x.kind==='function').coverage,'partial');
    assert.equal(compileSource(s).systemVerilog,before);
    cases++;
  }
  assert.equal(cases,13056);
});

test('deepest admitted unsigned tree exports every read; over-limit tree refuses',()=>{
  for(const w of [1,8,32,64]){
    const t='u'+w;
    const source=n=>'fnc f('+t+' a):'+t+' {return '+Array(n).fill('a').join('+')+';}';
    const admitted=source(64);
    const before=compileSource(admitted).systemVerilog;
    const facts=rows(emitIndexDeclarations(admitted,'logical'));
    assert.equal(facts.filter(x=>x.kind==='ref').length,64);
    assert.deepEqual(facts.filter(x=>x.kind==='flow').map(x=>[x.src,x.dst,x.rel]),
      [['f/1#a@0','f/1#return','DERIVED_FROM']]);
    assert.equal(compileSource(admitted).systemVerilog,before);
    assert.throws(()=>compileSource(source(65)),e=>e.code==='HDL_DEPTH');
    assert.throws(()=>emitIndexDeclarations(source(65),'logical'),e=>e.code==='HDL_DEPTH');
  }
});
