// Compile actual RTL and a temporary wrap mutant; check exact named failure.
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
const root=join(dirname(fileURLToPath(import.meta.url)),'../..');
const rtl=join(root,'rtl/atto_fifo.sv'), tb=join(root,'tests/formal/fifo-ring-identity-tb.sv');
const tmp=mkdtempSync(join(tmpdir(),'atto-fifo-'));
function run(cmd,args) {
  const r=spawnSync(cmd,args,{encoding:'utf8',timeout:60000,maxBuffer:1024*1024});
  if(r.error||r.signal)throw new Error(String(r.error??r.signal));
  return r;
}
function build(file) {
  const r=run('iverilog',['-g2012','-s','fifo_ring_identity_tb','-o',join(tmp,'sim'),file,tb]);
  if(r.status!==0)throw new Error(r.stdout+r.stderr);
}
try{
  build(rtl);
  const good=run('vvp',[join(tmp,'sim')]);process.stdout.write(good.stdout);
  if(good.status!==0||good.stderr||good.stdout.split(/\r?\n/).filter(s=>s==='HDL_RING_ALL_PASS histories=216 capacities=6').length!==1)throw new Error('actual FIFO failed');
  for(const cap of [1,2,3,4,8,16])if(!good.stdout.includes('HDL_RING_IDENTITY_PASS capacity='+cap+' histories='+(2*(3*cap+1))+'\n'))throw new Error('missing capacity '+cap);
  const source=readFileSync(rtl,'utf8'), anchor="tail <= tail == LAST ? 0 : tail + 1'b1;";
  if(source.split(anchor).length!==2)throw new Error('mutation anchor changed');
  const mutant=join(tmp,'mutant.sv');writeFileSync(mutant,source.replace(anchor,"tail <= tail + 1'b1;"));
  build(mutant);
  const bad=run('vvp',[join(tmp,'sim')]);process.stdout.write(bad.stdout);
  if(bad.status!==1||!bad.stdout.includes('RING_IDENTITY_MISMATCH')||bad.stdout.includes('HDL_RING_ALL_PASS'))throw new Error('wrap mutant escaped or wrong rejection');
  console.log('HDL_RING_MUTATION_PASS detected=1');
}finally{rmSync(tmp,{recursive:true,force:true});}
