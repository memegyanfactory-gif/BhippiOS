// Writes tests/page.json: what the page's own code (docs/vehicles/viewer/
// matgl.js and matlook.js) tells its shaders of some materials. The test
// `the_table_is_the_pages` compares ours with it. The materials and the first
// lines of their surfaces stand in the file too, so that it stays true while
// the library changes.
//
//     python docs/materials/pack.py
//     node crates/bhippi-material/tests/page.mjs
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import vm from 'node:vm';

const here = new URL('.', import.meta.url), root = new URL('../../../', here);
const read = (name) => readFileSync(new URL(name, root), 'utf8');
const window = {}, page = vm.createContext({ window, console, URL, document: { currentScript: null }, performance });
window.window = window;
for (const f of ['viewer/gl.js', 'viewer/glsl.js', 'viewer/matgl.js']) {
  // Pieces that some of these texts are made from come from other files.
  if (f.endsWith('glsl.js')) window.BV.TREE = window.BV.RAIN = window.BV.RUNS = '';
  vm.runInContext(read(`docs/vehicles/${f}`), page, { filename: f });
}
vm.runInContext(read('docs/vehicles/viewer/matlook.js'), page, { filename: 'matlook.js' });
vm.runInContext(read('docs/vehicles/data/materials.js'), page, { filename: 'materials.js' });

const { BV, MATERIALS } = window, all = [...MATERIALS.materials];
// Three everyday ones, and the first that uses each of the rarer words.
const LOOK = (m) => ({ ...MATERIALS.surfaces[m.layers[0].surface].look, ...m.layers[0].look }), has = (key) => (m) => LOOK(m)[key] !== undefined, lays = (lay) => (m) => (m.layers[0].lay || MATERIALS.surfaces[m.layers[0].surface].lay) === lay;
const kinds = ['glass', 'veil', 'thin', 'film', 'film_vary', 'sheen', 'scatter', 'aniso', 'f82', 'glow', 'coat', 'f0'].map(has).concat(['any', 'up', 'grain', 'own', 'top'].map(lays), [(m) => m.layers.length > 4, (m) => m.layers.some((l) => l.metal), (m) => m.layers.some((l) => l.turn), (m) => m.layers.some((l) => MATERIALS.surfaces[l.surface].picture)]);
const some = new Set(['steel-brushed', 'paint-machine', 'gold-polished'].filter((id) => all.some((m) => m.id === id))); for (const k of kinds) { const m = all.find(k); if (m) some.add(m.id); }
const files = readdirSync(new URL('crates/bhippi-material/library/', root), { recursive: true }).map(String);
const plain = (a) => [...a].map((x) => Number(x));
const out = { surfaces: {}, metals: {}, materials: [] };
for (const [k, m] of Object.entries(MATERIALS.metals)) out.metals[k] = [m.f0, m.f82];
for (const id of some) {
  const spec = all.find((m) => m.id === id), file = files.find((f) => f.replaceAll('\\', '/').endsWith(`/${id}.material.json`));
  if (!spec || !file) throw new Error(`There is no ${id}.`);
  const text = JSON.parse(read(`crates/bhippi-material/library/${file.replaceAll('\\', '/')}`)), tables = {};
  for (const [on, own, foreign] of [['any', false, true], ['shape', false, false], ['mapped', true, false]]) {
    Object.assign(BV.Look.prototype, { own, foreign });
    const look = new BV.Look({}, spec);
    tables[on] = { table: plain(look.u), glass: look.glass ? plain(look.glass) : null };
    look.free();
  }
  const tiles = spec.layers.map((l) => {
    const s = MATERIALS.surfaces[l.surface], { set, col } = BV.Painter.told(s, l), size = l.size || s.size;
    out.surfaces[l.surface] = read(`crates/bhippi-material/surfaces/${l.surface}.glsl`).split(/\r?\n/).filter((x) => x.startsWith('//!')).join('\n');
    return { set: plain(set), colors: plain(col), size, deep: (l.deep === undefined ? s.deep : l.deep) * (l.size ? size / s.size : 1) };
  });
  out.materials.push({ id, spec: text, on: tables, tiles });
}
writeFileSync(new URL('page.json', here), JSON.stringify(out) + '\n');
console.log(`${out.materials.length} materials, ${Object.keys(out.surfaces).length} surfaces`);
