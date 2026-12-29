// Everything around the picture: the list, the bars, the panels.
'use strict';
(() => {
  const BV = window.BV, { V, M } = BV, RAD = Math.PI / 180;

  // ---- icons: one line, round ends, on a field of 24
  const dot = (x, y, r = 1.1) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor" stroke="none"/>`;
  const ICON = {
    all: '<rect x="4" y="4" width="6.6" height="6.6" rx="1.6"/><rect x="13.4" y="4" width="6.6" height="6.6" rx="1.6"/><rect x="4" y="13.4" width="6.6" height="6.6" rx="1.6"/><rect x="13.4" y="13.4" width="6.6" height="6.6" rx="1.6"/>',
    compare: '<rect x="3" y="5" width="18" height="14" rx="2.6"/><path d="M12 3v18"/>', pairs: '<rect x="3.5" y="7" width="10.5" height="10.5" rx="2.2"/><path d="M10 7V5.7A2.2 2.2 0 0 1 12.2 3.5h6.1a2.2 2.2 0 0 1 2.2 2.2v6.1a2.2 2.2 0 0 1-2.2 2.2H14"/>',
    left: '<path d="M14.5 5.5L8 12l6.5 6.5"/>', right: '<path d="M9.5 5.5L16 12l-6.5 6.5"/>', up: '<path d="M5.5 14.5L12 8l6.5 6.5"/>', close: '<path d="M6 6l12 12M18 6L6 18"/>', check: '<path d="M4.5 12.5l5 5 10-11"/>',
    notes: '<rect x="5" y="4.5" width="14" height="16.5" rx="2.4"/><path d="M9 4.5V3.2h6v1.3M8.6 10.5h6.8M8.6 14h6.8M8.6 17.4h4"/>', eye: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>', eyeoff: '<path d="M4 4l16 16M9.9 5.8A9 9 0 0 1 12 5.5c6 0 9.500 6.500 9.500 6.500a16 16 0 0 1-3 3.700M6.300 7.600A15.500 15.500 0 0 0 2.500 12S6 18.500 12 18.500c1.500 0 2.800-.4 4-1M9.900 10a2.800 2.800 0 0 0 4 4"/>',
    full: '<path d="M4 9V5.500A1.500 1.500 0 0 1 5.500 4H9M15 4h3.500A1.500 1.500 0 0 1 20 5.500V9M20 15v3.500a1.500 1.500 0 0 1-1.500 1.500H15M9 20H5.500A1.500 1.500 0 0 1 4 18.500V15"/>', keys: '<rect x="2.5" y="6" width="19" height="12.500" rx="2.4"/><path d="M6.500 10h.01M10.200 10h.01M13.800 10h.01M17.500 10h.01M6.500 14.300h.01M17.500 14.300h.01M10 14.300h4"/>',
    // where one looks from
    front34: '<path d="M12 3.300l7.800 4.300v8.800L12 20.700l-7.800-4.300V7.600z"/><path d="M4.200 7.600L12 12l7.800-4.400M12 12v8.700"/><path d="M4.600 8.100L12 12.200v8l-7.400-4.100z" fill="currentColor" fill-opacity=".34" stroke="none"/>', rear34: '<path d="M12 3.300l7.800 4.300v8.800L12 20.700l-7.800-4.300V7.600z"/><path d="M4.200 7.600L12 12l7.800-4.400M12 12v8.700"/><path d="M19.400 8.100L12 12.200v8l7.400-4.100z" fill="currentColor" fill-opacity=".34" stroke="none"/>',
    side: '<path d="M4.300 16.500H3.200a.9.9 0 0 1-.9-.9v-2.300c0-.9.6-1.500 1.500-1.700l3-.6 2.700-3.100c.5-.6 1-.8 1.800-.8h3.400c.8 0 1.500.3 2 .9l2.300 2.900 1.500.3c.8.2 1.300.8 1.300 1.600v2.800a.9.9 0 0 1-.9.9h-.7M9 16.500h6.200"/><circle cx="6.700" cy="16.600" r="2.100"/><circle cx="17.500" cy="16.600" r="2.100"/>',
    front: '<path d="M3.800 17v-4.200c0-.7.3-1.300.8-1.700l1.300-1 1.400-3.600c.3-.8.9-1.200 1.700-1.200h6c.8 0 1.400.4 1.700 1.200l1.400 3.600 1.300 1c.5.4.8 1 .8 1.700V17zM5.900 10.100h12.200M5.500 17v1.800M18.500 17v1.800M10 14.800h4"/>' + dot(7, 13.300) + dot(17, 13.300), rear: '<path d="M3.800 17v-4.200c0-.7.3-1.300.8-1.700l1.300-1 1.400-3.600c.3-.8.9-1.200 1.700-1.200h6c.8 0 1.400.4 1.700 1.200l1.400 3.600 1.300 1c.5.4.8 1 .8 1.700V17zM5.900 10.100h12.200M5.500 17v1.800M18.500 17v1.800M6 13h2.700M15.300 13H18M10.300 14.900h3.400"/>',
    top: '<rect x="7" y="2.500" width="10" height="19" rx="4"/><path d="M8.800 9.200c2-1 4.400-1 6.400 0M8.800 16.600c2 .6 4.400.6 6.400 0M7 9.500l-1.600-.6M17 9.500l1.600-.6"/>', wheel: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5.600"/><circle cx="12" cy="12" r="1.300"/><path d="M12 10.700V6.400M13.200 11.600l4.100-1.300M12.800 13.100l2.500 3.500M11.200 13.100l-2.500 3.500M10.800 11.600l-4.100-1.300"/>',
    paint: '<path d="M12 3.200c3.300 3.900 5.900 6.900 5.900 10.300a5.900 5.900 0 0 1-11.800 0c0-3.400 2.600-6.400 5.900-10.300z"/><path d="M9 14.200a3 3 0 0 0 2.300 2.500"/>', dome: '<path d="M4 5.500h16M7 5.500a5 5 0 0 0 10 0M12 14v4M6.300 12.300l-2.400 3M17.700 12.300l2.400 3"/>', cabin: '<path d="M7.200 3.800h2.600c.9 0 1.600.6 1.800 1.500l1.300 7.200M7.200 3.800l1.500 10.700c.1 1 .9 1.700 1.900 1.700h5.900c1.200 0 2.100.9 2.100 2.100v1.900M8.900 12.500h6.500M6.500 20.200h12.100"/>',
    turn: '<path d="M20.500 11.500c0 2.500-3.800 4.500-8.500 4.500s-8.500-2-8.500-4.500S7.300 7 12 7c1.700 0 3.300.3 4.600.7"/><path d="M14.300 4.700l2.900 3-3.300 2.500"/><path d="M12 16v4"/>', lamp: '<path d="M10.400 5.200C5.800 5.200 3 8.200 3 12s2.800 6.800 7.400 6.800c1.200 0 1.900-.7 1.900-1.900V7.100c0-1.200-.7-1.900-1.900-1.900zM16 7.300l5-1.400M16 12h5M16 16.700l5 1.400"/>', road: '<path d="M8.300 4L4 20M15.700 4L20 20M12 4.500v2.600M12 10.700v2.600M12 16.900v2.600"/>', steer: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.300"/><path d="M3.300 10.500l6.500.8M20.700 10.500l-6.500.8M12 14.300V21"/>',
    layers: '<path d="M12 3.500l8.500 4.600L12 12.700 3.500 8.100zM3.500 12.100l8.500 4.600 8.500-4.600M3.500 16.100l8.500 4.600 8.500-4.600"/>', place: '<path d="M2.800 18.500l5.700-8 4.200 5.700 2.500-3 6 5.300z"/><circle cx="17" cy="7" r="2.300"/>',
    // ways of looking
    m_full: '<circle cx="12" cy="12" r="8.500"/><path d="M8 9.300A5 5 0 0 1 11.300 7"/>', m_clay: '<circle cx="12" cy="12" r="8.500"/><path d="M19.600 8.300A9 9 0 0 1 6 18a8.500 8.500 0 0 0 13.600-9.700z" fill="currentColor" fill-opacity=".38" stroke="none"/>', m_wire: '<circle cx="12" cy="12" r="8.500"/><path d="M3.500 12h17M12 3.500c-5 5-5 12 0 17M12 3.500c5 5 5 12 0 17M5.300 7c4 1.500 9.400 1.500 13.400 0M5.300 17c4-1.500 9.400-1.500 13.400 0"/>', m_claywire: '<rect x="4" y="4" width="16" height="16" rx="2.4"/><path d="M4 9.300h16M4 14.700h16M9.300 4v16M14.700 4v16"/>',
    m_normals: '<path d="M4 17.500c3-3.300 5-4.500 8-4.500s5 1.200 8 4.500M12 13V4.500M9.800 6.700L12 4.500l2.200 2.200M6.300 15L3.800 9.500M17.700 15l2.500-5.500"/>', m_uv: '<rect x="4" y="4" width="16" height="16" rx="2.400"/><path d="M4.500 4.500H12V12H4.500zM12 12h7.500v7.500H12z" fill="currentColor" fill-opacity=".42" stroke="none"/><path d="M12 4v16M4 12h16"/>', m_sky: '<circle cx="12" cy="12" r="3.900"/><path d="M12 3v2.200M12 18.800V21M3 12h2.200M18.800 12H21M5.600 5.600l1.600 1.600M16.800 16.800l1.600 1.600M18.400 5.600l-1.600 1.600M7.200 16.800l-1.600 1.600"/>', m_edges: '<path d="M5 19V9.500L10 5h9M5 19h9l5-4.500V5M5 9.500h9V19M14 9.500L19 5"/>', m_zebra: '<circle cx="12" cy="12" r="8.500"/><path d="M4.500 8.200c5-1.600 10-1.600 15 0M3.600 12.300c5.600-1.700 11.200-1.700 16.800 0M4.700 16.300c4.900-1.500 9.700-1.500 14.600 0" stroke-width="2.500"/>', m_wear: '<rect x="4" y="4" width="16" height="16" rx="2.400"/><path d="M7.300 14.800c1-2.500 2.600-1 3.700-2.700s2.600-1.800 3.500-.4.900 3.800-.9 4.500-6.800 1-6.300-1.400z"/>' + dot(16.400, 7.700) + dot(8.600, 8.400),
    // wear
    mud: '<path d="M7.500 9.500c.6-2 2-2.300 3.300-1.600 1-1.700 3.300-1.500 4 .2 1.900-.2 3 1.300 2.500 3 1.600.9 1.500 3-.2 3.700v2.400a1.100 1.100 0 0 1-2.200 0V16c-.8.800-1.800.9-2.600.4v3.300a1.100 1.100 0 0 1-2.200 0v-4c-1.300.5-2.600 0-2.900-1.300-1.700-.6-1.700-3.300.3-4.900z"/>' + dot(6, 5.700) + dot(18.300, 5.300), dust: '<path d="M3.500 9h9.700a2.300 2.300 0 1 0-2.200-3M3.500 13h14a2.500 2.500 0 1 1-2.400 3.300M3.500 17h6.200"/>', scratch: '<path d="M4.500 17.500L17.500 4.500M8 20L20 8M5 11l5.500-5.500M14.500 18.500l4-4"/>', dent: '<path d="M13.500 6.800L6 14.300a1.900 1.900 0 0 0 2.700 2.700l7.500-7.500M11.700 5l3.500-1.700 5 5-1.700 3.500-1.500-.3-5-5z"/><path d="M4 21h9"/>', water: '<path d="M8 4c2 2.500 3.600 4.300 3.600 6.400a3.600 3.600 0 0 1-7.200 0C4.400 8.300 6 6.500 8 4zM16.300 10.500c1.700 2.100 3 3.600 3 5.400a3 3 0 0 1-6 0c0-1.800 1.300-3.300 3-5.400z"/>', wash: '<path d="M3.500 9.500h6l2-2.500h4v6h-4l-2-2.500h-6M6.300 9.700v7.800h3.200M18.300 7.500l2.700-1M18.500 10h2.800M18.300 12.500l2.700 1"/>',
    broom: '<path d="M14 4l1.300 4L19.500 9.500l-4.200 1.400L14 15l-1.300-4.100L8.500 9.500 12.700 8zM6.500 14l.8 2.200 2.200.8-2.200.8L6.500 20l-.8-2.200-2.200-.8 2.200-.8z"/>', undo: '<path d="M8.500 5L4.500 9l4 4"/><path d="M4.500 9h9a5.500 5.500 0 0 1 0 11H9"/>', palette: '<path d="M12 3.500a8.500 8.500 0 1 0 0 17c1.300 0 1.900-.9 1.900-1.800 0-1.500-1-1.700-1-2.800 0-1 .8-1.600 1.900-1.600h2.400c1.900 0 3.300-1.300 3.300-3.300 0-4.200-3.800-7.500-8.500-7.500z"/>' + dot(7.700, 11.300, 1.2) + dot(10.200, 7.600, 1.2) + dot(14.600, 7.700, 1.2),
    info: '<circle cx="12" cy="12" r="8.700"/><path d="M12 11v5.300M12 7.800h.01"/>', talk: '<path d="M4 6.700A2.200 2.200 0 0 1 6.200 4.500h11.600A2.200 2.200 0 0 1 20 6.700v7.600a2.200 2.200 0 0 1-2.200 2.200H11l-4.500 3.700v-3.700h-.3A2.200 2.200 0 0 1 4 14.300z"/><path d="M8 9h8M8 12.300h5"/>', star: '<path d="M12 3.600l2.600 5.300 5.800.8-4.200 4.100 1 5.800-5.200-2.700-5.200 2.700 1-5.800-4.200-4.100 5.800-.8z"/>', good: '<path d="M7.500 10.500l3.700-7c1.500 0 2.500 1.100 2.500 2.600L13.200 9h4.900a2 2 0 0 1 2 2.300l-1 6.300a2.200 2.200 0 0 1-2.200 1.900H7.500zM7.500 10.500H4v9h3.500"/>', fix: '<path d="M14.800 6.200a4.300 4.300 0 0 1 5.300-1.500l-2.900 2.900.5 2 2 .5 2.600-2.600a4.400 4.400 0 0 1-5.900 5.200l-6.700 6.900a2.100 2.100 0 0 1-3-3l6.900-6.600a4.300 4.300 0 0 1 1.200-3.800z" transform="translate(-1.300 .6)"/>',
    pin: '<path d="M12 21s-6.500-5.700-6.500-10.700a6.500 6.500 0 0 1 13 0C18.500 15.300 12 21 12 21z"/><circle cx="12" cy="10.300" r="2.300"/>', aim: '<circle cx="12" cy="12" r="6.500"/><path d="M12 2.800v4M12 17.200v4M2.800 12h4M17.200 12h4"/>', trash: '<path d="M4.500 6.800h15M9.500 6.800V4.500h5v2.300M6.500 6.800l.8 11.700a1.700 1.700 0 0 0 1.700 1.600h6a1.700 1.700 0 0 0 1.700-1.600l.8-11.700M10.200 10.500v5.800M13.800 10.500v5.800"/>', copy: '<rect x="8.500" y="8.500" width="11.500" height="11.500" rx="2.200"/><path d="M15.500 8.500V6.200A2.200 2.200 0 0 0 13.300 4H6.200A2.200 2.200 0 0 0 4 6.200v7.100a2.200 2.200 0 0 0 2.200 2.200h2.300"/>', save: '<path d="M12 4v11M7.500 10.800L12 15.300l4.500-4.500M4.500 19.500h15"/>', link: '<path d="M10 14a4 4 0 0 0 5.700 0l3-3A4 4 0 0 0 13 5.300l-1 1M14 10a4 4 0 0 0-5.700 0l-3 3A4 4 0 0 0 11 18.700l1-1"/>', side_: '<rect x="3.500" y="4.500" width="17" height="15" rx="2.400"/><path d="M14.500 4.500v15"/>', list: '<rect x="3.500" y="4.500" width="17" height="15" rx="2.400"/><path d="M9.500 4.500v15"/>', warn: '<path d="M12 4L2.800 19.500h18.400zM12 10v4.300M12 17h.01"/>', camera: '<path d="M4 8.200A1.700 1.700 0 0 1 5.700 6.500h2.100l1.400-2h5.600l1.400 2h2.100A1.700 1.700 0 0 1 20 8.200v9.100a1.700 1.700 0 0 1-1.700 1.700H5.700A1.700 1.700 0 0 1 4 17.300z"/><circle cx="12" cy="12.500" r="3.300"/>', plus: '<path d="M12 5v14M5 12h14"/>', flake: '<path d="M12 4l3 4-3 4-3-4zM6.500 12.500l2.300 3-2.300 3-2.300-3zM17.500 12.500l2.300 3-2.300 3-2.300-3z"/>', gloss: '<circle cx="12" cy="12" r="8.500"/><path d="M7.500 10.500a5 5 0 0 1 3.500-3.500"/>' + dot(15.500, 15.500), size: '<path d="M4.500 19.500l15-15M19.500 10V4.500H14M10 19.500H4.500V14"/>', force: '<path d="M13 3.500L5.500 13.500H11l-1 7L18.500 10H13z"/>',
  };
  const svg = (n, s = 16) => `<svg viewBox="0 0 24 24" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICON[n] || ''}</svg>`;

  // ---- small builders
  const h = (tag, p, ...kids) => {
    const e = document.createElement(tag);
    for (const k in p || {}) { const v = p[k]; if (v === null || v === undefined || v === false) continue; if (k === 'class') e.className = v; else if (k === 'html') e.innerHTML = v; else if (k === 'tip') { e.dataset.tip = v; e.setAttribute('aria-label', v.replace(/\s*\[.*\]$/, '')); } else if (k.startsWith('on')) e.addEventListener(k.slice(2), v); else if (k === 'style') e.style.cssText = v; else if (k in e && typeof v !== 'string') e[k] = v; else e.setAttribute(k, v === true ? '' : v); }
    e.append(...kids.flat().filter((x) => x !== null && x !== undefined && x !== false)); return e;
  };
  const button = (icon, tip, go, o = {}) => h('button', { class: 'ib ' + (o.class || ''), type: 'button', tip, onclick: go, html: svg(icon, o.size) + (o.label ? `<span>${o.label}</span>` : ''), 'data-key': o.key, disabled: !!o.disabled });
  const press = (b, on) => { if (b) { b.classList.toggle('on', !!on); b.setAttribute('aria-pressed', on ? 'true' : 'false'); } };
  const tag = (maker, small) => h('span', { class: `tag ${maker}${small ? ' small' : ''}`, tip: maker === 'claude' ? 'Made by Claude' : 'Made by Codex' }, h('i'), BV.MAKERS[maker]);
  const row = (k, v, tip) => h('div', { class: 'kv', tip }, h('span', {}, k), h('b', {}, v));
  const group = (name, ...kids) => h('section', { class: 'group' }, name ? h('h3', {}, name) : null, ...kids);
  const num = (n) => Math.round(n).toLocaleString('en-US');
  function slider(o) {
    const out = h('output', {}, o.show(o.value)), range = h('input', { type: 'range', min: o.min ?? 0, max: o.max ?? 1, step: o.step ?? 0.01, 'aria-label': o.name });
    const fill = () => range.style.setProperty('--at', ((range.value - range.min) / (range.max - range.min)) * 100 + '%'); range.value = o.value; fill();
    range.addEventListener('input', () => { fill(); out.textContent = o.show(+range.value); o.go(+range.value); }); if (o.done) range.addEventListener('change', () => o.done(+range.value));
    const el = h('label', { class: 'slider', tip: o.tip }, h('span', { class: 'top' }, h('span', { class: 'name', html: (o.icon ? svg(o.icon, 15) : '') + o.name }), out), range);
    el.set = (v) => { if (Math.abs(range.value - v) < 1e-4 && out.textContent === o.show(v)) return; range.value = v; fill(); out.textContent = o.show(v); }; return el;
  }
  const pct = (v) => Math.round(v * 100) + '%';

  const VIEWS = [['front34', 'Front, from the side'], ['side', 'Side'], ['front', 'Front'], ['rear34', 'Rear, from the side'], ['rear', 'Rear'], ['top', 'From above'], ['wheel', 'Wheel close up'], ['paint', 'Paint close up'], ['cabin', 'Inside']];
  const MODES = [['full', 'Finished', 'm_full'], ['clay', 'Clay', 'm_clay'], ['wire', 'Wireframe', 'm_wire'], ['claywire', 'Wire on clay', 'm_claywire'], ['zebra', 'Zebra stripes', 'm_zebra'], ['normals', 'Normals', 'm_normals'], ['uv', 'UV checker', 'm_uv'], ['sky', 'Sky light', 'm_sky'], ['edges', 'Edges', 'm_edges'], ['mud', 'Mud splash', 'mud'], ['wear', 'Live wear map', 'm_wear']];
  const MODE_TIPS = { full: 'Paint, glass and light as they are', clay: 'Shape alone, without colours', wire: 'The quads over the finished car', claywire: 'The quads over plain clay', zebra: 'Stripes bend where a surface is not smooth', normals: 'Which way each surface faces', uv: 'How the flat map lies on the car', sky: 'How much sky each place sees', edges: 'Where paint chips first', mud: 'Where the wheels throw mud', wear: 'What has been painted on: red mud, green dust, blue scratches, purple dents' };
  const COLOURS = [['Signal red', '#c1121f'], ['Burnt orange', '#e85d04'], ['Sun yellow', '#f5b700'], ['Racing green', '#0b4d2c'], ['Mint', '#79c2a4'], ['Sky blue', '#58a6d6'], ['Electric blue', '#0a58e0'], ['Midnight blue', '#0b1c45'], ['Violet', '#51249e'], ['Rose', '#d2577f'], ['Pearl white', '#efece5'], ['Silver', '#aeb3b9'], ['Graphite', '#3d4146'], ['Jet black', '#07080a']];
  const FINISH = { solid: ['Solid', 'Colour under clear lacquer, no flakes', { metal: 0, rough: 0.5, coat: 1, coatRough: 0.03, flakes: 0, pearl: 0 }], metallic: ['Metallic', 'Metal flakes under the lacquer', { metal: 0.6, rough: 0.38, coat: 1, coatRough: 0.03, flakes: 0.75, pearl: 0 }], pearl: ['Pearl', 'The colour moves with the angle', { metal: 0.45, rough: 0.4, coat: 1, coatRough: 0.03, flakes: 0.45, pearl: 0.95 }], satin: ['Satin', 'A soft sheen', { metal: 0.45, rough: 0.42, coat: 1, coatRough: 0.34, flakes: 0.25, pearl: 0 }], matte: ['Matte', 'Dull lacquer, no reflections', { metal: 0.1, rough: 0.72, coat: 0.55, coatRough: 0.72, flakes: 0, pearl: 0 }] };
  const LEVELS = [['mud', 'Mud', 'mud'], ['dust', 'Dust', 'dust'], ['scratches', 'Scratches', 'scratch'], ['dents', 'Dents', 'dent'], ['water', 'Water', 'water']];

  class Ui {
    constructor(app, notes) {
      this.app = app; this.notes = notes; this.filter = 'all'; this.tab = 'paint'; this.both = false; this.panelOpen = window.innerWidth > 1000; this.listOpen = window.innerWidth > 760; this.hidden = false; this.pins = new Map(); this.thumbs = this.readThumbs(); this.selected = null;
      this.root = document.getElementById('ui'); this.build(); this.listenAll(); this.layout(true); this.sync();
    }
    entry(i = this.app.active) { const s = this.app.slots[i]; return s && this.app.entry(s.id); }
    // The cars a change is for: the one in hand, or both halves.
    cars() { const s = this.app.slots; return (this.both && s.length > 1 ? s : [s[this.app.active]]).map((q) => q && q.car).filter(Boolean); }

    // ---- frame
    build() {
      const a = this.app, r = this.root;
      this.elList = h('aside', { class: 'card list', 'aria-label': 'Vehicles' });
      this.elTitles = h('div', { class: 'titles' }); this.elBar = h('div', { class: 'bar' }); this.elPanel = h('aside', { class: 'card panel', 'aria-label': 'Settings' });
      this.elPins = h('div', { class: 'pins' }); this.elRing = h('div', { class: 'ring' }); this.elRing.innerHTML = '<svg><path class="a"/><path class="b"/></svg>'; this.elSplit = h('div', { class: 'split' });
      this.elToast = h('div', { class: 'toast', role: 'status' }); this.elTip = h('div', { class: 'tip' }); this.elWait = [h('div', { class: 'wait' }), h('div', { class: 'wait' })];
      this.elTop = h('div', { class: 'pill top' },
        (this.bCompare = button('compare', 'Two side by side [C]', (e) => this.comparePick(e.currentTarget))), (this.bNotes = button('notes', 'All feedback [N]', () => this.overview())), h('i', { class: 'sep' }),
        (this.bPanel = button('side_', 'Settings panel [P]', () => { this.panelOpen = !this.panelOpen; this.layout(); })), button('eyeoff', 'Hide everything but the car [H]', () => this.hide(true)), button('full', 'Whole screen [F11]', () => this.fullScreen()), button('keys', 'Keys and mouse [?]', (e) => this.help(e.currentTarget)));
      this.elSeat = h('div', { class: 'pill seat' }, button('left', 'The seat before', () => a.sit(a.seat - 1)), (this.seatName = h('b')), button('right', 'The next seat [9]', () => a.sit(a.seat + 1)), h('i', { class: 'sep' }), (this.bDome = button('dome', 'Roof light [R]', () => this.dome())), button('close', 'Leave the cabin [1]', () => a.view('front34')));
      this.elShow = h('div', { class: 'pill back' }, button('eye', 'Show the controls again [H]', () => this.hide(false)));
      this.elMenu = h('div', { class: 'pill menu' }, button('list', 'Vehicles', () => { this.listOpen = !this.listOpen; this.layout(); }));
      r.append(...this.elWait, this.elPins, this.elRing, this.elSplit, this.elMenu, this.elTitles, this.elTop, this.elPanel, this.elList, this.elSeat, this.elBar, this.elShow, this.elToast, this.elTip);
      this.buildList(); this.buildBar(); this.tips();
    }
    layout(first) {
      const w = window.innerWidth, small = w <= 760; this.small = small; document.body.classList.toggle('small', small); document.body.classList.toggle('mid', w <= 1080 && !small); document.body.classList.toggle('panel-on', this.panelOpen); document.body.classList.toggle('list-on', this.listOpen || !small);
      press(this.bPanel, this.panelOpen); if (this.panelOpen) this.renderPanel();
      const hid = this.hidden, box = (e) => e.getBoundingClientRect(), l = hid || small ? 0 : box(this.elList).right, r = hid || small || !this.panelOpen ? 0 : w - box(this.elPanel).left;
      const b = hid ? 0 : small && this.panelOpen ? window.innerHeight - box(this.elPanel).top : window.innerHeight - box(this.elBar).top; this.app.setInset({ l, r, t: hid ? 0 : 58, b }, first || !this.app.car);
      // The bar and the titles stand in the middle of what is free.
      document.documentElement.style.setProperty('--mid', `${(l + w - r) / 2}px`); document.documentElement.style.setProperty('--free', `${w - l - r}px`); document.documentElement.style.setProperty('--left', `${l}px`); document.documentElement.style.setProperty('--right', `${r}px`);
      this.titles();
    }
    hide(on) { this.hidden = on; document.body.classList.toggle('bare', on); this.closePop(); this.layout(); }
    fullScreen() { if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen().catch(() => this.toast('warn', 'This window cannot fill the screen.')); }

    // ---- words when the pointer rests on something
    tips() {
      let timer = 0, now = null; const hide = () => { clearTimeout(timer); now = null; this.elTip.classList.remove('on'); }; this.hideTip = hide;
      const show = (el) => {
        const m = /^(.*?)(?:\s*\[(.+)\])?$/.exec(el.dataset.tip); this.elTip.replaceChildren(document.createTextNode(m[1])); if (m[2]) this.elTip.append(h('kbd', {}, m[2])); const t = this.elTip; t.classList.add('on');
        const b = el.getBoundingClientRect(), W = t.offsetWidth, H = t.offsetHeight, below = b.top < H + 16; let x = b.left + b.width / 2 - W / 2, y = below ? b.bottom + 8 : b.top - H - 8; x = Math.max(8, Math.min(window.innerWidth - W - 8, x)); t.style.transform = `translate(${Math.round(x)}px,${Math.round(y)}px)`;
      };
      document.addEventListener('pointerover', (e) => { if (e.pointerType === 'touch') return; const el = e.target.closest && e.target.closest('[data-tip]'); if (el === now) return; const quick = this.elTip.classList.contains('on'); hide(); if (el) { now = el; timer = setTimeout(() => el.isConnected && show(el), quick ? 60 : 420); } });
      document.addEventListener('pointerdown', hide, true); document.addEventListener('focusin', (e) => { if (e.target.matches && e.target.matches('[data-tip]:focus-visible')) { now = e.target; show(e.target); } }); document.addEventListener('focusout', hide); window.addEventListener('blur', hide);
    }
    toast(icon, text, bad) { const t = this.elToast; t.innerHTML = svg(icon) + `<span></span>`; t.lastChild.textContent = text; t.classList.toggle('bad', !!bad); t.classList.add('on'); clearTimeout(this.tt); this.tt = setTimeout(() => t.classList.remove('on'), 2600); }
    pop(anchor, content, cls = '') {
      const same = this.popFor === anchor; this.closePop(); if (same) return null; const p = h('div', { class: 'card pop ' + cls }, content); this.root.append(p); this.popEl = p; this.popFor = anchor; press(anchor, true);
      const b = anchor.getBoundingClientRect(), up = b.top > window.innerHeight / 2, W = p.offsetWidth, H = p.offsetHeight; p.style.left = Math.max(10, Math.min(window.innerWidth - W - 10, b.left + b.width / 2 - W / 2)) + 'px'; p.style.top = (up ? Math.max(10, b.top - H - 12) : b.bottom + 12) + 'px'; return p;
    }
    closePop() { if (!this.popEl) return; this.popEl.remove(); this.popEl = null; const a = this.popFor; this.popFor = null; press(a, false); this.sync(); }

    // ---- the list
    readThumbs() { try { return JSON.parse(localStorage.getItem('bhippi-vehicle-thumbs')) || {}; } catch (e) { return {}; } }
    thumbOf(v) { const t = this.thumbs[v.id]; return v.thumb || (t && t.b === v.bytes ? t.u : null); }
    keepThumb(i) {
      const s = this.app.slots[i], v = this.app.entry(s.id), c = s.car; if (!v || !c || c.entry !== v || this.thumbOf(v) || s.place.key !== 'studio' || c.paint || Object.values(c.level).some(Boolean) || c.own.length || c.sway) return;
      const u = this.app.thumb(i); if (!u) return; this.thumbs[v.id] = { b: v.bytes, u }; try { localStorage.setItem('bhippi-vehicle-thumbs', JSON.stringify(this.thumbs)); } catch (e) { /* no room: only for now */ }
      for (const im of this.root.querySelectorAll(`[data-thumb="${CSS.escape(v.id)}"]`)) { im.style.backgroundImage = `url("${u}")`; im.classList.add('has'); }
    }
    thumb(v, cls = '') { const u = this.thumbOf(v), e = h('div', { class: 'thumb ' + cls + (u ? ' has' : ''), 'data-thumb': v.id, html: svg('side', 30) }); if (u) e.style.backgroundImage = `url("${u}")`; return e; }
    shown() { const f = this.filter; return this.app.list.filter((v) => f === 'all' || f === v.maker || (f === 'pairs' && v.pair)); }
    pairsOf() { const m = new Map(); for (const v of this.app.list) if (v.pair) { const p = m.get(v.pair) || {}; p[v.maker] = v; m.set(v.pair, p); } return [...m].filter(([, p]) => p.claude && p.codex); }
    buildList() {
      const n = { all: this.app.list.length, claude: 0, codex: 0, pairs: this.pairsOf().length }; for (const v of this.app.list) n[v.maker]++;
      const seg = h('div', { class: 'seg' }, [['all', 'All vehicles', svg('all')], ['claude', 'Only made by Claude', '<i class="shape claude"></i>'], ['codex', 'Only made by Codex', '<i class="shape codex"></i>'], ['pairs', 'Pairs: the same car by both', svg('pairs')]].map(([k, tip, html]) => { const b = h('button', { type: 'button', tip, 'data-f': k, html: html + `<span>${n[k]}</span>`, onclick: () => { this.filter = k; this.fillList(); } }); return b; }));
      this.elCards = h('div', { class: 'cards' }); this.elSeg = seg;
      this.elList.append(h('header', {}, h('h1', {}, 'Vehicles'), h('span', { class: 'count' }, String(this.app.list.length))), seg, this.elCards); this.fillList();
    }
    fillList() {
      for (const b of this.elSeg.children) press(b, b.dataset.f === this.filter);
      const card = (v) => h('button', { class: 'item', type: 'button', 'data-id': v.id, onclick: () => this.open(v.id) }, this.thumb(v), h('span', { class: 'mark' }), h('span', { class: 'beside', tip: 'Show beside the one in view', html: svg('compare', 15), onclick: (e) => { e.stopPropagation(); this.beside(v.id); } }), h('span', { class: 'words' }, h('b', {}, v.name), v.kind && v.kind !== v.name ? h('small', {}, v.kind) : null), tag(v.maker, true));
      if (this.filter === 'pairs') this.elCards.replaceChildren(...this.pairsOf().map(([p, q]) => h('div', { class: 'pair' }, h('div', { class: 'head' }, h('b', {}, BV.pairName(p)), button('compare', 'Show both side by side', () => this.app.compare(q.claude.id, q.codex.id), { size: 15 })), card(q.claude), card(q.codex))));
      else this.elCards.replaceChildren(...this.shown().map(card));
      if (!this.elCards.children.length) this.elCards.append(h('p', { class: 'none', html: svg('info') + '<span>None yet.</span>' }));
      this.syncList();
    }
    syncList() {
      const ids = this.app.slots.map((s) => s.id);
      for (const e of this.elCards.querySelectorAll('.item')) { const id = e.dataset.id, i = ids.indexOf(id), s = this.app.slots[i]; e.classList.toggle('on', i >= 0); e.classList.toggle('busy', i >= 0 && (s.busy || !!s.bake) && !(s.car && s.car.entry.id === id)); const n = this.notes.of(id), m = e.querySelector('.mark'), has = this.notes.has(id); m.classList.toggle('on', has); m.innerHTML = n.stars ? svg('star', 11) + n.stars : has ? svg('talk', 11) : ''; }
    }
    open(id) { if (this.app.comparing) this.app.show(id, this.app.active, true); else this.app.show(id, 0); if (this.small) { this.listOpen = false; this.layout(); } }
    beside(id) { const s = this.app.slots, now = s[0].id; if (this.app.comparing) this.app.show(id, 1 - this.app.active, true); else if (now === id) this.toast('info', 'This one is in view already.'); else this.app.compare(now, id); }
    step(by) { const l = this.shown().length ? (this.filter === 'pairs' ? this.pairsOf().flatMap(([, q]) => [q.claude, q.codex]) : this.shown()) : this.app.list, id = this.app.slots[this.app.active].id, i = l.findIndex((v) => v.id === id); const v = l[(i + by + l.length) % l.length]; if (v) { this.open(v.id); const e = this.elCards.querySelector(`[data-id="${CSS.escape(v.id)}"]`); if (e) e.scrollIntoView({ block: 'nearest', behavior: 'smooth' }); } }

    // ---- the name on top, one for each half
    titles() {
      const a = this.app, two = a.comparing; document.body.classList.toggle('two', two);
      this.elTitles.replaceChildren(...a.slots.map((s, i) => {
        const v = a.entry(s.id); if (!v) return h('div'); const busy = s.busy || !!s.bake, t = h('div', { class: 'pill title' + (two && i === a.active ? ' active' : ''), style: two ? `left:${i ? 'calc((50% + 100% - var(--right)) / 2)' : 'calc((var(--left) + 50%) / 2)'}` : null, onclick: () => a.setActive(i) });
        if (!two) t.append(button('left', 'The one before [←]', () => this.step(-1))); t.append(h('div', { class: 'who' }, h('b', {}, v.name), v.kind && v.kind !== v.name ? h('small', {}, v.kind) : null), tag(v.maker)); if (!two) t.append(button('right', 'The next one [→]', () => this.step(1))); else t.append(button('close', 'Take this one away', (e) => { e.stopPropagation(); a.single(a.slots[1 - i].id); }, { size: 14 }));
        const p = h('i', { class: 'share' + (busy ? ' on' : '') }); p.style.setProperty('--at', (s.share || 0) * 100 + '%'); p.dataset.slot = i; t.append(p); return t;
      }));
      this.waits(); this.seats();
    }
    waits() {
      this.app.slots.concat([null]).slice(0, 2).forEach((s, i) => { const e = this.elWait[i], a = this.app; if (!s || (!s.error && s.car)) { e.className = 'wait'; return; } const two = a.comparing; e.style.left = two ? (i ? 'calc((50% + 100% - var(--right)) / 2)' : 'calc((var(--left) + 50%) / 2)') : 'var(--mid)'; e.className = 'wait on' + (s.error ? ' bad' : ''); e.innerHTML = s.error ? svg('warn', 22) + '<b>It did not load</b><small></small>' : '<i class="spin"></i><b></b>'; if (s.error) { e.querySelector('small').textContent = s.error; e.append(button('undo', 'Try again', () => a.show(s.id, i), { label: 'Try again', class: 'words' })); } else e.querySelector('b').textContent = s.busy ? 'Opening the vehicle' : 'Working out the light'; });
    }

    // ---- the bar below
    buildBar() {
      const a = this.app, g = (...k) => h('div', { class: 'pill' }, ...k); this.bViews = {}; VIEWS.forEach(([k, name], i) => { this.bViews[k] = button(k, `${name} [${i + 1}]`, () => this.go(k)); });
      this.bTurn = button('turn', 'Turntable [Space]', () => this.turntable()); this.bLamp = button('lamp', 'Lamps [L]', () => this.lamps()); this.bDrive = button('road', 'Drive: wheels turn and throw mud [D]', () => a.drive.toggle()); this.bSteer = button('steer', 'Steer the wheels [S]', (e) => this.steerPop(e.currentTarget));
      this.bMode = button('m_full', 'Ways of looking [V]', (e) => this.modePop(e.currentTarget), { class: 'wide' }); this.bPlace = button('place', 'Surroundings [E]', (e) => this.placePop(e.currentTarget), { class: 'wide' }); this.bShot = button('camera', 'Save this picture [I]', () => this.savePicture());
      this.elBar.append(g(...Object.values(this.bViews)), g(this.bTurn, this.bLamp, this.bDrive, this.bSteer), g(this.bMode, this.bPlace, this.bShot));
    }
    // Inside once more: the next seat.
    go(k) { const a = this.app; if (k === 'cabin' && a.seat !== null) a.sit(a.seat + 1); else a.view(k); }
    dome() { const cars = this.app.slots.map((s) => s.car).filter(Boolean), on = !(cars[0] && cars[0].domeOn); for (const c of cars) c.domeOn = on; this.app.redraw(); this.seats(); }
    seats() { const a = this.app, on = a.seat !== null && !!a.car; this.elSeat.classList.toggle('on', on); if (!on) return; this.seatName.textContent = a.seatOf(a.car).name; this.bDome.hidden = !a.car.dome; press(this.bDome, a.car.domeOn); this.elSeat.style.bottom = window.innerHeight - this.elBar.getBoundingClientRect().top + 8 + 'px'; }
    turntable() { const a = this.app; a.turntable = !a.turntable; a.wake(); this.sync(); }
    lamps(on) { const cars = this.app.slots.map((s) => s.car).filter(Boolean), to = on === undefined ? !(cars[0] && cars[0].lampsOn) : on; this.lampsOn = to; for (const c of cars) this.lampTo(c, to); this.sync(); }
    // Lamps come up softly.
    lampTo(c, on) { c.lampsOn = on; if (c.lampMove) return; c.lampMove = (dt) => { const to = c.lampsOn ? 1 : 0; c.lamps += (to - c.lamps) * (1 - Math.exp(-dt * 11)); if (Math.abs(c.lamps - to) < 0.01) { c.lamps = to; c.lampMove = null; return false; } return true; }; this.app.live.add(c.lampMove); this.app.wake(); }
    steerPop(b) { const a = this.app, c = a.car; if (!c) return; const s = slider({ name: 'Steer', icon: 'steer', min: -34, max: 34, step: 1, value: Math.round(-c.steer / RAD) || 0, show: (v) => (v ? `${Math.abs(v)}° ${v < 0 ? 'left' : 'right'}` : 'straight'), go: (v) => { for (const q of a.slots) if (q.car) { q.car.steer = -v * RAD; q.car.pose(); } a.redraw(); } }); this.pop(b, h('div', { class: 'group' }, s, h('div', { class: 'line' }, button('undo', 'Wheels straight', () => { for (const q of a.slots) if (q.car) { q.car.steer = 0; q.car.pose(); } s.set(0); a.redraw(); }, { label: 'Straight', class: 'words' }))), 'steer'); }
    modePop(b) { const a = this.app; this.pop(b, h('div', { class: 'tiles' }, MODES.map(([k, name, ic]) => { const t = h('button', { class: 'tile' + (a.look.mode === k ? ' on' : ''), type: 'button', tip: MODE_TIPS[k], html: svg(ic, 20) + `<span>${name}</span>`, onclick: () => { a.setMode(k); this.closePop(); } }); return t; })), 'modes'); }
    placePop(b) { const a = this.app; this.pop(b, h('div', { class: 'tiles places' }, Object.entries(BV.PLACES).map(([k, p]) => h('button', { class: 'tile' + (a.look.place === k ? ' on' : ''), type: 'button', onclick: () => { a.setPlace(k); if (k === 'night') this.lamps(true); this.closePop(); }, html: `<i class="sw" style="--a:${p.swatch[0]};--b:${p.swatch[1]};--c:${p.swatch[2]}"></i><span>${p.name}</span>` }))), 'where'); }
    savePicture() { const a = this.app, u = a.picture(); if (!u) return; const v = this.entry(), l = h('a', { href: u, download: (a.comparing ? a.slots.map((s) => s.id).join('-and-') : v.id) + '.png' }); document.body.append(l); l.click(); l.remove(); this.toast('camera', 'The picture is in your downloads.'); }

    // ---- two at once
    comparePick(b) {
      const a = this.app; if (a.comparing) { a.single(a.slots[a.active].id); return; } const now = a.slots[0].id, v = a.entry(now), mate = v && v.pair && a.list.find((w) => w.pair === v.pair && w.maker !== v.maker);
      const line = (p, q, name) => h('button', { class: 'duo', type: 'button', onclick: () => { this.closePop(); a.compare(p.id, q.id); } }, this.thumb(p), this.thumb(q), h('span', { class: 'words' }, h('b', {}, name)), h('span', { class: 'who2' }, tag(p.maker, true), tag(q.maker, true)));
      const pairs = this.pairsOf().sort(([p], [q]) => (v && q === v.pair) - (v && p === v.pair)); const box = h('div', { class: 'duos' }, h('h3', {}, 'The same car by both'), pairs.length ? pairs.map(([p, q]) => line(q.claude, q.codex, BV.pairName(p))) : h('p', { class: 'none', html: svg('info') + '<span>No pairs yet.</span>' }), h('h3', {}, 'Any other'), h('div', { class: 'minis' }, a.list.filter((w) => w.id !== now && w !== mate).map((w) => h('button', { type: 'button', class: 'mini', tip: `${w.name}, by ${BV.MAKERS[w.maker]}`, onclick: () => { this.closePop(); a.compare(now, w.id); } }, this.thumb(w), h('i', { class: 'shape ' + w.maker })))));
      this.pop(b, box, 'compare');
    }

    // ---- panel on the right
    renderPanel() {
      const a = this.app, s = a.slots[a.active], v = a.entry(s.id), c = s.car && s.car.entry === v ? s.car : null, p = this.elPanel, keep = this.elBody ? this.elBody.scrollTop : 0, was = this.panelKey; this.panelKey = this.tab + s.id + !!c;
      const tabs = h('div', { class: 'seg tabs' }, [['paint', 'Paint', 'palette'], ['wear', 'Wear and tools', 'mud'], ['facts', 'Facts', 'info'], ['talk', 'Feedback', 'talk']].map(([k, name, ic]) => { const b = h('button', { type: 'button', tip: name, html: svg(ic, 17), onclick: () => { this.setTab(k); } }); press(b, this.tab === k); if (k === 'talk' && v && this.notes.has(v.id)) b.append(h('i', { class: 'has' })); return b; }));
      const names = { paint: 'Paint', wear: 'Wear', facts: 'Facts', talk: 'Feedback' }, head = h('header', {}, h('h2', {}, names[this.tab]), h('span', { class: 'grow' }));
      if (a.comparing && (this.tab === 'paint' || this.tab === 'wear')) { const b = button('link', this.both ? 'Changes go to both cars' : 'Changes go to the chosen car only', () => { this.both = !this.both; this.renderPanel(); }); press(b, this.both); head.append(b); }
      this.elBody = h('div', { class: 'body' }); this.live = {};
      if (!v) this.elBody.append(h('p', { class: 'none', html: svg('info') + '<span>No vehicle chosen.</span>' }));
      else if (this.tab === 'talk') this.panelTalk(v, head); else if (this.tab === 'facts') this.panelFacts(v, c); else if (!c) this.elBody.append(h('p', { class: 'none', html: '<i class="spin small"></i><span>Opening the vehicle</span>' })); else if (this.tab === 'paint') this.panelPaint(c, head); else this.panelWear(c, head);
      const who = a.comparing && v ? h('div', { class: 'whose' }, h('b', {}, v.name), tag(v.maker, true)) : null;
      p.replaceChildren(tabs, head, ...(who ? [who] : []), this.elBody); if (was === this.panelKey) this.elBody.scrollTop = keep;
    }
    setTab(k) { this.tab = k; if (k !== 'talk' && this.app.pinning) this.pinning(false); if (k !== 'wear' && this.app.tools.on) this.app.tools.pick(this.app.tools.on); if (!this.panelOpen) { this.panelOpen = true; this.layout(); } else this.renderPanel(); }

    panelPaint(c, head) {
      const a = this.app, own = c.ownPaint; if (!own) { this.elBody.append(h('p', { class: 'none', html: svg('info') + '<span>This one has no car paint.</span>' })); return; }
      const now = () => c.paint || { ...own }, put = (d) => { for (const q of this.cars()) if (q.ownPaint) q.setPaint({ ...(q.paint || q.ownPaint), ...d }); a.redraw(); back.disabled = !this.cars().some((q) => q.paint); };
      const back = button('undo', 'Back to its own paint', () => { for (const q of this.cars()) q.setPaint(null); a.redraw(); this.renderPanel(); }, { disabled: !this.cars().some((q) => q.paint) }); head.append(back);
      const p = now(), same = (x) => x.toLowerCase() === p.color.toLowerCase(), name = h('b', {}, (COLOURS.find((x) => same(x[1])) || (c.paint && !same(own.color) ? ['Your own'] : ['Its own colour']))[0]), code = h('span', {}, p.color.toUpperCase());
      const input = h('input', { type: 'color', value: p.color, 'aria-label': 'Any colour' }), sws = h('div', { class: 'swatches' });
      const mark = (hex, word) => { for (const b of sws.children) b.classList.toggle('on', (b.dataset.c || '').toLowerCase() === hex.toLowerCase()); name.textContent = word; code.textContent = hex.toUpperCase(); };
      const add = (n, hex) => sws.append(h('button', { type: 'button', class: 'sw1' + (same(hex) ? ' on' : ''), tip: n, 'data-c': hex, style: `--c:${hex}`, onclick: () => { put({ color: hex }); input.value = hex; mark(hex, n); } }));
      add('Its own colour', own.color); for (const [n, hex] of COLOURS) add(n, hex); sws.append(h('label', { class: 'sw1 any', tip: 'Any colour' }, input)); input.addEventListener('input', () => { put({ color: input.value }); mark(input.value, 'Your own'); });
      const fin = h('div', { class: 'finishes' }), kind = (q) => q.finish || (q.coat < 0.9 && q.rough > 0.6 ? 'matte' : q.coatRough > 0.2 ? 'satin' : q.pearl > 0.3 ? 'pearl' : q.flakes > 0.05 ? 'metallic' : 'solid');
      const amount = slider({ name: 'How many', icon: 'flake', value: p.flakes, show: pct, go: (v) => put({ flakes: v }) }), size = slider({ name: 'Size', icon: 'size', min: 0.1, max: 1.2, step: 0.01, value: p.flake || 0.3, show: (v) => v.toFixed(2) + ' mm', go: (v) => put({ flake: v }) }), gloss = slider({ name: 'Gloss', icon: 'gloss', value: 1 - Math.sqrt(Math.min(1, p.coatRough)), show: pct, go: (v) => put({ coatRough: Math.max(0.015, (1 - v) ** 2) }) });
      const sync = () => { const q = now(); for (const b of fin.children) press(b, b.dataset.k === kind(q)); amount.set(q.flakes); gloss.set(1 - Math.sqrt(Math.min(1, q.coatRough))); };
      for (const k in FINISH) { const [n, tip, d] = FINISH[k]; fin.append(h('button', { type: 'button', class: 'finish', 'data-k': k, tip, html: `<i class="ball ${k}"></i><span>${n}</span>`, onclick: () => { put({ ...d, finish: k }); sync(); } })); } sync();
      this.elBody.append(group('Colour', sws, h('div', { class: 'kv' }, name, code)), group('Finish', fin), group('Metal flakes', amount, size), group('Clear lacquer', gloss));
    }

    panelWear(c, head) {
      const a = this.app, t = a.tools; head.append(button('broom', 'Clean and repair everything', () => { for (const q of this.cars()) t.clean(q); this.renderPanel(); this.toast('broom', 'Clean, straight and polished.'); }));
      const L = {}; this.live.levels = L;
      const levels = group('How worn', LEVELS.map(([k, name, ic]) => (L[k] = slider({ name, icon: ic, value: c.level[k], show: pct, go: (v) => { for (const q of this.cars()) { if (k === 'water') { q.stand = undefined; q.shower = 0; } q.level[k] = v; if (k === 'dents') { q.dentWait = true; } } if (k === 'dents') this.dentsSoon(); a.redraw(); } }))));
      L.wet = slider({ name: 'Wet mud', icon: 'paint', value: c.wet, show: (v) => (v > 0.66 ? 'wet' : v > 0.2 ? 'drying' : 'dry'), go: (v) => { for (const q of this.cars()) q.wet = v; a.live.delete(t.dry); a.redraw(); }, tip: 'Wet mud is dark and shines, dry mud is pale' }); levels.append(L.wet);
      const box = h('div', { class: 'tools' }), more = h('div', { class: 'more' }); this.live.tools = () => {
        for (const b of box.children) press(b, b.dataset.k === t.on); more.replaceChildren(); more.classList.toggle('on', !!t.on); if (!t.on) return; const T = BV.TOOLS[t.on], k = t.on;
        more.append(slider({ name: 'Size', icon: 'size', value: t.size[k], show: () => { const r = t.radius(k) * 200; return r < 10 ? r.toFixed(1) + ' cm' : Math.round(r) + ' cm'; }, go: (v) => { t.size[k] = v; } }), slider({ name: 'Strength', icon: 'force', value: t.force[k], show: pct, go: (v) => { t.force[k] = v; } }), h('p', { class: 'hint', html: svg('info', 14) + `<span>${T.hint}${matchMedia('(pointer:coarse)').matches ? '' : ' Right button turns the car.'}</span>` }));
      };
      for (const k in BV.TOOLS) box.append(h('button', { type: 'button', class: 'tile', 'data-k': k, tip: BV.TOOLS[k].name, html: svg(k, 20) + `<span>${{ mud: 'Mud', dust: 'Dust', scratch: 'Scratch', dent: 'Hammer', wash: 'Hose' }[k]}</span>`, onclick: () => t.pick(k) })); this.live.tools();
      const go = button('road', 'Wheels turn and throw mud [D]', () => a.drive.toggle(), { label: 'Drive through mud', class: 'words' }), speed = h('b', {}, '0 km/h'), far = h('b', {}, '0 m'), state = h('b', {}, 'Standing');
      this.live.drive = () => { press(go, a.driving); go.lastChild.textContent = a.driving ? 'Stop' : 'Drive through mud'; speed.textContent = Math.round(a.drive.v * 3.6) + ' km/h'; far.textContent = a.drive.far < 1000 ? Math.round(a.drive.far) + ' m' : (a.drive.far / 1000).toFixed(1) + ' km'; state.textContent = a.driving ? 'Mud is flying' : c.wet > 0.02 && c.level.mud > 0.02 ? 'Mud is drying' : 'Standing'; }; this.live.drive();
      this.elBody.append(group('Tools', box, more), levels, group('On the road', h('div', { class: 'line' }, go), h('div', { class: 'kv' }, h('span', {}, 'Speed'), speed), h('div', { class: 'kv' }, h('span', {}, 'Way so far'), far), h('div', { class: 'kv' }, h('span', {}, 'Now'), state)));
    }
    dentsSoon() { if (this.dentTimer) return; this.dentTimer = requestAnimationFrame(() => { this.dentTimer = 0; for (const s of this.app.slots) if (s.car && s.car.dentWait) { s.car.dentWait = false; s.car.dents(); } this.app.redraw(); }); }

    panelFacts(v, c) {
      const f = v.facts || {}, size = f.size_m || (c && c.size) || [0, 0, 0], share = f.quad_share === undefined ? null : f.quad_share > 1 ? f.quad_share / 100 : f.quad_share, own = c && c.ownPaint, mb = (n) => (n / 1048576).toFixed(1) + ' MB';
      this.elBody.append(group(null, h('div', { class: 'whois' }, h('div', {}, h('b', {}, v.name), h('small', {}, v.kind)), tag(v.maker)), v.about ? h('p', { class: 'about' }, v.about) : null),
        group('Model', row('Quads', num(f.quads || 0)), row('Made of quads', share === null ? '–' : (share >= 0.9995 ? '100' : (share * 100).toFixed(1)) + '%', 'The share of the surface pieces with four corners'), row('Triangles', num(f.triangles || 0)), row('Points', num(f.vertices || 0))),
        group('Size', row('Length', size[2].toFixed(2) + ' m'), row('Width', size[0].toFixed(2) + ' m'), row('Height', size[1].toFixed(2) + ' m')),
        group('Surfaces', row('Materials', String(f.materials ?? '–')), row('Pictures inside', String(f.textures ?? '–')), f.map_metres ? row('Wear map covers', f.map_metres + ' m') : null, row('File', mb(v.bytes || 0))),
        own ? group('Its own paint', h('div', { class: 'kv' }, h('span', {}, 'Colour'), h('b', { class: 'withdot' }, h('i', { style: `background:${own.color}` }), own.color.toUpperCase())), row('Metal flakes', own.flakes > 0.01 ? `${pct(own.flakes)}, ${own.flake.toFixed(2)} mm` : 'none'), row('Lacquer', own.coat > 0.5 ? 'clear, index 1.50' : own.coat > 0 ? 'thin' : 'none')) : null);
    }

    // ---- feedback
    panelTalk(v, head) {
      const N = this.notes, n = N.of(v.id), id = v.id; this.elSaved = h('span', { class: 'saved' }); head.append(this.elSaved); this.savedWord(true);
      const stars = h('div', { class: 'stars', role: 'radiogroup', 'aria-label': 'Rating' }), words = ['Not rated', 'Poor', 'Weak', 'Fine', 'Good', 'Superb'], word = h('b', {}, words[n.stars]);
      const paint = (k) => { [...stars.children].forEach((b, i) => b.classList.toggle('on', i < k)); }; for (let i = 1; i <= 5; i++) stars.append(h('button', { type: 'button', class: 'ib', tip: `${i} of 5: ${words[i]}`, html: svg('star', 20), onclick: () => { const to = N.of(id).stars === i ? 0 : i; N.change(id, (q) => { q.stars = to; }); paint(to); word.textContent = words[to]; }, onpointerenter: () => paint(i) })); stars.addEventListener('pointerleave', () => paint(N.of(id).stars)); paint(n.stars);
      const topics = h('div', { class: 'topics' }, Object.entries(BV.TOPICS).map(([k, name]) => { const g = button('good', `${name}: good`, () => set('good'), { size: 15 }), f = button('fix', `${name}: to fix`, () => set('fix'), { size: 15 }), r = h('div', { class: 'topic' }, h('span', {}, name), g, f); const show = () => { const m = N.of(id).marks[k]; press(g, m === 'good'); press(f, m === 'fix'); g.classList.add('good'); f.classList.add('fix'); r.dataset.m = m || ''; }; const set = (m) => { N.change(id, (q) => { if (q.marks[k] === m) delete q.marks[k]; else q.marks[k] = m; }); show(); }; show(); return r; }));
      const text = h('textarea', { rows: 4, placeholder: 'What do you like? What should change?', 'aria-label': 'Your words' }); text.value = n.text; text.addEventListener('input', () => N.change(id, (q) => { q.text = text.value; }));
      const pinB = button('pin', 'Click a spot on the car to pin a note there', () => this.pinning(!this.app.pinning), { label: 'Pin a note', class: 'words' }), list = h('div', { class: 'pinlist' }); this.live.pin = () => { press(pinB, this.app.pinning); pinB.lastChild.textContent = this.app.pinning ? 'Now click on the car' : 'Pin a note'; }; this.live.pin();
      this.live.pins = () => { const ps = N.of(id).pins; list.replaceChildren(...ps.map((p, i) => { const t = h('textarea', { rows: 1, placeholder: 'What is here?', 'data-pin': p.id }); t.value = p.text; const grow = () => { t.style.height = 'auto'; t.style.height = t.scrollHeight + 'px'; }; t.addEventListener('input', () => { N.change(id, (q) => { const o = q.pins.find((x) => x.id === p.id); if (o) o.text = t.value; }); grow(); }); t.addEventListener('focus', () => { this.selected = p.id; this.placePins(); }); t.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); t.blur(); } }); requestAnimationFrame(grow); return h('div', { class: 'pinrow' }, h('i', { class: 'no' }, String(i + 1)), h('div', { class: 'grow' }, t, h('small', {}, p.part)), button('aim', 'Go to it', () => { this.selected = p.id; if (p.cam) { const s = p.cam.seat; this.app.seat = s === undefined ? null : s; this.app.viewName = this.app.seat === null ? null : 'cabin'; this.app.tell('view'); this.app.fly({ ...p.cam, at: [...p.cam.at] }); } this.placePins(); }, { size: 15 }), button('trash', 'Take it away', () => { N.change(id, (q) => { q.pins = q.pins.filter((x) => x.id !== p.id); }); this.live.pins(); this.placePins(); }, { size: 15 })); })); }; this.live.pins();
      const pair = v.pair && this.app.list.some((w) => w.pair === v.pair && w.maker !== v.maker) ? group('Which one is better?', this.verdict(v.pair)) : null;
      this.elBody.append(group('Rating', h('div', { class: 'line between' }, stars, word)), pair || '', group('Good, or to fix', topics), group('In your words', text), group('On the car', h('div', { class: 'line' }, pinB), list), group(null, h('div', { class: 'line' }, button('notes', 'All feedback in one place [N]', () => this.overview(), { label: 'All feedback', class: 'words' }), button('copy', 'Copy all feedback', () => this.copyAll(), { label: 'Copy all', class: 'words' }))));
    }
    verdict(pair) { const box = h('div', { class: 'seg verdict' }), show = () => { for (const b of box.children) press(b, this.notes.data.pairs[pair] === b.dataset.w); }; for (const [k, name] of [['claude', 'Claude'], ['same', 'Same'], ['codex', 'Codex']]) box.append(h('button', { type: 'button', 'data-w': k, html: (k === 'same' ? '' : `<i class="shape ${k}"></i>`) + `<span>${name}</span>`, onclick: () => { this.notes.setPair(pair, this.notes.data.pairs[pair] === k ? null : k); show(); } })); show(); return box; }
    savedWord(first) { const e = this.elSaved, N = this.notes; if (!e || !e.isConnected && !first) return; if (N.broken) { e.className = 'saved bad'; e.dataset.tip = 'This browser does not let the page keep anything. Use Copy all before you close it.'; e.innerHTML = svg('warn', 14) + '<span>Not kept</span>'; return; } e.className = 'saved' + (N.dirty ? ' wait' : ''); e.dataset.tip = 'Everything you enter is kept in this browser at once'; e.innerHTML = N.dirty ? '<i class="spin small"></i><span>Saving</span>' : svg('check', 14) + `<span>${this.notes.has((this.entry() || {}).id) ? 'Saved' : 'Saves by itself'}</span>`; }
    pinning(on) { const a = this.app; a.pinning = on; if (on) { if (a.tools.on) a.tools.pick(a.tools.on); if (this.small && this.panelOpen) { this.panelOpen = false; this.layout(); } } document.body.classList.toggle('aiming', on || !!a.tools.on); if (!on) this.ring(null); if (this.live && this.live.pin) this.live.pin(); }
    // Where on the car a spot is, in words.
    spot(hit) {
      const c = hit.car, p = hit.rest, t = (p[2] - c.lo[2]) / c.size[2], y = p[1] / c.size[1], x = p[0] / (c.size[0] / 2), along = t > 0.66 ? 'front' : t < 0.34 ? 'rear' : 'middle', side = Math.abs(x) < 0.3 ? '' : x > 0 ? ' left' : ' right', high = hit.prim.group.wheel ? ', on the wheel' : y < 0.33 ? ', low' : y > 0.82 ? ', on top' : '';
      const s = (along + side + high).trim(); return s[0].toUpperCase() + s.slice(1);
    }
    addPin(hit) {
      const a = this.app, id = hit.car.entry.id, pid = Date.now().toString(36) + Math.floor(Math.random() * 1296).toString(36), part = this.spot(hit); a.setActive(hit.slot); this.tab = 'talk'; this.selected = pid;
      this.notes.change(id, (q) => { q.pins.push({ id: pid, at: hit.rest.map((x) => +x.toFixed(4)), n: hit.restN.map((x) => +x.toFixed(3)), group: hit.prim.group.name, part, mat: hit.mat.name, text: '', cam: { yaw: a.cam.yaw, pitch: a.cam.pitch, dist: a.cam.dist, fov: a.cam.fov, at: [...a.cam.at], seat: a.seat } }); }); this.pinning(false); this.panelOpen = true; this.layout(); this.renderPanel(); this.placePins(); requestAnimationFrame(() => { const t = this.elBody.querySelector(`[data-pin="${pid}"]`); if (t) { t.scrollIntoView({ block: 'center' }); t.focus(); } });
    }
    // Pins stay on their spot while the car turns.
    placePins() {
      const a = this.app, W = a.canvas.clientWidth, H = a.canvas.clientHeight, used = new Set(), want = !this.hidden && a.look.mode !== 'zebra';
      a.slots.forEach((s, i) => {
        if (!s.car || !s.view.vp || !want) return; const n = this.notes.of(s.car.entry.id); if (!n.pins.length) return; const f = a.free(i), { vp, eye } = s.view.camera({ ...a.camOf(s), sx: f.sx, sy: f.sy }, null), half = a.slots.length > 1 ? W / 2 : W;
        n.pins.forEach((p, k) => {
          const g = s.car.groups.find((q) => q.name === p.group), m = g ? g.anim : M.id(), q = M.at(m, p.at), nn = M.dir(m, p.n), c = M.at(vp, q), key = i + p.id; if (c[3] <= 0) return; const x = (c[0] / c[3]) * 0.5 + 0.5, y = 0.5 - (c[1] / c[3]) * 0.5; if (x < 0 || x > 1 || y < 0 || y > 1) return;
          let e = this.pins.get(key); if (!e) { e = h('button', { type: 'button', class: 'pin', onclick: () => { a.setActive(i); this.selected = p.id; this.setTab('talk'); requestAnimationFrame(() => { const t = this.elBody.querySelector(`[data-pin="${p.id}"]`); if (t) { t.scrollIntoView({ block: 'center' }); t.focus(); } }); } }); this.elPins.append(e); this.pins.set(key, e); }
          used.add(key); if (e.textContent !== String(k + 1)) e.textContent = k + 1; const tip = p.text.trim() || 'No words yet'; if (e.dataset.tip !== tip) e.dataset.tip = tip; e.q = q; e.slot = i; e.style.transform = `translate(${(i * half + x * half).toFixed(1)}px,${(y * H).toFixed(1)}px)`; e.classList.toggle('on', this.selected === p.id); e.classList.toggle('behind', V.dot(nn, V.sub(eye, q)) < 0 || !!e.covered);
        });
      });
      for (const [k, e] of this.pins) if (!used.has(k)) { e.remove(); this.pins.delete(k); }
    }
    // Once all is still: is something in front of a pin?
    coverPins() { let change = false; for (const e of this.pins.values()) { const s = this.app.slots[e.slot]; if (!s || !s.car) continue; const f = this.app.free(e.slot), { vp, eye } = s.view.camera({ ...this.app.camOf(s), sx: f.sx, sy: f.sy }, null), c = M.at(vp, e.q), hit = s.view.pick(s.car, c[0] / c[3], c[1] / c[3]), cov = !!hit && V.len(V.sub(eye, e.q)) - V.len(V.sub(eye, hit.p)) > 0.06; if (cov !== !!e.covered) { e.covered = cov; change = true; } } if (change) this.placePins(); }
    ring(hit) {
      const e = this.elRing, a = this.app, kind = a.tools.on; if (!hit || (!kind && !a.pinning)) { e.classList.remove('on'); a.canvas.style.cursor = kind || a.pinning ? 'crosshair' : ''; return; }
      const r = kind ? Math.max(a.tools.radius(), 0.006) : 0.02, s = a.slots[hit.slot], f = a.free(hit.slot), { vp } = s.view.camera({ ...a.camOf(s), sx: f.sx, sy: f.sy }, null), half = a.slots.length > 1 ? a.canvas.clientWidth / 2 : a.canvas.clientWidth, H = a.canvas.clientHeight, u = V.unit(V.cross(hit.n, Math.abs(hit.n[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0])), w = V.cross(hit.n, u); let d = '';
      for (let i = 0; i < 40; i++) { const t = (i / 40) * 6.2832, c = M.at(vp, V.add(hit.p, V.add(V.mul(u, Math.cos(t) * r), V.mul(w, Math.sin(t) * r)))); if (c[3] <= 0) return; d += (i ? 'L' : 'M') + (hit.slot * half + ((c[0] / c[3]) * 0.5 + 0.5) * half).toFixed(1) + ' ' + ((0.5 - (c[1] / c[3]) * 0.5) * H).toFixed(1); }
      for (const p of e.querySelectorAll('path')) p.setAttribute('d', d + 'Z'); e.classList.add('on'); a.canvas.style.cursor = 'none';
    }

    overview() {
      const N = this.notes, a = this.app, close = () => { this.elModal.remove(); this.elModal = null; }; if (this.elModal) { close(); return; } this.closePop();
      const some = a.list.filter((v) => N.has(v.id)), rest = a.list.filter((v) => !N.has(v.id)), means = ['claude', 'codex'].map((m) => [m, N.mean(m)]), pairs = this.pairsOf();
      const item = (v) => { const n = N.of(v.id), ts = Object.keys(BV.TOPICS); return h('article', {}, h('button', { type: 'button', class: 'go', tip: 'Open it', onclick: () => { close(); this.tab = 'talk'; if (a.comparing) a.single(v.id); else this.open(v.id); this.panelOpen = true; this.layout(); this.renderPanel(); } }, this.thumb(v)), h('div', { class: 'grow' }, h('div', { class: 'line' }, h('b', {}, v.name), tag(v.maker, true), h('span', { class: 'grow' }), n.stars ? h('span', { class: 'few', html: Array.from({ length: 5 }, (_, i) => `<i class="${i < n.stars ? 'on' : ''}">${svg('star', 13)}</i>`).join('') }) : null), ts.some((t) => n.marks[t]) ? h('div', { class: 'chips' }, ts.filter((t) => n.marks[t]).map((t) => h('span', { class: 'chip ' + n.marks[t], html: svg(n.marks[t], 12) + BV.TOPICS[t] }))) : null, n.text.trim() ? h('p', {}, n.text.trim()) : null, n.pins.length ? h('ol', {}, n.pins.map((p) => h('li', {}, h('span', {}, p.text.trim() || 'No words'), h('small', {}, p.part)))) : null)); };
      const body = h('div', { class: 'body' }, h('div', { class: 'sums' }, means.map(([m, q]) => h('div', { class: 'sum' }, tag(m), h('b', {}, q ? q.mean.toFixed(1) : '–'), h('small', {}, q ? `of 5, ${q.n} rated` : 'not rated yet'))), h('div', { class: 'sum' }, h('span', { class: 'cap' }, 'Side by side'), h('b', {}, `${Object.keys(N.data.pairs).length} of ${pairs.length}`), h('small', {}, 'pairs decided'))), pairs.length ? h('div', { class: 'judge' }, pairs.map(([p]) => h('div', { class: 'line between' }, h('span', {}, BV.pairName(p)), this.verdict(p)))) : null, some.length ? h('div', { class: 'articles' }, some.map(item)) : h('p', { class: 'none', html: svg('talk') + '<span>Nothing yet. Open a vehicle and use the feedback tab on the right.</span>' }), rest.length && some.length ? h('p', { class: 'rest' }, h('b', {}, 'Not looked at yet: '), rest.map((v) => v.name).join(', ')) : null);
      const wipe = button('trash', 'Clear all feedback', () => { if (!wipe.dataset.sure) { wipe.dataset.sure = 1; wipe.classList.add('danger'); wipe.dataset.tip = 'Click again to clear everything'; this.toast('warn', 'Click once more to clear all feedback.'); setTimeout(() => { delete wipe.dataset.sure; wipe.classList.remove('danger'); wipe.dataset.tip = 'Clear all feedback'; }, 3500); return; } N.clear(); close(); this.overview(); this.renderPanel(); this.placePins(); }, { disabled: !N.count });
      this.elModal = h('div', { class: 'modal', onpointerdown: (e) => { if (e.target === this.elModal) close(); } }, h('div', { class: 'card sheet', role: 'dialog', 'aria-label': 'All feedback' }, h('header', {}, h('h2', {}, 'All feedback'), h('span', { class: 'grow' }), button('copy', 'Copy everything as text', () => this.copyAll(), { label: 'Copy all', class: 'words main', disabled: !N.count }), button('save', 'Save everything as a file', () => this.saveAll(), { label: 'Save as file', class: 'words', disabled: !N.count }), wipe, button('close', 'Close [Esc]', close)), body)); this.elModal.close = close; this.root.append(this.elModal);
    }
    async copyAll() { const t = this.notes.text(); if (!this.notes.count) { this.toast('info', 'There is no feedback yet.'); return; } let ok = false; try { await navigator.clipboard.writeText(t); ok = true; } catch (e) { const x = h('textarea', { class: 'away' }); x.value = t; document.body.append(x); x.select(); try { ok = document.execCommand('copy'); } catch (y) { ok = false; } x.remove(); } this.toast(ok ? 'check' : 'warn', ok ? 'Copied. Paste it into the chat.' : 'Copying was refused. Use Save as file.', !ok); }
    saveAll() { const u = URL.createObjectURL(new Blob([this.notes.text()], { type: 'text/markdown' })), l = h('a', { href: u, download: 'vehicle-feedback.md' }); document.body.append(l); l.click(); l.remove(); setTimeout(() => URL.revokeObjectURL(u), 2000); this.toast('check', 'Saved as vehicle-feedback.md in your downloads.'); }

    help(b) { const K = [['Turn', 'drag'], ['Move', 'right-drag'], ['Closer', 'wheel'], ['Go to a part', 'double click'], ['Views', '1 – 9'], ['Turntable', 'Space'], ['Lamps', 'L'], ['Next seat, roof light', '9  R'], ['Drive', 'D'], ['Wireframe', 'W'], ['Ways of looking', 'V'], ['Surroundings', 'E'], ['Side by side', 'C'], ['Before, next', '← →'], ['Tool size', '[ ]'], ['All feedback', 'N'], ['Pin a note', 'B'], ['Panel', 'P'], ['Only the car', 'H']]; this.pop(b, h('div', { class: 'help' }, h('h3', {}, 'Keys and mouse'), K.map(([k, v]) => h('div', { class: 'kv' }, h('span', {}, k), h('kbd', {}, v)))), 'keys'); }

    // ---- keeping up
    sync() {
      const a = this.app; press(this.bTurn, a.turntable); press(this.bLamp, !!this.lampsOn); press(this.bDrive, a.driving); press(this.bCompare, a.comparing); if (this.popFor !== this.bSteer) press(this.bSteer, !!(a.car && Math.abs(a.car.steer) > 0.01));
      for (const k in this.bViews) press(this.bViews[k], a.viewName === k); const m = MODES.find((q) => q[0] === a.look.mode), p = BV.PLACES[a.look.place]; this.bMode.innerHTML = svg(m[2]) + `<span>${m[1]}</span>` + svg('up', 11); this.bPlace.innerHTML = `<i class="sw" style="--a:${p.swatch[0]};--b:${p.swatch[1]};--c:${p.swatch[2]}"></i><span>${p.name}</span>` + svg('up', 11); if (this.popFor !== this.bMode) press(this.bMode, a.look.mode !== 'full'); if (this.popFor !== this.bPlace) press(this.bPlace, false);
      const n = this.notes.count; this.bNotes.innerHTML = svg('notes') + (n ? `<em>${n}</em>` : ''); this.syncList();
    }
    listenAll() {
      const a = this.app, on = (k, f) => a.listen(k, f);
      on('state', () => { const s = a.slots[a.active], key = this.tab + s.id + !!(s.car && s.car.entry.id === s.id) + a.comparing; this.titles(); this.sync(); if (this.stateKey !== key) { this.stateKey = key; if (this.panelOpen) this.renderPanel(); if (a.pinning && !s.car) this.pinning(false); } if (this.live && this.live.drive) this.live.drive(); });
      on('car', (i) => { const c = a.slots[i].car; if (this.lampsOn) { c.lamps = 1; c.lampsOn = true; } else { c.lamps = 0; c.lampsOn = false; } }); on('lit', (i) => { if (!a.shotMode) setTimeout(() => { try { this.keepThumb(i); } catch (e) { console.error(e); } }, 60); });
      on('share', (i) => { const e = this.elTitles.querySelector(`.share[data-slot="${i}"]`); if (e) e.style.setProperty('--at', a.slots[i].share * 100 + '%'); }); on('view', () => { for (const k in this.bViews) press(this.bViews[k], a.viewName === k); this.seats(); });
      on('frame', () => { if (this.pins.size || a.slots.some((s) => s.car && this.notes.of(s.car.entry.id).pins.length)) this.placePins(); }); on('rest', () => this.coverPins());
      on('tool', () => { const t = a.tools.on; if (t && a.pinning) this.pinning(false); document.body.classList.toggle('aiming', !!t || !!a.pinning); this.ring(null); if (this.live && this.live.tools) this.live.tools(); }); on('hover', (x) => this.ring(x)); on('press', () => { this.closePop(); if (document.activeElement && document.activeElement !== a.canvas && document.activeElement.blur) document.activeElement.blur(); }); on('pin', (x) => this.addPin(x)); on('hint', (t) => this.toast('info', t));
      on('levels', () => { const L = this.live && this.live.levels, c = a.car; if (L && c) for (const k in L) L[k].set(k === 'wet' ? c.wet : c.level[k]); if (this.live && this.live.drive) this.live.drive(); }); on('drive', () => { if (this.live && this.live.drive) this.live.drive(); }); on('error', (t) => this.toast('warn', t, true));
      this.notes.on.push((what) => { this.savedWord(); this.syncList(); const n = this.notes.count; this.bNotes.innerHTML = svg('notes') + (n ? `<em>${n}</em>` : ''); if (what === 'other') { this.renderPanel(); this.placePins(); } });
      window.addEventListener('resize', () => { if (window.innerWidth <= 1000 && !this.wasNarrow) { this.wasNarrow = true; this.panelOpen = false; } else if (window.innerWidth > 1000) { if (this.wasNarrow) this.panelOpen = true; this.wasNarrow = false; } this.closePop(); this.layout(true); this.placePins(); });
      document.addEventListener('pointerdown', (e) => { if (this.popEl && !this.popEl.contains(e.target) && !(this.popFor && this.popFor.contains(e.target))) this.closePop(); });
      window.addEventListener('keydown', (e) => this.key(e));
    }
    key(e) {
      const a = this.app, t = e.target, typing = t.matches && t.matches('textarea,input[type=text],input[type=color]'); if (e.key === 'Escape') { if (typing) t.blur(); else if (this.elModal) this.elModal.close(); else if (this.popEl) this.closePop(); else if (a.pinning) this.pinning(false); else if (a.tools.on) a.tools.pick(a.tools.on); else if (this.hidden) this.hide(false); return; }
      if (typing || e.ctrlKey || e.metaKey || e.altKey) return; const k = e.key.toLowerCase(), range = t.matches && t.matches('input[type=range]'); if (range && k.startsWith('arrow')) return; if (t.matches && t.matches('button') && (k === ' ' || k === 'enter')) return;
      const go = { ' ': () => this.turntable(), l: () => this.lamps(), r: () => { if (a.seat !== null) this.dome(); }, d: () => a.drive.toggle(), s: () => this.steerPop(this.bSteer), w: () => a.setMode(a.look.mode === 'wire' ? 'full' : 'wire'), v: () => this.modePop(this.bMode), e: () => this.placePop(this.bPlace), c: () => this.comparePick(this.bCompare), n: () => this.overview(), p: () => { this.panelOpen = !this.panelOpen; this.layout(); }, h: () => this.hide(!this.hidden), i: () => this.savePicture(), b: () => { if (!a.pinning) this.setTab('talk'); this.pinning(!a.pinning); }, '?': () => this.help(this.elTop.lastChild), arrowleft: () => this.step(-1), arrowright: () => this.step(1), '[': () => this.brush(-0.06), ']': () => this.brush(0.06) }[k];
      const i = '123456789'.indexOf(k); if (i >= 0 && VIEWS[i]) { this.go(VIEWS[i][0]); e.preventDefault(); } else if (go) { go(); e.preventDefault(); }
    }
    brush(by) { const t = this.app.tools; if (!t.on) return; t.size[t.on] = Math.max(0, Math.min(1, t.size[t.on] + by)); if (this.live && this.live.tools) this.live.tools(); }
  }
  Object.assign(BV, { Ui, svg });
})();
