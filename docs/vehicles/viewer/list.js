// The list on the left: vehicles, buildings, trees and bushes; in each the
// kinds, a search, the cards. Made for some hundreds of them: pictures load
// when they come into view, cards are kept, and the list stays where it was.
'use strict';
(() => {
  const BV = window.BV, { Ui, svg } = BV, { h, button, press, say, tag } = BV.dom;

  // The shelves, in their order (docs/vehicles/FLEET.md, "Categories").
  const CATS = (BV.CATS = [['sports', 'Race and sports cars'], ['cars', 'Sedans and everyday cars'], ['offroad', 'SUVs and off-roaders'], ['trucks', 'Trucks, vans and buses'], ['bikes', 'Bikes and scooters'], ['army', 'Tanks and army'], ['planes', 'Planes'], ['jets', 'Fighter jets'], ['helicopters', 'Helicopters'], ['space', 'Rockets, spaceships and UFOs'], ['flying', 'Flying cars'], ['boats', 'Boats and jet skis'], ['ships', 'Ships and warships'], ['machines', 'Work machines'], ['other', 'Everything else']]);
  const NAMES = Object.fromEntries(CATS), PLACE = Object.fromEntries(CATS.map(([k], i) => [k, i]));
  // The three sections. A card says its own (`section`); one that says nothing
  // is a vehicle. `one`, `many`, `near`: what a piece is called on the page.
  const SECTIONS = (BV.SECTIONS = {
    vehicles: { name: 'Vehicles', one: 'vehicle', many: 'vehicles', near: 'car', all: 'All vehicles', kinds: 'Kinds of vehicle' },
    buildings: { name: 'Buildings', one: 'building', many: 'buildings', near: 'building', all: 'All buildings', kinds: 'Kinds of building' },
    plants: { name: 'Trees and bushes', one: 'plant', many: 'plants', near: 'plant', all: 'All trees and bushes', kinds: 'Kinds of plant' },
  });
  BV.sectionOf = (v) => { const s = String((v && v.section) || 'vehicles').toLowerCase(); return s in SECTIONS ? s : /build|house/.test(s) ? 'buildings' : /plant|tree|bush|shrub/.test(s) ? 'plants' : 'vehicles'; };
  BV.words = (v) => SECTIONS[BV.sectionOf(v)];
  // Buildings and plants name their shelves themselves: the word on the card is
  // the shelf, its sign is found by what the word says.
  const SIGNS = {
    buildings: [[/home|house|villa|cottage|bungalow|cabin/, 'b_home'], [/flat|apart|block|resident|housing/, 'b_flats'], [/tower|sky|high|office|city/, 'b_tower'], [/shop|store|market|cafe|restaurant|retail|bar|street/, 'b_shop'], [/castle|fort|palace|histor|old|ancient|medieval|ruin|landmark/, 'b_castle'], [/church|temple|mosque|cathedral|worship|sacred|relig|pagoda|shrine/, 'b_church'], [/farm|barn|rural|country|mill/, 'b_farm'], [/work|industr|factor|ware|plant|power|storage/, 'b_works'], [/public|civic|school|hospital|museum|station|town|hall|culture|sport/, 'b_public'], [/small|shed|garage|kiosk|hut|stall|street furniture/, 'b_small'], [/bridge|road|infra|transport|harbour|port/, 'b_bridge']],
    plants: [[/broad|decid|leaf|park/, 's_plants'], [/conif|needle|pine|fir|spruce|evergreen/, 't_conifer'], [/palm|tropic|jungle/, 't_palm'], [/bush|shrub|hedge/, 't_bush'], [/fruit|orchard|berr|blossom/, 't_fruit'], [/flower|garden|bloom/, 't_flower'], [/grass|reed|fern|ground|crop/, 't_grass'], [/cact|desert|succul/, 't_cactus'], [/dead|bare|stump|winter/, 't_bare'], [/climb|ivy|vine/, 't_vine']],
  };
  const NAMED = { buildings: { homes: 'Homes', flats: 'Blocks of flats', shops: 'Shops and cafes', offices: 'Offices', towers: 'Towers', public: 'Public buildings', worship: 'Temples and churches', castles: 'Castles and palaces', works: 'Works and halls', farms: 'Farms', small: 'Small ones', other: 'Everything else' }, plants: { broadleaf: 'Broadleaf trees', conifers: 'Conifers', palms: 'Palms', bushes: 'Bushes', hedges: 'Hedges', fruit: 'Fruit trees', flowers: 'Flowers', grasses: 'Grasses and ferns', cacti: 'Cacti', other: 'Everything else' } };
  const kindName = (sec, k) => (sec === 'vehicles' ? NAMES[k] : NAMED[sec][k] || k.charAt(0).toUpperCase() + k.slice(1).replace(/[-_]+/g, ' ')), kindSign = (sec, k) => (sec === 'vehicles' ? 'k_' + k : (SIGNS[sec].find(([re]) => re.test(k)) || [0, 's_' + sec])[1]);
  Object.assign(BV.ICON, {
    s_vehicles: BV.ICON.side, s_buildings: '<path d="M4.500 20.300V6a1.500 1.500 0 0 1 1.500-1.500h6A1.500 1.500 0 0 1 13.500 6v14.300M13.500 10.300h4.500a1.500 1.500 0 0 1 1.500 1.500v8.500M2.700 20.300h18.600M7.700 8.300h2.600M7.700 12h2.600M7.700 15.700h2.600M16.300 13.800h.4M16.300 17.200h.4"/>', s_plants: '<path d="M12 3c2.700 0 4.700 1.600 5.200 3.900 1.800.7 3 2.200 3 4.100 0 2.500-2 4.300-4.600 4.300H8.400c-2.600 0-4.600-1.800-4.600-4.300 0-1.900 1.200-3.400 3-4.100C7.300 4.600 9.300 3 12 3zM12 21v-9.700M12 15.300l-2.700-2.500M12 13.500l2.300-2.200M8.300 21h7.400"/>',
    b_home: '<path d="M3 11.700L12 4l9 7.700M5.500 9.800v9a1.500 1.500 0 0 0 1.500 1.500h10a1.500 1.500 0 0 0 1.500-1.500v-9M9.900 20.300v-5a1 1 0 0 1 1-1h2.200a1 1 0 0 1 1 1v5"/>', b_flats: '<rect x="5" y="3.500" width="14" height="16.800" rx="1.700"/><path d="M8.300 7.300h2.200M13.500 7.300h2.200M8.300 11h2.200M13.500 11h2.200M8.300 14.700h2.200M13.500 14.700h2.200M2.800 20.300h18.400"/>', b_tower: '<path d="M7.500 20.300V8.200L12 5.300l4.500 2.900v12.100M12 5.300V2.700M3.500 20.300h17M10.500 10.800h3M10.500 13.900h3M10.500 17h3"/>',
    b_shop: '<path d="M4.700 10.900v7.900a1.500 1.500 0 0 0 1.500 1.500h11.600a1.500 1.500 0 0 0 1.500-1.500v-7.900M3.200 8.600L5 4.300h14l1.800 4.300a2.200 2.200 0 0 1-4.400.300 2.200 2.200 0 0 1-4.400 0 2.200 2.200 0 0 1-4.400 0 2.200 2.200 0 0 1-4.400-.300zM9.500 20.300v-4.900h5v4.900"/>', b_castle: '<path d="M4 20.300V4.800h2.500v2h2.500v-2h1.800v5h2.400v-5H15v2h2.500v-2H20v15.500zM10 20.300v-3.600a2 2 0 0 1 4 0v3.600"/>', b_church: '<path d="M12 2.500v4.300M10.300 4.200h3.400M12 6.800l-4 4.400v9.100M12 6.800l4 4.400v9.100M8 14.300l-4 2.400v3.600M16 14.300l4 2.400v3.600M2.800 20.300h18.400M10.500 20.300v-3.500a1.500 1.500 0 0 1 3 0v3.500"/>',
    b_farm: '<path d="M3.500 20.300v-8.500L6.700 6.500 12 3.800l5.300 2.700 3.200 5.300v8.500zM8.300 20.300v-6.500h7.400v6.500M8.300 13.800l7.400 6.500M15.700 13.800l-7.400 6.500M10.700 9.700h2.600"/>', b_works: '<path d="M3.500 20.300v-9.700l4.800 2.900v-2.900l4.800 2.900V4.700h3.600l.9 8.800h2.900v6.800zM7.300 16.800h.01M11.500 16.800h.01M15.700 16.800h.01"/>', b_public: '<path d="M3.300 8.900L12 4l8.700 4.900zM5.700 9v8M9.900 9v8M14.100 9v8M18.300 9v8M4 17h16M2.800 20.300h18.400"/>', b_small: '<path d="M5.300 9.900v10.400M18.700 9.900v10.400M3.300 9.900l2.500-5h12.400l2.500 5zM2.800 20.300h18.400M9.500 20.300v-6h5v6"/>', b_bridge: '<path d="M2.500 15.300h19M6 19.300v-4M18 19.300v-4M2.500 11.700c5 0 4.300-6 9.500-6s4.500 6 9.500 6M8 15.300V8.200M12 15.300V5.700M16 15.300V8.200"/>',
    t_conifer: '<path d="M12 2.800l4 5.400h-2.300l3.600 4.700H15l3.800 4.700H5.200L9 12.900H6.700l3.600-4.700H8zM12 17.600V21M8.800 21h6.400"/>', t_palm: '<path d="M12.300 9.300C13 13 12.600 17 11 21M12.300 9.300C10.500 6 7 5.300 3.800 7.200c3.300.2 6.300.6 8.500 2.100zM12.300 9.300c-3.300-.1-6 1.500-6.800 4.700 2-2 4.300-3.700 6.800-4.700zM12.300 9.300c1.300-3.500 4.500-4.800 8-3.300-3.200.5-6 1.300-8 3.300zM12.300 9.300c3.200-.4 6.100.8 7.300 4-2.100-1.900-4.600-3.400-7.300-4zM12.300 9.300c-.7-2.600.1-4.900 2.300-6.300M7.500 21h7.300"/>', t_bush: '<path d="M4.800 19.500a3.900 3.900 0 0 1-.6-7.300 4 4 0 0 1 4-4.900 4.600 4.600 0 0 1 8.300.6 3.900 3.900 0 0 1 3.500 5 3.600 3.600 0 0 1-1 6.600zM9 19.500v-3.700M9 15.800l-1.600-1.600M14.500 19.500v-5.200M14.500 16.300l1.900-1.800"/>', t_fruit: '<path d="M12 3c2.700 0 4.700 1.600 5.200 3.900 1.800.7 3 2.200 3 4.100 0 2.500-2 4.300-4.600 4.300H8.400c-2.600 0-4.600-1.800-4.600-4.300 0-1.900 1.200-3.400 3-4.100C7.300 4.600 9.300 3 12 3zM12 21v-5.700M8.300 21h7.400"/><circle cx="8.700" cy="10.700" r="1.200"/><circle cx="12.600" cy="7.600" r="1.200"/><circle cx="15.300" cy="11.500" r="1.200"/>',
    t_flower: '<circle cx="12" cy="8.500" r="2"/><path d="M12 6.500c-1.700-2.700-.6-4 0-4s1.700 1.300 0 4zM13.900 7.900c2-2.400 3.600-1.800 3.800-1.200.2.600-.6 2.100-3.800 1.200zM13.200 10.100c2.900 1.200 2.800 2.900 2.300 3.200-.5.400-2.200 0-2.300-3.200zM10.800 10.100c-.1 3.200-1.800 3.600-2.300 3.200-.5-.3-.6-2 2.300-3.200zM10.100 7.900c-3.200.9-4-.6-3.800-1.200.2-.6 1.800-1.200 3.800 1.200zM12 13.500V21M12 18.500c-1.300-2.300-3.200-2.600-4.600-2.300.4 1.600 2 3 4.600 2.300z"/>', t_grass: '<path d="M12 20.500c0-6-.4-11 1.800-16M12 20.500c-.5-5-2-9-5-11.500M12 20.500c.7-4.500 2.700-8 6-10M12 20.500c-2-3-4.600-4.700-8-5.300M12 20.500c1.800-2.500 4.500-3.900 8-4M4 20.500h16"/>', t_cactus: '<path d="M9.500 20.500V6a2.500 2.500 0 0 1 5 0v14.500M9.500 15.500H7.300A2.300 2.300 0 0 1 5 13.200v-2.700M14.500 13h2.200A2.300 2.300 0 0 0 19 10.700V8M6 20.500h12M12 7.500v2M12 13v2"/>', t_bare: '<path d="M12 21V9.500M12 16l-4.500-4V7.500M7.500 12L4.300 10.800M12 13l4.800-4V5M16.800 9l3-.7M12 9.500L9.800 6V3M12 9.500l1.800-5M8.300 21h7.400"/>', t_vine: '<path d="M6 21c0-5 9-4 9-9S8.500 8.500 9.500 3M15 12c1.300-2.700 3.300-3 5-2.500-.3 2-2.200 3.500-5 2.500zM10.700 15.800c-2.800.6-4.300-.8-4.700-2.600 2-.2 4 .3 4.700 2.600zM9.300 5.500c1.700-2.300 3.500-2.300 5-1.500-.7 1.700-2.500 2.700-5 1.500z"/>',
    k_all: BV.ICON.all, k_cars: BV.ICON.side, k_other: BV.ICON.front34.replace(/<path[^>]*stroke="none"\/>/, ''),
    k_sports: '<path d="M8.700 16h6.500M4 15.900c-.9 0-1.500-.5-1.500-1.300v-1.500c0-.8.500-1.300 1.300-1.500l2.700-.7 2.300-1.500c.6-.4 1.200-.6 1.900-.6h1.700c.8 0 1.500.2 2.200.6l2.900 1.800 3 .7c.8.2 1.300.8 1.300 1.600v1.100c0 .8-.500 1.300-1.300 1.300"/><circle cx="6.500" cy="16.100" r="2.200"/><circle cx="17.500" cy="16.100" r="2.200"/><path d="M1.900 7.700h3.300M3.500 7.700v3.800"/>',
    k_offroad: '<path d="M3.600 15.300V8.200c0-.9.600-1.500 1.500-1.500h7.700c.6 0 1.100.3 1.500.8l2.500 3.500 3 .7c.8.200 1.300.8 1.300 1.500v2.100M9.500 15.700h5M3.600 11.100h13M9.700 6.900v4.100"/><circle cx="6.700" cy="16.300" r="2.600"/><circle cx="17.300" cy="16.300" r="2.600"/>',
    k_trucks: '<path d="M3.700 16c-.7 0-1.200-.5-1.200-1.200V6.700c0-.7.500-1.200 1.200-1.200h9.600c.7 0 1.200.5 1.200 1.200V16M14.500 9.200h3.200c.5 0 1 .3 1.200.7l2.300 3.500c.2.300.3.600.3.900v.6c0 .7-.4 1.100-1.100 1.100M8.900 16h5.800"/><circle cx="6.700" cy="16.500" r="2.100"/><circle cx="17.500" cy="16.500" r="2.100"/>',
    k_bikes: '<circle cx="5.600" cy="15.800" r="3.500"/><circle cx="18.400" cy="15.800" r="3.500"/><path d="M5.600 15.800l3.900-5.300h5.300M12.600 15.800H5.600M12.600 15.800l2.700-4.800M18.400 15.800L14.300 6.700h2.900M6.700 9.300h3.700"/>',
    k_army: '<rect x="2.500" y="11.700" width="19" height="6.600" rx="3.300"/><path d="M6.500 11.700l1.300-3.500c.3-.6.800-1 1.500-1h4.300c.7 0 1.200.4 1.500 1l1.300 3.500M15.300 8.700H22"/><path d="M6.300 15h.01M10.100 15h.01M13.900 15h.01M17.700 15h.01" stroke-width="2.300"/>',
    k_planes: '<path d="M12 2.800c.9 0 1.600 1 1.600 2.600v4l7 4.200v2l-7-2.100v4.200l2.300 1.700V21L12 19.900 8.100 21v-1.600l2.300-1.700v-4.200l-7 2.100v-2l7-4.200v-4c0-1.600.7-2.600 1.600-2.600z"/>',
    k_jets: '<path d="M12 2.500l1.500 4.300.5 3.900 6.700 6v1.900l-5.400-.8-1.100 3.700H9.800l-1.100-3.700-5.400.8v-1.900l6.700-6 .5-3.900z"/><path d="M12 7.500v3"/>',
    k_helicopters: '<path d="M5 4.800h14.500M12.200 4.800v2.600M8.200 10.600l-5-1V7.200M8.200 10.600c.5-2 2.100-3.200 4-3.200 3.900 0 7.100 2.700 7.100 6 0 1.500-1 2.400-2.600 2.400h-4.300c-1.900 0-3.200-1-3.600-2.700zM14 7.700v2.800c0 .6.400 1 1 1h3.800M8.700 19.200h9.500M11.300 15.800v3.400M15.700 15.800v3.400"/>',
    k_space: '<path d="M12 2.700c2.800 2.300 4.200 5.300 4.200 8.900 0 1.700-.3 3.300-.8 4.800H8.600c-.5-1.500-.8-3.100-.8-4.800 0-3.600 1.400-6.600 4.200-8.900zM7.900 12.200l-2.900 3v4l3.300-2M16.100 12.200l2.900 3v4l-3.300-2M10.400 19.300l1.600 2 1.600-2"/><circle cx="12" cy="9.500" r="1.700"/>',
    k_flying: '<path d="M7.300 12.600l1.700-2.700c.4-.6.900-.9 1.600-.9h2.800c.7 0 1.200.3 1.600.9l1.700 2.700"/><rect x="5.800" y="12.600" width="12.400" height="4" rx="2"/><path d="M1.800 10.500h5M17.200 10.500h5M4.300 10.500v4.100h1.500M19.700 10.500v4.100h-1.500M9 20.200h.01M12 20.200h.01M15 20.200h.01"/>',
    k_boats: '<path d="M2.500 12.500h19l-2.500 4.200c-.3.500-.8.800-1.400.8H6.400c-.7 0-1.300-.4-1.600-1zM7 12.500l2-4.200h4.300l3.900 4.200M2.800 20.800c1.500 0 1.500-1 3.100-1s1.500 1 3 1 1.500-1 3.100-1 1.500 1 3 1 1.500-1 3.100-1 1.500 1 3.100 1"/>',
    k_ships: '<path d="M1.800 14h20.400l-2 4.700c-.2.500-.7.800-1.200.8H5.500c-.6 0-1.200-.4-1.400-1zM6 14v-3.200h3.300V7.600h4.200v3.200h3.300V14M11.400 7.600V3.500M9.300 5.200h4.200M16.800 12.200h4"/>',
    k_machines: '<rect x="2.800" y="16.300" width="11.400" height="4.200" rx="2.100"/><path d="M4.800 16.300V11c0-.6.500-1.100 1.100-1.100h3.200c.5 0 .9.200 1.100.7l1.900 3.500v2.200M10.700 11.400L15.500 4.500l4.700 6M20.200 10.500l1.300 3.300c-1.900.8-3.600.4-4.700-1.100z"/>',
    search: '<circle cx="10.800" cy="10.800" r="6.300"/><path d="M15.500 15.500l4.500 4.500"/>', rows: '<rect x="3.800" y="4.500" width="6" height="6" rx="1.500"/><rect x="3.800" y="13.500" width="6" height="6" rx="1.500"/><path d="M13.500 6h6.700M13.500 9h4M13.500 15h6.700M13.500 18h4"/>', tiles_: '<rect x="4" y="4" width="16" height="9.500" rx="2"/><path d="M4 17.200h9M4 20.500h6"/>',
  });
  // Until a file says its shelf: the first fifteen, and the cars Codex made.
  const FIRST = { supercar: 'sports', hypercar: 'sports', 'gt-coupe': 'sports', 'race-gt': 'sports', formula: 'sports', muscle: 'sports', 'hatch-rally': 'sports', 'sedan-lux': 'cars', 'sedan-sport': 'cars', 'suv-lux': 'offroad', 'suv-box': 'offroad', 'offroad-4x4': 'offroad', suv: 'offroad', pickup: 'trucks', semi: 'trucks', 'truck-6x6': 'trucks' };
  BV.catOf = (v) => (BV.sectionOf(v) !== 'vehicles' ? String(v.category || 'other').toLowerCase() : v.category in NAMES ? v.category : FIRST[v.id.replace(/^codex-|-test$/g, '')] || 'other');
  BV.catName = (v) => kindName(BV.sectionOf(v), BV.catOf(v)); BV.catSign = (v) => kindSign(BV.sectionOf(v), BV.catOf(v));

  const P = Ui.prototype, MAKER = { claude: 'Only made by Claude', codex: 'Only made by Codex', pairs: 'Pairs: the same car by both' };

  // ---- pictures
  P.readThumbs = function () { try { return JSON.parse(localStorage.getItem('bhippi-vehicle-thumbs')) || {}; } catch (e) { return {}; } };
  P.thumbOf = function (v) { const t = this.thumbs[v.id]; return v.thumb || (t && t.b === v.bytes ? t.u : null); };
  P.keepThumb = function (i) {
    const s = this.app.slots[i], v = this.app.entry(s.id), c = s.car; if (!v || !c || c.entry !== v || this.thumbOf(v) || s.place.name !== 'studio' || c.paint || Object.values(c.level).some(Boolean) || c.own.length || c.sway || c.poseN || c.lift || (c.swims && !c.water)) return;
    const u = this.app.thumb(i); if (!u) return; this.thumbs[v.id] = { b: v.bytes, u }; try { localStorage.setItem('bhippi-vehicle-thumbs', JSON.stringify(this.thumbs)); } catch (e) { /* no room: only for now */ }
    for (const im of [...this.root.querySelectorAll(`[data-thumb="${CSS.escape(v.id)}"]`), ...[this.cards.get(v.id)].filter(Boolean).map((e) => e.firstChild)]) this.paintThumb(im, u);
  };
  P.paintThumb = function (e, u) { let im = e.querySelector('img'); if (!im) { im = h('img', { alt: '', decoding: 'async', draggable: false }); im.addEventListener('load', () => e.classList.add('has')); im.addEventListener('error', () => { const of = im.of, n = ++im.n; if (n > 4 || of.startsWith('data:')) im.remove(); else setTimeout(() => { if (im.of === of) im.src = of + '?' + n; }, 200 * n); }); e.append(im); } if (im.of !== u) { im.of = u; im.n = 0; im.src = u; } };
  P.thumb = function (v, cls = '', list = false) {
    const e = h('div', { class: 'thumb ' + cls, 'data-thumb': v.id, html: svg(BV.catSign(v), 28) });
    if (!this.looks) { const go = (es, o) => { for (const x of es) if (x.isIntersecting) { o.unobserve(x.target); const w = this.app.entry(x.target.dataset.thumb), u = w && this.thumbOf(w); if (u) this.paintThumb(x.target, u); } }; this.looks = [new IntersectionObserver(go), new IntersectionObserver(go, { root: this.elCards, rootMargin: '500px 0px' })]; }
    this.looks[list ? 1 : 0].observe(e); return e;
  };

  // ---- what is shown
  P.fits = function (v, but = '') {
    if (BV.sectionOf(v) !== this.sec) return false; if (but !== 'cat' && this.cat !== 'all' && BV.catOf(v) !== this.cat) return false; if (this.by === 'pairs' ? !this.inPair.has(v.id) : this.by && v.maker !== this.by) return false; if (!this.words.length) return true;
    let t = this.hay.get(v.id); if (t === undefined) { t = [v.name, v.kind, v.about, BV.catName(v), BV.MAKERS[v.maker], v.id].filter(Boolean).join(' ').toLowerCase(); this.hay.set(v.id, t); } return this.words.every((w) => t.includes(w));
  };
  P.pairsOf = function () { const m = new Map(); for (const v of this.app.list) if (v.pair) { const p = m.get(v.pair) || {}; p[v.maker] = v; m.set(v.pair, p); } return [...m].filter(([, p]) => p.claude && p.codex); };
  // The kinds a section holds: those of vehicles in their order, others as the
  // numbers on the cards (`order`) put them.
  P.catsOf = function (sec) { const some = [...new Set(this.app.list.filter((v) => BV.sectionOf(v) === sec).map(BV.catOf))]; return sec === 'vehicles' ? some.sort((a, b) => PLACE[a] - PLACE[b]) : some.sort((a, b) => (a === 'other') - (b === 'other')); };
  // Shelf by shelf, as they stand in the list.
  P.shelves = function () { const m = new Map(this.catsOf(this.sec).map((k) => [k, []])); for (const v of this.app.list) if (this.fits(v)) m.get(BV.catOf(v)).push(v); return [...m].filter(([, l]) => l.length); };
  P.shown = function () { return this.shelves().flatMap(([, l]) => l); };

  P.buildList = function () {
    this.sec = 'vehicles'; this.kept = {}; this.cat = 'all'; this.by = ''; this.words = []; this.hay = new Map(); this.cards = new Map(); this.spots = new Map(); this.inPair = new Set(this.pairsOf().flatMap(([, p]) => [p.claude.id, p.codex.id])); try { this.dense = localStorage.getItem('bhippi-vehicle-rows') === '1'; } catch (e) { this.dense = false; }
    this.elRail = h('nav', { class: 'rail' }); this.elCards = h('div', { class: 'cards' });
    // A section shows its button once it holds something; one alone needs none.
    const full = Object.keys(SECTIONS).map((k) => [k, this.app.list.filter((v) => BV.sectionOf(v) === k).length]).filter(([, n]) => n); this.elSecs = h('nav', { class: 'secs', 'aria-label': 'Sections' }, full.map(([k, n]) => h('button', { type: 'button', class: 'sec', tip: SECTIONS[k].name, 'data-sec': k, html: svg('s_' + k, 18) + `<span>${n}</span>`, onclick: () => this.pickSection(k) }))); this.elSecs.hidden = full.length < 2;
    this.elBy = h('div', { class: 'by' }, ['claude', 'codex', 'pairs'].map((k) => h('button', { type: 'button', class: 'ib', 'data-by': k, html: k === 'pairs' ? svg('pairs') : `<i class="shape ${k}"></i>`, onclick: () => this.pickList({ by: this.by === k ? '' : k }) })));
    this.elFind = h('input', { type: 'text', placeholder: 'Search', spellcheck: false, autocomplete: 'off', 'aria-label': 'Search by name, kind or words', oninput: () => this.pickList({ words: this.elFind.value }) });
    this.elFind.addEventListener('keydown', (e) => { if (e.key === 'Enter') { const v = this.shown()[0]; if (v) this.open(v.id); } else if (e.key === 'Escape' && this.elFind.value) { e.stopPropagation(); this.pickList({ words: '' }); } });
    this.bWipe = button('close', 'Clear the search', () => { this.pickList({ words: '' }); this.elFind.focus(); }, { size: 13 }); this.bRows = button('rows', '', () => { this.dense = !this.dense; try { localStorage.setItem('bhippi-vehicle-rows', this.dense ? '1' : '0'); } catch (e) { /* only for now */ } this.fillList(true); });
    this.elCount = h('span', { class: 'count' }); this.elName = h('h1', {});
    this.elList.append(this.elSecs, h('div', { class: 'lower' }, this.elRail, h('div', { class: 'shelf' }, h('header', {}, this.elName, this.elCount, h('span', { class: 'grow' }), this.elBy), h('div', { class: 'seek' }, h('label', { class: 'find', html: svg('search', 15) }, this.elFind, this.bWipe), this.bRows), this.elCards)));
    this.turnTo('vehicles');
  };
  // Another section: its kinds, and the choice it was left with.
  P.turnTo = function (sec, q = this.kept[sec] || {}) {
    const S = SECTIONS[sec], a = this.app, cats = this.catsOf(sec); this.sec = sec; this.cat = cats.includes(q.cat) ? q.cat : 'all'; this.by = q.by in MAKER ? q.by : ''; this.elFind.value = q.find || ''; this.words = this.elFind.value.toLowerCase().split(/\s+/).filter(Boolean);
    this.elName.textContent = S.name; this.elRail.setAttribute('aria-label', S.kinds); this.elBy.hidden = !a.list.some((v) => v.maker === 'codex' && BV.sectionOf(v) === sec); if (this.elBy.hidden) this.by = ''; for (const b of this.elSecs.children) press(b, b.dataset.sec === sec);
    this.elRail.replaceChildren(...['all', ...cats].map((k) => h('button', { type: 'button', class: 'cat', tip: k === 'all' ? S.all : kindName(sec, k), 'data-cat': k, html: svg(k === 'all' ? 'k_all' : kindSign(sec, k), 19) + '<span></span>', onclick: () => this.pickList({ cat: this.cat === k ? 'all' : k }) }))); this.elRail.scrollTop = 0; this.fillList();
  };
  // Pressed: what one looked at there last comes back, or its first piece.
  P.pickSection = function (sec) {
    if (sec === this.sec) return; const a = this.app; this.leave(); this.turnTo(sec); const was = (this.kept[sec] || {}).id, to = a.entry(was) || this.shown()[0]; if (to) { if (a.comparing) a.single(to.id); else a.show(to.id, 0); this.reveal(); } this.address();
  };
  P.leave = function () { const s = this.app.slots[this.app.active]; this.kept[this.sec] = { cat: this.cat, by: this.by, find: this.elFind.value, id: s && s.id }; };
  P.listKey = function () { return [this.sec, this.cat, this.by, this.words.join(' '), this.dense].join('|'); };
  // One of: cat, by, words. The address keeps it.
  P.pickList = function (q) {
    if ('cat' in q) this.cat = this.catsOf(this.sec).includes(q.cat) ? q.cat : 'all'; if ('by' in q) this.by = q.by in MAKER ? q.by : ''; if ('words' in q) { if (this.elFind.value !== q.words) this.elFind.value = q.words; this.words = q.words.toLowerCase().split(/\s+/).filter(Boolean); }
    this.fillList(); this.address();
  };
  P.card = function (v) {
    let e = this.cards.get(v.id); if (e) return e;
    e = h('button', { class: 'item', type: 'button', 'data-id': v.id, onclick: () => this.open(v.id) }, this.thumb(v, '', true), h('span', { class: 'mark' }), h('span', { class: 'beside', tip: 'Show beside the one in view', html: svg('compare', 15), onclick: (x) => { x.stopPropagation(); this.beside(v.id); } }), h('span', { class: 'words' }, h('b', {}, v.name), v.kind && v.kind !== v.name ? h('small', {}, v.kind) : null), tag(v.maker, true));
    this.cards.set(v.id, e); return e;
  };
  P.fillList = function (stay) {
    const all = this.app.list, n = {}, by = { claude: 0, codex: 0 }, S = SECTIONS[this.sec]; for (const v of all) { if (BV.sectionOf(v) !== this.sec) continue; if (this.fits(v, 'cat')) { n.all = (n.all || 0) + 1; const k = BV.catOf(v); n[k] = (n[k] || 0) + 1; } by[v.maker]++; }
    for (const b of this.elRail.children) { const k = b.dataset.cat; press(b, k === this.cat); b.lastChild.textContent = n[k] || 0; b.classList.toggle('nil', !n[k]); }
    for (const b of this.elBy.children) { const k = b.dataset.by; press(b, k === this.by); say(b, `${MAKER[k]} (${k === 'pairs' ? this.inPair.size / 2 : by[k]})`); }
    const shelves = this.shelves(), many = shelves.reduce((s, [, l]) => s + l.length, 0); this.elCount.textContent = many; this.bWipe.hidden = !this.elFind.value; this.elCards.classList.toggle('dense', this.dense); this.bRows.innerHTML = svg(this.dense ? 'tiles_' : 'rows'); say(this.bRows, this.dense ? 'Large pictures' : 'Small pictures, more on one page');
    const head = (text, count, more) => h('h2', { class: 'shelfname' }, h('span', {}, text), more || h('i', {}, String(count))); let out;
    if (this.by === 'pairs') out = this.pairsOf().filter(([, p]) => this.fits(p.claude) || this.fits(p.codex)).flatMap(([k, p]) => [head(BV.pairName(k), 2, button('compare', 'Show both side by side', () => this.app.compare(p.claude.id, p.codex.id), { size: 15 })), this.card(p.claude), this.card(p.codex)]);
    else out = shelves.flatMap(([k, l]) => [head(kindName(this.sec, k), l.length), ...l.map((v) => this.card(v))]);
    if (!out.length) out = [h('div', { class: 'nothing', html: svg('search', 22) }, h('b', {}, 'Nothing found'), h('small', {}, this.words.length ? `No ${S.one} fits “${this.elFind.value.trim()}”${this.cat === 'all' ? '' : ' here'}.` : `No ${S.one} fits this choice.`), button('undo', `Show all ${S.many} again`, () => this.pickList({ cat: 'all', by: '', words: '' }), { label: 'Show all', class: 'words' }))];
    // Every choice keeps the place it was left at.
    if (this.shelf !== undefined) this.spots.set(this.shelf, this.elCards.scrollTop); this.shelf = this.listKey(); this.elCards.replaceChildren(...out); this.syncList(); if (stay) this.reveal(); else this.elCards.scrollTop = this.spots.get(this.shelf) || 0;
  };
  P.syncList = function () {
    if (!this.elCards) return; const slots = this.app.slots, ids = slots.map((s) => s.id);
    for (const [id, e] of this.cards) {
      const i = ids.indexOf(id), s = slots[i], on = i >= 0, busy = on && (s.busy || !!s.bake) && !(s.car && s.car.entry.id === id); if (e.was !== on + '' + busy) { e.was = on + '' + busy; e.classList.toggle('on', on); e.classList.toggle('busy', busy); }
      const q = this.notes.of(id), has = this.notes.has(id), said = has ? q.stars || 'x' : ''; if (e.said !== said) { e.said = said; const m = e.children[1]; m.classList.toggle('on', has); m.innerHTML = q.stars ? svg('star', 11) + q.stars : has ? svg('talk', 11) : ''; }
    }
    const first = ids.join(); if (this.inView !== first) { this.inView = first; this.address(); }
  };
  P.reveal = function (smooth) { const e = this.cards.get(this.app.slots[this.app.active].id); if (e && e.isConnected) { const b = e.getBoundingClientRect(), c = this.elCards.getBoundingClientRect(), top = b.top - c.top - 34, end = b.bottom - c.bottom + 10; if (top < 0 || end > 0) this.elCards.scrollBy({ top: top < 0 ? top : end, behavior: smooth ? 'smooth' : 'instant' }); } };
  P.open = function (id) { const sec = BV.sectionOf(this.app.entry(id)); if (sec !== this.sec) { this.leave(); this.turnTo(sec, {}); } if (this.app.comparing) this.app.show(id, this.app.active, true); else this.app.show(id, 0); if (this.small) { this.listOpen = false; this.layout(); } };
  P.beside = function (id) { const s = this.app.slots, now = s[0].id; if (this.app.comparing) this.app.show(id, 1 - this.app.active, true); else if (now === id) this.toast('info', 'This one is in view already.'); else this.app.compare(now, id); };
  P.step = function (by) { let l = this.by === 'pairs' ? this.pairsOf().flatMap(([, q]) => [q.claude, q.codex]) : this.shown(); if (!l.length) l = this.app.list.filter((v) => BV.sectionOf(v) === this.sec); const id = this.app.slots[this.app.active].id, i = l.findIndex((v) => v.id === id), v = i < 0 ? l[0] : l[(i + by + l.length) % l.length]; if (v) { this.open(v.id); this.reveal(true); } };

  // ---- the address keeps the choice, so that a link opens it again
  P.address = function () {
    if (!this.linked) return; const s = this.app.slots, q = new URLSearchParams(); if (this.sec !== 'vehicles') q.set('sec', this.sec); if (this.cat !== 'all') q.set('cat', this.cat); if (this.by) q.set('by', this.by); if (this.words.length) q.set('find', this.words.join(' ')); if (s[0].id) q.set('id', s[0].id); if (s[1] && s[1].id) q.set('with', s[1].id);
    const t = '#' + q; if (t !== location.hash) { this.wrote = t; const to = location.href.split('#')[0] + t; try { history.replaceState(history.state, '', to); } catch (e) { location.replace(to); } }
  };
  P.fromAddress = async function (get, first) {
    this.linked = false; const e = this.app.entry(get('id')); if (this.shelf !== undefined && !first) this.leave(); this.turnTo(e ? BV.sectionOf(e) : get('sec') in SECTIONS ? get('sec') : 'vehicles', { cat: get('cat'), by: get('by'), find: get('find') || '' });
    const a = this.app, id = a.entry(get('id')) ? get('id') : first ? (this.shown()[0] || a.list[0]).id : a.slots[0].id, other = get('with'), work = a.entry(other) && other !== id ? a.compare(id, other) : a.comparing ? a.single(id) : id !== a.slots[0].id || first ? a.show(id, 0) : null;
    this.syncList(); this.reveal(); this.linked = true; this.address(); await work;
  };
})();
