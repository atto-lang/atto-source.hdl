import {compileTypedRecoverySource as compile} from '../src/compiler.mjs';
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
const fixture=process.argv[2];
assert(fixture);
const dir=mkdtempSync(join(tmpdir(),'hdl-source-recovery-'));
const src=n=>readFileSync(join(fixture,n+'.atto'),'utf8');
function emit(name,source){
  const rtl=compile(source);assert.equal(rtl,compile(source));
  const p=join(dir,name+'.sv');writeFileSync(p,rtl);return p;
}
function run(name,p,bench,args=[]){
  const executable=join(dir,name);
  execFileSync('iverilog',['-g2012','-s',name,'-o',executable,p,bench],{stdio:'inherit'});
  return execFileSync('vvp',[executable,...args],{encoding:'utf8',timeout:30000});
}
try{
  const rows=readFileSync(join(fixture,'expected.tsv'),'utf8').trimEnd().split('\n');
  assert.equal(rows.shift(),'case\tcategory\tvalue');assert.equal(rows.length,10);
  const seen=new Set();let count=0;
  for(const row of rows){
    const [n,category,expected]=row.split('\t');assert(/^[a-z-]+$/.test(n)&&!seen.has(n));seen.add(n);
    assert(['ok','divide-zero'].includes(category));
    const p=emit(n,src(n));const bench=join(dir,'closed.sv');
    const e=category==='ok'?BigInt.asUintN(64,BigInt(expected)).toString(16).padStart(16,'0'):null;
    writeFileSync(bench,`module closed_tb;
      reg signed [63:0] prior;
      wire signed [63:0] result; wire [1:0] status;
      atto_nested_recovery_ref dut(64'sd0,64'sd0,64'sd0,64'sd0,prior,result,status);
      initial begin
        for(integer i=0;i<3;i=i+1)begin
          prior=i==0?64'sh8000000000000000:i==1?64'sd73:64'sh7fffffffffffffff;
          #1;
          if(status !== 2'd${category==='ok'?0:2} || result !== ${e?"64'sh"+e:'prior'})$fatal(1,"bad result");
        end
        $display("CLOSED_PASS");$finish;
      end
    endmodule`);
    assert.match(run('closed_tb',p,bench),/CLOSED_PASS/);count+=3;
  }
  const p=emit('nested',src('nested'));
  const vectors=join(dir,'vectors');
  execFileSync('python3',['tests/formal/nested-recovery-oracle.py',vectors],{stdio:'inherit'});
  const out=run('nested_recovery_tb',p,'tests/formal/nested-recovery-tb.sv',['+vectors='+vectors]);
  assert.match(out,/HDL_NESTED_RECOVERY_RTL_PASS cases=85683/);
  const handler='}catch(e){if e is type ArithmeticOverflowError{return 73;}else{throw e;}}finally{}}';
  const bad=[
    'pub fnc main():int{try{return true;'+handler,
    'pub fnc main():int{try{return missing(1);'+handler,
    'fnc f(int a):int{return f(a);} pub fnc main():int{try{return f(1);'+handler,
    'pub fnc main():int{try{return 9223372036854775808;'+handler,
    'pub fnc main():int{try{return 1/0;}catch(e){if wrong is type ArithmeticOverflowError{return 73;}else{throw e;}}finally{}}',
    'pub fnc main():int{try{return 1/0;}catch(e){if e is type Error{return 73;}else{throw e;}}finally{}}',
    'pub fnc main():int{try{return 1/0;}catch(e){if e is type ArithmeticOverflowError{return 73;}else{throw e;}}finally{return 0;}}',
    'pub fnc main(int a,int b,int c,int d,int e):int{try{return a;'+handler,
    'pub fnc main():int{try{return 1;'+handler+' trailing',
    'pub fnc main():int{try{return 1/0;}catch(e){if e is type ArithmeticOverflowError{return 73;}else{return 99;}}finally{}}',
    'pub fnc main():int{try{return 1/0;}catch(e){if e is type ArithmeticOverflowError{return 73;}else{throw other;}}finally{}}',
  ];
  for(const s of bad)assert.throws(()=>compile(s),/HDL_TYPED_RECOVERY_V1:/);
  // Evaluation order: a left divide-zero beats right overflow, and vice versa.
  for(const [expression,status,value] of [['(1/0)+(9223372036854775807+1)',2,'prior'],['(9223372036854775807+1)+(1/0)',0,"64'sd73"]]){
    const rtl=emit('ordered','pub fnc main():int{try{return '+expression+';'+handler);
    const bench=join(dir,'ordered-bench.sv');
    writeFileSync(bench,`module ordered_tb;wire signed [63:0] result;wire [1:0] status;wire signed [63:0] prior=64'sd17;
      atto_nested_recovery_ref dut(64'sd0,64'sd0,64'sd0,64'sd0,prior,result,status);
      initial begin #1;if(status!==2'd${status}||result!==${value})$fatal(1,"order");$display("ORDER_PASS");$finish;end endmodule`);
    assert.match(run('ordered_tb',rtl,bench),/ORDER_PASS/);
  }
  console.log('HDL_SOURCE_RECOVERY_PASS dynamic=85683 closed='+count+' invalid='+bad.length+' order=2');
}finally{rmSync(dir,{recursive:true,force:true});}
