"""Test specific filename 'personal-os.db.new'."""
import os
import sqlite3

APPDATA = os.environ.get("APPDATA", "")
TARGET_DIR = os.path.join(APPDATA, "com.personal-os.desktop")

# Test specific filenames
names = [
    "diag1.db",          # baseline OK
    "personal-os.db.new",  # the failing one
    "personal-os.new.db",  # reorder
    "personal-os.db.tmp",  # different extension
    "seed-tmp.db",        # no dots in middle
]
for name in names:
    p = os.path.join(TARGET_DIR, name)
    try:
        c = sqlite3.connect(p)
        c.execute("CREATE TABLE t(x)")
        c.commit()
        c.close()
        os.remove(p)
        print(f"OK   {name}")
    except Exception as e:
        print(f"FAIL {name}: {e}")
        if os.path.exists(p):
            os.remove(p)
