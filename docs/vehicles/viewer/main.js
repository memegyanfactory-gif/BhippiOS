// Starts the page.
'use strict';
(async () => {
  const BV = window.BV, q = new URLSearchParams(location.search);
  if (q.has('hold')) { document.title = 'ready'; return; }
  try {
    const app = (BV.app = new BV.App(document.getElementById('stage')));
    app.listen('rest', () => { if (app.shotMode) document.title = 'ready'; });
    if (q.get('ui') === '0') await BV.go(location.search);
    else await app.show(q.get('id') || app.list[0].id, 0);
  } catch (e) { console.error(e); document.title = 'error: ' + e.message; }
})();
