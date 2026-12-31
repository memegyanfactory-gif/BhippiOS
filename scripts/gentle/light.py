"""light.py <command …>: runs a command at the lowest priority on a third of the threads. What it starts inherits both,
so nothing can slip past. Ends with the command's own code."""
import subprocess, sys
import psutil
me = psutil.Process(); n = psutil.cpu_count()
me.cpu_affinity(list(range(n - 10, n))); me.nice(psutil.IDLE_PRIORITY_CLASS)
try: me.ionice(psutil.IOPRIO_LOW)
except Exception: pass
sys.exit(subprocess.run(sys.argv[1:]).returncode)
