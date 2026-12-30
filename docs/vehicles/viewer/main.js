// Starts the page. `ui=0` in the address leaves only the car, for pictures by script.
'use strict';
(async () => {
  const BV = window.BV, q = new URLSearchParams(location.search), bare = q.get('ui') === '0';
  if (q.has('hold')) { document.title = 'ready'; return; }
  const fail = (text) => { const e = document.createElement('div'); e.className = 'wait on bad'; e.style.left = '50%'; e.innerHTML = BV.svg('warn', 22) + '<b>The page could not start</b><small></small>'; e.querySelector('small').textContent = text; document.body.append(e); document.title = 'error: ' + text; };
  try {
    window.VEHICLES = (window.VEHICLES || []).map((v, i) => ({ ...v, section: BV.sectionOf(v), maker: v.maker || 'claude', order: v.order ?? i })).sort((a, b) => a.order - b.order);
    if (!window.VEHICLES.length) { fail('Nothing is packed yet (docs/vehicles/data/index.js is missing or empty).'); return; }
    if (bare) document.body.classList.add('shot');
    const app = (BV.app = new BV.App(document.getElementById('stage')));
    app.tools = new BV.Tools(app); app.drive = new BV.Drive(app); app.listen('rest', () => { if (app.shotMode && !app.setting) { if (app.sheeting) app.sheeting(); else document.title = 'ready'; } });
    if (q.has('grid')) { await BV.sheet(q); return; } if (bare) { await BV.go(location.search); return; }
    app.hands = new BV.Hands(app, app.canvas); app.notes = new BV.Notes(app.list); app.ui = new BV.Ui(app, app.notes); BV.ui = app.ui;
    document.addEventListener('visibilitychange', () => { if (!document.hidden) app.redraw(); });
    if (q.get('env') in BV.PLACES) app.look.place = q.get('env'); if (q.get('mode') in BV.MODES) app.look.mode = q.get('mode'); if (q.get('view')) app.viewName = q.get('view'); Object.assign(app.lamps, BV.lampsFrom(q)); app.braking.hand = app.lamps.brake; if (q.has('phase')) app.lamps.hold = Number(q.get('phase')) || 0;
    // What is chosen stands behind the # of the address; a link may use ? as well.
    const here = () => new URLSearchParams(location.hash.slice(1)), now = here(); window.addEventListener('hashchange', () => { if (location.hash !== app.ui.wrote) { const t = here(); app.ui.fromAddress((k) => t.get(k)); } });
    await app.ui.fromAddress((k) => now.get(k) ?? q.get(k), true); app.ui.sync(); document.body.dataset.up = '1';
  } catch (e) { console.error(e); fail(e.message); }
})();
