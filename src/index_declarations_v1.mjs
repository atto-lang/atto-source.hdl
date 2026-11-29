// Host-only compiler-native declaration sidecar for the unsigned RTL subset.
import {createHash} from 'node:crypto';
import {compileIndexDeclarationSource} from './compiler.mjs';

export function validIndexUnit(s) {
  return typeof s==='string' && s.length>0 && s.isWellFormed() &&
    !/[\u0000-\u001f\u007f-\u009f:\\]/u.test(s) &&
    s.split('/').every(p=>p!==''&&p!=='.'&&p!=='..');
}
// The compiler owns and seals the typed RTL expression. Preserve every
// input occurrence; only the dependency edges are deduplicated.
function bodyFacts(p,id){
  const rows=[],keys=new Set(),params=new Map(p.params.map(x=>[x.name,x.width]));
  const pending=[{node:p.expression,depth:0}];let count=0;
  while(pending.length){
    const {node:e,depth}=pending.pop();
    if(!e||depth>64||++count>4096||e.width!==p.returnWidth)return null;
    if(e.kind==='input'){
      if(params.get(e.name)!==e.width)return null;
      const binding=id+'#'+e.name+'@0';
      rows.push({kind:'ref',fn:id,binding,access:'read',line:0,col:0,guard:null});
      keys.add(binding);
    }else if(e.kind==='literal'){
      // Checked literal has no input dependency.
    }else if(e.kind==='binary'&&['+','-','*','&','|','^'].includes(e.op)){
      pending.push({node:e.right,depth:depth+1},{node:e.left,depth:depth+1});
    }else return null;
  }
  for(const src of keys)rows.push({kind:'flow',fn:id,dst:id+'#return',src,
    rel:p.expression.kind==='input'?'COPIED_FROM':'DERIVED_FROM',line:0,col:0,guard:null});
  return rows;
}
export function emitIndexDeclarations(source,unit) {
  if(!validIndexUnit(unit))throw new Error('HDL_INDEX_UNIT: invalid logical unit');
  if(typeof source!=='string'||!source.isWellFormed()||source.startsWith('\ufeff'))
    throw new Error('HDL_INDEX_SOURCE: invalid exact UTF-8 source');
  // Real admission and RTL emission, no separate declaration scanner.
  const {program:p}=compileIndexDeclarationSource(source);
  const id=p.name+'/'+p.params.length;
  const width=w=>'u'+w;
  const body=bodyFacts(p,id);
  const rows=[{kind:'unit',schema:'atto-index-facts-v1',unit,
    source_sha256:createHash('sha256').update(source,'utf8').digest('hex'),
    compiler:'atto-source.hdl',compiler_version:'hdl-checked-unsigned-lineage-v1',
    compiler_git_sha:null,outcome:'accepted',diagnostic:null,precision:'none',
    lines:source.split('\n').length-(source.endsWith('\n')?1:0)},
    {kind:'function',id,qname:p.name,arity:p.params.length,owner:'top',ret:width(p.returnWidth),
    suspends:false,line:0,col:0,end_line:0,coverage:'partial',
    gaps:[body===null?'body-not-exported':'control-and-sites-not-exported','spans-not-exported'],rejected:null}];
  for(const [i,param] of p.params.entries())rows.push({kind:'binding',id:id+'#'+param.name+'@0',
    fn:id,name:param.name,type:width(param.width),mutable:false,role:'param',param_index:i,line:0,col:0});
  if(body!==null)rows.push(...body);
  return rows.map(r=>JSON.stringify(r)).join('\n')+'\n';
}
