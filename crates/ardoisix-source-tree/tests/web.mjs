// SPDX-FileCopyrightText: 2026 Progressive Web Office contributors
// SPDX-License-Identifier: AGPL-3.0-or-later
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createSourceTree} from '../web/source-tree.mjs';

const wasm=await readFile(process.argv[2]);
const tree=await createSourceTree(wasm);
const files=[{path:'Cafe\u0301/Notes/Lune.md',kind:'file'},{path:'Cafe\u0301/Images/Nuit claire.png',kind:'file'}];
assert.deepEqual(tree.validate(files),{ok:true,value:{entries:files}});
assert.deepEqual(tree.resolve(files,'Café/Notes/Lune.md','../Images/Nuit%20claire.png#ici'),{ok:true,value:{path:'Cafe\u0301/Images/Nuit claire.png',fragment:'ici'}});
assert.equal(tree.validate([{path:'Straße.md',kind:'file'},{path:'STRASSE.md',kind:'file'}]).error,'collision');
assert.equal(tree.resolve(files,'Café/Notes/Lune.md','%2e%2e/%2e%2e/%2e%2e/secret').error,'invalid_reference');
assert.equal(tree.resolve(files,'Café/Notes/Lune.md','https://example.test/x').error,'invalid_reference');
assert.deepEqual(tree.validate(files),{ok:true,value:{entries:files}});
const prepared=tree.prepare(files);
assert.equal(prepared.ok,true);
assert.deepEqual(prepared.index.resolve('Café/Notes/Lune.md','../Images/Nuit%20claire.png#ici'),{ok:true,value:{path:'Cafe\u0301/Images/Nuit claire.png',fragment:'ici'}});
assert.equal(prepared.index.resolve('Café/Notes/Lune.md','../Images/Nuit%20claire.png').ok,true);
const winFiles=[{path:'Cafe\u0301/Lune.md',kind:'file'},{path:'Cafe\u0301/Images/Nuit claire.png',kind:'file'}];
const win=tree.prepare(winFiles);
assert.deepEqual(win.index.resolveWindowsImage('Café/Lune.md','Images\\Nuit%20claire.png'),{ok:true,value:{path:'Cafe\u0301/Images/Nuit claire.png',fragment:null}});
for (const bad of ['Images%2fNuit.png','Images%5cNuit.png','../secret.png','..\\secret.png','C:\\a.png','\\\\server\\a.png'])
  assert.equal(win.index.resolveWindowsImage('Café/Lune.md',bad).error,'invalid_reference');
assert.equal(win.index.resolve('Café/Lune.md','Images\\Nuit%20claire.png').error,'invalid_reference');
win.index.dispose();
prepared.index.dispose();
assert.equal(prepared.index.resolve('Café/Notes/Lune.md','../Images/Nuit%20claire.png').error,'missing_index');
const indexes=Array.from({length:8},()=>tree.prepare(files));
assert.ok(indexes.every(item=>item.ok));
assert.equal(tree.prepare(files).error,'too_large');
indexes.forEach(item=>item.index.dispose());
assert.equal(tree.prepare(files).ok,true);
console.log('source-tree WASM JavaScript boundary: OK');
