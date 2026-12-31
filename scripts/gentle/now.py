"""What builds and tests run on this PC right now, how light they are, and the
load of the whole PC. Reads only."""
import psutil, time
psutil.cpu_percent(None); time.sleep(1.0)
print('PC %.0f %%, %.0f GB free' % (psutil.cpu_percent(None), psutil.virtual_memory().available/2**30))
for p in psutil.process_iter(['name', 'cmdline', 'create_time']):
    n = p.info['name'] or ''
    if n in ('rustc.exe', 'cargo.exe', 'link.exe', 'lld-link.exe', 'rust-lld.exe') or 'bhippi' in n.lower() or n in ('buildings.exe','vehicles.exe','plants.exe','materials.exe'):
        try:
            c = ' '.join(p.info['cmdline'] or []); i = c.find('--crate-name')
            print('%-26s %-60s %4d s, prio %s, %d threads allowed' % (n, c[i+13:i+60] if i >= 0 else c[-60:], time.time()-p.info['create_time'], p.nice(), len(p.cpu_affinity())))
        except psutil.Error: pass
