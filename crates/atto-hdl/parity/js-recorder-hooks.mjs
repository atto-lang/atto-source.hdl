// Preloaded with `node --import`: route imports of src/compiler.mjs through
// the recording wrapper, so every source the JS test suite compiles is
// captured as a parity case for the Rust compiler. The wrapper itself still
// imports the real module.
import {registerHooks} from 'node:module';

const here = new URL('.', import.meta.url);
const real = new URL('../../../src/compiler.mjs', import.meta.url).href;
const wrapper = new URL('js-recorder-compiler.mjs', here).href;

registerHooks({
  resolve(specifier, context, nextResolve) {
    const result = nextResolve(specifier, context);
    if (result.url === real && context.parentURL !== wrapper) return {...result, url: wrapper};
    return result;
  },
});
