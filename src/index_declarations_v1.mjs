// Host-only compiler-native declaration sidecar for the unsigned RTL subset.
import {createHash} from 'node:crypto';
import {compileIndexDeclarationSource} from './compiler.mjs';

export function validIndexUnit(s) {
  return typeof s==='string' && s.length>0 && s.isWellFormed() &&
    !/[\u0000-\u001f\u007f-\u009f:\\]/u.test(s) &&
    s.split('/').every(p=>p!==''&&p!=='.'&&p!=='..');
}
export function emitIndexDeclarations(source,unit) {
  if(!validIndexUnit(unit))throw new Error('HDL_INDEX_UNIT: invalid logical unit');
  if(typeof source!=='string'||!source.isWellFormed()||source.startsWith('\ufeff'))
    throw new Error('HDL_INDEX_SOURCE: invalid exact UTF-8 source');
  // Real admission and RTL emission, no separate declaration scanner.
  const {program:p}=compileIndexDeclarationSource(source);
  const id=p.name+'/'+p.params.length;
  const width=w=>'u'+w;
  const rows=[{kind:'unit',schema:'atto-index-facts-v1',unit,
    source_sha256:createHash('sha256').update(source,'utf8').digest('hex'),
    compiler:'atto-source.hdl',compiler_version:'hdl-checked-unsigned-declarations-v1',
    compiler_git_sha:null,outcome:'accepted',diagnostic:null,precision:'none',
    lines:source.split('\n').length-(source.endsWith('\n')?1:0)},
    {kind:'function',id,qname:p.name,arity:p.params.length,owner:'top',ret:width(p.returnWidth),
    suspends:false,line:0,col:0,end_line:0,coverage:'partial',
    gaps:['body-not-exported','spans-not-exported'],rejected:null}];
  for(const [i,param] of p.params.entries())rows.push({kind:'binding',id:id+'#'+param.name+'@0',
    fn:id,name:param.name,type:width(param.width),mutable:false,role:'param',param_index:i,line:0,col:0});
  return rows.map(r=>JSON.stringify(r)).join('\n')+'\n';
}
