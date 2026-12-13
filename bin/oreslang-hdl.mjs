#!/usr/bin/env node
// Positional-only prototype. Full command flags must use flags-2-env integration.
import {open,writeFile} from 'node:fs/promises';
import {constants as flags} from 'node:fs';
import {TextDecoder} from 'node:util';

const MAX_SOURCE_BYTES=128*1024;
async function readBoundedSource(path, exact=false) {
  // Protect CLI memory and avoid following symlink paths or hanging on FIFOs.
  const mask=flags.O_RDONLY|flags.O_NOFOLLOW|flags.O_NONBLOCK;
  const handle=await open(path,mask);
  try {
    const stat=await handle.stat();
    if(!stat.isFile() || stat.size>MAX_SOURCE_BYTES)
      throw new Error('HDL_SOURCE_LIMIT: input must be a regular file at most 128 KiB');
    const bytes=Buffer.alloc(MAX_SOURCE_BYTES+1);
    let offset=0;
    while(offset<bytes.length) {
      const {bytesRead}=await handle.read(bytes,offset,bytes.length-offset,offset);
      if(!bytesRead)break;
      offset+=bytesRead;
    }
    if(offset>MAX_SOURCE_BYTES)
      throw new Error('HDL_SOURCE_LIMIT: input grew beyond 128 KiB');
    const input=bytes.subarray(0,offset);
    if(exact && input.length>=3 && input[0]===0xef && input[1]===0xbb && input[2]===0xbf)
      throw new Error('HDL_INDEX_SOURCE: BOM cannot be erased from exact source identity');
    return new TextDecoder('utf-8',{fatal:true}).decode(input);
  }finally{
    await handle.close();
  }
}
import {compileSource,compileStrictSource} from '../src/compiler.mjs';
import {compileActorRegister} from '../src/actor-register-lowering.mjs';
import {compileBooleanReduction} from '../src/boolean_reduction.mjs';
import {emitIndexDeclarations} from '../src/index_declarations_v1.mjs';
const args=process.argv.slice(2),strict=args[0]==='--verify=strict',bool=args[0]==='--verify=bool';
const index=args[0]==='--index-facts-v1',actor=args[0]==='--verify=actor-register';
if(strict||bool||index||actor)args.shift();
if(args.length!==2||args[0].startsWith('--')||(!index&&args[1].startsWith('--'))){console.error('Usage: node bin/oreslang-hdl.mjs [--verify=strict|--verify=bool|--verify=actor-register] INPUT.atto OUTPUT.sv (legacy .ores accepted) or --index-facts-v1 INPUT.atto LOGICAL_UNIT');process.exitCode=2;}
else try{
  const [src,out]=args;
  if(index){
    process.stdout.write(emitIndexDeclarations(await readBoundedSource(src,true),out));
  }else{
  const {systemVerilog}=(actor?compileActorRegister:bool?compileBooleanReduction:strict?compileStrictSource:compileSource)(await readBoundedSource(src));
  await writeFile(out,systemVerilog,{flag:'wx'});
  console.log('Experimental RTL generated at '+out);
  }
}catch(e){console.error(e instanceof Error?e.message:'unrecognized failure');process.exitCode=1;}
