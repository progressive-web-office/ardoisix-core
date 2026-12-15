// SPDX-FileCopyrightText: 2026 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

/** Instantiate only bytes supplied by the host. This module never fetches. */
export async function createSourceTree(wasmBytes) {
  const {instance} = await WebAssembly.instantiate(wasmBytes, {});
  const {memory,st_input,st_run,st_output,st_clear} = instance.exports;
  if (!(memory instanceof WebAssembly.Memory) || [st_input,st_run,st_output,st_clear].some(f=>typeof f!=='function'))
    throw new TypeError('Invalid source-tree WebAssembly module');
  const encoder=new TextEncoder(), decoder=new TextDecoder('utf-8',{fatal:true});
  function call(request) {
    const data=encoder.encode(JSON.stringify(request));
    if (data.length>32*1024*1024) return {ok:false,error:'too_large'};
    const offset=st_input(data.length);
    if (!offset) return {ok:false,error:'too_large'};
    try {
      new Uint8Array(memory.buffer,offset,data.length).set(data);
      const length=st_run(), start=st_output();
      return JSON.parse(decoder.decode(new Uint8Array(memory.buffer,start,length)));
    } finally {st_clear();}
  }
  return Object.freeze({
    validate:entries=>call({operation:'validate',entries}),
    resolve:(entries,note,reference)=>call({operation:'resolve',entries,note,reference}),
    resolveWindowsImage:(entries,note,reference)=>call({operation:'resolve_windows_image',entries,note,reference}),
    prepare(entries) {
      const result=call({operation:'prepare',entries});
      if (!result.ok) return result;
      const id=result.value.index;
      let disposed=false;
      return {ok:true,index:Object.freeze({
        resolve(note,reference) {return disposed ? {ok:false,error:'missing_index'} : call({operation:'resolve_prepared',index:id,note,reference});},
        resolveWindowsImage(note,reference) {return disposed ? {ok:false,error:'missing_index'} : call({operation:'resolve_prepared_windows_image',index:id,note,reference});},
        dispose() {if (disposed) return;disposed=true;call({operation:'dispose',index:id});},
      })};
    },
  });
}
