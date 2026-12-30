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
const some = ['aluminium-raw', 'car-dirty', 'diamond', 'soap-bubble', 'niobium-rainbow', 'denim-worn', 'mosaic-gold', 'paint-rusted', 'marble-rose', 'water-sea', 'oil-slick', 'bronze-statue', 'velvet-green', 'emerald', 'silk-blue'];
const files = readdirSync(new URL('crates/bhippi-material/library/', root), { recursive: true }).map(String);
const plain = (a) => [...a].map((x) => Number(x));
const out = { surfaces: {}, metals: {}, materials: [] };
for (const [k, m] of Object.entries(MATERIALS.metals)) out.metals[k] = [m.f0, m.f82];
for (const id of some) {
  const spec = all.find((m) => m.id === id), file = files.find((f) => f.replaceAll('\\', '/').endsWith(`/${id}.material.json`));
  if (!spec || !file) throw new Error(`There is no ${id}.`);
  const text = JSON.parse(read(`crates/bhippi-material/library/${file.replaceAll('\\', '/')}`)), tables = {};
  for (const own of [false, true]) {
    BV.Look.prototype.own = own;
    const look = new BV.Look({}, spec);
    tables[own] = { table: plain(look.u), glass: look.glass ? plain(look.glass) : null };
    look.free();
  }
  const tiles = spec.layers.map((l) => {
    const s = MATERIALS.surfaces[l.surface], { set, col } = BV.Painter.told(s, l), size = l.size || s.size;
    out.surfaces[l.surface] = read(`crates/bhippi-material/surfaces/${l.surface}.glsl`).split(/\r?\n/).filter((x) => x.startsWith('//!')).join('\n');
    return { set: plain(set), colors: plain(col), size, deep: (l.deep === undefined ? s.deep : l.deep) * (l.size ? size / s.size : 1) };
  });
  out.materials.push({ id, spec: text, plain: tables.false, own: tables.true, tiles });
}
writeFileSync(new URL('page.json', here), JSON.stringify(out) + '\n');
console.log(`${out.materials.length} materials, ${Object.keys(out.surfaces).length} surfaces`);
